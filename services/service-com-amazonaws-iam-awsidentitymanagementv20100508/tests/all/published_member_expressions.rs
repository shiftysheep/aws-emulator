// SPDX-License-Identifier: CC0-1.0

//! What a constraint clause of this service QUOTES — the expression, the admissible set and the
//! value — for the members whose published form is not the shared reading of the model's own
//! text, end to end over the awsQuery wire.
//!
//! The rules under test:
//!
//! 1. a `@pattern` requirement quotes the expression AWS publishes FOR THAT MEMBER. This model
//!    declares one character class on the shapes of several classes — a certificate body, a
//!    password, a policy document, a private key, all
//!    `^[\u0009\u000A\u000D\u0020-\u00FF]+$` (`smithy_query(query="shape",
//!    shape="privateKeyType,policyDocumentType")`) — and AWS publishes a different class for
//!    some of them, so the member a clause names is what says which. The private key a SAML
//!    provider decrypts assertions with publishes the printable ASCII range and everything from
//!    the first C1 character upwards; a policy document publishes the printable ASCII range and
//!    the printable half of Latin-1, the control band between them left out. A member AWS
//!    publishes nothing of its own for keeps the shared reading — the model's text without the
//!    pair of anchors it writes around a whole-value expression — except where the whole
//!    expression is published as declared, which `ownerIdType` is;
//! 2. a member whose clause QUOTES the value the request submitted keeps that value half AND
//!    gets the published expression in its requirement half, because what is published belongs
//!    to the member and not to which half carries the value;
//! 3. a member whose refusal states EVERY constraint its value broke is stated with one clause
//!    each, the FORM before the BOUND — where every other member's refusal states the bound
//!    alone;
//! 4. the CLASS the service holds such a value to is applied, so a value the declared
//!    expression admits and the class refuses is answered as invalid input rather than reaching
//!    a handler.
//!
//! Every refusal is HTTP 400 under the one code this service names an input refusal with.
//!
//! The rows differ along what the rules generalise over: which member carries the value (a SAML
//! provider's private key, a delegation listing's owner handle, either simulation's
//! resource-based policy), which operation takes it (a create and an update of a provider, a
//! read, both simulations), which cell of the published class the value misses (a character
//! above it, the one control character between its two ranges, a character inside it) and which
//! constraint the value broke.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, `Message`). The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use crate::role_lifecycle::{borrowed, param};
use crate::saml_private_key_form::a_private_key;
use crate::saml_providers::{metadata_document, MetadataForm};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The ONE code this service answers every refusal of a request's input under, written out
/// rather than read from the implementation.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// The class AWS publishes for the private key a SAML provider decrypts assertions with: the
/// three whitespace characters its shape names, the printable ASCII range, and everything from
/// the first C1 character upwards — so the one character of the declared range left out of it
/// is the delete character.
const PUBLISHED_PRIVATE_KEY_CLASS: &str = r"[\u0009\u000A\u000D\u0020-\u007E\u0080-\u00FF]+";

/// The class AWS publishes for a policy document: the same three whitespace characters, the
/// printable ASCII range, and the printable half of Latin-1 — the whole control band between
/// the two printable ranges left out.
const PUBLISHED_POLICY_DOCUMENT_CLASS: &str =
    r"[\u0009\u000A\u000D\u0020-\u007E\u00A1-\u00FF]+";

/// `ownerIdType`'s expression as AWS publishes it: exactly as the model declares it, the pair of
/// anchors included (`smithy_query(query="shape", shape="ownerIdType")`).
const PUBLISHED_OWNER_ID_EXPRESSION: &str = r"^[a-zA-Z0-9:/+=,.@_-]+$";

/// The published maximum of a policy document (`policyDocumentType`, len 1..131072).
const MAX_POLICY_DOCUMENT: usize = 131_072;

/// The separator the framework's envelope writes between two clauses, read back off a refusal
/// that carries two rather than spelled from a guess.
const CLAUSE_SEPARATOR: &str = "; ";

/// The envelope AWS states `clauses` in.
fn envelope(clauses: &[String]) -> String {
    let count = clauses.len();
    let word = if count == 1 { "error" } else { "errors" };
    format!(
        "{count} validation {word} detected: {}",
        clauses.join(CLAUSE_SEPARATOR)
    )
}

/// The clause for a value the refusal does NOT state: the member and the requirement alone.
fn without_the_value(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The clause for a value the refusal DOES state.
fn with_the_value(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern` clause, quoting `expression`.
fn pattern_requirement(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// A SAML metadata document inside `SAMLMetadataDocumentType`'s published length, so a row about
/// the private key is not also a row about the document.
fn a_metadata_document(name: &str) -> String {
    metadata_document(
        MetadataForm::Entity,
        &format!("https://idp.example.com/{name}"),
        None,
    )
}

/// One row: the case, the call to make and the whole message its refusal must carry.
struct Row {
    case: String,
    action: &'static str,
    params: Vec<(String, String)>,
    expected: String,
}

/// Assert `row` is refused 400 under the one input-refusal code with exactly the message it
/// states.
async fn assert_refused(router: &smithy_server_runtime::MultiServiceRouter, row: Row) {
    let Row {
        case,
        action,
        params,
        expected,
    } = row;
    let (status, body) = call(router, action, &borrowed(&params)).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status}: {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, VALUE_REFUSAL_CODE,
        "case {case:?}: expected the code {VALUE_REFUSAL_CODE:?}, got {code:?}"
    );
    let message = element(&body, "Message");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// The `CreateSAMLProvider` parameters carrying `key` in `AddPrivateKey`.
fn create_provider(name: &str, key: &str) -> Vec<(String, String)> {
    vec![
        param("Name", name),
        param("SAMLMetadataDocument", &a_metadata_document(name)),
        param("AddPrivateKey", key),
    ]
}

/// The `SimulateCustomPolicy` parameters carrying `document` in `ResourcePolicy`.
fn simulate_custom(document: &str) -> Vec<(String, String)> {
    vec![
        param(
            "PolicyInputList.member.1",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        ),
        param("ActionNames.member.1", "s3:GetObject"),
        param("ResourcePolicy", document),
    ]
}

/// The `SimulatePrincipalPolicy` parameters carrying `document` in `ResourcePolicy`.
fn simulate_principal(document: &str) -> Vec<(String, String)> {
    vec![
        param(
            "PolicySourceArn",
            &format!("arn:aws:iam::{}:role/a-role-not-held", account_id()),
        ),
        param("ActionNames.member.1", "s3:GetObject"),
        param("ResourcePolicy", document),
    ]
}

/// RULES 1, 2 and 3: the clause quotes the expression AWS publishes for the MEMBER, keeps the
/// value half only where that member's clause carries one, and states every constraint the
/// value broke for the member whose refusal does.
#[tokio::test]
async fn a_clause_quotes_the_expression_published_for_its_member() {
    let router = router();

    // A character above the whole declared range, so the member's own `@pattern` is what
    // refuses it — and the expression the clause quotes is still the published one.
    let above_the_range = format!("{}\u{0100}", a_private_key());
    // A document past the published maximum, whose clause quotes the whole document.
    let over_long_document = "{".repeat(MAX_POLICY_DOCUMENT + 1);
    // A handle inside `ownerIdType`'s published length (20..2048) carrying one character its
    // alphabet does not admit, so the alphabet is the only thing it breaks.
    let off_alphabet_owner = format!("arn:aws:iam::{}:user/a user", account_id());

    let rows = vec![
        // RULE 1: the private key's own published class, on the create of a provider...
        Row {
            case: "a private key carrying a character above the declared range".to_string(),
            action: "CreateSAMLProvider",
            params: create_provider("PublishedClassProbe", &above_the_range),
            expected: envelope(&[without_the_value(
                "addPrivateKey",
                &pattern_requirement(PUBLISHED_PRIVATE_KEY_CLASS),
            )]),
        },
        // ...and on the UPDATE, so the published class belongs to the member rather than to
        // one operation. The provider the ARN names is not held, because the refusal is
        // stated before anything is looked up.
        Row {
            case: "the same key on the update of a provider".to_string(),
            action: "UpdateSAMLProvider",
            params: vec![
                param(
                    "SAMLProviderArn",
                    &format!("arn:aws:iam::{}:saml-provider/NotHeld", account_id()),
                ),
                param("AddPrivateKey", &above_the_range),
            ],
            expected: envelope(&[without_the_value(
                "addPrivateKey",
                &pattern_requirement(PUBLISHED_PRIVATE_KEY_CLASS),
            )]),
        },
        // RULE 1, the opt-out: an expression this service publishes exactly as the model
        // declares it, the pair of anchors included.
        Row {
            case: "an owner handle outside its published alphabet".to_string(),
            action: "ListDelegationRequests",
            params: vec![param("OwnerId", &off_alphabet_owner)],
            expected: envelope(&[without_the_value(
                "ownerId",
                &pattern_requirement(PUBLISHED_OWNER_ID_EXPRESSION),
            )]),
        },
        // RULE 2: the member whose clause quotes the submitted value, on both simulations —
        // except past that member's own ceiling, where a value longer than the refusal echoes
        // is stated as the member and the requirement alone.
        Row {
            case: "a resource policy past the published maximum, on the custom simulation"
                .to_string(),
            action: "SimulateCustomPolicy",
            params: simulate_custom(&over_long_document),
            expected: envelope(&[without_the_value(
                "resourcePolicy",
                &format!("Member must have length less than or equal to {MAX_POLICY_DOCUMENT}"),
            )]),
        },
        Row {
            case: "the same document on the principal simulation".to_string(),
            action: "SimulatePrincipalPolicy",
            params: simulate_principal(&over_long_document),
            expected: envelope(&[without_the_value(
                "resourcePolicy",
                &format!("Member must have length less than or equal to {MAX_POLICY_DOCUMENT}"),
            )]),
        },
        // RULES 2 and 3 together: a document of NO characters is under the published minimum
        // AND outside the published class, and that member's refusal states both — the form
        // before the bound, each quoting the value the request carried.
        Row {
            case: "a resource policy of no characters at all".to_string(),
            action: "SimulatePrincipalPolicy",
            params: simulate_principal(""),
            expected: envelope(&[
                with_the_value(
                    "",
                    "resourcePolicy",
                    &pattern_requirement(PUBLISHED_POLICY_DOCUMENT_CLASS),
                ),
                with_the_value(
                    "",
                    "resourcePolicy",
                    "Member must have length greater than or equal to 1",
                ),
            ]),
        },
    ];

    for row in rows {
        assert_refused(&router, row).await;
    }
}

/// RULE 3's other half (the contrast): a member whose refusal states the BOUND alone is
/// unchanged — an empty entity name is under its minimum and outside its class, and one clause
/// is stated for it.
#[tokio::test]
async fn another_members_refusal_still_states_the_bound_alone() {
    let router = router();
    let (status, body) = call(
        &router,
        "CreateInstanceProfile",
        &[("InstanceProfileName", "")],
    )
    .await;
    assert_eq!(status, 400, "expected HTTP 400, got {status}: {body}");
    let message = element(&body, "Message");
    assert_eq!(
        message,
        envelope(&[without_the_value(
            "instanceProfileName",
            "Member must have length greater than or equal to 1",
        )]),
        "expected the bound alone, got {message:?}"
    );
}

/// RULE 4: the CLASS the service holds each of those values to is applied, so a value the
/// DECLARED expression admits and the class refuses is answered as invalid input — stated with
/// the published expression, exactly as a value outside the declared one is.
#[tokio::test]
async fn a_value_inside_the_declared_expression_and_outside_the_class_is_refused() {
    let router = router();

    // The delete character: inside the declared range for both members, outside the private
    // key's published class and outside a policy document's.
    let key_with_delete = format!("{}\u{007F}", a_private_key());
    // A C1 character: inside a private key's published class and outside a policy document's,
    // which is what shows the two classes are not one class.
    let document_with_c1 = "{\"Statement\":[]}\u{0090}".to_string();

    let rows = vec![
        Row {
            case: "a private key carrying the delete character".to_string(),
            action: "CreateSAMLProvider",
            params: create_provider("AppliedClassProbe", &key_with_delete),
            expected: envelope(&[without_the_value(
                "addPrivateKey",
                &pattern_requirement(PUBLISHED_PRIVATE_KEY_CLASS),
            )]),
        },
        Row {
            case: "a resource policy carrying a C1 character".to_string(),
            action: "SimulateCustomPolicy",
            params: simulate_custom(&document_with_c1),
            expected: envelope(&[with_the_value(
                &document_with_c1,
                "resourcePolicy",
                &pattern_requirement(PUBLISHED_POLICY_DOCUMENT_CLASS),
            )]),
        },
    ];
    for row in rows {
        assert_refused(&router, row).await;
    }

    // ...and the C1 character a private key's class DOES admit is not refused by it: the
    // request gets past the input plane and is answered by the operation's own reading of the
    // member, which is that the value is not a private key.
    let key_with_c1 = format!("{}\u{0090}", a_private_key());
    let params = create_provider("AdmittedClassProbe", &key_with_c1);
    let (status, body) = call(&router, "CreateSAMLProvider", &borrowed(&params)).await;
    assert_eq!(
        status, 400,
        "expected the key to be read rather than admitted, got {status}: {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "InvalidInput",
        "expected the operation's own modelled refusal, got {code:?}: {body}"
    );
    assert!(
        !body.contains("failed to satisfy constraint"),
        "a character the published class admits must earn no constraint clause, got {body}"
    );
}

/// RULE 1 (control): a value inside every published form of those members reaches the handler,
/// so none of the rules above is a blanket refusal of a member.
#[tokio::test]
async fn a_value_inside_every_published_form_reaches_the_handler() {
    let router = router();

    // A provider created with a key written in the published form, read back through the
    // reader of a provider: what the account holds is a provider with one key on file.
    let params = create_provider("PublishedFormHolder", &a_private_key());
    let (status, body) = call(&router, "CreateSAMLProvider", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "a key inside the published form must be taken, got {status}: {body}"
    );
    let arn = element(&body, "SAMLProviderArn");
    let (status, body) = call(&router, "GetSAMLProvider", &[("SAMLProviderArn", &arn)]).await;
    assert_eq!(
        status, 200,
        "expected the provider to be read back, got {status}: {body}"
    );
    assert!(
        body.contains("<KeyId>"),
        "expected the uploaded key to be reported, got {body}"
    );

    // An owner handle inside its published alphabet and at its published minimum length (20):
    // the listing answers over the account's delegation requests rather than refusing the
    // member.
    let handle = format!("arn:aws:iam::{}:root", account_id());
    assert!(
        handle.len() >= 20,
        "the handle must reach the published minimum length, got {handle:?}"
    );
    let (status, body) = call(&router, "ListDelegationRequests", &[("OwnerId", &handle)]).await;
    assert_eq!(
        status, 200,
        "a handle inside the published alphabet must reach the handler, got {status}: {body}"
    );
    assert!(
        !body.contains("failed to satisfy constraint"),
        "a handle inside the published alphabet must earn no constraint clause, got {body}"
    );

    // A resource policy written with the characters at each edge of the published class: the
    // simulation decides it rather than refusing the member. The caller and the resource are
    // named, which a simulation given a resource-based policy documents as required
    // (`SimulateCustomPolicy$CallerArn`).
    let caller = format!("arn:aws:iam::{}:user/a-caller", account_id());
    let document = format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Sid\":\"S\u{00A1}\u{00FF}\",\"Effect\":\"Allow\",\
         \"Principal\":{{\"AWS\":\"{caller}\"}},\"Action\":\"s3:GetObject\",\
         \"Resource\":\"arn:aws:s3:::reports/*\"}}]}}\t\r\n"
    );
    let mut params = simulate_custom(&document);
    params.push(param("CallerArn", &caller));
    params.push(param("ResourceArns.member.1", "arn:aws:s3:::reports/q1.csv"));
    let (status, body) = call(&router, "SimulateCustomPolicy", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "a document inside the published class must be decided, got {status}: {body}"
    );
}
