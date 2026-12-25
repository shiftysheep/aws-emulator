// SPDX-License-Identifier: CC0-1.0

//! Who OWNS the Secrets Manager secret a credential provider's credential lives in, end to
//! end over HTTP.
//!
//! The rule these tests assert, read off the model rather than off any one recorded request
//! (`smithy_query(query="shape",shape="SecretSourceType")`, whose values are
//! `MANAGED | EXTERNAL`, and Secrets Manager's `DescribeSecretResponse$OwningService` — "The
//! ID of the service that created this secret"): a secret this account's token vault MINTS
//! for a credential provider — the one a provider reports with a `MANAGED` source — is a
//! secret the identity service created and manages, so `DescribeSecret` on it reports that
//! service's id as `OwningService`, while a secret the provider only REFERENCES is the
//! caller's own and reports none.
//!
//! The rows differ along what the rule generalises over: which credential-provider plane
//! minted the secret (API key, OAuth2, payment), the vendor and therefore HOW MANY secrets
//! one provider mints (one and two), and whether the secret was minted for the provider at
//! all (a referenced one, and a secret the caller created for itself).
//!
//! Secrets Manager is mounted beside the control plane on ONE engine, the shape
//! `core/router/src/lib.rs` mounts them in, so every secret below is a real secret of the
//! emulator's own Secrets Manager and every observation of one is that service's own answer.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

// A Coinbase CDP `apiKeySecret` and a Stripe Privy `authorizationPrivateKey` in the key
// formats those vendors issue them in, which a `MANAGED` create of either provider requires:
// the suite that pins that rule owns the fixtures
// (`super::payment_credential_key_material`).
use crate::payment_credential_key_material::{CDP_API_KEY_SECRET, PRIVY_AUTHORIZATION_PRIVATE_KEY};

/// The Region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The id a secret the token vault minted reports as the service that created it: the first
/// label of the service principal the vault's own calls are made as.
const OWNING_SERVICE: &str = "bedrock-agentcore-identity";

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
            service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// One `restJson1` request to the control plane, signed for this suite's Region.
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
    async fn create_caller_secret(&self, case: &str, name: &str, value: &str) -> String {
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
        answer.at(case, "/ARN")
    }

    /// The `OwningService` Secrets Manager reports for `secret_id`, or `None` when it reports
    /// none.
    async fn owning_service(&self, case: &str, secret_id: &str) -> Option<String> {
        let described = self
            .secrets("DescribeSecret", &json!({"SecretId": secret_id}))
            .await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected HTTP 200 from DescribeSecret for {secret_id:?}, got {} ({})",
            described.status, described.body
        );
        described
            .body
            .get("OwningService")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// A `ClientRequestToken` of the length Secrets Manager asks for (32..64), derived from the
/// secret's own name so each create of this suite stakes a distinct version.
fn client_request_token(name: &str) -> String {
    name.bytes()
        .map(|byte| format!("{:02x}", byte % 16))
        .collect::<String>()
        .chars()
        .cycle()
        .take(32)
        .collect()
}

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

/// One row: a provider of one plane, and the secrets its create reports.
struct Row {
    case: &'static str,
    create_uri: &'static str,
    /// The secret of the caller's own the row creates before the provider: its name, the
    /// JSON document it holds and the key the provider extracts the credential from.
    caller_secret: Option<(&'static str, String, &'static str)>,
    body: Value,
    /// JSON pointers into the create's answer naming the secrets the VAULT minted.
    minted: Vec<&'static str>,
    /// JSON pointers naming the secrets the provider only REFERENCES.
    referenced: Vec<&'static str>,
}

const API_KEY_CREATE: &str = "/identities/CreateApiKeyCredentialProvider";
const OAUTH2_CREATE: &str = "/identities/CreateOauth2CredentialProvider";
const PAYMENT_CREATE: &str = "/identities/CreatePaymentCredentialProvider";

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

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an API key provider whose key the service manages",
            create_uri: API_KEY_CREATE,
            caller_secret: None,
            body: json!({"name": "owned-api-key", "apiKey": "sk-managed-0001"}),
            minted: vec![API_KEY_SECRET_POINTER],
            referenced: Vec::new(),
        },
        Row {
            case: "an API key provider over a secret of the caller's own",
            create_uri: API_KEY_CREATE,
            caller_secret: Some((
                "my/own/api-key",
                json!({"theKey": "sk-external-0002"}).to_string(),
                "theKey",
            )),
            body: json!({
                "name": "referenced-api-key",
                "apiKeySecretSource": "EXTERNAL",
                "apiKeySecretConfig": {"secretId": "my/own/api-key", "jsonKey": "theKey"},
            }),
            minted: Vec::new(),
            referenced: vec![API_KEY_SECRET_POINTER],
        },
        Row {
            case: "an OAuth2 provider whose client secret the service manages",
            create_uri: OAUTH2_CREATE,
            caller_secret: None,
            body: json!({
                "name": "owned-oauth2",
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
            case: "a payment provider whose vendor needs two secrets, both managed",
            create_uri: PAYMENT_CREATE,
            caller_secret: None,
            body: json!({
                "name": "owned-privy",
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
            case: "a payment provider mixing a minted secret with a referenced one",
            create_uri: PAYMENT_CREATE,
            caller_secret: Some((
                "my/own/cdp-api-key",
                json!({"theApiKeySecret": CDP_API_KEY_SECRET}).to_string(),
                "theApiKeySecret",
            )),
            body: json!({
                "name": "mixed-coinbase",
                "credentialProviderVendor": "CoinbaseCDP",
                "providerConfigurationInput": {"coinbaseCdpConfiguration": {
                    "apiKeyId": "cdp-api-key",
                    "apiKeySecretSource": "EXTERNAL",
                    "apiKeySecretConfig": {
                        "secretId": "my/own/cdp-api-key",
                        "jsonKey": "theApiKeySecret",
                    },
                    "walletSecret": "bWFuYWdlZC13YWxsZXQ=",
                }},
            }),
            minted: vec![CDP_WALLET_POINTER],
            referenced: vec![CDP_API_KEY_POINTER],
        },
    ]
}

/// Every secret the vault MINTS for a credential provider is reported as the identity
/// service's own, and every secret it only references is not.
#[tokio::test]
async fn a_minted_credential_secret_reports_the_identity_service_as_its_owner() {
    for row in rows() {
        let emulator = Emulator::new();
        let case = row.case;
        if let Some((name, value, _)) = row.caller_secret.as_ref() {
            // A secret the CALLER creates for itself is owned by nobody, whoever later
            // references it.
            let arn = emulator.create_caller_secret(case, name, value).await;
            let owner = emulator.owning_service(case, &arn).await;
            assert_eq!(
                owner, None,
                "case {case:?}: a secret the caller created for itself reports no \
                 OwningService, got {owner:?}"
            );
        }

        let created = emulator.control(row.create_uri, &row.body).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected HTTP 201 from the create, got {} ({})",
            created.status, created.body
        );

        for pointer in &row.minted {
            let arn = created.at(case, pointer);
            let owner = emulator.owning_service(case, &arn).await;
            assert_eq!(
                owner.as_deref(),
                Some(OWNING_SERVICE),
                "case {case:?}: the secret at {pointer:?} was minted by the vault, so it \
                 reports OwningService {OWNING_SERVICE:?}, got {owner:?}"
            );
        }
        for pointer in &row.referenced {
            let arn = created.at(case, pointer);
            let owner = emulator.owning_service(case, &arn).await;
            assert_eq!(
                owner, None,
                "case {case:?}: the secret at {pointer:?} is the caller's own, so it reports \
                 no OwningService, got {owner:?}"
            );
        }
    }
}
