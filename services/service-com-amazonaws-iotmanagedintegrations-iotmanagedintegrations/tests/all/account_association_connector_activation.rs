// SPDX-License-Identifier: CC0-1.0

//! The CONNECTOR behind an account association, run: a create against a connector destination
//! whose cloud connector is a Lambda function really invokes that function, and reports what
//! it answered.
//!
//! THE RULE: linking an end user's third-party account is the CONNECTOR's work, so
//! `CreateAccountAssociation` asks the cloud connector of the destination it is against to
//! activate that user — the function its `LAMBDA` endpoint names, under the connector
//! operation that activates one — and derives its answer from what the connector said: a
//! connector that NAMES the end user it activated leaves the association in the terminal
//! `ASSOCIATION_SUCCEEDED`, which a read of it reports too, while a connector that answers
//! naming NO end user linked no account at all, which is the modelled `ConflictException`
//! (HTTP 409) carrying that activation's own fixed sentence and writing nothing — the
//! destination is left holding no association. An activation nothing could establish — the
//! destination's connector names no function to ask — establishes nothing either way, so the
//! create stands as the authorization flow it starts and the record carries
//! `ASSOCIATION_IN_PROGRESS`.
//!
//! What the rows span — the FORM of the connector's answer, which is what the rule generalises
//! over: an end user named, a differently spelled end user named, an empty user id, a user id
//! of whitespace, and an answer carrying no user id member at all. Every row drives the same
//! trace; only the connector's answer differs.
//!
//! Lambda is mounted beside this service on ONE shared engine, exactly as the assembled router
//! mounts them, and every connector function here is created through Lambda's OWN
//! `CreateFunction` with a real deployment archive whose handler RUNS — so a row that passes is
//! a row where this service really handed that handler the activation event, and a handler that
//! is asked for any other operation answers a failure, which no passing row sees.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_iotmanagedintegrations_iotmanagedintegrations::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every call below is signed for.
const REGION: &str = "eu-west-1";

/// The account id every generated emulator presents (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The routes under test (`smithy_query(query="digest")`: POST `/account-associations`, GET
/// `/account-associations/{AccountAssociationId}`, POST `/cloud-connectors`, POST
/// `/connector-destinations`).
const ASSOCIATIONS: &str = "/account-associations";
const CONNECTORS: &str = "/cloud-connectors";
const CONNECTOR_DESTINATIONS: &str = "/connector-destinations";

/// Where Lambda binds `CreateFunction` and the read of one function's configuration.
const LAMBDA_FUNCTIONS: &str = "/2015-03-31/functions";

/// The wire error code the model's `ConflictException` (`@httpError` 409) renders under.
const CONFLICT: &str = "ConflictException";

/// The whole `Message` the refusal carries — this service's FIXED text for that error class,
/// written out here rather than read from the crate's own constants so this suite pins the
/// wording a client reads.
const BLANK_ACTIVATION: &str = "ActivateUser on the connector returned a blank userId.";

/// The `AssociationState` values a create answers with
/// (`smithy_query(query="shape",shape="AssociationState")`).
const SUCCEEDED: &str = "ASSOCIATION_SUCCEEDED";
const IN_PROGRESS: &str = "ASSOCIATION_IN_PROGRESS";

/// The `State` a function AWS Lambda takes invocations on reports; "during this time, you
/// can't invoke or modify the function" is what every other state means for an invocation.
const STATE_ACTIVE: &str = "Active";

/// How long this suite waits for a created function to leave the provisioning window Lambda
/// refuses invocations in, and how often it looks. Generous: what a row asserts is the answer
/// the connector gave, never how quickly this host got the function there.
const ACTIVE_BUDGET: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The environment variable the connector reads the end user it activates out of, so ONE
/// handler serves every row: what the connector answers is the row's own value.
const ACTIVATED_USER_VARIABLE: &str = "ACTIVATED_USER";

/// The connector implementation. It answers the activation the service asks for with the end
/// user its own environment names — and omits the member entirely where the environment names
/// none — while any OTHER operation it is handed is answered as unhandled, so a row only
/// passes if this service really asked for the activation.
const CONNECTOR_HANDLER: &str = r#"
import os


def handler(event, context):
    if event["payload"]["operationName"] != "AWS.ActivateUser":
        return {"header": {"responseCode": 400}, "payload": {"responseMessage": "unhandled"}}
    payload = {"responseMessage": "handled AWS.ActivateUser"}
    activated = os.environ.get("ACTIVATED_USER")
    if activated is not None:
        payload["userId"] = activated
    return {"header": {"responseCode": 200}, "payload": payload}
"#;

/// The module of the deployment package that handler lives in, and so the `Handler` the
/// function names.
const HANDLER_MODULE: &str = "index.py";
const HANDLER: &str = "index.handler";

/// The runtime the connector function runs on.
const RUNTIME: &str = "python3.13";

/// An execution role ARN inside Lambda's own `RoleArn` pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/connector-exec";

/// The name of the authorization material every destination below carries, which is also the
/// `GeneralAuthorization` each create names.
const AUTH_MATERIAL_NAME: &str = "token";

/// One HTTP answer, reduced to what the assertions read.
struct Reply {
    status: u16,
    /// The restJson1 error code, from `x-amzn-errortype`.
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    fn member(&self, name: &str) -> Option<&Value> {
        self.body.get(name).filter(|value| !value.is_null())
    }

    fn string(&self, name: &str) -> Option<&str> {
        self.member(name).and_then(Value::as_str)
    }

    /// The reason an error body carries, on the member the model declares for it.
    fn message(&self) -> &str {
        self.string("Message").unwrap_or_default()
    }

    /// The `AccountAssociationId`s a listing reports, in the order it reports them.
    fn item_ids(&self) -> Vec<&str> {
        self.member("Items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("AccountAssociationId").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// An emulator with managed integrations and Lambda mounted on ONE shared engine — the
/// assembly `core/router` performs.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not under test here, so requests are unauthenticated.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router
}

/// Send one request to `signing_name`'s endpoint in [`REGION`] and reduce the answer. The
/// `Authorization` credential scope is what routes the request to a service and names its
/// region.
async fn call_signed(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path_and_query: &str,
    body: Option<Value>,
) -> Reply {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize the request body"))
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://{signing_name}.{REGION}.amazonaws.com{path_and_query}"
        ))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTESTTEST/20260101/{REGION}/\
                 {signing_name}/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        error_type,
        body,
    }
}

/// One managed-integrations request.
async fn call_in(
    router: &MultiServiceRouter,
    method: &str,
    path_and_query: &str,
    body: Option<Value>,
) -> Reply {
    call_signed(
        router,
        "iotmanagedintegrations",
        method,
        path_and_query,
        body,
    )
    .await
}

/// A .zip deployment package holding [`CONNECTOR_HANDLER`], written in memory the way a caller
/// uploads one — which is what `FunctionCode$ZipFile` carries.
fn package() -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_MODULE, options)
            .expect("the archive entry starts");
        writer
            .write_all(CONNECTOR_HANDLER.as_bytes())
            .expect("the archive entry is written");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// Deploy the connector function `name` through Lambda's own `CreateFunction`, answering the
/// end user `activated` when it is asked for an activation — and answering an activation
/// naming no user at all when `activated` is `None`, which is what a function whose
/// environment names none does.
async fn deploy_connector(
    case: &str,
    router: &MultiServiceRouter,
    name: &str,
    activated: Option<&str>,
) -> String {
    let mut environment = serde_json::Map::new();
    if let Some(user) = activated {
        environment.insert(ACTIVATED_USER_VARIABLE.to_string(), json!(user));
    }
    let created = call_signed(
        router,
        "lambda",
        "POST",
        LAMBDA_FUNCTIONS,
        Some(json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Environment": { "Variables": Value::Object(environment) },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package()),
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected Lambda to create {name}, got {} with body {:?}",
        created.status, created.body
    );
    let arn = created
        .string("FunctionArn")
        .expect("Lambda answers a create with the function ARN it minted")
        .to_string();
    assert_eq!(
        arn,
        format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}"),
        "case {case:?}: expected the function ARN Lambda mints, got {arn:?}"
    );
    arn
}

/// Wait until Lambda reports `name` invocable, which an activation needs it to be.
///
/// Waits for the CONDITION — the function reporting itself [`STATE_ACTIVE`] — rather than for
/// any span of time.
async fn await_invocable(case: &str, router: &MultiServiceRouter, name: &str) {
    let deadline = Instant::now() + ACTIVE_BUDGET;
    loop {
        let configuration = call_signed(
            router,
            "lambda",
            "GET",
            &format!("{LAMBDA_FUNCTIONS}/{name}/configuration"),
            None,
        )
        .await;
        if configuration.status == 200 && configuration.string("State") == Some(STATE_ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name} to report {STATE_ACTIVE}, it reports {} with body \
             {:?}",
            configuration.status,
            configuration.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a connector destination against a cloud connector whose endpoint names
/// `lambda_arn`, and answer the `ConnectorDestinationId` it minted. `None` for `lambda_arn`
/// creates a connector whose endpoint names no function at all.
async fn connector_destination(
    case: &str,
    router: &MultiServiceRouter,
    lambda_arn: Option<&str>,
) -> String {
    let endpoint_config = match lambda_arn {
        Some(arn) => json!({ "lambda": { "arn": arn } }),
        None => json!({}),
    };
    let connector = call_in(
        router,
        "POST",
        CONNECTORS,
        Some(json!({
            "Name": "partner cloud connector",
            "EndpointConfig": endpoint_config,
        })),
    )
    .await;
    assert_eq!(
        connector.status, 201,
        "case {case:?}: seeding a cloud connector: expected HTTP 201, got {} with body {:?}",
        connector.status, connector.body
    );
    let connector_id = connector
        .string("Id")
        .expect("a create answers with the CloudConnectorId it minted")
        .to_string();

    let destination = call_in(
        router,
        "POST",
        CONNECTOR_DESTINATIONS,
        Some(json!({
            "CloudConnectorId": connector_id,
            // `AuthConfig$GeneralAuthorization` is the authorization material list a
            // General Authorization destination carries, each entry naming the Secrets
            // Manager secret its credentials live in
            // (`smithy_query(query="shape",shape="AuthMaterial")`).
            "AuthConfig": {
                "GeneralAuthorization": [{
                    "AuthMaterialName": AUTH_MATERIAL_NAME,
                    "SecretsManager": {
                        "arn": format!(
                            "arn:aws:secretsmanager:{REGION}:{ACCOUNT}:secret:destination-A1b2C3"
                        ),
                        "versionId": "a".repeat(32),
                    },
                }],
            },
        })),
    )
    .await;
    assert_eq!(
        destination.status, 201,
        "case {case:?}: seeding a connector destination: expected HTTP 201, got {} with body \
         {:?}",
        destination.status, destination.body
    );
    destination
        .string("Id")
        .expect("a create answers with the ConnectorDestinationId it minted")
        .to_string()
}

/// One `CreateAccountAssociation` against `destination`.
async fn create_association(router: &MultiServiceRouter, destination: &str) -> Reply {
    call_in(
        router,
        "POST",
        ASSOCIATIONS,
        Some(json!({
            "ConnectorDestinationId": destination,
            "GeneralAuthorization": { "AuthMaterialName": AUTH_MATERIAL_NAME },
        })),
    )
    .await
}

/// Every association `destination` holds, as `ListAccountAssociations` filtered on it reports
/// them.
async fn listed_for(router: &MultiServiceRouter, destination: &str) -> Reply {
    call_in(
        router,
        "GET",
        &format!("{ASSOCIATIONS}?ConnectorDestinationId={destination}"),
        None,
    )
    .await
}

/// What a row expects the create to come to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The connector activated the end user, so the association is established.
    Established,
    /// The connector named no end user, so the create is the modelled conflict.
    Refused,
}

/// One row: the end user the connector answers with, and what that makes of the create.
struct Row {
    case: &'static str,
    /// The connector function's `ACTIVATED_USER`; `None` for a connector whose answer carries
    /// no user id member at all.
    activated: Option<&'static str>,
    expected: Expected,
}

/// RULE: the state a created account association carries is the one the destination's cloud
/// connector established — an end user the connector NAMED makes the association succeeded,
/// and a connector naming none refuses the create with the modelled conflict and records
/// nothing.
#[tokio::test]
async fn an_account_association_is_what_the_connector_answered() {
    let rows = [
        Row {
            case: "a connector that names an end user",
            activated: Some("partner-user-1"),
            expected: Expected::Established,
        },
        Row {
            case: "a connector that names an end user spelled another way",
            activated: Some("PU_2.end-user@partner"),
            expected: Expected::Established,
        },
        Row {
            case: "a connector that answers an empty user id",
            activated: Some(""),
            expected: Expected::Refused,
        },
        Row {
            case: "a connector that answers a user id of whitespace",
            activated: Some("   "),
            expected: Expected::Refused,
        },
        Row {
            case: "a connector whose answer carries no user id at all",
            activated: None,
            expected: Expected::Refused,
        },
    ];

    let router = emulator();

    // Every function is deployed first, so the rows wait on one provisioning window rather
    // than one each.
    let functions: Vec<String> = {
        let mut deployed = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let name = format!("connector-handler-{index}");
            deploy_connector(row.case, &router, &name, row.activated).await;
            deployed.push(name);
        }
        deployed
    };

    for (row, function) in rows.iter().zip(functions.iter()) {
        let case = row.case;
        await_invocable(case, &router, function).await;
        let destination = connector_destination(case, &router, Some(function)).await;
        let created = create_association(&router, &destination).await;

        match row.expected {
            Expected::Established => {
                assert_eq!(
                    created.status, 201,
                    "case {case:?}: expected HTTP 201, got {} with body {:?}",
                    created.status, created.body
                );
                assert_eq!(
                    created.string("AssociationState"),
                    Some(SUCCEEDED),
                    "case {case:?}: expected the create to answer {SUCCEEDED}, got body {:?}",
                    created.body
                );
                let id = created
                    .string("AccountAssociationId")
                    .expect("a create answers with the AccountAssociationId it minted")
                    .to_string();

                // What the create wrote is what a read reports.
                let read = call_in(&router, "GET", &format!("{ASSOCIATIONS}/{id}"), None).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: reading the association back: expected HTTP 200, got {} \
                     with body {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read.string("AssociationState"),
                    Some(SUCCEEDED),
                    "case {case:?}: expected the read to report {SUCCEEDED}, got body {:?}",
                    read.body
                );
                assert_eq!(
                    read.string("ConnectorDestinationId"),
                    Some(destination.as_str()),
                    "case {case:?}: expected the read to name the destination the create was \
                     against, got body {:?}",
                    read.body
                );
                let listed = listed_for(&router, &destination).await;
                assert_eq!(
                    listed.item_ids(),
                    vec![id.as_str()],
                    "case {case:?}: expected the destination to hold the one association, got \
                     body {:?}",
                    listed.body
                );
            }
            Expected::Refused => {
                assert_eq!(
                    created.status, 409,
                    "case {case:?}: expected HTTP 409, got {} with body {:?}",
                    created.status, created.body
                );
                assert_eq!(
                    created.error_type.as_deref(),
                    Some(CONFLICT),
                    "case {case:?}: expected the modelled {CONFLICT} code, got {:?}",
                    created.error_type
                );
                assert_eq!(
                    created.message(),
                    BLANK_ACTIVATION,
                    "case {case:?}: expected the reason {BLANK_ACTIVATION:?}, got body {:?}",
                    created.body
                );
                assert!(
                    created.member("AccountAssociationId").is_none(),
                    "case {case:?}: a refused create mints no identifier, got body {:?}",
                    created.body
                );
                let listed = listed_for(&router, &destination).await;
                assert!(
                    listed.item_ids().is_empty(),
                    "case {case:?}: a refused create records nothing, got body {:?}",
                    listed.body
                );
            }
        }
    }
}

/// RULE: an activation nothing can establish refuses nothing — a destination whose cloud
/// connector names no function to ask leaves the create as the authorization flow it starts,
/// in the initial state a read reports too.
#[tokio::test]
async fn a_destination_with_no_connector_function_starts_an_authorization_flow() {
    let case = "a connector endpoint naming no function";
    let router = emulator();
    let destination = connector_destination(case, &router, None).await;

    let created = create_association(&router, &destination).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected HTTP 201, got {} with body {:?}",
        created.status, created.body
    );
    assert_eq!(
        created.string("AssociationState"),
        Some(IN_PROGRESS),
        "case {case:?}: expected the create to answer {IN_PROGRESS}, got body {:?}",
        created.body
    );
    let id = created
        .string("AccountAssociationId")
        .expect("a create answers with the AccountAssociationId it minted")
        .to_string();

    let read = call_in(&router, "GET", &format!("{ASSOCIATIONS}/{id}"), None).await;
    assert_eq!(
        read.string("AssociationState"),
        Some(IN_PROGRESS),
        "case {case:?}: expected the read to report {IN_PROGRESS}, got body {:?}",
        read.body
    );
}
