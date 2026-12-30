// SPDX-License-Identifier: CC0-1.0

//! The LOCAL HTTP INTERFACE the AWS Cloud Extensions runtime serves INSIDE the execution
//! environment of a function that mounts it: Lambda, AWS AppConfig, the AppConfig cloud
//! extension, Systems Manager, IAM and the token service over ONE engine, a `python3.x`
//! function whose `Layers` carry the runtime version AWS advertises, and a handler that reads a
//! configuration the documented way — by `POST`ing `http://localhost:5333/appconfig` with
//! `X-Amz-Target: AppConfig.GetConfiguration` and the `application/x-amz-json-1.1` body that
//! operation takes.
//!
//! RULE: an execution environment whose mounted layers include the version Lambda publishes the
//! Cloud Extensions runtime as serves, on the sandbox's loopback port 5333, the HTTP interface
//! of each extension that runtime loads — so a request addressed at an extension's base path
//! there reaches the service that emulates that extension and is answered its own answer, the
//! 200 of a served read or one of the errors its model declares; an environment that mounts no
//! such layer runs no such server and the address serves nothing.
//!
//! What grounds it: the extension's own documentation — "Serves AWS AppConfig configurations
//! and feature flags from a local cache through the AWS Cloud Extensions runtime. By default,
//! send requests to http://localhost:5333/appconfig"
//! (`smithy_query(query="doc",shape="AppConfig")` of
//! `services/service-com-amazonaws-appconfigcloudextension-appconfig`) — and the runtime layer
//! AWS advertises under the public parameter
//! `/aws/service/aws-cloudextensions/lambda-layer-<architecture>`. That interface is the ONLY
//! address those two operations are served at: the service has no regional endpoint.
//!
//! The rows differ along what the rule generalises over: which operation the read names, whether
//! what it names is deployed at all, whether the request's members are inside the bounds the
//! model declares, how the handler spelled the sandbox's loopback interface (`localhost`, the
//! address literal), whether the base path carries a trailing separator, and whether the
//! environment mounts the runtime's layer at all.
//!
//! What the owning crates' own suites pin and this one does not restate: which addresses on that
//! port name the interface and which layers serve it
//! (`crate::state::execution::cloud_extensions_runtime`), the two reads over the Extension's
//! cache (`services/service-com-amazonaws-appconfigcloudextension-appconfig/tests/all/`), and
//! AppConfig's own rules for which configuration version is in force
//! (`services/service-com-amazonaws-appconfig-amazonappconfig/tests/all/`).
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::given_role;
use crate::event_source_mappings::{await_function_active, call, router_on};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::synchronous_invoke_run::package;

/// The Region every request below is addressed to.
const REGION: &str = "us-east-1";

/// Where `CreateFunction`, `GetFunctionConfiguration` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The module and attribute the package below carries its handler as.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The runtime every function below is created with.
const RUNTIME: &str = "python3.12";

/// How long one invocation is given, as the function's own `Timeout`: well past what a run needs
/// on any host, because what is under test is what the environment serves rather than how fast an
/// interpreter gets through the handler.
const FUNCTION_TIMEOUT: i64 = 120;

/// The public parameter the Cloud Extensions runtime's 64-bit x86 layer version is advertised
/// under.
const RUNTIME_PARAMETER: &str = "/aws/service/aws-cloudextensions/lambda-layer-x86_64";

/// The base path the AppConfig extension's interface is served under, and the operation prefix
/// its `X-Amz-Target` carries.
const APPCONFIG_PATH: &str = "/appconfig";
const TARGET_PREFIX: &str = "AppConfig";

/// The `LocationUri` that selects AppConfig's own hosted configuration store.
const HOSTED: &str = "hosted";

/// The `Type` of a configuration profile whose content is a feature flag document, and the
/// schema version such a document declares.
const FEATURE_FLAGS_TYPE: &str = "AWS.AppConfig.FeatureFlags";
const FLAG_SCHEMA_VERSION: &str = "1";

/// The state AppConfig reports for a deployment that has finished rolling out.
const COMPLETE: &str = "COMPLETE";

/// How long a condition is looked for again, and how long the looking goes on. Generous on
/// purpose: what is waited for is the CONDITION, re-read until it holds, so a loaded host only
/// takes more turns of the loop.
const LOOK: Duration = Duration::from_millis(20);
const SETTLED_BY: Duration = Duration::from_secs(120);

/// The handler every row runs: it sends the ONE request the event names to the extension's own
/// interface — the host, port and path the event states, carrying the operation and the body it
/// names — and reports what the client was answered, so what is asserted is what the execution
/// environment served the guest.
const HANDLER_SOURCE: &str = r#"
import json
import urllib.error
import urllib.request


def lambda_handler(event, context):
    url = "http://{}:{}{}".format(
        event.get("host", "localhost"), event.get("port", 5333), event["path"]
    )
    body = json.dumps(event.get("input") or {}).encode("utf-8")
    sent = urllib.request.Request(
        url,
        data=body,
        headers={
            "Content-Type": "application/x-amz-json-1.1",
            "X-Amz-Target": event["target"],
        },
        method="POST",
    )
    answered = {"url": url}
    try:
        with urllib.request.urlopen(sent, timeout=20) as answer:
            answered["served"] = True
            answered["status"] = answer.status
            answered["body"] = answer.read().decode("utf-8")
    except urllib.error.HTTPError as refused:
        answered["served"] = False
        answered["status"] = refused.code
        answered["headers"] = dict(refused.headers)
        answered["body"] = refused.read().decode("utf-8")
    except Exception as failed:
        answered["served"] = False
        answered["error"] = type(failed).__name__
        answered["message"] = str(failed)
    return answered
"#;

/// Lambda over the SAME engine as AWS AppConfig, the AppConfig cloud extension, Systems Manager,
/// the IAM store the execution role lives in and the token service its session is minted by —
/// what `core/router` assembles. The read the interface serves is dispatched back into this
/// router, so the configuration it answers with is the one this suite deployed.
fn interface_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(&engine);
    router.register_service(
        service_com_amazonaws_appconfig_amazonappconfig::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_appconfigcloudextension_appconfig::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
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

/// What one AppConfig call answered: the status, the headers and the body as they stand.
struct Answered {
    status: u16,
    headers: ::http::HeaderMap,
    body: ::bytes::Bytes,
}

impl Answered {
    /// The body as the document a client parses, or `Value::Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The value of one header, or `None` when the answer carries none.
    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .map(|value| String::from_utf8_lossy(value.as_bytes()).to_string())
    }

    /// The body as text, for a failure message.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// One AppConfig control-plane call over its own `restJson1` wire.
async fn appconfig(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    content_type: &str,
    body: Vec<u8>,
) -> Answered {
    let host = format!("appconfig.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", content_type)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/appconfig/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed AppConfig request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answered {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// One AppConfig call carrying a JSON document, which must be served; answers the document it
/// answered.
async fn appconfig_ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Value {
    let payload = body
        .as_ref()
        .map(|value| value.to_string().into_bytes())
        .unwrap_or_default();
    let answered = appconfig(router, method, uri, "application/json", payload).await;
    assert!(
        (200..300).contains(&answered.status),
        "case {case:?}: expected AppConfig {method} {uri} to succeed, got {} {}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// The member `member` of `document` as text.
fn text(case: &str, document: &Value, member: &str) -> String {
    document[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected {member} in {document}"))
        .to_string()
}

/// The triple a read of the extension names, as the NAMES the hierarchy was created under —
/// each identifier is "the name or ID" of its level, so a client holds the names it chose.
struct Deployed {
    application: String,
    environment: String,
    configuration: String,
}

/// Deploy `content` under `content_type` into a fresh AppConfig hierarchy, each step through that
/// service's own operation, and wait for the rollout to finish.
async fn deploy(
    router: &MultiServiceRouter,
    case: &str,
    names: (&str, &str, &str),
    profile_type: &str,
    content: &[u8],
    content_type: &str,
) -> Deployed {
    let (application_name, environment_name, profile_name) = names;
    let application = appconfig_ok(
        router,
        case,
        "POST",
        "/applications",
        Some(json!({ "Name": application_name })),
    )
    .await;
    let application_id = text(case, &application, "Id");
    let strategy = appconfig_ok(
        router,
        case,
        "POST",
        "/deploymentstrategies",
        Some(json!({
            "Name": format!("{application_name}-all-at-once"),
            "DeploymentDurationInMinutes": 0,
            "GrowthFactor": 100,
            "FinalBakeTimeInMinutes": 0,
            "ReplicateTo": "NONE",
        })),
    )
    .await;
    let strategy_id = text(case, &strategy, "Id");
    let environment = appconfig_ok(
        router,
        case,
        "POST",
        &format!("/applications/{application_id}/environments"),
        Some(json!({ "Name": environment_name })),
    )
    .await;
    let environment_id = text(case, &environment, "Id");
    let profile = appconfig_ok(
        router,
        case,
        "POST",
        &format!("/applications/{application_id}/configurationprofiles"),
        Some(json!({
            "Name": profile_name,
            "LocationUri": HOSTED,
            "Type": profile_type,
        })),
    )
    .await;
    let profile_id = text(case, &profile, "Id");
    // `Content` is this operation's `@httpPayload` and `ContentType` its `Content-Type` header,
    // so the bytes travel as the body a client posts and the media type as the header describing
    // them.
    let hosted = appconfig(
        router,
        "POST",
        &format!(
            "/applications/{application_id}/configurationprofiles/{profile_id}\
             /hostedconfigurationversions"
        ),
        content_type,
        content.to_vec(),
    )
    .await;
    assert!(
        (200..300).contains(&hosted.status),
        "case {case:?}: CreateHostedConfigurationVersion answered {} {}",
        hosted.status,
        hosted.text()
    );
    let version = hosted
        .header("version-number")
        .unwrap_or_else(|| panic!("case {case:?}: expected a Version-Number header"));
    let deployment = appconfig_ok(
        router,
        case,
        "POST",
        &format!("/applications/{application_id}/environments/{environment_id}/deployments"),
        Some(json!({
            "DeploymentStrategyId": strategy_id,
            "ConfigurationProfileId": profile_id,
            "ConfigurationVersion": version,
        })),
    )
    .await;
    let number = deployment["DeploymentNumber"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: no DeploymentNumber in {deployment}"));
    // The wait is on the CONDITION: the deployment's own `State`, re-read until it is the
    // terminal one, or until a deadline far beyond any span this emulator owes it.
    let uri =
        format!("/applications/{application_id}/environments/{environment_id}/deployments/{number}");
    let deadline = Instant::now() + SETTLED_BY;
    loop {
        let read = appconfig_ok(router, case, "GET", &uri, None).await;
        if read["State"] == json!(COMPLETE) {
            return Deployed {
                application: application_name.to_string(),
                environment: environment_name.to_string(),
                configuration: profile_name.to_string(),
            };
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the deployment to reach {COMPLETE}, got {read}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The ARN of the layer version the public parameter advertises — the one a client resolves the
/// runtime by, exactly as the documented procedure does.
async fn runtime_layer_arn(router: &MultiServiceRouter, case: &str) -> String {
    let host = format!("ssm.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "AmazonSSM.GetParameter")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/ssm/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(
            json!({ "Name": RUNTIME_PARAMETER }).to_string().into_bytes(),
        ))
        .expect("a well-formed Systems Manager request");
    let response = router.dispatch(request).await;
    let read: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    read["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {RUNTIME_PARAMETER} advertised no layer ARN in {read}")
        })
        .to_string()
}

/// Create the function `name` running as `role_arn` with `layers` mounted, and wait until it is
/// `Active`.
async fn given_function(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    layers: &[String],
    profile: &str,
) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Layers": layers,
            "Environment": { "Variables": { "AWS_CLOUDEXTENSIONS_PROFILE": profile } },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction {name:?} to answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// Invoke `name` with `event` and answer the payload its handler returned, asserting the run
/// itself completed.
async fn invoked(router: &MultiServiceRouter, case: &str, name: &str, event: &Value) -> Value {
    let answered = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        event,
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    let signal = answered.header("x-amz-function-error");
    let payload = answered.json();
    assert_eq!(
        signal, None,
        "case {case:?}: the handler must run to completion, got the function error {signal:?} \
         with {payload}"
    );
    payload
}

/// The body the interface answered, as the JSON document it is.
fn answered_document(case: &str, answered: &Value) -> Value {
    serde_json::from_str(answered["body"].as_str().unwrap_or_default()).unwrap_or_else(|error| {
        panic!("case {case:?}: expected a JSON document from the interface, got {error}: {answered}")
    })
}

/// RULE: an environment that mounts the Cloud Extensions runtime's layer serves the AppConfig
/// extension's interface on the sandbox's loopback port 5333, where a read is answered the
/// extension's own answer — the deployed configuration it serves from its cache, or one of the
/// errors its model declares — and an environment that mounts no such layer serves nothing there.
#[tokio::test]
async fn the_cloud_extensions_interface_serves_the_deployed_configuration() {
    let _stream = one_invocation_stream_at_a_time().await;
    let setup = "the deployed configurations, the role and the functions of the interface table";
    let router = interface_router();

    // A FREEFORM configuration, whose bytes are served unchanged, and a FEATURE FLAG profile,
    // whose flags the extension answers one at a time.
    let freeform = br#"{"limit":7,"mode":"fast"}"#;
    let configuration = deploy(
        &router,
        setup,
        ("cx-app", "cx-prod", "cx-limits"),
        "AWS.Freeform",
        freeform,
        "application/json",
    )
    .await;
    let flags = deploy(
        &router,
        setup,
        ("cx-flag-app", "cx-flag-prod", "cx-flags"),
        FEATURE_FLAGS_TYPE,
        json!({
            "version": FLAG_SCHEMA_VERSION,
            "flags": {
                "enable_checkout": {
                    "name": "enable_checkout",
                    // A flag with variants: the one a rule selects for a context that states
                    // the key it reads, and the one that states no rule, which is the default a
                    // context no rule matched is served.
                    "variants": [
                        { "name": "base" },
                        { "name": "beta", "rule": "(eq $tier \"beta\")" },
                    ],
                },
            },
            "values": { "enable_checkout": { "enabled": true, "discount": 10 } },
        })
        .to_string()
        .as_bytes(),
        "application/json",
    )
    .await;

    let role_arn = given_role(&router, setup, "cx-interface-role", None).await;
    let layer_arn = runtime_layer_arn(&router, setup).await;
    let mounted = "cx-interface-probe";
    let bare = "cx-interface-probe-without-the-runtime";
    given_function(
        &router,
        setup,
        mounted,
        &role_arn,
        std::slice::from_ref(&layer_arn),
        "cx-profile",
    )
    .await;
    given_function(&router, setup, bare, &role_arn, &[], "cx-profile").await;

    let read = json!({
        "application": configuration.application,
        "environment": configuration.environment,
        "configuration": configuration.configuration,
    });

    // The deployed configuration, read through the interface: the bytes the hosted version
    // carries, the media type it declares, and a revision of that content.
    let served = invoked(
        &router,
        "the deployed freeform configuration",
        mounted,
        &json!({
            "path": APPCONFIG_PATH,
            "target": format!("{TARGET_PREFIX}.GetConfiguration"),
            "input": read,
        }),
    )
    .await;
    assert_eq!(
        served["status"],
        json!(200),
        "expected the interface to serve the read, got {served}"
    );
    let document = answered_document("the deployed freeform configuration", &served);
    let content = base64::engine::general_purpose::STANDARD
        .decode(document["content"].as_str().unwrap_or_default())
        .expect("the content member carries a base64 blob");
    assert_eq!(
        content,
        freeform.to_vec(),
        "expected the bytes the hosted version carries, got {document}"
    );
    assert_eq!(
        document["contentType"],
        json!("application/json"),
        "expected the media type the deployed version declares, got {document}"
    );
    assert!(
        document["revision"].as_str().is_some_and(|revision| !revision.is_empty()),
        "expected a revision of the served content, got {document}"
    );

    // The same read, with the loopback interface spelled as an address literal and the base path
    // carrying a trailing separator: one interface, however a handler wrote its address.
    let again = invoked(
        &router,
        "the same read on the loopback address literal",
        mounted,
        &json!({
            "host": "127.0.0.1",
            "path": format!("{APPCONFIG_PATH}/"),
            "target": format!("{TARGET_PREFIX}.GetConfiguration"),
            "input": read,
        }),
    )
    .await;
    assert_eq!(
        answered_document("the same read on the loopback address literal", &again)["revision"],
        document["revision"],
        "expected the same content and the same revision, got {again}"
    );

    // One flag of the deployed feature flag profile, which the extension answers from the same
    // cache: the variant the request context matched, evaluated against the rules the deployed
    // document declares.
    for (case, context, variant) in [
        ("the variant a rule selects", json!({ "tier": "beta" }), "beta"),
        ("the default variant", json!({ "tier": "ga" }), "base"),
    ] {
        let flag = invoked(
            &router,
            case,
            mounted,
            &json!({
                "path": APPCONFIG_PATH,
                "target": format!("{TARGET_PREFIX}.GetFlag"),
                "input": {
                    "application": flags.application,
                    "environment": flags.environment,
                    "configuration": flags.configuration,
                    "flag": "enable_checkout",
                    "context": context,
                },
            }),
        )
        .await;
        let answered = answered_document(case, &flag);
        assert_eq!(
            (
                flag["status"].clone(),
                answered["enabled"].clone(),
                answered["variant"].clone(),
            ),
            (json!(200), json!(true), json!(variant)),
            "case {case:?}: expected the deployed flag's own switch and variant, got {flag}"
        );
    }

    // A flag the profile does not configure: the modelled refusal, naming the semantic problem
    // rather than inventing an answer.
    let missing = invoked(
        &router,
        "a flag the profile does not configure",
        mounted,
        &json!({
            "path": APPCONFIG_PATH,
            "target": format!("{TARGET_PREFIX}.GetFlag"),
            "input": {
                "application": flags.application,
                "environment": flags.environment,
                "configuration": flags.configuration,
                "flag": "no_such_flag",
            },
        }),
    )
    .await;
    let refused = answered_document("a flag the profile does not configure", &missing);
    assert_eq!(
        (
            missing["status"].clone(),
            refused["reason"].clone(),
            refused["errors"][0]["semanticError"]["problem"].clone(),
        ),
        (
            json!(400),
            json!("FIELD_VALIDATION_FAILED"),
            json!("FLAG_NOT_FOUND"),
        ),
        "expected the modelled refusal of a flag nothing configures, got {missing}"
    );
    // The class of the failure, named in the header a client of this interface reads one from,
    // under the name the interface publishes it as.
    assert_eq!(
        missing["headers"]["X-Amzn-Errortype"],
        json!("ValidationException"),
        "expected the refusal's class in the published header, got {missing}"
    );

    // A member outside the length its model declares: refused with the declared range and the
    // length tested against it, before anything is read.
    let over_long = invoked(
        &router,
        "an application identifier past its declared length",
        mounted,
        &json!({
            "path": APPCONFIG_PATH,
            "target": format!("{TARGET_PREFIX}.GetConfiguration"),
            "input": {
                "application": "a".repeat(65),
                "environment": configuration.environment,
                "configuration": configuration.configuration,
            },
        }),
    )
    .await;
    let refused = answered_document("an application identifier past its declared length", &over_long);
    assert_eq!(
        (
            over_long["status"].clone(),
            refused["reason"].clone(),
            refused["errors"][0]["fieldConstraint"]["field"].clone(),
            refused["errors"][0]["fieldConstraint"]["constraint"]["length"].clone(),
        ),
        (
            json!(400),
            json!("FIELD_VALIDATION_FAILED"),
            json!("application"),
            json!({ "min": 1, "max": 64, "tested": 65 }),
        ),
        "expected the modelled field constraint, got {over_long}"
    );

    // An environment that mounts no such layer runs no such server: the address serves nothing,
    // which is what a handler dialling it is told.
    let unserved = invoked(
        &router,
        "a function that mounts no runtime layer",
        bare,
        &json!({
            "path": APPCONFIG_PATH,
            "target": format!("{TARGET_PREFIX}.GetConfiguration"),
            "input": read,
        }),
    )
    .await;
    assert_eq!(
        unserved["served"],
        json!(false),
        "expected the address to serve nothing without the runtime layer, got {unserved}"
    );
    assert!(
        unserved["status"].is_null(),
        "expected no HTTP answer at all without the runtime layer, got {unserved}"
    );
}
