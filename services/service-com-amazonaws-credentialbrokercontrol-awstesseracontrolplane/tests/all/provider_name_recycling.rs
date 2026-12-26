// SPDX-License-Identifier: CC0-1.0

//! Recycling a credential provider's NAME, over the same `MultiServiceRouter` the
//! emulator serves with, with Secrets Manager mounted beside this service because a
//! provider's API key and client secret really live there.
//!
//! The rule under test, over a TABLE of inputs rather than one case: a provider name
//! is unique only among the providers of the pool that CURRENTLY hold one, so an
//! update that changes a name takes effect in the store at once — every later
//! projection of that provider reports the new name, the name it was renamed AWAY from
//! is free for another provider of the same pool, the name it was renamed TO is taken,
//! and the pool's listing reports exactly the providers it holds now.
//!
//! The rows differ along what the rule generalises over: the characters and the length
//! of the two names, the provider's type, and how many times in a row the name moves.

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

    /// The wire error code (`__type`), as a client matches on it.
    fn error_code(&self) -> String {
        self.text("__type")
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The `(credentialProviderId, name, credentialProviderArn)` of every item a
    /// listing reports, in the order it reported them.
    fn items(&self) -> Vec<(String, String, String)> {
        self.at("items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        let field = |name: &str| {
                            item.get(name)
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        };
                        (
                            field("credentialProviderId"),
                            field("name"),
                            field("credentialProviderArn"),
                        )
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

    async fn create_provider(&self, request: &Value) -> Answer {
        self.post("/CreateCredentialProvider", request).await
    }

    async fn update_provider(&self, request: &Value) -> Answer {
        self.post("/UpdateCredentialProvider", request).await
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

    async fn list_providers(&self, pool: &str) -> Answer {
        self.post(
            "/ListCredentialProviders",
            &json!({"credentialProviderPoolIdentifier": pool}),
        )
        .await
    }

    /// A pool named `name`, created and polled to `READY`.
    async fn ready_pool(&self, case: &str, name: &str) -> String {
        let created = self.post("/CreateCredentialProviderPool", &json!({"name": name})).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: the fixture pool {name:?} must be accepted, got {created:?}"
        );
        let pool_id = created.text("credentialProviderPoolId");
        self.poll_ready(case, |store| {
            store
                .pool(&pool_id)
                .map(|pool| pool.status.clone())
                .unwrap_or_default()
        })
        .await;
        pool_id
    }

    /// Look again until `status_of` reports the terminal status, or the generous
    /// [`CLOCK_DEADLINE`] passes. The CONDITION is waited for, never a fixed time.
    async fn poll_ready<F>(&self, case: &str, status_of: F)
    where
        F: Fn(&BrokerState) -> String,
    {
        let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
        loop {
            let status = {
                let state = self.state();
                let mut store = state.lock();
                store.settle_now();
                status_of(&store)
            };
            if status == state::STATUS_READY {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: the resource never reached READY, last read {status:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Look again until the provider `provider_id` of the pool `pool_id` reports
    /// `READY`.
    async fn poll_provider_ready(&self, case: &str, pool_id: &str, provider_id: &str) {
        self.poll_ready(case, |store| {
            store
                .pool(pool_id)
                .and_then(|pool| pool.providers.get(provider_id))
                .map(|provider| provider.status.clone())
                .unwrap_or_default()
        })
        .await;
    }
}

/// The configuration of an `API_KEY` provider whose key the service stores in a secret
/// it owns.
fn api_key_configuration(material: &str) -> Value {
    json!({"apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": material}}})
}

/// The configuration of an `OAUTH` provider — the OTHER provider type, so the rule is
/// exercised on a provider whose configuration is resolved down another path.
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

/// One row of the table: a provider renamed through `names`, whose FIRST name is then
/// re-created in the same pool.
struct Row {
    case: &'static str,
    /// The name the provider is created with, then every name it is renamed to in
    /// turn: at least two, so the name really moves.
    names: Vec<String>,
    provider_type: &'static str,
    configuration: Value,
}

/// RULE: a provider's name is unique only among the providers of its pool that
/// CURRENTLY hold one, so `UpdateCredentialProvider` writes the new name into the
/// store at once: every later read projects it, the name the provider was renamed away
/// from is free for a new provider of the same pool, the name it now holds is refused
/// as taken, and the pool's listing reports exactly the providers it holds now.
///
/// The rows differ along what the rule generalises over: the character classes a
/// `ProviderName` admits and its length up to the declared maximum
/// (`smithy_query(query="shape", shape="ProviderName")`: `^[a-zA-Z0-9_.-]{1,128}$`),
/// the provider's type, and the number of renames the name moves through.
#[tokio::test]
async fn a_renamed_provider_frees_its_old_name_for_a_new_provider() {
    let broker = Broker::new();
    let rows = vec![
        Row {
            case: "a short name renamed once",
            names: vec!["alpha".to_string(), "beta".to_string()],
            provider_type: "API_KEY",
            configuration: api_key_configuration("key-alpha"),
        },
        Row {
            case: "names using every admitted punctuation",
            names: vec!["a.b_c-d".to_string(), "e.f_g-h".to_string()],
            provider_type: "API_KEY",
            configuration: api_key_configuration("key-punctuation"),
        },
        Row {
            case: "names at the declared maximum length",
            names: vec!["n".repeat(128), "m".repeat(128)],
            provider_type: "API_KEY",
            configuration: api_key_configuration("key-longest"),
        },
        Row {
            case: "a name moved through three renames",
            names: vec![
                "first".to_string(),
                "second".to_string(),
                "third".to_string(),
                "fourth".to_string(),
            ],
            provider_type: "API_KEY",
            configuration: api_key_configuration("key-chained"),
        },
        Row {
            case: "an OAuth provider renamed once",
            names: vec!["OAuth.Provider_1".to_string(), "OAuth.Provider_2".to_string()],
            provider_type: "OAUTH",
            configuration: oauth_configuration("client-id"),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        // A pool of its own per row, so one row's names never bear on another's. Its
        // name is a `PoolName`, so it is spelled from the row's number rather than from
        // the case text.
        let pool_id = broker
            .ready_pool(case, &format!("recycling-pool-{index}"))
            .await;
        let first_name = row.names.first().expect("a row renames at least once").clone();
        let last_name = row.names.last().expect("a row renames at least once").clone();

        let created = broker
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": first_name,
                "providerConfigurationInput": row.configuration,
            }))
            .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: the fixture provider must be accepted, got {created:?}"
        );
        let held_id = created.text("credentialProviderId");
        let held_arn = created.text("credentialProviderArn");
        broker.poll_provider_ready(case, &pool_id, &held_id).await;

        // Every rename in turn lands in the store: the read after it projects the name
        // the update supplied, not the one the provider was created with.
        for new_name in row.names.iter().skip(1) {
            let renamed = broker
                .update_provider(&json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "credentialProviderIdentifier": held_id,
                    "name": new_name,
                }))
                .await;
            assert_eq!(
                renamed.status, 202,
                "case {case:?}: the rename to {new_name:?} must be accepted, got {renamed:?}"
            );
            assert_eq!(
                renamed.text("name"),
                *new_name,
                "case {case:?}: the update must answer the new name, got {renamed:?}"
            );
            broker.poll_provider_ready(case, &pool_id, &held_id).await;
            let read = broker.get_provider(&pool_id, &held_id).await;
            assert_eq!(
                read.text("name"),
                *new_name,
                "case {case:?}: the read must project the name the rename supplied, got {read:?}"
            );
        }

        // The name the provider was renamed AWAY from is held by nobody, so a create
        // using it is accepted and mints a provider of its own.
        let recreated = broker
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": first_name,
                "providerConfigurationInput": api_key_configuration("key-recreated"),
            }))
            .await;
        assert_eq!(
            recreated.status, 202,
            "case {case:?}: the freed name {first_name:?} must be creatable again, got \
             {recreated:?}"
        );
        let new_id = recreated.text("credentialProviderId");
        let new_arn = recreated.text("credentialProviderArn");
        assert_ne!(
            new_id, held_id,
            "case {case:?}: the re-create must mint a provider of its own, got {recreated:?}"
        );
        assert_ne!(
            new_arn, held_arn,
            "case {case:?}: the re-create must mint an ARN of its own, got {recreated:?}"
        );
        assert_eq!(
            recreated.text("credentialProviderPoolId"),
            pool_id,
            "case {case:?}: the new provider belongs to the pool it was created in, got \
             {recreated:?}"
        );
        assert_eq!(
            recreated.text("providerType"),
            "API_KEY",
            "case {case:?}: the configuration member fixes the new provider's type, got \
             {recreated:?}"
        );
        assert_eq!(
            recreated.text("status"),
            state::STATUS_CREATING,
            "case {case:?}: the create must answer its transitional status, got {recreated:?}"
        );
        // ROUND TRIP: the minted provider is read back through the implemented read,
        // under the name the create claimed.
        broker.poll_provider_ready(case, &pool_id, &new_id).await;
        let read_back = broker.get_provider(&pool_id, &new_id).await;
        assert_eq!(
            read_back.status, 200,
            "case {case:?}: the new provider must be readable, got {read_back:?}"
        );
        assert_eq!(
            read_back.text("name"),
            first_name,
            "case {case:?}: the new provider must read back under the freed name, got \
             {read_back:?}"
        );
        assert_eq!(
            read_back.text("credentialProviderArn"),
            new_arn,
            "case {case:?}: the read must report the ARN the create minted, got {read_back:?}"
        );

        // The name the rename CLAIMED is taken while the renamed provider holds it, and
        // the conflict is attributed to that name rather than to a resource descriptor.
        let clash = broker
            .create_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": last_name,
                "providerConfigurationInput": api_key_configuration("key-clash"),
            }))
            .await;
        assert_eq!(
            clash.status, 409,
            "case {case:?}: the claimed name {last_name:?} must be refused, got {clash:?}"
        );
        assert_eq!(
            clash.error_code(),
            "ConflictException",
            "case {case:?}: expected a ConflictException, got {clash:?}"
        );
        assert_eq!(
            clash.text("reason"),
            "RESOURCE_ALREADY_EXISTS",
            "case {case:?}: expected the already-exists reason, got {clash:?}"
        );
        assert_eq!(
            clash.text("message"),
            format!("Credential provider [{last_name}] in pool [{pool_id}] already exists"),
            "case {case:?}: the refusal must name the name and its pool, got {clash:?}"
        );
        assert_eq!(
            clash.at("resourceId"),
            None,
            "case {case:?}: an already-exists conflict is attributed to the name, not to a \
             resource descriptor, got {clash:?}"
        );
        assert_eq!(
            clash.at("resourceType"),
            None,
            "case {case:?}: an already-exists conflict is attributed to the name, not to a \
             resource descriptor, got {clash:?}"
        );

        // The listing reports the set the pool holds NOW: the renamed provider under
        // its current name, and the provider the re-create added, each with the ARN its
        // own create reported.
        let listed = broker.list_providers(&pool_id).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: the listing must be served, got {listed:?}"
        );
        let mut reported = listed.items();
        reported.sort();
        let mut expected = vec![
            (held_id.clone(), last_name.clone(), held_arn.clone()),
            (new_id.clone(), first_name.clone(), new_arn.clone()),
        ];
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: the listing must report exactly the providers the pool holds now, \
             got {listed:?}"
        );
        // Nothing of the pre-rename state survives in the listing: no item still
        // carries the name the provider was renamed away from twice over.
        assert_eq!(
            listed
                .items()
                .iter()
                .filter(|(_, name, _)| *name == first_name)
                .count(),
            1,
            "case {case:?}: exactly one provider holds the recycled name, got {listed:?}"
        );
        assert_eq!(
            row.provider_type,
            broker
                .get_provider(&pool_id, &held_id)
                .await
                .text("providerType"),
            "case {case:?}: the renamed provider keeps the type it was created with"
        );
    }
}
