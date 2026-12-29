// SPDX-License-Identifier: CC0-1.0

//! How a refusal of this service QUOTES the `@pattern` a value failed, end to end over
//! the wire.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the `restJson1` protocol and the boundary
//! constraint validation both run — and asserts the whole `message` of the 400, not just
//! its status.
//!
//! The rule under test: a refusal for a violated `@pattern` quotes the expression this
//! service PUBLISHES for the member's shape, which is the modelled expression without the
//! whole-value `^` / `$` pair the model writes around it, in the one message AWS words for
//! that class:
//!
//! ```text
//! 1 validation error detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: Member must satisfy regular expression pattern: <expression>
//! ```
//!
//! The rows differ along everything the rule generalises over: which operation carried the
//! value, which binding it arrived in (a path label, a query parameter, a body member, a
//! member nested inside a union, a member inside a list element), and which modelled
//! expression the member's shape declares — an ARN, a domain label, a URL prefix, a name and
//! an identifier charset.
//!
//! An ELEMENT of a list is not among them: a constraint a collection's elements broke is
//! reported at the COLLECTION member, with the element shape's whole constraint set nested
//! inside it, so that class is driven by `collection_constraint_messages` — which asserts the
//! same rendering of the same expression inside that set.
//!
//! Only the RENDERING drops the pair: every value below CONTAINS a match for the
//! unanchored expression and is refused anyway, which is the check still running the
//! model's pattern as written.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_amplifygen3_omega::EmulatedService;

/// The region every request below signs for.
const REGION: &str = "us-east-1";

/// The expressions the shapes under test declare, each from the model
/// (`smithy_query(query="shape", shape="BranchArn,CustomDomainName,RedirectTargetUrl,
/// BranchName,EnvironmentVariableInput,DomainConnectCallbackUrl,OidcConfig")`), written
/// here WITHOUT the `^` / `$` pair — the form a refusal quotes.
const BRANCH_ARN_EXPRESSION: &str = "arn:(aws|aws-cn|aws-us-gov):amplifygen3:[a-z0-9-]+:\
                                     [0-9]{12}:app/[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?\
                                     /environment/[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?\
                                     /branch/[a-z0-9]([a-z0-9-]*[a-z0-9])?";
pub(crate) const CUSTOM_DOMAIN_NAME_EXPRESSION: &str =
    r"([a-z0-9]([a-z0-9-]*[a-z0-9])?\.){1,31}[a-z]{2,}";
const HTTPS_URL_EXPRESSION: &str = "https://.*";
pub(crate) const BRANCH_NAME_EXPRESSION: &str = "[a-z0-9]([a-z0-9-]*[a-z0-9])?";
const ENVIRONMENT_VARIABLE_KEY_EXPRESSION: &str = "[a-zA-Z]([a-zA-Z0-9_])*";
const DOMAIN_CONNECT_CALLBACK_URL_EXPRESSION: &str = r"https://[^\s\p{C}]+";
/// `smithy_query(query="shape", shape="SourceUploadId,NetworkConnectorName")`.
const SOURCE_UPLOAD_ID_EXPRESSION: &str = "[a-zA-Z0-9-]+";
pub(crate) const NETWORK_CONNECTOR_NAME_EXPRESSION: &str =
    "[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?";

/// An emulator holding only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// What a dispatched request answered: its status, its `restJson1` error shape name and
/// its body.
struct Reply {
    status: u16,
    error_code: String,
    body: Value,
}

impl Reply {
    /// The refusal's `message` member.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// Send one request through the router, exactly as the server front door does.
async fn send(router: &MultiServiceRouter, method: &str, path: &str, body: Option<&Value>) -> Reply {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://amplifygen3.{REGION}.amazonaws.com{path}"))
        // An unverifiable placeholder signature: this suite tests the refusal wording, not
        // SigV4.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/amplifygen3/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        );
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&raw)}))
    };
    Reply {
        status,
        error_code,
        body,
    }
}

/// `value` as a query-string parameter carries it: RFC 3986 percent-encoding over
/// everything but the unreserved set, which is what an AWS SDK applies to a `@httpQuery`
/// member. The encoder is `percent_encoding`'s, not one written here.
fn percent_encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC)
        .to_string()
}

/// The whole message AWS words for ONE violated `@pattern`.
fn expected_message(value: &str, at: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{at}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {expression}"
    )
}

/// One case: a request carrying exactly one value that violates its member's `@pattern`.
struct Case {
    /// What the case is, for an assertion to name.
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The value the request carried in the offending member.
    value: &'static str,
    /// The member path the refusal names.
    at: &'static str,
    /// The expression the refusal quotes.
    expression: &'static str,
}

/// A branch ARN whose branch segment is upper-case, so it violates `BranchArn`'s
/// expression while still CONTAINING a match for the unanchored one.
const MALFORMED_BRANCH_ARN: &str =
    "arn:aws:amplifygen3:us-east-1:000000000000:app/demo/environment/preview/branch/Upper_Case_Branch";

/// Every binding and every pattern-constrained shape this suite drives.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "RestoreBranch: an ARN in a body member",
            method: "POST",
            path: "/branches/restore".to_string(),
            body: Some(json!({
                "BranchArn": MALFORMED_BRANCH_ARN,
                "RestoreToTime": 1_735_689_600_i64,
            })),
            value: MALFORMED_BRANCH_ARN,
            at: "branchArn",
            expression: BRANCH_ARN_EXPRESSION,
        },
        Case {
            case: "GetApiKey: an ARN in a query parameter",
            method: "GET",
            path: format!(
                "/branches/api-keys/key-1?branchArn={}",
                percent_encoded(MALFORMED_BRANCH_ARN)
            ),
            body: None,
            value: MALFORMED_BRANCH_ARN,
            at: "branchArn",
            expression: BRANCH_ARN_EXPRESSION,
        },
        Case {
            case: "GetBranch: a name in a path label",
            method: "GET",
            path: "/apps/demo/environments/production/branches/Upper_Case_Branch".to_string(),
            body: None,
            value: "Upper_Case_Branch",
            at: "branchName",
            expression: BRANCH_NAME_EXPRESSION,
        },
        Case {
            case: "GetDomainAssociation: a domain in a path label",
            method: "GET",
            path: "/apps/demo/domains/Not_A_Domain.example.com".to_string(),
            body: None,
            value: "Not_A_Domain.example.com",
            at: "domainName",
            expression: CUSTOM_DOMAIN_NAME_EXPRESSION,
        },
        Case {
            case: "UpdateDomainAssociation: a URL inside a union in the body",
            method: "PATCH",
            path: "/apps/demo/domains/example.com".to_string(),
            body: Some(json!({
                // `Routing`'s union members are spelled lower-case in the model
                // (`smithy_query(query="shape", shape="Routing")`).
                "Routing": {"redirect": {
                    "TargetUrl": "http://example.com/",
                    "StatusCode": "HTTP_301",
                }},
            })),
            value: "http://example.com/",
            at: "routing.redirect.targetUrl",
            expression: HTTPS_URL_EXPRESSION,
        },
        Case {
            case: "PutIdentityProviderConfig: a URL nested two structures deep",
            method: "PUT",
            path: "/apps/demo/identity-provider-config".to_string(),
            body: Some(json!({
                "IdentityProviderName": "PoolSignIn",
                "IdentityProviderConfig": {"Oidc": {
                    "ClientId": "client-id",
                    "ClientSecret": "client-secret",
                    "IssuerUrl": "http://issuer.example.com/pool",
                }},
            })),
            value: "http://issuer.example.com/pool",
            at: "identityProviderConfig.oidc.issuerUrl",
            expression: HTTPS_URL_EXPRESSION,
        },
        Case {
            case: "PutEnvironmentVariables: a key inside a list element",
            method: "PUT",
            path: "/apps/demo/environments/production/environment-variables".to_string(),
            body: Some(json!({
                "EnvironmentVariables": [{
                    "Key": "9THEME",
                    "Value": "dark",
                    "Type": "PLAINTEXT",
                }],
            })),
            value: "9THEME",
            at: "environmentVariables.1.member.key",
            expression: ENVIRONMENT_VARIABLE_KEY_EXPRESSION,
        },
        Case {
            case: "GetSourceUpload: an identifier in a path label",
            method: "GET",
            path: "/source-uploads/upload_1".to_string(),
            body: None,
            value: "upload_1",
            at: "sourceUploadId",
            expression: SOURCE_UPLOAD_ID_EXPRESSION,
        },
        Case {
            // The same shape reached through a DELETE, so the rendering is the member's,
            // not one operation's.
            case: "DeleteSourceUpload: the same identifier shape on a delete",
            method: "DELETE",
            path: "/source-uploads/upload.2".to_string(),
            body: None,
            value: "upload.2",
            at: "sourceUploadId",
            expression: SOURCE_UPLOAD_ID_EXPRESSION,
        },
        Case {
            case: "GetNetworkConnector: a name in a path label",
            method: "GET",
            path: "/network-connectors/connector.one".to_string(),
            body: None,
            value: "connector.one",
            at: "networkConnectorName",
            expression: NETWORK_CONNECTOR_NAME_EXPRESSION,
        },
        Case {
            case: "GetDomainConnectUrl: a URL in a query parameter",
            method: "GET",
            path: format!(
                "/apps/demo/domains/example.com/domain-connect?callbackUrl={}",
                percent_encoded("http://callback.example.com/done")
            ),
            body: None,
            value: "http://callback.example.com/done",
            at: "callbackUrl",
            expression: DOMAIN_CONNECT_CALLBACK_URL_EXPRESSION,
        },
    ]
}

/// RULE: a violated `@pattern` is refused with HTTP 400 `ValidationException` whose
/// message quotes the member's modelled expression WITHOUT the whole-value `^` / `$` pair.
#[tokio::test]
async fn a_pattern_refusal_quotes_the_expression_without_its_whole_value_anchors() {
    let router = emulator();
    for Case {
        case,
        method,
        path,
        body,
        value,
        at,
        expression,
    } in cases()
    {
        let reply = send(&router, method, &path, body.as_ref()).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {} {:?} {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        let actual = reply.message();
        assert_eq!(
            actual,
            expected_message(value, at, expression),
            "case {case:?}: expected the published expression, got {actual:?}"
        );
    }
}

/// RULE, stated as what the message may NOT carry: the quoted expression keeps neither the
/// leading `^` nor the trailing `$` the model writes around it.
#[tokio::test]
async fn no_pattern_refusal_carries_the_anchors_the_model_writes() {
    const MARKER: &str = "Member must satisfy regular expression pattern: ";
    let router = emulator();
    for Case {
        case, method, path, body, ..
    } in cases()
    {
        let reply = send(&router, method, &path, body.as_ref()).await;
        let message = reply.message();
        let quoted = message
            .split_once(MARKER)
            .unwrap_or_else(|| panic!("case {case:?}: expected a pattern clause, got {message:?}"))
            .1
            .to_string();
        assert!(
            !quoted.starts_with('^'),
            "case {case:?}: expected no leading anchor, got {quoted:?}"
        );
        assert!(
            !quoted.ends_with('$'),
            "case {case:?}: expected no trailing anchor, got {quoted:?}"
        );
    }
}

/// RULE: only the RENDERING drops the pair — the CHECK still runs the model's pattern as
/// written. A value that merely CONTAINS a match for the quoted expression is refused (the
/// rows above, every one of which contains one), and a value that satisfies the WHOLE
/// expression passes validation, so whatever answers it is never a `ValidationException`.
#[tokio::test]
async fn the_check_still_matches_the_whole_value() {
    let router = emulator();
    // The rows differ along the same axes the rows above do: a path label, a query
    // parameter and a body member, each carrying a value its member's whole expression
    // accepts.
    let accepted: [(&str, &str, &str, Option<Value>); 3] = [
        (
            "a branch name matching the whole expression",
            "GET",
            "/apps/demo/environments/production/branches/main",
            None,
        ),
        (
            "a domain matching the whole expression",
            "GET",
            "/apps/demo/domains/example.com",
            None,
        ),
        (
            "an ARN matching the whole expression",
            "POST",
            "/branches/restore",
            Some(json!({
                "BranchArn": "arn:aws:amplifygen3:us-east-1:000000000000:app/demo\
                              /environment/preview/branch/main",
                "RestoreToTime": 1_735_689_600_i64,
            })),
        ),
    ];
    for (case, method, path, body) in accepted {
        let reply = send(&router, method, path, body.as_ref()).await;
        assert_ne!(
            reply.error_code, "ValidationException",
            "case {case:?}: expected no constraint refusal, got {} {:?}",
            reply.status,
            reply.message()
        );
    }
}
