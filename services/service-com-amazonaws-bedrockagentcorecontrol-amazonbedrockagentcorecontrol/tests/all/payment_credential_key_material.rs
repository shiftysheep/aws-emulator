// SPDX-License-Identifier: CC0-1.0

//! WHICH payment vendor secrets the key-format rule reaches, end to end over HTTP.
//!
//! The rule the sibling suite `identity_policy_and_rate_limit_refusals.rs` pins is that a
//! `MANAGED` Coinbase CDP `apiKeySecret` must be a base64-encoded Ed25519 private key. This
//! suite pins its SCOPE, which is the other half of the same rule: the check reaches exactly
//! the secrets whose vendor fixes what kind of key they are, and the key those secrets HOLD,
//! wherever it lives.
//!
//! * the two vendor secrets whose kind the vendor states nothing about (`walletSecret`,
//!   `appSecret`) are opaque to this service — they are bounded by their own `@pattern` and
//!   `@length` alone (`smithy_query(query="shape",shape="CoinbaseCdpConfigurationInput,\
//!   StripePrivyConfigurationInput")`) — and a create carrying a value in them that is not a
//!   key at all is ACCEPTED and reads back;
//! * a value that is not the vendor's key is refused in the members whose vendor DOES fix a
//!   format — the Coinbase CDP `apiKeySecret`, an Ed25519 private key, and the Stripe Privy
//!   `authorizationPrivateKey`, an EC P-256 private key the connector signs with;
//! * an `EXTERNAL` secret hands over no key in the request, but the create READS the key out
//!   of the referenced secret under the `jsonKey` the reference names, so the same value is
//!   refused there too — a provider whose credential cannot authenticate is refused at the
//!   create rather than created and found unusable later.
//!
//! The rows differ along the vendor, the member the not-a-key value sits in, and who
//! manages the secret.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the rows sign for.
const REGION: &str = "us-east-1";

/// A Coinbase CDP `apiKeySecret` in the key format that vendor issues one in: the base64 of
/// an Ed25519 private key (the 32-byte seed followed by the public key it derives), for the
/// rows whose point is elsewhere.
///
/// `pub(crate)` for the sibling suites that create a Coinbase provider as a FIXTURE: every
/// `tests/all/<name>.rs` is a module of the one test binary `automod` declares them in.
pub(crate) const CDP_API_KEY_SECRET: &str =
    "YWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjZA==";

/// A Stripe Privy `authorizationPrivateKey` in the key format that vendor issues one in: the
/// base64 of an EC P-256 private key in its PKCS#8 encoding (RFC 5958 `PrivateKeyInfo`), which
/// is the key the AgentCore data plane signs a Privy request with.
///
/// `pub(crate)` for the same reason, every suite below needing a Privy provider to exist.
pub(crate) const PRIVY_AUTHORIZATION_PRIVATE_KEY: &str = concat!(
    "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgKioqKioqKioqKioq",
    "KioqKioqKioqKioqKioqKioqKiqhRANCAAQMkB1CPIMcqF4nxzwmO6Eychu516hM",
    "TwOAsqZ1b9YBMxyIcCNN7IeFBMF0FE+ksUtmplFpFgbYFz5VvTfjgVae",
);

/// That same key behind the vendor's own name for it, which the member's pattern admits in
/// front of the key material: `^(wallet-auth:)?[a-zA-Z0-9+/=\-_\s]*$`
/// (`smithy_query(query="shape", shape="StripePrivyConfigurationInput",
/// member="authorizationPrivateKey")`).
pub(crate) static PRIVY_AUTHORIZATION_PRIVATE_KEY_PREFIXED: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| format!("wallet-auth:{PRIVY_AUTHORIZATION_PRIVATE_KEY}"));

/// A value that is not a key in any vendor's format: inside every secret member's own
/// `@pattern` (`^[a-zA-Z0-9+/=\-_\s]*$`) and base64 of nothing — nine characters cannot be
/// a base64 quantum.
const NOT_A_KEY: &str = "not-a-key";

/// The caller's own secret whose named key holds that value.
const NOT_A_KEY_SECRET: &str = "partner/not-a-key";

/// The sentence a member whose vendor fixes a key format is refused with, per member.
const INVALID_API_KEY_SECRET: &str =
    "Invalid apiKeySecret format: Expected base64-encoded Ed25519 private key";
const INVALID_AUTHORIZATION_PRIVATE_KEY: &str =
    "Invalid authorizationPrivateKey format: Expected base64-encoded EC P-256 private key";

/// One answer from the emulator: its status and its parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn of(response: http::Response<Bytes>) -> Self {
        Self {
            status: response.status().as_u16(),
            body: if response.body().is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(response.body()).unwrap_or(Value::Null)
            },
        }
    }

    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator the rows run against: this control plane and Secrets Manager, on one engine,
/// because a managed secret is really stored in that service and a referenced one really
/// read from it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::default();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// POST one `restJson1` operation of this control plane.
    async fn control(&self, uri: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json")
            .header("host", "bedrock-agentcore-control.amazonaws.com")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                     aws4_request, SignedHeaders=host, Signature=abc"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        Answer::of(self.router.dispatch(request).await)
    }

    /// POST one `awsJson1_1` Secrets Manager operation.
    async fn secrets_manager(&self, operation: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://secretsmanager.{REGION}.amazonaws.com/"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("secretsmanager.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/secretsmanager/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=abc"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        Answer::of(self.router.dispatch(request).await)
    }

    async fn create_provider(&self, body: &Value) -> Answer {
        self.control("/identities/CreatePaymentCredentialProvider", body)
            .await
    }

    async fn get_provider(&self, name: &str) -> Answer {
        self.control(
            "/identities/GetPaymentCredentialProvider",
            &json!({"name": name}),
        )
        .await
    }
}

/// One row: the vendor, the configuration it carries, and the vendor the created provider
/// must report.
struct Row {
    case: &'static str,
    name: &'static str,
    vendor: &'static str,
    configuration: Value,
}

/// A value that is not a key, in a secret whose vendor fixes no key format, is stored: the
/// format rule reaches the secrets the vendor states a kind for and no others.
#[tokio::test]
async fn a_secret_whose_vendor_fixes_no_key_format_takes_any_admitted_value() {
    let rows = vec![
        Row {
            case: "the Coinbase CDP wallet secret, which the vendor fixes no kind for",
            name: "opaque-wallet",
            vendor: "CoinbaseCDP",
            configuration: json!({"coinbaseCdpConfiguration": {
                "apiKeyId": "cdp-api-key",
                "apiKeySecret": CDP_API_KEY_SECRET,
                "walletSecret": NOT_A_KEY,
            }}),
        },
        Row {
            case: "the Stripe Privy app secret, which the vendor fixes no kind for",
            name: "opaque-privy",
            vendor: "StripePrivy",
            configuration: json!({"stripePrivyConfiguration": {
                "appId": "privy-app",
                "authorizationId": "privy-authorization",
                "appSecret": NOT_A_KEY,
                // `DefaultStripePrivyAuthorizationPrivateKeyType`'s pattern admits a
                // `wallet-auth:` prefix in front of the key the vendor issues
                // (`smithy_query(query="shape", shape="StripePrivyConfigurationInput")`), and
                // that key is the one the connector signs with.
                "authorizationPrivateKey": format!("wallet-auth:{PRIVY_AUTHORIZATION_PRIVATE_KEY}"),
            }}),
        },
    ];

    for row in rows {
        let emulator = Emulator::new();
        let case = row.case;
        let created = emulator
            .create_provider(&json!({
                "name": row.name,
                "credentialProviderVendor": row.vendor,
                "providerConfigurationInput": row.configuration,
            }))
            .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: an opaque secret takes the value as sent, got {} ({})",
            created.status, created.body
        );
        let read = emulator.get_provider(row.name).await;
        assert_eq!(
            (read.status, read.text("credentialProviderVendor")),
            (200, row.vendor.to_string()),
            "case {case:?}: the provider reads back, got {} ({})",
            read.status,
            read.body
        );
    }
}

/// The SAME not-a-key value is refused in every member whose vendor fixes a key format,
/// whether the request hands it over or the referenced secret holds it: the key the provider
/// will authenticate with is read wherever it lives.
///
/// The rows differ along the vendor and the member whose format is fixed, along who manages
/// the secret the value sits in, and — for a referenced secret — along whether the
/// document carries the named key at all.
#[tokio::test]
async fn the_key_format_rule_reaches_the_key_wherever_it_lives() {
    // (case, provider name, vendor, the configuration, the sentence it is refused with)
    let refused_rows: Vec<(&str, &str, &str, Value, &str)> = vec![
        (
            "a Coinbase API key secret handed over in the request",
            "handed-over-not-a-key",
            "CoinbaseCDP",
            json!({"coinbaseCdpConfiguration": {
                "apiKeyId": "cdp-api-key",
                "apiKeySecret": NOT_A_KEY,
                "walletSecret": "bWFuYWdlZC13YWxsZXQ=",
            }}),
            INVALID_API_KEY_SECRET,
        ),
        (
            "a Privy authorization private key handed over in the request",
            "handed-over-not-a-signing-key",
            "StripePrivy",
            json!({"stripePrivyConfiguration": {
                "appId": "privy-app",
                "authorizationId": "privy-authorization",
                "appSecret": "cHJpdnktYXBwLXNlY3JldA==",
                "authorizationPrivateKey": NOT_A_KEY,
            }}),
            INVALID_AUTHORIZATION_PRIVATE_KEY,
        ),
        (
            "a Coinbase API key secret inside the caller's own secret",
            "referenced-not-a-key",
            "CoinbaseCDP",
            json!({"coinbaseCdpConfiguration": {
                "apiKeyId": "cdp-api-key",
                "apiKeySecret": "",
                "apiKeySecretSource": "EXTERNAL",
                "apiKeySecretConfig": {
                    "secretId": NOT_A_KEY_SECRET,
                    "jsonKey": "theKey",
                },
                "walletSecret": "bWFuYWdlZC13YWxsZXQ=",
            }}),
            INVALID_API_KEY_SECRET,
        ),
        (
            "a Privy authorization private key inside the caller's own secret",
            "referenced-not-a-signing-key",
            "StripePrivy",
            json!({"stripePrivyConfiguration": {
                "appId": "privy-app",
                "authorizationId": "privy-authorization",
                "appSecret": "cHJpdnktYXBwLXNlY3JldA==",
                "authorizationPrivateKeySource": "EXTERNAL",
                "authorizationPrivateKeyConfig": {
                    "secretId": NOT_A_KEY_SECRET,
                    "jsonKey": "theKey",
                },
            }}),
            INVALID_AUTHORIZATION_PRIVATE_KEY,
        ),
    ];

    let emulator = Emulator::new();
    // The caller's own secret the referencing rows point at: its named key holds a value
    // that is no vendor's key.
    let stored = emulator
        .secrets_manager(
            "CreateSecret",
            &json!({
                "Name": NOT_A_KEY_SECRET,
                "SecretString": json!({"theKey": NOT_A_KEY}).to_string(),
                "ClientRequestToken": "11111111-2222-3333-4444-555555555555",
            }),
        )
        .await;
    assert_eq!(
        stored.status, 200,
        "setup: the caller's own secret must be created, got {} ({})",
        stored.status, stored.body
    );

    for (case, name, vendor, configuration, expected) in refused_rows {
        let refused = emulator
            .create_provider(&json!({
                "name": name,
                "credentialProviderVendor": vendor,
                "providerConfigurationInput": configuration,
            }))
            .await;
        assert_eq!(
            (refused.status, refused.text("message")),
            (400, expected.to_string()),
            "case {case:?}: expected the modelled 400 for a value that is not the vendor's \
             key, got {} ({})",
            refused.status,
            refused.body
        );
        assert_eq!(
            emulator.get_provider(name).await.status,
            404,
            "case {case:?}: the refused create left a provider behind"
        );
    }

    // A referenced secret whose document carries the vendor's key under the named key is
    // served, and the provider reads back: the refusals above are about the KEY, not about
    // referencing a secret.
    let secret_name = "partner/cdp-api-key";
    let stored = emulator
        .secrets_manager(
            "CreateSecret",
            &json!({
                "Name": secret_name,
                "SecretString": json!({"apiKeySecret": CDP_API_KEY_SECRET}).to_string(),
                "ClientRequestToken": "22222222-3333-4444-5555-666666666666",
            }),
        )
        .await;
    assert_eq!(
        stored.status, 200,
        "setup: the caller's own secret must be created, got {} ({})",
        stored.status, stored.body
    );

    let created = emulator
        .create_provider(&json!({
            "name": "referenced-key",
            "credentialProviderVendor": "CoinbaseCDP",
            "providerConfigurationInput": {"coinbaseCdpConfiguration": {
                "apiKeyId": "cdp-api-key",
                "apiKeySecret": "",
                "apiKeySecretSource": "EXTERNAL",
                "apiKeySecretConfig": {"secretId": secret_name, "jsonKey": "apiKeySecret"},
                "walletSecret": "bWFuYWdlZC13YWxsZXQ=",
            }},
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "case \"referenced in the caller's own secret\": the secret holds the vendor's key, so \
         the create is served, got {} ({})",
        created.status, created.body
    );
    let read = emulator.get_provider("referenced-key").await;
    assert_eq!(
        (read.status, read.text("credentialProviderVendor")),
        (200, "CoinbaseCDP".to_string()),
        "case \"referenced in the caller's own secret\": the provider reads back, got {} ({})",
        read.status,
        read.body
    );

    // A document that carries NO value under the named key hands this service no key to
    // read, so there is nothing to hold to the format and the create is served: the rule is
    // about the key a document HOLDS, not about whether it holds one.
    let created = emulator
        .create_provider(&json!({
            "name": "referenced-absent-key",
            "credentialProviderVendor": "CoinbaseCDP",
            "providerConfigurationInput": {"coinbaseCdpConfiguration": {
                "apiKeyId": "cdp-api-key",
                "apiKeySecret": "",
                "apiKeySecretSource": "EXTERNAL",
                "apiKeySecretConfig": {"secretId": NOT_A_KEY_SECRET, "jsonKey": "absent"},
                "walletSecret": "bWFuYWdlZC13YWxsZXQ=",
            }},
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "case \"the named key is absent from the referenced document\": the create is served, \
         got {} ({})",
        created.status, created.body
    );
    let read = emulator.get_provider("referenced-absent-key").await;
    assert_eq!(
        (read.status, read.text("credentialProviderVendor")),
        (200, "CoinbaseCDP".to_string()),
        "case \"the named key is absent from the referenced document\": the provider reads \
         back, got {} ({})",
        read.status,
        read.body
    );
}
