// SPDX-License-Identifier: CC0-1.0

//! Where a connector destination's Secrets Manager ARN may arrive on the create, over the
//! wire.
//!
//! RULE: a connector destination keeps the credentials it connects with in Secrets Manager,
//! and the model gives a `CreateConnectorDestination` two places to name the secret they
//! live in — the destination's own `SecretsManager`, and the `SecretsManager` every General
//! Authorization material of its `AuthConfig` carries (`@required` on `AuthMaterial`,
//! `smithy_query(query="shape",shape="AuthConfig,AuthMaterial")`). A request that names the
//! secret in EITHER place has named it: the create is accepted (HTTP 201) and the
//! destination reads back carrying exactly what the request supplied. A request that names
//! it in NEITHER is the only one refused, with the modelled `ValidationException` (HTTP 400)
//! and `SecretsManagerArn cannot be null or empty`, and stores nothing.
//!
//! The recorded units this was derived from
//! (`iot-managed-integrations__lambda.account-association-refused-when-connector-returns-blank-user-rejected`
//! and `-.cloud-discovery-devices-reported-by-connector-function`, whose creates name their
//! secret on one authorization material and carry no top-level `SecretsManager`) are ONE row
//! of the table below. The rows differ along what the rule generalises over: which of the two
//! places names the secret, how many materials the list carries (none, one, and the modelled
//! maximum), whether an OAuth configuration sits beside them, and which optional members the
//! create names.
//!
//! Every case drives the real restJson1 request path (`MultiServiceRouter::dispatch`), so the
//! statuses, bodies and modelled errors asserted here are the ones a client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iotmanagedintegrations_iotmanagedintegrations::state::
    MAX_GENERAL_AUTHORIZATION_MATERIALS;
use service_com_amazonaws_iotmanagedintegrations_iotmanagedintegrations::{
    ComAmazonawsIotmanagedintegrationsIotmanagedintegrationsState as ServiceState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The account id every generated emulator presents (`engine::EMULATOR_ACCOUNT_ID`), which the
/// Secrets Manager ARNs below are built for (the `SecretsManagerArn` `@pattern` requires 12
/// digits there).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The collection `CreateConnectorDestination` is bound to
/// (`smithy_query(query="operation",operation="CreateConnectorDestination")`).
const DESTINATIONS: &str = "/connector-destinations";

/// The wire error code the model's `@httpError` 400 shape is rendered under.
const VALIDATION: &str = "ValidationException";

/// The sentence the backend states for a create that names no secret anywhere, written out
/// here rather than imported so the suite pins the text a client reads.
const SECRETS_MANAGER_ARN_REASON: &str = "SecretsManagerArn cannot be null or empty";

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
}

/// A router holding one `iotmanagedintegrations` service over `engine`: the same assembly
/// `core/router` performs, with one service mounted.
fn emulator_over(engine: Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // The signature itself is not under test here, so requests are unauthenticated.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Send one request, signed for [`REGION`], and reduce the answer. The `Authorization`
/// credential scope is what routes the request to this service and names its region.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Reply {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize the request body"))
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://iotmanagedintegrations.{REGION}.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTESTTEST/20260101/{REGION}/\
                 iotmanagedintegrations/aws4_request, SignedHeaders=host, Signature=0"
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

/// `CreateCloudConnector` in [`REGION`], answering the `CloudConnectorId` it minted — the
/// connector every destination below names.
async fn cloud_connector(router: &MultiServiceRouter) -> String {
    let created = call(
        router,
        "POST",
        "/cloud-connectors",
        Some(json!({
            "Name": "partner cloud connector",
            "EndpointConfig": { "lambda": { "arn": "connector-handler" } },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "seeding a cloud connector: expected HTTP 201, got {} with body {:?}",
        created.status, created.body
    );
    created
        .string("Id")
        .expect("the connector create answers with an Id")
        .to_string()
}

/// One `SecretsManager` configuration, inside the `SecretsManagerArn` `@pattern`
/// (`^arn:aws:secretsmanager:[0-9a-zA-Z-]{1,32}:\d{12}:secret:[A-Za-z0-9/_+=.@-]{8,520}$`)
/// and the `SecretsManagerVersionId` `@length` (32..64).
fn secret(name: &str) -> Value {
    json!({
        "arn": format!("arn:aws:secretsmanager:{REGION}:{ACCOUNT}:secret:{name}-A1b2C3"),
        "versionId": "a".repeat(32),
    })
}

/// One General Authorization material: a name inside `AuthMaterialName`'s `@pattern`
/// (`^[a-zA-Z0-9=_+/-]+$`, len 1..100) and the secret its credentials live in.
fn material(name: &str) -> Value {
    json!({
        "AuthMaterialName": name,
        "SecretsManager": secret(name),
    })
}

/// An OAuth configuration carrying every member `OAuthConfig` marks `@required`
/// (`smithy_query(query="shape",shape="OAuthConfig")`).
fn o_auth() -> Value {
    json!({
        "authUrl": "https://partner.example.com/oauth2/authorize",
        "tokenUrl": "https://partner.example.com/oauth2/token",
        "tokenEndpointAuthenticationScheme": "HTTP_BASIC",
    })
}

/// One row: what an assertion calls it, the create body apart from `CloudConnectorId`, and
/// whether that body names the destination's secret in either of the two places the rule
/// admits.
struct SecretSource {
    label: &'static str,
    members: Value,
    names_a_secret: bool,
}

/// The table the rule is checked over.
fn secret_sources() -> Vec<SecretSource> {
    let every_material: Vec<Value> = (0..MAX_GENERAL_AUTHORIZATION_MATERIALS)
        .map(|index| material(&format!("partner-key-{index}")))
        .collect();
    vec![
        // Named on the destination's own `SecretsManager`.
        SecretSource {
            label: "the destination's own SecretsManager",
            members: json!({
                "AuthConfig": {},
                "SecretsManager": secret("partner-oauth"),
            }),
            names_a_secret: true,
        },
        SecretSource {
            label: "its own SecretsManager beside every optional member",
            members: json!({
                "Name": "Partner Destination",
                "Description": "Lamps and switches from the partner cloud",
                "AuthType": "OAUTH",
                "AuthConfig": { "oAuth": o_auth() },
                "SecretsManager": secret("partner-oauth"),
                "ClientToken": "token-1",
            }),
            names_a_secret: true,
        },
        // Named on an authorization material instead, which is what the recorded creates do.
        SecretSource {
            label: "one authorization material",
            members: json!({
                "Name": "material destination",
                "AuthConfig": { "GeneralAuthorization": [material("partner-key")] },
            }),
            names_a_secret: true,
        },
        SecretSource {
            label: "the most authorization materials the model admits",
            members: json!({
                "AuthConfig": { "GeneralAuthorization": every_material },
            }),
            names_a_secret: true,
        },
        SecretSource {
            label: "an authorization material beside an OAuth configuration",
            members: json!({
                "AuthType": "OAUTH",
                "AuthConfig": {
                    "oAuth": o_auth(),
                    "GeneralAuthorization": [material("partner-key")],
                },
            }),
            names_a_secret: true,
        },
        // Named in both places.
        SecretSource {
            label: "both places",
            members: json!({
                "AuthConfig": { "GeneralAuthorization": [material("partner-key")] },
                "SecretsManager": secret("partner-oauth"),
            }),
            names_a_secret: true,
        },
        // Named in neither.
        SecretSource {
            label: "neither place: the required members only",
            members: json!({ "AuthConfig": {} }),
            names_a_secret: false,
        },
        SecretSource {
            label: "neither place: an empty material list",
            members: json!({ "AuthConfig": { "GeneralAuthorization": [] } }),
            names_a_secret: false,
        },
        SecretSource {
            label: "neither place: an OAuth configuration only",
            members: json!({
                "AuthType": "OAUTH",
                "Name": "oauth destination",
                "AuthConfig": { "oAuth": o_auth() },
            }),
            names_a_secret: false,
        },
    ]
}

/// RULE: a create that names the destination's secret in EITHER place the model gives it is
/// accepted and reads back what it supplied; only a create that names it in NEITHER is
/// refused, with the backend's own sentence, storing nothing.
#[tokio::test]
async fn a_create_takes_its_secret_from_either_place_the_model_names_it() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_over(Arc::clone(&engine));
    let connector = cloud_connector(&router).await;
    let mut accepted = 0usize;

    for row in secret_sources() {
        let mut body = row.members.clone();
        body["CloudConnectorId"] = json!(connector);
        let answer = call(&router, "POST", DESTINATIONS, Some(body)).await;

        if !row.names_a_secret {
            assert_eq!(
                answer.status, 400,
                "case {:?}: expected HTTP 400, got {} with body {:?}",
                row.label, answer.status, answer.body
            );
            assert_eq!(
                answer.error_type.as_deref(),
                Some(VALIDATION),
                "case {:?}: expected the modelled {VALIDATION} code, got {:?}",
                row.label,
                answer.error_type
            );
            assert_eq!(
                answer.string("Message"),
                Some(SECRETS_MANAGER_ARN_REASON),
                "case {:?}: expected the reason {SECRETS_MANAGER_ARN_REASON:?}, got {:?}",
                row.label,
                answer.string("Message")
            );
            continue;
        }

        assert_eq!(
            answer.status, 201,
            "case {:?}: a create that names its secret must be accepted, got {} with body \
             {:?}",
            row.label, answer.status, answer.body
        );
        let id = answer
            .string("Id")
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected an Id member, got {:?}",
                    row.label, answer.body
                )
            })
            .to_string();
        accepted += 1;

        // The destination the create stored is what a read reports: the authentication
        // configuration it supplied, and a top-level `SecretsManager` only where the request
        // named one.
        let read = call(&router, "GET", &format!("{DESTINATIONS}/{id}"), None).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the created destination must read back, got {} with body {:?}",
            row.label, read.status, read.body
        );
        assert_eq!(
            read.member("AuthConfig"),
            row.members.get("AuthConfig"),
            "case {:?}: the read reports the AuthConfig the create supplied, got {:?}",
            row.label,
            read.member("AuthConfig")
        );
        assert_eq!(
            read.member("SecretsManager"),
            row.members.get("SecretsManager"),
            "case {:?}: the read reports the SecretsManager the create supplied, got {:?}",
            row.label,
            read.member("SecretsManager")
        );
    }

    assert_eq!(
        engine
            .state::<ServiceState>()
            .lock()
            .connector_destinations
            .len(),
        accepted,
        "only the creates that named a secret may have stored a destination"
    );
}
