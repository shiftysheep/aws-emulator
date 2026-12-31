// SPDX-License-Identifier: CC0-1.0

//! Which CUSTOMER MANAGED key this front door admits for a resource it encrypts, driven end to
//! end over the wire path with AWS KMS mounted beside it.
//!
//! THE RULE UNDER TEST: a write that names a `customerEncryptionKeyArn` is conditioned on the
//! key service actually drawing a data key under that key for this service on the caller's
//! behalf — with `kms:ViaService` naming this service's own path to the key — so a key whose
//! state admits no cryptographic operation, a key no data key can be drawn under, and a key the
//! authorities in force on it withhold the draw from each refuse the call with HTTP 400
//! `AccessDeniedException` and this service's one sentence for that condition, and nothing is
//! written: the refused resource never appears in a listing, and an update refused on its new
//! key leaves the resource on the key it already had.
//!
//! The rows span what the rule generalises over: the key's STATE (enabled, disabled, deletion
//! scheduled), its KIND (a symmetric encryption key, a key pair no data key can be drawn under),
//! what its POLICY says (the account's own governance, a deny of the draw outright, a deny of the
//! draw through THIS service, a deny of the draw through ANOTHER service, a deny of an operation
//! this use does not perform) and whether a key is named at all. The same table is driven through
//! two of the writers — a prompt's and a flow's — because the condition is the service's and not
//! one operation's.
//!
//! Every call goes through a router with this service and the key service on ONE shared engine,
//! exactly as the production router mounts them, so the key a write is judged by is one the key
//! service itself holds and every assertion exercises the real wire path (route matching, model
//! constraint validation, serialization) rather than calling a handler directly.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header scoped to the `bedrock` signing name: the routing key this
/// service claims on, and the source of the Region its ARNs and its `kms:ViaService` value carry.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// The same credential scoped to the key service's own signing name, for the calls that set the
/// keys up.
const KMS_AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/kms/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// The Region both credential scopes name.
const REGION: &str = "us-east-1";

/// A role ARN matching the modelled `FlowExecutionRoleArn` pattern.
const EXECUTION_ROLE: &str =
    "arn:aws:iam::000000000000:role/service-role/AmazonBedrockExecutionRoleForFlows";

/// The sentence this front door answers a key it cannot draw a data key under with, read from the
/// one place that words it so the suite cannot drift from the service.
const KEY_CANNOT_BE_USED: &str =
    service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::state::customer_managed_key::KEY_CANNOT_BE_USED_MESSAGE;

/// One HTTP answer from the emulator, parsed.
#[derive(Debug)]
struct Answer {
    status: u16,
    /// The restJson1 error shape name, from `x-amzn-errortype` or the body's `__type`; `None` on
    /// a success.
    error_type: Option<String>,
    body: Value,
}

impl Answer {
    fn string(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// This service and AWS KMS over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_bedrockagent_amazonbedrockagentbuildtimelambda::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// One `restJson1` request of this service.
    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        let bytes = body
            .map(|value| Bytes::from(serde_json::to_vec(&value).expect("serialize request body")))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("bedrock-agent.{REGION}.amazonaws.com"))
            .header("authorization", AUTHORIZATION)
            .header("content-type", "application/json")
            .body(bytes)
            .expect("build the request");
        self.answered(request).await
    }

    /// One `awsJson1_1` call to the emulator's own key service.
    async fn kms(&self, operation: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("kms.{REGION}.amazonaws.com"))
            .header("authorization", KMS_AUTHORIZATION)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("TrentService.{operation}"))
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize request body"),
            ))
            .expect("build the request");
        self.answered(request).await
    }

    async fn answered(&self, request: http::Request<Bytes>) -> Answer {
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let header_error = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string);
        let raw = response.into_body();
        let body: Value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "a {status} answer whose body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        let error_type = header_error.or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        });
        Answer {
            status,
            error_type,
            body,
        }
    }

    /// Create one key from `request` and answer `(key id, key ARN)`.
    async fn created_key(&self, case: &str, request: &Value) -> (String, String) {
        let created = self.kms("CreateKey", request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the key service must create the key, got {created:?}"
        );
        let metadata = &created.body["KeyMetadata"];
        let read = |member: &str| {
            metadata
                .get(member)
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: the created key reports {member}"))
                .to_string()
        };
        (read("KeyId"), read("Arn"))
    }

    /// Perform `operation` on the key `key_id`, which is how a row puts its key in the state it
    /// is about.
    async fn key_operation(&self, case: &str, operation: &str, key_id: &str) {
        let body = match operation {
            "ScheduleKeyDeletion" => json!({"KeyId": key_id, "PendingWindowInDays": 7}),
            _ => json!({"KeyId": key_id}),
        };
        let answered = self.kms(operation, &body).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the key service must perform {operation}, got {answered:?}"
        );
    }

    async fn create_prompt(&self, name: &str, key_arn: Option<&str>) -> Answer {
        let mut body = json!({ "name": name });
        if let Some(key_arn) = key_arn {
            body["customerEncryptionKeyArn"] = json!(key_arn);
        }
        self.call("POST", "/prompts/", Some(body)).await
    }

    async fn create_flow(&self, name: &str, key_arn: Option<&str>) -> Answer {
        let mut body = json!({ "name": name, "executionRoleArn": EXECUTION_ROLE });
        if let Some(key_arn) = key_arn {
            body["customerEncryptionKeyArn"] = json!(key_arn);
        }
        self.call("POST", "/flows/", Some(body)).await
    }

    async fn update_prompt(&self, prompt_id: &str, name: &str, key_arn: Option<&str>) -> Answer {
        let mut body = json!({ "name": name });
        if let Some(key_arn) = key_arn {
            body["customerEncryptionKeyArn"] = json!(key_arn);
        }
        self.call("PUT", &format!("/prompts/{prompt_id}/"), Some(body))
            .await
    }

    async fn get_prompt(&self, prompt_id: &str) -> Answer {
        self.call("GET", &format!("/prompts/{prompt_id}/"), None)
            .await
    }

    /// The names of every resource the listing `uri` reports under `member`.
    async fn listed_names(&self, case: &str, uri: &str, member: &str) -> Vec<String> {
        let listed = self.call("GET", uri, None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: the listing must be served, got {listed:?}"
        );
        listed.body[member]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the listing reports {member}: {listed:?}"))
            .iter()
            .map(|summary| {
                summary
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }
}

/// The account whose principals a key policy of this emulator names.
fn account_root_arn() -> String {
    format!("arn:aws:iam::{}:root", engine::emulator_account_id())
}

/// The statement every key policy here carries: the account's own root governs the key, which is
/// what a key created with the default policy says.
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

/// A `Deny` of `actions` for the account's own principals, optionally confined to requests made
/// through one service's path to the key (`kms:ViaService`, whose value is that service's own
/// regional endpoint).
fn deny(actions: Value, via_service: Option<&str>) -> Value {
    let mut statement = json!({
        "Sid": "FenceTheDraw",
        "Effect": "Deny",
        "Principal": {"AWS": account_root_arn()},
        "Action": actions,
        "Resource": "*",
    });
    if let Some(service) = via_service {
        statement["Condition"] = json!({
            "StringEquals": {"kms:ViaService": format!("{service}.{REGION}.amazonaws.com")},
        });
    }
    statement
}

/// A `CreateKey` request for a symmetric encryption key carrying `statements` beside the account's
/// own.
///
/// `BypassPolicyLockoutSafetyCheck` because a document that denies the account's own principals an
/// action would otherwise be refused as a lockout; what is under test is what the statement
/// confines, not that check.
fn symmetric_key(statements: Vec<Value>) -> Value {
    json!({"Policy": policy(statements), "BypassPolicyLockoutSafetyCheck": true})
}

/// What a row expects of the write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    /// The key can seal the resource: the write is served.
    Written,
    /// The key service will not draw a data key under the key: the write is refused and nothing
    /// is stored.
    Refused,
}

/// One row of the table: how the row's key is made, what is done to it afterwards, and what a
/// write naming it then answers.
struct Row {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The `CreateKey` request the row's key is made from, or `None` for the row that names no
    /// key at all.
    created: Option<Value>,
    /// The key-service operation the row performs on its key after creating it.
    after: Option<&'static str>,
    expected: Expected,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an enabled symmetric key the account governs",
            created: Some(symmetric_key(Vec::new())),
            after: None,
            expected: Expected::Written,
        },
        Row {
            case: "a key policy denying the draw through this service, as the recording writes it",
            created: Some(symmetric_key(vec![deny(
                json!(["kms:GenerateDataKey", "kms:Decrypt"]),
                Some("bedrock"),
            )])),
            after: None,
            expected: Expected::Refused,
        },
        Row {
            case: "a key policy denying the draw outright",
            created: Some(symmetric_key(vec![deny(
                json!("kms:GenerateDataKey"),
                None,
            )])),
            after: None,
            expected: Expected::Refused,
        },
        Row {
            case: "a key policy denying the draw through ANOTHER service",
            created: Some(symmetric_key(vec![deny(
                json!("kms:GenerateDataKey"),
                Some("s3"),
            )])),
            after: None,
            expected: Expected::Written,
        },
        Row {
            case: "a key policy denying an operation this use does not perform",
            created: Some(symmetric_key(vec![deny(
                json!("kms:ScheduleKeyDeletion"),
                None,
            )])),
            after: None,
            expected: Expected::Written,
        },
        Row {
            case: "a symmetric key its owner disabled",
            created: Some(symmetric_key(Vec::new())),
            after: Some("DisableKey"),
            expected: Expected::Refused,
        },
        Row {
            case: "a symmetric key whose deletion is scheduled",
            created: Some(symmetric_key(Vec::new())),
            after: Some("ScheduleKeyDeletion"),
            expected: Expected::Refused,
        },
        Row {
            case: "a key pair, which no data key can be drawn under",
            created: Some(json!({
                "KeySpec": "RSA_2048",
                "KeyUsage": "SIGN_VERIFY",
                "Policy": policy(Vec::new()),
                "BypassPolicyLockoutSafetyCheck": true,
            })),
            after: None,
            expected: Expected::Refused,
        },
        Row {
            case: "a write naming no key at all",
            created: None,
            after: None,
            expected: Expected::Written,
        },
    ]
}

/// The key one row is judged on, created and put in the state the row is about.
async fn key_of(aws: &Emulator, row: &Row) -> Option<String> {
    let created = row.created.as_ref()?;
    let (key_id, key_arn) = aws.created_key(row.case, created).await;
    if let Some(operation) = row.after {
        aws.key_operation(row.case, operation, &key_id).await;
    }
    Some(key_arn)
}

/// Assert `answer` is the refusal this service words for a key it cannot draw a data key under:
/// the recorded status, code and sentence.
fn assert_key_refusal(case: &str, answer: &Answer) {
    let actual = (
        answer.status,
        answer.error_type.clone().unwrap_or_default(),
        answer.string("message"),
    );
    let expected = (
        400,
        "AccessDeniedException".to_string(),
        KEY_CANNOT_BE_USED.to_string(),
    );
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the key refusal {expected:?}, got {actual:?} ({:?})",
        answer.body
    );
}

/// RULE: `CreatePrompt` stores a prompt under a caller's key only when the key service draws a
/// data key under that key for this service on the caller's behalf; otherwise the create is
/// refused with the recorded status, code and sentence and no prompt is stored.
#[tokio::test]
async fn a_prompt_is_created_only_under_a_key_that_can_seal_it() {
    let aws = Emulator::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let key_arn = key_of(&aws, &row).await;
        let name = format!("prompt_{index}");
        let answer = aws.create_prompt(&name, key_arn.as_deref()).await;
        match row.expected {
            Expected::Written => assert_eq!(
                answer.status, 201,
                "case {case:?}: expected the prompt to be created, got {answer:?}"
            ),
            Expected::Refused => assert_key_refusal(case, &answer),
        }
        let listed = aws
            .listed_names(case, "/prompts/?maxResults=1000", "promptSummaries")
            .await;
        assert_eq!(
            listed.contains(&name),
            row.expected == Expected::Written,
            "case {case:?}: expected the listing to {} {name:?}, got {listed:?}",
            if row.expected == Expected::Written {
                "report"
            } else {
                "hold nothing for"
            }
        );
    }
}

/// RULE: the same condition governs `CreateFlow` — the writers of this service answer one
/// condition one way — so a flow named under a key that cannot seal it is refused alike and never
/// appears in `ListFlows`.
#[tokio::test]
async fn a_flow_is_created_only_under_a_key_that_can_seal_it() {
    let aws = Emulator::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let key_arn = key_of(&aws, &row).await;
        let name = format!("flow_{index}");
        let answer = aws.create_flow(&name, key_arn.as_deref()).await;
        match row.expected {
            Expected::Written => assert_eq!(
                answer.status, 201,
                "case {case:?}: expected the flow to be created, got {answer:?}"
            ),
            Expected::Refused => assert_key_refusal(case, &answer),
        }
        let listed = aws
            .listed_names(case, "/flows/?maxResults=1000", "flowSummaries")
            .await;
        assert_eq!(
            listed.contains(&name),
            row.expected == Expected::Written,
            "case {case:?}: expected the listing to {} {name:?}, got {listed:?}",
            if row.expected == Expected::Written {
                "report"
            } else {
                "hold nothing for"
            }
        );
    }
}

/// RULE: an update RE-POINTS a prompt at the key it names, so that key is exercised exactly as a
/// create exercises one — a key that cannot seal the prompt refuses the update and leaves the
/// prompt on the key it already had, while a key that can seal it re-points the prompt.
#[tokio::test]
async fn an_update_to_a_key_that_cannot_seal_the_prompt_leaves_it_on_its_own_key() {
    let case = "a prompt rotated onto a key that denies the draw through this service";
    let aws = Emulator::new();
    let (_, admitting) = aws.created_key(case, &symmetric_key(Vec::new())).await;
    let (_, denying) = aws
        .created_key(
            case,
            &symmetric_key(vec![deny(
                json!(["kms:GenerateDataKey", "kms:Decrypt"]),
                Some("bedrock"),
            )]),
        )
        .await;

    let created = aws.create_prompt("rotated", Some(&admitting)).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the prompt must be created under the admitting key, got {created:?}"
    );
    let prompt_id = created.string("id");

    let refused = aws
        .update_prompt(&prompt_id, "rotated", Some(&denying))
        .await;
    assert_key_refusal(case, &refused);

    let read = aws.get_prompt(&prompt_id).await;
    let actual = (read.status, read.string("customerEncryptionKeyArn"));
    assert_eq!(
        actual,
        (200, admitting.clone()),
        "case {case:?}: the refused update must leave the prompt on its own key, got {actual:?}"
    );

    // ...and an update to a key that CAN seal the prompt still re-points it, so the refusal above
    // is the key's and not the operation refusing every key.
    let (_, other_admitting) = aws.created_key(case, &symmetric_key(Vec::new())).await;
    let rotated = aws
        .update_prompt(&prompt_id, "rotated", Some(&other_admitting))
        .await;
    let actual = (rotated.status, rotated.string("customerEncryptionKeyArn"));
    assert_eq!(
        actual,
        (200, other_admitting.clone()),
        "case {case:?}: an admitting key must re-point the prompt, got {actual:?}"
    );
}

/// RULE: the draw a write makes is a real cryptographic operation on the key, so the key's own
/// owner reads it back as the key's last use — which is what makes the refusal above the key
/// service's answer rather than a second reading of its records.
#[tokio::test]
async fn a_write_under_a_key_draws_a_data_key_the_key_owner_can_audit() {
    let case = "a prompt created under a key the account governs";
    let aws = Emulator::new();
    let (key_id, key_arn) = aws.created_key(case, &symmetric_key(Vec::new())).await;
    let created = aws.create_prompt("audited", Some(&key_arn)).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the prompt must be created, got {created:?}"
    );

    // The key service reports a key's last use once its own tracking has produced the record, so
    // this waits for THE CONDITION rather than for a span to pass.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let reported = aws
            .kms("GetKeyLastUsage", &json!({"KeyId": key_id}))
            .await;
        let operation = reported.body["KeyLastUsage"]["Operation"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if operation == "GenerateDataKey" {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the key never reported the draw, last answer {reported:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}
