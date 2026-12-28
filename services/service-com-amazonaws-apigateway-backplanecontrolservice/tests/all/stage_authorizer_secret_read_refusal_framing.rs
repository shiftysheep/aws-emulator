// SPDX-License-Identifier: CC0-1.0

//! The WHOLE BODY a deployed `execute-api` stage serves for each refusal a `REQUEST` authorizer
//! that reads another service's state can earn — the authorization refusal its returned document
//! decided, and the failure of a function that could not complete at all.
//!
//! RULE under test, one level above either class:
//!
//! > A refusal of the `execute-api` data plane is answered with the document that refusal's
//! > gateway response renders and NOTHING ELSE: the endpoint appends no byte of its own to it,
//! > and in particular no line terminator, whichever refusal class the call earned and whatever
//! > about the call earned it. So the `ACCESS_DENIED` refusal an evaluation of an authorizer's
//! > returned document decided is exactly the IAM-shaped envelope under the `Message` member, and
//! > a call whose authorizer FAILED is exactly the document that response type's own default
//! > template renders with no message set — the JSON literal `null`, since `messageString` is the
//! > quoted value of `$context.error.message`. The `content-length` the answer announces, which is
//! > also the `$context.responseLength` the stage's own access log reports, is that document's own
//! > byte count either way, and the exception class the answer names splits the two.
//!
//! Why it matters: these two bodies are all a client of a gated stage is given, and a client that
//! compares one byte for byte, hashes it, or trusts the length the answer announced cannot take
//! back a byte the service never sent. A trailing byte also masks the contracts the refusals
//! exist to carry — that a wrong key is denied, that a rotation of the held value changes which
//! key is accepted, and that an authorizer which cannot read what it needs surfaces as a
//! configuration failure rather than as a deny — because each is read off the body first.
//!
//! The rows span what the rule generalises over: WHICH refusal class the body comes from (the
//! `403` an explicit `Deny` in the returned document decided, and the `500` of a function that
//! raised), WHY the call earned it (a key no version of the secret holds, a key the account held
//! until it was rotated, and an execution role whose identity policy does not reach the read the
//! decision needs), and WHETHER the secret has been rotated under the stage — beside the admitted
//! call of the same method, whose body is the integration's own. Each row asserts the status, the
//! body byte for byte, that nothing follows the document, the length the answer announced, what the
//! body carries under its own member as a reader PARSING it sees it, and the exception class it
//! named.
//!
//! What no sibling suite spans: `authorization_refusal_body_ends_at_the_document` frames the `403`
//! of a `TOKEN` authorizer's own document, `stage_authorizer_failure_body` the `500` of a function
//! that raised, and `stage_request_authorizer_decides_from_a_secret_value` the DECISION a rotated
//! secret changes. None of them reaches the class this suite's `500` comes from — an authorizer
//! whose function completed with no policy because the policies in force on its EXECUTION ROLE
//! withheld the read its decision needs — nor frames both classes of one such authorizer in one
//! table beside the length each answer announced.
//!
//! What makes the configuration failure real rather than staged: the authorizer's function reads
//! the secret with `boto3`, signed as the session of its OWN execution role, and the two rows that
//! differ in the read differ ONLY in the identity policy `iam:PutRolePolicy` wrote on that role —
//! so the failure is Secrets Manager's own refusal of the read, reached through the same wire a
//! client reads a secret over.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers: the
//! gateway-response SURFACE is modelled (`smithy_query(query="operation",
//! operation="PutGatewayResponse")` takes a `responseType` of
//! `com.amazonaws.apigateway#GatewayResponseType`, whose values include `ACCESS_DENIED` and
//! `AUTHORIZER_CONFIGURATION_ERROR`, and a `statusCode` constrained `^[1-5]\d\d$`) while none of
//! the bodies is.
//!
//! Only a suite spanning these services can pin it: the api, the authorizer record, the method and
//! the refusal are API Gateway's, the authorizer's function and the grant admitting its invocation
//! are AWS Lambda's, the value the decision turns on is Secrets Manager's, and the role the read is
//! judged against is AWS IAM's — all on ONE engine, as `core/router/src/lib.rs` mounts them.

use std::collections::HashMap;
use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The percent-encoding of one `awsQuery` parameter and the service-principal trust document are
// this crate's test target's already, written once for every suite that reaches AWS IAM over its
// own wire — so this suite addresses that service the one way the others do.
use crate::account_logging_role::{form_encoded, trusting};

/// The Region every request below is signed for and every ARN names.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to, and the two resource paths it serves: one gated by the
/// authorizer whose role CAN read the secret, one by the authorizer whose role cannot.
const STAGE: &str = "live";
const READING_PATH: &str = "held";
const BLIND_PATH: &str = "blind";

/// The secret the authorizers read, and the header their `identitySource` names — which is also
/// the member of the secret's JSON document the accepted key lives under.
const SECRET_NAME: &str = "apigw-secret-authorizer/app-key";
const IDENTITY_HEADER: &str = "x-app-key";

/// The two values the secret holds over this suite's life, in the order it holds them: the one the
/// create staked, and the one the later write stakes.
const STAKED_VALUES: [&str; 2] = ["first-app-key", "second-app-key"];

/// A value no version of the secret ever holds.
const FOREIGN_VALUE: &str = "an-app-key-no-version-holds";

/// The environment variables each function is told WHICH secret and which header to read by, so
/// neither is written into its source.
const SECRET_VARIABLE: &str = "APP_KEY_SECRET_ID";
const HEADER_VARIABLE: &str = "APP_KEY_HEADER";

/// The two functions, and the handler each package declares.
const READING_FUNCTION: &str = "apigw-secret-authorizer-reading";
const BLIND_FUNCTION: &str = "apigw-secret-authorizer-blind";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The two execution roles, the service principal their trust documents admit — "the execution
/// role grants the function permission to use Amazon Web Services services", so Lambda's own
/// principal has to be able to assume it — and the name of the one inline policy each carries.
const READING_ROLE: &str = "apigw-secret-authorizer-reading-role";
const BLIND_ROLE: &str = "apigw-secret-authorizer-blind-role";
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";
const INLINE_POLICY: &str = "inline";

/// The action a read of a secret's value is, under the service prefix Secrets Manager's own
/// authorization states (`secretsmanager:<OperationName>`), and the action the role WITHOUT it
/// holds instead — so the blind role is one with a grant of its own rather than one with none.
const GET_SECRET_VALUE: &str = "secretsmanager:GetSecretValue";
const DESCRIBE_SECRET: &str = "secretsmanager:DescribeSecret";

/// How long this suite waits for another service's own clock-owed work to become observable (a
/// created function becoming `Active`), and how often it looks. Generous: the wait is on the
/// CONDITION, and nothing here is graded on how fast the host runs.
const WAIT: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_millis(50);

/// The document the `MOCK` integration behind either method answers an admitted call with, so a
/// served call carries the api's own records and nothing else.
const ADMITTED_DOCUMENT: &str = r#"{"admitted":true}"#;

/// The WHOLE body a call an explicit `Deny` of the returned document matched is refused with,
/// written out here rather than taken from the implementation: the member `Message`, the gateway's
/// own sentence for that outcome, and the closing brace the document ENDS at.
const EXPLICIT_DENY_DOCUMENT: &str = "{\"Message\":\"User is not authorized to access this \
                                      resource with an explicit deny in an identity-based \
                                      policy\"}";

/// That same sentence on its own, which is what a client parsing the body reads back out of the
/// member rather than off the bytes.
const EXPLICIT_DENY_SENTENCE: &str = "User is not authorized to access this resource with an \
                                      explicit deny in an identity-based policy";

/// The WHOLE body a call whose authorizer produced no decision is refused with: the response
/// type's own default template rendered with no message set, so the member carries the JSON
/// literal `null`.
const NO_DECISION_DOCUMENT: &str = "{\"message\":null}";

/// The two members a refusal of this plane states its message under: the IAM-shaped one an
/// AUTHORIZATION refusal carries, and the one every other gateway response's own default template
/// writes.
const AUTHORIZATION_MESSAGE_MEMBER: &str = "Message";
const MESSAGE_MEMBER: &str = "message";

/// The header API Gateway names the exception class of a refused request in, lowercased as HTTP
/// field names compare, and the two classes the rows read from it.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const AUTHORIZER_CONFIGURATION_EXCEPTION: &str = "AuthorizerConfigurationException";

/// The authorizer's function, shared by both roles: it reads the key the account currently holds
/// on every run and returns a document that allows the invoked method exactly when the presented
/// value equals it. Every resource it names is built from the event's own `methodArn`, so no row
/// carries an id of this run. A read its role does not permit raises, which is how the function
/// run by the role without the grant completes with no policy at all.
const AUTHORIZER_SOURCE: &str = r#"
import json
import os

import boto3

SECRETS = boto3.client("secretsmanager")
SECRET_ID = os.environ["APP_KEY_SECRET_ID"]
HEADER = os.environ["APP_KEY_HEADER"]


def lambda_handler(event, context):
    presented = ""
    for name, value in (event.get("headers") or {}).items():
        if name.lower() == HEADER:
            presented = value
    held = json.loads(SECRETS.get_secret_value(SecretId=SECRET_ID)["SecretString"])
    effect = "Allow" if presented == held[HEADER] else "Deny"
    return {
        "principalId": "app-client",
        "policyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Action": "execute-api:Invoke",
                    "Effect": effect,
                    "Resource": event["methodArn"],
                }
            ],
        },
    }
"#;

/// WHICH method a row addresses: the one gated by the authorizer whose role may read the secret,
/// or the one whose role may not.
#[derive(Debug, Clone, Copy)]
enum Gate {
    Reading,
    Blind,
}

impl Gate {
    /// The path within the stage this gate sits on.
    fn path(self) -> &'static str {
        match self {
            Self::Reading => READING_PATH,
            Self::Blind => BLIND_PATH,
        }
    }
}

/// WHICH value a row presents at the identity source, resolved against the values the secret has
/// been given so far (oldest first).
#[derive(Debug, Clone, Copy)]
enum Presented {
    /// The value the secret's current version holds.
    Current,
    /// The value the version before it holds — a key that was accepted until the last write.
    Superseded,
    /// A value no version of the secret has ever held.
    Foreign,
}

impl Presented {
    /// The header value a row sends, given the values staked so far, oldest first.
    fn value(self, staked: &[&str]) -> String {
        let current = *staked.last().expect("the create staked a value");
        match self {
            Self::Current => current.to_string(),
            Self::Superseded => staked[staked.len().saturating_sub(2)].to_string(),
            Self::Foreign => FOREIGN_VALUE.to_string(),
        }
    }
}

/// WHAT the body a row is owed carries under its own member, read as a JSON document rather than
/// as bytes — so a sentence that is really the JSON literal `null` cannot pass as text, and text
/// cannot pass as `null`.
#[derive(Debug, Clone, Copy)]
enum Carries {
    /// The integration's own document, which carries no gateway-response member at all.
    IntegrationDocument,
    /// The sentence the IAM-shaped member states.
    Sentence(&'static str),
    /// The member every other response type's default template writes, whose value is the JSON
    /// literal `null` because the gateway set no message for the class.
    NoMessage,
}

/// One request, and the whole answer the rule owes it.
struct Row {
    case: &'static str,
    gate: Gate,
    presented: Presented,
    status: u16,
    /// The body VERBATIM — every byte of it, so a byte appended past the document fails the row.
    document: &'static str,
    /// What that body carries under its member, as a reader of the document sees it.
    carries: Carries,
    /// The exception class the answer names, or `None` for the call that is SERVED.
    class: Option<&'static str>,
}

/// One beat of the suite: the rows driven against the secret as it then stands, and whether the
/// beat ROTATES the value first.
struct Beat {
    case: &'static str,
    writes: bool,
    rows: &'static [Row],
}

const BEATS: &[Beat] = &[
    Beat {
        case: "the value the create staked",
        writes: false,
        rows: &[
            Row {
                case: "the key the account holds",
                gate: Gate::Reading,
                presented: Presented::Current,
                status: 200,
                document: ADMITTED_DOCUMENT,
                carries: Carries::IntegrationDocument,
                class: None,
            },
            Row {
                case: "a key no version holds",
                gate: Gate::Reading,
                presented: Presented::Foreign,
                status: 403,
                document: EXPLICIT_DENY_DOCUMENT,
                carries: Carries::Sentence(EXPLICIT_DENY_SENTENCE),
                class: Some(ACCESS_DENIED_EXCEPTION),
            },
            Row {
                case: "an authorizer whose role may not read the secret",
                gate: Gate::Blind,
                presented: Presented::Current,
                status: 500,
                document: NO_DECISION_DOCUMENT,
                carries: Carries::NoMessage,
                class: Some(AUTHORIZER_CONFIGURATION_EXCEPTION),
            },
        ],
    },
    Beat {
        case: "after the secret is rotated",
        writes: true,
        rows: &[
            Row {
                case: "the key the write staked",
                gate: Gate::Reading,
                presented: Presented::Current,
                status: 200,
                document: ADMITTED_DOCUMENT,
                carries: Carries::IntegrationDocument,
                class: None,
            },
            Row {
                case: "the key that was accepted until the write",
                gate: Gate::Reading,
                presented: Presented::Superseded,
                status: 403,
                document: EXPLICIT_DENY_DOCUMENT,
                carries: Carries::Sentence(EXPLICIT_DENY_SENTENCE),
                class: Some(ACCESS_DENIED_EXCEPTION),
            },
            Row {
                case: "a key no version holds, after the write",
                gate: Gate::Reading,
                presented: Presented::Foreign,
                status: 403,
                document: EXPLICIT_DENY_DOCUMENT,
                carries: Carries::Sentence(EXPLICIT_DENY_SENTENCE),
                class: Some(ACCESS_DENIED_EXCEPTION),
            },
            Row {
                case: "an authorizer whose role may not read the rotated secret",
                gate: Gate::Blind,
                presented: Presented::Current,
                status: 500,
                document: NO_DECISION_DOCUMENT,
                carries: Carries::NoMessage,
                class: Some(AUTHORIZER_CONFIGURATION_EXCEPTION),
            },
        ],
    },
];

/// One answered request: its status, the headers asserted on and its body verbatim.
struct Answered {
    status: u16,
    headers: HashMap<String, String>,
    body: Bytes,
}

impl Answered {
    /// The body as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The body as JSON, `Null` when it is not JSON at all.
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// One response header, lowercased as HTTP names compare.
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

/// RULE: every refusal of a secret-reading `REQUEST` authorizer is answered with its own rendered
/// document and no byte more, announcing exactly those bytes and naming its own class.
#[tokio::test]
async fn an_authorizer_refusal_ends_at_its_document_whichever_class_it_is() {
    let router = emulator();
    let api = deployed(&router).await;

    // The values staked so far, oldest first: the create staked the first, and the writing beat
    // stakes the next.
    let mut staked_so_far = vec![STAKED_VALUES[0]];
    for beat in BEATS {
        if beat.writes {
            let index = staked_so_far.len();
            staked(&router, beat.case, index).await;
            staked_so_far.push(STAKED_VALUES[index]);
        }
        for row in beat.rows {
            let case = format!("{} / {}", beat.case, row.case);
            let presented = row.presented.value(&staked_so_far);
            let answered = invoke(&router, &api, row.gate, &presented).await;
            assert_framed(&case, &answered, row.status, row.document);
            assert_carries(&case, &answered, row.carries);
            assert_eq!(
                answered.header(ERROR_TYPE_HEADER),
                row.class,
                "case {case:?}: expected the exception class {:?}, got {:?}",
                row.class,
                answered.header(ERROR_TYPE_HEADER)
            );
        }
    }
}

/// Assert what the body carries under its own member, as a reader PARSING the document sees it —
/// so the class the gateway sets no message for is the JSON literal `null` rather than a quoted
/// sentence, and the authorization refusal is its whole sentence under the IAM-shaped member.
fn assert_carries(case: &str, answered: &Answered, carries: Carries) {
    let document = answered.json();
    match carries {
        Carries::IntegrationDocument => {
            for member in [AUTHORIZATION_MESSAGE_MEMBER, MESSAGE_MEMBER] {
                assert_eq!(
                    document.get(member),
                    None,
                    "case {case:?}: a served answer carries no {member:?} member, got {:?}",
                    answered.text()
                );
            }
        }
        Carries::Sentence(sentence) => {
            assert_eq!(
                document.get(AUTHORIZATION_MESSAGE_MEMBER),
                Some(&Value::String(sentence.to_string())),
                "case {case:?}: expected {AUTHORIZATION_MESSAGE_MEMBER:?} to be {sentence:?}, \
                 got {:?}",
                answered.text()
            );
        }
        Carries::NoMessage => {
            assert_eq!(
                document.get(MESSAGE_MEMBER),
                Some(&Value::Null),
                "case {case:?}: expected {MESSAGE_MEMBER:?} to be the JSON literal null, got {:?}",
                answered.text()
            );
        }
    }
}

/// Assert the status, the body byte for byte, that nothing follows the document, and that the
/// length the answer ANNOUNCES is that document's own byte count — which a byte appended past the
/// rendering would overstate.
fn assert_framed(case: &str, answered: &Answered, status: u16, document: &str) {
    assert_eq!(
        answered.status,
        status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered.body,
        document.as_bytes(),
        "case {case:?}: expected the body {document:?} byte for byte, got {:?}",
        answered.text()
    );
    // The document and no more: a line feed, a space or a carriage return would be whitespace
    // this endpoint never sends.
    let served = answered.text();
    assert_eq!(
        &served[served.trim_end().len()..],
        "",
        "case {case:?}: expected the document and nothing after it, got {served:?}"
    );
    assert_eq!(
        answered.header("content-length"),
        Some(document.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?} for the body {:?}",
        document.len(),
        answered.header("content-length"),
        answered.text()
    );
}

/// The services this rule spans, over ONE engine, as `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: the control-plane calls carry a credential
    // scope so the router can name the target service, and the invokes carry no credential at
    // all, as a client of a published invoke URL sends none. The authorizer's OWN call to Secrets
    // Manager is signed by the runtime, with the credential of its execution role.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes the
/// request. The signature itself is never checked here.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// Dispatch one request as it arrives on the wire.
async fn dispatch(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> Answered {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(builder.body(body).expect("a well-formed request"))
        .await;
    let (parts, body) = response.into_parts();
    let headers = parts
        .headers
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_ascii_lowercase(), value.to_owned()))
        })
        .collect();
    Answered {
        status: parts.status.as_u16(),
        headers,
        body,
    }
}

/// One API Gateway control-plane call that has to be accepted with `expected`.
async fn apigw(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answered = dispatch(
        router,
        method,
        &format!("apigateway.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("apigateway")),
        ],
        Bytes::from(payload),
    )
    .await;
    assert_eq!(
        answered.status,
        expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// One AWS Lambda call over its `restJson1` wire, answering its status and parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answered = dispatch(
        router,
        method,
        &format!("lambda.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("lambda")),
        ],
        Bytes::from(payload),
    )
    .await;
    (answered.status, answered.json())
}

/// One Secrets Manager call over its `awsJson1_1` wire that has to be accepted, answering its
/// body — the same wire a client writes and reads the account's secrets over, so the value the
/// authorizer's function reads is the one this suite really stored.
async fn secrets(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let answered = dispatch(
        router,
        "POST",
        &format!("secretsmanager.{REGION}.amazonaws.com"),
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("authorization", &authorization("secretsmanager")),
            ("x-amz-target", &format!("secretsmanager.{operation}")),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "setup {case:?}: expected HTTP 200 from Secrets Manager {operation}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// One AWS IAM `awsQuery` call that has to be accepted, answering its body as text.
async fn iam(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encoded(value));
    }
    let answered = dispatch(
        router,
        "POST",
        "iam.amazonaws.com",
        "/",
        &[
            ("content-type", "application/x-www-form-urlencoded"),
            ("authorization", &authorization("iam")),
        ],
        Bytes::from(body),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "setup {case:?}: expected HTTP 200 from IAM {action}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.text()
}

/// The ARN of the role `name` in this account, as IAM's own create reports one.
fn role_arn(name: &str) -> String {
    format!(
        "arn:aws:iam::{account}:role/{name}",
        account = engine::emulator_account_id()
    )
}

/// One execution role, written through IAM's OWN operations: trusted by Lambda
/// ([`LAMBDA_PRINCIPAL`]) and carrying one inline identity policy allowing `action` on
/// `secret_arn` and nothing else. Answers its ARN.
async fn execution_role(
    router: &MultiServiceRouter,
    name: &str,
    action: &str,
    secret_arn: &str,
) -> String {
    let trust = trusting(LAMBDA_PRINCIPAL);
    iam(
        router,
        &format!("CreateRole({name})"),
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": action, "Resource": secret_arn }],
    })
    .to_string();
    iam(
        router,
        &format!("PutRolePolicy({name})"),
        "PutRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyName", INLINE_POLICY.to_string()),
            ("PolicyDocument", document),
        ],
    )
    .await;
    role_arn(name)
}

/// The `ClientRequestToken` the `index`th write of the secret names the version it creates by:
/// "you must generate a ClientRequestToken and include it in the request"
/// (`CreateSecretRequest$ClientRequestToken`). Inside the modelled 32..64 length bound of
/// `ClientRequestTokenType`.
fn version_token(index: usize) -> String {
    format!("apigw-secret-authorizer-version-{index:0>6}")
}

/// The JSON document the secret holds `value` as — the shape a client keeps an application key
/// in, read back by the member the identity source is named after.
fn secret_document(value: &str) -> String {
    json!({ IDENTITY_HEADER: value }).to_string()
}

/// Create the secret with the first of [`STAKED_VALUES`] and answer its ARN.
async fn created_secret(router: &MultiServiceRouter) -> String {
    let created = secrets(
        router,
        "CreateSecret",
        "CreateSecret",
        json!({
            "Name": SECRET_NAME,
            "ClientRequestToken": version_token(0),
            "SecretString": secret_document(STAKED_VALUES[0]),
        }),
    )
    .await;
    member("CreateSecret", &created, "ARN")
}

/// Stake the `index`th of [`STAKED_VALUES`] as the secret's new current value, and read it back
/// through Secrets Manager's own `GetSecretValue` — so the beat's rows are driven against a secret
/// whose OWNER reports the new value, rather than against this suite's belief about the write.
async fn staked(router: &MultiServiceRouter, case: &str, index: usize) {
    secrets(
        router,
        case,
        "PutSecretValue",
        json!({
            "SecretId": SECRET_NAME,
            "ClientRequestToken": version_token(index),
            "SecretString": secret_document(STAKED_VALUES[index]),
        }),
    )
    .await;
    let read = secrets(
        router,
        case,
        "GetSecretValue",
        json!({ "SecretId": SECRET_NAME, "VersionStage": "AWSCURRENT" }),
    )
    .await;
    assert_eq!(
        member(case, &read, "SecretString"),
        secret_document(STAKED_VALUES[index]),
        "setup {case:?}: the secret's owner does not report the staked value as current"
    );
}

/// Create one authorizer function under `role`, with the secret it reads handed to it as its own
/// environment, and answer its ARN once Lambda reports it `Active`.
async fn created_function(
    router: &MultiServiceRouter,
    name: &str,
    role: &str,
    secret_arn: &str,
) -> String {
    let (status, created) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": name,
            "Role": role,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Environment": {
                "Variables": {
                    SECRET_VARIABLE: secret_arn,
                    HEADER_VARIABLE: IDENTITY_HEADER,
                },
            },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(AUTHORIZER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction({name}): expected HTTP 201, got {status} with {created}"
    );
    member("CreateFunction", &created, "FunctionArn")
}

/// Wait until Lambda first reports `name` `Active`: a function that is not cannot be invoked, and
/// the wait is on that CONDITION rather than on a span.
async fn awaited_active(router: &MultiServiceRouter, name: &str) {
    let deadline = Instant::now() + WAIT;
    loop {
        let (_, configuration) = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{name}/configuration"),
            None,
        )
        .await;
        if configuration.get("State").and_then(Value::as_str) == Some("Active") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup CreateFunction({name}): the function never became Active, last read \
             {configuration}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// One request to the api's own invoke endpoint, presenting `key` at the identity source and no
/// credential, as a client of a custom-authorized method sends none.
async fn invoke(router: &MultiServiceRouter, api: &str, gate: Gate, key: &str) -> Answered {
    dispatch(
        router,
        "GET",
        &format!("{api}.execute-api.{REGION}.amazonaws.com"),
        &format!("/{STAGE}/{}", gate.path()),
        &[(IDENTITY_HEADER, key)],
        Bytes::new(),
    )
    .await
}

/// A .zip deployment package holding `source` as the module the handler names, written in memory
/// the way a caller uploads one.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The member `name` of a JSON object, as text.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {case:?}: no {name:?} in {body}"))
        .to_string()
}

/// Stand the whole wiring up: the secret, the two execution roles, the two authorizer functions
/// and the grants admitting their invocation, the api with one `CUSTOM`-authorized `GET` per gate
/// behind a `MOCK` integration, and the deployment to [`STAGE`]. Answers the api's id.
async fn deployed(router: &MultiServiceRouter) -> String {
    let secret_arn = created_secret(router).await;
    // The two roles differ ONLY in the action their one identity policy allows, so the rows that
    // differ in the read differ in nothing else.
    let reading_role = execution_role(router, READING_ROLE, GET_SECRET_VALUE, &secret_arn).await;
    let blind_role = execution_role(router, BLIND_ROLE, DESCRIBE_SECRET, &secret_arn).await;
    // Both functions are created before either is waited for, so the two activations run together.
    let reading_arn = created_function(router, READING_FUNCTION, &reading_role, &secret_arn).await;
    let blind_arn = created_function(router, BLIND_FUNCTION, &blind_role, &secret_arn).await;

    let api = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "secret-read-refusal-framing" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &api, "id");
    let resources = apigw(
        router,
        "GetResources",
        "GET",
        &format!("/restapis/{api}/resources"),
        None,
        200,
    )
    .await;
    let root = resources
        .get("item")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .map(|item| member("GetResources", item, "id"))
        .expect("the api's root resource");

    for (name, function, function_arn, path) in [
        (
            "reading-authorizer",
            READING_FUNCTION,
            &reading_arn,
            READING_PATH,
        ),
        ("blind-authorizer", BLIND_FUNCTION, &blind_arn, BLIND_PATH),
    ] {
        let authorizer = apigw(
            router,
            "CreateAuthorizer",
            "POST",
            &format!("/restapis/{api}/authorizers"),
            Some(json!({
                "name": name,
                "type": "REQUEST",
                "authorizerUri": format!(
                    "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/{function_arn}/\
                     invocations"
                ),
                "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
                // Nothing is HELD, so each row is decided by its own run of the function.
                "authorizerResultTtlInSeconds": 0,
            })),
            201,
        )
        .await;
        let authorizer = member("CreateAuthorizer", &authorizer, "id");
        // "Grants a principal permission to use a function", scoped to the authorizer whose
        // function is invoked — without it the gateway obtains no decision at all.
        let (status, granted) = lambda(
            router,
            "POST",
            &format!("/2015-03-31/functions/{function}/policy"),
            Some(json!({
                "StatementId": "apigateway-invoke-the-authorizer",
                "Action": "lambda:InvokeFunction",
                "Principal": "apigateway.amazonaws.com",
                "SourceArn": format!(
                    "arn:aws:execute-api:{REGION}:{account}:{api}/authorizers/{authorizer}",
                    account = engine::emulator_account_id(),
                ),
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "setup AddPermission({function}): expected HTTP 201, got {status} with {granted}"
        );
        gated_route(router, &api, &root, path, &authorizer).await;
    }

    let deployment = apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "description": "the snapshot the stage serves" })),
        201,
    )
    .await;
    let deployment = member("CreateDeployment", &deployment, "id");
    apigw(
        router,
        "CreateStage",
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": STAGE, "deploymentId": deployment })),
        201,
    )
    .await;

    awaited_active(router, READING_FUNCTION).await;
    awaited_active(router, BLIND_FUNCTION).await;
    api
}

/// One `CUSTOM`-authorized `GET` under `root` at `path`, gated by `authorizer` and behind a `MOCK`
/// integration — so what an ADMITTED call is answered with is the api's own records and nothing
/// else, and the decision is the only thing the rows vary.
async fn gated_route(
    router: &MultiServiceRouter,
    api: &str,
    root: &str,
    path: &str,
    authorizer: &str,
) {
    let resource = apigw(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": path })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    apigw(
        router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegration",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
        Some(json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
        })),
        201,
    )
    .await;
    apigw(
        router,
        "PutMethodResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegrationResponse",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration/responses/200"),
        Some(json!({ "responseTemplates": { "application/json": ADMITTED_DOCUMENT } })),
        201,
    )
    .await;
}
