// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a bad argument earns, end to end over HTTP: the code and the sentence are what a
//! client branches on, so each of them has to name the cause the caller actually has to fix.
//!
//! Three rules, each read over a table that spans what it generalises over:
//!
//! * a page size a listing's `MaxItems` cannot take — because the value is outside the `@range`
//!   that parameter declares as much as because its integer type cannot read it — is the
//!   PAGE-SIZE rule, the modelled `InvalidArgument` (400) under the one sentence this API states
//!   that constraint in, rather than a request document the API could not read;
//! * an ARN submitted where a key value store association's belongs is read against the FORM this
//!   API publishes for a store ARN before it is resolved: a value outside that form is refused as
//!   the invalid parameter it carries, naming the member, while a well-formed ARN the account
//!   holds no store under is the store reported absent — the two are not interchangeable, since
//!   only the second is fixed by creating the store;
//! * the value set an enum refusal lists is a property of the ENUM the member targets rather than
//!   of the request, so it is listed in the order this service publishes that enum's values,
//!   whichever member carried the value and wherever in the document it travelled.
//!
//! Beside them, the listing the first rule is read through is exercised for what it REPORTS: the
//! alias associations of this account's standard distributions that overlap the alias asked
//! about, one page at a time, for an alias this account's own records cover.
//!
//! The wire harness, the configuration bodies and the create helpers are the crate's own, reused
//! rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::connection_function_lifecycle::{
    create_connection_function, key_value_store_arn, Create as ConnectionCreate,
};
use crate::distribution_lifecycle::{
    call, config, create_distribution, emulator, Answer, ACCOUNT_ID, API_VERSION,
};
use crate::function_lifecycle::{create_function, Create as FunctionCreate};
use crate::lambda_edge_association::{
    create_distribution_with_tags, config_xml, Association, Behavior,
};

/// The modelled error every listing of this API declares for an argument it cannot use.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The code this API answers a request document it cannot read with, which a value outside an
/// enum's set makes of the request.
const MALFORMED_XML: &str = "MalformedXML";

/// The one sentence this API states the page-size constraint in, written out here rather than
/// read off the crate under test: the WORDING is what these rows are held to.
const MAX_ITEMS_INVALID: &str = "MaxItems must be a non-zero positive integer.";

/// The sentence a parameter this API could not READ is refused with, naming the member the value
/// arrived in — the fixed head, then the parameter.
const INVALID_PARAMETER: &str = "Invalid parameter received. KeyValueStoreAssociationArn";

/// The value set a Lambda@Edge association's `EventType` admits, in the order this service
/// publishes it — the four values `smithy_query(query="shape",shape="EventType")` reports, which
/// the schema declares in the order `viewer-request, viewer-response, origin-request,
/// origin-response`.
const EVENT_TYPE_SET: &str = "[origin-response, origin-request, viewer-request, viewer-response]";

/// The runtime every function this suite creates names, one of the two the modelled
/// `FunctionRuntime` enum admits.
const RUNTIME: &str = "cloudfront-js-2.0";

/// `GET /2020-05-31/conflicting-alias`, naming `alias` and `distribution_id`, with the raw
/// `MaxItems` and `Marker` query values a row supplies and nothing at all where it supplies none.
///
/// `pub(crate)`: [`crate::conflicting_alias_listing_reads_alias_control`] reads the same listing,
/// so the request is built in ONE place rather than copied.
pub(crate) async fn list_conflicting_aliases(
    router: &MultiServiceRouter,
    alias: &str,
    distribution_id: &str,
    max_items: Option<&str>,
    marker: Option<&str>,
) -> Answer {
    let mut uri = format!(
        "/{API_VERSION}/conflicting-alias?Alias={alias}&DistributionId={distribution_id}"
    );
    if let Some(max_items) = max_items {
        uri.push_str(&format!("&MaxItems={max_items}"));
    }
    if let Some(marker) = marker {
        uri.push_str(&format!("&Marker={marker}"));
    }
    call(router, "GET", &uri, None, None).await
}

/// `GET /2020-05-31/public-key` with the raw `MaxItems` query value `max_items` — a listing whose
/// own `MaxItems` declares NO range, which is what makes it this rule's control.
async fn list_public_keys(router: &MultiServiceRouter, max_items: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/public-key?MaxItems={max_items}"),
        None,
        None,
    )
    .await
}

/// Create a distribution holding `aliases` and answer the id its create minted.
///
/// `pub(crate)` for the same reason [`list_conflicting_aliases`] is.
pub(crate) async fn distribution_holding(
    router: &MultiServiceRouter,
    reference: &str,
    aliases: &[&str],
) -> String {
    let configuration = crate::distribution_lifecycle::Config {
        aliases: aliases.iter().map(|alias| (*alias).to_string()).collect(),
        ..config("a distribution of this account", reference)
    };
    let created = create_distribution(router, &configuration.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreateDistribution for {reference}, got {} with {}",
        created.status, created.raw
    );
    created
        .root()
        .find_text("Id")
        .unwrap_or_else(|| panic!("a created distribution carries an Id: {}", created.raw))
        .to_string()
}

/// Assert `answer` is a refusal carrying `code` and exactly `message`.
fn assert_refusal(answer: &Answer, case: &str, status: u16, code: &str, message: &str) {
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
    let stated = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        stated, message,
        "case {case}: expected {message:?}, got {stated:?}"
    );
}

/// RULE: a page size a listing's `MaxItems` cannot take is the page-size rule — the modelled
/// `InvalidArgument` (400) under this API's one sentence for that constraint — whether the value
/// is outside the `@range` the parameter declares (which the request boundary reads, before the
/// handler) or no page at all (which the handler reads). A value the parameter CAN take is served.
///
/// The rows span what the rule generalises over: how far past the declared bound the value sits
/// (one past it, ten times it, and the widest an `int` carries), which side of the parameter it
/// breaks (a negative size, which no bound of the model states), and the values at and inside the
/// bound. `ListConflictingAliases` is the listing whose `MaxItems` targets a bounded integer
/// (`listConflictingAliasesMaxItemsInteger`, `@range` max 100 —
/// `smithy_query(query="operation",operation="ListConflictingAliases")`), and the control is a
/// listing whose own `MaxItems` declares no range at all (`ListPublicKeys`), where the same value
/// names a page the service serves: the bound is the PARAMETER's, not this service's.
#[tokio::test]
async fn a_page_size_its_parameter_cannot_take_is_the_page_size_rule() {
    let router = emulator();
    let held = distribution_holding(&router, "page-size-bound", &["cdn.example.com"]).await;

    // (case, the raw `MaxItems` submitted)
    let refused: [(&str, &str); 4] = [
        ("one past the declared bound", "101"),
        ("ten times the declared bound", "1000"),
        ("the widest value an int carries", "2147483647"),
        ("a negative page size", "-1"),
    ];
    for (case, max_items) in refused {
        let answer =
            list_conflicting_aliases(&router, "cdn.example.com", &held, Some(max_items), None).await;
        assert_refusal(
            &answer,
            &format!("{case} (MaxItems {max_items:?})"),
            400,
            INVALID_ARGUMENT,
            MAX_ITEMS_INVALID,
        );
    }

    // The values the parameter does take, at the bound and inside it, and the request that names
    // none at all: each is SERVED.
    for (case, max_items) in [
        ("at the declared bound", Some("100")),
        ("one inside the bound", Some("1")),
        ("no page size at all", None),
    ] {
        let answer =
            list_conflicting_aliases(&router, "cdn.example.com", &held, max_items, None).await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected the listing to be served, got {} with {}",
            answer.status, answer.raw
        );
    }

    // The control: the same out-of-range value on a listing whose `MaxItems` declares no range is
    // a page size that listing serves, so nothing here refuses a value for this service's own
    // ceiling.
    let unbounded = list_public_keys(&router, "101").await;
    assert_eq!(
        unbounded.status, 200,
        "case a listing whose MaxItems declares no range: expected it to be served, got {} with {}",
        unbounded.status, unbounded.raw
    );
}

/// RULE: `ListConflictingAliases` reports the alias associations of this account's STANDARD
/// distributions that conflict with the alias asked about — the same name, and a wildcard
/// alternate domain name on either side of the overlap — read from the stored distributions, one
/// page at a time, with the distribution and account ids of this account's own records reported
/// whole.
#[tokio::test]
async fn the_conflicting_alias_listing_reports_the_overlapping_associations() {
    let router = emulator();
    let exact = distribution_holding(&router, "conflicts-exact", &["www.example.com"]).await;
    let wildcard = distribution_holding(&router, "conflicts-wildcard", &["*.example.com"]).await;
    let elsewhere = distribution_holding(&router, "conflicts-elsewhere", &["cdn.example.org"]).await;

    // Every conflict of `www.example.com`: the name itself and the wildcard that covers it, each
    // naming the distribution that holds it. The distribution asked about is the one this account
    // uses to prove it controls the name, and its own association is a conflict like any other.
    let listed = list_conflicting_aliases(&router, "www.example.com", &exact, None, None).await;
    assert_eq!(
        listed.status, 200,
        "expected the listing to be served, got {} with {}",
        listed.status, listed.raw
    );
    let list = listed
        .root()
        .descendant("ConflictingAliasesList")
        .unwrap_or_else(|| panic!("the listing answers with a ConflictingAliasesList: {}", listed.raw));
    let reported: Vec<(String, String, String)> = list
        .at("Items")
        .map(|items| {
            items
                .children_named("ConflictingAlias")
                .into_iter()
                .map(|conflict| {
                    (
                        conflict.text_at("Alias").unwrap_or_default().to_string(),
                        conflict
                            .text_at("DistributionId")
                            .unwrap_or_default()
                            .to_string(),
                        conflict.text_at("AccountId").unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let expected = vec![
        (
            "*.example.com".to_string(),
            wildcard.clone(),
            ACCOUNT_ID.to_string(),
        ),
        (
            "www.example.com".to_string(),
            exact.clone(),
            ACCOUNT_ID.to_string(),
        ),
    ];
    assert_eq!(
        reported, expected,
        "case the conflicts of www.example.com: expected {expected:?}, got {reported:?}"
    );
    assert_eq!(
        list.text_at("Quantity"),
        Some("2"),
        "case the conflicts of www.example.com: expected the quantity to be the length of Items, \
         got {}",
        listed.raw
    );
    assert!(
        !listed.raw.contains(elsewhere.as_str()),
        "case the conflicts of www.example.com: a distribution holding no conflicting alias must \
         not be reported, got {}",
        listed.raw
    );

    // One page at a time: a page that leaves conflicts behind names where it ended, and the next
    // page resumes after it, so the pages enumerate every association exactly once.
    let first = list_conflicting_aliases(&router, "www.example.com", &exact, Some("1"), None).await;
    let first_list = first
        .root()
        .descendant("ConflictingAliasesList")
        .unwrap_or_else(|| panic!("the listing answers with a ConflictingAliasesList: {}", first.raw));
    assert_eq!(
        first_list.text_at("Quantity"),
        Some("1"),
        "case the first page of one: expected one conflict, got {}",
        first.raw
    );
    let marker = first_list
        .text_at("NextMarker")
        .unwrap_or_else(|| panic!("a page that left conflicts behind names one: {}", first.raw))
        .to_string();
    let second = list_conflicting_aliases(
        &router,
        "www.example.com",
        &exact,
        Some("1"),
        Some(&marker.replace('|', "%7C").replace('*', "%2A")),
    )
    .await;
    let second_list = second
        .root()
        .descendant("ConflictingAliasesList")
        .unwrap_or_else(|| panic!("the listing answers with a ConflictingAliasesList: {}", second.raw));
    assert_eq!(
        second_list.text_at("Items/ConflictingAlias/Alias"),
        Some("www.example.com"),
        "case the second page: expected the association the first page stopped before, got {}",
        second.raw
    );
    assert!(
        second_list.at("NextMarker").is_none(),
        "case the second page: a page that ends the list names no resume point, got {}",
        second.raw
    );

    // An alias this account has shown no control of is refused rather than served as an empty
    // page: the conflicts of an alias are reported only to a caller whose own records cover it.
    let none = list_conflicting_aliases(&router, "nothing.example.net", &exact, None, None).await;
    assert_refusal(
        &none,
        "an alias no record of this account covers",
        400,
        INVALID_ARGUMENT,
        "The parameter CNAME contains one or more parameters that are not valid.",
    );

    // And a distribution this account does not hold is the distribution that is absent, under the
    // one not-found code this operation models.
    let absent = list_conflicting_aliases(&router, "www.example.com", "E3ABSENTABSENT", None, None)
        .await;
    assert_refusal(
        &absent,
        "a distribution id this account holds nothing under",
        404,
        "NoSuchDistribution",
        "The specified distribution does not exist.",
    );
}

/// One `CreateConnectionFunction` naming `arn`.
fn connection_create(case: &'static str, name: &str, arn: &str) -> ConnectionCreate {
    ConnectionCreate {
        case,
        name: name.to_string(),
        comment: "reads a key value store".to_string(),
        runtime: RUNTIME,
        code: b"f".to_vec(),
        associations: vec![arn.to_string()],
        tags: Vec::new(),
    }
}

/// One `CreateFunction` naming `arn`.
fn function_create(case: &'static str, name: &str, arn: &str) -> FunctionCreate {
    FunctionCreate {
        case,
        name: name.to_string(),
        comment: "reads a key value store".to_string(),
        runtime: RUNTIME,
        code: b"f".to_vec(),
        associations: vec![arn.to_string()],
        tags: Vec::new(),
    }
}

/// RULE: a `KeyValueStoreAssociation$KeyValueStoreARN` is read against the FORM this API publishes
/// for a store ARN — this partition, this service's ARN namespace, no region, an account id, the
/// store resource type, over the generated id that type keys its stores by — BEFORE it is
/// resolved. A value outside that form names no store and never could, so it is refused as the
/// invalid parameter it carries, naming the member; a value of that form the account holds no
/// store under is the store reported absent, which is the refusal a caller fixes by creating it.
///
/// The rows span what the form generalises over — the partition, the account segment and the
/// identifier's own form — and each stays inside the member's published `@pattern`
/// `^arn:aws(-[a-z]+)*:cloudfront::[0-9]{12}:key-value-store\/[0-9a-fA-F-]{36}$` and its
/// `length 0..90` (`smithy_query(query="shape",shape="KeyValueStoreAssociation")`), so every one
/// of them reaches this rule rather than the request boundary's own constraint check. Both
/// payloads that carry a `FunctionConfig` are driven, since the shape and the member are the same.
#[tokio::test]
async fn an_association_arn_outside_the_published_form_names_the_parameter() {
    let router = emulator();
    let held = key_value_store_arn(&router, "the_store_this_account_holds").await;

    // (case, the ARN submitted, the refusal it earns)
    let rows: Vec<(&'static str, String, String)> = vec![
        (
            "a partition this API does not serve",
            format!(
                "arn:aws-abcd:cloudfront::{ACCOUNT_ID}:key-value-store/\
                 0f0e0d0c-0b0a-4909-8807-060504030201"
            ),
            INVALID_PARAMETER.to_string(),
        ),
        (
            "another published partition",
            format!(
                "arn:aws-cn:cloudfront::{ACCOUNT_ID}:key-value-store/\
                 0f0e0d0c-0b0a-4909-8807-060504030201"
            ),
            INVALID_PARAMETER.to_string(),
        ),
        (
            "an identifier of the right width that is no generated store id",
            format!(
                "arn:aws:cloudfront::{ACCOUNT_ID}:key-value-store/\
                 0f0e0d0c0b0a49098807060504030201aaaa"
            ),
            INVALID_PARAMETER.to_string(),
        ),
        (
            "an identifier written in the hex alphabet's upper case",
            format!(
                "arn:aws:cloudfront::{ACCOUNT_ID}:key-value-store/\
                 0F0E0D0C-0B0A-4909-8807-060504030201"
            ),
            INVALID_PARAMETER.to_string(),
        ),
        (
            "an ARN of this API's own form that no store answers to",
            format!(
                "arn:aws:cloudfront::{ACCOUNT_ID}:key-value-store/\
                 0f0e0d0c-0b0a-4909-8807-060504030201"
            ),
            format!(
                "The parameter KeyValueStoreAssociationArn is invalid; \
                 arn:aws:cloudfront::{ACCOUNT_ID}:key-value-store/\
                 0f0e0d0c-0b0a-4909-8807-060504030201 was not found."
            ),
        ),
    ];

    for (index, (case, arn, expected)) in rows.iter().enumerate() {
        let connection = connection_create(case, &format!("connection_{index}"), arn);
        assert_refusal(
            &create_connection_function(&router, &connection.xml()).await,
            &format!("CreateConnectionFunction with {case} ({arn})"),
            400,
            INVALID_ARGUMENT,
            expected,
        );
        let function = function_create(case, &format!("function_{index}"), arn);
        assert_refusal(
            &create_function(&router, &function.xml()).await,
            &format!("CreateFunction with {case} ({arn})"),
            400,
            INVALID_ARGUMENT,
            expected,
        );
    }

    // The control both halves of the rule stop at: the ARN of a store this account really holds
    // is accepted on either payload.
    let accepted = connection_create("the store this account holds", "connection_held", &held);
    assert_eq!(
        create_connection_function(&router, &accepted.xml())
            .await
            .status,
        201,
        "case the ARN of a store this account holds: expected CreateConnectionFunction to accept it"
    );
    let accepted = function_create("the store this account holds", "function_held", &held);
    assert_eq!(
        create_function(&router, &accepted.xml()).await.status,
        201,
        "case the ARN of a store this account holds: expected CreateFunction to accept it"
    );
}

/// RULE: the value set an enum refusal lists is a property of the ENUM the member targets rather
/// than of the request, so this service lists it in the order it publishes that enum's values —
/// for `EventType` the origin-facing events first, the response of each pair before its request —
/// whichever value broke it, whichever cache behaviour carried it and whichever create submitted
/// the document.
///
/// The rows span what the rule generalises over: the VALUE outside the set (a value of the right
/// words joined the wrong way, one recased, one of another member's set and the empty value), the
/// cache behaviour the association travelled in (the default one and an ordered one) and the
/// create that submitted it (`CreateDistribution` and `CreateDistributionWithTags`, whose
/// documents nest the member one element deeper).
#[tokio::test]
async fn an_enum_refusal_lists_the_value_set_this_api_publishes() {
    let router = emulator();
    // A published Lambda@Edge function version, so no row is refused for its ARN instead.
    const PUBLISHED: &str = "arn:aws:lambda:us-east-1:000000000000:function:edge:1";

    let values: [(&str, &str); 4] = [
        ("the set's words joined the wrong way", "origin_request"),
        ("a value of the set, recased", "ORIGIN-REQUEST"),
        ("a value of another member's set", "cloudfront-js-2.0"),
        ("a value of the set with a separator appended", "viewer-request-"),
    ];

    for (case, value) in values {
        for behavior in [Behavior::Default, Behavior::Ordered] {
            let association = Association {
                arn: PUBLISHED,
                event_type: value,
            };
            let document = config_xml(
                &format!("enum-order-{value}-{behavior:?}"),
                behavior,
                std::slice::from_ref(&association),
            );
            for (path, answer) in [
                (
                    "CreateDistribution",
                    create_distribution(&router, &document).await,
                ),
                (
                    "CreateDistributionWithTags",
                    create_distribution_with_tags(&router, &document).await,
                ),
            ] {
                let case = format!("{path} with {case} ({value:?}) on {behavior:?}");
                assert_eq!(
                    answer.status, 400,
                    "case {case}: expected HTTP 400, got {} with {}",
                    answer.status, answer.raw
                );
                assert_eq!(
                    answer.error_code(),
                    MALFORMED_XML,
                    "case {case}: expected {MALFORMED_XML}, got {:?} with {}",
                    answer.error_code(),
                    answer.raw
                );
                let message = answer.root().find_text("Message").unwrap_or_default();
                assert!(
                    message.ends_with(EVENT_TYPE_SET),
                    "case {case}: expected the refusal to end with the value set \
                     {EVENT_TYPE_SET}, got {message:?}"
                );
                assert!(
                    message.contains("eventType"),
                    "case {case}: expected the refusal to name the member, got {message:?}"
                );
            }
        }
    }
}
