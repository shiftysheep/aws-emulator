// SPDX-License-Identifier: CC0-1.0

//! WHICH CLASS and WHICH SENTENCE each resource family of this control plane answers a refusal
//! of the CUSTOMER MANAGED key a request named in, driven end to end over the wire path with
//! AWS KMS mounted beside it.
//!
//! THE RULE UNDER TEST: one gate answers what a caller-supplied key IS and who may use it, and
//! it answers facts — the key is not there, no data key can be drawn from it, it is in a state
//! that admits no cryptographic use, or no authority in force reaches it. The class a caller is
//! answered in and the sentence it reads belong to the OPERATION that took the key, and the
//! families of this control plane do not agree:
//!
//! * a GATEWAY relays the key service's OWN reason for a key the key service itself would not
//!   perform the operation with, as the access denial, so an operator holding several keys reads
//!   which key was refused and why;
//! * the POLICY plane words one fixed sentence per class, naming no per-run value, and ONE
//!   sentence for every key its policies cannot be unwrapped under — which a full listing of
//!   policies wraps in its own, pointing the caller at the summary listing that carries nothing
//!   the key wraps;
//! * the PAYMENTS plane answers every one of them as the access denial, naming the key spec it
//!   requires beside the one it was given, and words the create-time and the update-time denial
//!   as two distinct sentences;
//! * and a refusal of a key ROTATION names the key that withheld the operation, so a caller
//!   reading the leading clause can tell an old-key denial from a new-key one.
//!
//! The tables span what the rule generalises over: the FAULT (a key this account holds none of,
//! a key pair under each of two usages, a key its owner disabled, a key whose deletion is
//! scheduled, a key policy that denies the caller) and, across the tables, the FAMILY that took
//! the key. Each row is driven through the wire path, with KMS on the SAME shared engine, so the
//! key the gate asks about is one that service itself holds.
//!
//! `tests/all/customer_managed_key_admission.rs` pins the gate's own judgement — which keys are
//! admitted at all — for the families that state the gate's own wording; this suite pins what
//! each family that words its own SAYS.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// The role a gateway and a payment manager of this suite name. `roleArn` is `@required` on
/// both and is not what any row is about.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentCoreKeyedRole";

/// How long a wait for a clock-owed transition may take before the test gives up. Far longer
/// than the span the service gives one, so a loaded host cannot fail a row; every wait below
/// waits for the CONDITION, never for a span to pass.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// `PaymentManagerStatus`'s settled member (`smithy_query(query="shape",
/// shape="PaymentManagerStatus")`).
const MANAGER_STATUS_READY: &str = "READY";

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// One top-level string member of the body, empty when it carries none.
    fn text(&self, member: &str) -> String {
        self.body[member].as_str().unwrap_or_default().to_string()
    }

    /// The error code `restJson1` puts in `__type`.
    fn code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The status, the error code and the message together: what every refusal row asserts on.
    fn refusal(&self) -> (u16, String, String) {
        (self.status, self.code(), self.text("message"))
    }
}

/// This service and AWS KMS over one shared engine, the shape `core/router/src/lib.rs` mounts
/// them in.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// One `restJson1` request of this service, signed for [`REGION`].
    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", authorization("bedrock-agentcore"))
            .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let response = self
            .router
            .dispatch(request.body(payload).expect("a well-formed request"))
            .await;
        Answer {
            status: response.status().as_u16(),
            body: parsed(response.body()),
        }
    }

    /// One awsJson1_1 call to the emulator's own KMS.
    async fn kms(&self, operation: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("authorization", authorization("kms"))
            .header("host", "kms.us-east-1.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("TrentService.{operation}"))
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: parsed(response.body()),
        }
    }

    /// The key one row names: created as `created` says, then put in the state `after` names —
    /// and the ARN of a key this account holds none of for a row that names no key at all.
    async fn key_for(&self, case: &str, created: Option<&Value>, after: Option<&str>) -> String {
        let Some(created) = created else {
            return absent_key_arn();
        };
        let answered = self.kms("CreateKey", created).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: KMS must create the key, got {} ({})",
            answered.status, answered.body
        );
        let metadata = &answered.body["KeyMetadata"];
        let key_id = metadata["KeyId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the created key reports an id"))
            .to_string();
        let key_arn = metadata["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the created key reports an ARN"))
            .to_string();
        if let Some(operation) = after {
            let body = match operation {
                "ScheduleKeyDeletion" => json!({"KeyId": key_id, "PendingWindowInDays": 7}),
                _ => json!({"KeyId": key_id}),
            };
            let answered = self.kms(operation, &body).await;
            assert_eq!(
                answered.status, 200,
                "case {case:?}: KMS must perform {operation}, got {} ({})",
                answered.status, answered.body
            );
        }
        key_arn
    }

    /// Write `policy` onto the key `key_arn`, which is how a fence is raised and lowered.
    async fn put_key_policy(&self, case: &str, key_arn: &str, policy: &str) {
        let written = self
            .kms(
                "PutKeyPolicy",
                &json!({
                    "KeyId": key_arn,
                    "PolicyName": "default",
                    "Policy": policy,
                    "BypassPolicyLockoutSafetyCheck": true,
                }),
            )
            .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: KMS must write the key policy, got {} ({})",
            written.status, written.body
        );
    }

    /// `CreateGateway` under `kms_key_arn`. `NONE` is the one `authorizerType` that carries no
    /// configuration of its own, so nothing but the key is under test.
    async fn create_gateway(&self, name: &str, kms_key_arn: &str) -> Answer {
        self.call(
            "POST",
            "/gateways/",
            Some(&json!({
                "name": name,
                "roleArn": ROLE_ARN,
                "authorizerType": "NONE",
                "kmsKeyArn": kms_key_arn,
            })),
        )
        .await
    }

    /// `CreatePolicyEngine` under `encryption_key_arn`.
    async fn create_policy_engine(&self, name: &str, encryption_key_arn: &str) -> Answer {
        self.call(
            "POST",
            "/policy-engines",
            Some(&json!({"name": name, "encryptionKeyArn": encryption_key_arn})),
        )
        .await
    }

    /// `CreatePaymentManager`, under `kms_key_arn` when one is named.
    async fn create_manager(&self, name: &str, kms_key_arn: Option<&str>) -> Answer {
        let mut body = json!({
            "name": name,
            "authorizerType": "AWS_IAM",
            "roleArn": ROLE_ARN,
        });
        if let Some(kms_key_arn) = kms_key_arn {
            body["kmsKeyArn"] = json!(kms_key_arn);
        }
        self.call("POST", "/payments/managers", Some(&body)).await
    }

    /// `UpdatePaymentManager`, naming `kms_key_arn`.
    async fn update_manager(&self, payment_manager_id: &str, kms_key_arn: &str) -> Answer {
        self.call(
            "PATCH",
            &format!("/payments/managers/{payment_manager_id}"),
            Some(&json!({"kmsKeyArn": kms_key_arn})),
        )
        .await
    }

    /// Read the manager again until it reports `wanted`, or the generous [`POLL_DEADLINE`]
    /// passes: the transition is owed by the clock, so this waits for the CONDITION rather than
    /// for a span.
    async fn wait_until_manager_status(&self, case: &str, id: &str, wanted: &str) {
        let deadline = std::time::Instant::now() + POLL_DEADLINE;
        loop {
            let read = self
                .call("GET", &format!("/payments/managers/{id}"), None)
                .await;
            if read.text("status") == wanted {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: the manager never reported {wanted}, got {} ({})",
                read.status,
                read.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// The SigV4 credential scope every request carries: signing is not the subject here, but the
/// scope is what names the Region.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

fn parsed(body: &[u8]) -> Value {
    if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).unwrap_or(Value::Null)
    }
}

/// The account whose principals a key policy of this emulator names.
fn account_root_arn() -> String {
    format!("arn:aws:iam::{}:root", engine::emulator_account_id())
}

/// The statement every key policy here carries: the account's own root governs the key, which
/// is what a key created with the default policy says.
fn account_statement() -> Value {
    json!({
        "Sid": "EnableIAMUserPermissions",
        "Effect": "Allow",
        "Principal": {"AWS": account_root_arn()},
        "Action": "kms:*",
        "Resource": "*",
    })
}

/// A key policy: the account statement, plus whatever `statements` the row adds.
fn policy(statements: Vec<Value>) -> String {
    let mut all = vec![account_statement()];
    all.extend(statements);
    json!({"Version": "2012-10-17", "Statement": all}).to_string()
}

/// A `Deny` of `action` for the account's own principals, which is how a key's owner fences
/// every identity of the account out of one operation.
fn deny(action: &str) -> Value {
    json!({
        "Sid": "BlockTheUse",
        "Effect": "Deny",
        "Principal": {"AWS": account_root_arn()},
        "Action": action,
        "Resource": "*",
    })
}

/// The `CreateKey` request for a symmetric encryption key the account governs.
fn symmetric_key() -> Value {
    json!({"Policy": policy(Vec::new()), "BypassPolicyLockoutSafetyCheck": true})
}

/// The `CreateKey` request for a key PAIR of `key_spec` under `key_usage`.
fn key_pair(key_spec: &str, key_usage: &str) -> Value {
    json!({
        "KeySpec": key_spec,
        "KeyUsage": key_usage,
        "Policy": policy(Vec::new()),
        "BypassPolicyLockoutSafetyCheck": true,
    })
}

/// A key ARN of this account and Region that names NO key: the id is a well-formed key id KMS
/// never issued here.
fn absent_key_arn() -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:key/00000000-1111-2222-3333-444444444444",
        engine::emulator_account_id()
    )
}

/// How this control plane states a key identifier it holds no key for, for the families that
/// state the gate's own wording for that fact.
fn gate_key_not_found(key_arn: &str) -> String {
    format!("The KMS key was not found: {key_arn} does not exist")
}

/// One fault a row puts a key in: how the key is made, and what is done to it afterwards.
struct Fault {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The `CreateKey` request the row's key is made from, and `None` for a row that names a
    /// key this account holds none of.
    created: Option<Value>,
    /// The `DisableKey`/`ScheduleKeyDeletion` the row performs on the key after creating it.
    after: Option<&'static str>,
    /// The key policy the row writes onto the key once it exists.
    fenced_by: Option<&'static str>,
}

impl Fault {
    fn new(case: &'static str, created: Option<Value>) -> Self {
        Self {
            case,
            created,
            after: None,
            fenced_by: None,
        }
    }

    fn after(mut self, operation: &'static str) -> Self {
        self.after = Some(operation);
        self
    }

    fn fenced_by(mut self, action: &'static str) -> Self {
        self.fenced_by = Some(action);
        self
    }

    /// The key this fault names, made and put in the state the fault describes.
    async fn key(&self, aws: &Emulator) -> String {
        let key_arn = aws.key_for(self.case, self.created.as_ref(), self.after).await;
        if let Some(action) = self.fenced_by {
            aws.put_key_policy(self.case, &key_arn, &policy(vec![deny(action)]))
                .await;
        }
        key_arn
    }
}

/// RULE: a gateway refuses a key the key service itself would not draw a data key from with the
/// access denial, carrying the key service's own reason — which names the key and says what is
/// wrong with it — and states this control plane's own wording only for a fault the key service
/// words no such reason for.
///
/// The rows differ along the fault: two key states that admit no use, a key pair under each of
/// the two usages a data-key draw is refused for, a key this account holds none of, and a key
/// whose own policy denies the draw. The admitted row is there so the table says which keys are
/// refused rather than that every key is.
#[tokio::test]
async fn a_gateway_relays_the_key_services_reason_for_a_key_it_will_not_use() {
    let aws = Emulator::new();
    // (the fault, the expected status, the expected code, the expected message as a function of
    //  the key the row named)
    #[allow(clippy::type_complexity)]
    let rows: Vec<(Fault, u16, &str, fn(&str) -> String)> = vec![
        (
            Fault::new("a symmetric key its owner disabled", Some(symmetric_key()))
                .after("DisableKey"),
            403,
            "AccessDeniedException",
            |key_arn| format!("{key_arn} is disabled."),
        ),
        (
            Fault::new(
                "a symmetric key whose deletion is scheduled",
                Some(symmetric_key()),
            )
            .after("ScheduleKeyDeletion"),
            403,
            "AccessDeniedException",
            |key_arn| format!("{key_arn} is pending deletion."),
        ),
        (
            Fault::new(
                "an elliptic-curve signing key pair",
                Some(key_pair("ECC_NIST_P256", "SIGN_VERIFY")),
            ),
            403,
            "AccessDeniedException",
            |key_arn| {
                format!("{key_arn} key usage is SIGN_VERIFY which is not valid for GenerateDataKey.")
            },
        ),
        (
            Fault::new(
                "an RSA key pair under the encryption usage",
                Some(key_pair("RSA_2048", "ENCRYPT_DECRYPT")),
            ),
            403,
            "AccessDeniedException",
            |_| "You cannot generate a data key with an asymmetric CMK".to_string(),
        ),
        (
            Fault::new("a key this account holds none of", None),
            400,
            "ValidationException",
            gate_key_not_found,
        ),
    ];

    for (index, (fault, status, code, message)) in rows.into_iter().enumerate() {
        let case = fault.case;
        let key_arn = fault.key(&aws).await;
        let answered = aws
            .create_gateway(&format!("keyedgw{index}"), &key_arn)
            .await;
        let expected = (status, code.to_string(), message(&key_arn));
        assert_eq!(
            answered.refusal(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?} ({})",
            answered.refusal(),
            answered.body
        );
    }

    // And a key the key service WOULD draw a data key from is admitted, so the table above says
    // which keys are refused rather than that a gateway refuses every key.
    let case = "an enabled symmetric key the account governs";
    let key_arn = Fault::new(case, Some(symmetric_key())).key(&aws).await;
    let created = aws.create_gateway("keyedgwok", &key_arn).await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: expected the create to be admitted, got {} ({})",
        created.status,
        created.body
    );
}

/// RULE: the policy plane words ONE fixed sentence per class, naming no per-run value: a key
/// identifier it holds no key for names the member to check, a key no data key can be drawn
/// from names the key spec it requires, and a key in a state that admits no use names the state
/// the key service reports it in beside the state it must be in — so a caller is told that
/// enabling the key makes the identical request succeed.
///
/// The rows differ along the fault, and the two unusable states differ along which state the
/// sentence names.
#[tokio::test]
async fn the_policy_plane_words_one_fixed_sentence_per_class() {
    let aws = Emulator::new();
    let rows: Vec<(Fault, u16, &str, &str)> = vec![
        (
            Fault::new("a key this account holds none of", None),
            400,
            "ValidationException",
            "The specified KMS key was not found. Verify the encryptionKeyArn is correct.",
        ),
        (
            Fault::new(
                "an RSA key pair under the encryption usage",
                Some(key_pair("RSA_2048", "ENCRYPT_DECRYPT")),
            ),
            400,
            "ValidationException",
            "KMS key must be symmetric (SYMMETRIC_DEFAULT)",
        ),
        (
            Fault::new(
                "an elliptic-curve signing key pair",
                Some(key_pair("ECC_NIST_P256", "SIGN_VERIFY")),
            ),
            400,
            "ValidationException",
            "KMS key must be symmetric (SYMMETRIC_DEFAULT)",
        ),
        (
            Fault::new("a symmetric key its owner disabled", Some(symmetric_key()))
                .after("DisableKey"),
            400,
            "ValidationException",
            "KMS key is in Disabled state, must be Enabled",
        ),
        (
            Fault::new(
                "a symmetric key whose deletion is scheduled",
                Some(symmetric_key()),
            )
            .after("ScheduleKeyDeletion"),
            400,
            "ValidationException",
            "KMS key is in PendingDeletion state, must be Enabled",
        ),
        (
            Fault::new("a key policy that denies the data-key draw", Some(symmetric_key()))
                .fenced_by("kms:GenerateDataKey"),
            403,
            "AccessDeniedException",
            "Access denied for the specified KMS key. Verify the key policy grants the required \
             permissions.",
        ),
        (
            Fault::new("a key policy that denies the grant this plane takes", Some(symmetric_key()))
                .fenced_by("kms:CreateGrant"),
            403,
            "AccessDeniedException",
            "Access denied for the specified KMS key. Verify the key policy grants the required \
             permissions.",
        ),
    ];

    for (index, (fault, status, code, message)) in rows.into_iter().enumerate() {
        let case = fault.case;
        let key_arn = fault.key(&aws).await;
        let answered = aws
            .create_policy_engine(&format!("Keyed_engine_{index}"), &key_arn)
            .await;
        let expected = (status, code.to_string(), message.to_string());
        assert_eq!(
            answered.refusal(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?} ({})",
            answered.refusal(),
            answered.body
        );
        assert!(
            !answered.text("message").contains(&key_arn),
            "case {case:?}: this plane names no key in its sentence, got {}",
            answered.body
        );
    }
}

/// RULE: the same one sentence answers every READ of what a policy engine's key wraps once the
/// key stops admitting the caller — and a full listing of its policies wraps that sentence in
/// its own, pointing the caller at the summary listing, which carries nothing the key wraps and
/// keeps being served. Lowering the fence serves the full read again, nothing about the engine
/// having changed.
#[tokio::test]
async fn a_key_that_stops_admitting_the_caller_fences_every_full_read_of_the_engine() {
    let case = "an engine whose key is fenced after it exists";
    let denial = "Access denied for the specified KMS key. Verify the key policy grants the \
                  required permissions.";
    let aws = Emulator::new();
    let key_arn = Fault::new(case, Some(symmetric_key())).key(&aws).await;
    let created = aws.create_policy_engine("Fenced_engine", &key_arn).await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: the engine must be created, got {} ({})",
        created.status, created.body
    );
    let policy_engine_id = created.text("policyEngineId");

    let served = aws
        .call("GET", &format!("/policy-engines/{policy_engine_id}"), None)
        .await;
    assert_eq!(
        (served.status, served.text("encryptionKeyArn")),
        (200, key_arn.clone()),
        "case {case:?}: the read must be served under a key that admits it, got {} ({})",
        served.status,
        served.body
    );

    aws.put_key_policy(case, &key_arn, &policy(vec![deny("kms:Decrypt")]))
        .await;

    let fenced = aws
        .call("GET", &format!("/policy-engines/{policy_engine_id}"), None)
        .await;
    assert_eq!(
        fenced.refusal(),
        (403, "AccessDeniedException".to_string(), denial.to_string()),
        "case {case:?}: the fenced read must carry this plane's own sentence, got {}",
        fenced.body
    );

    let listed = aws
        .call(
            "GET",
            &format!("/policy-engines/{policy_engine_id}/policies"),
            None,
        )
        .await;
    assert_eq!(
        listed.refusal(),
        (
            403,
            "AccessDeniedException".to_string(),
            format!(
                "Policies in the list cannot be decrypted, because the encryption key cannot be \
                 accessed: {denial}\nUse `ListPolicySummaries` instead to omit fields which \
                 potentially contain sensitive information."
            )
        ),
        "case {case:?}: the fenced listing must wrap this plane's own sentence, got {}",
        listed.body
    );

    // The two METADATA-ONLY reads carry nothing the key wraps, so the same fence leaves them
    // served: the summary listing the refusal above points the caller at, and the summary
    // listing of the engines themselves.
    let summaries = aws
        .call(
            "GET",
            &format!("/policy-engines/{policy_engine_id}/policy-summaries"),
            None,
        )
        .await;
    assert_eq!(
        summaries.status, 200,
        "case {case:?}: the summary listing must keep being served, got {} ({})",
        summaries.status, summaries.body
    );
    let engine_summaries = aws.call("GET", "/policy-engine-summaries", None).await;
    let summarised: Vec<String> = engine_summaries.body["policyEngines"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|row| row["policyEngineId"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        (engine_summaries.status, summarised.as_slice()),
        (200, [policy_engine_id.clone()].as_slice()),
        "case {case:?}: the engine summaries must keep reporting the engine, got {} ({})",
        engine_summaries.status,
        engine_summaries.body
    );

    aws.put_key_policy(case, &key_arn, &policy(Vec::new())).await;
    let served_again = aws
        .call("GET", &format!("/policy-engines/{policy_engine_id}"), None)
        .await;
    assert_eq!(
        (served_again.status, served_again.text("policyEngineId")),
        (200, policy_engine_id.clone()),
        "case {case:?}: lowering the fence must serve the read again, got {} ({})",
        served_again.status,
        served_again.body
    );
}

/// RULE: the payments plane answers a key it cannot use as the access denial whatever the fault,
/// naming the key spec it requires beside the spec the named key holds for a key no data key can
/// be drawn from, and naming the key and the kinds of policy that withhold it — in the wording of
/// the CALL the key was named in — for a key no authority reaches.
///
/// The rows differ along the fault (two key specs, and a key policy that denies the draw) and
/// along which call named the key: the create, and an update that points a keyless manager at
/// one.
#[tokio::test]
async fn the_payments_plane_names_the_spec_it_requires_and_the_call_that_asked() {
    let aws = Emulator::new();
    // (the fault, the sentence the create answers, the sentence the update answers)
    let rows: Vec<(Fault, String, String)> = vec![
        (
            Fault::new(
                "an RSA key pair under the encryption usage",
                Some(key_pair("RSA_2048", "ENCRYPT_DECRYPT")),
            ),
            "KMS key must use SYMMETRIC_DEFAULT key spec. Found: RSA_2048".to_string(),
            "KMS key must use SYMMETRIC_DEFAULT key spec. Found: RSA_2048".to_string(),
        ),
        (
            Fault::new(
                "an elliptic-curve signing key pair",
                Some(key_pair("ECC_NIST_P384", "SIGN_VERIFY")),
            ),
            "KMS key must use SYMMETRIC_DEFAULT key spec. Found: ECC_NIST_P384".to_string(),
            "KMS key must use SYMMETRIC_DEFAULT key spec. Found: ECC_NIST_P384".to_string(),
        ),
        (
            Fault::new(
                "a key policy that denies the data-key draw",
                Some(symmetric_key()),
            )
            .fenced_by("kms:GenerateDataKey"),
            "Cannot access or validate KMS key: {key} A policy, such as a key policy, a resource \
             control policy (RCP) or a service control policy (SCP), explicitly denied access."
                .to_string(),
            "Caller does not have required KMS permissions on key: {key} A policy, such as a key \
             policy, a resource control policy (RCP) or a service control policy (SCP), \
             explicitly denied access."
                .to_string(),
        ),
    ];

    for (index, (fault, on_create, on_update)) in rows.into_iter().enumerate() {
        let case = fault.case;
        let key_arn = fault.key(&aws).await;

        let created = aws
            .create_manager(&format!("keyedManager{index}"), Some(&key_arn))
            .await;
        let expected = (
            403,
            "AccessDeniedException".to_string(),
            on_create.replace("{key}", &key_arn),
        );
        assert_eq!(
            created.refusal(),
            expected,
            "case {case:?}: expected the create to answer {expected:?}, got {:?} ({})",
            created.refusal(),
            created.body
        );

        // The same key named by an UPDATE of a manager that carries none: the manager is there,
        // so the plane words the denial as the caller's missing permission on it rather than as
        // a key it could not access at all.
        let keyless = aws
            .create_manager(&format!("keylessManager{index}"), None)
            .await;
        assert_eq!(
            keyless.status, 202,
            "case {case:?}: the keyless manager must be created, got {} ({})",
            keyless.status, keyless.body
        );
        let id = keyless.text("paymentManagerId");
        aws.wait_until_manager_status(case, &id, MANAGER_STATUS_READY)
            .await;
        let updated = aws.update_manager(&id, &key_arn).await;
        let expected = (
            403,
            "AccessDeniedException".to_string(),
            on_update.replace("{key}", &key_arn),
        );
        assert_eq!(
            updated.refusal(),
            expected,
            "case {case:?}: expected the update to answer {expected:?}, got {:?} ({})",
            updated.refusal(),
            updated.body
        );
    }
}

/// RULE: a refusal of a key ROTATION names the key that WITHHELD the operation — the key the
/// rotation is moving off, when that key no longer admits the decryption re-wrapping its
/// material performs — so a caller reading the clause ahead of what the key service stated can
/// tell an old-key denial from a new-key one, and the resource keeps the key it was under.
#[tokio::test]
async fn a_refused_rotation_names_the_key_that_withheld_it() {
    let case = "an evaluator rotated off a key that no longer admits the unwrap";
    let aws = Emulator::new();
    let old_key_arn = Fault::new(case, Some(symmetric_key())).key(&aws).await;
    let new_key_arn = Fault::new(case, Some(symmetric_key())).key(&aws).await;

    let created = aws
        .call(
            "POST",
            "/evaluators/create",
            Some(&json!({
                "evaluatorName": "rotatedJudge",
                "evaluatorConfig": {"llmAsAJudge": {
                    "instructions": "Rate the agent's answer given {context}.",
                    "ratingScale": {"numerical": [
                        {"definition": "the answer is wrong", "value": 1.0, "label": "poor"},
                        {"definition": "the answer is right", "value": 3.0, "label": "good"}
                    ]},
                    "modelConfig": {"bedrockEvaluatorModelConfig": {
                        "modelId": "anthropic.claude-3-sonnet"
                    }}
                }},
                "level": "SESSION",
                "kmsKeyArn": old_key_arn,
            })),
        )
        .await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: the evaluator must be created under its key, got {} ({})",
        created.status,
        created.body
    );
    let evaluator_id = created.text("evaluatorId");

    // The OLD key stops admitting the unwrap the re-wrap performs, which is what makes it the
    // key that withholds the rotation; the new key admits everything.
    aws.put_key_policy(case, &old_key_arn, &policy(vec![deny("kms:Decrypt")]))
        .await;

    let refused = aws
        .call(
            "PUT",
            &format!("/evaluators/{evaluator_id}"),
            Some(&json!({"kmsKeyArn": new_key_arn})),
        )
        .await;
    let message = refused.text("message");
    let lead = message
        .split_once(" User: ")
        .map_or(message.clone(), |(lead, _)| lead.to_string());
    assert_eq!(
        (refused.status, refused.code(), lead.as_str()),
        (
            403,
            "AccessDeniedException".to_string(),
            format!("The caller does not have permission to use the KMS key: {old_key_arn}.")
                .as_str()
        ),
        "case {case:?}: expected the refusal to name the key it is moving off, got {}",
        refused.body
    );
    assert!(
        !lead.contains(&new_key_arn),
        "case {case:?}: the leading clause names the key that withheld the rotation and not the \
         one the request asked for, got {lead:?}"
    );

    // Nothing moved: with the fence lowered again, the evaluator still reports the key it was
    // created under, so the refused rotation left it exactly as it was.
    aws.put_key_policy(case, &old_key_arn, &policy(Vec::new()))
        .await;
    let read = aws
        .call("GET", &format!("/evaluators/{evaluator_id}"), None)
        .await;
    assert_eq!(
        (read.status, read.text("kmsKeyArn")),
        (200, old_key_arn.clone()),
        "case {case:?}: a refused rotation leaves the evaluator under its own key, got {} ({})",
        read.status,
        read.body
    );
}
