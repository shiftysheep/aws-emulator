// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a refusal, and the two `Update*` operations, over the same
//! `MultiServiceRouter` the emulator serves with — with Secrets Manager and KMS
//! mounted beside it, because a provider's secret material and a pool's encryption key
//! really live there.
//!
//! The rules under test, each over a TABLE of inputs rather than one case:
//!
//! * a name a sibling resource already holds is refused with the API's own sentence,
//!   whose only variable parts are the name and — for a provider — the pool it was
//!   asked for in;
//! * an identifier that names no pool is refused with a sentence naming that
//!   identifier as the request spelled it;
//! * a resource that cannot be found is reported by its message alone, with the
//!   optional resource descriptor members of the refusal left out of the body;
//! * a `clientToken` already spent on another request names the OPERATION it was spent
//!   on, and never the token's own value;
//! * a value outside a declared bound is stated in the envelope AWS answers a boundary
//!   refusal in: a clause per requirement, naming the member and the requirement and
//!   stating no value, with a `@pattern` quoted as the expression itself rather than
//!   with the anchors a whole-value pattern wraps it in;
//! * a customer-managed KMS key identifier is persisted as the key ARN KMS resolved
//!   it to, whichever of the forms the member admits named it;
//! * `UpdateCredentialProviderPool` and `UpdateCredentialProvider` apply the fields
//!   the request carried, leave the rest alone, answer a transitional status that
//!   settles on its own, and refuse a taken name, an unknown resource and a provider
//!   type change with the modelled failures.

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

/// How long a poll waits for a condition the clock owes before giving up.
/// Generous: it bounds a condition, never the speed of the host.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long each look in such a poll loop waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A SigV4 credential scope naming `service`, which is how the router resolves a
/// request to it. Request authentication is off in the fixture, so the signature
/// itself is never verified.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATORTEST/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=00"
    )
}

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

    /// The member at the `/`-separated path `path`, if the body carries it.
    fn at(&self, path: &str) -> Option<&Value> {
        let mut here = &self.body;
        for segment in path.split('/').filter(|segment| !segment.is_empty()) {
            here = here.get(segment)?;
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

    /// The wire error code (`__type`), as a client matches on it.
    fn error_code(&self) -> String {
        self.text("__type")
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }
}

/// One emulator holding this service, the Secrets Manager its providers' secret
/// material lives in and the KMS its pools' keys live in, over ONE shared engine — as
/// `router/src/lib.rs` mounts them.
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
        router.register_service(
            service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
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

    /// One `awsJson1_1` call to the emulator's own KMS.
    async fn kms(&self, operation: &str, body: &Value) -> Answer {
        let host = format!("kms.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method(http::Method::POST)
            .uri(format!("https://{host}/"))
            .header("host", host)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("TrentService.{operation}"))
            .header("authorization", authorization("kms"))
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body }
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

    async fn update_pool(&self, request: &Value) -> Answer {
        self.post("/UpdateCredentialProviderPool", request).await
    }

    async fn list_pools(&self, request: &Value) -> Answer {
        self.post("/ListCredentialProviderPools", request).await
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

    async fn update_provider(&self, request: &Value) -> Answer {
        self.post("/UpdateCredentialProvider", request).await
    }

    /// A pool named `name`, created and settled to `READY`.
    async fn ready_pool(&self, name: &str) -> String {
        let created = self.create_pool(&json!({"name": name})).await;
        assert_eq!(
            created.status, 202,
            "the fixture pool {name:?} must be accepted, got {created:?}"
        );
        self.settle_now();
        created.text("credentialProviderPoolId")
    }

    /// An `API_KEY` provider named `name` in the pool `pool_id`, settled to `READY`.
    async fn ready_provider(&self, pool_id: &str, name: &str, material: &str) -> String {
        let created = self
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": name,
                "providerConfigurationInput": api_key_configuration(material),
            }))
            .await;
        assert_eq!(
            created.status, 202,
            "the fixture provider {name:?} must be accepted, got {created:?}"
        );
        self.settle_now();
        created.text("credentialProviderId")
    }

    /// The status the store holds for the pool `pool_id`, or the empty string when it
    /// holds no such pool.
    fn pool_status(&self, pool_id: &str) -> String {
        self.state()
            .lock()
            .pool(pool_id)
            .map(|pool| pool.status.clone())
            .unwrap_or_default()
    }

    /// Look again until the pool `pool_id` reports its terminal status, or the generous
    /// [`CLOCK_DEADLINE`] passes. The CONDITION is waited for, never a fixed time.
    async fn poll_pool_ready(&self, case: &str, pool_id: &str) {
        let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
        loop {
            self.settle_now();
            let status = self.pool_status(pool_id);
            if status == state::STATUS_READY {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: the pool never reached READY, last read {status:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// The configuration of an `API_KEY` provider whose key the service stores in a secret
/// it owns — the smallest configuration a create is accepted with.
fn api_key_configuration(material: &str) -> Value {
    json!({"apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": material}}})
}

/// The configuration of an `OAUTH` provider, which is the OTHER provider type and so
/// the one an update of an `API_KEY` provider may not change to.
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

/// The message the boundary envelope states for `clauses`, each a member path and the
/// requirement its value broke.
fn stated_refusal(clauses: &[(&str, &str)]) -> String {
    let count = clauses.len();
    let noun = if count == 1 { "error" } else { "errors" };
    let body = clauses
        .iter()
        .map(|(path, requirement)| {
            format!("Value at '{path}' failed to satisfy constraint: {requirement}")
        })
        .collect::<Vec<String>>()
        .join("; ");
    format!("{count} validation {noun} detected: {body}")
}

/// RULE: a name a sibling resource already holds is refused with the sentence this API
/// states for that conflict — the pool's naming the name, the provider's naming the
/// name and the pool it was asked for in — with nothing else in it.
///
/// The rows differ along what the rule generalises over: the character classes the
/// name admits and its length, up to the declared maximum.
#[tokio::test]
async fn a_name_a_sibling_already_holds_is_stated_as_taken() {
    let broker = Broker::new();
    let names = [
        ("a short name", "alpha".to_string()),
        ("a name with every admitted punctuation", "a.b_c-d".to_string()),
        ("a name at the declared maximum", "n".repeat(128)),
    ];

    for (case, name) in &names {
        let pool_id = broker.ready_pool(name).await;
        let taken = broker.create_pool(&json!({"name": name})).await;
        assert_eq!(
            taken.status, 409,
            "case {case:?}: a taken pool name must be refused with 409, got {taken:?}"
        );
        assert_eq!(
            taken.error_code(),
            "ConflictException",
            "case {case:?}: expected a ConflictException, got {taken:?}"
        );
        assert_eq!(
            taken.text("reason"),
            "RESOURCE_ALREADY_EXISTS",
            "case {case:?}: expected the already-exists reason, got {taken:?}"
        );
        assert_eq!(
            taken.text("message"),
            format!("CredentialProviderPool with name [{name}] already exists"),
            "case {case:?}: the refusal must name the pool name and nothing else, got {taken:?}"
        );

        let provider_id = broker.ready_provider(&pool_id, name, "key-material").await;
        assert!(
            !provider_id.is_empty(),
            "case {case:?}: the fixture provider must report an id"
        );
        let clash = broker
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": name,
                "providerConfigurationInput": api_key_configuration("other-material"),
            }))
            .await;
        assert_eq!(
            clash.status, 409,
            "case {case:?}: a taken provider name must be refused with 409, got {clash:?}"
        );
        assert_eq!(
            clash.text("message"),
            format!("Credential provider [{name}] in pool [{pool_id}] already exists"),
            "case {case:?}: the refusal must name the provider name and its pool, got {clash:?}"
        );
        assert_eq!(
            clash.text("reason"),
            "RESOURCE_ALREADY_EXISTS",
            "case {case:?}: expected the already-exists reason, got {clash:?}"
        );
    }
}

/// RULE: an identifier that names no pool of this account is refused with a sentence
/// naming the pool ID the identifier resolves to, whichever of the two spellings a
/// `CredentialProviderPoolIdentifier` admits the request used.
///
/// The rows differ along the spellings a `CredentialProviderPoolIdentifier` admits, and
/// along why each names nothing: never minted, already deleted, or another account's.
#[tokio::test]
async fn an_identifier_naming_no_pool_is_stated_as_not_found() {
    let broker = Broker::new();
    let held = broker.ready_pool("the-only-pool").await;
    let deleted = broker.ready_pool("the-deleted-pool").await;
    let accepted = broker
        .post(
            "/DeleteCredentialProviderPool",
            &json!({"credentialProviderPoolIdentifier": deleted}),
        )
        .await;
    assert_eq!(
        accepted.status, 202,
        "the fixture delete must be accepted, got {accepted:?}"
    );
    broker.settle_now();

    // Each row carries the identifier the request spells and the pool ID it resolves
    // to, which is what the refusal has to name.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "an id nothing minted",
            "cpp0000000000099".to_string(),
            "cpp0000000000099".to_string(),
        ),
        (
            "the ARN of a pool nothing minted",
            pool_arn("cpp0000000000099"),
            "cpp0000000000099".to_string(),
        ),
        (
            "the id of a pool whose delete finished",
            deleted.clone(),
            deleted.clone(),
        ),
        (
            "the ARN of a pool whose delete finished",
            pool_arn(&deleted),
            deleted.clone(),
        ),
        (
            "an ARN of another account's pool",
            format!("arn:aws:credentialbroker:{REGION}:000000000001:credentialproviderpool/{held}"),
            held.clone(),
        ),
    ];

    for (case, identifier, pool_id) in &rows {
        let answered = broker.get_pool(identifier).await;
        assert_eq!(
            answered.status, 404,
            "case {case:?}: expected 404, got {answered:?}"
        );
        assert_eq!(
            answered.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {answered:?}"
        );
        assert_eq!(
            answered.text("message"),
            format!("CredentialProviderPool [{pool_id}] not found"),
            "case {case:?}: the refusal must name the pool id the identifier resolves to, got \
             {answered:?}"
        );
    }

    // The two spellings of ONE missing pool are refused with ONE body: the message is a
    // function of which pool is missing, never of how the caller spelled it.
    let by_id = broker.get_pool(&deleted).await;
    let by_arn = broker.get_pool(&pool_arn(&deleted)).await;
    assert_eq!(
        by_id.text("message"),
        by_arn.text("message"),
        "case \"both spellings of one missing pool\": one missing pool must be stated one way, \
         got {by_id:?} and {by_arn:?}"
    );
}

/// RULE: a `clientToken` already spent on another request is refused with a sentence
/// naming the OPERATION the token was spent on, and never the token's own value.
///
/// The rows are the two creates that take a `clientToken`, which is what the sentence's
/// one variable part ranges over.
#[tokio::test]
async fn a_spent_client_token_names_the_operation_and_not_the_token() {
    let broker = Broker::new();
    let token = "a-token-the-caller-chose";

    let first = broker
        .create_pool(&json!({"name": "token-pool", "clientToken": token}))
        .await;
    assert_eq!(
        first.status, 202,
        "the first create must be accepted, got {first:?}"
    );
    let pool_id = first.text("credentialProviderPoolId");
    broker.settle_now();

    let provider = broker
        .create_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "name": "token-provider",
            "clientToken": token,
            "providerConfigurationInput": api_key_configuration("key-material"),
        }))
        .await;
    assert_eq!(
        provider.status, 202,
        "the first provider create must be accepted, got {provider:?}"
    );
    broker.settle_now();

    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "the pool create the token was spent on",
            "CreateCredentialProviderPool",
            json!({"name": "another-pool", "clientToken": token}),
        ),
        (
            "the provider create the token was spent on",
            "CreateCredentialProvider",
            json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": "another-provider",
                "clientToken": token,
                "providerConfigurationInput": api_key_configuration("key-material"),
            }),
        ),
    ];

    for (case, operation, request) in &rows {
        let route = if *operation == "CreateCredentialProviderPool" {
            "/CreateCredentialProviderPool"
        } else {
            "/CreateCredentialProvider"
        };
        let refused = broker.post(route, request).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {refused:?}"
        );
        assert_eq!(
            refused.text("reason"),
            "IDEMPOTENT_PARAMETER_MISMATCH",
            "case {case:?}: expected the idempotency reason, got {refused:?}"
        );
        assert_eq!(
            refused.text("message"),
            format!("clientToken was already used for a different {operation} request"),
            "case {case:?}: the refusal must name the operation, got {refused:?}"
        );
        assert!(
            !refused.text("message").contains(token),
            "case {case:?}: the refusal must not quote the token, got {refused:?}"
        );
    }
}

/// RULE: a value outside a declared bound is refused in the envelope AWS answers a
/// boundary refusal in — one clause per requirement the value broke, naming the member
/// and the requirement, stating NO value, and quoting a `@pattern` as the expression
/// itself without the anchors a whole-value pattern wraps it in.
///
/// The rows differ along what the rule generalises over: the constraint class (a length
/// ceiling, a length floor, a pattern, a collection's length, a numeric range), the kind
/// of member (a string, a list, an integer) and how many requirements one value broke.
/// The declared bounds and patterns come from
/// `smithy_query(query="operation", operation="CreateCredentialProvider,ListCredentialProviders")`.
#[tokio::test]
async fn a_value_outside_a_declared_bound_states_no_value_and_no_anchors() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("bound-pool").await;

    // `ProviderName`'s declared requirements, as the clauses that state them: its
    // pattern quoted as the expression it is, without the anchors the model wraps it in.
    let name_pattern = "Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]{1,128}";
    let name_ceiling = "Member must have length less than or equal to 128";
    let name_floor = "Member must have length greater than or equal to 1";

    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a name one character past the declared maximum",
            "/CreateCredentialProvider",
            json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": "a".repeat(129),
                "providerConfigurationInput": api_key_configuration("key-material"),
            }),
            stated_refusal(&[("name", name_ceiling), ("name", name_pattern)]),
        ),
        (
            "a name within the length bounds but outside the pattern",
            "/CreateCredentialProvider",
            json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": "has a space",
                "providerConfigurationInput": api_key_configuration("key-material"),
            }),
            stated_refusal(&[("name", name_pattern)]),
        ),
        (
            "a name under the declared minimum",
            "/CreateCredentialProvider",
            json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": "",
                "providerConfigurationInput": api_key_configuration("key-material"),
            }),
            stated_refusal(&[("name", name_floor), ("name", name_pattern)]),
        ),
        (
            "a filter list one entry past its declared maximum",
            "/ListCredentialProviders",
            json!({
                "credentialProviderPoolIdentifier": pool_id,
                "providerTypes": vec!["API_KEY"; 11],
            }),
            stated_refusal(&[(
                "providerTypes",
                "Member must have length less than or equal to 10",
            )]),
        ),
        (
            "a page size one past its declared maximum",
            "/ListCredentialProviders",
            json!({"credentialProviderPoolIdentifier": pool_id, "maxResults": 21}),
            stated_refusal(&[(
                "maxResults",
                "Member must have value less than or equal to 20",
            )]),
        ),
        (
            "a page size one under its declared minimum",
            "/ListCredentialProviders",
            json!({"credentialProviderPoolIdentifier": pool_id, "maxResults": 0}),
            stated_refusal(&[(
                "maxResults",
                "Member must have value greater than or equal to 1",
            )]),
        ),
        (
            "a credential value one character past its declared maximum",
            "/CreateCredentialProvider",
            json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": "over-long-key",
                "providerConfigurationInput": api_key_configuration(&"k".repeat(65537)),
            }),
            stated_refusal(&[(
                "providerConfigurationInput.apiKeyConfiguration.apiKeySecretInput.apiKey",
                "Member must have length less than or equal to 65536",
            )]),
        ),
    ];

    for (case, route, request, expected) in &rows {
        let refused = broker.post(route, request).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {refused:?}"
        );
        assert_eq!(
            &refused.text("message"),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.text("message")
        );
    }
}

/// RULE: a credential value this service has to put into a Secrets Manager secret of
/// its own is refused when the document holding it would not fit inside the bound
/// Secrets Manager declares for a secret value — rather than attempted and reported as
/// a fault of this service.
///
/// The rows walk that bound: a value the document still fits inside, and the shortest
/// value whose document does not, which is the declared maximum of the member itself
/// (the document names the material under a key, so it is longer than the material).
#[tokio::test]
async fn a_credential_value_too_large_for_a_secret_is_refused() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("storage-pool").await;

    let rows: Vec<(&str, usize, u16)> = vec![
        ("a value whose document still fits", 60_000, 202),
        ("a value at the member's declared maximum", 65_536, 400),
    ];

    for (index, (case, length, expected_status)) in rows.iter().enumerate() {
        let answered = broker
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": format!("storage-provider-{index}"),
                "providerConfigurationInput": api_key_configuration(&"k".repeat(*length)),
            }))
            .await;
        assert_eq!(
            answered.status, *expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {answered:?}"
        );
        if *expected_status == 400 {
            assert_eq!(
                answered.error_code(),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {answered:?}"
            );
            assert_eq!(
                answered.text("message"),
                "The credential value is too large to store in Secrets Manager. Provide a shorter \
                 value.",
                "case {case:?}: expected the too-large sentence, got {answered:?}"
            );
            assert!(
                !answered.text("message").contains("kkkk"),
                "case {case:?}: the refusal must not quote the credential, got {answered:?}"
            );
        }
    }
}

/// RULE: `ListCredentialProviderPools` reports the pools of this account, honouring the
/// case-sensitive `nameContains` filter and `maxResults`/`nextToken` paging — so a pool
/// renamed by `UpdateCredentialProviderPool` moves between the filters that match it.
#[tokio::test]
async fn the_pool_listing_filters_and_pages_and_follows_a_rename() {
    let broker = Broker::new();
    for name in ["alpha-one", "alpha-two", "beta-one"] {
        broker.ready_pool(name).await;
    }

    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "no filter at all",
            json!({}),
            vec!["alpha-one", "alpha-two", "beta-one"],
        ),
        (
            "a substring two pools carry",
            json!({"nameContains": "alpha"}),
            vec!["alpha-one", "alpha-two"],
        ),
        (
            "a substring matched case-sensitively",
            json!({"nameContains": "Alpha"}),
            vec![],
        ),
        (
            "a substring one pool carries",
            json!({"nameContains": "beta"}),
            vec!["beta-one"],
        ),
    ];

    for (case, request, expected) in &rows {
        let answered = broker.list_pools(request).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the listing must be served, got {answered:?}"
        );
        assert_eq!(
            &pool_names(&answered),
            expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
    }

    // One pool per page: a token is emitted while a further page exists and not after.
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let request = match token.as_deref() {
            None => json!({"maxResults": 1}),
            Some(next) => json!({"maxResults": 1, "nextToken": next}),
        };
        let page = broker.list_pools(&request).await;
        assert_eq!(
            page.status, 200,
            "case \"one pool per page\": the listing must be served, got {page:?}"
        );
        let names = pool_names(&page);
        assert!(
            names.len() <= 1,
            "case \"one pool per page\": a page must carry at most one pool, got {page:?}"
        );
        seen.extend(names.into_iter().map(str::to_string));
        token = page
            .at("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        seen,
        vec!["alpha-one", "alpha-two", "beta-one"],
        "case \"one pool per page\": paging must report every pool exactly once, got {seen:?}"
    );

    // A rename moves the pool between the filters that match it.
    let beta = broker.list_pools(&json!({"nameContains": "beta"})).await;
    let beta_id = beta
        .body
        .get("items")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("credentialProviderPoolId"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let moved = broker
        .update_pool(&json!({
            "credentialProviderPoolIdentifier": beta_id,
            "name": "alpha-three",
        }))
        .await;
    assert_eq!(
        moved.status, 202,
        "case \"a rename\": the update must be accepted, got {moved:?}"
    );
    broker.settle_now();
    let old_filter = broker.list_pools(&json!({"nameContains": "beta"})).await;
    assert_eq!(
        pool_names(&old_filter),
        Vec::<&str>::new(),
        "case \"a rename\": the old name must match nothing, got {old_filter:?}"
    );
    let new_filter = broker.list_pools(&json!({"nameContains": "alpha"})).await;
    assert_eq!(
        pool_names(&new_filter),
        vec!["alpha-one", "alpha-two", "alpha-three"],
        "case \"a rename\": the new name must match the filter it moved into, got {new_filter:?}"
    );
}

/// The pool names a listing reported, in the order it reported them.
fn pool_names(answered: &Answer) -> Vec<&str> {
    answered
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: whichever of the forms `kmsKeyIdentifier` admits a request names the key by,
/// the pool persists and reports the key ARN KMS resolved that identifier to — an alias
/// is a mutable pointer, so what is stored is the key and not the pointer.
///
/// The rows are the three forms the member's own pattern admits: a bare alias name, an
/// alias ARN and a key ARN.
#[tokio::test]
async fn a_customer_managed_key_is_persisted_as_the_key_arn_kms_resolved() {
    let broker = Broker::new();
    let created_key = broker.kms("CreateKey", &json!({})).await;
    assert_eq!(
        created_key.status, 200,
        "the fixture key must be created, got {created_key:?}"
    );
    let key_arn = created_key.deep("KeyMetadata/Arn");
    let key_id = created_key.deep("KeyMetadata/KeyId");
    assert!(
        !key_arn.is_empty() && !key_id.is_empty(),
        "the fixture key must report its id and ARN, got {created_key:?}"
    );

    let alias_name = "alias/credential-broker-pool";
    let aliased = broker
        .kms(
            "CreateAlias",
            &json!({"AliasName": alias_name, "TargetKeyId": key_id}),
        )
        .await;
    assert_eq!(
        aliased.status, 200,
        "the fixture alias must be created, got {aliased:?}"
    );
    let alias_arn = format!(
        "arn:aws:kms:{REGION}:{}:{}",
        ::engine::emulator_account_id(),
        alias_name
    );

    let rows: Vec<(&str, String)> = vec![
        ("a bare alias name", alias_name.to_string()),
        ("an alias ARN", alias_arn),
        ("the key's own ARN", key_arn.clone()),
    ];

    for (index, (case, identifier)) in rows.iter().enumerate() {
        let created = broker
            .create_pool(&json!({
                "name": format!("encrypted-pool-{index}"),
                "encryptionConfiguration": {"customerManaged": {"kmsKeyIdentifier": identifier}},
            }))
            .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: the create must be accepted, got {created:?}"
        );
        assert_eq!(
            created.deep("encryptionConfiguration/customerManaged/kmsKeyIdentifier"),
            key_arn,
            "case {case:?}: the create must answer the resolved key ARN, got {created:?}"
        );
        broker.settle_now();

        let pool_id = created.text("credentialProviderPoolId");
        let read = broker.get_pool(&pool_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the pool must read back, got {read:?}"
        );
        assert_eq!(
            read.deep("encryptionConfiguration/customerManaged/kmsKeyIdentifier"),
            key_arn,
            "case {case:?}: the stored configuration must be the resolved key ARN, got {read:?}"
        );
    }
}

/// RULE: `UpdateCredentialProviderPool` writes the fields the request carried, leaves
/// every other field as it was, and answers the pool with a transitional status that
/// reaches `READY` on its own.
///
/// The rows differ along which field the partial update carries.
#[tokio::test]
async fn a_pool_update_writes_only_the_fields_it_carries() {
    let broker = Broker::new();
    let created = broker
        .create_pool(&json!({
            "name": "pool-before",
            "encryptionConfiguration": {"serviceManaged": {}},
            "identityCenterConfiguration": {
                "idcInstanceArn": "arn:aws:sso:::instance/ssoins-0123456789abcdef",
            },
        }))
        .await;
    assert_eq!(
        created.status, 202,
        "the fixture pool must be accepted, got {created:?}"
    );
    let pool_id = created.text("credentialProviderPoolId");
    broker.settle_now();

    // A rename alone: the name changes and the Identity Center binding does not.
    let renamed = broker
        .update_pool(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "name": "pool-after",
        }))
        .await;
    assert_eq!(
        renamed.status, 202,
        "case \"a rename\": expected 202, got {renamed:?}"
    );
    assert_eq!(
        renamed.text("status"),
        "UPDATING",
        "case \"a rename\": the update must answer a transitional status, got {renamed:?}"
    );
    assert_eq!(
        renamed.text("name"),
        "pool-after",
        "case \"a rename\": the update must answer the new name, got {renamed:?}"
    );

    broker.poll_pool_ready("a rename", &pool_id).await;

    let read = broker.get_pool(&pool_id).await;
    assert_eq!(
        read.text("name"),
        "pool-after",
        "case \"a rename\": the renamed pool must read back under its new name, got {read:?}"
    );
    assert_eq!(
        read.deep("identityCenterConfiguration/idcInstanceArn"),
        "arn:aws:sso:::instance/ssoins-0123456789abcdef",
        "case \"a rename\": an omitted field must be left unchanged, got {read:?}"
    );

    // Disassociating Identity Center alone: the binding goes and the name stays.
    let disassociated = broker
        .update_pool(&json!({
            "credentialProviderPoolIdentifier": pool_arn(&pool_id),
            "identityCenterUpdate": {"disassociate": {}},
        }))
        .await;
    assert_eq!(
        disassociated.status, 202,
        "case \"a disassociation\": expected 202, got {disassociated:?}"
    );
    broker.settle_now();
    let read = broker.get_pool(&pool_id).await;
    assert_eq!(
        read.text("name"),
        "pool-after",
        "case \"a disassociation\": the name must be left unchanged, got {read:?}"
    );
    assert!(
        read.at("identityCenterConfiguration").is_none(),
        "case \"a disassociation\": the binding must be gone, got {read:?}"
    );
}

/// RULE: a pool update is refused — with nothing written — when the new name is one
/// another pool holds, and when the identifier names no pool at all.
#[tokio::test]
async fn a_pool_update_is_refused_for_a_taken_name_and_an_unknown_pool() {
    let broker = Broker::new();
    let first = broker.ready_pool("first-pool").await;
    let second = broker.ready_pool("second-pool").await;

    let clash = broker
        .update_pool(&json!({
            "credentialProviderPoolIdentifier": second,
            "name": "first-pool",
        }))
        .await;
    assert_eq!(
        clash.status, 409,
        "case \"a name another pool holds\": expected 409, got {clash:?}"
    );
    assert_eq!(
        clash.text("message"),
        "CredentialProviderPool with name [first-pool] already exists",
        "case \"a name another pool holds\": expected the conflict sentence, got {clash:?}"
    );
    let unchanged = broker.get_pool(&second).await;
    assert_eq!(
        unchanged.text("name"),
        "second-pool",
        "case \"a name another pool holds\": the refused update must write nothing, got \
         {unchanged:?}"
    );
    assert_eq!(
        unchanged.text("status"),
        "READY",
        "case \"a name another pool holds\": the refused update must write no status, got \
         {unchanged:?}"
    );

    // Its OWN name is not a conflict with itself, which is what makes repeating an
    // update answer the same way.
    let repeated = broker
        .update_pool(&json!({
            "credentialProviderPoolIdentifier": first,
            "name": "first-pool",
        }))
        .await;
    assert_eq!(
        repeated.status, 202,
        "case \"the pool's own name\": expected 202, got {repeated:?}"
    );

    let missing = broker
        .update_pool(&json!({
            "credentialProviderPoolIdentifier": "cpp0000000000099",
            "name": "whatever",
        }))
        .await;
    assert_eq!(
        missing.status, 404,
        "case \"an id nothing minted\": expected 404, got {missing:?}"
    );
    assert_eq!(
        missing.text("message"),
        "CredentialProviderPool [cpp0000000000099] not found",
        "case \"an id nothing minted\": expected the not-found sentence, got {missing:?}"
    );
}

/// RULE: `UpdateCredentialProvider` renames a provider and repoints its credential
/// material, leaving every field the request did not carry as it was — and refuses a
/// configuration of another provider type as a combination it does not serve, naming
/// the member the stored provider's type requires.
#[tokio::test]
async fn a_provider_update_renames_and_repoints_but_cannot_change_the_type() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("update-pool").await;
    let provider_id = broker
        .ready_provider(&pool_id, "provider-before", "first-material")
        .await;
    let before = broker.get_provider(&pool_id, &provider_id).await;
    let first_secret = before.deep("providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretArn");
    assert!(
        !first_secret.is_empty(),
        "the fixture provider must report the secret holding its key, got {before:?}"
    );

    // A rename alone leaves the configuration as it was.
    let renamed = broker
        .update_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "credentialProviderIdentifier": provider_id,
            "name": "provider-after",
        }))
        .await;
    assert_eq!(
        renamed.status, 202,
        "case \"a rename\": expected 202, got {renamed:?}"
    );
    assert_eq!(
        renamed.text("status"),
        "UPDATING",
        "case \"a rename\": the update must answer a transitional status, got {renamed:?}"
    );
    broker.settle_now();
    let read = broker.get_provider(&pool_id, &provider_id).await;
    assert_eq!(
        read.text("name"),
        "provider-after",
        "case \"a rename\": the provider must read back under its new name, got {read:?}"
    );
    assert_eq!(
        read.deep("providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretArn"),
        first_secret,
        "case \"a rename\": an omitted configuration must be left unchanged, got {read:?}"
    );
    assert_eq!(
        read.text("status"),
        "READY",
        "case \"a rename\": the provider must settle on its own, got {read:?}"
    );

    // Repointing the credential material: the configuration is resolved exactly as a
    // create's is, so the provider ends up naming a secret that really holds the key.
    let repointed = broker
        .update_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "credentialProviderIdentifier": provider_id,
            "providerConfigurationInput": api_key_configuration("second-material"),
        }))
        .await;
    assert_eq!(
        repointed.status, 202,
        "case \"a repointed secret\": expected 202, got {repointed:?}"
    );
    broker.settle_now();
    let read = broker.get_provider(&pool_id, &provider_id).await;
    let second_secret =
        read.deep("providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretArn");
    assert!(
        !second_secret.is_empty(),
        "case \"a repointed secret\": the provider must name the secret holding its key, got \
         {read:?}"
    );
    assert_eq!(
        read.deep("providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretSource"),
        "MANAGED",
        "case \"a repointed secret\": a supplied value is held in a secret this service owns, \
         got {read:?}"
    );

    // The OTHER provider type, in BOTH directions: refused as a combination the
    // service does not serve, with nothing written, and told which configuration member
    // the STORED provider requires — so the sentence follows the provider's own type
    // and never the request's.
    let oauth_pool = broker.ready_pool("update-oauth-pool").await;
    let oauth_created = broker
        .create_provider(&json!({
            "credentialProviderPoolIdentifier": oauth_pool,
            "name": "oauth-provider",
            "providerConfigurationInput": oauth_configuration("client-id"),
        }))
        .await;
    assert_eq!(
        oauth_created.status, 202,
        "the fixture OAuth provider must be accepted, got {oauth_created:?}"
    );
    broker.settle_now();
    let oauth_provider_id = oauth_created.text("credentialProviderId");

    let directions: Vec<(&str, &str, &str, Value, &str, &str)> = vec![
        (
            "an OAuth configuration on an API key provider",
            &pool_id,
            &provider_id,
            oauth_configuration("client-id"),
            "API_KEY",
            "configuration must specify apiKeyConfiguration for an API key credential provider.",
        ),
        (
            "an API key configuration on an OAuth provider",
            &oauth_pool,
            &oauth_provider_id,
            api_key_configuration("third-material"),
            "OAUTH",
            "configuration must specify oauthConfiguration for an OAuth credential provider.",
        ),
    ];

    for (case, pool, provider, configuration, held_type, expected_message) in &directions {
        let type_change = broker
            .update_provider(&json!({
                "credentialProviderPoolIdentifier": pool,
                "credentialProviderIdentifier": provider,
                "providerConfigurationInput": configuration,
            }))
            .await;
        assert_eq!(
            type_change.status, 400,
            "case {case:?}: expected 400, got {type_change:?}"
        );
        assert_eq!(
            type_change.error_code(),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {type_change:?}"
        );
        assert_eq!(
            type_change.text("reason"),
            "UNSUPPORTED_CONFIGURATION",
            "case {case:?}: expected the unsupported-combination reason, got {type_change:?}"
        );
        assert_eq!(
            type_change.text("message"),
            *expected_message,
            "case {case:?}: the refusal must name the member the stored provider requires, got \
             {type_change:?}"
        );
        // The sentence is derived from the STORED provider, so it quotes nothing of the
        // one request that broke the rule: not the provider, not its pool and not the
        // credential material.
        for quoted in [*pool, *provider, "client-id", "third-material"] {
            assert!(
                !type_change.text("message").contains(quoted),
                "case {case:?}: the refusal must not quote {quoted:?} from the request, got \
                 {type_change:?}"
            );
        }
        // "Nothing was changed": the provider keeps the type it was created with.
        let after = broker.get_provider(pool, provider).await;
        assert_eq!(
            after.text("providerType"),
            *held_type,
            "case {case:?}: the refused update must write nothing, got {after:?}"
        );
    }

    let after = broker.get_provider(&pool_id, &provider_id).await;
    assert_eq!(
        after.deep("providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretArn"),
        second_secret,
        "case \"a provider type change\": the refused update must leave the configuration as it \
         was, got {after:?}"
    );

    // A provider identifier that names nothing in this pool is the modelled 404.
    let missing = broker
        .update_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "credentialProviderIdentifier": "cpr0000000000099",
            "name": "whatever",
        }))
        .await;
    assert_eq!(
        missing.status, 404,
        "case \"an id nothing minted\": expected 404, got {missing:?}"
    );
    assert_eq!(
        missing.error_code(),
        "ResourceNotFoundException",
        "case \"an id nothing minted\": expected a ResourceNotFoundException, got {missing:?}"
    );
}

/// RULE: an update's `providerConfigurationInput` is a PARTIAL configuration — "on
/// update every field is optional and an omitted field is left unchanged" — so each
/// member the request carries is resolved exactly as a create's is and each member it
/// omits stays at what the provider already holds.
///
/// The rows differ along what the rule generalises over: the provider type, which
/// member the request carries, and whether it carries none at all.
#[tokio::test]
async fn an_update_configuration_leaves_every_member_it_omits_unchanged() {
    let broker = Broker::new();
    let pool_id = broker.ready_pool("partial-pool").await;

    // The API key provider: the only member its configuration has is the secret
    // material, so an update that omits it must leave the provider naming the same
    // secret.
    let api_key_provider = broker
        .ready_provider(&pool_id, "partial-api-key", "first-material")
        .await;
    let before = broker.get_provider(&pool_id, &api_key_provider).await;
    let secret_at = "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretArn";
    let held_secret = before.deep(secret_at);
    assert!(
        !held_secret.is_empty(),
        "the fixture provider must name the secret holding its key, got {before:?}"
    );

    let empty_configuration = broker
        .update_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "credentialProviderIdentifier": api_key_provider,
            "providerConfigurationInput": {"apiKeyConfiguration": {}},
        }))
        .await;
    assert_eq!(
        empty_configuration.status, 202,
        "case \"an API key configuration carrying no member\": expected 202, got \
         {empty_configuration:?}"
    );
    broker.settle_now();
    let read = broker.get_provider(&pool_id, &api_key_provider).await;
    assert_eq!(
        read.deep(secret_at),
        held_secret,
        "case \"an API key configuration carrying no member\": the stored secret must be left \
         unchanged, got {read:?}"
    );
    assert_eq!(
        read.text("providerType"),
        "API_KEY",
        "case \"an API key configuration carrying no member\": the type must be left unchanged, \
         got {read:?}"
    );

    // The OAuth provider: the members are independent, so each row carries one and
    // leaves the others where they were.
    let oauth_created = broker
        .create_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "name": "partial-oauth",
            "providerConfigurationInput": oauth_configuration("client-id"),
        }))
        .await;
    assert_eq!(
        oauth_created.status, 202,
        "the fixture OAuth provider must be accepted, got {oauth_created:?}"
    );
    broker.settle_now();
    let oauth_provider = oauth_created.text("credentialProviderId");
    let grants_at = "providerConfiguration/oauthConfiguration/allowedGrantTypes";
    let client_id_at = "providerConfiguration/oauthConfiguration/vendorConfigurationOutput/\
                        githubConfiguration/clientAuthenticationConfiguration/clientId";

    let rows: Vec<(&str, Value, Value, &str)> = vec![
        (
            "an OAuth configuration carrying no member",
            json!({"oauthConfiguration": {}}),
            json!(["CLIENT_CREDENTIALS"]),
            "client-id",
        ),
        (
            "an OAuth configuration carrying only the grant types",
            json!({"oauthConfiguration": {"allowedGrantTypes": ["TOKEN_EXCHANGE"]}}),
            json!(["TOKEN_EXCHANGE"]),
            "client-id",
        ),
        (
            "an OAuth configuration carrying only the vendor",
            json!({
                "oauthConfiguration": {
                    "vendorConfigurationInput": {
                        "githubConfiguration": {
                            "clientAuthenticationConfiguration": {
                                "clientId": "second-client-id",
                                "clientSecret": {"clientSecret": "gh-secret-value"},
                            }
                        }
                    }
                }
            }),
            json!(["TOKEN_EXCHANGE"]),
            "second-client-id",
        ),
    ];

    for (case, configuration, expected_grants, expected_client_id) in &rows {
        let answered = broker
            .update_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "credentialProviderIdentifier": oauth_provider,
                "providerConfigurationInput": configuration,
            }))
            .await;
        assert_eq!(
            answered.status, 202,
            "case {case:?}: expected 202, got {answered:?}"
        );
        broker.settle_now();
        let read = broker.get_provider(&pool_id, &oauth_provider).await;
        assert_eq!(
            read.at(grants_at),
            Some(expected_grants),
            "case {case:?}: the grant types must be the resulting ones, got {read:?}"
        );
        assert_eq!(
            read.deep(client_id_at),
            *expected_client_id,
            "case {case:?}: the vendor configuration must be the resulting one, got {read:?}"
        );
    }
}

/// RULE: a not-found refusal names the RESOURCE the identifier resolves to, so every
/// operation refusing the same missing resource states the same sentence whichever of
/// the spellings its identifier member admits — the service-generated id or the
/// resource's ARN — the request carried.
///
/// The rows differ along what the rule generalises over: which resource is missing
/// (a pool, a provider), why it is missing (never minted, deleted), which operation
/// addresses it, and which spelling each identifier the request carries uses.
#[tokio::test]
async fn a_not_found_refusal_names_the_resource_its_identifier_resolves_to() {
    let broker = Broker::new();
    let live_pool = broker.ready_pool("wording-live-pool").await;
    let gone_provider = broker
        .ready_provider(&live_pool, "wording-gone-provider", "sk-live-1")
        .await;
    let provider_deleted = broker
        .post(
            "/DeleteCredentialProvider",
            &json!({
                "credentialProviderPoolIdentifier": live_pool,
                "credentialProviderIdentifier": gone_provider,
            }),
        )
        .await;
    assert_eq!(
        provider_deleted.status, 202,
        "the fixture provider delete must be accepted, got {provider_deleted:?}"
    );
    let gone_pool = broker.ready_pool("wording-gone-pool").await;
    let pool_deleted = broker
        .post(
            "/DeleteCredentialProviderPool",
            &json!({"credentialProviderPoolIdentifier": gone_pool}),
        )
        .await;
    assert_eq!(
        pool_deleted.status, 202,
        "the fixture pool delete must be accepted, got {pool_deleted:?}"
    );
    broker.settle_now();

    // Ids of the form this service mints that it never minted.
    let unminted_pool = "cpp0000000000099".to_string();
    let unminted_provider = "cpr0000000000099".to_string();

    // Every operation that addresses a pool by `credentialProviderPoolIdentifier`, each
    // asked for a pool that is not there in both spellings of it.
    type PoolRequest = fn(&str) -> Value;
    let pool_routes: Vec<(&str, PoolRequest)> = vec![
        ("/GetCredentialProviderPool", |identifier| {
            json!({"credentialProviderPoolIdentifier": identifier})
        }),
        ("/UpdateCredentialProviderPool", |identifier| {
            json!({"credentialProviderPoolIdentifier": identifier, "name": "renamed"})
        }),
        ("/DeleteCredentialProviderPool", |identifier| {
            json!({"credentialProviderPoolIdentifier": identifier})
        }),
        ("/ListCredentialProviders", |identifier| {
            json!({"credentialProviderPoolIdentifier": identifier})
        }),
        ("/CreateCredentialProvider", |identifier| {
            json!({
                "credentialProviderPoolIdentifier": identifier,
                "name": "orphan",
                "providerConfigurationInput": {
                    "apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": "sk-live-2"}}
                },
            })
        }),
    ];
    let missing_pools = [
        ("a pool nothing minted", unminted_pool.clone()),
        ("a pool whose delete finished", gone_pool.clone()),
    ];

    for (why, pool_id) in &missing_pools {
        for (spelling, identifier) in [("its id", pool_id.clone()), ("its ARN", pool_arn(pool_id))] {
            for (route, body) in &pool_routes {
                let case = format!("{route} asked for {why} by {spelling}");
                let answered = broker.post(route, &body(&identifier)).await;
                assert_eq!(
                    answered.status, 404,
                    "case {case:?}: expected 404, got {answered:?}"
                );
                assert_eq!(
                    answered.error_code(),
                    "ResourceNotFoundException",
                    "case {case:?}: expected a ResourceNotFoundException, got {answered:?}"
                );
                assert_eq!(
                    answered.text("message"),
                    format!("CredentialProviderPool [{pool_id}] not found"),
                    "case {case:?}: the refusal must name the pool id, got {answered:?}"
                );
            }
        }
    }

    // Every operation that addresses a provider, asked for a provider that is not
    // there — with BOTH identifiers it carries spelled each way, because each slot of
    // the sentence names the resource its identifier resolves to.
    let provider_routes = [
        "/GetCredentialProvider",
        "/UpdateCredentialProvider",
        "/DeleteCredentialProvider",
    ];
    let missing_providers = [
        ("a provider nothing minted", unminted_provider.clone()),
        ("a provider whose delete finished", gone_provider.clone()),
    ];

    for (why, provider_id) in &missing_providers {
        for (pool_spelling, pool_identifier) in [
            ("its id", live_pool.clone()),
            ("its ARN", pool_arn(&live_pool)),
        ] {
            for (spelling, identifier) in [
                ("its id", provider_id.clone()),
                ("its ARN", provider_arn(&live_pool, provider_id)),
            ] {
                for route in &provider_routes {
                    let case = format!(
                        "{route} asked for {why} by {spelling} in a pool named by {pool_spelling}"
                    );
                    let mut body = json!({
                        "credentialProviderPoolIdentifier": pool_identifier,
                        "credentialProviderIdentifier": identifier,
                    });
                    if *route == "/UpdateCredentialProvider" {
                        body["name"] = json!("renamed");
                    }
                    let answered = broker.post(route, &body).await;
                    assert_eq!(
                        answered.status, 404,
                        "case {case:?}: expected 404, got {answered:?}"
                    );
                    assert_eq!(
                        answered.error_code(),
                        "ResourceNotFoundException",
                        "case {case:?}: expected a ResourceNotFoundException, got {answered:?}"
                    );
                    assert_eq!(
                        answered.text("message"),
                        format!(
                            "CredentialProvider [{provider_id}] not found in pool [{live_pool}]"
                        ),
                        "case {case:?}: the refusal must name the provider id and its pool id, \
                         got {answered:?}"
                    );
                }
            }
        }
    }
}

/// RULE: a resource this service cannot find is reported by its message alone — the
/// optional `resourceId` and `resourceType` members of `ResourceNotFoundException`,
/// which the model reports only "when present", are left out of the body, so a client
/// that branches on their presence never concludes the failure was attributed to one
/// resource.
///
/// The rows differ along what the rule generalises over: which resource is missing (a
/// pool, a provider, a tagged resource), why it is missing (never minted, deleted),
/// which operation addressed it, and which spelling of the identifier the request
/// carried.
#[tokio::test]
async fn a_not_found_refusal_attributes_the_failure_to_no_resource_descriptor() {
    let broker = Broker::new();
    let live_pool = broker.ready_pool("descriptor-live-pool").await;
    let gone_provider = broker
        .ready_provider(&live_pool, "descriptor-gone-provider", "sk-live-3")
        .await;
    let provider_deleted = broker
        .post(
            "/DeleteCredentialProvider",
            &json!({
                "credentialProviderPoolIdentifier": live_pool,
                "credentialProviderIdentifier": gone_provider,
            }),
        )
        .await;
    assert_eq!(
        provider_deleted.status, 202,
        "the fixture provider delete must be accepted, got {provider_deleted:?}"
    );
    let gone_pool = broker.ready_pool("descriptor-gone-pool").await;
    let pool_deleted = broker
        .post(
            "/DeleteCredentialProviderPool",
            &json!({"credentialProviderPoolIdentifier": gone_pool}),
        )
        .await;
    assert_eq!(
        pool_deleted.status, 202,
        "the fixture pool delete must be accepted, got {pool_deleted:?}"
    );
    broker.settle_now();

    // Ids of the form this service mints that it never minted.
    let unminted_pool = "cpp0000000000098".to_string();
    let unminted_provider = "cpr0000000000098".to_string();

    // One row per request that reports a resource it cannot find: the pool-addressing
    // operations, the provider-addressing ones, and the tagging operations, which
    // address whatever resource an ARN names.
    let mut rows: Vec<(String, &str, Value)> = Vec::new();
    for (why, pool_id) in [
        ("a pool nothing minted", unminted_pool.clone()),
        ("a pool whose delete finished", gone_pool.clone()),
    ] {
        for (spelling, identifier) in [("its id", pool_id.clone()), ("its ARN", pool_arn(&pool_id))]
        {
            rows.push((
                format!("GetCredentialProviderPool for {why} by {spelling}"),
                "/GetCredentialProviderPool",
                json!({"credentialProviderPoolIdentifier": identifier}),
            ));
            rows.push((
                format!("UpdateCredentialProviderPool for {why} by {spelling}"),
                "/UpdateCredentialProviderPool",
                json!({"credentialProviderPoolIdentifier": identifier, "name": "renamed"}),
            ));
            rows.push((
                format!("DeleteCredentialProviderPool for {why} by {spelling}"),
                "/DeleteCredentialProviderPool",
                json!({"credentialProviderPoolIdentifier": identifier}),
            ));
            rows.push((
                format!("ListCredentialProviders for {why} by {spelling}"),
                "/ListCredentialProviders",
                json!({"credentialProviderPoolIdentifier": identifier}),
            ));
            rows.push((
                format!("CreateCredentialProvider for {why} by {spelling}"),
                "/CreateCredentialProvider",
                json!({
                    "credentialProviderPoolIdentifier": identifier,
                    "name": "orphan-descriptor",
                    "providerConfigurationInput": api_key_configuration("sk-live-4"),
                }),
            ));
        }
    }
    for (why, provider_id) in [
        ("a provider nothing minted", unminted_provider.clone()),
        ("a provider whose delete finished", gone_provider.clone()),
    ] {
        for (spelling, identifier) in [
            ("its id", provider_id.clone()),
            ("its ARN", provider_arn(&live_pool, &provider_id)),
        ] {
            rows.push((
                format!("GetCredentialProvider for {why} by {spelling}"),
                "/GetCredentialProvider",
                json!({
                    "credentialProviderPoolIdentifier": live_pool,
                    "credentialProviderIdentifier": identifier,
                }),
            ));
            rows.push((
                format!("UpdateCredentialProvider for {why} by {spelling}"),
                "/UpdateCredentialProvider",
                json!({
                    "credentialProviderPoolIdentifier": live_pool,
                    "credentialProviderIdentifier": identifier,
                    "name": "renamed-descriptor",
                }),
            ));
            rows.push((
                format!("DeleteCredentialProvider for {why} by {spelling}"),
                "/DeleteCredentialProvider",
                json!({
                    "credentialProviderPoolIdentifier": live_pool,
                    "credentialProviderIdentifier": identifier,
                }),
            ));
        }
    }
    for (why, resource_arn) in [
        ("a pool nothing minted", pool_arn(&unminted_pool)),
        ("a pool whose delete finished", pool_arn(&gone_pool)),
        (
            "a provider whose delete finished",
            provider_arn(&live_pool, &gone_provider),
        ),
    ] {
        rows.push((
            format!("ListTagsForResource for {why}"),
            "/ListTagsForResource",
            json!({"resourceArn": resource_arn}),
        ));
        rows.push((
            format!("TagResource for {why}"),
            "/TagResource",
            json!({"resourceArn": resource_arn, "tags": {"owner": "descriptor"}}),
        ));
    }

    for (case, route, body) in &rows {
        let answered = broker.post(route, body).await;
        assert_eq!(
            answered.status, 404,
            "case {case:?}: expected 404, got {answered:?}"
        );
        assert_eq!(
            answered.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {answered:?}"
        );
        assert!(
            !answered.text("message").is_empty(),
            "case {case:?}: the refusal must state a message, got {answered:?}"
        );
        assert_eq!(
            answered.at("resourceId"),
            None,
            "case {case:?}: expected no resourceId member, got {:?} in {answered:?}",
            answered.at("resourceId")
        );
        assert_eq!(
            answered.at("resourceType"),
            None,
            "case {case:?}: expected no resourceType member, got {:?} in {answered:?}",
            answered.at("resourceType")
        );
    }
}
