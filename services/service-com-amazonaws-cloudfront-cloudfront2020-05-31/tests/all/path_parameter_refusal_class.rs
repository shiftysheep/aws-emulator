// SPDX-License-Identifier: CC0-1.0

//! Which ERROR CLASS this API answers a request whose identifier or name it cannot read,
//! end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the request boundary, the handler and serialization — the same path a
//! client takes. Three rules, one per surface, each about the SAME question: a value that
//! names no resource of this API is either an argument the API cannot read (400) or a
//! resource that is not there (404), and which one it is belongs to the surface:
//!
//! * an operation that addresses a connection function by the `Id` its create minted reads
//!   that identifier against the SHAPE those ids take, before anything is looked up: a value
//!   outside it is no identifier of this resource kind at all, so it is refused as a bad
//!   parameter (`InvalidArgument`, 400, naming the path parameter the connection function
//!   routes carry), while an id of that shape the store holds nothing under is the connection
//!   function that was not found (`EntityNotFound`, 404). `PublishConnectionFunction` is not
//!   among them: it reads no shape of its own for the identifier it addresses, and every value
//!   it resolves nothing under stands at no version, so the refusal is about the `If-Match`
//!   instead (`crate::connection_function_publish` owns that rule);
//! * an operation that addresses a key value store by the `Name` in its path reads that label
//!   as a URI path label and nothing more: a label this API can read is RESOLVED against the
//!   store, so one no store is held under is the absent store (`EntityNotFound`, 404) however
//!   long it is and whatever characters a store name may carry, while a label carrying a
//!   character the URI itself reserves is a parameter the API cannot read
//!   (`InvalidArgument`, 400);
//! * the distribution tenant create reads the `Name` it submits against the FORM this API
//!   publishes for a tenant name, and refuses a value outside it as an identifier it cannot
//!   read (`InvalidArgument`, 400, naming the member) rather than as a constraint violation
//!   of the request document.
//!
//! The rows of each table differ along what its rule generalises over: for an identifier, the
//! namespace the value is written in, the prefix, the body's length and its alphabet; for a
//! label, the character class it carries and its length, on both sides of every published
//! bound; for the tenant name, each bound of the published form and one character past it,
//! and each character class the form excludes. Every table carries the control the rule is
//! about — a value the surface DOES read — so it cannot pass by refusing everything.

use smithy_server_runtime::MultiServiceRouter;

use crate::connection_function_delete::delete_connection_function;
use crate::connection_function_lifecycle::{
    create_connection_function, describe_connection_function, member, Create as ConnectionCreate,
};
use crate::connection_function_test_run::test_connection_function;
use crate::connection_function_update::update_connection_function;
use crate::distribution_lifecycle::{emulator, Answer, API_VERSION};
use crate::distribution_tenant_lifecycle::{
    create_distribution_tenant, escape, managed_certificate_request, multi_tenant_distribution,
    TENANT_NAME_FORMAT_SENTENCE,
};
use crate::key_value_store_delete::delete_key_value_store;
use crate::key_value_store_lifecycle::{
    create_key_value_store, describe_key_value_store, Create as StoreCreate,
};
use crate::key_value_store_update::update_key_value_store;

/// The wire error code a value this API cannot read is refused under
/// (`com.amazonaws.cloudfront#InvalidArgument`, HTTP 400), and the one a resource the account
/// does not hold is reported under (`com.amazonaws.cloudfront#EntityNotFound`, HTTP 404) —
/// spelled out here so a wrong constant in the crate cannot make these assertions pass.
const INVALID_ARGUMENT: &str = "InvalidArgument";
const ENTITY_NOT_FOUND: &str = "EntityNotFound";

/// The sentence CloudFront refuses a connection function identifier it cannot read with: its
/// fixed text and the path parameter the connection function routes carry their identifier
/// in. Spelled out here for the same reason.
const UNREADABLE_IDENTIFIER_SENTENCE: &str = "Invalid parameter received. identifier";

/// The sentence CloudFront refuses a path parameter it cannot read with where it names no
/// parameter beside it — the whole message. Spelled out here for the same reason.
const UNREADABLE_PARAMETER_SENTENCE: &str = "Invalid parameter received.";

/// The sentence a read of a key value store the account does not hold answers with. Spelled
/// out here for the same reason.
const STORE_NOT_FOUND_SENTENCE: &str = "The specified KeyValueStore does not exist.";

/// The sentence a read of a connection function the account does not hold answers with.
/// Spelled out here for the same reason.
const CONNECTION_FUNCTION_NOT_FOUND_SENTENCE: &str =
    "The specified connection function does not exist.";

/// A connection object a test run can be given: the document the code under test decides
/// about.
const CONNECTION_OBJECT: &str = "{\"clientIp\":\"192.0.2.44\"}";

/// A connection function body small enough that a create is about the identity it mints.
const CONNECTION_CODE: &str = "connection.allow();\n";

/// The `Message` an answer carries, or `""`.
fn message(answer: &Answer) -> String {
    answer
        .root()
        .find_text("Message")
        .unwrap_or_default()
        .to_string()
}

/// Assert `answer` is the refusal `code`/`status` under the whole sentence `sentence`.
fn assert_refusal(answer: &Answer, status: u16, code: &str, sentence: &str, case: &str) {
    assert_eq!(
        answer.status, status,
        "case {case}: expected HTTP {status}, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case}: expected {code}, got {:?} with {}",
        answer.error_code(),
        answer.raw
    );
    let actual = message(answer);
    assert_eq!(
        actual, sentence,
        "case {case}: expected the sentence {sentence:?}, got {actual:?}"
    );
}

// ---------------------------------------------------------------------------
// The connection function identifier
// ---------------------------------------------------------------------------

/// Which operation of the connection function surface a row drives — every one that reads its
/// identifier against the shape the minted `Id` takes.
#[derive(Debug, Clone, Copy)]
enum ById {
    Delete,
    Update,
    Test,
}

impl ById {
    /// Every operation that reads the identifier that way, so each row is driven through all
    /// of them.
    const ALL: [Self; 3] = [Self::Delete, Self::Update, Self::Test];
}

/// Drive `operation` against `id`, carrying `token` as the `If-Match` every mutation of this
/// surface requires.
async fn by_id(
    router: &MultiServiceRouter,
    operation: ById,
    id: &str,
    update: &ConnectionCreate,
    token: &str,
) -> Answer {
    match operation {
        ById::Delete => delete_connection_function(router, id, token).await,
        ById::Update => update_connection_function(router, id, update, token).await,
        ById::Test => {
            test_connection_function(router, id, None, CONNECTION_OBJECT.as_bytes(), token).await
        }
    }
}

/// An identifier outside the shape a connection function id takes is no identifier of that
/// resource kind at all: every operation that reads it against that shape refuses it as a bad
/// parameter, under one fixed sentence naming the path parameter — while an id of that shape
/// the store holds nothing under is the connection function that was not found. Neither
/// refusal touches the connection function that IS there, which the same operations still
/// serve.
#[tokio::test]
async fn an_identifier_outside_the_minted_shape_is_refused_as_a_bad_argument() {
    let router = emulator();
    let create = ConnectionCreate {
        case: "the connection function that is there",
        name: "present-connection-function".to_string(),
        comment: "the one that exists".to_string(),
        runtime: "cloudfront-js-2.0",
        code: CONNECTION_CODE.as_bytes().to_vec(),
        associations: Vec::new(),
        tags: Vec::new(),
    };
    let created = create_connection_function(&router, &create.xml()).await;
    assert_eq!(
        created.status, 201,
        "the connection function under test must be created, got {} with {}",
        created.status, created.raw
    );
    let id = member(created.root(), "Id", create.case, &created.raw);
    let etag = created.header("etag").to_string();
    let update = ConnectionCreate {
        comment: "the update nothing receives".to_string(),
        ..create.clone()
    };

    // A connection function id is the prefix `cf_` followed by 27 characters of the base62
    // alphabet this service mints an opaque id in (the shape `connection_function_lifecycle`
    // pins). The rows walk every way a value can fall outside it: another namespace of the
    // same resource (the name it was created under), the body without its prefix, the prefix
    // without a body, a body one character short and one too long, a body carrying a
    // character outside the alphabet, the prefix in another case, the longest value the
    // member admits, and the shortest.
    let body = &id[3..];
    let unreadable: [(&str, String); 10] = [
        ("the name the create was given", create.name.clone()),
        ("the minted id with its prefix dropped", body.to_string()),
        ("the prefix with no body at all", "cf_".to_string()),
        (
            "an id body one character short",
            format!("cf_{}", &body[1..]),
        ),
        (
            "an id body one character too long",
            format!("cf_{body}0"),
        ),
        (
            "an id body carrying a character outside its alphabet",
            format!("cf_{}-", &body[1..]),
        ),
        (
            "the prefix in upper case",
            format!("CF_{body}"),
        ),
        (
            "the longest value the member admits",
            "z".repeat(64),
        ),
        ("a one-character value", "q".to_string()),
        (
            "a value in no namespace this service mints",
            "missing".to_string(),
        ),
    ];

    for (case, identifier) in &unreadable {
        for operation in ById::ALL {
            let answer = by_id(&router, operation, identifier, &update, &etag).await;
            assert_refusal(
                &answer,
                400,
                INVALID_ARGUMENT,
                UNREADABLE_IDENTIFIER_SENTENCE,
                &format!("{case} at {operation:?} ({identifier:?})"),
            );
        }
    }

    // An id of the minted shape the store holds nothing under is the resource that is not
    // there: the same request, one error class along.
    let mut never_allocated = id.clone();
    never_allocated.pop();
    never_allocated.push(if id.ends_with('0') { '1' } else { '0' });
    for allocated in [never_allocated.as_str(), &format!("cf_{}", "0".repeat(27))] {
        for operation in ById::ALL {
            let answer = by_id(&router, operation, allocated, &update, &etag).await;
            assert_refusal(
                &answer,
                404,
                ENTITY_NOT_FOUND,
                CONNECTION_FUNCTION_NOT_FOUND_SENTENCE,
                &format!("an id of the minted shape nothing holds at {operation:?}"),
            );
        }
    }

    // The control: the connection function that IS there still stands at the version the
    // create minted, so nothing above reached the store.
    let described = describe_connection_function(&router, &id, None).await;
    assert_eq!(
        described.status, 200,
        "the connection function under test must still be readable, got {} with {}",
        described.status, described.raw
    );
    assert_eq!(
        described.header("etag"),
        etag,
        "a refused call must not spend the version token, got {}",
        described.raw
    );
    // And the one identifier the surface DOES read is served: the id the create minted.
    let tested = test_connection_function(
        &router,
        &id,
        None,
        CONNECTION_OBJECT.as_bytes(),
        &etag,
    )
    .await;
    assert_eq!(
        tested.status, 200,
        "the minted id must be served, got {} with {}",
        tested.status, tested.raw
    );
}

// ---------------------------------------------------------------------------
// The key value store name label
// ---------------------------------------------------------------------------

/// Which operation addressed by the store's `Name` label a row drives.
#[derive(Debug, Clone, Copy)]
enum ByName {
    Describe,
    Update,
    Delete,
}

impl ByName {
    const ALL: [Self; 3] = [Self::Describe, Self::Update, Self::Delete];
}

/// Drive `operation` against the name LABEL `label`, carrying `token` as the `If-Match` the
/// mutations require.
async fn by_name(
    router: &MultiServiceRouter,
    operation: ByName,
    label: &str,
    token: &str,
) -> Answer {
    match operation {
        ByName::Describe => describe_key_value_store(router, label).await,
        ByName::Update => {
            update_key_value_store(router, label, "a comment nothing receives", Some(token)).await
        }
        ByName::Delete => delete_key_value_store(router, label, Some(token)).await,
    }
}

/// The name in a key value store's path is read as a URI path label: a label this API can
/// read is resolved against the store, so one no store is held under is the absent store —
/// whatever its length and whichever characters a store name may not carry — while a label
/// carrying a character the URI itself reserves is a parameter this API cannot read. The
/// store that IS there is served throughout and survives every refusal.
#[tokio::test]
async fn a_key_value_store_name_label_is_read_as_a_path_label() {
    let router = emulator();
    let present = StoreCreate {
        case: "the store that exists",
        name: "present_store".to_string(),
        comment: Some("the stored comment".to_string()),
        tags: Vec::new(),
    };
    let created = create_key_value_store(&router, &present.xml()).await;
    assert_eq!(
        created.status, 201,
        "the store under test must be created, got {} with {}",
        created.status, created.raw
    );
    let etag = created.header("etag").to_string();

    // Rows the API can read, so each is a store that is not there. They walk both sides of
    // the modelled constraint on the label (`KeyValueStoreName`, length 1..64 over
    // `[a-zA-Z0-9-_]`): names inside it that name nothing, a name at its longest, one
    // character past it, far past it, and labels carrying the characters a URI leaves
    // unreserved that the store name constraint does not admit (`.` and `~`).
    let absent: [(&str, String); 9] = [
        ("a name never created", "absent_store".to_string()),
        (
            "the stored name in another case",
            "PRESENT_STORE".to_string(),
        ),
        ("a prefix of the stored name", "present".to_string()),
        ("a one-character name", "a".to_string()),
        ("the longest name the model admits", "z".repeat(64)),
        (
            "one character past the modelled length",
            "z".repeat(65),
        ),
        ("far past the modelled length", "z".repeat(200)),
        (
            "a dot, which the name constraint excludes and a URI leaves unreserved",
            "orders.by.region".to_string(),
        ),
        (
            "a tilde, which the name constraint excludes and a URI leaves unreserved",
            "orders~by~region".to_string(),
        ),
    ];
    for (case, label) in &absent {
        for operation in ByName::ALL {
            let answer = by_name(&router, operation, label, &etag).await;
            assert_refusal(
                &answer,
                404,
                ENTITY_NOT_FOUND,
                STORE_NOT_FOUND_SENTENCE,
                &format!("{case} at {operation:?} ({label:?})"),
            );
        }
    }

    // Rows carrying a character the URI itself reserves, written as a client has to write it
    // in a path segment — raw where the character may travel raw, percent-encoded where it
    // may not. Each is a parameter this API cannot read.
    let unreadable: [(&str, &str); 8] = [
        ("an exclamation mark, a sub-delimiter", "orders!region"),
        ("a plus sign, a sub-delimiter", "orders+region"),
        ("a comma, a sub-delimiter", "orders,region"),
        ("an equals sign, a sub-delimiter", "orders=region"),
        ("a colon, a generic delimiter", "orders:region"),
        ("an at sign, a generic delimiter", "orders@region"),
        ("a space, which may not travel raw", "orders%20region"),
        ("a percent sign, which may not travel raw", "orders%25region"),
    ];
    for (case, label) in unreadable {
        for operation in ByName::ALL {
            let answer = by_name(&router, operation, label, &etag).await;
            assert_refusal(
                &answer,
                400,
                INVALID_ARGUMENT,
                UNREADABLE_PARAMETER_SENTENCE,
                &format!("{case} at {operation:?} ({label:?})"),
            );
        }
    }

    // The control: the store that IS there is still served at the version it holds, so every
    // refusal above left it alone — and the label that names it is read.
    let described = describe_key_value_store(&router, &present.name).await;
    assert_eq!(
        described.status, 200,
        "the store under test must still be readable, got {} with {}",
        described.status, described.raw
    );
    assert_eq!(
        described.header("etag"),
        etag,
        "a refused call must not spend the version token, got {}",
        described.raw
    );
}

// ---------------------------------------------------------------------------
// The distribution tenant name
// ---------------------------------------------------------------------------

/// The `CreateDistributionTenantRequest` document for `name`, claiming `domain`.
fn tenant_create_xml(distribution_id: &str, name: &str, domain: &str) -> String {
    format!(
        "<CreateDistributionTenantRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <DistributionId>{}</DistributionId><Name>{}</Name>\
         <Domains><member><Domain>{}</Domain></member></Domains>\
         <Parameters><member><Name>tenantName</Name><Value>acme</Value></member></Parameters>\
         {}</CreateDistributionTenantRequest>",
        escape(distribution_id),
        escape(name),
        escape(domain),
        managed_certificate_request()
    )
}

/// A tenant `Name` outside the form this API publishes for one is refused as an identifier
/// the API cannot read, naming the member — on both sides of the form's length bounds and for
/// every character class it excludes — while a name inside the form is created. Nothing a
/// refused create carried is stored, which the domain it claimed proves: a later create
/// claims the same domain.
#[tokio::test]
async fn a_tenant_name_outside_the_published_form_is_refused_as_a_bad_argument() {
    let router = emulator();
    let distribution_id = multi_tenant_distribution(&router, "ref-tenant-name-form").await;

    // `CreateDistributionTenant$Name` is `pattern ^[a-zA-Z0-9][a-zA-Z0-9-.]{1,126}[a-zA-Z0-9]$`
    // (`smithy_query(query="operation",operation="CreateDistributionTenant")`): 3..=128
    // characters, alphanumeric at both ends, with `-` and `.` admitted inside. The rows walk
    // one character short of the minimum, one past the maximum, each end carrying a character
    // the form admits only inside, and the character classes it excludes everywhere.
    let refused: [(&str, String); 9] = [
        ("one character short of the minimum", "ab".to_string()),
        (
            "one character past the maximum",
            format!("a{}9", "n".repeat(127)),
        ),
        ("a leading dash", "-tenant".to_string()),
        ("a leading dot", ".tenant".to_string()),
        ("a trailing dash", "tenant-".to_string()),
        ("a trailing dot", "tenant.".to_string()),
        ("an underscore, which the form excludes", "under_score".to_string()),
        ("a space, which the form excludes", "two words".to_string()),
        ("a non-ASCII letter, which the form excludes", "naïve".to_string()),
    ];
    let domain = "claimed.example.com";
    for (case, name) in &refused {
        let answer =
            create_distribution_tenant(&router, &tenant_create_xml(&distribution_id, name, domain))
                .await;
        assert_refusal(
            &answer,
            400,
            INVALID_ARGUMENT,
            TENANT_NAME_FORMAT_SENTENCE,
            &format!("{case} ({name:?})"),
        );
    }

    // Both published bounds of the form are names the create READS, and the first of them
    // claims the very domain every refusal above named — which it could not, had a refused
    // create stored anything.
    let accepted: [(&str, String); 3] = [
        ("the shortest name the form admits", "a1b".to_string()),
        (
            "the longest name the form admits",
            format!("a{}9", "n".repeat(126)),
        ),
        (
            "a name carrying both characters the form admits inside",
            "a-tenant.name9".to_string(),
        ),
    ];
    for (index, (case, name)) in accepted.iter().enumerate() {
        let claimed = match index {
            0 => domain.to_string(),
            _ => format!("tenant-{index}.example.com"),
        };
        let answer = create_distribution_tenant(
            &router,
            &tenant_create_xml(&distribution_id, name, &claimed),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case}: expected HTTP 201 for {name:?}, got {} with {}",
            answer.status, answer.raw
        );
        let stored = answer
            .root()
            .text_at("Name")
            .unwrap_or_else(|| panic!("case {case}: the created tenant reports no Name"));
        assert_eq!(
            stored, name,
            "case {case}: the created tenant must carry the name submitted, got {stored:?}"
        );
    }
}
