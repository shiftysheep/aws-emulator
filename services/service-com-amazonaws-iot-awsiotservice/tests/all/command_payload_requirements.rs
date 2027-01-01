// SPDX-License-Identifier: CC0-1.0

//! What a COMMAND must carry to be created at all, end to end over the wire.
//!
//! Two rules, both of them about the payload a device would be handed:
//!
//! * a command of the `AWS-IoT` namespace carries the bytes its devices run, so it must state
//!   a payload source — the static `payload` ("The payload object for the static command […]
//!   that contains the instructions for the device to process") or a `payloadTemplate` ("The
//!   payload template for the dynamic command") the preprocessor renders those bytes from.
//!   The namespace compared is the one the command would be PUT IN, so a create naming no
//!   namespace is held to it too; the other namespace builds its payload through the
//!   `roleArn` it requires instead;
//! * `payloadTemplate` and `preprocessor` are the two halves of ONE dynamic command —
//!   "Configuration that determines how payloadTemplate is processed to generate command
//!   execution payload. This parameter is required for dynamic commands, along with
//!   payloadTemplate" — so a request naming one and not the other describes a command whose
//!   payload could never be rendered.
//!
//! Each is refused with the modelled `ValidationException` (HTTP 400,
//! `smithy_query(query="operation",operation="CreateCommand")`) in its own fixed sentence,
//! and no command exists afterwards: `GetCommand` answers the modelled
//! `ResourceNotFoundException` for that id.
//!
//! The table spans what the rules generalise over rather than one recorded request: the
//! namespace (named, absent, the other one), which payload members the request carries (a
//! static payload, a template with its preprocessor, a template alone, a preprocessor alone,
//! both kinds at once, neither) and whether it declares `mandatoryParameters`.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the harness signs for.
const REGION: &str = "us-east-1";

/// The two values `CommandNamespace` admits
/// (`smithy_query(query="shape",shape="CommandNamespace")`); the first is the one a create
/// naming none puts the command in.
const BASE_NAMESPACE: &str = "AWS-IoT";
const FLEETWISE_NAMESPACE: &str = "AWS-IoT-FleetWise";

/// The role the FleetWise namespace requires (`CreateCommand$roleArn`).
const FLEETWISE_ROLE: &str = "arn:aws:iam::000000000000:role/iot-fleetwise-command";

/// The modelled errors the two refusals carry.
const VALIDATION: &str = "ValidationException";
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The sentence a command of the base namespace with no payload source is refused with,
/// written out here rather than taken from the code under test.
const MISSING_PAYLOAD: &str =
    "The 'payload' field of the command is required when using the 'AWS-IoT' namespace.";

/// The sentence a request naming one half of a dynamic command is refused with.
const INCOMPLETE_DYNAMIC: &str =
    "both 'payloadTemplate' and 'preprocessor' must be set to use dynamic commands.";

/// A SigV4 `Authorization` header naming the `iot` signing name and the region.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    /// `CreateCommand`: `PUT /commands/{commandId}`.
    async fn create(&self, command_id: &str, body: &Value) -> Reply {
        self.call("PUT", &format!("/commands/{command_id}"), Some(body))
            .await
    }

    /// `GetCommand`: `GET /commands/{commandId}`, the reader that says whether the create
    /// recorded anything.
    async fn get(&self, command_id: &str) -> Reply {
        self.call("GET", &format!("/commands/{command_id}"), None)
            .await
    }
}

/// A static payload: a blob is base64 on the wire, and this is `{"cmd":"reboot"}`.
fn static_payload() -> Value {
    json!({ "content": "eyJjbWQiOiJyZWJvb3QifQ==", "contentType": "application/json" })
}

/// A payload template, whose placeholder a start fills.
const PAYLOAD_TEMPLATE: &str = "{\"target\":\"${target}\"}";

/// The preprocessor that renders a template into the bytes a device is handed.
fn preprocessor() -> Value {
    json!({ "awsJsonSubstitution": { "outputFormat": "JSON" } })
}

/// What a case expects of the create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The create is served.
    Accepted,
    /// The create is refused with this sentence, and records nothing.
    Refused(&'static str),
}

/// One row: the command id, the create body and what the create must answer.
struct Case {
    label: &'static str,
    command_id: &'static str,
    body: Value,
    expected: Expected,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "the base namespace named, with a static payload",
            command_id: "payload-named-namespace",
            body: json!({ "namespace": BASE_NAMESPACE, "payload": static_payload() }),
            expected: Expected::Accepted,
        },
        Case {
            label: "no namespace, with a static payload",
            command_id: "payload-default-namespace",
            body: json!({ "payload": static_payload() }),
            expected: Expected::Accepted,
        },
        Case {
            label: "a dynamic command: a template with its preprocessor",
            command_id: "dynamic-complete",
            body: json!({
                "namespace": BASE_NAMESPACE,
                "payloadTemplate": PAYLOAD_TEMPLATE,
                "preprocessor": preprocessor(),
                "mandatoryParameters": [{ "name": "target", "type": "STRING" }],
            }),
            expected: Expected::Accepted,
        },
        Case {
            label: "both payload kinds at once, with the preprocessor",
            command_id: "static-and-dynamic",
            body: json!({
                "payload": static_payload(),
                "payloadTemplate": PAYLOAD_TEMPLATE,
                "preprocessor": preprocessor(),
            }),
            expected: Expected::Accepted,
        },
        Case {
            label: "the other namespace, which builds its payload through its role",
            command_id: "fleetwise-no-payload",
            body: json!({ "namespace": FLEETWISE_NAMESPACE, "roleArn": FLEETWISE_ROLE }),
            expected: Expected::Accepted,
        },
        Case {
            label: "the base namespace named, with nothing to run",
            command_id: "named-namespace-no-payload",
            body: json!({ "namespace": BASE_NAMESPACE, "displayName": "Reboot" }),
            expected: Expected::Refused(MISSING_PAYLOAD),
        },
        Case {
            label: "no namespace and nothing to run",
            command_id: "default-namespace-no-payload",
            body: json!({}),
            expected: Expected::Refused(MISSING_PAYLOAD),
        },
        Case {
            label: "parameters but no payload source at all",
            command_id: "parameters-no-payload",
            body: json!({ "mandatoryParameters": [{ "name": "target", "type": "STRING" }] }),
            expected: Expected::Refused(MISSING_PAYLOAD),
        },
        Case {
            label: "a payload template with no preprocessor",
            command_id: "dynamic-without-preprocessor",
            body: json!({
                "payloadTemplate": PAYLOAD_TEMPLATE,
                "mandatoryParameters": [{ "name": "target", "type": "STRING" }],
            }),
            expected: Expected::Refused(INCOMPLETE_DYNAMIC),
        },
        Case {
            label: "a preprocessor with no payload template",
            command_id: "preprocessor-without-template",
            body: json!({ "payload": static_payload(), "preprocessor": preprocessor() }),
            expected: Expected::Refused(INCOMPLETE_DYNAMIC),
        },
        Case {
            label: "a preprocessor alone, in the other namespace too",
            command_id: "fleetwise-preprocessor-alone",
            body: json!({
                "namespace": FLEETWISE_NAMESPACE,
                "roleArn": FLEETWISE_ROLE,
                "preprocessor": preprocessor(),
            }),
            expected: Expected::Refused(INCOMPLETE_DYNAMIC),
        },
        Case {
            label: "an empty payload template with no preprocessor",
            command_id: "empty-template-no-preprocessor",
            // `CommandPayloadTemplateString` is `length 0..32768`, so the empty string is a
            // template the model admits — and it is still half a dynamic command.
            body: json!({ "payloadTemplate": "" }),
            expected: Expected::Refused(INCOMPLETE_DYNAMIC),
        },
    ]
}

/// RULE: a command is created only when it carries bytes its devices could run, and a refused
/// create records nothing.
#[tokio::test]
async fn a_command_is_created_only_with_the_payload_its_namespace_requires() {
    for case in cases() {
        let emulator = Emulator::new();
        let label = case.label;
        let created = emulator.create(case.command_id, &case.body).await;
        let read = emulator.get(case.command_id).await;

        match case.expected {
            Expected::Accepted => {
                assert_eq!(
                    created.status, 200,
                    "case {label:?}: the create must be served, got {created:?}"
                );
                assert_eq!(
                    created.text("commandId").as_deref(),
                    Some(case.command_id),
                    "case {label:?}: the create must report the id it recorded, got {created:?}"
                );
                assert_eq!(
                    read.status, 200,
                    "case {label:?}: the created command must be readable, got {read:?}"
                );
            }
            Expected::Refused(sentence) => {
                assert_eq!(
                    created.status, 400,
                    "case {label:?}: the create must be refused 400, got {created:?}"
                );
                assert_eq!(
                    created.text("__type").as_deref(),
                    Some(VALIDATION),
                    "case {label:?}: expected {VALIDATION}, got {created:?}"
                );
                assert_eq!(
                    created.text("message").as_deref(),
                    Some(sentence),
                    "case {label:?}: expected {sentence:?}, got {created:?}"
                );
                assert_eq!(
                    created.body.get("commandId"),
                    None,
                    "case {label:?}: a refused create reports no command, got {created:?}"
                );
                // Nothing exists afterwards: the commands plane's own not-found sentence
                // names the id the request addressed.
                assert_eq!(
                    (read.status, read.text("__type").as_deref()),
                    (404, Some(NOT_FOUND)),
                    "case {label:?}: a refused create must record nothing, got {read:?}"
                );
                assert_eq!(
                    read.text("message"),
                    Some(format!("Command {} cannot be found.", case.command_id)),
                    "case {label:?}: expected the commands plane's miss sentence, got {read:?}"
                );
            }
        }
    }
}

/// RULE: a create the payload rules refuse leaves the id FREE — the refusal is not a record —
/// so a later create of the same id carrying a payload is served.
#[tokio::test]
async fn a_refused_create_leaves_the_command_id_free() {
    let emulator = Emulator::new();
    let case = "the same id, refused and then created";
    let refused = emulator.create("retried-command", &json!({})).await;
    assert_eq!(
        (refused.status, refused.text("message").as_deref()),
        (400, Some(MISSING_PAYLOAD)),
        "case {case:?}: the first create must be refused, got {refused:?}"
    );

    let created = emulator
        .create("retried-command", &json!({ "payload": static_payload() }))
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the id must still be free, got {created:?}"
    );
    let read = emulator.get("retried-command").await;
    assert_eq!(
        (read.status, read.text("namespace")),
        (200, Some(BASE_NAMESPACE.to_string())),
        "case {case:?}: the command must read back in the base namespace, got {read:?}"
    );
}
