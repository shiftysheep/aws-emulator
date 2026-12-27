// SPDX-License-Identifier: CC0-1.0

//! The CUSTOMER MANAGED KEY a memory's data is encrypted under, driven end to end over the
//! wire path with AWS KMS mounted beside the control plane.
//!
//! RULE: `encryptionKeyArn` is "the KMS key used to encrypt the memory data", so a memory
//! created under one is a resource this service has to envelope encrypt under that key. A
//! create naming such a key is therefore admitted only when AWS KMS reports a key those
//! operations can be performed with — a symmetric encryption key whose `KeyState` admits
//! cryptographic use — and it TAKES the grant that encryption needs on the key, naming the
//! memory it was taken for and this service's Regional service principal; a key that fails
//! either test refuses the create with the modelled `ValidationException` and leaves no
//! memory, and deleting the memory retires the grant again.
//!
//! The rows span what the rule generalises over: the KIND of key material (the symmetric
//! encryption key, RSA and elliptic-curve key pairs, a MAC key), what the key may be USED
//! for, the `KeyState` the key is in (enabled, disabled, pending deletion) and the move that
//! put it there, and the memory itself — two memories under two keys, and one under none.
//! Every key is a real key of the emulator's own KMS, minted through its own `CreateKey`, so
//! what this suite reads back is that service's own answer.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The service principal a grant written for this service names, in the Region the key lives
/// in: an AWS service principal is `<service>.amazonaws.com`, and the REGIONAL form
/// `<service>.<region>.amazonaws.com` names the service in ONE Region — which is the Region the
/// grant belongs to, since the memory and the key it is encrypted under both answer at that
/// Region's endpoint.
const AGENTCORE_PRINCIPAL: &str = "bedrock-agentcore.us-east-1.amazonaws.com";

/// The operations such a grant permits: what envelope encryption of the memory's data needs.
const GRANT_OPERATIONS: [&str; 2] = ["Decrypt", "GenerateDataKey"];

/// The encryption-context entry a cryptographic operation for a memory carries, which the
/// grant's own constraint confines the key to
/// (`crate::…::state::memory_encryption_key::MEMORY_ARN_CONTEXT_KEY`).
const MEMORY_ARN_CONTEXT_KEY: &str = "aws:bedrock-agentcore:memoryArn";

/// What this control plane answers a create whose key is not a symmetric encryption key, and
/// what it answers one whose key is in a state that admits no cryptographic operation: the whole,
/// fixed text of each class (`src/state/memory_encryption_key.rs`).
const ONLY_SYMMETRIC_KEYS_SUPPORTED: &str = "Only symmetric KMS keys are supported";
const KEY_IN_INVALID_STATE: &str = "The specified KMS key is in an invalid state";

/// The `KeySpec` of a symmetric encryption key, the one kind a data key can be drawn from
/// (source: the key service's `KeySpec` enum, `smithy_query(query="shape",shape="KeySpec")`).
const SYMMETRIC_DEFAULT: &str = "SYMMETRIC_DEFAULT";

/// The control plane with KMS beside it on one shared engine, so the key a create names is
/// judged against the keys that service really holds and the grant it takes is one that
/// service really minted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        engine,
    ));
    router
}

/// One request to this service's own wire path.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    );
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization)
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One request to the key service's own wire path.
async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/kms/aws4_request, \
         SignedHeaders=host, Signature=abc"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("authorization", authorization)
        .header("host", "kms.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One call on the key service that the setup of a row depends on: it must be served.
async fn kms_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = kms(router, operation, body).await;
    assert_eq!(
        status, 200,
        "setup {case:?}: expected the key service to serve {operation}, got {status} \
         ({answered})"
    );
    answered
}

/// Mint one key of the emulator's own KMS and answer its ARN, as the key service reports it.
async fn created_key(
    router: &MultiServiceRouter,
    case: &str,
    key_spec: &str,
    key_usage: &str,
) -> String {
    let created = kms_ok(
        router,
        case,
        "CreateKey",
        &json!({
            "Description": format!("the key {case} names"),
            "KeySpec": key_spec,
            "KeyUsage": key_usage,
        }),
    )
    .await;
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {case:?}: the created key reports an ARN, got {created}"))
        .to_string()
}

/// `CreateMemory`: `POST /memories/create`.
async fn create_memory(
    router: &MultiServiceRouter,
    name: &str,
    encryption_key_arn: Option<&str>,
) -> (u16, Value) {
    let mut body = json!({"name": name, "eventExpiryDuration": 30});
    if let Some(encryption_key_arn) = encryption_key_arn {
        body["encryptionKeyArn"] = json!(encryption_key_arn);
    }
    send(router, "POST", "/memories/create", Some(&body)).await
}

/// `DeleteMemory`: `DELETE /memories/{memoryId}/delete`.
async fn delete_memory(router: &MultiServiceRouter, memory_id: &str) -> (u16, Value) {
    send(
        router,
        "DELETE",
        &format!("/memories/{memory_id}/delete"),
        None,
    )
    .await
}

/// The memories this account holds, as `ListMemories` reports them.
async fn listed_memories(router: &MultiServiceRouter) -> Vec<Value> {
    let (status, listed) = send(router, "POST", "/memories/", Some(&json!({}))).await;
    assert_eq!(
        status, 200,
        "expected ListMemories to answer 200, got {status} ({listed})"
    );
    listed["memories"].as_array().cloned().unwrap_or_default()
}

/// The grants the key service holds on `key_arn`.
async fn listed_grants(router: &MultiServiceRouter, case: &str, key_arn: &str) -> Vec<Value> {
    let listed = kms_ok(router, case, "ListGrants", &json!({"KeyId": key_arn})).await;
    listed["Grants"].as_array().cloned().unwrap_or_default()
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

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// What a row expects of the create it drives.
#[derive(Clone, Copy)]
enum Outcome {
    /// The memory is created, and the key carries the grant it needs.
    Created,
    /// The create is refused with the fixed sentence of the class the key failed.
    Refused(&'static str),
}

/// One row of the table: a key of some kind, in some state, and what a create naming it must
/// answer.
struct Row {
    case: &'static str,
    /// The memory name the row creates under, unique so no row meets another's conflict.
    name: &'static str,
    key_spec: &'static str,
    key_usage: &'static str,
    /// The key-service operations that put the key in the state the row is about, each with
    /// the extra members that call carries beside `KeyId`.
    moves: &'static [(&'static str, &'static str)],
    outcome: Outcome,
}

/// RULE: a memory is created under a customer managed key only when AWS KMS reports a key its
/// envelope encryption could use — a symmetric encryption key whose state admits cryptographic
/// use — and every other key refuses the create with the operation's modelled validation error,
/// stating the fixed sentence of the class the key failed, and leaves no memory behind.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_usable_symmetric_encryption_key_encrypts_a_memory() {
    let rows: Vec<Row> = vec![
        Row {
            case: "the symmetric encryption key",
            name: "SymmetricKeyMemory",
            key_spec: SYMMETRIC_DEFAULT,
            key_usage: "ENCRYPT_DECRYPT",
            moves: &[],
            outcome: Outcome::Created,
        },
        Row {
            case: "a key its owner turned off",
            name: "DisabledKeyMemory",
            key_spec: SYMMETRIC_DEFAULT,
            key_usage: "ENCRYPT_DECRYPT",
            moves: &[("DisableKey", "{}")],
            outcome: Outcome::Refused(KEY_IN_INVALID_STATE),
        },
        Row {
            case: "a key whose deletion is scheduled",
            name: "PendingDeletionKeyMemory",
            key_spec: SYMMETRIC_DEFAULT,
            key_usage: "ENCRYPT_DECRYPT",
            moves: &[("ScheduleKeyDeletion", r#"{"PendingWindowInDays": 7}"#)],
            outcome: Outcome::Refused(KEY_IN_INVALID_STATE),
        },
        Row {
            case: "an RSA key pair, whose material no data key is drawn from",
            name: "RsaKeyMemory",
            key_spec: "RSA_2048",
            key_usage: "ENCRYPT_DECRYPT",
            moves: &[],
            outcome: Outcome::Refused(ONLY_SYMMETRIC_KEYS_SUPPORTED),
        },
        Row {
            case: "an elliptic-curve key pair",
            name: "EccKeyMemory",
            key_spec: "ECC_NIST_P384",
            key_usage: "SIGN_VERIFY",
            moves: &[],
            outcome: Outcome::Refused(ONLY_SYMMETRIC_KEYS_SUPPORTED),
        },
        Row {
            case: "a MAC key, which is symmetric but authenticates rather than encrypts",
            name: "HmacKeyMemory",
            key_spec: "HMAC_256",
            key_usage: "GENERATE_VERIFY_MAC",
            moves: &[],
            outcome: Outcome::Refused(ONLY_SYMMETRIC_KEYS_SUPPORTED),
        },
    ];

    let router = router();
    for row in rows {
        let key_arn = created_key(&router, row.case, row.key_spec, row.key_usage).await;
        for (operation, members) in row.moves {
            let mut body: Value = serde_json::from_str(members).expect("the row's members parse");
            body["KeyId"] = json!(&key_arn);
            kms_ok(&router, row.case, operation, &body).await;
        }

        let held_before = listed_memories(&router).await.len();
        let (status, answered) = create_memory(&router, row.name, Some(&key_arn)).await;
        match row.outcome {
            Outcome::Created => {
                assert_eq!(
                    status, 202,
                    "case {:?}: expected HTTP 202 from CreateMemory, got {status} ({answered})",
                    row.case
                );
                assert_eq!(
                    answered["memory"]["encryptionKeyArn"].as_str(),
                    Some(key_arn.as_str()),
                    "case {:?}: expected the memory to report its key, got {answered}",
                    row.case
                );
                assert_eq!(
                    listed_memories(&router).await.len(),
                    held_before + 1,
                    "case {:?}: expected the created memory to be held",
                    row.case
                );
            }
            Outcome::Refused(expected) => {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (400, "ValidationException"),
                    "case {:?}: expected HTTP 400 ValidationException, got {status} ({answered})",
                    row.case
                );
                assert_eq!(
                    text(&answered, "message"),
                    expected,
                    "case {:?}: expected the message {expected:?}, got {answered}",
                    row.case
                );
                assert_eq!(
                    listed_memories(&router).await.len(),
                    held_before,
                    "case {:?}: a refused create must hold no memory",
                    row.case
                );
                // Nothing was written, so the name the refused create asked for is still
                // free: a second create under a key that CAN serve it is accepted.
                let usable = created_key(
                    &router,
                    row.case,
                    SYMMETRIC_DEFAULT,
                    "ENCRYPT_DECRYPT",
                )
                .await;
                let (retried, answered) = create_memory(&router, row.name, Some(&usable)).await;
                assert_eq!(
                    retried, 202,
                    "case {:?}: expected the name to still be free, got {retried} ({answered})",
                    row.case
                );
            }
        }
    }
}

/// RULE: the gate is the state the key service holds the key in AT THE TIME OF THE CALL, so a
/// create refused for a key its owner turned off is served once that owner turns it back on —
/// the same memory name, the same key, nothing else changed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_disabled_key_is_refused_until_its_owner_enables_it() {
    let router = router();
    let case = "a key disabled and then enabled again";
    let key_arn = created_key(&router, case, SYMMETRIC_DEFAULT, "ENCRYPT_DECRYPT").await;
    kms_ok(&router, case, "DisableKey", &json!({"KeyId": &key_arn})).await;

    let (status, answered) = create_memory(&router, "EnabledLaterMemory", Some(&key_arn)).await;
    assert_eq!(
        (
            status,
            error_code(&answered).as_str(),
            text(&answered, "message").as_str()
        ),
        (400, "ValidationException", KEY_IN_INVALID_STATE),
        "case {case:?}: expected the disabled key to be refused, got {status} ({answered})"
    );
    assert!(
        listed_memories(&router).await.is_empty(),
        "case {case:?}: a refused create must hold no memory"
    );
    assert!(
        listed_grants(&router, case, &key_arn).await.is_empty(),
        "case {case:?}: a refused create must take no grant"
    );

    kms_ok(&router, case, "EnableKey", &json!({"KeyId": &key_arn})).await;
    let (status, answered) = create_memory(&router, "EnabledLaterMemory", Some(&key_arn)).await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected the create to be served once the key is enabled, got {status} \
         ({answered})"
    );
    assert_eq!(
        listed_grants(&router, case, &key_arn).await.len(),
        1,
        "case {case:?}: expected the served create to hold one grant on the key"
    );
}

/// RULE: a memory created under a customer managed key carries a KMS grant on that key naming
/// the memory it was taken for and this service's Regional service principal, visible through
/// `ListGrants` on the key — and deleting the memory retires it again, because an
/// authorization outlives nothing it was taken for.
///
/// The rows differ along the memory and the key it is created under, and along whether the
/// create names a key at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_memory_under_a_customer_key_holds_one_grant_naming_it() {
    let router = router();
    let account = engine::emulator_account_id();
    let mut held: Vec<(&str, String, String)> = Vec::new();

    for (case, name) in [
        ("the first memory", "FirstGrantedMemory"),
        ("a second memory under its own key", "SecondGrantedMemory"),
    ] {
        let key_arn = created_key(&router, case, SYMMETRIC_DEFAULT, "ENCRYPT_DECRYPT").await;
        let (status, created) = create_memory(&router, name, Some(&key_arn)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from CreateMemory, got {status} ({created})"
        );
        let memory_id = text(&created["memory"], "id");
        let memory_arn = text(&created["memory"], "arn");
        assert_eq!(
            memory_arn,
            format!("arn:aws:bedrock-agentcore:{REGION}:{account}:memory/{memory_id}"),
            "case {case:?}: expected the memory's own ARN, got {created}"
        );
        held.push((case, key_arn, memory_arn));
    }

    for (case, key_arn, memory_arn) in &held {
        let grants = listed_grants(&router, case, key_arn).await;
        assert_eq!(
            grants.len(),
            1,
            "case {case:?}: expected exactly one grant on the key, got {grants:?}"
        );
        let grant = &grants[0];
        assert_eq!(
            (
                text(grant, "GranteePrincipal"),
                text(grant, "GranteeServicePrincipal")
            ),
            (
                AGENTCORE_PRINCIPAL.to_string(),
                AGENTCORE_PRINCIPAL.to_string()
            ),
            "case {case:?}: expected the grant to name this service's Regional principal, got \
             {grant}"
        );
        assert_eq!(
            grant["Constraints"]["SourceArn"].as_str(),
            Some(memory_arn.as_str()),
            "case {case:?}: expected the grant to name the memory it was taken for, got {grant}"
        );
        assert_eq!(
            grant["Constraints"]["EncryptionContextSubset"],
            json!({ MEMORY_ARN_CONTEXT_KEY: memory_arn }),
            "case {case:?}: expected the grant to be confined to this memory's encryption \
             context, got {grant}"
        );
        assert_eq!(
            grant["Name"].as_str(),
            memory_arn.rsplit('/').next(),
            "case {case:?}: expected the grant to be named after the memory, got {grant}"
        );
        let mut operations: Vec<String> = grant["Operations"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|operation| operation.as_str().map(str::to_string))
            .collect();
        operations.sort();
        assert_eq!(
            operations, GRANT_OPERATIONS,
            "case {case:?}: expected the data-key operations the encryption needs, got {grant}"
        );
        // The grant is confined to ITS memory: the other memory's key carries no grant for
        // this one.
        for (other_case, other_key, _) in &held {
            if other_key == key_arn {
                continue;
            }
            let other = listed_grants(&router, other_case, other_key).await;
            assert!(
                other
                    .iter()
                    .all(|grant| grant["Constraints"]["SourceArn"].as_str()
                        != Some(memory_arn.as_str())),
                "case {case:?}: another memory's key must carry no grant for this memory, got \
                 {other:?}"
            );
        }
    }

    // A memory created under NO key is encrypted under a key AWS owns, so there is no key of
    // this account to authorize anything on: no grant appears anywhere.
    let (status, created) = create_memory(&router, "UnencryptedMemory", None).await;
    assert_eq!(
        status, 202,
        "case \"a memory under no customer key\": expected HTTP 202, got {status} ({created})"
    );
    for (case, key_arn, _) in &held {
        assert_eq!(
            listed_grants(&router, case, key_arn).await.len(),
            1,
            "case {case:?}: a create naming no key must take no further grant"
        );
    }

    // And the authorization goes back with the memory it was taken for.
    for (case, key_arn, memory_arn) in &held {
        let memory_id = memory_arn
            .rsplit('/')
            .next()
            .expect("a memory ARN names its id");
        let (status, answered) = delete_memory(&router, memory_id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected HTTP 202 from DeleteMemory, got {status} ({answered})"
        );
        assert!(
            listed_grants(&router, case, key_arn).await.is_empty(),
            "case {case:?}: expected the grant to be retired with the memory"
        );
    }
}
