// SPDX-License-Identifier: CC0-1.0

//! What `CreateDomain` refuses about the CUSTOMER MANAGED KEY it is handed, and how it words a
//! refusal of its own request body.
//!
//! The RULES under test, each over a table rather than one recorded request:
//!
//! 1. A create that names a customer managed key RESOLVES that key against AWS KMS before it
//!    persists anything, and refuses it when KMS reports a `KeyState` that admits no
//!    cryptographic use — 400 `ValidationException` with `KMS key '<keyArn>' is not enabled`,
//!    whose only variable part is the key the request named — leaving no domain behind. The
//!    identical request once that same key reads `Enabled` creates a domain whose
//!    `encryptionContext` names it.
//! 2. The same seam refuses a key whose KIND can generate no data key — anything other than a
//!    symmetric `ENCRYPT_DECRYPT` key — with `KMS key '<keyArn>' does not support
//!    ENCRYPT_DECRYPT operations`, again leaving no domain behind.
//! 3. A value in the create's request BODY that its own shapes reject is refused with this
//!    service's ONE fixed request-validation sentence
//!    (`error_detail::REQUEST_VALIDATION_FAILED_MESSAGE`): it names neither the member that was
//!    at fault, nor what that member held, nor the expression the member declares. Every member
//!    `CreateDomain` takes is bound to the body (`POST /domain` binds no label and no query
//!    parameter), so this covers the whole of its input.
//!
//! The rows differ along what each rule generalises over: for rule 1 the WAY a key comes to be
//! unusable (disabled by its owner, scheduled for deletion, left disabled by a cancelled
//! deletion) with KMS's own report of the state asserted before each create; for rule 2 the kind
//! of key (an elliptic-curve and an RSA signing key, a MAC key, and an asymmetric key whose
//! usage IS `ENCRYPT_DECRYPT`); for rule 3 which member is at fault, the class of requirement it
//! failed (a pattern, each end of a length, an absent required member, a nested shape) and the
//! form of the value (the alias ARN the issue recorded is one row of four key-identifier forms
//! the member's pattern excludes).
//!
//! Every constraint written by hand here is the model's own
//! (`smithy_query(query="operation",operation="CreateDomain",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`:
//! `kmsKeyArn` targets `KmsKeyArn` with pattern
//! `^arn:aws:kms:[a-z0-9-]+:[0-9]{12}:key/[a-f0-9-]+$`, `name` targets `DomainName` with
//! `@length 1..64` and is `@required`, and the operation is `POST /domain` answering 201); the
//! `KeySpec` / `KeyUsage` pairs are AWS KMS's own
//! (`smithy_query(query="shape",shape="KeySpec,KeyUsageType",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
//! and the `KeyState` values are that model's `KeyState` enum.
//!
//! AWS KMS is mounted BESIDE this service on ONE engine, exactly as the assembled router mounts
//! them, so every key is minted and moved through KMS's own API and every state this suite
//! judges a create against is the state KMS itself reports for the key.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_connecthealth_connecthealth::ops::create_domain::{
    key_cannot_encrypt_message, key_not_enabled_message,
};
use service_com_amazonaws_connecthealth_connecthealth::service::error_detail::REQUEST_VALIDATION_FAILED_MESSAGE;

use crate::domain_subscription_lifecycle::{detail_text, error_code, string_at};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The shape this service models for invalid client input, and the status its `@httpError`
/// declares.
const INVALID_REQUEST: (u16, &str) = (400, "ValidationException");

/// One emulator with this service and AWS KMS mounted on the SAME engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(
            service_com_amazonaws_connecthealth_connecthealth::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_kms_trentservice::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One request against `signing_name`'s endpoint, carrying `headers` and `body`.
    async fn dispatch(
        &self,
        signing_name: &str,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, Value) {
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
             SignedHeaders=host, Signature=0000"
        );
        let mut builder = ::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", credential);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(Bytes::from(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One restJson1 call against this service (`health-agent`).
    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
        let payload = body
            .map(|body| ::serde_json::to_vec(body).expect("a serializable body"))
            .unwrap_or_default();
        self.dispatch(
            "health-agent",
            method,
            path,
            &[("content-type", "application/json")],
            payload,
        )
        .await
    }

    /// `CreateDomain` with the body given.
    async fn create_domain(&self, body: &Value) -> (u16, Value) {
        self.call("POST", "/domain", Some(body)).await
    }

    /// One awsJson1_1 call against AWS KMS, which must be served.
    async fn kms(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, payload) = self
            .dispatch(
                "kms",
                "POST",
                "/",
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &format!("TrentService.{operation}")),
                ],
                ::serde_json::to_vec(body).expect("a serializable body"),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: kms:{operation} must answer 200, got {status} with {payload}"
        );
        payload
    }

    /// A key KMS mints for `body`, answering its key id and the ARN KMS reports it under.
    async fn key(&self, case: &str, body: &Value) -> (String, String) {
        let created = self.kms(case, "CreateKey", body).await;
        let metadata = &created["KeyMetadata"];
        (
            string_at(metadata, "KeyId"),
            string_at(metadata, "Arn"),
        )
    }

    /// The `KeyState` KMS reports for `key_id` right now.
    async fn key_state(&self, case: &str, key_id: &str) -> String {
        let described = self
            .kms(case, "DescribeKey", &json!({ "KeyId": key_id }))
            .await;
        string_at(&described["KeyMetadata"], "KeyState")
    }

    /// The ids `ListDomains` reports, so a refused create can be shown to have persisted
    /// nothing at all.
    async fn listed_domain_ids(&self) -> Vec<String> {
        let (status, listed) = self.call("GET", "/domain", None).await;
        assert_eq!(status, 200, "ListDomains got {status} with {listed}");
        listed["domains"]
            .as_array()
            .unwrap_or_else(|| panic!("ListDomains must report a domains list, got {listed}"))
            .iter()
            .map(|summary| string_at(summary, "domainId"))
            .collect()
    }
}

/// Assert that `answered` is this service's modelled client refusal stating exactly `expected`,
/// and that it discloses none of `withheld`.
fn assert_refused(case: &str, status: u16, answered: &Value, expected: &str, withheld: &[&str]) {
    assert_eq!(
        (status, error_code(answered).as_str()),
        INVALID_REQUEST,
        "case {case:?}: expected {INVALID_REQUEST:?}, got {status} with {answered}"
    );
    let stated = detail_text(case, answered);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
    let rendered = answered.to_string();
    for disclosed in withheld {
        assert!(
            !rendered.contains(disclosed),
            "case {case:?}: the refusal must not state {disclosed:?}, got {rendered}"
        );
    }
}

/// RULE 1: a key whose KMS-reported state admits no cryptographic use is refused, whichever way
/// it came to be in that state, and the same key once enabled serves the identical request.
#[tokio::test]
async fn a_key_in_a_state_that_admits_no_use_is_refused_until_it_is_enabled() {
    let emulator = Emulator::new();

    // (case, the KMS operations that move the key, the KeyState KMS must then report, the
    // operations that make that same key usable again).
    // `CancelKeyDeletion` leaves a key DISABLED, which is why the second row's repair is two
    // calls while the third row's deletion is already cancelled and only needs enabling.
    let rows: &[(&str, &[&str], &str, &[&str])] = &[
        (
            "a key its owner disabled",
            &["DisableKey"],
            "Disabled",
            &["EnableKey"],
        ),
        (
            "a key scheduled for deletion",
            &["ScheduleKeyDeletion"],
            "PendingDeletion",
            &["CancelKeyDeletion", "EnableKey"],
        ),
        (
            "a key left disabled by a cancelled deletion",
            &["ScheduleKeyDeletion", "CancelKeyDeletion"],
            "Disabled",
            &["EnableKey"],
        ),
    ];

    for (case, moves, expected_state, repair) in rows {
        let (key_id, key_arn) = emulator.key(case, &json!({})).await;
        // The shortest waiting period the model allows (`PendingWindowInDays`, range 7..30), so
        // nothing here depends on the default.
        for operation in *moves {
            let body = if *operation == "ScheduleKeyDeletion" {
                json!({ "KeyId": &key_id, "PendingWindowInDays": 7 })
            } else {
                json!({ "KeyId": &key_id })
            };
            emulator.kms(case, operation, &body).await;
        }
        let reported = emulator.key_state(case, &key_id).await;
        assert_eq!(
            reported, *expected_state,
            "case {case:?}: expected KMS to report the KeyState {expected_state:?}, got \
             {reported:?}"
        );

        let before = emulator.listed_domain_ids().await;
        let request = json!({ "name": format!("clinic-{}", key_id), "kmsKeyArn": &key_arn });
        let (status, answered) = emulator.create_domain(&request).await;
        assert_refused(
            case,
            status,
            &answered,
            &key_not_enabled_message(&key_arn),
            &[],
        );
        assert_eq!(
            emulator.listed_domain_ids().await,
            before,
            "case {case:?}: a refused create must persist no domain"
        );

        // The SAME request once the key is usable again: it is served, and the domain it
        // created reports that very key — so the refusal above was about the key's state and
        // nothing else about the request.
        for operation in *repair {
            emulator
                .kms(case, operation, &json!({ "KeyId": &key_id }))
                .await;
        }
        let reported = emulator.key_state(case, &key_id).await;
        assert_eq!(
            reported, "Enabled",
            "case {case:?}: expected KMS to report the key Enabled, got {reported:?}"
        );

        let (status, created) = emulator.create_domain(&request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the identical create must be served once the key is enabled, got \
             {status} with {created}"
        );
        assert_eq!(
            created["encryptionContext"],
            json!({ "encryptionType": "CUSTOMER_MANAGED_KEY", "kmsKeyArn": &key_arn }),
            "case {case:?}: the created domain must report the key it was created under, got \
             {created}"
        );
        // Read it back through the domain's own reader: the create's answer is backed by state.
        let domain_id = string_at(&created, "domainId");
        let (status, fetched) = emulator
            .call("GET", &format!("/domain/{domain_id}"), None)
            .await;
        assert_eq!(
            (status, fetched["kmsKeyArn"].as_str()),
            (200, Some(key_arn.as_str())),
            "case {case:?}: the stored domain must name that key, got {status} with {fetched}"
        );
    }
}

/// RULE 2: a key of a kind no data key can be generated under is refused, whatever kind it is,
/// while the symmetric encryption key KMS mints by default serves the same request.
#[tokio::test]
async fn a_key_that_cannot_perform_encrypt_decrypt_is_refused() {
    let emulator = Emulator::new();

    // (case, the CreateKey request, the KeySpec and KeyUsage KMS must then report).
    let rows: &[(&str, Value, (&str, &str))] = &[
        (
            "an elliptic-curve signing key",
            json!({ "KeySpec": "ECC_NIST_P256", "KeyUsage": "SIGN_VERIFY" }),
            ("ECC_NIST_P256", "SIGN_VERIFY"),
        ),
        (
            "an RSA signing key",
            json!({ "KeySpec": "RSA_4096", "KeyUsage": "SIGN_VERIFY" }),
            ("RSA_4096", "SIGN_VERIFY"),
        ),
        (
            "a MAC key, symmetric but not an encryption key",
            json!({ "KeySpec": "HMAC_256", "KeyUsage": "GENERATE_VERIFY_MAC" }),
            ("HMAC_256", "GENERATE_VERIFY_MAC"),
        ),
        (
            "an asymmetric key whose usage is encryption",
            json!({ "KeySpec": "RSA_2048", "KeyUsage": "ENCRYPT_DECRYPT" }),
            ("RSA_2048", "ENCRYPT_DECRYPT"),
        ),
    ];

    for (case, create_key, (spec, usage)) in rows {
        let (key_id, key_arn) = emulator.key(case, create_key).await;
        let described = emulator
            .kms(case, "DescribeKey", &json!({ "KeyId": &key_id }))
            .await;
        let metadata = &described["KeyMetadata"];
        assert_eq!(
            (
                metadata["KeyState"].as_str(),
                metadata["KeySpec"].as_str(),
                metadata["KeyUsage"].as_str()
            ),
            (Some("Enabled"), Some(*spec), Some(*usage)),
            "case {case:?}: expected KMS to report an enabled {spec} / {usage} key, got \
             {described}"
        );

        let before = emulator.listed_domain_ids().await;
        let (status, answered) = emulator
            .create_domain(&json!({
                "name": format!("clinic-{}", key_id),
                "kmsKeyArn": &key_arn,
            }))
            .await;
        assert_refused(
            case,
            status,
            &answered,
            &key_cannot_encrypt_message(&key_arn),
            &[],
        );
        assert_eq!(
            emulator.listed_domain_ids().await,
            before,
            "case {case:?}: a refused create must persist no domain"
        );
    }

    // The other side of the rule: the symmetric encryption key KMS mints by default serves the
    // create, and the domain it made names that key.
    let case = "a symmetric encryption key";
    let (_, key_arn) = emulator.key(case, &json!({})).await;
    let (status, created) = emulator
        .create_domain(&json!({ "name": "clinic-symmetric", "kmsKeyArn": &key_arn }))
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected the create served, got {status} with {created}"
    );
    assert_eq!(
        created["encryptionContext"],
        json!({ "encryptionType": "CUSTOMER_MANAGED_KEY", "kmsKeyArn": &key_arn }),
        "case {case:?}: the created domain must report the key it was created under, got \
         {created}"
    );
}

/// RULE 3: every refusal of a value this create carries in its BODY is the one fixed sentence,
/// naming neither the member, nor the value, nor the expression the member declares.
#[tokio::test]
async fn a_refused_create_body_is_one_fixed_sentence() {
    let emulator = Emulator::new();

    // A key KMS really holds, so the alias rows below name a real key through a form the
    // member's pattern does not admit rather than a value nothing resolves.
    let (key_id, key_arn) = emulator.key("the subject key", &json!({})).await;
    let alias_name = "alias/clinic-managed";
    emulator
        .kms(
            "the subject key",
            "CreateAlias",
            &json!({ "AliasName": alias_name, "TargetKeyId": &key_id }),
        )
        .await;
    let alias_arn = key_arn.replace(&format!("key/{key_id}"), alias_name);
    let uppercase_key_arn = key_arn.replace(&key_id, &key_id.to_uppercase());

    // (case, the body, the values the refusal must disclose nothing of). Every row breaks a
    // requirement of a member bound to the request BODY — which is every member this operation
    // takes.
    let over_long_name = "n".repeat(65);
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "a key ALIAS ARN, which the member's pattern excludes",
            json!({ "name": "clinic-alias", "kmsKeyArn": &alias_arn }),
            vec![alias_arn.clone()],
        ),
        (
            "a bare key id rather than a key ARN",
            json!({ "name": "clinic-key-id", "kmsKeyArn": &key_id }),
            vec![key_id.clone()],
        ),
        (
            "a key ARN whose key id is upper case",
            json!({ "name": "clinic-upper", "kmsKeyArn": &uppercase_key_arn }),
            vec![uppercase_key_arn.clone()],
        ),
        (
            "an ARN of another service altogether",
            json!({ "name": "clinic-other", "kmsKeyArn": "arn:aws:s3:::clinic-bucket" }),
            vec!["clinic-bucket".to_string()],
        ),
        (
            "a key ARN whose account is not twelve digits",
            json!({
                "name": "clinic-account",
                "kmsKeyArn": format!("arn:aws:kms:{REGION}:12345:key/{key_id}"),
            }),
            vec!["12345".to_string()],
        ),
        (
            "the required name left out",
            json!({ "kmsKeyArn": &key_arn }),
            Vec::new(),
        ),
        (
            "a name below its modelled length",
            json!({ "name": "", "kmsKeyArn": &key_arn }),
            Vec::new(),
        ),
        (
            "a name one past its modelled length",
            json!({ "name": &over_long_name, "kmsKeyArn": &key_arn }),
            vec![over_long_name.clone()],
        ),
        (
            "a nested web-app configuration missing a member it requires",
            json!({
                "name": "clinic-web-app",
                "webAppSetupConfiguration": { "idcInstanceId": "ssoins-1234567890abcdef" },
            }),
            vec!["ssoins-1234567890abcdef".to_string()],
        ),
    ];

    let before = emulator.listed_domain_ids().await;
    for (case, body, disclosed) in &rows {
        let (status, answered) = emulator.create_domain(body).await;
        let mut withheld: Vec<&str> = disclosed.iter().map(String::as_str).collect();
        // Never the member a body refusal is about, and never the expression a member declares.
        withheld.extend([
            "kmsKeyArn",
            "name",
            "webAppSetupConfiguration",
            "idcInstanceId",
            "arn:aws:kms:",
            "[a-f0-9-]",
        ]);
        assert_refused(
            case,
            status,
            &answered,
            REQUEST_VALIDATION_FAILED_MESSAGE,
            &withheld,
        );
    }
    assert_eq!(
        emulator.listed_domain_ids().await,
        before,
        "a refused create must persist no domain"
    );

    // The other side of the rule: the same create with the key's own ARN is served and names it.
    let (status, created) = emulator
        .create_domain(&json!({ "name": "clinic-key-arn", "kmsKeyArn": &key_arn }))
        .await;
    assert_eq!(
        status, 201,
        "case \"the key's own ARN\": expected the create served, got {status} with {created}"
    );
    assert_eq!(
        created["kmsKeyArn"].as_str(),
        Some(key_arn.as_str()),
        "case \"the key's own ARN\": the created domain must name that key, got {created}"
    );
}
