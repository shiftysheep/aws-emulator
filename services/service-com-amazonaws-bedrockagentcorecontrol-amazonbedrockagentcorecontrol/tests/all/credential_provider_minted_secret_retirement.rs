// SPDX-License-Identifier: CC0-1.0

//! What a credential provider's delete does to the secrets behind it, end to end over HTTP.
//!
//! The rule these tests assert, read off the model rather than off any one recorded request
//! (`smithy_query(query="doc",shape="DeletePaymentCredentialProvider")` — "Deletes a payment
//! credential provider and its associated stored credentials" — and
//! `smithy_query(query="shape",shape="SecretSourceType")`, whose values are
//! `MANAGED | EXTERNAL`): deleting a credential provider of this account's token vault
//! SCHEDULES FOR DELETION every Secrets Manager secret the vault minted for it — the ones the
//! provider reports with a `MANAGED` source — while a secret the provider only REFERENCES is
//! the caller's own and is left exactly as it was. A scheduled secret is still addressable and
//! reports the date it is scheduled for deletion (`DescribeSecret`'s `DeletedDate`), and its
//! value is no longer retrievable: `GetSecretValue` on it is the modelled
//! `InvalidRequestException` (HTTP 400). A referenced secret keeps no `DeletedDate` and still
//! hands its value over.
//!
//! The rows differ along what the rule generalises over: which credential-provider plane the
//! provider belongs to (API key, OAuth2, payment), the vendor and therefore HOW MANY secrets
//! the provider carries (one and two), who manages each of them (all minted, all referenced,
//! and a vendor configuration mixing the two).
//!
//! Secrets Manager is mounted beside the control plane on ONE engine, the shape
//! `core/router/src/lib.rs` mounts them in, so every secret below is a real secret of the
//! emulator's own Secrets Manager and every observation of one is that service's own answer.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region every request of this suite is signed for: a secret's name is one Region's
/// namespace, so the providers and their secrets live in the same one.
const REGION: &str = "us-east-1";

/// The sentence Secrets Manager refuses an operation on a secret inside its recovery window
/// with — wholly fixed text for that error class, naming nothing of the request or of state.
const MARKED_FOR_DELETION_MESSAGE: &str =
    "You can't perform this operation on the secret because it was marked for deletion.";

/// A Coinbase CDP `apiKeySecret` in the key format that vendor issues one in (the base64 of
/// an Ed25519 private key: a 32-byte seed followed by the public key it derives), which the
/// create of a `MANAGED` Coinbase provider requires.
const CDP_API_KEY_SECRET: &str =
    "YWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjYWJjZA==";

// The Stripe Privy `authorizationPrivateKey` in the key format that vendor issues one in,
// which the create of a `MANAGED` Privy provider likewise requires: the suite that pins that
// rule owns the fixture (`super::payment_credential_key_material`).
use crate::payment_credential_key_material::PRIVY_AUTHORIZATION_PRIVATE_KEY;

/// The emulator the rows run against: the control plane, and Secrets Manager beside it on the
/// one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::default();
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One `restJson1` request to the control plane, signed for this suite's Region — which
    /// is what the router routes on and what the handlers read the Region from.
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
                     aws4_request, SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        Answer::of(self.router.dispatch(request).await)
    }

    /// One Secrets Manager call (`awsJson1_1`, `secretsmanager.<Operation>`).
    async fn secrets(&self, operation: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://secretsmanager.{REGION}.amazonaws.com/"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("secretsmanager.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/secretsmanager/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        Answer::of(self.router.dispatch(request).await)
    }

    /// Create a secret of the CALLER's own, as a provider references one.
    async fn create_caller_secret(&self, case: &str, name: &str, value: &str) {
        let answer = self
            .secrets(
                "CreateSecret",
                // A create stakes the secret's initial version, which a raw HTTP request has
                // to name: "You must provide a ClientRequestToken value."
                &json!({
                    "Name": name,
                    "SecretString": value,
                    "ClientRequestToken": client_request_token(name),
                }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200 from CreateSecret for {name:?}, got {} ({})",
            answer.status, answer.body
        );
    }

    async fn describe_secret(&self, secret_id: &str) -> Answer {
        self.secrets("DescribeSecret", &json!({"SecretId": secret_id}))
            .await
    }

    async fn get_secret_value(&self, secret_id: &str) -> Answer {
        self.secrets("GetSecretValue", &json!({"SecretId": secret_id}))
            .await
    }
}

/// A `ClientRequestToken` of the length Secrets Manager asks for (32..64), derived from the
/// secret's own name so each create of this suite stakes a distinct version.
fn client_request_token(name: &str) -> String {
    let digits: String = name
        .bytes()
        .map(|byte| format!("{:02x}", byte % 16))
        .collect::<String>()
        .chars()
        .cycle()
        .take(32)
        .collect();
    digits
}

/// One answer from the emulator: its status, its error type and its parsed body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    fn of(response: http::Response<Bytes>) -> Self {
        let status = response.status().as_u16();
        let header_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        // `awsJson1_1` names the error in `__type`; `restJson1` in the header.
        let error_type = if header_type.is_empty() {
            body.get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .rsplit('#')
                .next()
                .unwrap_or_default()
                .to_string()
        } else {
            header_type
        };
        Self {
            status,
            error_type,
            body,
        }
    }

    /// The `message` the answer states, under either spelling the two protocols use.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The string the JSON pointer `path` names in the body.
    fn at(&self, case: &str, path: &str) -> String {
        self.body
            .pointer(path)
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a string at {path:?} of the answer, got {}",
                    self.body
                )
            })
            .to_string()
    }
}

/// A secret of the caller's own a row creates before its provider: the name it is created
/// under, the JSON document it holds and the key inside that document the provider extracts
/// the credential from.
struct CallerSecret {
    name: &'static str,
    value: &'static str,
    json_key: &'static str,
}

/// One row: a provider of one plane, the secrets it is to carry, and which of them the vault
/// minted.
struct Row {
    case: &'static str,
    /// The secrets of the caller's own the row creates before the provider.
    caller_secrets: Vec<CallerSecret>,
    create_uri: &'static str,
    delete_uri: &'static str,
    /// The create's body, referencing any caller secret by the name above.
    body: Value,
    /// JSON pointers into the create's answer naming the secrets the VAULT minted.
    minted: Vec<&'static str>,
    /// JSON pointers naming the secrets the provider only REFERENCES.
    referenced: Vec<&'static str>,
}

const API_KEY_CREATE: &str = "/identities/CreateApiKeyCredentialProvider";
const API_KEY_DELETE: &str = "/identities/DeleteApiKeyCredentialProvider";
const OAUTH2_CREATE: &str = "/identities/CreateOauth2CredentialProvider";
const OAUTH2_DELETE: &str = "/identities/DeleteOauth2CredentialProvider";
const PAYMENT_CREATE: &str = "/identities/CreatePaymentCredentialProvider";
const PAYMENT_DELETE: &str = "/identities/DeletePaymentCredentialProvider";

/// The pointer at which each plane's answer reports the secret behind one credential.
const API_KEY_SECRET_POINTER: &str = "/apiKeySecretArn/secretArn";
const OAUTH2_SECRET_POINTER: &str = "/clientSecretArn/secretArn";
const PRIVY_APP_SECRET_POINTER: &str =
    "/providerConfigurationOutput/stripePrivyConfiguration/appSecretArn/secretArn";
const PRIVY_PRIVATE_KEY_POINTER: &str =
    "/providerConfigurationOutput/stripePrivyConfiguration/authorizationPrivateKeyArn/secretArn";
const CDP_API_KEY_POINTER: &str =
    "/providerConfigurationOutput/coinbaseCdpConfiguration/apiKeySecretArn/secretArn";
const CDP_WALLET_POINTER: &str =
    "/providerConfigurationOutput/coinbaseCdpConfiguration/walletSecretArn/secretArn";
const STRIPE_RESTRICTED_KEY_POINTER: &str =
    "/providerConfigurationOutput/stripeConfiguration/restrictedKeyArn/secretArn";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an API key provider whose key the service manages",
            caller_secrets: Vec::new(),
            create_uri: API_KEY_CREATE,
            delete_uri: API_KEY_DELETE,
            body: json!({"name": "managed-api-key", "apiKey": "sk-managed-0001"}),
            minted: vec![API_KEY_SECRET_POINTER],
            referenced: Vec::new(),
        },
        Row {
            case: "an API key provider over a secret of the caller's own",
            caller_secrets: vec![CallerSecret {
                name: "my/own/api-key",
                value: r#"{"theKey":"sk-external-0002"}"#,
                json_key: "theKey",
            }],
            create_uri: API_KEY_CREATE,
            delete_uri: API_KEY_DELETE,
            body: json!({
                "name": "external-api-key",
                "apiKeySecretSource": "EXTERNAL",
                "apiKeySecretConfig": {"secretId": "my/own/api-key", "jsonKey": "theKey"},
            }),
            minted: Vec::new(),
            referenced: vec![API_KEY_SECRET_POINTER],
        },
        Row {
            case: "an OAuth2 provider whose client secret the service manages",
            caller_secrets: Vec::new(),
            create_uri: OAUTH2_CREATE,
            delete_uri: OAUTH2_DELETE,
            body: json!({
                "name": "managed-oauth2",
                "credentialProviderVendor": "GoogleOauth2",
                "oauth2ProviderConfigInput": {"googleOauth2ProviderConfig": {
                    "clientId": "a-google-client",
                    "clientSecret": "google-client-secret-0003",
                }},
            }),
            minted: vec![OAUTH2_SECRET_POINTER],
            referenced: Vec::new(),
        },
        Row {
            case: "an OAuth2 provider over a secret of the caller's own",
            caller_secrets: vec![CallerSecret {
                name: "my/own/oauth2-client",
                value: r#"{"theClientSecret":"github-client-secret-0004"}"#,
                json_key: "theClientSecret",
            }],
            create_uri: OAUTH2_CREATE,
            delete_uri: OAUTH2_DELETE,
            body: json!({
                "name": "external-oauth2",
                "credentialProviderVendor": "GithubOauth2",
                "oauth2ProviderConfigInput": {"githubOauth2ProviderConfig": {
                    "clientId": "a-github-client",
                    "clientSecretSource": "EXTERNAL",
                    "clientSecretConfig": {
                        "secretId": "my/own/oauth2-client",
                        "jsonKey": "theClientSecret",
                    },
                }},
            }),
            minted: Vec::new(),
            referenced: vec![OAUTH2_SECRET_POINTER],
        },
        Row {
            case: "a payment provider whose vendor needs two secrets, both managed",
            caller_secrets: Vec::new(),
            create_uri: PAYMENT_CREATE,
            delete_uri: PAYMENT_DELETE,
            body: json!({
                "name": "managed-privy",
                "credentialProviderVendor": "StripePrivy",
                "providerConfigurationInput": {"stripePrivyConfiguration": {
                    "appId": "privy-app",
                    "authorizationId": "privy-authorization",
                    "appSecret": "cHJpdnktYXBwLXNlY3JldA==",
                    "authorizationPrivateKey": PRIVY_AUTHORIZATION_PRIVATE_KEY,
                }},
            }),
            minted: vec![PRIVY_APP_SECRET_POINTER, PRIVY_PRIVATE_KEY_POINTER],
            referenced: Vec::new(),
        },
        Row {
            case: "a payment provider mixing the caller's own app secret with a managed key",
            caller_secrets: vec![CallerSecret {
                name: "my/own/privy-app-secret",
                value: r#"{"privyAppSecret":"cHJpdnktYXBwLXNlY3JldA=="}"#,
                json_key: "privyAppSecret",
            }],
            create_uri: PAYMENT_CREATE,
            delete_uri: PAYMENT_DELETE,
            body: json!({
                "name": "mixed-privy",
                "credentialProviderVendor": "StripePrivy",
                "providerConfigurationInput": {"stripePrivyConfiguration": {
                    "appId": "privy-app",
                    "authorizationId": "privy-authorization",
                    "appSecretSource": "EXTERNAL",
                    "appSecretConfig": {
                        "secretId": "my/own/privy-app-secret",
                        "jsonKey": "privyAppSecret",
                    },
                    "authorizationPrivateKey": PRIVY_AUTHORIZATION_PRIVATE_KEY,
                }},
            }),
            minted: vec![PRIVY_PRIVATE_KEY_POINTER],
            referenced: vec![PRIVY_APP_SECRET_POINTER],
        },
        Row {
            case: "a payment provider of another vendor needing two secrets",
            caller_secrets: Vec::new(),
            create_uri: PAYMENT_CREATE,
            delete_uri: PAYMENT_DELETE,
            body: json!({
                "name": "managed-coinbase",
                "credentialProviderVendor": "CoinbaseCDP",
                "providerConfigurationInput": {"coinbaseCdpConfiguration": {
                    "apiKeyId": "cdp-api-key",
                    "apiKeySecret": CDP_API_KEY_SECRET,
                    "walletSecret": "Y2RwLXdhbGxldC1zZWNyZXQ=",
                }},
            }),
            minted: vec![CDP_API_KEY_POINTER, CDP_WALLET_POINTER],
            referenced: Vec::new(),
        },
        Row {
            case: "a payment provider of a vendor needing one secret",
            caller_secrets: Vec::new(),
            create_uri: PAYMENT_CREATE,
            delete_uri: PAYMENT_DELETE,
            body: json!({
                "name": "managed-stripe",
                "credentialProviderVendor": "Stripe",
                "providerConfigurationInput": {"stripeConfiguration": {
                    "restrictedKey": "rk_test_restrictedkeyvalue",
                }},
            }),
            minted: vec![STRIPE_RESTRICTED_KEY_POINTER],
            referenced: Vec::new(),
        },
    ]
}

/// Deleting a credential provider retires every secret the token vault minted for it, and
/// leaves a secret the provider only referenced exactly as it was.
#[tokio::test]
async fn a_providers_delete_retires_the_secrets_the_vault_minted() {
    for row in rows() {
        let case = row.case;
        let emulator = Emulator::new();
        for secret in &row.caller_secrets {
            emulator
                .create_caller_secret(case, secret.name, secret.value)
                .await;
        }

        let created = emulator.control(row.create_uri, &row.body).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected HTTP 201 from the create, got {} ({})",
            created.status, created.body
        );
        let minted: Vec<String> = row
            .minted
            .iter()
            .map(|path| created.at(case, path))
            .collect();
        let referenced: Vec<String> = row
            .referenced
            .iter()
            .map(|path| created.at(case, path))
            .collect();

        // Before the delete every one of them is a live secret: the retirement below is the
        // delete's doing rather than a state the create left behind.
        for secret_arn in minted.iter().chain(referenced.iter()) {
            let described = emulator.describe_secret(secret_arn).await;
            assert_eq!(
                described.status, 200,
                "case {case:?}: {secret_arn:?} is describable before the delete, got {} ({})",
                described.status, described.body
            );
            assert_eq!(
                described.body.get("DeletedDate"),
                None,
                "case {case:?}: {secret_arn:?} carries no DeletedDate before the delete, got {}",
                described.body
            );
        }

        let name = row.body["name"].clone();
        let deleted = emulator.control(row.delete_uri, &json!({"name": name})).await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: expected HTTP 204 from the delete, got {} ({})",
            deleted.status, deleted.body
        );

        // Every secret the vault minted for the provider is scheduled for deletion: it still
        // reports, now carrying the date, and it no longer hands its value over.
        for secret_arn in &minted {
            let described = emulator.describe_secret(secret_arn).await;
            assert_eq!(
                described.status, 200,
                "case {case:?}: the minted secret {secret_arn:?} is still addressable, got {} \
                 ({})",
                described.status, described.body
            );
            let deleted_date = described.body.get("DeletedDate");
            assert!(
                deleted_date.is_some_and(Value::is_number),
                "case {case:?}: the minted secret {secret_arn:?} reports a DeletedDate \
                 timestamp, got {:?} in {}",
                deleted_date,
                described.body
            );
            let value = emulator.get_secret_value(secret_arn).await;
            assert_eq!(
                (value.status, value.error_type.as_str(), value.message()),
                (
                    400,
                    "InvalidRequestException",
                    MARKED_FOR_DELETION_MESSAGE.to_string()
                ),
                "case {case:?}: the minted secret {secret_arn:?} no longer hands its value \
                 over, got {} {:?} ({})",
                value.status,
                value.error_type,
                value.body
            );
        }

        // A secret the provider only referenced is the caller's: no date, and its value
        // unchanged.
        for (secret_arn, secret) in referenced.iter().zip(&row.caller_secrets) {
            let described = emulator.describe_secret(secret_arn).await;
            assert_eq!(
                described.status, 200,
                "case {case:?}: the caller's own secret {secret_arn:?} is still addressable, \
                 got {} ({})",
                described.status, described.body
            );
            assert_eq!(
                described.body.get("DeletedDate"),
                None,
                "case {case:?}: the caller's own secret {secret_arn:?} carries no DeletedDate, \
                 got {}",
                described.body
            );
            let value = emulator.get_secret_value(secret_arn).await;
            assert_eq!(
                (value.status, value.body["SecretString"].as_str()),
                (200, Some(secret.value)),
                "case {case:?}: the caller's own secret {secret_arn:?} still holds its value \
                 under {:?}, got {} ({})",
                secret.json_key,
                value.status,
                value.body
            );
        }
    }
}

/// Create an API key credential provider whose key the service manages.
async fn create_api_key_provider(emulator: &Emulator, name: &str, api_key: &str) -> Answer {
    emulator
        .control(API_KEY_CREATE, &json!({"name": name, "apiKey": api_key}))
        .await
}

/// The retirement reaches the ONE provider the delete names: another provider's minted secret
/// is left live, and the retired provider's name takes a new provider whose own key is
/// readable again.
#[tokio::test]
async fn the_retirement_reaches_only_the_provider_the_delete_names() {
    let emulator = Emulator::new();
    let retired = create_api_key_provider(&emulator, "retired-key", "sk-retired-0001").await;
    assert_eq!(
        retired.status, 201,
        "setup: the provider to retire must be created, got {} ({})",
        retired.status, retired.body
    );
    let retired_secret = retired.at("the provider to retire", API_KEY_SECRET_POINTER);
    let bystander =
        create_api_key_provider(&emulator, "bystander-key", "sk-bystander-0002").await;
    assert_eq!(
        bystander.status, 201,
        "setup: the bystander provider must be created, got {} ({})",
        bystander.status, bystander.body
    );
    let bystander_secret = bystander.at("the bystander provider", API_KEY_SECRET_POINTER);

    let deleted = emulator
        .control(API_KEY_DELETE, &json!({"name": "retired-key"}))
        .await;
    assert_eq!(
        deleted.status, 204,
        "the delete is served, got {} ({})",
        deleted.status, deleted.body
    );

    let described = emulator.describe_secret(&bystander_secret).await;
    assert_eq!(
        described.body.get("DeletedDate"),
        None,
        "the bystander provider's secret {bystander_secret:?} is untouched by another \
         provider's delete, got {}",
        described.body
    );
    let value = emulator.get_secret_value(&bystander_secret).await;
    assert_eq!(
        value.status, 200,
        "the bystander provider's key is still readable, got {} ({})",
        value.status, value.body
    );

    // The name is free again, and the provider created under it reports a key of its own
    // that reads back — the retirement ends the credential, not the name. The service mints
    // one secret per PROVIDER, so the new provider's key lives in a secret of its own rather
    // than in the one the retired provider's delete scheduled for deletion.
    let recreated = create_api_key_provider(&emulator, "retired-key", "sk-recreated-0003").await;
    assert_eq!(
        recreated.status, 201,
        "the retired name takes a new provider, got {} ({})",
        recreated.status, recreated.body
    );
    let recreated_secret = recreated.at("the re-created provider", API_KEY_SECRET_POINTER);
    assert_ne!(
        recreated_secret, retired_secret,
        "the re-created provider's key lives in a secret of its own, not in the retired \
         provider's {retired_secret:?}"
    );
    let value = emulator.get_secret_value(&recreated_secret).await;
    assert_eq!(
        (value.status, value.body["SecretString"].as_str()),
        (200, Some(r#"{"apiKey":"sk-recreated-0003"}"#)),
        "the re-created provider's own key is readable from its secret, got {} ({})",
        value.status,
        value.body
    );
    let read_back = emulator
        .control(
            "/identities/GetApiKeyCredentialProvider",
            &json!({"name": "retired-key"}),
        )
        .await;
    assert_eq!(
        (
            read_back.status,
            read_back.body.pointer(API_KEY_SECRET_POINTER)
        ),
        (200, Some(&json!(recreated_secret))),
        "the re-created provider reads back carrying that secret, got {} ({})",
        read_back.status,
        read_back.body
    );
}
