// SPDX-License-Identifier: CC0-1.0

//! The WIRE FORM every modelled refusal of this service is delivered in, over the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE: a refusal answers the HTTP status the model declares for the error shape it
//! reports, names that shape in BOTH the `x-amzn-errortype` header restJson1 resolves an
//! error shape from and the body's `__type` discriminator, and fills every member the
//! shape declares `@required` — so a `ValidationException` always carries a `message` and
//! a `reason` drawn from `ValidationExceptionReason`, and the reason states which check
//! the request failed rather than a neighbouring one.
//!
//! The rows span what the rule generalises over: which operation refused (a tagging
//! write, a provider update), which error shape it reported (the modelled 400 and the
//! modelled 404), which member of the request was at fault (a map with nothing in it, an
//! identifier embedding an id no resource could carry, an identifier naming nothing, a
//! configuration union of the other provider type), and — for the two refusals whose
//! sentence is FIXED text — the exact sentence the service states. The served call at the
//! end is the control row: a request the service accepts names no error shape at all.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane::state::{
    self, ComAmazonawsCredentialbrokercontrolAwstesseracontrolplaneState as BrokerState,
};
use service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and the one the ARNs carry.
const REGION: &str = "us-east-1";

/// The endpoint an SDK addresses this service at (its `endpointPrefix`).
const BROKER_HOST: &str = "credentialbroker-control.us-east-1.amazonaws.com";

/// The header restJson1 carries the error SHAPE in, which is where an SDK resolves the
/// error class from before it looks at the body at all.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The longest id this service's ARNs can embed: `CredentialProviderPoolId` and
/// `CredentialProviderId` are `^[a-z0-9]{1,64}$`, from `smithy_query(query="shape",
/// shape="CredentialProviderPoolId,CredentialProviderId")`.
const RESOURCE_ID_MAX: usize = 64;

/// Every value `ValidationExceptionReason` declares, from `smithy_query(query="shape",
/// shape="ValidationExceptionReason")`. A refusal of this service may only report one of
/// them, whichever check it failed.
const VALIDATION_REASONS: &[&str] = &[
    "MISSING_REQUIRED_FIELD",
    "INVALID_FIELD_VALUE",
    "INVALID_SECRET_REFERENCE",
    "FIELD_COMBINATION_INVALID",
    "UNSUPPORTED_CONFIGURATION",
    "IMMUTABLE_FIELD_CHANGE",
    "IDEMPOTENT_PARAMETER_MISMATCH",
    "INVALID_IDENTITY_CENTER_INSTANCE_REFERENCE",
    "KMS_KEY_NOT_FOUND",
    "KMS_KEY_DISABLED",
    "KMS_KEY_INVALID_STATE",
    "KMS_KEY_INVALID_USAGE",
    "INVALID_DISCOVERY_METADATA",
    "INVALID_IDP_RESPONSE",
    "SESSION_BINDING_URL_NOT_ALLOWED",
    "GRANT_TYPE_NOT_ALLOWED",
    "EXTERNAL_IDP_UNAVAILABLE",
];

/// A SigV4 credential scope naming `service`, which is how the router resolves a request
/// to it. Request authentication is off in the fixture, so the signature itself is never
/// verified.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATORTEST/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=00"
    )
}

/// One answered call: the HTTP status, the error shape the answer named in its header, and
/// the parsed body.
#[derive(Debug)]
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// The string member `name` carries, or the empty string when it carries none.
    fn text(&self, name: &str) -> String {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The error shape the body's `__type` discriminator names, which carries the shape
    /// id the bare name is the suffix of.
    fn body_shape(&self) -> String {
        self.text("__type")
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }
}

/// One emulator holding this service and the Secrets Manager a provider's credential
/// material really lives in, over ONE shared engine — as `router/src/lib.rs` mounts them.
struct Broker {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Broker {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { engine, router }
    }

    /// The same store the handlers reach.
    fn state(&self) -> engine::ServiceState<BrokerState> {
        state::service_state(&*self.engine).expect("the credential broker store is reachable")
    }

    /// Make every transition the clock owes due now, so a test observes a settled record
    /// without waiting the span out.
    fn settle_now(&self) {
        self.state().lock().settle_now();
    }

    /// One `restJson1` call to this service.
    async fn post(&self, route: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method(http::Method::POST)
            .uri(format!("https://{BROKER_HOST}{route}"))
            .header("host", BROKER_HOST)
            .header("content-type", "application/json")
            .header("authorization", authorization("credentialbroker"))
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get(ERROR_TYPE_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer {
            status,
            error_type,
            body,
        }
    }

    /// A pool named `name` carrying `tags`, settled to `READY`, reported as its id.
    async fn ready_pool(&self, name: &str, tags: &Value) -> String {
        let created = self
            .post(
                "/CreateCredentialProviderPool",
                &json!({"name": name, "tags": tags}),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "the fixture pool {name:?} must be accepted, got {created:?}"
        );
        self.settle_now();
        created.text("credentialProviderPoolId")
    }

    /// A provider of `pool_id` created with `configuration`, settled, reported as its id.
    async fn ready_provider(&self, pool_id: &str, name: &str, configuration: &Value) -> String {
        let created = self
            .post(
                "/CreateCredentialProvider",
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "name": name,
                    "providerConfigurationInput": configuration,
                }),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "the fixture provider {name:?} must be accepted, got {created:?}"
        );
        self.settle_now();
        created.text("credentialProviderId")
    }

    /// The tag set `ListTagsForResource` reports for `resource_arn`.
    async fn list_tags(&self, resource_arn: &str) -> Value {
        let listed = self
            .post(
                "/ListTagsForResource",
                &json!({"resourceArn": resource_arn}),
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "the tag listing of {resource_arn:?} must be served, got {listed:?}"
        );
        listed.body.get("tags").cloned().unwrap_or(Value::Null)
    }

    /// The provider type the store holds for `provider_id` under `pool_id`.
    async fn provider_type(&self, pool_id: &str, provider_id: &str) -> String {
        let read = self
            .post(
                "/GetCredentialProvider",
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "credentialProviderIdentifier": provider_id,
                }),
            )
            .await;
        assert_eq!(
            read.status, 200,
            "the fixture provider {provider_id:?} must read back, got {read:?}"
        );
        read.text("providerType")
    }
}

/// The configuration of an `API_KEY` provider whose key the service stores in a secret it
/// owns — the smallest configuration a create is accepted with.
fn api_key_configuration(material: &str) -> Value {
    json!({"apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": material}}})
}

/// The configuration of an `OAUTH` provider, which is the OTHER member of
/// `CredentialProviderConfigurationInput`.
fn oauth_configuration(client_id: &str) -> Value {
    json!({
        "oauthConfiguration": {
            "allowedGrantTypes": ["CLIENT_CREDENTIALS"],
            "vendorConfigurationInput": {
                "githubConfiguration": {
                    "clientAuthenticationConfiguration": {
                        "clientId": client_id,
                        "clientSecret": {"clientSecret": "gh-secret-value"},
                    }
                }
            },
        }
    })
}

/// The ARN a pool id has in this emulator's account and Region.
fn pool_arn(pool_id: &str) -> String {
    format!(
        "arn:aws:credentialbroker:{REGION}:{}:credentialproviderpool/{pool_id}",
        ::engine::emulator_account_id()
    )
}

/// The ARN a provider id has under its pool in this emulator's account and Region.
fn provider_arn(pool_id: &str, provider_id: &str) -> String {
    format!("{}/credentialprovider/{provider_id}", pool_arn(pool_id))
}

/// One row of the table: the request, and the refusal the service must answer it with.
struct Refusal {
    case: &'static str,
    route: &'static str,
    request: Value,
    status: u16,
    shape: &'static str,
    /// The `ValidationExceptionReason` the refusal must report, or `None` for an error
    /// shape that declares no `reason` member.
    reason: Option<&'static str>,
    /// The sentence the refusal must state, for a refusal whose text is FIXED for its
    /// error class, or `None` where this row only pins the shape and the reason.
    message: Option<&'static str>,
}

#[tokio::test]
async fn every_modelled_refusal_states_its_shape_and_reason_on_the_wire() {
    let broker = Broker::new();
    let held = json!({"env": "test"});
    let pool_id = broker.ready_pool("wire-form-pool", &held).await;
    let api_key_id = broker
        .ready_provider(&pool_id, "wire-api-key", &api_key_configuration("material"))
        .await;
    let oauth_id = broker
        .ready_provider(&pool_id, "wire-oauth", &oauth_configuration("client-id"))
        .await;

    let pool = pool_arn(&pool_id);
    let provider = provider_arn(&pool_id, &api_key_id);
    // An ARN of the modelled form whose embedded id is one character longer than an id
    // can be, so it names no resource that could ever exist.
    let over_long = pool_arn(&"a".repeat(RESOURCE_ID_MAX + 1));
    // An ARN of the modelled form, within every bound, that names no pool this account
    // holds.
    let unheld = pool_arn("cpp0000000000000");

    let rows = vec![
        Refusal {
            case: "an empty tag map on a pool",
            route: "/TagResource",
            request: json!({"resourceArn": pool, "tags": {}}),
            status: 400,
            shape: "ValidationException",
            reason: Some("MISSING_REQUIRED_FIELD"),
            message: Some("Tags are missing from request"),
        },
        Refusal {
            case: "an empty tag map on a provider",
            route: "/TagResource",
            request: json!({"resourceArn": provider, "tags": {}}),
            status: 400,
            shape: "ValidationException",
            reason: Some("MISSING_REQUIRED_FIELD"),
            message: Some("Tags are missing from request"),
        },
        Refusal {
            case: "an ARN embedding an id longer than one can be",
            route: "/TagResource",
            request: json!({"resourceArn": over_long, "tags": {"team": "identity"}}),
            status: 400,
            shape: "ValidationException",
            reason: Some("INVALID_FIELD_VALUE"),
            message: None,
        },
        Refusal {
            case: "an ARN naming a pool this account does not hold",
            route: "/TagResource",
            request: json!({"resourceArn": unheld, "tags": {"team": "identity"}}),
            status: 404,
            shape: "ResourceNotFoundException",
            reason: None,
            message: None,
        },
        Refusal {
            case: "an OAuth configuration on an API key provider",
            route: "/UpdateCredentialProvider",
            request: json!({
                "credentialProviderPoolIdentifier": pool_id,
                "credentialProviderIdentifier": api_key_id,
                "providerConfigurationInput": oauth_configuration("other-client"),
            }),
            status: 400,
            shape: "ValidationException",
            reason: Some("UNSUPPORTED_CONFIGURATION"),
            message: Some(
                "configuration must specify apiKeyConfiguration for an API key credential \
                 provider.",
            ),
        },
        Refusal {
            case: "an API key configuration on an OAuth provider",
            route: "/UpdateCredentialProvider",
            request: json!({
                "credentialProviderPoolIdentifier": pool_id,
                "credentialProviderIdentifier": oauth_id,
                "providerConfigurationInput": api_key_configuration("other-material"),
            }),
            status: 400,
            shape: "ValidationException",
            reason: Some("UNSUPPORTED_CONFIGURATION"),
            message: Some(
                "configuration must specify oauthConfiguration for an OAuth credential \
                 provider.",
            ),
        },
        Refusal {
            case: "a provider identifier nothing minted",
            route: "/UpdateCredentialProvider",
            request: json!({
                "credentialProviderPoolIdentifier": pool_id,
                "credentialProviderIdentifier": "cpr0000000000000",
                "name": "renamed",
            }),
            status: 404,
            shape: "ResourceNotFoundException",
            reason: None,
            message: None,
        },
    ];

    for row in &rows {
        let case = row.case;
        let answered = broker.post(row.route, &row.request).await;
        assert_eq!(
            answered.status, row.status,
            "case {case:?}: expected HTTP {}, got {answered:?}",
            row.status
        );
        assert_eq!(
            answered.error_type, row.shape,
            "case {case:?}: restJson1 resolves the error shape from {ERROR_TYPE_HEADER}, so it \
             must name {:?}, got {answered:?}",
            row.shape
        );
        assert_eq!(
            answered.body_shape(),
            row.shape,
            "case {case:?}: the body's __type must name the same shape, got {answered:?}"
        );
        assert!(
            !answered.text("message").is_empty(),
            "case {case:?}: the refusal's required message must be present, got {answered:?}"
        );
        if let Some(message) = row.message {
            assert_eq!(
                answered.text("message"),
                message,
                "case {case:?}: expected the sentence this error class states, got {answered:?}"
            );
        }
        match row.reason {
            Some(reason) => {
                assert!(
                    VALIDATION_REASONS.contains(&answered.text("reason").as_str()),
                    "case {case:?}: the required reason must be a value the model declares, got \
                     {answered:?}"
                );
                assert_eq!(
                    answered.text("reason"),
                    reason,
                    "case {case:?}: expected the reason for the check the request failed, got \
                     {answered:?}"
                );
            }
            None => assert!(
                answered.body.get("reason").is_none(),
                "case {case:?}: {} declares no reason member, got {answered:?}",
                row.shape
            ),
        }
    }

    // "The request was rejected before any change was made": every refusal above left the
    // resources it named exactly as they were.
    assert_eq!(
        broker.list_tags(&pool).await,
        held,
        "the refused tagging writes must leave the pool's stored tag set as it was"
    );
    assert_eq!(
        broker.provider_type(&pool_id, &api_key_id).await,
        "API_KEY",
        "the refused update must leave the API key provider's type as it was"
    );
    assert_eq!(
        broker.provider_type(&pool_id, &oauth_id).await,
        "OAUTH",
        "the refused update must leave the OAuth provider's type as it was"
    );

    // The control row: a request the service accepts names no error shape at all, so the
    // header above is what distinguishes a refusal and not something every answer carries.
    let served = broker
        .post(
            "/TagResource",
            &json!({"resourceArn": pool, "tags": {"team": "identity"}}),
        )
        .await;
    assert_eq!(
        served.status, 200,
        "case \"one tag named\": the write must be served, got {served:?}"
    );
    assert!(
        served.error_type.is_empty(),
        "case \"one tag named\": a served answer must name no error shape, got {served:?}"
    );
    assert_eq!(
        broker.list_tags(&pool).await,
        json!({"env": "test", "team": "identity"}),
        "case \"one tag named\": the served pair must be the only change"
    );
}
