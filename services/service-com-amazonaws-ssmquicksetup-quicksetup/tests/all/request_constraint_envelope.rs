// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ONE counted refusal a request's input earns, and for what
//! is decided ahead of that input being read at all.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes.
//!
//! The rules under test:
//!
//! * a request breaking SEVERAL constraints is refused ONCE, with the counted envelope
//!   `<N> validation errors detected: ` over one clause per violation joined by `; ` — so a
//!   caller learns every member at fault from one answer instead of one per retry;
//! * the value a clause quotes is the value the request carried, IN FULL, however long it
//!   was: no cap and no elision marker, which is text AWS never emits;
//! * a constraint the model declares on a map's KEY or VALUE shape is applied — it is the
//!   one class no walk ahead of a handler reports — and its clause is stated at the MAP
//!   MEMBER, quoting the map the request carried and listing that half's whole declared
//!   set, so one offending map is ONE validation error;
//! * input validation runs BEFORE any state lookup, so a request naming a resource that
//!   does not exist AND carrying a malformed member is the 400 and not the 404;
//! * and the credential decision runs before either: a request presenting no credential at
//!   all is refused 401 with the one fixed sentence, whatever its path labels and body say.
//!
//! The rows span what the rules generalise over: which operation the request reaches, where
//! the offending value sits (a body member, a member nested in a list element, a map key, a
//! map value, an `@httpLabel`), which half of a map broke its set, how many violations one
//! request carries, and the length of the value a clause quotes.

use serde_json::{json, Value};
use service_com_amazonaws_ssmquicksetup_quicksetup::state::{
    IAM_ROLE_ARN_PATTERN, TYPE_VERSION_FORM,
};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below signs for.
const REGION: &str = "us-west-2";

/// A manager ARN this endpoint never minted, of the form the modelled `ManagerArn` pattern
/// requires — so a request naming it is the caller's own to address and reaches the handler,
/// where it resolves to no manager.
const ABSENT_MANAGER_ARN: &str =
    "arn:aws:ssm-quicksetup:us-west-2:000000000000:configuration-manager/7d3b9c1e-4f2a-4e6b-9a8d-0c5f1e2a3b4c";

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ssmquicksetup_quicksetup::EmulatedService::new(engine),
    );
    router
}

/// A request signed for `ssm-quicksetup` in [`REGION`], or — when `signed` is false — the
/// same request carrying no credential at all.
fn request(
    method: &str,
    uri: &str,
    body: Option<&Value>,
    signed: bool,
) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("ssm-quicksetup.{REGION}.amazonaws.com"));
    if signed {
        builder = builder.header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDQUICKSETUP/20260101/{REGION}/ssm-quicksetup/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    }
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status, error-type header and parsed body of one call.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
    signed: bool,
) -> (u16, Option<String>, Value) {
    let response = router
        .dispatch(request(method, uri, body, signed))
        .await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, error_type, parsed)
}

/// The message a refusal carried, under either casing restJson1 may render an error
/// structure's single message member with.
fn error_message(body: &Value) -> String {
    ["message", "Message"]
        .iter()
        .filter_map(|key| body.get(*key))
        .filter_map(Value::as_str)
        .next()
        .unwrap_or("<no message>")
        .to_string()
}

/// Percent-encode a value for use as one `@httpLabel` path segment, which is what an SDK
/// does: every byte outside RFC 3986's unreserved set travels as `%XX`.
fn label(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// The expression an `IAMRoleArn` member's refusal advertises: the form this service
/// publishes for one, less the anchor pair a whole-value expression is wrapped in.
fn advertised_role_arn_form() -> &'static str {
    IAM_ROLE_ARN_PATTERN
        .strip_prefix('^')
        .and_then(|inner| inner.strip_suffix('$'))
        .expect("the published form is written with both anchors")
}

/// The expression a configuration VERSION's refusal advertises: the form the model states
/// for one, with the outer anchor pair dropped and the anchors inside it kept — the one
/// rendering this service's refusals state for a `@pattern`.
fn advertised_version_form() -> &'static str {
    TYPE_VERSION_FORM
        .strip_prefix('^')
        .and_then(|inner| inner.strip_suffix('$'))
        .expect("the version form is written with both anchors")
}

/// One row: the request it sends and the whole message the refusal must carry.
struct Row {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    message: String,
}

/// Every row is answered with the 400 `ValidationException` whose message is the counted
/// envelope over every clause the request earned, each quoting the value it carried whole.
#[tokio::test]
async fn one_request_earns_one_counted_refusal_quoting_every_value_it_carried() {
    let router = emulator();

    // `ConfigurationParametersMap`: key `@length(1, 256)` `@pattern`, value
    // `@length(max: 40960)` (`smithy_query(query="shape",
    // shape="ConfigurationParametersMap")`).
    let over_long_value = "v".repeat(40961);
    let over_long_key = "p".repeat(257);
    // `UpdateConfigurationManager$Description`: `@pattern ^.{0,512}$`
    // (`smithy_query(query="operation", operation="UpdateConfigurationManager")`).
    let over_long_description = "q".repeat(513);
    // `ConfigurationDefinitionInput$TypeVersion`: `@length(1, 128)`
    // (`smithy_query(query="shape", shape="ConfigurationDefinitionInput")`).
    let over_long_version = "7".repeat(129);
    // `TagsMap` is `@sensitive`, so no clause about it quotes a key or a value of it.
    let over_long_tag_value = "t".repeat(257);

    let rows = vec![
        Row {
            case: "a definition's type pattern and its parameter map's value length",
            method: "POST",
            uri: "/configurationManager".to_string(),
            body: Some(json!({
                "ConfigurationDefinitions": [{
                    "Type": "ab",
                    "Parameters": { "TargetType": over_long_value },
                }],
            })),
            message: format!(
                "2 validation errors detected: Value 'ab' at \
                 'configurationDefinitions.1.member.type' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: [a-zA-Z0-9_\\-.:/]{{3,200}}; \
                 Value '{{TargetType={over_long_value}}}' at \
                 'configurationDefinitions.1.member.parameters' failed to satisfy constraint: \
                 Map value must satisfy constraint: [Member must have length less than or \
                 equal to 40960, Member must have length greater than or equal to 0]"
            ),
        },
        Row {
            case: "a parameter map key past its length, against a manager that does not exist",
            method: "PUT",
            uri: format!(
                "/configurationDefinition/{}/{}",
                label(ABSENT_MANAGER_ARN),
                "abcde"
            ),
            body: Some(json!({ "Parameters": { over_long_key.clone(): "x" } })),
            message: format!(
                "1 validation error detected: Value '{{{over_long_key}=x}}' at 'parameters' \
                 failed to satisfy constraint: Map keys must satisfy constraint: [Member must \
                 have length less than or equal to 256, Member must have length greater than \
                 or equal to 1, Member must satisfy regular expression pattern: \
                 [A-Za-z0-9+=@_\\/\\s-]+]"
            ),
        },
        Row {
            case: "a description past its pattern, quoted in full",
            method: "PUT",
            uri: format!("/configurationManager/{}", label(ABSENT_MANAGER_ARN)),
            body: Some(json!({ "Description": over_long_description })),
            message: format!(
                "1 validation error detected: Value '{over_long_description}' at 'description' \
                 failed to satisfy constraint: Member must satisfy regular expression pattern: \
                 .{{0,512}}"
            ),
        },
        Row {
            case: "a modelled length and the version form the model states elsewhere",
            method: "POST",
            uri: "/configurationManager".to_string(),
            body: Some(json!({
                "ConfigurationDefinitions": [{
                    "Type": "AWSQuickSetupType-SSMOpsCenter",
                    "TypeVersion": over_long_version,
                    "Parameters": { "TargetOrganizationalUnits": "ou-1", "TargetRegions": REGION },
                }],
            })),
            message: format!(
                "2 validation errors detected: Value '{over_long_version}' at \
                 'configurationDefinitions.1.member.typeVersion' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: {}; \
                 Value '{over_long_version}' at \
                 'configurationDefinitions.1.member.typeVersion' failed to satisfy constraint: \
                 Member must have length less than or equal to 128",
                advertised_version_form()
            ),
        },
        Row {
            case: "a modelled pattern beside a form the model states as a reference",
            method: "POST",
            uri: "/configurationManager".to_string(),
            body: Some(json!({
                "ConfigurationDefinitions": [{
                    "Type": "ab",
                    "Parameters": { "TargetOrganizationalUnits": "ou-1", "TargetRegions": REGION },
                    "LocalDeploymentAdministrationRoleArn": "not-a-role-arn",
                }],
            })),
            message: format!(
                "2 validation errors detected: Value 'ab' at \
                 'configurationDefinitions.1.member.type' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: [a-zA-Z0-9_\\-.:/]{{3,200}}; \
                 Value 'not-a-role-arn' at \
                 'configurationDefinitions.1.member.localDeploymentAdministrationRoleArn' \
                 failed to satisfy constraint: Member must satisfy regular expression pattern: \
                 {}",
                advertised_role_arn_form()
            ),
        },
        Row {
            case: "two list elements each breaking the same member's pattern",
            method: "POST",
            uri: "/configurationManager".to_string(),
            body: Some(json!({
                "ConfigurationDefinitions": [
                    { "Type": "ab", "Parameters": {} },
                    { "Type": "cd", "Parameters": {} },
                ],
            })),
            message: "2 validation errors detected: Value 'ab' at \
                      'configurationDefinitions.1.member.type' failed to satisfy constraint: \
                      Member must satisfy regular expression pattern: [a-zA-Z0-9_\\-.:/]{3,200}; \
                      Value 'cd' at 'configurationDefinitions.2.member.type' failed to satisfy \
                      constraint: Member must satisfy regular expression pattern: \
                      [a-zA-Z0-9_\\-.:/]{3,200}"
                .to_string(),
        },
        Row {
            case: "a sensitive map's value past its length, which quotes no map",
            method: "POST",
            uri: "/configurationManager".to_string(),
            body: Some(json!({
                "ConfigurationDefinitions": [{
                    "Type": "AWSQuickSetupType-SSMOpsCenter",
                    "Parameters": { "TargetOrganizationalUnits": "ou-1", "TargetRegions": REGION },
                }],
                "Tags": { "owner": over_long_tag_value },
            })),
            message: "1 validation error detected: Value at 'tags' failed to satisfy \
                      constraint: Map value must satisfy constraint: [Member must have length \
                      less than or equal to 256, Member must have length greater than or equal \
                      to 0, Member must satisfy regular expression pattern: \
                      [A-Za-z0-9 _=@:.+-/]+]"
                .to_string(),
        },
    ];

    for row in rows {
        let case = row.case;
        let (status, error_type, answer) =
            call(&router, row.method, &row.uri, row.body.as_ref(), true).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled 400, got {status} / {answer:?}"
        );
        assert_eq!(
            error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected the ValidationException error type, got {error_type:?}"
        );
        let actual = error_message(&answer);
        assert_eq!(
            actual, row.message,
            "case {case:?}: expected {:?}, got {actual:?}",
            row.message
        );
        assert!(
            !actual.contains("bytes]"),
            "case {case:?}: a clause must quote the value whole, with no elision marker, got \
             {actual:?}"
        );
    }
}

/// A request that presents NO credential is refused 401 with the one fixed sentence, ahead
/// of its path labels and its body being judged at all: the rows are requests that would
/// otherwise earn a 400 for a label outside its modelled pattern, a 400 for a body member
/// outside one, and a 404 for a resource that does not exist.
#[tokio::test]
async fn a_request_presenting_no_credential_is_refused_before_its_input_is_judged() {
    let router = emulator();

    // (case, method, uri, body)
    let rows: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "a body member outside its modelled pattern",
            "POST",
            "/configurationManager".to_string(),
            Some(json!({ "ConfigurationDefinitions": [{ "Type": "ab", "Parameters": {} }] })),
        ),
        (
            "an httpLabel outside its modelled pattern",
            "GET",
            format!("/getConfiguration/{}", label("bad id!")),
            None,
        ),
        (
            "a manager that does not exist",
            "GET",
            format!("/configurationManager/{}", label(ABSENT_MANAGER_ARN)),
            None,
        ),
        (
            "a listing that would have succeeded",
            "POST",
            "/listConfigurationManagers".to_string(),
            Some(json!({})),
        ),
    ];

    for (case, method, uri, body) in rows {
        let (status, _, answer) = call(&router, method, &uri, body.as_ref(), false).await;
        assert_eq!(
            status, 401,
            "case {case:?}: a request presenting no credential must be refused 401, got \
             {status} / {answer:?}"
        );
        let actual = error_message(&answer);
        assert_eq!(
            actual, "Unauthorized",
            "case {case:?}: expected the front door's fixed sentence, got {actual:?}"
        );
        // The same request WITH a credential is judged on its input, so the refusal above
        // really is the credential decision and not the input's.
        let (signed_status, _, signed_answer) = call(&router, method, &uri, body.as_ref(), true).await;
        assert_ne!(
            signed_status, 401,
            "case {case:?}: the signed request must be judged on its input instead, got \
             {signed_status} / {signed_answer:?}"
        );
    }
}
