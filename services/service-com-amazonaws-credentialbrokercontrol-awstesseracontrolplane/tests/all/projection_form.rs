// SPDX-License-Identifier: CC0-1.0

//! How this service PROJECTS a pool and a provider into a successful response, over
//! the same `MultiServiceRouter` the emulator serves with and with Secrets Manager
//! mounted beside it, because a provider's secret material really lives there.
//!
//! Four rules about what a 2xx body carries, each over a TABLE of inputs rather than
//! one case:
//!
//! * a pool ALWAYS has an encryption configuration — the one its create named, or the
//!   service-managed variant where it named none ("Omit to encrypt with a
//!   service-owned key") — and every projection of the pool reports the resolved
//!   union, for the whole life of the pool;
//! * a provider inherits that configuration unless it overrides it, and says which of
//!   the two it is, and it keeps following the pool it inherits from, so a change to
//!   the pool's configuration is what an inheriting provider reports from then on
//!   while a provider holding a key of its own is unaffected;
//! * every lifecycle timestamp this service reports is minted at whole-second
//!   granularity, so an epoch-seconds member carries no sub-second tail, on every
//!   create, read, listing and update;
//! * a resource that carries no tags has NO `tags` member — an absent map, not an
//!   empty one;
//! * the Secrets Manager secret this service manages for a provider is named in the
//!   namespace reserved for this service's own secrets, under the pool holding the
//!   provider, by what the secret holds and the provider's name — a name derived from
//!   the RESOURCE alone, so the only token after it is the one Secrets Manager appends
//!   itself — and a secret Secrets Manager really holds and really reports as owned by
//!   this service.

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

    /// The member at the `/`-separated path `path`, if the body carries it. A numeric
    /// segment indexes an array, so a path can reach into a list.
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

    /// A pool created from `request` and settled to `READY`, with the create's answer.
    async fn ready_pool(&self, request: &Value) -> Answer {
        let created = self.post("/CreateCredentialProviderPool", request).await;
        assert_eq!(
            created.status, 202,
            "the fixture pool must be accepted, got {created:?}"
        );
        self.settle_now();
        created
    }

    /// A provider created in `pool_id` from `configuration` and settled to `READY`,
    /// with the create's answer.
    async fn ready_provider(&self, request: &Value) -> Answer {
        let created = self.post("/CreateCredentialProvider", request).await;
        assert_eq!(
            created.status, 202,
            "the fixture provider must be accepted, got {created:?}"
        );
        self.settle_now();
        created
    }
}

/// The configuration of an `API_KEY` provider whose key the service stores in a secret
/// it owns.
fn api_key_configuration(material: &str) -> Value {
    json!({"apiKeyConfiguration": {"apiKeySecretInput": {"apiKey": material}}})
}

/// The configuration of an `OAUTH` provider whose client secret the service stores in
/// a secret it owns.
fn oauth_configuration(client_secret: &str) -> Value {
    json!({
        "oauthConfiguration": {
            "allowedGrantTypes": ["CLIENT_CREDENTIALS"],
            "vendorConfigurationInput": {
                "githubConfiguration": {
                    "clientAuthenticationConfiguration": {
                        "clientId": "client-0001",
                        "clientSecret": {"clientSecret": client_secret},
                    }
                }
            },
        }
    })
}

/// RULE: a pool always HAS an encryption configuration, and every projection of the
/// pool reports the resolved union.
///
/// The rows differ along what the create named: nothing at all, the service-managed
/// variant, and a customer-managed key.
#[tokio::test]
async fn every_pool_projection_reports_the_resolved_encryption_configuration() {
    let broker = Broker::new();
    let key = format!(
        "arn:aws:kms:{REGION}:{}:key/0123abcd-4567-89ef-0123-456789abcdef",
        ::engine::emulator_account_id()
    );
    let cases: Vec<(&str, Value, Value)> = vec![
        (
            "a create that named no configuration",
            json!({"name": "pool-default"}),
            json!({"serviceManaged": {}}),
        ),
        (
            "a create that named the service-managed variant",
            json!({
                "name": "pool-service-managed",
                "encryptionConfiguration": {"serviceManaged": {}},
            }),
            json!({"serviceManaged": {}}),
        ),
        (
            "a create that named a customer-managed key",
            json!({
                "name": "pool-customer-managed",
                "encryptionConfiguration": {"customerManaged": {"kmsKeyIdentifier": key.clone()}},
            }),
            json!({"customerManaged": {"kmsKeyIdentifier": key.clone()}}),
        ),
    ];

    for (case, request, expected) in cases {
        let created = broker.ready_pool(&request).await;
        assert_eq!(
            created.at("encryptionConfiguration"),
            Some(&expected),
            "case {case:?}: the create must report the resolved configuration, got {created:?}"
        );
        let pool_id = created.text("credentialProviderPoolId");

        let read = broker
            .post(
                "/GetCredentialProviderPool",
                &json!({"credentialProviderPoolIdentifier": pool_id}),
            )
            .await;
        assert_eq!(
            read.at("encryptionConfiguration"),
            Some(&expected),
            "case {case:?}: the read must report the resolved configuration, got {read:?}"
        );

        // A partial update leaves the setting alone and reports it too, so a client
        // that reads the pool back after an update still sees which key it is on.
        let renamed = broker
            .post(
                "/UpdateCredentialProviderPool",
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "name": format!("{}-renamed", read.text("name")),
                }),
            )
            .await;
        assert_eq!(
            renamed.at("encryptionConfiguration"),
            Some(&expected),
            "case {case:?}: the update must report the resolved configuration, got {renamed:?}"
        );
        broker.settle_now();

        // The provider of such a pool inherits it, and says so.
        let provider = broker
            .ready_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": "inheriting-provider",
                "providerConfigurationInput": oauth_configuration("gh-secret"),
            }))
            .await;
        assert_eq!(
            provider.at("providerConfiguration/oauthConfiguration/encryptionConfiguration"),
            Some(&expected),
            "case {case:?}: a provider inherits the pool's configuration, got {provider:?}"
        );
        assert_eq!(
            provider.deep("providerConfiguration/oauthConfiguration/encryptionSource"),
            "INHERITED",
            "case {case:?}: and reports that it came from the pool, got {provider:?}"
        );
    }
}

/// The configuration of an `OAUTH` provider that overrides its pool with a customer
/// managed key of its own.
fn oauth_configuration_with_own_key(client_secret: &str, key: &str) -> Value {
    let mut configuration = oauth_configuration(client_secret);
    configuration["oauthConfiguration"]["providerEncryptionConfiguration"] =
        json!({"customerManaged": {"kmsKeyIdentifier": key}});
    configuration
}

/// The read of the provider `identifier` of the pool `pool_id`.
async fn provider_read(broker: &Broker, pool_id: &str, identifier: &str) -> Answer {
    broker
        .post(
            "/GetCredentialProvider",
            &json!({
                "credentialProviderPoolIdentifier": pool_id,
                "credentialProviderIdentifier": identifier,
            }),
        )
        .await
}

/// RULE: a pool's encryption configuration governs every provider in the pool that
/// does not override it, for the whole life of the provider — a later change to the
/// pool's configuration is what those providers report from then on, and a provider
/// holding a key of its own is unaffected by it.
///
/// The rows are the configurations an update moves the pool to: a customer managed
/// key, a different customer managed key, and back to the service-managed variant.
#[tokio::test]
async fn a_pools_encryption_governs_every_provider_that_does_not_override_it() {
    let broker = Broker::new();
    let account = ::engine::emulator_account_id();
    let key = |tail: char| {
        format!("arn:aws:kms:{REGION}:{account}:key/0123abcd-4567-89ef-0123-456789abcde{tail}")
    };
    let own_key = key('0');

    let pool = broker.ready_pool(&json!({"name": "governed-pool"})).await;
    let pool_id = pool.text("credentialProviderPoolId");
    let inheriting = broker
        .ready_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "name": "inherits-the-pool",
            "providerConfigurationInput": oauth_configuration("gh-inherits"),
        }))
        .await;
    let inheriting_id = inheriting.text("credentialProviderId");
    let overriding_id = broker
        .ready_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "name": "holds-its-own-key",
            "providerConfigurationInput": oauth_configuration_with_own_key("gh-own", &own_key),
        }))
        .await
        .text("credentialProviderId");

    // Where the pool named no configuration it is on the service-managed variant, and
    // that is what the provider inheriting it reports before anything is updated.
    let before = provider_read(&broker, &pool_id, &inheriting_id).await;
    assert_eq!(
        before.at("providerConfiguration/oauthConfiguration/encryptionConfiguration"),
        Some(&json!({"serviceManaged": {}})),
        "an inheriting provider starts on the configuration the pool resolved, got {before:?}"
    );
    // Nothing about the PROVIDER is updated by a pool update, so its own lifecycle
    // timestamps must not move with one.
    let unchanged_lifecycle = (
        before.at("createdAt").cloned(),
        before.at("updatedAt").cloned(),
    );

    let rows: Vec<(&str, Value)> = vec![
        (
            "a move to a customer managed key",
            json!({"customerManaged": {"kmsKeyIdentifier": key('1')}}),
        ),
        (
            "a move to a different customer managed key",
            json!({"customerManaged": {"kmsKeyIdentifier": key('2')}}),
        ),
        (
            "a move back to the service-managed variant",
            json!({"serviceManaged": {}}),
        ),
    ];

    for (case, configuration) in rows {
        let updated = broker
            .post(
                "/UpdateCredentialProviderPool",
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "encryptionConfiguration": configuration,
                }),
            )
            .await;
        assert_eq!(
            updated.status, 202,
            "case {case:?}: the pool update must be accepted, got {updated:?}"
        );
        broker.settle_now();

        let pool = broker
            .post(
                "/GetCredentialProviderPool",
                &json!({"credentialProviderPoolIdentifier": pool_id}),
            )
            .await;
        assert_eq!(
            pool.at("encryptionConfiguration"),
            Some(&configuration),
            "case {case:?}: the pool must hold what the update named, got {pool:?}"
        );

        let inheriting = provider_read(&broker, &pool_id, &inheriting_id).await;
        assert_eq!(
            inheriting.at("providerConfiguration/oauthConfiguration/encryptionConfiguration"),
            Some(&configuration),
            "case {case:?}: a provider that inherits the pool must report the pool's current \
             configuration, got {inheriting:?}"
        );
        assert_eq!(
            inheriting.deep("providerConfiguration/oauthConfiguration/encryptionSource"),
            "INHERITED",
            "case {case:?}: and must still report that it comes from the pool, got \
             {inheriting:?}"
        );
        assert_eq!(
            (
                inheriting.at("createdAt").cloned(),
                inheriting.at("updatedAt").cloned()
            ),
            unchanged_lifecycle,
            "case {case:?}: a pool update must not move the provider's own lifecycle \
             timestamps, got {inheriting:?}"
        );

        let overriding = provider_read(&broker, &pool_id, &overriding_id).await;
        assert_eq!(
            overriding.deep(
                "providerConfiguration/oauthConfiguration/encryptionConfiguration/customerManaged/kmsKeyIdentifier"
            ),
            own_key,
            "case {case:?}: a provider holding a key of its own must be unaffected, got \
             {overriding:?}"
        );
        assert_eq!(
            overriding.deep("providerConfiguration/oauthConfiguration/encryptionSource"),
            "PROVIDER_OVERRIDE",
            "case {case:?}: and must still report the override, got {overriding:?}"
        );
    }
}

/// Every `createdAt`/`updatedAt` anywhere in `body`, with the path it sits at.
fn lifecycle_timestamps(body: &Value) -> Vec<(String, Value)> {
    fn walk(path: &str, value: &Value, found: &mut Vec<(String, Value)>) {
        match value {
            Value::Object(members) => {
                for (name, member) in members {
                    let here = format!("{path}/{name}");
                    if name == "createdAt" || name == "updatedAt" {
                        found.push((here.clone(), member.clone()));
                    }
                    walk(&here, member, found);
                }
            }
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    walk(&format!("{path}/{index}"), item, &mut *found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk("", body, &mut found);
    found
}

/// RULE: a lifecycle timestamp is minted at whole-second granularity, so the
/// epoch-seconds value a response carries has no sub-second tail.
///
/// The rows are the projections that report one: the pool create, read, listing and
/// update, and the provider create, read, listing and update — every envelope with a
/// `createdAt`/`updatedAt` member, each asserted wherever it sits in the body.
#[tokio::test]
async fn every_reported_lifecycle_timestamp_is_a_whole_number_of_seconds() {
    let broker = Broker::new();
    let pool = broker.ready_pool(&json!({"name": "timestamp-pool"})).await;
    let pool_id = pool.text("credentialProviderPoolId");
    let provider = broker
        .ready_provider(&json!({
            "credentialProviderPoolIdentifier": pool_id,
            "name": "timestamp-provider",
            "providerConfigurationInput": api_key_configuration("sk-live-0001"),
        }))
        .await;
    let provider_id = provider.text("credentialProviderId");

    let mut rows: Vec<(&str, Answer)> = vec![
        ("the pool create", pool),
        ("the provider create", provider),
    ];
    rows.push((
        "the pool read",
        broker
            .post(
                "/GetCredentialProviderPool",
                &json!({"credentialProviderPoolIdentifier": pool_id}),
            )
            .await,
    ));
    rows.push((
        "the pool listing",
        broker.post("/ListCredentialProviderPools", &json!({})).await,
    ));
    rows.push((
        "the pool update",
        broker
            .post(
                "/UpdateCredentialProviderPool",
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "name": "timestamp-pool-renamed",
                }),
            )
            .await,
    ));
    broker.settle_now();
    rows.push((
        "the provider read",
        broker
            .post(
                "/GetCredentialProvider",
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "credentialProviderIdentifier": provider_id,
                }),
            )
            .await,
    ));
    rows.push((
        "the provider listing",
        broker
            .post(
                "/ListCredentialProviders",
                &json!({"credentialProviderPoolIdentifier": pool_id}),
            )
            .await,
    ));
    rows.push((
        "the provider update",
        broker
            .post(
                "/UpdateCredentialProvider",
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "credentialProviderIdentifier": provider_id,
                    "name": "timestamp-provider-renamed",
                }),
            )
            .await,
    ));

    for (case, answer) in rows {
        assert!(
            answer.status == 200 || answer.status == 202,
            "case {case:?}: the call must be served, got {answer:?}"
        );
        let reported = lifecycle_timestamps(&answer.body);
        assert!(
            !reported.is_empty(),
            "case {case:?}: the envelope must report when the resource was created and \
             updated, got {answer:?}"
        );
        for (path, value) in reported {
            let seconds = value.as_f64().unwrap_or(f64::NAN);
            assert!(
                seconds.is_finite() && seconds.fract() == 0.0,
                "case {case:?}: {path} must be an epoch-seconds value with no sub-second \
                 tail, got {value:?}"
            );
        }
    }
}

/// RULE: a provider reports tags only where it HAS them — a provider carrying none has
/// no `tags` member at all, which is not the same value as an empty map.
///
/// The rows differ along what the create carried: no member, an empty map, one tag and
/// several.
#[tokio::test]
async fn a_provider_create_reports_tags_only_where_the_provider_has_them() {
    let broker = Broker::new();
    let pool_id = broker
        .ready_pool(&json!({"name": "tag-projection-pool"}))
        .await
        .text("credentialProviderPoolId");

    let cases: Vec<(&str, Option<Value>)> = vec![
        ("no tags member at all", None),
        ("an empty map", Some(json!({}))),
        ("one tag", Some(json!({"team": "identity"}))),
        (
            "several tags",
            Some(json!({"team": "identity", "env": "test", "owner": "broker"})),
        ),
    ];

    for (index, (case, tags)) in cases.iter().enumerate() {
        let mut request = json!({
            "credentialProviderPoolIdentifier": pool_id,
            "name": format!("tagged-provider-{index}"),
            "providerConfigurationInput": api_key_configuration("sk-live-0002"),
        });
        if let Some(tags) = tags {
            request["tags"] = tags.clone();
        }
        let created = broker.ready_provider(&request).await;

        let held = tags
            .clone()
            .filter(|tags| tags.as_object().is_some_and(|tags| !tags.is_empty()));
        assert_eq!(
            created.at("tags"),
            held.as_ref(),
            "case {case:?}: the create must report the tags it stored and no member at all \
             where it stored none, got {created:?}"
        );

        // What it reported is what the tagging plane holds for the provider.
        let listed = broker
            .post(
                "/ListTagsForResource",
                &json!({"resourceArn": created.text("credentialProviderArn")}),
            )
            .await;
        assert_eq!(
            listed.at("tags"),
            Some(&held.unwrap_or_else(|| json!({}))),
            "case {case:?}: the tag listing must hold exactly those tags, got {listed:?}"
        );
    }
}

/// The part of a Secrets Manager ARN after `:secret:` — the secret's name, with the
/// six characters Secrets Manager appends to it.
fn secret_name_in(arn: &str) -> &str {
    arn.split_once(":secret:")
        .map(|(_, name)| name)
        .unwrap_or_default()
}

/// Whether `tail` is the ONE token Secrets Manager itself appends to the name of a
/// secret it creates: a single dash-separated group of six alphanumeric characters,
/// and nothing else. A second dash in it would be a token the caller of `CreateSecret`
/// put there.
fn is_secrets_manager_suffix(tail: &str) -> bool {
    tail.len() == 6 && tail.chars().all(|c| c.is_ascii_alphanumeric())
}

/// RULE: the secret this service manages for a provider is named from the RESOURCE
/// alone — `<service>!<pool id>/<what it holds>/<the provider's name>` in the namespace
/// reserved for this service's own secrets — so the only token appended after it is the
/// single six-character suffix Secrets Manager mints per secret, and the ARN reported
/// is the ARN of a secret Secrets Manager really holds and reports as this service's.
///
/// The rows differ along what the secret holds (an API key, an OAuth client secret)
/// and along the characters a `ProviderName` admits
/// (`smithy_query(query="shape", shape="ProviderName")`: `^[a-zA-Z0-9_.-]{1,128}$`),
/// including the longest name it admits and a name that itself ends in a
/// dash-separated hexadecimal group, which no reading of the name may mistake for a
/// token the service appended.
#[tokio::test]
async fn a_managed_secret_is_named_in_the_namespace_reserved_for_this_service() {
    let broker = Broker::new();
    let pool_id = broker
        .ready_pool(&json!({"name": "secret-naming-pool"}))
        .await
        .text("credentialProviderPoolId");

    struct Row {
        case: &'static str,
        name: String,
        configuration: Value,
        /// What the secret holds, which is the segment between the pool and the name.
        purpose: &'static str,
        /// Where the stored configuration reports the secret's ARN.
        arn_at: &'static str,
        /// The JSON document the secret holds the material in.
        value: Value,
        /// A later update of the same material, and the document the secret then holds:
        /// the name is a function of the resource, so the update writes the SAME secret.
        update: Value,
        updated_value: Value,
    }

    let rows = vec![
        Row {
            case: "an API key the service stores",
            name: "api.key_provider-1".to_string(),
            configuration: api_key_configuration("sk-live-0003"),
            purpose: "apikey",
            arn_at: "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretArn",
            value: json!({"apiKey": "sk-live-0003"}),
            update: api_key_configuration("sk-live-0003-rotated"),
            updated_value: json!({"apiKey": "sk-live-0003-rotated"}),
        },
        Row {
            case: "the longest provider name the model admits",
            name: "n".repeat(128),
            configuration: api_key_configuration("sk-live-0004"),
            purpose: "apikey",
            arn_at: "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretArn",
            value: json!({"apiKey": "sk-live-0004"}),
            update: api_key_configuration("sk-live-0004-rotated"),
            updated_value: json!({"apiKey": "sk-live-0004-rotated"}),
        },
        Row {
            case: "a provider name that itself ends in a dash and hexadecimal group",
            name: "probe-apikey-d7217570".to_string(),
            configuration: api_key_configuration("sk-live-0005"),
            purpose: "apikey",
            arn_at: "providerConfiguration/apiKeyConfiguration/apiKeySecretOutput/apiKeySecretArn",
            value: json!({"apiKey": "sk-live-0005"}),
            update: api_key_configuration("sk-live-0005-rotated"),
            updated_value: json!({"apiKey": "sk-live-0005-rotated"}),
        },
        Row {
            case: "an OAuth client secret the service stores",
            name: "OAuth_Provider.2".to_string(),
            configuration: oauth_configuration("gh-secret-0001"),
            purpose: "clientsecret",
            arn_at: "providerConfiguration/oauthConfiguration/vendorConfigurationOutput/\
                     githubConfiguration/clientAuthenticationConfiguration/clientSecretArn",
            value: json!({"clientSecret": "gh-secret-0001"}),
            update: oauth_configuration("gh-secret-0002"),
            updated_value: json!({"clientSecret": "gh-secret-0002"}),
        },
    ];

    for row in rows {
        let created = broker
            .ready_provider(&json!({
                "credentialProviderPoolIdentifier": pool_id,
                "name": row.name,
                "providerConfigurationInput": row.configuration,
            }))
            .await;
        let arn = created.deep(row.arn_at);
        assert!(
            !arn.is_empty(),
            "case {:?}: the create must report the ARN of the secret holding the material, \
             got {created:?}",
            row.case
        );

        let name = secret_name_in(&arn);
        let expected_prefix = format!(
            "credentialbroker!{pool_id}/{purpose}/{provider}-",
            purpose = row.purpose,
            provider = row.name
        );
        let tail = name.strip_prefix(&expected_prefix);
        assert!(
            tail.is_some_and(is_secrets_manager_suffix),
            "case {:?}: expected a secret named {expected_prefix:?} followed by Secrets \
             Manager's own six-character suffix and nothing else, got {name:?}",
            row.case
        );

        // The ARN is the ARN of a secret Secrets Manager really holds, holding the
        // material the create was given, and reported as owned by THIS service.
        let held = broker
            .secrets("GetSecretValue", &json!({"SecretId": arn}))
            .await;
        assert_eq!(
            held.status, 200,
            "case {:?}: the secret the provider names must be one Secrets Manager holds, got \
             {held:?}",
            row.case
        );
        assert_eq!(
            held.text("SecretString"),
            row.value.to_string(),
            "case {:?}: the secret must hold the material the create was given, got {held:?}",
            row.case
        );
        let described = broker
            .secrets("DescribeSecret", &json!({"SecretId": arn}))
            .await;
        assert_eq!(
            described.text("OwningService"),
            "credentialbroker",
            "case {:?}: a secret this service created for a provider is one it owns, got \
             {described:?}",
            row.case
        );

        // The read of the provider reports the same secret, so nothing re-mints the
        // name on the way out.
        let read = broker
            .post(
                "/GetCredentialProvider",
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "credentialProviderIdentifier": created.text("credentialProviderId"),
                }),
            )
            .await;
        assert_eq!(
            read.deep(row.arn_at),
            arn,
            "case {:?}: the read must report the same secret the create stored, got {read:?}",
            row.case
        );

        // The name is a function of the resource, so replacing the material writes the
        // SAME secret rather than a second one standing beside it.
        let updated = broker
            .post(
                "/UpdateCredentialProvider",
                &json!({
                    "credentialProviderPoolIdentifier": pool_id,
                    "credentialProviderIdentifier": created.text("credentialProviderId"),
                    "providerConfigurationInput": row.update,
                }),
            )
            .await;
        assert_eq!(
            updated.status, 202,
            "case {:?}: replacing the provider's material must be accepted, got {updated:?}",
            row.case
        );
        broker.settle_now();
        assert_eq!(
            updated.deep(row.arn_at),
            arn,
            "case {:?}: the update must report the secret the create named, got {updated:?}",
            row.case
        );
        let rotated = broker
            .secrets("GetSecretValue", &json!({"SecretId": arn}))
            .await;
        assert_eq!(
            rotated.text("SecretString"),
            row.updated_value.to_string(),
            "case {:?}: the secret the provider names must hold the replaced material, got \
             {rotated:?}",
            row.case
        );
    }
}
