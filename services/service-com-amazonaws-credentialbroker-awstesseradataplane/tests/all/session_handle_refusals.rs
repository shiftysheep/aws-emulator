// SPDX-License-Identifier: CC0-1.0

//! How this plane refuses a `sessionUri` presented to `CompleteOAuthSessionBinding`, driven
//! over the same `MultiServiceRouter` the emulator serves with.
//!
//! The rules under test, each over a TABLE of inputs rather than one case:
//!
//! * a handle of exactly the modelled form that this plane holds no consent session under is
//!   refused as a handle that CANNOT BE USED — HTTP 400 under the error code
//!   `ValidationException`, carrying one fixed sentence that takes no part of the request and
//!   no per-field finding — rather than as a resource the caller may learn the existence of.
//!   The handle a binding handler presents is relayed from the end user's browser, so neither
//!   the status nor the body says whether a session exists under it, and the submitted handle
//!   is not repeated back;
//! * a handle this plane DOES hold a session under is answered about that session (bound, or
//!   the modelled conflict when it can no longer be bound), so the 400 above is about the
//!   handle not being held and not about every handle;
//! * a boundary refusal about that member states the member and the requirement and NO value —
//!   neither the bytes the request carried nor the `null` an absent member is written with —
//!   because the handle is credential material, and quotes the `@pattern` requirement as the
//!   expression itself, without the anchors the whole-value pattern wraps it in;
//! * a boundary refusal about a member that is NOT credential material keeps the value the
//!   request carried, and quotes its `@pattern` without the anchors just the same.

use serde_json::{json, Value};
use service_com_amazonaws_credentialbroker_awstesseradataplane::state;

use super::consent_flow::{consent_provider, Broker};

/// The route the binding call is bound to (`POST /CompleteOAuthSessionBinding`).
const BINDING_ROUTE: &str = "/CompleteOAuthSessionBinding";

/// The header restJson1 carries the error SHAPE in, which is where a client resolves the error
/// class from before it looks at the body at all.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The error shape a request this plane will not act on is reported as.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The fixed text a handle no consent session is held under is refused with. Spelled out here
/// rather than read off the emulator, so the assertion states the expectation instead of
/// restating the code.
const MALFORMED_SESSION_HANDLE: &str = "Malformed session handle";

/// The expression `SessionUri` declares, as a refusal QUOTES it: the model writes
/// `^urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+$`
/// (`smithy_query(query="shape", shape="SessionUri")`) and the anchors wrapping the whole
/// value are not part of what a refusal states.
const SESSION_URI_EXPRESSION: &str = "urn:ietf:params:oauth:request_uri:[a-zA-Z0-9-._~]+";

/// The longest `sessionUri` the model admits (`SessionUri` is `@length 1..1024`).
const SESSION_URI_MAX: usize = 1024;

/// The value half the framework writes for a value a clause quotes, and the one this plane's
/// clauses never carry.
const QUOTED_VALUE_HALF: &str = "Value '";

/// RULE: a `sessionUri` of exactly the modelled form that this plane holds no consent session
/// under is refused with the modelled 400 and the fixed text above — whatever the handle is,
/// and with no part of the request in the answer.
#[tokio::test]
async fn an_unheld_session_handle_is_refused_as_one_that_cannot_be_used() {
    let broker = Broker::new().await;

    // Handles spanning what the rule generalises over: the shortest the pattern admits, every
    // character class it allows, the longest value the member admits, and a handle of the
    // shape a broker's own minting produces.
    let longest = "a".repeat(SESSION_URI_MAX - state::SESSION_URI_PREFIX.len());
    let cases: Vec<(&str, String)> = vec![
        ("the shortest handle the pattern admits", "a".to_string()),
        (
            "a handle using every character class the pattern allows",
            "Az09-._~".to_string(),
        ),
        ("the longest sessionUri the member admits", longest),
        (
            "a handle of the shape a minted one has",
            "0123456789abcdef0123456789abcdef".to_string(),
        ),
        (
            "a handle that repeats the prefix inside itself",
            "urn.ietf.params.oauth.request~uri.0".to_string(),
        ),
    ];

    for (case, handle) in cases {
        let session_uri = state::session_uri(&handle);
        assert!(
            session_uri.len() <= SESSION_URI_MAX,
            "case {case:?}: the case must stay inside the modelled length, got {}",
            session_uri.len()
        );
        let (refused, headers) = broker
            .posted(BINDING_ROUTE, &json!({ "sessionUri": session_uri }))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: an unheld handle must be refused with 400, got {refused:?}"
        );
        assert_eq!(
            header(&headers, ERROR_TYPE_HEADER),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION} in {ERROR_TYPE_HEADER}, got \
             {headers:?}"
        );
        assert_eq!(
            refused.error_code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected a {VALIDATION_EXCEPTION} body, got {refused:?}"
        );
        assert_eq!(
            refused.text("message"),
            MALFORMED_SESSION_HANDLE,
            "case {case:?}: expected {MALFORMED_SESSION_HANDLE:?}, got {refused:?}"
        );
        assert!(
            !refused.has("reason"),
            "case {case:?}: the refusal states one sentence and no per-field finding, got \
             {refused:?}"
        );
        let answered = refused.body.to_string();
        assert!(
            !answered.contains(&session_uri),
            "case {case:?}: the answer must not repeat the submitted handle, got {answered:?}"
        );
    }
}

/// RULE: a handle this plane DOES hold a session under is answered about that session, so the
/// refusal above is about the handle not being held rather than about every handle.
#[tokio::test]
async fn a_held_session_handle_is_answered_about_its_own_session() {
    let broker = Broker::new().await;
    let started = broker
        .start_session(&json!({
            "credentialProviderArn": consent_provider(),
            "sessionBindingUrl": "https://handler.example.com/return",
            "scopes": ["openid"],
        }))
        .await;
    assert_eq!(
        started.status, 200,
        "the fixture session must be started, got {started:?}"
    );
    let session_uri = started.text("sessionUri");

    let bound = broker.complete_binding(&session_uri).await;
    assert_eq!(
        bound.status, 200,
        "case \"a handle a session is held under\": binding must answer 200, got {bound:?}"
    );
    assert_eq!(
        bound.text("sessionUri"),
        session_uri,
        "case \"a handle a session is held under\": the stored handle must be echoed, got \
         {bound:?}"
    );

    // The same handle again: the session is held, and the answer is about THAT session's state
    // rather than the 400 an unheld handle earns.
    let replayed = broker.complete_binding(&session_uri).await;
    assert_eq!(
        replayed.status, 409,
        "case \"a handle whose session is already bound\": expected the modelled conflict, got \
         {replayed:?}"
    );
    assert_eq!(
        replayed.error_code(),
        "ConflictException",
        "case \"a handle whose session is already bound\": expected a ConflictException, got \
         {replayed:?}"
    );
}

/// RULE: a boundary refusal about `sessionUri` names the member and the requirement and states
/// NO value, and quotes the modelled `@pattern` without the anchors wrapping it.
#[tokio::test]
async fn a_boundary_refusal_about_a_session_handle_states_no_value() {
    let broker = Broker::new().await;

    let pattern_requirement =
        format!("Member must satisfy regular expression pattern: {SESSION_URI_EXPRESSION}");
    // One character past the modelled maximum, in characters the pattern itself admits, so the
    // LENGTH bound is the only requirement broken.
    let too_long = format!(
        "{}{}",
        state::SESSION_URI_PREFIX,
        "a".repeat(SESSION_URI_MAX + 1 - state::SESSION_URI_PREFIX.len())
    );

    struct Case {
        /// What the row is a case of.
        name: &'static str,
        /// The request body as it goes on the wire.
        request: Value,
        /// The value submitted at `sessionUri`, which the answer may not carry.
        submitted: Option<String>,
        /// Every requirement the answer must state, each as one whole clause.
        requirements: Vec<String>,
    }

    let cases = vec![
        Case {
            name: "a handle of another urn namespace",
            request: json!({"sessionUri": "urn:example:session:abc"}),
            submitted: Some("urn:example:session:abc".to_string()),
            requirements: vec![pattern_requirement.clone()],
        },
        Case {
            name: "the modelled prefix with no handle after it",
            request: json!({ "sessionUri": state::SESSION_URI_PREFIX }),
            // The prefix is literal text of the expression the clause quotes, so this row
            // carries nothing an echo could be told apart from.
            submitted: None,
            requirements: vec![pattern_requirement.clone()],
        },
        Case {
            name: "a handle carrying a character the pattern does not admit",
            request: json!({"sessionUri": state::session_uri("has space")}),
            submitted: Some(state::session_uri("has space")),
            requirements: vec![pattern_requirement.clone()],
        },
        Case {
            name: "a handle carrying a path separator",
            request: json!({"sessionUri": state::session_uri("a/b")}),
            submitted: Some(state::session_uri("a/b")),
            requirements: vec![pattern_requirement.clone()],
        },
        Case {
            name: "the prefix in another case",
            request: json!({"sessionUri": "URN:IETF:PARAMS:OAUTH:REQUEST_URI:abc"}),
            submitted: Some("URN:IETF:PARAMS:OAUTH:REQUEST_URI:abc".to_string()),
            requirements: vec![pattern_requirement.clone()],
        },
        Case {
            name: "a value that is no uri at all",
            request: json!({"sessionUri": "session-42"}),
            submitted: Some("session-42".to_string()),
            requirements: vec![pattern_requirement.clone()],
        },
        Case {
            name: "a handle one character past the modelled maximum",
            request: json!({ "sessionUri": too_long }),
            submitted: Some(too_long.clone()),
            requirements: vec![format!(
                "Member must have length less than or equal to {SESSION_URI_MAX}"
            )],
        },
        Case {
            name: "an empty handle, which breaks the minimum and the pattern at once",
            request: json!({"sessionUri": ""}),
            submitted: None,
            requirements: vec![
                "Member must have length greater than or equal to 1".to_string(),
                pattern_requirement.clone(),
            ],
        },
        Case {
            name: "no handle at all",
            request: json!({}),
            submitted: None,
            requirements: vec!["Member must not be null".to_string()],
        },
    ];

    for case in cases {
        let name = case.name;
        let (refused, headers) = broker.posted(BINDING_ROUTE, &case.request).await;
        assert_eq!(
            refused.status, 400,
            "case {name:?}: a boundary refusal must be answered with 400, got {refused:?}"
        );
        assert_eq!(
            header(&headers, ERROR_TYPE_HEADER),
            VALIDATION_EXCEPTION,
            "case {name:?}: expected {VALIDATION_EXCEPTION} in {ERROR_TYPE_HEADER}, got \
             {headers:?}"
        );
        let message = refused.text("message");
        assert!(
            message.starts_with(&envelope(case.requirements.len())),
            "case {name:?}: expected the envelope {:?}, got {message:?}",
            envelope(case.requirements.len())
        );
        for requirement in &case.requirements {
            let clause =
                format!("Value at 'sessionUri' failed to satisfy constraint: {requirement}");
            assert!(
                message.contains(&clause),
                "case {name:?}: expected the clause {clause:?}, got {message:?}"
            );
        }
        assert!(
            !message.contains(QUOTED_VALUE_HALF) && !message.contains("Value null"),
            "case {name:?}: the clause must state no value, got {message:?}"
        );
        assert!(
            !message.contains('^') && !message.contains('$'),
            "case {name:?}: the expression must be quoted without its anchors, got {message:?}"
        );
        if let Some(submitted) = case.submitted {
            assert!(
                !message.contains(&submitted),
                "case {name:?}: the answer must not repeat the submitted value, got {message:?}"
            );
        }
    }
}

/// RULE: a member that is NOT credential material keeps the value the request carried, and its
/// modelled `@pattern` is quoted without the anchors just the same — so the withheld value
/// above is about what the session handle IS, not about this plane's clauses in general.
#[tokio::test]
async fn a_refusal_about_a_member_that_is_not_credential_material_states_its_value() {
    let broker = Broker::new().await;

    // `CredentialProviderArn`'s expression, as a refusal quotes it: the model writes it wrapped
    // in `^`…`$` (`smithy_query(query="shape", shape="CredentialProviderArn")`) and those
    // anchors are not part of what a refusal states.
    let expression = "arn:(aws|aws-us-gov|aws-cn|aws-iso|aws-iso-b|aws-iso-e|aws-iso-f|aws-eusc)\
                      :credentialbroker:[a-z0-9-]{1,64}:[0-9]{12}:credentialproviderpool/\
                      [a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}";

    // Every route that takes a `credentialProviderArn`, over values outside the modelled form:
    // one that is no ARN, one of another service, and one whose ids break the id grammar.
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "GetApiKey over a value that is no arn",
            "/GetApiKey",
            json!({"credentialProviderArn": "not-an-arn"}),
        ),
        (
            "GetOAuthToken over an arn of another service",
            "/oauth2/token",
            json!({
                "credentialProviderArn": "arn:aws:iam::000000000000:role/Example",
                "grantType": "CLIENT_CREDENTIALS",
            }),
        ),
        (
            "StartOAuthSession over an arn whose ids break the id grammar",
            "/StartOAuthSession",
            json!({
                "credentialProviderArn":
                    "arn:aws:credentialbroker:us-east-1:000000000000:credentialproviderpool/POOL/\
                     credentialprovider/Provider",
                "sessionBindingUrl": "https://handler.example.com/return",
            }),
        ),
    ];

    for (case, route, request) in cases {
        let submitted = request
            .get("credentialProviderArn")
            .and_then(Value::as_str)
            .expect("the case names a credentialProviderArn")
            .to_string();
        let refused = broker.post(route, &request).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a value outside the modelled form must be refused with 400, got \
             {refused:?}"
        );
        let expected = format!(
            "1 validation error detected: Value '{submitted}' at 'credentialProviderArn' failed \
             to satisfy constraint: Member must satisfy regular expression pattern: {expression}"
        );
        assert_eq!(
            refused.text("message"),
            expected,
            "case {case:?}: expected {expected:?}, got {refused:?}"
        );
    }
}

/// The envelope a refusal over `errors` clauses opens with, as the framework inflects it.
fn envelope(errors: usize) -> String {
    let plural = if errors == 1 { "error" } else { "errors" };
    format!("{errors} validation {plural} detected: ")
}

/// The value of the response header `name`, or the empty string when the answer carries none.
fn header(headers: &[(String, String)], name: &str) -> String {
    headers
        .iter()
        .find(|(held, _)| held.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}
