// SPDX-License-Identifier: CC0-1.0

//! The pool -> provider lifecycle end to end, over the same `MultiServiceRouter`
//! the emulator serves with, with Secrets Manager mounted beside this service
//! because a provider's secret material really lives there.
//!
//! The rules under test, each over a TABLE of inputs rather than one case:
//!
//! * `CreateCredentialProviderPool` MINTS and persists a pool: the id it reports is
//!   of the modelled form, the ARN is that id's ARN, and a later read answers the
//!   name, the encryption configuration, the Identity Center association and the
//!   timestamps the create stored — addressed by id or by ARN, which "both refer to
//!   the same pool";
//! * creation is asynchronous: the create answers `CREATING` and the pool reaches
//!   `READY` on its own, with no second call needed to move it;
//! * a repeated `clientToken` replays the SAME pool; the same token with other
//!   parameters is refused; a name the account already holds is a conflict;
//! * a provider's `providerType` is fixed by the configuration member the create
//!   set, its configuration is stored with every secret value replaced by the ARN of
//!   the secret holding it, and that secret really holds the material;
//! * a configuration the service requires on create and the request did not carry is
//!   refused, and nothing is stored;
//! * `ListCredentialProviders` reports the providers OF THAT POOL, honouring the
//!   case-sensitive `nameContains` filter, the `providerTypes` filter and
//!   `maxResults`/`nextToken` paging, and emits a token only when a further page
//!   exists;
//! * `DeleteCredentialProviderPool` is REFUSED while the pool still holds a
//!   credential provider, and once the pool is empty it answers `DELETING` and the
//!   pool is gone from the store after the deletion finishes;
//! * `DeleteCredentialProvider` answers `DELETING` and the provider leaves its pool
//!   once the deletion finishes — after which a read, a listing and a repeated
//!   delete all report the resource-not-found error, and the name it held is free;
//! * a client that polls a read to observe one of those asynchronous deletes ends on
//!   the not-found refusal worded as the API words it — the resource type the API
//!   names, the id the identifier resolves to in square brackets, and nothing else.

use std::sync::Arc;
use std::time::Duration;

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

/// A SigV4 credential scope naming `service`, which is how the router resolves a
/// request to it. Request authentication is off in the fixture, so the signature
/// itself is never verified.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATORTEST/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=00"
    )
}

/// How long a poll waits for a condition the clock owes before giving up.
/// Generous: it bounds a condition, never the speed of the host.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long each look in such a poll loop waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One answered call: the HTTP status and the parsed body.
#[derive(Debug)]
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The string member `name` carries, or the empty string when it carries none.
    fn text(&self, name: &str) -> String {
        self.at(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The member at the `/`-separated path `path`, if the body carries it. A
    /// numeric segment indexes an array, so a path can reach into a list.
    fn at(&self, path: &str) -> Option<&Value> {
        let mut here = &self.body;
        for segment in path.split('/').filter(|segment| !segment.is_empty()) {
            here = match segment.parse::<usize>() {
                Ok(index) => here.get(index)?,
                Err(_) => here.get(segment)?,
            };
        }
        Some(here)
    }

    /// The string at the `/`-separated path `path`, or the empty string.
    fn deep(&self, path: &str) -> String {
        self.at(path)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// Whether the body carries `name` at all.
    fn has(&self, name: &str) -> bool {
        self.at(name).is_some_and(|value| !value.is_null())
    }

    /// The wire error code (`__type`), as a client matches on it.
    fn error_code(&self) -> String {
        self.text("__type")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The `items` of a listing, as the ids they report.
    fn item_ids(&self) -> Vec<String> {
        self.body
            .get("items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        item.get("credentialProviderId")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// One emulator holding this service and the Secrets Manager its providers' secret
/// material lives in, over ONE shared engine — as `router/src/lib.rs` mounts them.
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

    /// Make every transition the clock owes due now, so a test observes a settled
    /// record without waiting the span out.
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
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body }
    }

    /// One `awsJson1_1` call to the emulator's own Secrets Manager.
    async fn secrets(&self, operation: &str, body: &Value) -> Answer {
        let host = format!("secretsmanager.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method(http::Method::POST)
            .uri(format!("https://{host}/"))
            .header("host", host)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("secretsmanager.{operation}"))
            .header("authorization", authorization("secretsmanager"))
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body }
    }

    /// A secret the ACCOUNT owns, holding `material` under `json_key`, as a fixture
    /// for the rows that reference a secret of the caller's own. Answers its ARN.
    async fn owned_secret(
        &self,
        name: &str,
        json_key: &str,
        material: &str,
        token: &str,
    ) -> String {
        let created = self
            .secrets(
                "CreateSecret",
                &json!({
                    "Name": name,
                    "ClientRequestToken": token,
                    "SecretString": json!({json_key: material}).to_string(),
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "the fixture secret {name:?} must be created, got {created:?}"
        );
        created.text("ARN")
    }

    async fn create_pool(&self, request: &Value) -> Answer {
        self.post("/CreateCredentialProviderPool", request).await
    }

    async fn get_pool(&self, identifier: &str) -> Answer {
        self.post(
            "/GetCredentialProviderPool",
            &json!({"credentialProviderPoolIdentifier": identifier}),
        )
        .await
    }

    async fn delete_pool(&self, identifier: &str) -> Answer {
        self.post(
            "/DeleteCredentialProviderPool",
            &json!({"credentialProviderPoolIdentifier": identifier}),
        )
        .await
    }

    async fn create_provider(&self, request: &Value) -> Answer {
        self.post("/CreateCredentialProvider", request).await
    }

    async fn get_provider(&self, pool: &str, provider: &str) -> Answer {
        self.post(
            "/GetCredentialProvider",
            &json!({
                "credentialProviderPoolIdentifier": pool,
                "credentialProviderIdentifier": provider,
            }),
        )
        .await
    }

    async fn delete_provider(&self, pool: &str, provider: &str) -> Answer {
        self.post(
            "/DeleteCredentialProvider",
            &json!({
                "credentialProviderPoolIdentifier": pool,
                "credentialProviderIdentifier": provider,
            }),
        )
        .await
    }

    async fn list_providers(&self, request: &Value) -> Answer {
        self.post("/ListCredentialProviders", request).await
    }

    /// A pool named `name`, created and settled to `READY`, as a fixture for the
    /// provider rules.
    async fn ready_pool(&self, name: &str) -> String {
        let created = self.create_pool(&json!({"name": name})).await;
        assert_eq!(
            created.status, 202,
            "the fixture pool {name:?} must be accepted, got {created:?}"
        );
        self.settle_now();
        created.text("credentialProviderPoolId")
    }

    /// A provider named `name` in the pool `pool_id`, created and settled to
    /// `READY`, as a fixture for the delete rules.
    async fn ready_provider(&self, pool_id: &str, name: &str, configuration: &Value) -> String {
        let created = self
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": name,
                "providerConfigurationInput": configuration,
            }))
            .await;
        assert_eq!(
            created.status, 202,
            "the fixture provider {name:?} must be accepted, got {created:?}"
        );
        self.settle_now();
        created.text("credentialProviderId")
    }
}

/// The configuration of an `API_KEY` provider whose key the service stores in a
/// secret it owns — the smallest configuration a create is accepted with.
fn api_key_configuration(material: &str) -> Value {
    json!({"apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": material}}})
}

/// The configuration of an `OAUTH` provider of a vendor the service knows.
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

/// Whether `id` is of the modelled form a pool and a provider id share
/// (`^[a-z0-9]{1,64}$`, from `smithy_query(query="shape",
/// shape="CredentialProviderPoolId")`).
fn is_modelled_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// The ARN a pool id has in this emulator's account and Region.
fn expected_pool_arn(pool_id: &str) -> String {
    format!(
        "arn:aws:credentialbroker:{REGION}:{}:credentialproviderpool/{pool_id}",
        ::engine::emulator_account_id()
    )
}

/// The ARN a provider id has under the pool `pool_id`.
fn expected_provider_arn(pool_id: &str, provider_id: &str) -> String {
    format!(
        "{}/credentialprovider/{provider_id}",
        expected_pool_arn(pool_id)
    )
}

/// An Identity Center instance ARN of the modelled form
/// (`^arn:aws:sso:::instance/ssoins-[0-9a-f]{16}$`).
const IDC_INSTANCE_ARN: &str = "arn:aws:sso:::instance/ssoins-0123456789abcdef";

/// RULE: a create MINTS a pool and a read answers exactly what was stored, whichever
/// spelling of the identifier the read uses.
///
/// The rows differ along what the rule generalises over: the name's shape, whether
/// the pool is encrypted with a customer managed key, a service managed one or
/// neither, whether it is associated with an Identity Center instance, and whether
/// it carries tags.
#[tokio::test]
async fn a_created_pool_is_read_back_as_it_was_stored() {
    let broker = Broker::new();
    let cases: &[(&str, Value)] = &[
        ("the plainest pool there is", json!({"name": "demo-pool"})),
        (
            "a customer managed key, an Identity Center association and tags",
            json!({
                "name": "pool.with_every-field",
                "encryptionConfiguration": {
                    "customerManaged": {"kmsKeyIdentifier": "alias/credential-broker"}
                },
                "identityCenterConfiguration": {"idcInstanceArn": IDC_INSTANCE_ARN},
                "tags": {"team": "identity", "env": "test"},
            }),
        ),
        (
            "service managed encryption, which takes no parameters",
            json!({
                "name": "s",
                "encryptionConfiguration": {"serviceManaged": {}},
            }),
        ),
        (
            "the longest name the model admits",
            json!({"name": "p".repeat(128)}),
        ),
    ];

    for (case, request) in cases {
        let created = broker.create_pool(request).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: the create must be accepted with 202, got {created:?}"
        );
        let pool_id = created.text("credentialProviderPoolId");
        assert!(
            is_modelled_id(&pool_id),
            "case {case:?}: the id must be of the modelled form, got {created:?}"
        );
        assert_eq!(
            created.text("credentialProviderPoolArn"),
            expected_pool_arn(&pool_id),
            "case {case:?}: the ARN must be that id's ARN, got {created:?}"
        );
        assert_eq!(
            created.text("name"),
            request.get("name").and_then(Value::as_str).unwrap_or(""),
            "case {case:?}: the create must report the name it stored, got {created:?}"
        );
        assert_eq!(
            created.text("status"),
            "CREATING",
            "case {case:?}: creation is asynchronous, so the create reports the transitional \
             status, got {created:?}"
        );

        // Addressed by id and by ARN: "both refer to the same pool".
        let by_id = broker.get_pool(&pool_id).await;
        let by_arn = broker.get_pool(&expected_pool_arn(&pool_id)).await;
        assert_eq!(
            by_id.status, 200,
            "case {case:?}: the read must answer 200, got {by_id:?}"
        );
        assert_eq!(
            by_id.body, by_arn.body,
            "case {case:?}: the id and the ARN must resolve to one pool, got {by_id:?} and \
             {by_arn:?}"
        );
        assert_eq!(
            by_id.text("credentialProviderPoolId"),
            pool_id,
            "case {case:?}: the read must answer the created pool, got {by_id:?}"
        );
        // A pool always HAS an encryption configuration: the one the create named, or
        // the service-managed variant for a create that named none ("Omit to encrypt
        // with a service-owned key").
        let expected_encryption = request
            .get("encryptionConfiguration")
            .cloned()
            .unwrap_or_else(|| json!({"serviceManaged": {}}));
        assert_eq!(
            by_id.at("encryptionConfiguration"),
            Some(&expected_encryption),
            "case {case:?}: the read must report the resolved encryption configuration, got \
             {by_id:?}"
        );
        assert_eq!(
            by_id.at("identityCenterConfiguration"),
            request.get("identityCenterConfiguration"),
            "case {case:?}: the Identity Center configuration must round-trip, got {by_id:?}"
        );
        assert!(
            by_id.has("createdAt") && by_id.has("updatedAt"),
            "case {case:?}: the read must report when the pool was created and updated, got \
             {by_id:?}"
        );
        // The pool's tags are not in either envelope: "The response does not include
        // the pool's tags."
        assert!(
            !created.has("tags") && !by_id.has("tags"),
            "case {case:?}: neither envelope carries the pool's tags, got {created:?} and \
             {by_id:?}"
        );

        broker.settle_now();
        let settled = broker.get_pool(&pool_id).await;
        assert_eq!(
            settled.text("status"),
            "READY",
            "case {case:?}: the pool must reach READY on its own, got {settled:?}"
        );
    }
}

/// RULE: creation is asynchronous — the pool reaches its terminal status on its own,
/// with nothing but the clock moving it. Polled for the condition, never timed.
#[tokio::test]
async fn a_created_pool_settles_to_ready_without_another_call() {
    let broker = Broker::new();
    let created = broker.create_pool(&json!({"name": "settles-on-its-own"})).await;
    assert_eq!(
        created.status, 202,
        "the create must be accepted, got {created:?}"
    );
    let pool_id = created.text("credentialProviderPoolId");

    let started = std::time::Instant::now();
    loop {
        let polled = broker.get_pool(&pool_id).await;
        if polled.text("status") == "READY" {
            break;
        }
        assert_eq!(
            polled.text("status"),
            "CREATING",
            "a pool that has not settled yet carries the transitional status, got {polled:?}"
        );
        assert!(
            started.elapsed() < CLOCK_DEADLINE,
            "the pool must reach READY on its own, got {polled:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a repeated `clientToken` replays the pool it created; the same token with
/// other parameters, and a name the account already holds, are refused — and neither
/// refusal creates anything.
#[tokio::test]
async fn an_idempotent_create_replays_its_pool_and_a_taken_name_conflicts() {
    let broker = Broker::new();
    let request = json!({
        "name": "idempotent-pool",
        "clientToken": "tok-1",
        "tags": {"team": "identity"},
    });

    let first = broker.create_pool(&request).await;
    let replay = broker.create_pool(&request).await;
    assert_eq!(
        first.text("credentialProviderPoolId"),
        replay.text("credentialProviderPoolId"),
        "the same clientToken must replay the same pool, got {first:?} and {replay:?}"
    );
    assert_eq!(
        replay.status, 202,
        "the replay must be accepted, got {replay:?}"
    );
    assert_eq!(
        broker.state().lock().pool_count(),
        1,
        "the replay must not create a second pool"
    );

    // The same token, a different request: nothing is created and the mismatch is
    // named.
    let mismatched = broker
        .create_pool(&json!({"name": "another-pool", "clientToken": "tok-1"}))
        .await;
    assert_eq!(
        mismatched.status, 400,
        "a replayed token with other parameters must be refused with 400, got {mismatched:?}"
    );
    assert_eq!(
        mismatched.error_code(),
        "ValidationException",
        "the refusal must be a ValidationException, got {mismatched:?}"
    );
    assert_eq!(
        mismatched.text("reason"),
        "IDEMPOTENT_PARAMETER_MISMATCH",
        "the refusal must name the idempotency mismatch, got {mismatched:?}"
    );

    // A different token, a name the account holds: the conflict.
    let taken = broker
        .create_pool(&json!({"name": "idempotent-pool", "clientToken": "tok-2"}))
        .await;
    assert_eq!(
        taken.status, 409,
        "a name the account already holds must conflict with 409, got {taken:?}"
    );
    assert_eq!(
        taken.error_code(),
        "ConflictException",
        "the refusal must be a ConflictException, got {taken:?}"
    );
    assert_eq!(
        taken.text("reason"),
        "RESOURCE_ALREADY_EXISTS",
        "the conflict must name the existing resource, got {taken:?}"
    );
    assert_eq!(
        broker.state().lock().pool_count(),
        1,
        "neither refusal may create a pool"
    );
}

/// RULE: the account holds at most the quota's worth of pools, and the create past
/// it is refused with the modelled quota failure — the only tight limit this suite
/// drives, because it is the limit under test.
#[tokio::test]
async fn a_create_past_the_accounts_quota_is_refused() {
    let broker = Broker::new();
    for index in 0..state::POOL_QUOTA {
        let created = broker
            .create_pool(&json!({"name": format!("quota-pool-{index}")}))
            .await;
        assert_eq!(
            created.status, 202,
            "pool {index} must be within the quota, got {created:?}"
        );
    }
    let refused = broker
        .create_pool(&json!({"name": "one-pool-too-many"}))
        .await;
    assert_eq!(
        refused.status, 402,
        "a create past the quota must be refused with 402, got {refused:?}"
    );
    assert_eq!(
        refused.error_code(),
        "ServiceQuotaExceededException",
        "the refusal must be a ServiceQuotaExceededException, got {refused:?}"
    );
    assert!(
        refused
            .text("message")
            .contains(&state::POOL_QUOTA.to_string()),
        "the refusal must name the limit it reached, got {refused:?}"
    );
    assert_eq!(
        broker.state().lock().pool_count(),
        state::POOL_QUOTA,
        "the refused create must store nothing"
    );
}

/// RULE: a pool identifier that names no pool of this account is the modelled 404,
/// whichever spelling it uses.
#[tokio::test]
async fn an_identifier_naming_no_pool_is_not_found() {
    let broker = Broker::new();
    let held = broker.ready_pool("the-one-pool").await;
    let cases: &[(&str, String)] = &[
        ("an id nothing minted", "cpp0000000000099".to_string()),
        (
            "the ARN of a pool nothing minted",
            expected_pool_arn("cpp0000000000099"),
        ),
        (
            "an ARN of another account's pool",
            format!("arn:aws:credentialbroker:{REGION}:000000000001:credentialproviderpool/{held}"),
        ),
    ];

    for (case, identifier) in cases {
        let answered = broker.get_pool(identifier).await;
        assert_eq!(
            answered.status, 404,
            "case {case:?}: must be refused with 404, got {answered:?}"
        );
        assert_eq!(
            answered.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: must be a ResourceNotFoundException, got {answered:?}"
        );
        assert_eq!(
            answered.at("resourceId"),
            None,
            "case {case:?}: the refusal must attribute the failure to no resource \
             descriptor, got {answered:?}"
        );
        assert_eq!(
            answered.at("resourceType"),
            None,
            "case {case:?}: the refusal must attribute the failure to no resource \
             descriptor, got {answered:?}"
        );
    }
}

/// RULE: the configuration member a create sets fixes the provider's type, and the
/// stored configuration is that configuration with every secret value replaced by
/// the ARN of the secret holding it.
///
/// The rows span both provider types, both ways of supplying secret material, and
/// both a vendor whose endpoints the service knows and one whose endpoints the
/// caller states.
#[tokio::test]
async fn a_providers_type_and_configuration_follow_the_configuration_member() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("provider-pool").await;

    // A secret this account already owns, for the row that references one.
    let owned = broker
        .secrets(
            "CreateSecret",
            &json!({
                "Name": "customer-owned-api-key",
                "ClientRequestToken": "11111111-2222-3333-4444-555555555555",
                "SecretString": json!({"key": "owned-key-value"}).to_string(),
            }),
        )
        .await;
    assert_eq!(
        owned.status, 200,
        "the fixture secret must be created, got {owned:?}"
    );
    let owned_arn = owned.text("ARN");

    struct Row {
        case: &'static str,
        name: &'static str,
        configuration: Value,
        provider_type: &'static str,
        /// The member path a read must report the stored configuration under.
        stored: &'static str,
    }
    let rows = vec![
        Row {
            case: "an API key the service stores in a secret it owns",
            name: "api-key-managed",
            configuration: json!({
                "apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": "sk-live-0001"}}
            }),
            provider_type: "API_KEY",
            stored: "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput",
        },
        Row {
            case: "an API key held in a secret the caller owns",
            name: "api-key-external",
            configuration: json!({
                "apiKeyConfiguration": {
                    "apiKeySecretInput": {
                        "apiKeySecretReference": {
                            "secretId": "customer-owned-api-key",
                            "jsonKey": "key",
                        }
                    }
                }
            }),
            provider_type: "API_KEY",
            stored: "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput",
        },
        Row {
            case: "an OAuth provider of a vendor the service knows",
            name: "oauth-github",
            configuration: json!({
                "oauthConfiguration": {
                    "allowedGrantTypes": ["CLIENT_CREDENTIALS"],
                    "vendorConfigurationInput": {
                        "githubConfiguration": {
                            "clientAuthenticationConfiguration": {
                                "clientId": "gh-client",
                                "clientSecret": {"clientSecret": "gh-secret-value"},
                            }
                        }
                    },
                }
            }),
            provider_type: "OAUTH",
            stored: "providerConfiguration/oauthConfiguration",
        },
        Row {
            case: "an OAuth provider whose endpoints the caller states",
            name: "oauth-custom",
            configuration: json!({
                "oauthConfiguration": {
                    "allowedGrantTypes": ["AUTHORIZATION_CODE"],
                    "allowedSessionBindingUrls": ["https://handler.example.com/return"],
                    "vendorConfigurationInput": {
                        "customConfiguration": {
                            "oauthDiscovery": {
                                "authorizationServerMetadata": {
                                    "issuer": "https://idp.example.com",
                                    "tokenEndpoint": "https://idp.example.com/oauth2/token",
                                    "authorizationEndpoint":
                                        "https://idp.example.com/oauth2/authorize",
                                }
                            },
                            "clientAuthenticationConfiguration": {
                                "clientAuthenticationMethod": "NONE",
                                "clientId": "public-client",
                            },
                        }
                    },
                }
            }),
            provider_type: "OAUTH",
            stored: "providerConfiguration/oauthConfiguration",
        },
    ];

    let mut provider_ids: std::collections::BTreeMap<&str, String> =
        std::collections::BTreeMap::new();
    for row in &rows {
        let created = broker
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": row.name,
                "providerConfigurationInput": row.configuration,
            }))
            .await;
        assert_eq!(
            created.status, 202,
            "case {:?}: the create must be accepted with 202, got {created:?}",
            row.case
        );
        let provider_id = created.text("credentialProviderId");
        assert!(
            is_modelled_id(&provider_id),
            "case {:?}: the provider id must be of the modelled form, got {created:?}",
            row.case
        );
        assert_eq!(
            created.text("credentialProviderArn"),
            expected_provider_arn(&pool_id, &provider_id),
            "case {:?}: the ARN must nest the provider under its pool, got {created:?}",
            row.case
        );
        assert_eq!(
            created.text("credentialProviderPoolId"),
            pool_id,
            "case {:?}: the provider must be linked to its parent pool, got {created:?}",
            row.case
        );
        assert_eq!(
            created.text("providerType"),
            row.provider_type,
            "case {:?}: the type must follow the configuration member, got {created:?}",
            row.case
        );
        assert_eq!(
            created.text("status"),
            "CREATING",
            "case {:?}: creation is asynchronous, got {created:?}",
            row.case
        );

        broker.settle_now();
        provider_ids.insert(row.name, provider_id.clone());
        let read = broker.get_provider(&pool_id, &provider_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the read must answer 200, got {read:?}",
            row.case
        );
        assert_eq!(
            read.text("status"),
            "READY",
            "case {:?}: the provider must reach READY on its own, got {read:?}",
            row.case
        );
        assert_eq!(
            read.text("name"),
            row.name,
            "case {:?}: the read must answer the stored name, got {read:?}",
            row.case
        );
        assert_eq!(
            read.text("credentialProviderArn"),
            created.text("credentialProviderArn"),
            "case {:?}: the ARN must be stable across calls, got {read:?}",
            row.case
        );
        assert!(
            read.at(row.stored).is_some(),
            "case {:?}: the read must report the stored configuration, got {read:?}",
            row.case
        );
        // Addressed by ARN as well: "both refer to the same provider".
        let by_arn = broker
            .get_provider(&pool_id, &created.text("credentialProviderArn"))
            .await;
        assert_eq!(
            by_arn.body, read.body,
            "case {:?}: the id and the ARN must resolve to one provider, got {by_arn:?}",
            row.case
        );
    }

    // The two API key rows: the ARN reported is of a secret Secrets Manager really
    // holds, and the material in it is the material the create was given.
    let managed = broker
        .get_provider(&pool_id, &provider_ids["api-key-managed"])
        .await;
    let managed_arn = managed.deep(
        "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretArn",
    );
    assert_eq!(
        managed.deep("providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretSource"),
        "MANAGED",
        "a key the service stored lives in a secret the service owns, got {managed:?}"
    );
    let held = broker
        .secrets("GetSecretValue", &json!({"SecretId": managed_arn}))
        .await;
    assert_eq!(
        held.status, 200,
        "the secret the provider names must be one Secrets Manager holds, got {held:?}"
    );
    assert_eq!(
        held.text("SecretString"),
        json!({"apiKey": "sk-live-0001"}).to_string(),
        "the secret must hold the key the create was given, got {held:?}"
    );
    assert!(
        !managed.body.to_string().contains("sk-live-0001"),
        "no read may report the key itself, got {managed:?}"
    );

    let external = broker
        .get_provider(&pool_id, &provider_ids["api-key-external"])
        .await;
    assert_eq!(
        external.deep(
            "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretArn"
        ),
        owned_arn,
        "a referenced secret is reported by the ARN Secrets Manager answered with, got \
         {external:?}"
    );
    assert_eq!(
        external.deep(
            "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretSource"
        ),
        "EXTERNAL",
        "a secret the caller owns is EXTERNAL, got {external:?}"
    );
    assert_eq!(
        external.deep(
            "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretJsonKey"
        ),
        "key",
        "the key the value is read out of is the one the caller named, got {external:?}"
    );

    // The OAuth rows: the client is stored as the caller gave it, with the secret as
    // an ARN and the method defaulted where the caller named none.
    let github = broker
        .get_provider(&pool_id, &provider_ids["oauth-github"])
        .await;
    let github_client =
        "providerConfiguration/oauthConfiguration/vendorConfigurationOutput/githubConfiguration/\
         clientAuthenticationConfiguration";
    assert_eq!(
        github.deep(&format!("{github_client}/clientId")),
        "gh-client",
        "the client id must round-trip, got {github:?}"
    );
    assert_eq!(
        github.deep(&format!("{github_client}/clientAuthenticationMethod")),
        "CLIENT_SECRET_BASIC",
        "a client that named no method uses the documented default, got {github:?}"
    );
    assert_eq!(
        github.deep(&format!("{github_client}/clientSecretSource")),
        "MANAGED",
        "a secret value the service stored is MANAGED, got {github:?}"
    );
    assert!(
        !github.body.to_string().contains("gh-secret-value"),
        "no read may report a client secret itself, got {github:?}"
    );
    assert_eq!(
        github.deep("providerConfiguration/oauthConfiguration/allowedGrantTypes/0"),
        "CLIENT_CREDENTIALS",
        "the grant types must round-trip, got {github:?}"
    );

    let custom = broker
        .get_provider(&pool_id, &provider_ids["oauth-custom"])
        .await;
    assert_eq!(
        custom.deep(
            "providerConfiguration/oauthConfiguration/vendorConfigurationOutput/\
             customConfiguration/oauthDiscovery/authorizationServerMetadata/tokenEndpoint"
        ),
        "https://idp.example.com/oauth2/token",
        "the endpoints the caller stated must round-trip, got {custom:?}"
    );
    assert_eq!(
        custom.deep("providerConfiguration/oauthConfiguration/allowedSessionBindingUrls/0"),
        "https://handler.example.com/return",
        "the session-binding URLs must round-trip, got {custom:?}"
    );
}

/// RULE: a configuration the service requires on create, and a secret reference it
/// cannot resolve, are refused — and nothing is stored for a refused create.
#[tokio::test]
async fn a_configuration_a_create_has_to_carry_is_refused_when_it_is_missing() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("refusal-pool").await;
    let cases: &[(&str, Value, u16, &str)] = &[
        (
            "an API key provider with no key material",
            json!({"apiKeyConfiguration": {}}),
            400,
            "MISSING_REQUIRED_FIELD",
        ),
        (
            "an OAuth provider with no grant types",
            json!({"oauthConfiguration": {
                "vendorConfigurationInput": {"googleConfiguration": {}}
            }}),
            400,
            "MISSING_REQUIRED_FIELD",
        ),
        (
            "an OAuth provider with no vendor",
            json!({"oauthConfiguration": {"allowedGrantTypes": ["CLIENT_CREDENTIALS"]}}),
            400,
            "MISSING_REQUIRED_FIELD",
        ),
        (
            "a consent-flow provider with no return URLs",
            json!({"oauthConfiguration": {
                "allowedGrantTypes": ["AUTHORIZATION_CODE"],
                "vendorConfigurationInput": {"slackConfiguration": {}},
            }}),
            400,
            "MISSING_REQUIRED_FIELD",
        ),
        (
            "a client that authenticates with a secret and carries none",
            json!({"oauthConfiguration": {
                "allowedGrantTypes": ["CLIENT_CREDENTIALS"],
                "vendorConfigurationInput": {"oktaConfiguration": {
                    "oktaDomain": "example.okta.com",
                    "clientAuthenticationConfiguration": {
                        "clientAuthenticationMethod": "CLIENT_SECRET_POST",
                        "clientId": "okta-client",
                    },
                }},
            }}),
            400,
            "MISSING_REQUIRED_FIELD",
        ),
        (
            "a reference to a secret nothing holds",
            json!({"apiKeyConfiguration": {"apiKeySecretInput": {
                "apiKeySecretReference": {"secretId": "no-such-secret", "jsonKey": "key"}
            }}}),
            400,
            "INVALID_SECRET_REFERENCE",
        ),
    ];

    for (case, configuration, status, reason) in cases {
        let refused = broker
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": "refused-provider",
                "providerConfigurationInput": configuration,
            }))
            .await;
        assert_eq!(
            refused.status, *status,
            "case {case:?}: must be refused with {status}, got {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ValidationException",
            "case {case:?}: must be a ValidationException, got {refused:?}"
        );
        assert_eq!(
            &refused.text("reason"),
            reason,
            "case {case:?}: the refusal must name why, got {refused:?}"
        );
    }

    // A union carries exactly one member, so neither none nor both names a
    // configuration: both are refused before the handler runs.
    for (case, configuration) in [
        ("no configuration member at all", json!({})),
        (
            "two configuration members",
            json!({
                "apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": "k"}},
                "oauthConfiguration": {"allowedGrantTypes": ["CLIENT_CREDENTIALS"]},
            }),
        ),
    ] {
        let refused = broker
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": "refused-provider",
                "providerConfigurationInput": configuration,
            }))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: must be refused with 400, got {refused:?}"
        );
    }

    let listed = broker
        .list_providers(&json!({"credentialProviderPoolIdentifier": pool_id}))
        .await;
    assert!(
        listed.item_ids().is_empty(),
        "a refused create must store nothing, got {listed:?}"
    );
}

/// RULE: a provider resolves only in the pool that holds it, and only that pool's
/// providers are listed, filtered and paged.
#[tokio::test]
async fn the_listing_reports_the_filtered_paged_providers_of_one_pool() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("listed-pool").await;
    let other_pool = broker.ready_pool("other-pool").await;

    let names = ["demo-one", "demo-two", "OTHER"];
    let mut created_ids = Vec::new();
    for name in names {
        let created = broker
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": name,
                "providerConfigurationInput": {
                    "apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": format!("key-{name}")}}
                },
            }))
            .await;
        assert_eq!(
            created.status, 202,
            "the provider {name:?} must be created, got {created:?}"
        );
        created_ids.push(created.text("credentialProviderId"));
    }
    let oauth = broker
        .create_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "name": "demo-oauth",
            "providerConfigurationInput": {"oauthConfiguration": {
                "allowedGrantTypes": ["CLIENT_CREDENTIALS"],
                "vendorConfigurationInput": {"googleConfiguration": {}},
            }},
        }))
        .await;
    assert_eq!(oauth.status, 202, "the OAuth provider must be created, got {oauth:?}");
    created_ids.push(oauth.text("credentialProviderId"));
    // A provider of the OTHER pool, which no listing of this one may report.
    let elsewhere = broker
        .create_provider(&json!({
            "credentialProviderPoolIdentifier": other_pool,
            "name": "demo-elsewhere",
            "providerConfigurationInput": {
                "apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": "elsewhere"}}
            },
        }))
        .await;
    assert_eq!(
        elsewhere.status, 202,
        "the other pool's provider must be created, got {elsewhere:?}"
    );
    let elsewhere_id = elsewhere.text("credentialProviderId");

    let all = broker
        .list_providers(&json!({"credentialProviderPoolIdentifier": pool_id}))
        .await;
    assert_eq!(
        all.item_ids(),
        created_ids,
        "the listing must report the providers of THIS pool, got {all:?}"
    );
    assert!(
        !all.has("nextToken"),
        "a last page carries no token, got {all:?}"
    );

    // Paging: one item at a time, each page naming the next, and no token on the last.
    let mut paged = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({
            "credentialProviderPoolIdentifier": pool_id,
            "maxResults": 1,
        });
        if let Some(token) = next_token.as_deref() {
            request["nextToken"] = json!(token);
        }
        let page = broker.list_providers(&request).await;
        assert_eq!(
            page.status, 200,
            "every page must answer 200, got {page:?}"
        );
        let ids = page.item_ids();
        assert_eq!(
            ids.len(),
            1,
            "a page of maxResults 1 carries one item, got {page:?}"
        );
        paged.extend(ids);
        match page.body.get("nextToken").and_then(Value::as_str) {
            Some(token) => next_token = Some(token.to_string()),
            None => break,
        }
        assert!(
            paged.len() <= created_ids.len(),
            "paging must end, got {paged:?}"
        );
    }
    assert_eq!(
        paged, created_ids,
        "paging must report every provider exactly once, got {paged:?}"
    );

    // `nameContains` is case-sensitive, and `providerTypes` selects by type.
    let cases: &[(&str, Value, Vec<String>)] = &[
        (
            "a substring two names share",
            json!({"nameContains": "demo-"}),
            vec![
                created_ids[0].clone(),
                created_ids[1].clone(),
                created_ids[3].clone(),
            ],
        ),
        (
            "the same substring in another case",
            json!({"nameContains": "DEMO-"}),
            Vec::new(),
        ),
        (
            "a substring only the upper-case name has",
            json!({"nameContains": "OTHER"}),
            vec![created_ids[2].clone()],
        ),
        (
            "one provider type",
            json!({"providerTypes": ["OAUTH"]}),
            vec![created_ids[3].clone()],
        ),
        (
            "both provider types",
            json!({"providerTypes": ["OAUTH", "API_KEY"]}),
            created_ids.clone(),
        ),
        (
            "a filter pair nothing satisfies",
            json!({"nameContains": "demo-one", "providerTypes": ["OAUTH"]}),
            Vec::new(),
        ),
    ];
    for (case, filters, expected) in cases {
        let mut request = json!({"credentialProviderPoolIdentifier": pool_id});
        for (member, value) in filters.as_object().expect("the filters are an object") {
            request[member.as_str()] = value.clone();
        }
        let filtered = broker.list_providers(&request).await;
        assert_eq!(
            &filtered.item_ids(),
            expected,
            "case {case:?}: the listing must honour the filters, got {filtered:?}"
        );
    }

    // A provider of another pool is not a provider of this one, whichever spelling
    // names it: the ARN embeds the pool it belongs to, and a store-wide id is held
    // by one pool only.
    let elsewhere_arn = elsewhere.text("credentialProviderArn");
    for (case, identifier) in [
        ("the other pool's provider by ARN", elsewhere_arn.as_str()),
        ("the other pool's provider by id", elsewhere_id.as_str()),
    ] {
        let foreign = broker.get_provider(&pool_id, identifier).await;
        assert_eq!(
            foreign.status, 404,
            "case {case:?}: a provider of another pool must not resolve here, got {foreign:?}"
        );
        assert_eq!(
            foreign.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: it must be a ResourceNotFoundException, got {foreign:?}"
        );
    }

    // A token this service did not issue is refused.
    for (case, token) in [
        ("a token that is not even hex", "not-a-token"),
        ("a token naming a provider this pool does not hold", "637070393939"),
    ] {
        let refused = broker
            .list_providers(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "nextToken": token,
            }))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: an invalid token must be refused with 400, got {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ValidationException",
            "case {case:?}: it must be a ValidationException, got {refused:?}"
        );
        // One listing's refusal of a token it is not paging on is every listing's: the
        // sentence belongs to the service and not to the operation, so this suite reads
        // the very constant the pool-listing suite asserts, and it quotes no token.
        assert_eq!(
            refused.text("message"),
            crate::pool_listing_pages::INVALID_NEXT_TOKEN_MESSAGE,
            "case {case:?}: expected the refusal this service states for a token it is not \
             paging on, got {refused:?}"
        );
        assert!(
            !refused.text("message").contains(token),
            "case {case:?}: the refusal must quote nothing of the request, got {refused:?}"
        );
    }

    // A page of no providers is no page: `maxResults` below one is refused.
    let refused = broker
        .list_providers(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "maxResults": 0,
        }))
        .await;
    assert_eq!(
        refused.status, 400,
        "maxResults below one must be refused with 400, got {refused:?}"
    );
}

/// RULE: a container resource's delete is refused with the modelled state conflict
/// while it still holds resources of its own, and nothing about it changes; only an
/// empty container is accepted.
///
/// The rows differ along what the rule generalises over: how many children the pool
/// holds, their type, and which lifecycle status they are in — a child that is still
/// being created, one that is settled, and one whose own delete is in flight all
/// still exist, so each of them holds the pool.
#[tokio::test]
async fn a_pool_that_still_holds_providers_refuses_its_delete() {
    struct Row {
        case: &'static str,
        /// The providers the pool holds when the delete is attempted, as
        /// (name, configuration).
        children: Vec<(&'static str, Value)>,
        /// Whether the children are settled to `READY` before the delete.
        settled: bool,
        /// Whether each child's own delete is accepted before the pool's.
        children_deleting: bool,
    }
    let rows = [
        Row {
            case: "one settled API_KEY provider",
            children: vec![("solo-api-key", api_key_configuration("sk-live-0001"))],
            settled: true,
            children_deleting: false,
        },
        Row {
            case: "two providers of different types",
            children: vec![
                ("pair-api-key", api_key_configuration("sk-live-0002")),
                ("pair-oauth", oauth_configuration("gh-pair")),
            ],
            settled: true,
            children_deleting: false,
        },
        Row {
            case: "a provider that is still being created",
            children: vec![("still-creating", api_key_configuration("sk-live-0003"))],
            settled: false,
            children_deleting: false,
        },
        Row {
            case: "a provider whose own delete is in flight",
            children: vec![("already-deleting", api_key_configuration("sk-live-0004"))],
            settled: true,
            children_deleting: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let broker = Broker::new();
        let pool_id = broker.ready_pool(&format!("held-pool-{index}")).await;
        let mut provider_ids = Vec::new();
        for (name, configuration) in &row.children {
            let created = broker
                .create_provider(&json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "name": name,
                    "providerConfigurationInput": configuration,
                }))
                .await;
            assert_eq!(
                created.status, 202,
                "case {:?}: the child provider must be created, got {created:?}",
                row.case
            );
            provider_ids.push(created.text("credentialProviderId"));
        }
        if row.settled {
            broker.settle_now();
        }
        if row.children_deleting {
            for provider_id in &provider_ids {
                let accepted = broker.delete_provider(&pool_id, provider_id).await;
                assert_eq!(
                    accepted.status, 202,
                    "case {:?}: the child's own delete must be accepted, got {accepted:?}",
                    row.case
                );
            }
        }

        // Both spellings of the identifier name the same pool, and the refusal names the
        // pool each resolves to.
        for identifier in [pool_id.clone(), expected_pool_arn(&pool_id)] {
            let refused = broker.delete_pool(&identifier).await;
            assert_eq!(
                refused.status, 409,
                "case {:?}: the delete must be refused with 409, got {refused:?}",
                row.case
            );
            assert_eq!(
                refused.error_code(),
                "ConflictException",
                "case {:?}: it must be a ConflictException, got {refused:?}",
                row.case
            );
            assert_eq!(
                refused.text("reason"),
                "RESOURCE_STATE_CONFLICT",
                "case {:?}: the reason must name the state conflict, got {refused:?}",
                row.case
            );
            assert_eq!(
                refused.text("message"),
                format!("Cannot delete CredentialProviderPool [{pool_id}]: child providers exist"),
                "case {:?}: the refusal must name the pool the identifier resolves to, got \
                 {refused:?}",
                row.case
            );
        }

        // "Nothing was changed": the pool is readable, in the status it was in, and
        // every provider it held is still there.
        let read = broker.get_pool(&pool_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the refused delete must leave the pool readable, got {read:?}",
            row.case
        );
        assert_ne!(
            read.text("status"),
            "DELETING",
            "case {:?}: the refused delete must write no status, got {read:?}",
            row.case
        );
        let listed = broker
            .list_providers(&json!({"credentialProviderPoolIdentifier": pool_id}))
            .await;
        assert_eq!(
            listed.item_ids(),
            provider_ids,
            "case {:?}: the refused delete must take no provider away, got {listed:?}",
            row.case
        );

        // Emptied of its providers, the same pool is accepted.
        for provider_id in &provider_ids {
            let accepted = broker.delete_provider(&pool_id, provider_id).await;
            assert_eq!(
                accepted.status, 202,
                "case {:?}: the provider's delete must be accepted, got {accepted:?}",
                row.case
            );
        }
        broker.settle_now();
        let accepted = broker.delete_pool(&pool_id).await;
        assert_eq!(
            accepted.status, 202,
            "case {:?}: an emptied pool must be accepted for deletion, got {accepted:?}",
            row.case
        );
        assert_eq!(
            accepted.text("status"),
            "DELETING",
            "case {:?}: the accepted delete must report the transitional status, got \
             {accepted:?}",
            row.case
        );
    }
}

/// RULE: an accepted asynchronous delete reports the transitional status and the
/// resource leaves the store once the deletion finishes — after which a read, a
/// listing and a repeated delete all report the resource-not-found error, and the
/// name it held is free again.
///
/// The rows differ along what the rule generalises over: the provider's type, and
/// whether the delete addresses it by its id or by its ARN, which "both refer to the
/// same provider".
#[tokio::test]
async fn a_deleted_provider_leaves_its_pool() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("provider-delete-pool").await;
    struct Row {
        case: &'static str,
        name: &'static str,
        configuration: Value,
        provider_type: &'static str,
        /// Whether the delete and the read address the provider by its ARN.
        by_arn: bool,
    }
    let rows = [
        Row {
            case: "an API_KEY provider addressed by its id",
            name: "doomed-api-key",
            configuration: api_key_configuration("sk-live-1001"),
            provider_type: "API_KEY",
            by_arn: false,
        },
        Row {
            case: "an OAUTH provider addressed by its id",
            name: "doomed-oauth",
            configuration: oauth_configuration("gh-doomed"),
            provider_type: "OAUTH",
            by_arn: false,
        },
        Row {
            case: "an API_KEY provider addressed by its ARN",
            name: "doomed-by-arn",
            configuration: api_key_configuration("sk-live-1002"),
            provider_type: "API_KEY",
            by_arn: true,
        },
    ];

    for row in &rows {
        let provider_id = broker
            .ready_provider(&pool_id, row.name, &row.configuration)
            .await;
        let identifier = if row.by_arn {
            expected_provider_arn(&pool_id, &provider_id)
        } else {
            provider_id.clone()
        };

        let accepted = broker.delete_provider(&pool_id, &identifier).await;
        assert_eq!(
            accepted.status, 202,
            "case {:?}: the delete must be accepted with 202, got {accepted:?}",
            row.case
        );
        assert_eq!(
            accepted.text("status"),
            "DELETING",
            "case {:?}: the delete must report the transitional status, got {accepted:?}",
            row.case
        );
        assert_eq!(
            accepted.text("credentialProviderArn"),
            expected_provider_arn(&pool_id, &provider_id),
            "case {:?}: the delete must report the provider it accepted, got {accepted:?}",
            row.case
        );
        assert_eq!(
            accepted.text("credentialProviderPoolId"),
            pool_id,
            "case {:?}: the delete must report the parent pool, got {accepted:?}",
            row.case
        );
        assert_eq!(
            accepted.text("providerType"),
            row.provider_type,
            "case {:?}: the delete must report the provider's own type, got {accepted:?}",
            row.case
        );

        // Deletion is asynchronous: while it is in flight the provider is still
        // there, which is what makes DELETING observable at all.
        let in_flight = broker.get_provider(&pool_id, &provider_id).await;
        assert_eq!(
            in_flight.text("status"),
            "DELETING",
            "case {:?}: a poller must read DELETING while the deletion is in flight, got \
             {in_flight:?}",
            row.case
        );
        // Repeating an accepted delete is safe: @idempotent.
        let repeated = broker.delete_provider(&pool_id, &identifier).await;
        assert_eq!(
            repeated.status, 202,
            "case {:?}: a repeated delete of a provider still deleting must be accepted, got \
             {repeated:?}",
            row.case
        );

        broker.settle_now();
        for (what, answered) in [
            (
                "a read of the deleted provider",
                broker.get_provider(&pool_id, &identifier).await,
            ),
            (
                "a repeated delete",
                broker.delete_provider(&pool_id, &identifier).await,
            ),
        ] {
            assert_eq!(
                answered.status, 404,
                "case {:?}: {what} must report the resource-not-found error, got {answered:?}",
                row.case
            );
            assert_eq!(
                answered.error_code(),
                "ResourceNotFoundException",
                "case {:?}: {what} must be a ResourceNotFoundException, got {answered:?}",
                row.case
            );
            assert_eq!(
                answered.text("message"),
                format!("CredentialProvider [{provider_id}] not found in pool [{pool_id}]"),
                "case {:?}: {what} must name the ids the identifiers resolve to, got \
                 {answered:?}",
                row.case
            );
        }

        let listed = broker
            .list_providers(&json!({"credentialProviderPoolIdentifier": pool_id}))
            .await;
        assert!(
            !listed.item_ids().contains(&provider_id),
            "case {:?}: a deleted provider must not be listed, got {listed:?}",
            row.case
        );
        // The name a deleted provider held is free again.
        let reused = broker
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": row.name,
                "providerConfigurationInput": row.configuration,
            }))
            .await;
        assert_eq!(
            reused.status, 202,
            "case {:?}: the name of a provider that finished deleting must be free, got \
             {reused:?}",
            row.case
        );
        assert_ne!(
            reused.text("credentialProviderId"),
            provider_id,
            "case {:?}: the new provider must be a new provider, got {reused:?}",
            row.case
        );
        // Leave the pool as it was found, so the next row starts from an empty pool.
        let tidied = broker
            .delete_provider(&pool_id, &reused.text("credentialProviderId"))
            .await;
        assert_eq!(
            tidied.status, 202,
            "case {:?}: the replacement provider must be deletable, got {tidied:?}",
            row.case
        );
        broker.settle_now();
    }
}

/// RULE: the deletion of a provider finishes on its own — a poller sees the
/// transitional status and then the resource-not-found error the model tells it to
/// poll for, with nothing but the clock moving it. Polled for the condition, never
/// timed.
#[tokio::test]
async fn a_deleted_provider_settles_out_of_existence_without_another_call() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("settling-delete-pool").await;
    let provider_id = broker
        .ready_provider(&pool_id, "settles-away", &api_key_configuration("sk-live-2001"))
        .await;
    let accepted = broker.delete_provider(&pool_id, &provider_id).await;
    assert_eq!(
        accepted.status, 202,
        "the delete must be accepted, got {accepted:?}"
    );

    let started = std::time::Instant::now();
    loop {
        let polled = broker.get_provider(&pool_id, &provider_id).await;
        if polled.status == 404 {
            assert_eq!(
                polled.error_code(),
                "ResourceNotFoundException",
                "the finished deletion must be reported as the modelled not-found error, got \
                 {polled:?}"
            );
            break;
        }
        assert_eq!(
            polled.text("status"),
            "DELETING",
            "a provider whose deletion has not finished carries the transitional status, got \
             {polled:?}"
        );
        assert!(
            started.elapsed() < CLOCK_DEADLINE,
            "the provider must leave the pool on its own, got {polled:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: deleting a provider deletes every Secrets Manager secret THIS SERVICE
/// created to hold that provider's material, and leaves every secret the caller
/// owns exactly as it stands.
///
/// The rows differ along what the rule generalises over: which kind of material the
/// provider holds (an API key, an OAuth client secret, the secret of the second
/// client an on-behalf-of exchange authenticates with), how many secrets the service
/// created for one provider, and who owns each secret the provider names.
#[tokio::test]
async fn a_deleted_provider_takes_only_the_secrets_the_service_created() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("secret-cleanup-pool").await;

    // Two secrets the ACCOUNT owns, for the rows that reference one of its own.
    let owned_key = broker
        .owned_secret(
            "customer-owned-api-key",
            "key",
            "owned-key",
            "aaaaaaaa-1111-2222-3333-444444444444",
        )
        .await;
    let owned_client_secret = broker
        .owned_secret(
            "customer-owned-client-secret",
            "secret",
            "owned-client-secret",
            "bbbbbbbb-1111-2222-3333-444444444444",
        )
        .await;

    /// Where a read reports one secret holder: the member path of the holder's ARN
    /// without the `Arn`/`Source` suffix those two members share.
    const API_KEY_HOLDER: &str =
        "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecret";
    const GITHUB_CLIENT_HOLDER: &str = "providerConfiguration/oauthConfiguration/\
         vendorConfigurationOutput/githubConfiguration/clientAuthenticationConfiguration/\
         clientSecret";
    const OKTA_CLIENT_HOLDER: &str = "providerConfiguration/oauthConfiguration/\
         vendorConfigurationOutput/oktaConfiguration/clientAuthenticationConfiguration/\
         clientSecret";
    const OKTA_EXCHANGE_CLIENT_HOLDER: &str = "providerConfiguration/oauthConfiguration/\
         vendorConfigurationOutput/oktaConfiguration/onBehalfOfTokenExchangeConfiguration/\
         tokenExchangeRequesterConfiguration/requesterClientAuthenticationConfiguration/\
         clientSecret";

    struct Row {
        case: &'static str,
        name: &'static str,
        configuration: Value,
        /// The holders of the secrets the SERVICE created, which the delete takes.
        managed: &'static [&'static str],
        /// The holders of the secrets the CALLER owns, which the delete leaves.
        external: &'static [&'static str],
    }
    let rows = vec![
        Row {
            case: "an API key the service stores in a secret it owns",
            name: "api-key-managed",
            configuration: api_key_configuration("sk-live-3001"),
            managed: &[API_KEY_HOLDER],
            external: &[],
        },
        Row {
            case: "an API key held in a secret the caller owns",
            name: "api-key-external",
            configuration: json!({
                "apiKeyConfiguration": {
                    "apiKeySecretInput": {
                        "apiKeySecretReference": {
                            "secretId": "customer-owned-api-key",
                            "jsonKey": "key",
                        }
                    }
                }
            }),
            managed: &[],
            external: &[API_KEY_HOLDER],
        },
        Row {
            case: "an OAuth client secret the service stores",
            name: "oauth-managed",
            configuration: oauth_configuration("gh-client"),
            managed: &[GITHUB_CLIENT_HOLDER],
            external: &[],
        },
        Row {
            case: "an OAuth client secret held in a secret the caller owns",
            name: "oauth-external",
            configuration: json!({
                "oauthConfiguration": {
                    "allowedGrantTypes": ["CLIENT_CREDENTIALS"],
                    "vendorConfigurationInput": {
                        "githubConfiguration": {
                            "clientAuthenticationConfiguration": {
                                "clientId": "gh-client",
                                "clientSecret": {
                                    "clientSecretReference": {
                                        "secretId": "customer-owned-client-secret",
                                        "jsonKey": "secret",
                                    }
                                },
                            }
                        }
                    },
                }
            }),
            managed: &[],
            external: &[GITHUB_CLIENT_HOLDER],
        },
        Row {
            case: "two secrets of its own and one of the caller's",
            name: "oauth-exchange-mixed",
            configuration: json!({
                "oauthConfiguration": {
                    "allowedGrantTypes": ["CLIENT_CREDENTIALS"],
                    "vendorConfigurationInput": {
                        "oktaConfiguration": {
                            "oktaDomain": "example.okta.com",
                            "clientAuthenticationConfiguration": {
                                "clientId": "okta-client",
                                "clientSecret": {"clientSecret": "okta-secret-value"},
                            },
                            "onBehalfOfTokenExchangeConfiguration": {
                                "subjectTokenSource": {"credentialProviderSelf": {}},
                                "tokenExchangeRequesterConfiguration": {
                                    "requesterClientAuthenticationConfiguration": {
                                        "clientId": "exchange-client",
                                        "clientSecret": {"clientSecret": "exchange-secret-value"},
                                    }
                                },
                            },
                        }
                    },
                }
            }),
            managed: &[OKTA_CLIENT_HOLDER, OKTA_EXCHANGE_CLIENT_HOLDER],
            external: &[],
        },
    ];

    for row in &rows {
        let provider_id = broker
            .ready_provider(&pool_id, row.name, &row.configuration)
            .await;
        let read = broker.get_provider(&pool_id, &provider_id).await;

        // What the provider holds BEFORE the delete: every secret it names is one
        // Secrets Manager really holds, and each is owned by whoever supplied it.
        let mut managed_arns: Vec<String> = Vec::new();
        for holder in row.managed {
            let source = read.deep(&format!("{holder}Source"));
            assert_eq!(
                source, "MANAGED",
                "case {:?}: {holder} must hold a secret the service created, got {read:?}",
                row.case
            );
            let arn = read.deep(&format!("{holder}Arn"));
            let held = broker
                .secrets("GetSecretValue", &json!({"SecretId": arn}))
                .await;
            assert_eq!(
                held.status, 200,
                "case {:?}: {holder} must name a secret that exists before the delete, got \
                 {held:?}",
                row.case
            );
            managed_arns.push(arn);
        }
        let mut external_arns: Vec<String> = Vec::new();
        for holder in row.external {
            let source = read.deep(&format!("{holder}Source"));
            assert_eq!(
                source, "EXTERNAL",
                "case {:?}: {holder} must hold a secret the caller owns, got {read:?}",
                row.case
            );
            external_arns.push(read.deep(&format!("{holder}Arn")));
        }

        let accepted = broker.delete_provider(&pool_id, &provider_id).await;
        assert_eq!(
            accepted.status, 202,
            "case {:?}: the delete must be accepted, got {accepted:?}",
            row.case
        );

        // Every secret the service created for the provider is deleted with it: its
        // value is no longer readable, and Secrets Manager reports it as a secret
        // whose deletion is now recorded.
        for arn in &managed_arns {
            let held = broker
                .secrets("GetSecretValue", &json!({"SecretId": arn}))
                .await;
            assert_eq!(
                held.status, 400,
                "case {:?}: the value of a deleted secret must not be readable, got {held:?}",
                row.case
            );
            assert_eq!(
                held.error_code(),
                "InvalidRequestException",
                "case {:?}: a secret marked for deletion is refused for its state, got {held:?}",
                row.case
            );
            let described = broker
                .secrets("DescribeSecret", &json!({"SecretId": arn}))
                .await;
            assert!(
                described.has("DeletedDate"),
                "case {:?}: the secret the service created must be deleted with the provider, \
                 got {described:?}",
                row.case
            );
        }
        // Every secret the caller owns is left exactly as it stands.
        for arn in &external_arns {
            let held = broker
                .secrets("GetSecretValue", &json!({"SecretId": arn}))
                .await;
            assert_eq!(
                held.status, 200,
                "case {:?}: a secret the caller owns must be untouched, got {held:?}",
                row.case
            );
            let described = broker
                .secrets("DescribeSecret", &json!({"SecretId": arn}))
                .await;
            assert!(
                !described.has("DeletedDate"),
                "case {:?}: no deletion may be recorded against the caller's secret, got \
                 {described:?}",
                row.case
            );
        }
        // Leave the pool empty for the next row.
        broker.settle_now();
    }

    // The caller's own secrets outlive every provider that referenced them.
    for (case, arn, material) in [
        ("the API key secret", &owned_key, "owned-key"),
        ("the client secret", &owned_client_secret, "owned-client-secret"),
    ] {
        let held = broker
            .secrets("GetSecretValue", &json!({"SecretId": arn}))
            .await;
        assert_eq!(
            held.status, 200,
            "case {case:?}: the caller's secret must still be readable, got {held:?}"
        );
        assert!(
            held.text("SecretString").contains(material),
            "case {case:?}: the caller's secret must still hold its material, got {held:?}"
        );
    }
}

/// RULE: a delete is accepted for an empty pool, the pool reports `DELETING` while
/// it is in flight, and once it finishes the pool is gone — which a read, a listing
/// and a repeated delete all report as the resource-not-found error.
#[tokio::test]
async fn a_deleted_pool_leaves_the_store_once_it_is_empty() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("deleted-pool").await;
    let provider_id = broker
        .ready_provider(&pool_id, "doomed-provider", &api_key_configuration("doomed"))
        .await;
    // The pool is emptied first: a pool that still holds a provider is refused.
    let released = broker.delete_provider(&pool_id, &provider_id).await;
    assert_eq!(
        released.status, 202,
        "the provider's delete must be accepted, got {released:?}"
    );
    broker.settle_now();

    let accepted = broker.delete_pool(&pool_id).await;
    assert_eq!(
        accepted.status, 202,
        "the delete must be accepted with 202, got {accepted:?}"
    );
    assert_eq!(
        accepted.text("status"),
        "DELETING",
        "the delete must report the transitional status, got {accepted:?}"
    );
    assert_eq!(
        accepted.text("credentialProviderPoolArn"),
        expected_pool_arn(&pool_id),
        "the delete must report the pool it accepted, got {accepted:?}"
    );

    // Deletion is asynchronous: while it is in flight the pool is still there, which
    // is what makes DELETING observable at all.
    let in_flight = broker.get_pool(&pool_id).await;
    assert_eq!(
        in_flight.text("status"),
        "DELETING",
        "a poller must read DELETING while the deletion is in flight, got {in_flight:?}"
    );
    // Repeating an accepted delete is safe: @idempotent.
    let repeated = broker.delete_pool(&pool_id).await;
    assert_eq!(
        repeated.status, 202,
        "a repeated delete of a pool still deleting must be accepted, got {repeated:?}"
    );
    assert_eq!(
        repeated.text("status"),
        "DELETING",
        "it must report the same status, got {repeated:?}"
    );
    // A pool being deleted takes no new provider.
    let refused = broker
        .create_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "name": "too-late",
            "providerConfigurationInput": {
                "apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": "too-late"}}
            },
        }))
        .await;
    assert_eq!(
        refused.status, 409,
        "a pool being deleted must take no new provider, got {refused:?}"
    );
    assert_eq!(
        refused.text("reason"),
        "RESOURCE_STATE_CONFLICT",
        "the conflict must name the pool's state, got {refused:?}"
    );

    broker.settle_now();
    assert_eq!(
        broker.state().lock().pool_count(),
        0,
        "the pool must be gone from the store once its deletion finished"
    );
    for (case, answered) in [
        ("the deleted pool", broker.get_pool(&pool_id).await),
        (
            "a read of its provider",
            broker.get_provider(&pool_id, &provider_id).await,
        ),
        ("a repeated delete", broker.delete_pool(&pool_id).await),
        (
            "a listing of its providers",
            broker
                .list_providers(&json!({"credentialProviderPoolIdentifier": pool_id}))
                .await,
        ),
    ] {
        assert_eq!(
            answered.status, 404,
            "case {case:?}: must report the resource-not-found error, got {answered:?}"
        );
        assert_eq!(
            answered.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: must be a ResourceNotFoundException, got {answered:?}"
        );
    }

    // The name a deleted pool held is free again.
    let reused = broker.create_pool(&json!({"name": "deleted-pool"})).await;
    assert_eq!(
        reused.status, 202,
        "the name of a pool that finished deleting must be free, got {reused:?}"
    );
    assert_ne!(
        reused.text("credentialProviderPoolId"),
        pool_id,
        "the new pool must be a new pool, got {reused:?}"
    );
}

/// The sentence this API answers for a pool identifier that resolves to no pool.
///
/// Fixed text, with the id the identifier resolves to as its one variable part: the
/// refusal states the resource type as the API spells it and that id in square
/// brackets, and carries nothing else — no account, no Region, no prose rename of the
/// resource.
fn expected_pool_not_found(pool_id: &str) -> String {
    format!("CredentialProviderPool [{pool_id}] not found")
}

/// The same sentence for a provider identifier that resolves to no provider of the
/// pool the request named: the provider's id, and the pool it was looked for in.
fn expected_provider_not_found(pool_id: &str, provider_id: &str) -> String {
    format!("CredentialProvider [{provider_id}] not found in pool [{pool_id}]")
}

/// RULE: a pool delete is observed by polling the read until it answers the modelled
/// not-found error, whose message is the API's own sentence naming the pool the
/// identifier resolves to — so the refusal every delete-and-wait sequence ends on is
/// the same sentence whatever the pool held before, and whichever of the two spellings
/// `CredentialProviderPoolIdentifier` admits the poller carries.
///
/// The rows differ along what the rule generalises over: how many providers the pool
/// held before its delete (so whether the sequence passes through the conflict refusal
/// first), and which spelling the polling read addresses the pool by.
#[tokio::test]
async fn a_pool_delete_and_wait_poll_ends_on_the_api_worded_not_found() {
    let broker = Broker::new();
    // (case, how many providers the pool holds when its delete is first asked for,
    // whether the polling read spells the identifier as the pool's ARN)
    let cases: &[(&str, usize, bool)] = &[
        ("an already empty pool, polled by its id", 0, false),
        ("an already empty pool, polled by its ARN", 0, true),
        ("a pool emptied of one provider, polled by its id", 1, false),
        (
            "a pool emptied of two providers, polled by its ARN",
            2,
            true,
        ),
    ];

    for (index, (case, held, by_arn)) in cases.iter().enumerate() {
        let pool_id = broker.ready_pool(&format!("delete-and-wait-{index}")).await;
        let mut providers = Vec::new();
        for which in 0..*held {
            providers.push(
                broker
                    .ready_provider(
                        &pool_id,
                        &format!("held-provider-{which}"),
                        &api_key_configuration(&format!("key-{index}-{which}")),
                    )
                    .await,
            );
        }

        if !providers.is_empty() {
            let refused = broker.delete_pool(&pool_id).await;
            assert_eq!(
                refused.status, 409,
                "case {case:?}: a pool still holding a provider must refuse its delete, \
                 got {refused:?}"
            );
            assert_eq!(
                refused.text("message"),
                format!("Cannot delete CredentialProviderPool [{pool_id}]: child providers exist"),
                "case {case:?}: the conflict must be worded as the API words it, got {refused:?}"
            );
            for provider_id in &providers {
                let released = broker.delete_provider(&pool_id, provider_id).await;
                assert_eq!(
                    released.status, 202,
                    "case {case:?}: the provider's delete must be accepted, got {released:?}"
                );
            }
            broker.settle_now();
        }

        let accepted = broker.delete_pool(&pool_id).await;
        assert_eq!(
            accepted.status, 202,
            "case {case:?}: the emptied pool's delete must be accepted, got {accepted:?}"
        );
        assert_eq!(
            accepted.text("status"),
            "DELETING",
            "case {case:?}: the delete must report the transitional status, got {accepted:?}"
        );

        // Poll the read exactly as a delete-and-wait client does: look again until the
        // removal the clock owes has been made due, bounded by a generous deadline
        // rather than by how fast the host runs.
        let identifier = if *by_arn {
            expected_pool_arn(&pool_id)
        } else {
            pool_id.clone()
        };
        let started = std::time::Instant::now();
        let gone = loop {
            let polled = broker.get_pool(&identifier).await;
            if polled.status != 200 {
                break polled;
            }
            assert_eq!(
                polled.text("status"),
                "DELETING",
                "case {case:?}: a pool whose delete is in flight carries the transitional \
                 status, got {polled:?}"
            );
            assert!(
                started.elapsed() < CLOCK_DEADLINE,
                "case {case:?}: the pool must finish deleting on its own, got {polled:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_eq!(
            gone.status, 404,
            "case {case:?}: the poll must end on the modelled not-found status, got {gone:?}"
        );
        assert_eq!(
            gone.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: the poll must end on the modelled error, got {gone:?}"
        );
        assert_eq!(
            gone.text("message"),
            expected_pool_not_found(&pool_id),
            "case {case:?}: the refusal must be worded as the API words it, got {gone:?}"
        );
    }
}

/// RULE: the same wording holds for the sibling refusal a provider identifier that
/// resolves to no provider of its pool is answered with, so polling a provider read to
/// observe its asynchronous delete ends on the API's own sentence naming the provider
/// and the pool it was looked for in.
///
/// The rows differ along what the rule generalises over: which spelling each of the two
/// identifiers the request carries uses, since each slot of the sentence names the
/// resource its identifier resolves to.
#[tokio::test]
async fn a_provider_delete_and_wait_poll_ends_on_the_api_worded_not_found() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("provider-delete-and-wait").await;

    for (case, pool_by_arn, provider_by_arn) in [
        ("both identifiers as ids", false, false),
        ("the pool by its ARN", true, false),
        ("the provider by its ARN", false, true),
        ("both identifiers as ARNs", true, true),
    ] {
        let provider_id = broker
            .ready_provider(
                &pool_id,
                &format!("doomed-{pool_by_arn}-{provider_by_arn}"),
                &api_key_configuration("poll-key"),
            )
            .await;
        let accepted = broker.delete_provider(&pool_id, &provider_id).await;
        assert_eq!(
            accepted.status, 202,
            "case {case:?}: the provider's delete must be accepted, got {accepted:?}"
        );
        assert_eq!(
            accepted.text("status"),
            "DELETING",
            "case {case:?}: the delete must report the transitional status, got {accepted:?}"
        );

        let pool_identifier = if pool_by_arn {
            expected_pool_arn(&pool_id)
        } else {
            pool_id.clone()
        };
        let provider_identifier = if provider_by_arn {
            expected_provider_arn(&pool_id, &provider_id)
        } else {
            provider_id.clone()
        };
        let started = std::time::Instant::now();
        let gone = loop {
            let polled = broker
                .get_provider(&pool_identifier, &provider_identifier)
                .await;
            if polled.status != 200 {
                break polled;
            }
            assert_eq!(
                polled.text("status"),
                "DELETING",
                "case {case:?}: a provider whose delete is in flight carries the transitional \
                 status, got {polled:?}"
            );
            assert!(
                started.elapsed() < CLOCK_DEADLINE,
                "case {case:?}: the provider must finish deleting on its own, got {polled:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_eq!(
            gone.status, 404,
            "case {case:?}: the poll must end on the modelled not-found status, got {gone:?}"
        );
        assert_eq!(
            gone.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: the poll must end on the modelled error, got {gone:?}"
        );
        assert_eq!(
            gone.text("message"),
            expected_provider_not_found(&pool_id, &provider_id),
            "case {case:?}: the refusal must be worded as the API words it, got {gone:?}"
        );
    }
}
