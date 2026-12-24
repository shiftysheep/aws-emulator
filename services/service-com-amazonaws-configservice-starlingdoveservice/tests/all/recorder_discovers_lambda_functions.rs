// SPDX-License-Identifier: CC0-1.0

//! The AWS Lambda functions a running configuration recorder discovers.
//!
//! The rule pinned here: **while a configuration recorder is recording and its recording
//! group covers a resource type Config records, every resource of that type the account
//! holds in the owning service is recorded as a configuration item read from that service's
//! own API — so a Lambda function this account holds is listed as a discovered
//! `AWS::Lambda::Function`, under the name Lambda knows it by, with a configuration history
//! whose document is the function as Lambda reports it.** The rule is one rule over every
//! observable type; this suite drives it over `AWS::Lambda::Function`, which no
//! `PutResourceConfig` call ever mentions.
//!
//! The rows differ along what the function IS — its runtime, its handler, the memory and the
//! timeout it runs under, its description and the size of its deployment package — because
//! none of that changes whether the recorder discovers it, and all of it is what the recorded
//! document has to carry.
//!
//! Config and Lambda are mounted on ONE engine: the recorder reads the functions it records
//! from Lambda's own API, so without Lambda mounted there is nothing to discover. Config is
//! driven over the wire the way a client drives it, and Lambda over its own REST surface on
//! the same router.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and the Region the functions live in: a
/// configuration recorder records the resources of its own Region.
const REGION: &str = "us-west-2";

/// The resource type Config records a Lambda function under — the `AWS::Lambda::Function`
/// entry of `com.amazonaws.configservice#ResourceType`, from `smithy_query(query="shape",
/// shape="ResourceType")`.
const FUNCTION_RESOURCE_TYPE: &str = "AWS::Lambda::Function";

/// The recording strategy a group that ENUMERATES the types it records uses
/// (`RecordingStrategy$useOnly`, from `smithy_query(query="shape",
/// shape="RecordingStrategyType")`).
const INCLUSION_BY_RESOURCE_TYPES: &str = "INCLUSION_BY_RESOURCE_TYPES";

/// The recorder every test writes.
const RECORDER_NAME: &str = "the-recorder";

/// Where `CreateFunction` is bound (`POST /2015-03-31/functions`).
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The execution role every function below names: a role of ANOTHER account, which this
/// emulator's IAM is not the one to answer about, so no IAM has to be mounted for a function
/// to be created. What the recorder records is the role the function NAMES, whatever account
/// holds it.
const EXECUTION_ROLE: &str = "arn:aws:iam::123456789012:role/recorded-function-role";

/// How long a poll waits for the observation the clock owes. A pass falls due a fraction of
/// a second after the call that makes it due, so this is many passes' worth of slack and not
/// a span the behaviour depends on: the deadline is here only so a condition that never holds
/// reports what the read did answer instead of hanging.
const CONVERGENCE_BUDGET: Duration = Duration::from_secs(60);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Config and Lambda over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// One Config call (`awsJson1_1`) that must answer 200.
    async fn config(&self, operation: &str, body: &Value) -> Value {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/config/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=deadbeef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("config.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("StarlingDoveService.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// One Lambda `restJson1` call, as its status and parsed body.
    async fn lambda(&self, method: &str, uri: &str, body: Option<&Value>) -> (u16, Value) {
        let payload = body
            .map(|value| value.to_string().into_bytes())
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("lambda.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/lambda/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(payload))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// A recorder recording Lambda functions and nothing else, with the delivery channel a
    /// recorder needs, started.
    async fn recording(&self) {
        self.config(
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": RECORDER_NAME,
                    "roleARN": format!(
                        "arn:aws:iam::{}:role/config-role",
                        engine::emulator_account_id()
                    ),
                    "recordingGroup": {
                        "allSupported": false,
                        "resourceTypes": [FUNCTION_RESOURCE_TYPE],
                        "recordingStrategy": { "useOnly": INCLUSION_BY_RESOURCE_TYPES },
                    },
                }
            }),
        )
        .await;
        self.config(
            "PutDeliveryChannel",
            &json!({ "DeliveryChannel": { "s3BucketName": "config-delivery" } }),
        )
        .await;
        self.config(
            "StartConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": RECORDER_NAME }),
        )
        .await;
    }

    /// Create ONE function through Lambda's own API and answer the ARN Lambda minted for it.
    /// Config is told nothing about it.
    async fn create_function(&self, held: &Held) -> String {
        let mut request = json!({
            "FunctionName": held.name,
            "Role": EXECUTION_ROLE,
            "Runtime": held.runtime,
            "Handler": held.handler,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(
                    crate::custom_lambda_rule_evaluation::package(held.source),
                ),
            },
        });
        if let Some(memory_size) = held.memory_size {
            request["MemorySize"] = json!(memory_size);
        }
        if let Some(timeout) = held.timeout {
            request["Timeout"] = json!(timeout);
        }
        if let Some(description) = held.description {
            request["Description"] = json!(description);
        }
        let (status, created) = self.lambda("POST", FUNCTIONS_URI, Some(&request)).await;
        assert_eq!(
            status, 201,
            "case {:?}: CreateFunction answered {status} {created}",
            held.case
        );
        created["FunctionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no FunctionArn in {created}", held.case))
            .to_string()
    }

    /// The function `name` as `GetFunctionConfiguration` reports it, which is what the
    /// recorded configuration item has to agree with.
    async fn function_configuration(&self, case: &str, name: &str) -> Value {
        let (status, read) = self
            .lambda(
                "GET",
                &format!("{FUNCTIONS_URI}/{name}/configuration"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetFunctionConfiguration answered {status} {read}"
        );
        read
    }

    /// The resource identifiers `ListDiscoveredResources` reports for the function type.
    async fn discovered(&self) -> Vec<Value> {
        let body = self
            .config(
                "ListDiscoveredResources",
                &json!({ "resourceType": FUNCTION_RESOURCE_TYPE }),
            )
            .await;
        body["resourceIdentifiers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// The configuration items `GetResourceConfigHistory` reports for the function `name`.
    async fn history(&self, name: &str) -> Vec<Value> {
        let body = self
            .config(
                "GetResourceConfigHistory",
                &json!({ "resourceType": FUNCTION_RESOURCE_TYPE, "resourceId": name }),
            )
            .await;
        body["configurationItems"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
}

/// One function the recorder must discover: what the row exercises, and what the function IS.
struct Held {
    case: &'static str,
    name: &'static str,
    runtime: &'static str,
    handler: &'static str,
    memory_size: Option<i64>,
    timeout: Option<i64>,
    description: Option<&'static str>,
    source: &'static str,
}

/// The functions this suite spans, one per row: they differ along the runtime, the handler,
/// the memory and timeout the function runs under, whether it carries a description at all,
/// and the size of the deployment package behind it.
const HELD: [Held; 4] = [
    Held {
        case: "a function on the defaults, with no description",
        name: "recorded-default-function",
        runtime: "python3.12",
        handler: "lambda_function.lambda_handler",
        memory_size: None,
        timeout: None,
        description: None,
        source: "def lambda_handler(event, context):\n    return {}\n",
    },
    Held {
        case: "a function with its own memory, timeout and description",
        name: "recorded-sized-function",
        runtime: "python3.11",
        handler: "app.handler",
        memory_size: Some(512),
        timeout: Some(42),
        description: Some("the nightly evaluator"),
        source: "def handler(event, context):\n    return {'ok': True}\n",
    },
    Held {
        case: "a function of another language's runtime",
        name: "recorded-node-function",
        runtime: "nodejs20.x",
        handler: "index.handler",
        memory_size: Some(1024),
        timeout: Some(3),
        description: Some("a recorded function Config never invokes"),
        source: "exports.handler = async () => ({});\n",
    },
    Held {
        case: "a function whose package is larger",
        name: "recorded-larger-function",
        runtime: "python3.12",
        handler: "lambda_function.lambda_handler",
        memory_size: Some(256),
        timeout: Some(15),
        description: Some(""),
        source: "PADDING = 'x' * 4096\n\n\ndef lambda_handler(event, context):\n    return {}\n",
    },
];

/// Read the discovered resources until `name` is among them, and answer its identifier.
///
/// What is being waited for is the observation the recorder owes, never a value: the
/// assertion that fails at the deadline names what the read did report.
async fn await_discovered(emulator: &Emulator, case: &str, name: &str) -> Value {
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let listed = emulator.discovered().await;
        if let Some(found) = listed
            .iter()
            .find(|identifier| identifier["resourceId"] == json!(name))
        {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name} among the discovered functions, got {listed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Read the configuration history of `name` until it reports at least one item, and answer
/// the items.
async fn await_history(emulator: &Emulator, case: &str, name: &str) -> Vec<Value> {
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let items = emulator.history(name).await;
        if !items.is_empty() {
            return items;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a configuration item for {name}, got {items:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn every_lambda_function_is_recorded_as_lambda_reports_it() {
    let emulator = Emulator::new();
    emulator.recording().await;

    let mut arns = Vec::new();
    for held in &HELD {
        arns.push(emulator.create_function(held).await);
    }

    for (held, arn) in HELD.iter().zip(&arns) {
        let case = held.case;

        // The function is DISCOVERED: Config identifies it by the name Lambda knows it by,
        // which is both the recorded id and the recorded name.
        let identifier = await_discovered(&emulator, case, held.name).await;
        assert_eq!(
            (
                identifier["resourceType"].as_str(),
                identifier["resourceId"].as_str(),
                identifier["resourceName"].as_str(),
            ),
            (
                Some(FUNCTION_RESOURCE_TYPE),
                Some(held.name),
                Some(held.name),
            ),
            "case {case:?}: the discovered resource names the function it records, got \
             {identifier}"
        );

        // And it has a configuration item, which is about THAT function: the type Config
        // records a function under, the id it discovered it under, and the ARN Lambda minted.
        let items = await_history(&emulator, case, held.name).await;
        for item in &items {
            assert_eq!(
                (
                    item["resourceType"].as_str(),
                    item["resourceId"].as_str(),
                    item["resourceName"].as_str(),
                    item["arn"].as_str(),
                    item["awsRegion"].as_str(),
                ),
                (
                    Some(FUNCTION_RESOURCE_TYPE),
                    Some(held.name),
                    Some(held.name),
                    Some(arn.as_str()),
                    Some(REGION),
                ),
                "case {case:?}: every configuration item names the function it records, got \
                 {item}"
            );
        }

        // The item's configuration is the function as Lambda reports it, read back through
        // Lambda's own `GetFunctionConfiguration` rather than written by this test.
        let reported = emulator.function_configuration(case, held.name).await;
        let latest = items
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected an item, got {items:?}"));
        let configuration: Value = latest["configuration"]
            .as_str()
            .map(|document| {
                serde_json::from_str(document).unwrap_or_else(|error| {
                    panic!("case {case:?}: the configuration is JSON, got {error} in {latest}")
                })
            })
            .unwrap_or_else(|| panic!("case {case:?}: expected a configuration, got {latest}"));
        for member in [
            "functionName",
            "functionArn",
            "runtime",
            "handler",
            "role",
            "memorySize",
            "timeout",
            "codeSize",
            "codeSha256",
            "description",
            "version",
            "packageType",
        ] {
            // The recorded document names each member as Lambda names it, so the comparison
            // is member by member: `FunctionName` against `functionName`.
            let mut wire = member.to_string();
            wire.replace_range(0..1, &member[0..1].to_uppercase());
            assert_eq!(
                configuration[member],
                reported[&wire],
                "case {case:?}: the recorded {member} is the {wire} Lambda reports, got \
                 {configuration} against {reported}"
            );
        }
    }
}
