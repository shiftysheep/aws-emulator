// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the SECURITY CONFIGURATION a JumpStart hub carries — SageMaker
//! and KMS mounted on ONE shared engine, the way `core/router` assembles every service, so
//! every key and alias named below is made through the owning service's own operations and
//! what is asserted is what a client sees.
//!
//! THE RULE UNDER TEST: a hub records the customer managed key its `SecurityConfig` declared
//! and every read of the hub reports that key as its KEY ARN — "in a `CreateHub` request, you
//! can specify a key ID, key ARN, alias name, or alias ARN … `DescribeHub` returns the key
//! ARN" (`HubSecurityConfig$KmsKeyId`) — while a create that declares no key leaves the hub
//! reporting no security configuration at all.
//!
//! The table spans what the rule generalises over: the FORM the reference takes (the four
//! spellings the member documents), whether the configuration is present at all, and a
//! reference that names no key of this Region — for which nothing composes an ARN, so the hub
//! records what the request wrote. The ARN each row expects is KMS's own answer about the
//! reference (`DescribeKey`), never a string built here.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, and so the Region whose endpoint holds the keys
/// those calls name: a KMS key is a regional resource, and a hub and the key its content is
/// encrypted under live at the same endpoint.
const REGION: &str = "us-east-1";

/// A SigV4 credential scope naming `service`: it is what routes a request to that service. The
/// key id and signature are not credentials — this harness turns request authentication off, so
/// nothing is verified.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// SageMaker and KMS on ONE shared engine, the way the router mounts every service.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// One awsJson1_1 call, as a client makes it: `target` is the `X-Amz-Target` prefix the
    /// service publishes and `signing` the credential scope's service name.
    async fn json(
        &self,
        signing: &str,
        target: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{signing}.{REGION}.amazonaws.com/"))
            .header("host", format!("{signing}.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{target}.{operation}"))
            .header("authorization", authorization(signing))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One SageMaker call that must be served.
    async fn sagemaker_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self.json("sagemaker", "SageMaker", operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {operation}, got {status} with {answered}"
        );
        answered
    }

    /// One KMS call that must be served.
    async fn kms_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self.json("kms", "TrentService", operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from KMS {operation}, got {status} with \
             {answered}"
        );
        answered
    }

    /// A customer managed KMS key, made with KMS's own `CreateKey`, as `(key id, key ARN)`.
    async fn created_key(&self, case: &str, description: &str) -> (String, String) {
        let answered = self
            .kms_ok(case, "CreateKey", &json!({ "Description": description }))
            .await;
        let text = |member: &str| {
            answered["KeyMetadata"][member]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a created key carries {member}, got {answered}")
                })
                .to_string()
        };
        (text("KeyId"), text("Arn"))
    }

    /// An alias of `key_id`, made with KMS's own `CreateAlias`.
    async fn created_alias(&self, case: &str, alias: &str, key_id: &str) {
        self.kms_ok(
            case,
            "CreateAlias",
            &json!({ "AliasName": alias, "TargetKeyId": key_id }),
        )
        .await;
    }

    /// The ARN of the key `reference` names, as KMS's own `DescribeKey` reports it — the
    /// oracle every row below compares against, so nothing here composes a key ARN.
    async fn described_key_arn(&self, case: &str, reference: &str) -> String {
        let answered = self
            .kms_ok(case, "DescribeKey", &json!({ "KeyId": reference }))
            .await;
        answered["KeyMetadata"]["Arn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: DescribeKey must answer an ARN for {reference:?}, got \
                     {answered}"
                )
            })
            .to_string()
    }

    /// The `SecurityConfig.KmsKeyId` `DescribeHub` reports for `hub`, and `None` when the hub
    /// reports no security configuration or no key in it.
    async fn described_hub_key(&self, case: &str, hub: &str) -> Option<String> {
        let described = self
            .sagemaker_ok(case, "DescribeHub", &json!({ "HubName": hub }))
            .await;
        described
            .pointer("/SecurityConfig/KmsKeyId")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// RULE: whichever spelling of a key reference a hub's `SecurityConfig` declared, the hub
/// records that key and reports it as the key ARN; a create declaring no key reports no
/// security configuration at all.
#[tokio::test]
async fn a_hub_reports_the_key_arn_of_the_key_its_create_declared() {
    let case = "the key the hub's content is encrypted under";
    let emulator = Emulator::new();
    let (key_id, key_arn) = emulator.created_key(case, "hub content key").await;
    let alias = "alias/hub-content";
    emulator.created_alias(case, alias, &key_id).await;
    let alias_arn = format!("arn:aws:kms:{REGION}:{}:{alias}", engine::EMULATOR_ACCOUNT_ID);
    // A well-formed key id of this Region's endpoint that names no key the account holds, so
    // the reference resolves to nothing: a hub records it as the request wrote it rather than
    // reporting an ARN for a key nothing holds.
    let unheld = "4f5fb9d9-3e64-4ee1-a07a-0cf0bcfee9f9";

    // (case, the `SecurityConfig` the create carried, the key the hub must report)
    let rows: [(&str, Option<Value>, Option<String>); 7] = [
        ("no security configuration at all", None, None),
        ("a configuration naming no key", Some(json!({})), None),
        (
            "a configuration naming an empty key",
            Some(json!({ "KmsKeyId": "" })),
            None,
        ),
        (
            "a bare key id",
            Some(json!({ "KmsKeyId": key_id })),
            Some(key_arn.clone()),
        ),
        (
            "a key ARN",
            Some(json!({ "KmsKeyId": key_arn })),
            Some(key_arn.clone()),
        ),
        (
            "an alias name",
            Some(json!({ "KmsKeyId": alias })),
            Some(emulator.described_key_arn(case, alias).await),
        ),
        (
            "an alias ARN",
            Some(json!({ "KmsKeyId": alias_arn })),
            Some(emulator.described_key_arn(case, &alias_arn).await),
        ),
    ];

    for (index, (row_case, security_config, expected)) in rows.iter().enumerate() {
        let hub = format!("hub{index}");
        let mut request = json!({ "HubName": hub, "HubDescription": "a hub" });
        if let Some(config) = security_config {
            request["SecurityConfig"] = config.clone();
        }
        emulator.sagemaker_ok(row_case, "CreateHub", &request).await;

        let reported = emulator.described_hub_key(row_case, &hub).await;
        assert_eq!(
            reported.as_deref(),
            expected.as_deref(),
            "case {row_case:?}: expected SecurityConfig.KmsKeyId {expected:?}, got {reported:?}"
        );
        // Reading the hub again reports the same key: the value is a record of the create,
        // not something a read decides.
        let again = emulator.described_hub_key(row_case, &hub).await;
        assert_eq!(
            again, reported,
            "case {row_case:?}: every read of a hub must report the same key, got {again:?} \
             after {reported:?}"
        );
    }

    // Every spelling of the ONE key names that one key, so the hubs created from the key id,
    // the key ARN, the alias name and the alias ARN all report exactly the same key ARN.
    let mut reported = Vec::new();
    for index in 3..rows.len() {
        reported.push(emulator.described_hub_key(case, &format!("hub{index}")).await);
    }
    assert!(
        reported.windows(2).all(|pair| pair[0] == pair[1]),
        "case {case:?}: every spelling of one key must report one key ARN, got {reported:?}"
    );

    // A reference this Region's KMS resolves no key for is recorded as the request wrote it:
    // the emulator reports no ARN for a key nothing holds.
    let unheld_case = "a key id the account holds no key for";
    emulator
        .sagemaker_ok(
            unheld_case,
            "CreateHub",
            &json!({
                "HubName": "unheld-key-hub",
                "HubDescription": "a hub",
                "SecurityConfig": { "KmsKeyId": unheld },
            }),
        )
        .await;
    let reported = emulator.described_hub_key(unheld_case, "unheld-key-hub").await;
    assert_eq!(
        reported.as_deref(),
        Some(unheld),
        "case {unheld_case:?}: expected the reference as the request wrote it, got {reported:?}"
    );
}

/// RULE: the key a hub records belongs to that hub, so two hubs created with different
/// configurations report different keys and neither read changes the other.
#[tokio::test]
async fn each_hub_reports_the_key_its_own_create_declared() {
    let case = "two hubs, two configurations";
    let emulator = Emulator::new();
    let (first_id, first_arn) = emulator.created_key(case, "first hub key").await;
    let (_second_id, second_arn) = emulator.created_key(case, "second hub key").await;

    for (hub, reference) in [("first-hub", first_id.as_str()), ("second-hub", second_arn.as_str())]
    {
        emulator
            .sagemaker_ok(
                case,
                "CreateHub",
                &json!({
                    "HubName": hub,
                    "HubDescription": "a hub",
                    "SecurityConfig": { "KmsKeyId": reference },
                }),
            )
            .await;
    }
    // A third hub names no key at all, and must keep reporting none while the other two
    // report theirs.
    emulator
        .sagemaker_ok(
            case,
            "CreateHub",
            &json!({ "HubName": "plain-hub", "HubDescription": "a hub" }),
        )
        .await;

    let first = emulator.described_hub_key(case, "first-hub").await;
    let second = emulator.described_hub_key(case, "second-hub").await;
    let plain = emulator.described_hub_key(case, "plain-hub").await;
    assert_eq!(
        first.as_deref(),
        Some(first_arn.as_str()),
        "case {case:?}: expected the first hub's own key {first_arn:?}, got {first:?}"
    );
    assert_eq!(
        second.as_deref(),
        Some(second_arn.as_str()),
        "case {case:?}: expected the second hub's own key {second_arn:?}, got {second:?}"
    );
    assert_eq!(
        plain, None,
        "case {case:?}: a hub created with no SecurityConfig must report none, got {plain:?}"
    );
}
