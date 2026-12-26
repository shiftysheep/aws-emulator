// SPDX-License-Identifier: CC0-1.0

//! The OpenTelemetry trace export authenticated by an X-RAY API KEY — a long-term
//! service-specific credential IAM issued for this service's own principal, presented as a
//! bearer token in `Authorization` by an exporter that signs nothing.
//!
//! The rules under test:
//!
//! * the endpoint AUTHENTICATES the key: the export speaks for the IAM user the account issued
//!   that key to, and a token the account never issued, one issued for another service, or one
//!   it no longer holds `Active` authenticates nobody and exports nothing;
//! * every action the call PERFORMS is authorized against that user's own identity-based
//!   policies — the use of the bearer token itself and the ingest the export performs, plus the
//!   log writes an export addressed at a log group performs on the caller's behalf — and a
//!   refusal is stated at HTTP 403 in the protocol's own `google.rpc.Status`, naming the
//!   principal, the action actually missing and which of IAM's rules withheld it;
//! * an accepted export is answered HTTP 200 with an empty body and its spans land in the log
//!   group and stream the request named, while a refused export writes nothing at all — and
//!   once the missing action is granted the SAME key's export is accepted.
//!
//! The rows span what the rules generalise over: the document in force (none, one action, the
//! other action, every action of the service, an explicit deny beside an allow, one that
//! withholds the log writes), the state of the credential presented (one this account issued,
//! one issued for another service, one made inactive, one it never issued at all), and the
//! encoding the export is sent in (the protocol's JSON and its protobuf).
//!
//! Every call is made over the same front door the production router is, with IAM, STS and
//! CloudWatch Logs mounted beside this service on ONE engine: the key is the one IAM minted,
//! the documents are the ones `iam:PutUserPolicy` stored, and the delivered span is read back
//! through CloudWatch Logs' own reader.

use std::sync::Arc;

use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::{any_value, AnyValue, KeyValue};
use opentelemetry_proto::tonic::resource::v1::Resource;
use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans, Span};
use prost::Message as _;
use serde_json::{json, Value};

use crate::identity_authorization::{not_authorized, Refusal, ACCESS_DENIED_STATUS};
use crate::otlp_trace_export::rejected;
use crate::xray_wire::{RawAnswer, Xray, DEFAULT_REGION};

/// The route the protocol's trace export is posted to, and the two media types it travels in.
const EXPORT_PATH: &str = "/v1/traces";
const PROTOBUF: &str = "application/x-protobuf";
const JSON: &str = "application/json";

/// The headers an exporter addresses its destination log group with.
const LOG_GROUP_HEADER: &str = "x-aws-log-group";
const LOG_STREAM_HEADER: &str = "x-aws-log-stream";

/// The service principal an X-Ray API key is issued for, which is what
/// `CreateServiceSpecificCredential` names in `ServiceName`. Stated here independently of the
/// crate under test.
const XRAY_API_KEY_SERVICE: &str = "xray.amazonaws.com";

/// A service whose service-specific credentials are NOT X-Ray API keys, for the row that
/// presents one of those instead.
const OTHER_API_KEY_SERVICE: &str = "logs.amazonaws.com";

/// IAM's awsQuery API version.
const IAM_VERSION: &str = "2010-05-08";

/// The access key id the setup calls are signed with: a key neither STS nor IAM holds a record
/// for, which is the position the account's own published credential is in.
const ACCOUNT_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// The IAM user every case issues its key to, the destination it exports to, and the policy
/// name a document is stored under.
const USER: &str = "span-exporter";
const GROUP: &str = "otlp-api-key-spans";
const STREAM: &str = "exported";
const POLICY_NAME: &str = "export";

/// The status an export the caller may not write to the named log group is refused with, and
/// the error shape that refusal carries (`smithy_query(query="operation",
/// operation="PutTraceSegments")` declares `InvalidRequestException`).
const BAD_REQUEST_STATUS: u16 = 400;
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The whole sentence an export presenting a bearer credential that authenticated nobody is
/// refused with. Stated here independently of the crate under test.
const UNAUTHENTICATED_KEY: &str =
    "The bearer token presented is not an active X-Ray API key of this account";

/// The whole sentence an export presenting no credential this endpoint takes is refused with.
/// Stated here independently of the crate under test.
const NO_CREDENTIAL: &str = "The request presented no credential this endpoint can authenticate";

/// The instants the exported span carries, in the nanoseconds the protocol counts them in.
const STARTED_NANOS: u64 = 1_700_000_400_000_000_000;
const ENDED_NANOS: u64 = 1_700_000_401_500_000_000;

/// The identifiers the exported span carries, in the protocol's own spelling of them.
const TRACE_ID: &str = "4efaaf4d1e8720b39541901950019ee5";
const SPAN_ID: &str = "9ab0000000000001";

/// The name the exported span carries, which is what a reader of the log stream finds it by.
const SPAN_NAME: &str = "checkout-handler";

/// The service the export's resource names, which is the segment's own name.
const SERVICE_NAME: &str = "checkout";

/// The actions a client exporting spans to a log group needs of CloudWatch Logs, which an
/// export performs on its behalf. Stated here independently of the crate under test.
const LOG_WRITE_ACTIONS: [&str; 2] = ["logs:CreateLogStream", "logs:PutLogEvents"];

/// This service's IAM action prefix.
const ACTION_PREFIX: &str = "xray";

/// The action an export asks for besides the ingest when it authenticates with an API key, and
/// the ingest itself.
const BEARER_TOKEN_ACTION: &str = "CallWithBearerToken";
const EXPORT_ACTION: &str = "PutTraceSegments";

/// One policy document holding `statements`.
fn policy(statements: Vec<Value>) -> Value {
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// One statement of `effect` over `actions`, on every resource.
fn statement(effect: &str, actions: Value) -> Value {
    json!({ "Effect": effect, "Action": actions, "Resource": "*" })
}

/// A document allowing `xray_actions` beside the log writes an export into a group performs.
fn allowing(xray_actions: Value) -> Value {
    policy(vec![
        statement("Allow", xray_actions),
        statement("Allow", json!(LOG_WRITE_ACTIONS.to_vec())),
    ])
}

/// The fully qualified spelling of one action of this service.
fn action(name: &str) -> String {
    format!("{ACTION_PREFIX}:{name}")
}

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only RFC 3986's
/// unreserved characters literal — so a policy document's braces and quotes survive the trip
/// to IAM.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The text of the first `<name>…</name>` element of an awsQuery response.
fn xml_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// One awsQuery call to IAM over this emulator, signed with the account's own credential,
/// which must succeed.
async fn iam(emulator: &Xray, case: &str, call: &str, params: &[(&str, String)]) -> String {
    let mut body = format!("Action={call}&Version={IAM_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri("https://iam.amazonaws.com/")
        .header("host", "iam.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY_ID}/20240101/{DEFAULT_REGION}/iam/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(::bytes::Bytes::from(body))
        .expect("the request builds");
    let answered = emulator.answered(request).await;
    let text = String::from_utf8_lossy(&answered.body).to_string();
    assert_eq!(
        answered.status, 200,
        "case {case:?}: the setup call {call} must succeed, got {} with {text}",
        answered.status
    );
    text
}

/// An exporter ready to post: the emulator it posts into, the IAM user its key speaks for and
/// the secret half of that key.
struct Exporter {
    emulator: Xray,
    user_arn: String,
    secret: String,
    credential_id: String,
}

/// This service beside IAM, STS and CloudWatch Logs over ONE shared engine, with the
/// destination log group created — the shape `core/router/src/lib.rs` mounts them in.
fn emulator() -> Xray {
    let (mut emulator, engine) = Xray::with_engine();
    emulator.mount(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    emulator.mount(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    emulator.mount(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    emulator
}

/// An emulator holding the destination log group, an IAM user carrying `document` and one
/// service-specific credential of `service` issued to that user.
async fn exporter(case: &str, document: Option<&Value>, service: &str) -> Exporter {
    let emulator = emulator();
    let made = emulator
        .logs_call("CreateLogGroup", &json!({ "logGroupName": GROUP }))
        .await;
    assert_eq!(
        made.status, 200,
        "case {case:?}: the destination log group must be creatable, got {made:?}"
    );
    let created = iam(
        &emulator,
        case,
        "CreateUser",
        &[("UserName", USER.to_string())],
    )
    .await;
    let user_arn = xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: the created user reports an ARN, got {created}"));
    if let Some(document) = document {
        given_policy(&emulator, case, document).await;
    }
    let issued = iam(
        &emulator,
        case,
        "CreateServiceSpecificCredential",
        &[
            ("UserName", USER.to_string()),
            ("ServiceName", service.to_string()),
        ],
    )
    .await;
    // A long-term API key reports its secret in `ServiceCredentialSecret`; the
    // user-name-and-password form reports it in `ServicePassword`. Either is the secret half a
    // client presents.
    let secret = xml_element(&issued, "ServiceCredentialSecret")
        .or_else(|| xml_element(&issued, "ServicePassword"))
        .unwrap_or_else(|| panic!("case {case:?}: the issued key reports a secret, got {issued}"));
    let credential_id = xml_element(&issued, "ServiceSpecificCredentialId")
        .unwrap_or_else(|| panic!("case {case:?}: the issued key reports an id, got {issued}"));
    Exporter {
        emulator,
        user_arn,
        secret,
        credential_id,
    }
}

/// Put `document` in force on the IAM user, through the operation that owns it.
async fn given_policy(emulator: &Xray, case: &str, document: &Value) {
    iam(
        emulator,
        case,
        "PutUserPolicy",
        &[
            ("UserName", USER.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
}

/// Which of the protocol's two encodings an export is sent in.
#[derive(Clone, Copy, Debug)]
enum Encoding {
    /// The protocol's JSON encoding of its own message, which is what an exporter configured
    /// with an API key posts as `application/json`.
    Json,
    /// The protobuf binary encoding.
    Protobuf,
}

impl Encoding {
    /// The media type an export in this encoding declares.
    fn media_type(self) -> &'static str {
        match self {
            Self::Json => JSON,
            Self::Protobuf => PROTOBUF,
        }
    }

    /// One export of the span under test, written in this encoding.
    fn export(self) -> Vec<u8> {
        match self {
            Self::Json => json!({
                "resourceSpans": [{
                    "resource": {
                        "attributes": [
                            {"key": "service.name", "value": {"stringValue": SERVICE_NAME}}
                        ]
                    },
                    "scopeSpans": [{
                        "spans": [{
                            "traceId": TRACE_ID,
                            "spanId": SPAN_ID,
                            "parentSpanId": "",
                            "name": SPAN_NAME,
                            "startTimeUnixNano": STARTED_NANOS.to_string(),
                            "endTimeUnixNano": ENDED_NANOS.to_string(),
                            "kind": 2,
                        }]
                    }]
                }]
            })
            .to_string()
            .into_bytes(),
            Self::Protobuf => {
                let request = ExportTraceServiceRequest {
                    resource_spans: vec![ResourceSpans {
                        resource: Some(Resource {
                            attributes: vec![KeyValue {
                                key: "service.name".to_string(),
                                value: Some(AnyValue {
                                    value: Some(any_value::Value::StringValue(
                                        SERVICE_NAME.to_string(),
                                    )),
                                }),
                                ..KeyValue::default()
                            }],
                            ..Resource::default()
                        }),
                        scope_spans: vec![ScopeSpans {
                            spans: vec![Span {
                                trace_id: decoded(TRACE_ID),
                                span_id: decoded(SPAN_ID),
                                parent_span_id: Vec::new(),
                                name: SPAN_NAME.to_string(),
                                kind: 2,
                                start_time_unix_nano: STARTED_NANOS,
                                end_time_unix_nano: ENDED_NANOS,
                                ..Span::default()
                            }],
                            ..ScopeSpans::default()
                        }],
                        ..ResourceSpans::default()
                    }],
                };
                let mut body = Vec::new();
                request.encode(&mut body).expect("the export encodes");
                body
            }
        }
    }
}

/// The bytes the hexadecimal text `hex` spells, which is how the protocol's JSON encoding
/// states an identifier its protobuf encoding carries as bytes — read through the maintained
/// decoder this crate's suites already spell an identifier's published form with.
fn decoded(hex: &str) -> Vec<u8> {
    ::hex::decode(hex).expect("the identifier is hexadecimal")
}

/// POST one export presenting `credential` as a bearer token, addressed at the destination
/// group and stream.
async fn export_with(emulator: &Xray, credential: &str, encoding: Encoding) -> RawAnswer {
    export_presenting(emulator, Some(credential), encoding).await
}

/// The same POST presenting `credential` as a bearer token where one is given, and no
/// `Authorization` header at all where none is.
async fn export_presenting(
    emulator: &Xray,
    credential: Option<&str>,
    encoding: Encoding,
) -> RawAnswer {
    let body = encoding.export();
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://xray.{DEFAULT_REGION}.amazonaws.com{EXPORT_PATH}"
        ))
        .header("host", format!("xray.{DEFAULT_REGION}.amazonaws.com"))
        .header("content-type", encoding.media_type())
        .header("content-length", body.len().to_string())
        .header(LOG_GROUP_HEADER, GROUP)
        .header(LOG_STREAM_HEADER, STREAM);
    if let Some(credential) = credential {
        request = request.header("authorization", format!("Bearer {credential}"));
    }
    let request = request
        .body(::bytes::Bytes::from(body))
        .expect("the request builds");
    emulator.answered(request).await
}

/// The messages the destination log stream holds, as CloudWatch Logs' own reader answers
/// them: the stream each event was delivered into beside the message it carries.
async fn delivered(emulator: &Xray) -> Vec<(String, String)> {
    let read = emulator
        .logs_call("FilterLogEvents", &json!({ "logGroupName": GROUP }))
        .await;
    assert_eq!(
        read.status, 200,
        "the destination log group must be readable, got {read:?}"
    );
    read.get("events")
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| {
                    Some((
                        event.get("logStreamName")?.as_str()?.to_string(),
                        event.get("message")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What one row expects of the export.
#[derive(Clone, Debug)]
enum Expected {
    /// HTTP 200 with an empty body, and the span in the destination stream.
    Accepted,
    /// HTTP 403 stating `message`, with nothing written.
    NotAuthorized(String),
    /// HTTP 400 `InvalidRequestException`, with nothing written: the export named a log group
    /// the caller may not write to.
    LogGroupRefused,
}

/// What one row expects of the export, before the ARN of the user its key was issued to is
/// known — which is what a refusal names, so the sentence is built once that ARN is in hand.
#[derive(Clone, Copy, Debug)]
enum Outcome {
    /// The export is taken.
    Accepted,
    /// IAM withholds `action` from the user, by the rule `refusal` names.
    Withheld {
        action: &'static str,
        refusal: Refusal,
    },
    /// The caller may not write to the log group the export named.
    LogGroupRefused,
}

impl Outcome {
    /// This outcome for the user `arn`.
    fn expected(self, arn: &str) -> Expected {
        match self {
            Self::Accepted => Expected::Accepted,
            Self::Withheld { action: name, refusal } => Expected::NotAuthorized(not_authorized(
                arn,
                &action(name),
                None,
                refusal,
            )),
            Self::LogGroupRefused => Expected::LogGroupRefused,
        }
    }
}

/// One row of the table below: the document in force on the user its key was issued to, the
/// encoding the export is sent in, and what the export then meets.
struct Row {
    case: &'static str,
    document: Option<Value>,
    encoding: Encoding,
    outcome: Outcome,
}

/// RULE: an export authenticated by an X-Ray API key speaks for the IAM user that key was
/// issued to, and every action it performs — the bearer-token call, the ingest and the log
/// writes into the group it names — is decided against that user's identity-based policies;
/// a refused export is answered HTTP 403 in the protocol's own rejection message naming the
/// action actually missing, and writes nothing.
#[tokio::test]
async fn an_export_with_an_api_key_is_decided_for_the_users_policies() {
    let both = || {
        allowing(json!([
            "xray:CallWithBearerToken",
            "xray:PutTraceSegments"
        ]))
    };
    let rows: Vec<Row> = vec![
        Row {
            case: "a user allowed both the bearer-token call and the ingest",
            document: Some(both()),
            encoding: Encoding::Json,
            outcome: Outcome::Accepted,
        },
        Row {
            case: "the same user, exporting the protobuf encoding",
            document: Some(both()),
            encoding: Encoding::Protobuf,
            outcome: Outcome::Accepted,
        },
        Row {
            case: "a user allowed every action of this service",
            document: Some(allowing(json!("xray:*"))),
            encoding: Encoding::Json,
            outcome: Outcome::Accepted,
        },
        Row {
            case: "a user missing the bearer-token call",
            document: Some(allowing(json!("xray:PutTraceSegments"))),
            encoding: Encoding::Json,
            outcome: Outcome::Withheld {
                action: BEARER_TOKEN_ACTION,
                refusal: Refusal::DefaultDeny,
            },
        },
        Row {
            case: "a user missing the ingest the export performs",
            document: Some(allowing(json!("xray:CallWithBearerToken"))),
            encoding: Encoding::Json,
            outcome: Outcome::Withheld {
                action: EXPORT_ACTION,
                refusal: Refusal::DefaultDeny,
            },
        },
        Row {
            case: "a user holding no policy at all",
            document: None,
            encoding: Encoding::Json,
            outcome: Outcome::Withheld {
                action: BEARER_TOKEN_ACTION,
                refusal: Refusal::DefaultDeny,
            },
        },
        Row {
            case: "a user whose policy denies the bearer-token call beside an allow of \
                   everything",
            document: Some(policy(vec![
                statement("Allow", json!("*")),
                statement("Deny", json!("xray:CallWithBearerToken")),
            ])),
            encoding: Encoding::Json,
            outcome: Outcome::Withheld {
                action: BEARER_TOKEN_ACTION,
                refusal: Refusal::ExplicitDeny,
            },
        },
        Row {
            case: "a user allowed the export but not the log writes it performs",
            document: Some(policy(vec![statement("Allow", json!("xray:*"))])),
            encoding: Encoding::Json,
            outcome: Outcome::LogGroupRefused,
        },
    ];

    for row in rows {
        let case = row.case;
        let exporter = exporter(case, row.document.as_ref(), XRAY_API_KEY_SERVICE).await;
        let expected = row.outcome.expected(&exporter.user_arn);
        let answered = export_with(&exporter.emulator, &exporter.secret, row.encoding).await;
        assert_answer(case, &answered, &expected);
        assert_delivery(case, &exporter.emulator, &expected).await;
    }
}

/// Assert `answered` is what `expected` states.
fn assert_answer(case: &str, answered: &RawAnswer, expected: &Expected) {
    match expected {
        Expected::Accepted => {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: an allowed export must be accepted, got {answered:?}"
            );
            assert!(
                answered.body.is_empty(),
                "case {case:?}: an export every span of which was taken carries no partial \
                 success, got {:?}",
                answered.body
            );
        }
        Expected::NotAuthorized(message) => {
            assert_eq!(
                answered.status, ACCESS_DENIED_STATUS,
                "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {answered:?}"
            );
            let stated = rejected(answered);
            assert_eq!(
                &stated, message,
                "case {case:?}: expected IAM's wording, got {stated:?}"
            );
        }
        Expected::LogGroupRefused => {
            assert_eq!(
                (answered.status, answered.error_type.as_deref()),
                (BAD_REQUEST_STATUS, Some(INVALID_REQUEST)),
                "case {case:?}: expected HTTP {BAD_REQUEST_STATUS} {INVALID_REQUEST}, got \
                 {answered:?}"
            );
        }
    }
}

/// Assert the destination stream holds the exported span, or nothing at all, as `expected`
/// states.
async fn assert_delivery(case: &str, emulator: &Xray, expected: &Expected) {
    let stored = delivered(emulator).await;
    match expected {
        Expected::Accepted => {
            let landed: Vec<(&str, Option<String>)> = stored
                .iter()
                .map(|(stream, message)| {
                    (
                        stream.as_str(),
                        ::serde_json::from_str::<Value>(message)
                            .ok()
                            .and_then(|event| {
                                event.get("name").and_then(Value::as_str).map(str::to_string)
                            }),
                    )
                })
                .collect();
            assert_eq!(
                landed,
                vec![(STREAM, Some(SPAN_NAME.to_string()))],
                "case {case:?}: the accepted span must land in the stream the export named, \
                 got {stored:?}"
            );
        }
        Expected::NotAuthorized(_) | Expected::LogGroupRefused => {
            assert!(
                stored.is_empty(),
                "case {case:?}: a refused export must write nothing, got {stored:?}"
            );
        }
    }
}

/// RULE: the SAME key is accepted once the action its user was missing is granted — the
/// decision is the policies in force at the instant of the export, not a property of the key.
#[tokio::test]
async fn the_same_key_is_accepted_once_the_missing_action_is_granted() {
    let case = "the ingest granted after the export was refused";
    let exporter = exporter(
        case,
        Some(&allowing(json!("xray:CallWithBearerToken"))),
        XRAY_API_KEY_SERVICE,
    )
    .await;
    let refused = export_with(&exporter.emulator, &exporter.secret, Encoding::Json).await;
    let withheld = Expected::NotAuthorized(not_authorized(
        &exporter.user_arn,
        &action(EXPORT_ACTION),
        None,
        Refusal::DefaultDeny,
    ));
    assert_answer(case, &refused, &withheld);
    assert_delivery(case, &exporter.emulator, &withheld).await;

    given_policy(
        &exporter.emulator,
        case,
        &allowing(json!(["xray:CallWithBearerToken", "xray:PutTraceSegments"])),
    )
    .await;
    let accepted = export_with(&exporter.emulator, &exporter.secret, Encoding::Json).await;
    assert_answer(case, &accepted, &Expected::Accepted);
    assert_delivery(case, &exporter.emulator, &Expected::Accepted).await;
}

/// RULE: only a key this account issued for X-Ray and still holds `Active` authenticates an
/// export; anything else speaks for nobody, so the export is refused and writes nothing.
///
/// The rows span the state of the credential presented: one issued for another service, one
/// made inactive, one deleted, and a token the account never issued at all.
#[tokio::test]
async fn only_an_active_x_ray_api_key_authenticates_an_export() {
    let granted = allowing(json!(["xray:CallWithBearerToken", "xray:PutTraceSegments"]));
    // (case, the service the key was issued for, what is done to it before the export)
    let rows: Vec<(&str, &str, Option<&str>)> = vec![
        (
            "a credential issued for another service",
            OTHER_API_KEY_SERVICE,
            None,
        ),
        (
            "a credential the account made inactive",
            XRAY_API_KEY_SERVICE,
            Some("Inactive"),
        ),
        (
            "a credential the account deleted",
            XRAY_API_KEY_SERVICE,
            Some("Deleted"),
        ),
    ];
    for (case, service, change) in rows {
        let exporter = exporter(case, Some(&granted), service).await;
        match change {
            Some("Deleted") => {
                iam(
                    &exporter.emulator,
                    case,
                    "DeleteServiceSpecificCredential",
                    &[
                        ("UserName", USER.to_string()),
                        ("ServiceSpecificCredentialId", exporter.credential_id.clone()),
                    ],
                )
                .await;
            }
            Some(status) => {
                iam(
                    &exporter.emulator,
                    case,
                    "UpdateServiceSpecificCredential",
                    &[
                        ("UserName", USER.to_string()),
                        ("ServiceSpecificCredentialId", exporter.credential_id.clone()),
                        ("Status", status.to_string()),
                    ],
                )
                .await;
            }
            None => {}
        }
        let answered = export_with(&exporter.emulator, &exporter.secret, Encoding::Json).await;
        assert_eq!(
            answered.status, ACCESS_DENIED_STATUS,
            "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {answered:?}"
        );
        let stated = rejected(&answered);
        assert_eq!(
            stated, UNAUTHENTICATED_KEY,
            "case {case:?}: expected the endpoint's own sentence, got {stated:?}"
        );
        let stored = delivered(&exporter.emulator).await;
        assert!(
            stored.is_empty(),
            "case {case:?}: an export that authenticated nobody must write nothing, got \
             {stored:?}"
        );
    }

    // And a token the account never issued at all, which no key of any service answers.
    let case = "a token the account never issued";
    let exporter = exporter(case, Some(&granted), XRAY_API_KEY_SERVICE).await;
    let answered = export_with(
        &exporter.emulator,
        "0123456789abcdef0123456789abcdef01234567",
        Encoding::Json,
    )
    .await;
    assert_eq!(
        answered.status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {answered:?}"
    );
    let stated = rejected(&answered);
    assert_eq!(
        stated, UNAUTHENTICATED_KEY,
        "case {case:?}: expected the endpoint's own sentence, got {stated:?}"
    );
    let stored = delivered(&exporter.emulator).await;
    assert!(
        stored.is_empty(),
        "case {case:?}: an export that authenticated nobody must write nothing, got {stored:?}"
    );

    // And an export presenting NO credential at all, which is a different fact about the
    // request: nothing was presented to authenticate.
    let case = "an export carrying no credential at all";
    let answered = export_presenting(&exporter.emulator, None, Encoding::Json).await;
    assert_eq!(
        answered.status, ACCESS_DENIED_STATUS,
        "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {answered:?}"
    );
    let stated = rejected(&answered);
    assert_eq!(
        stated, NO_CREDENTIAL,
        "case {case:?}: expected the sentence for a request presenting nothing, got {stated:?}"
    );
    let stored = delivered(&exporter.emulator).await;
    assert!(
        stored.is_empty(),
        "case {case:?}: an export presenting no credential must write nothing, got {stored:?}"
    );
}
