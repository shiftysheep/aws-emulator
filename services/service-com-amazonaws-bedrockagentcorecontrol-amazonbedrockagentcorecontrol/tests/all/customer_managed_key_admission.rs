// SPDX-License-Identifier: CC0-1.0

//! Which CUSTOMER MANAGED key this control plane admits for a resource it encrypts, driven
//! end to end over the wire path with AWS KMS mounted beside it.
//!
//! THE RULE UNDER TEST: a create that names a key of the caller's is conditioned on what KMS
//! says about that key and on the authorities in force on it. The key has to EXIST, be a
//! SYMMETRIC ENCRYPTION key — envelope encryption asks it for a data key, which no key pair
//! and no key reserved for another cryptographic use can produce — and be in a STATE that
//! admits a cryptographic operation; each of those is a member of the request failing
//! validation (HTTP 400). Beyond that, the key's own POLICY has to admit the operation for
//! the identities the use is made for, or for this service's own service principal; a policy
//! that denies them is the modelled access denial (HTTP 403), whose message head names the
//! key and whose remainder relays what the key service said. And the same authorization
//! decides a READ that reports what the key wraps, so a key policy written after the resource
//! exists fences later reads of it while a listing — which reports nothing the key wraps —
//! keeps listing it.
//!
//! The rows span what the rule generalises over: whether the key EXISTS at all, its SPEC
//! (symmetric, an RSA key pair, an elliptic-curve key pair, an HMAC key — the last testing the
//! USAGE half rather than the spec half, and neither cited by the report this suite is
//! written for), its STATE (enabled, disabled, pending deletion) and what its POLICY says
//! (the account's own governance, an explicit deny of the data-key draw, a deny of another
//! action entirely).
//!
//! Beside the table, the suite pins the two halves a table cannot: that a key policy written
//! AFTER a bundle exists fences the read of it and not the listing, and that a policy engine
//! created on a customer managed key holds a KMS grant scoped to that engine which its
//! deletion retires — read back through `kms:ListGrants`, the key owner's own audit.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised, with KMS on the SAME engine, so
//! the key the gate asks about is one that service itself holds. Every wait polls for the
//! CONDITION it is about until it holds or a generous deadline passes, so nothing here depends
//! on how fast the host runs.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// How long a wait for a clock-owed transition may take before the test gives up. Far longer
/// than the span the service gives one, so a loaded host cannot fail a row.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The service principal a key policy written for Bedrock AgentCore names, which is also the
/// grantee of every grant a policy engine holds on its key.
const AGENTCORE_SERVICE_PRINCIPAL: &str = "bedrock-agentcore.amazonaws.com";

/// How many grants a policy engine takes on its key: one per holder of the key for that
/// engine, which is what `kms:ListGrants` reports to the key's owner.
const POLICY_ENGINE_GRANTS: usize = 2;

/// The encryption-context entry each of those grants is bound to, which is the entry the
/// engine's own cryptographic operations carry its ARN in. Written out rather than read off
/// the crate, so the expectation pins the name a key's owner reads.
const POLICY_ENGINE_CONTEXT_KEY: &str = "aws:bedrock-agentcore-policy:policy-engine-arn";

// The operations each of those grants permits, read off the crate so the expectation is the
// one set the handler takes them for.
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::state::POLICY_ENGINE_GRANT_OPERATIONS;

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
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

    /// Create one key from `request` and answer `(key id, key ARN)`.
    async fn created_key(&self, case: &str, request: &Value) -> (String, String) {
        let created = self.kms("CreateKey", request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: KMS must create the key, got {} ({})",
            created.status, created.body
        );
        let metadata = &created.body["KeyMetadata"];
        (
            metadata["KeyId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the created key reports an id"))
                .to_string(),
            metadata["Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the created key reports an ARN"))
                .to_string(),
        )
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

    /// `CreateConfigurationBundle` under `kms_key_arn`, when one is named.
    async fn create_bundle(&self, name: &str, kms_key_arn: Option<&str>) -> Answer {
        let mut body = json!({
            "bundleName": name,
            "components": {"assistant": {"configuration": {"temperature": 0}}},
        });
        if let Some(kms_key_arn) = kms_key_arn {
            body["kmsKeyArn"] = json!(kms_key_arn);
        }
        self.call("POST", "/configuration-bundles/create", Some(&body))
            .await
    }

    /// `GetConfigurationBundle`, which reports what the bundle's key wraps.
    async fn get_bundle(&self, bundle_id: &str) -> Answer {
        self.call(
            "GET",
            &format!("/configuration-bundles/{bundle_id}"),
            None,
        )
        .await
    }

    /// `ListConfigurationBundles`, which reports nothing the key wraps.
    async fn list_bundles(&self) -> Answer {
        self.call("POST", "/configuration-bundles", Some(&json!({})))
            .await
    }

    /// The grants KMS holds on `key_arn`, as its owner audits them.
    async fn list_grants(&self, case: &str, key_arn: &str) -> Vec<Value> {
        let listed = self.kms("ListGrants", &json!({"KeyId": key_arn})).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: KMS must list the key's grants, got {} ({})",
            listed.status, listed.body
        );
        listed.body["Grants"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// The grantees of every grant KMS holds on `key_arn`.
    async fn grantees(&self, case: &str, key_arn: &str) -> Vec<String> {
        self.list_grants(case, key_arn)
            .await
            .iter()
            .filter_map(|grant| {
                grant
                    .get("GranteePrincipal")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect()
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

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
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
        "Sid": "BlockTheDraw",
        "Effect": "Deny",
        "Principal": {"AWS": account_root_arn()},
        "Action": action,
        "Resource": "*",
    })
}

/// A key ARN of this account and Region that names NO key, for the row whose key does not
/// exist: the id is a well-formed key id KMS never issued here.
fn absent_key_arn() -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:key/00000000-1111-2222-3333-444444444444",
        engine::emulator_account_id()
    )
}

/// The two sentences this control plane words a key it cannot wrap anything under with.
const ONLY_SYMMETRIC: &str = "Only symmetric KMS keys are supported";
const INVALID_STATE: &str = "The specified KMS key is in an invalid state";

/// What a row expects of the create.
enum Expected {
    /// The key is admitted: the bundle is created.
    Admitted,
    /// The key fails validation, with this sentence.
    Validation(&'static str),
    /// No authority reaches the key: the access denial, whose message head names the key.
    AccessDenied,
}

/// One row of the table: how the key is made, what is done to it afterwards, and what the
/// create then answers.
struct Row {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The `CreateKey` request the row's key is made from.
    created: Value,
    /// `DisableKey`/`ScheduleKeyDeletion` the row performs on the key after creating it.
    after: Option<&'static str>,
    /// What the create answers for that key.
    expected: Expected,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an enabled symmetric key the account governs",
            created: json!({"Policy": policy(Vec::new()), "BypassPolicyLockoutSafetyCheck": true}),
            after: None,
            expected: Expected::Admitted,
        },
        Row {
            case: "an RSA key pair",
            created: json!({
                "KeySpec": "RSA_2048",
                "KeyUsage": "SIGN_VERIFY",
                "Policy": policy(Vec::new()),
                "BypassPolicyLockoutSafetyCheck": true,
            }),
            after: None,
            expected: Expected::Validation(ONLY_SYMMETRIC),
        },
        Row {
            case: "an elliptic-curve key pair",
            created: json!({
                "KeySpec": "ECC_NIST_P256",
                "KeyUsage": "SIGN_VERIFY",
                "Policy": policy(Vec::new()),
                "BypassPolicyLockoutSafetyCheck": true,
            }),
            after: None,
            expected: Expected::Validation(ONLY_SYMMETRIC),
        },
        Row {
            case: "a symmetric HMAC key, which authenticates rather than encrypts",
            created: json!({
                "KeySpec": "HMAC_256",
                "KeyUsage": "GENERATE_VERIFY_MAC",
                "Policy": policy(Vec::new()),
                "BypassPolicyLockoutSafetyCheck": true,
            }),
            after: None,
            expected: Expected::Validation(ONLY_SYMMETRIC),
        },
        Row {
            case: "a symmetric key its owner disabled",
            created: json!({"Policy": policy(Vec::new()), "BypassPolicyLockoutSafetyCheck": true}),
            after: Some("DisableKey"),
            expected: Expected::Validation(INVALID_STATE),
        },
        Row {
            case: "a symmetric key whose deletion is scheduled",
            created: json!({"Policy": policy(Vec::new()), "BypassPolicyLockoutSafetyCheck": true}),
            after: Some("ScheduleKeyDeletion"),
            expected: Expected::Validation(INVALID_STATE),
        },
        Row {
            case: "a key policy that denies the data-key draw",
            created: json!({
                "Policy": policy(vec![deny("kms:GenerateDataKey")]),
                "BypassPolicyLockoutSafetyCheck": true,
            }),
            after: None,
            expected: Expected::AccessDenied,
        },
        Row {
            case: "a key policy that denies an operation this use does not perform",
            created: json!({
                "Policy": policy(vec![deny("kms:ScheduleKeyDeletion")]),
                "BypassPolicyLockoutSafetyCheck": true,
            }),
            after: None,
            expected: Expected::Admitted,
        },
    ]
}

/// RULE: a create that names a customer managed key is admitted only for a key KMS holds,
/// that is a symmetric encryption key, that is in a state admitting a cryptographic operation
/// and whose own policy does not withhold the data-key draw from the identities the use is
/// made for — each failure answered in its own class, with the sentence of that class.
#[tokio::test]
async fn a_create_is_admitted_only_by_a_key_that_can_wrap_its_material() {
    let aws = Emulator::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let key_arn = {
            let (key_id, key_arn) = aws.created_key(case, &row.created).await;
            if let Some(operation) = row.after {
                let body = match operation {
                    "ScheduleKeyDeletion" => {
                        json!({"KeyId": key_id, "PendingWindowInDays": 7})
                    }
                    _ => json!({"KeyId": key_id}),
                };
                let answered = aws.kms(operation, &body).await;
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: KMS must perform {operation}, got {} ({})",
                    answered.status, answered.body
                );
            }
            key_arn
        };
        let name = format!("bundle_{index}");
        let answer = aws.create_bundle(&name, Some(&key_arn)).await;
        match row.expected {
            Expected::Admitted => assert_eq!(
                answer.status, 201,
                "case {case:?}: expected the create to be admitted, got {} ({})",
                answer.status, answer.body
            ),
            Expected::Validation(sentence) => assert_eq!(
                (
                    answer.status,
                    error_code(&answer.body),
                    text(&answer.body, "message")
                ),
                (
                    400,
                    "ValidationException".to_string(),
                    sentence.to_string()
                ),
                "case {case:?}: expected the validation refusal {sentence:?}, got {} ({})",
                answer.status,
                answer.body
            ),
            Expected::AccessDenied => {
                let message = text(&answer.body, "message");
                assert_eq!(
                    (answer.status, error_code(&answer.body)),
                    (403, "AccessDeniedException".to_string()),
                    "case {case:?}: expected the access denial, got {} ({})",
                    answer.status,
                    answer.body
                );
                let head = message
                    .split_once(" User: ")
                    .map_or(message.clone(), |(head, _)| head.to_string());
                assert_eq!(
                    head,
                    format!("The caller does not have permission to use the KMS key: {key_arn}."),
                    "case {case:?}: expected the denial to name the key, got {message:?}"
                );
            }
        }
    }
}

/// RULE: a key ARN this account and Region hold no key for fails the member that carried it,
/// naming the value the request supplied — the key could never be unwrapped again.
#[tokio::test]
async fn a_create_naming_no_key_of_this_account_is_refused() {
    let aws = Emulator::new();
    let key_arn = absent_key_arn();
    let answer = aws.create_bundle("bundle_absent", Some(&key_arn)).await;
    assert_eq!(
        (
            answer.status,
            error_code(&answer.body),
            text(&answer.body, "message")
        ),
        (
            400,
            "ValidationException".to_string(),
            format!("The KMS key was not found: {key_arn} does not exist"),
        ),
        "expected the not-found refusal for {key_arn}, got {} ({})",
        answer.status,
        answer.body
    );
}

/// RULE: the same authorization decides a READ that reports what the key wraps, so a key
/// policy written after the resource exists fences later reads of it — while a listing, which
/// reports nothing the key wraps, keeps listing the resource; and lowering the fence serves
/// the read again, nothing about the resource having changed.
#[tokio::test]
async fn a_key_policy_written_later_fences_the_read_and_not_the_listing() {
    let case = "a bundle whose key is fenced after it exists";
    let aws = Emulator::new();
    let (_, key_arn) = aws
        .created_key(
            case,
            &json!({"Policy": policy(Vec::new()), "BypassPolicyLockoutSafetyCheck": true}),
        )
        .await;
    let created = aws.create_bundle("bundle_fenced", Some(&key_arn)).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the bundle must be created, got {} ({})",
        created.status, created.body
    );
    let bundle_id = text(&created.body, "bundleId");

    let served = aws.get_bundle(&bundle_id).await;
    assert_eq!(
        (served.status, text(&served.body, "kmsKeyArn")),
        (200, key_arn.clone()),
        "case {case:?}: the read must be served under a key that admits it, got {} ({})",
        served.status,
        served.body
    );

    aws.put_key_policy(case, &key_arn, &policy(vec![deny("kms:Decrypt")]))
        .await;
    let fenced = aws.get_bundle(&bundle_id).await;
    assert_eq!(
        (fenced.status, error_code(&fenced.body)),
        (403, "AccessDeniedException".to_string()),
        "case {case:?}: the fenced read must be refused, got {} ({})",
        fenced.status,
        fenced.body
    );

    let listed = aws.list_bundles().await;
    let still_listed = listed.body["bundles"]
        .as_array()
        .is_some_and(|bundles| bundles.iter().any(|row| text(row, "bundleId") == bundle_id));
    assert!(
        still_listed,
        "case {case:?}: the listing must keep the bundle, got {}",
        listed.body
    );

    aws.put_key_policy(case, &key_arn, &policy(Vec::new())).await;
    let served_again = aws.get_bundle(&bundle_id).await;
    assert_eq!(
        (served_again.status, text(&served_again.body, "bundleId")),
        (200, bundle_id.clone()),
        "case {case:?}: lowering the fence must serve the read again, got {} ({})",
        served_again.status,
        served_again.body
    );
}

/// RULE: a policy engine created on a customer managed key holds a KMS grant per holder of
/// that key for it, each to this service's own service principal and each confined to that
/// engine — by the `SourceArn` the grant names and by the engine's own encryption context —
/// and deleting the engine retires every one of them, which is what a key's owner reads out
/// of `kms:ListGrants`.
#[tokio::test]
async fn a_policy_engine_holds_a_grant_on_its_key_until_it_is_deleted() {
    let case = "a policy engine on a customer managed key";
    let aws = Emulator::new();
    let (_, key_arn) = aws
        .created_key(
            case,
            &json!({"Policy": policy(Vec::new()), "BypassPolicyLockoutSafetyCheck": true}),
        )
        .await;
    assert!(
        aws.grantees(case, &key_arn).await.is_empty(),
        "case {case:?}: a key nothing was created on holds no grant yet"
    );

    let created = aws
        .call(
            "POST",
            "/policy-engines",
            Some(&json!({"name": "FencedEngine", "encryptionKeyArn": key_arn})),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: the engine must be created, got {} ({})",
        created.status, created.body
    );
    let policy_engine_id = text(&created.body, "policyEngineId");
    let policy_engine_arn = text(&created.body, "policyEngineArn");

    let grants = aws.list_grants(case, &key_arn).await;
    let held: Vec<&Value> = grants
        .iter()
        .filter(|grant| {
            grant.get("GranteePrincipal").and_then(Value::as_str)
                == Some(AGENTCORE_SERVICE_PRINCIPAL)
        })
        .collect();
    assert_eq!(
        held.len(),
        POLICY_ENGINE_GRANTS,
        "case {case:?}: the engine must hold {POLICY_ENGINE_GRANTS} grants to \
         {AGENTCORE_SERVICE_PRINCIPAL}, got {grants:?}"
    );
    for grant in &held {
        assert_eq!(
            grant["Constraints"]["SourceArn"].as_str(),
            Some(policy_engine_arn.as_str()),
            "case {case:?}: every grant must be confined to the engine it was taken for, got \
             {grant}"
        );
        assert_eq!(
            grant["Constraints"]["EncryptionContextSubset"],
            json!({ POLICY_ENGINE_CONTEXT_KEY: policy_engine_arn }),
            "case {case:?}: every grant must be bound to the engine's own encryption context, \
             got {grant}"
        );
        let mut operations: Vec<String> = grant["Operations"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|operation| operation.as_str().map(str::to_string))
            .collect();
        operations.sort();
        let mut expected = POLICY_ENGINE_GRANT_OPERATIONS.to_vec();
        expected.sort_unstable();
        assert_eq!(
            operations, expected,
            "case {case:?}: every grant must permit the operations the engine's key use needs, \
             got {grant}"
        );
    }

    let deleted = aws
        .call(
            "DELETE",
            &format!("/policy-engines/{policy_engine_id}"),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 202,
        "case {case:?}: the deletion must be accepted, got {} ({})",
        deleted.status, deleted.body
    );

    // The grant is withdrawn with the engine it was taken for: polled, because what the key's
    // owner audits is the key's own grant list and not this call's answer.
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let grantees = aws.grantees(case, &key_arn).await;
        if !grantees.contains(&AGENTCORE_SERVICE_PRINCIPAL.to_string()) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the grant was never retired, grantees {grantees:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
