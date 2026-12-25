// SPDX-License-Identifier: CC0-1.0

//! WHAT MESSAGE a refusal reaches an in-sandbox AWS SDK for JavaScript v3 consumer with when the
//! refusal carries no message TEXT of its own: Lambda, AWS Systems Manager, Amazon DynamoDB and
//! Amazon SQS on ONE engine, a `nodejs22.x` handler that imports the runtime's bundled
//! `@aws-sdk/client-*` packages, and the message every refusal it catches reports held against
//! what the SAME request answers on the wire.
//!
//! The rule pinned here: every service exception a v3 client throws CARRIES a message — the text
//! the refusal's own document carried, and, for a refusal that carried none because its error
//! shape declares that member optional and the service answers the code alone, the fixed word the
//! client fills an empty message with ([`MESSAGE_FOR_NO_TEXT`]). A handler that reports
//! `error.message` for such a refusal — all a custom resource's provider has to report a failure
//! with — therefore reports that word rather than the empty string.
//!
//! The rows differ along what the rule generalises over: whether the refusal's document carries
//! message text at all, which service answers it (an AWS JSON service, a query-compatible one),
//! which operation is refused, and whether the shape it names is one that service's model
//! declares a class for. No row states a sentence of its own — the text each refusal carries is
//! read off the wire answer to the same request — and the one word this suite does state is the
//! one the client itself supplies.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and the one the handler's clients are built
/// with.
const REGION: &str = "us-east-1";

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The `Runtime` this function carries: a managed Node release that bundles the SDK.
const RUNTIME: &str = "nodejs22.x";

/// The `State` an invocation needs the function to be in.
const ACTIVE: &str = "Active";

/// How long the suite looks for a state the CLOCK owes before giving up. Generous, because a
/// loaded host takes far longer than an idle one; nothing here turns on how fast the host runs.
const CLOCK_BUDGET: Duration = Duration::from_secs(60);

/// How long one look waits before asking again.
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// The message a thrown service exception carries when the refusal that caused it carried no
/// message text at all: the fixed word an AWS SDK for JavaScript v3 client fills an empty message
/// with, so that an error it throws always reports something for the refusal.
const MESSAGE_FOR_NO_TEXT: &str = "UnknownError";

/// The parameter the already-held row is refused against, written by the suite before the run.
const HELD_PARAMETER: &str = "/emulator/suite/message-text";

/// A parameter name this Region and account hold nothing under.
const ABSENT_PARAMETER: &str = "/emulator/suite/no-such-parameter";

/// Lambda, AWS Systems Manager, Amazon DynamoDB and Amazon SQS over ONE shared engine, as
/// `core/router/src/lib.rs` mounts them: the handler's SDK calls are dispatched back into this
/// same router, so the refusals it catches are the ones this suite reads off the wire.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` whose credential scope names `service`, which is what routes the
/// request. The signature is never checked here.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// One AWS JSON call to a service of this emulator, as its status and its parsed body.
async fn aws_json(
    router: &MultiServiceRouter,
    service: &str,
    content_type: &str,
    target: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(service))
        .header("content-type", content_type)
        .header("x-amz-target", target)
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Lambda `restJson1` call, as its status, headers and parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &[u8],
) -> (u16, http::HeaderMap, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("authorization", authorization("lambda"))
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    let parsed: Value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).to_string()))
    };
    (parts.status.as_u16(), parts.headers, parsed)
}

/// A .zip deployment package holding `source` as `index.mjs` — one ES module, and nothing else:
/// no `node_modules`, so every `@aws-sdk/*` specifier in it is the runtime's to resolve.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("index.mjs", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// Create a `nodejs22.x` function whose code is `source`, and look for the `Active` state the
/// clock owes it until it holds or [`CLOCK_BUDGET`] passes — the wait is for the CONDITION, not
/// for a span.
async fn create_function(router: &MultiServiceRouter, case: &str, name: &str, source: &str) {
    let (status, _headers, created) = lambda(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": "index.handler",
            "Timeout": 30,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(source)),
            },
        }))
        .expect("the create body serializes"),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from CreateFunction, got {status} ({created})"
    );
    let deadline = Instant::now() + CLOCK_BUDGET;
    loop {
        let (_status, _headers, reported) = lambda(
            router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &[],
        )
        .await;
        if reported.get("State").and_then(Value::as_str) == Some(ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: AWS Lambda never reported {name} {ACTIVE}, last read {reported}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The handler every row runs: it builds the client of the service the probe names, sends the one
/// command it names, and reports what the SDK threw — its class name and, above all, the message
/// it carries.
const HANDLER_SOURCE: &str = r#"
import { SSMClient } from "@aws-sdk/client-ssm";
import * as ssm from "@aws-sdk/client-ssm";
import { DynamoDBClient } from "@aws-sdk/client-dynamodb";
import * as dynamodb from "@aws-sdk/client-dynamodb";
import { SQSClient } from "@aws-sdk/client-sqs";
import * as sqs from "@aws-sdk/client-sqs";

const SERVICES = {
    ssm: { Client: SSMClient, package: ssm },
    dynamodb: { Client: DynamoDBClient, package: dynamodb },
    sqs: { Client: SQSClient, package: sqs },
};

export const handler = async (event) => {
    const probes = {};
    for (const probe of event.probes) {
        const held = SERVICES[probe.service];
        const Command = held === undefined
            ? undefined
            : held.package[probe.operation + "Command"];
        if (held === undefined || Command === undefined) {
            probes[probe.case] = { bound: false };
            continue;
        }
        const client = new held.Client({ region: event.region });
        try {
            const answered = await client.send(new Command(probe.input));
            probes[probe.case] = {
                threw: false,
                httpStatusCode: answered.$metadata.httpStatusCode,
            };
        } catch (error) {
            probes[probe.case] = {
                threw: true,
                name: error.name,
                message: error.message,
                // What a provider reports a failure with is the message alone, so whether there
                // IS one is part of what this reports.
                hasMessage: typeof error.message === "string" && error.message.length > 0,
                httpStatusCode: error.$metadata === undefined
                    ? null
                    : error.$metadata.httpStatusCode,
            };
        }
    }
    return { probes };
};
"#;

/// One probe: the service, the operation, the input, and the one stated fact — whether the
/// refusal's own document carries message TEXT.
struct Probe {
    case: &'static str,
    /// The token the client package of the called service is published under, which is what the
    /// handler builds its client from.
    service: &'static str,
    /// The `x-amz-target` prefix that service names its operations under, and the content type
    /// its AWS JSON generation travels on.
    target_prefix: &'static str,
    content_type: &'static str,
    operation: &'static str,
    input: fn() -> Value,
    /// Whether the refusal this probe earns carries message text of its own.
    carries_text: bool,
}

/// `application/x-amz-json-1.1`, the content type the AWS JSON 1.1 services below travel on.
const JSON_1_1: &str = "application/x-amz-json-1.1";

/// `application/x-amz-json-1.0`, the one DynamoDB and Amazon SQS travel on.
const JSON_1_0: &str = "application/x-amz-json-1.0";

/// The rows: three refusals of one AWS JSON service whose error shape words NO message (one per
/// operation that reports a name it holds no parameter for), one of that same service that DOES
/// word one, one of another AWS JSON service, and one of a query-compatible service — whose
/// refusals carry the legacy vocabulary beside the modelled shape.
const PROBES: &[Probe] = &[
    Probe {
        // `ParameterNotFound`'s `message` is an optional member
        // (`smithy_query(query="shape", shape="ParameterNotFound",
        // model_path="services/service-com-amazonaws-ssm-amazonssm/smithy-model/\
        // com-amazonaws-ssm-amazonssm.json")`), and Parameter Store words none for a name it
        // holds no parameter for.
        case: "a parameter no name resolves, read",
        service: "ssm",
        target_prefix: "AmazonSSM",
        content_type: JSON_1_1,
        operation: "GetParameter",
        input: || json!({ "Name": ABSENT_PARAMETER }),
        carries_text: false,
    },
    Probe {
        case: "a parameter no name resolves, deleted",
        service: "ssm",
        target_prefix: "AmazonSSM",
        content_type: JSON_1_1,
        operation: "DeleteParameter",
        input: || json!({ "Name": ABSENT_PARAMETER }),
        carries_text: false,
    },
    Probe {
        case: "a parameter no name resolves, its history read",
        service: "ssm",
        target_prefix: "AmazonSSM",
        content_type: JSON_1_1,
        operation: "GetParameterHistory",
        input: || json!({ "Name": ABSENT_PARAMETER }),
        carries_text: false,
    },
    Probe {
        // The same service's refusal for a name it DOES hold, which words a sentence of its own:
        // the row that keeps the rule from being "every refusal reports the fixed word".
        case: "a name the store already holds, created without an overwrite",
        service: "ssm",
        target_prefix: "AmazonSSM",
        content_type: JSON_1_1,
        operation: "PutParameter",
        input: || json!({ "Name": HELD_PARAMETER, "Value": "again", "Type": "String" }),
        carries_text: true,
    },
    Probe {
        case: "a table the service does not hold",
        service: "dynamodb",
        target_prefix: "DynamoDB_20120810",
        content_type: JSON_1_0,
        operation: "GetItem",
        input: || json!({
            "TableName": "no-such-table",
            "Key": { "id": { "S": "one" } },
        }),
        carries_text: true,
    },
    Probe {
        case: "a queue the service does not hold, read through a query-compatible service",
        service: "sqs",
        target_prefix: "AmazonSQS",
        content_type: JSON_1_0,
        operation: "GetQueueUrl",
        input: || json!({ "QueueName": "no-such-queue" }),
        carries_text: true,
    },
];

/// What the SAME request answers on the wire: the error SHAPE its document names in `__type`, and
/// the message it carries under either spelling an AWS JSON refusal writes one in — empty for a
/// refusal that carries none.
async fn refusal_on_the_wire(router: &MultiServiceRouter, probe: &Probe) -> (String, String) {
    let case = probe.case;
    let (status, answered) = aws_json(
        router,
        probe.service,
        probe.content_type,
        &format!("{}.{}", probe.target_prefix, probe.operation),
        &(probe.input)(),
    )
    .await;
    assert!(
        status >= 400,
        "case {case:?}: this probe is a refusal, so the same request must be refused on the wire, \
         got {status} with {answered}"
    );
    let shape = answered["__type"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the answer to name its error shape in __type, got \
                 {answered}"
            )
        })
        .split('#')
        .next_back()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string();
    let message = answered["message"]
        .as_str()
        .or_else(|| answered["Message"].as_str())
        .unwrap_or_default()
        .to_string();
    (shape, message)
}

/// RULE: a refusal reaches a bundled v3 client carrying the message its own document carried, and
/// — where that document carried no message text at all — the fixed word the client fills an
/// empty message with, never the empty string.
#[tokio::test]
async fn a_refusal_with_no_message_text_reaches_a_bundled_v3_client_under_the_clients_own_word() {
    let router = router();
    let case = "the message a bundled v3 client reports a refusal with";

    let (status, written) = aws_json(
        &router,
        "ssm",
        JSON_1_1,
        "AmazonSSM.PutParameter",
        &json!({ "Name": HELD_PARAMETER, "Value": "held", "Type": "String" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from PutParameter, got {status} ({written})"
    );

    create_function(&router, case, "refusal-message-caller", HANDLER_SOURCE).await;

    let probes: Vec<Value> = PROBES
        .iter()
        .map(|probe| {
            json!({
                "case": probe.case,
                "service": probe.service,
                "operation": probe.operation,
                "input": (probe.input)(),
            })
        })
        .collect();
    let (status, headers, payload) = lambda(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/refusal-message-caller/invocations"),
        json!({ "region": REGION, "probes": probes }).to_string().as_bytes(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Invoke, got {status} ({payload})"
    );
    assert_eq!(
        headers
            .get("x-amz-function-error")
            .and_then(|value| value.to_str().ok()),
        None,
        "case {case:?}: the handler must run to completion, got {payload}"
    );

    for probe in PROBES {
        let case = probe.case;
        let reported = &payload["probes"][case];
        assert_eq!(
            reported["threw"],
            json!(true),
            "case {case:?}: the call must be refused inside the sandbox, got {reported}"
        );

        let (shape, carried) = refusal_on_the_wire(&router, probe).await;
        // The NAME is the shape the refusal itself named: the message is what the client fills in,
        // never the name.
        assert_eq!(
            reported["name"],
            json!(shape),
            "case {case:?}: expected the thrown error to be named after the shape the answer \
             named ({shape}), got {reported}"
        );
        assert_eq!(
            carried.is_empty(),
            !probe.carries_text,
            "case {case:?}: expected the wire answer to {} message text, got {carried:?}",
            if probe.carries_text { "carry" } else { "carry no" }
        );

        let expected = if carried.is_empty() {
            MESSAGE_FOR_NO_TEXT.to_string()
        } else {
            carried
        };
        assert_eq!(
            reported["message"],
            json!(expected),
            "case {case:?}: expected the thrown error's message to be {expected:?}, got {reported}"
        );
        assert_eq!(
            reported["hasMessage"],
            json!(true),
            "case {case:?}: every service exception a v3 client throws carries a message, got \
             {reported}"
        );
    }
}
