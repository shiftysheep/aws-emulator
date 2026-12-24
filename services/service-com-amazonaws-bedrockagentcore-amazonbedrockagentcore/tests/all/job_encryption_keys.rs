// SPDX-License-Identifier: CC0-1.0

//! WHICH JOB a customer managed key may be used for, end to end over the wire through the real
//! `MultiServiceRouter` with AWS KMS mounted beside Bedrock AgentCore on ONE engine — so every
//! key is minted with its own key policy by KMS's own handlers and every start is decided by
//! that policy and by the grants on the key.
//!
//! RULE: encrypting a job's data under the key a start names is a CRYPTOGRAPHIC OPERATION on
//! that key — the service draws the data key for THAT job, under an encryption context naming
//! it — so a job is started only where the key service admits that operation: for this service
//! acting for the job, and for the caller having it do so. A key in a state that admits no
//! cryptographic operation is refused 400 `ValidationException` naming the key and the state it
//! is in; a key whose authorities do not reach the operation is refused 403
//! `AccessDeniedException` naming the key; and a start that names no key at all is held to none
//! of it. The same question is asked again on the READ of an encrypted job, for the caller
//! making that read, because reporting it means opening the data key the start drew.
//!
//! The rows span the class rather than one recorded case: they differ along WHERE the key's
//! authority comes from (a key-policy statement, a KMS grant, nothing at all), along the
//! CONDITION scoping it (none, this job's encryption context, another job's, another source
//! ARN), along the key's STATE (enabled, disabled, pending deletion), along whose permission is
//! missing (this service's, the caller's), and along the surface the key is named on (a batch
//! evaluation, a recommendation) — with the keyless twin of every refused start served.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_kms_trentservice as kms_service;

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// The error codes and statuses the two refusal classes carry (source: smithy_query
/// query="operation" operation="StartBatchEvaluation,StartRecommendation,GetBatchEvaluation":
/// `ValidationException` `@httpError 400`, `AccessDeniedException` `@httpError 403`).
const VALIDATION_EXCEPTION: (u16, &str) = (400, "ValidationException");
const ACCESS_DENIED_EXCEPTION: (u16, &str) = (403, "AccessDeniedException");

/// The condition key a key policy confining a key to one batch evaluation is written against:
/// the `kms:EncryptionContext:` family over the entry this service's cryptographic operations
/// carry. Spelled out here rather than read from the emulator's own constant, so a wrong
/// constant in the implementation cannot make this suite pass.
const BATCH_EVALUATION_CONTEXT_CONDITION_KEY: &str =
    "kms:EncryptionContext:aws:bedrock-agentcore:batchEvaluationArn";

/// The entry itself, which is the key of the one encryption-context pair such an operation
/// carries.
const BATCH_EVALUATION_CONTEXT_KEY: &str = "aws:bedrock-agentcore:batchEvaluationArn";

/// The same entry for a recommendation job.
const RECOMMENDATION_CONTEXT_KEY: &str = "aws:bedrock-agentcore:recommendationArn";

/// The service principal a key policy or a grant written for this service names.
const AGENTCORE_PRINCIPAL: &str = "bedrock-agentcore.amazonaws.com";

/// The `eventSource` of the service a data-key call is a call OF, and the operation this
/// service performs on a job's key — likewise spelled out here.
const KMS_EVENT_SOURCE: &str = "kms.amazonaws.com";
const DATA_KEY_OPERATION: &str = "GenerateDataKey";

/// Bedrock AgentCore and AWS KMS over ONE shared engine, with the engine handed back so a case
/// can read the account's event history the way a lookup over it does. `with_kms` leaves the key
/// service out for the case where nothing is established about a key at all.
fn emulator(with_kms: bool) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    if with_kms {
        router.register_service(kms_service::EmulatedService::new(Arc::clone(&engine)));
    }
    (router, engine)
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=00"
    )
}

/// One `restJson1` call against this service, answered with its status and parsed body.
async fn agentcore_call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |body| bytes::Bytes::from(body.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://bedrock-agentcore.{REGION}.amazonaws.com{path}"))
        .header("authorization", authorization("bedrock-agentcore"))
        .header("content-type", "application/json")
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One `awsJson1_1` call against the mounted KMS service.
async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .header("authorization", authorization("kms"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    (status, parsed)
}

/// One KMS call that must be served, answered with its payload.
async fn kms_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = kms(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected kms:{operation} to answer 200, got {status} {answered}"
    );
    answered
}

/// The wire error code of a refusal (`__type` on `restJson1`, `__type` on `awsJson1_1`).
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .rsplit('#')
        .next()
        .unwrap_or("")
}

/// The message a refusal carries.
fn error_message(body: &Value) -> &str {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// The account every key and every job of this suite belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The account's own principal, which is the principal a key policy written for this account
/// names and the principal this suite's requests speak for.
fn account_principal() -> String {
    format!("arn:aws:iam::{}:root", account())
}

/// The statement that keeps a key MANAGEABLE by its account and readable to this service's own
/// lookups: the administrative actions, with no cryptographic operation among them, so what a
/// row's own statement decides is the USE of the key and nothing else. `kms:Put*` is what leaves
/// the account the path to a later `PutKeyPolicy` that KMS's own policy-lockout check requires
/// of every policy it takes.
fn administration_statement() -> Value {
    json!({
        "Sid": "Enable IAM User Permissions",
        "Effect": "Allow",
        "Principal": {"AWS": account_principal()},
        "Action": [
            "kms:Create*",
            "kms:Describe*",
            "kms:Enable*",
            "kms:Get*",
            "kms:List*",
            "kms:Put*",
            "kms:Revoke*",
            "kms:ScheduleKeyDeletion",
        ],
        "Resource": "*",
    })
}

/// The statement granting the CALLER the operations a start performs on its behalf, which every
/// row but the caller-denied one carries: the caller is the account, and a job it starts is one
/// it must be allowed to have encrypted and to read back.
fn caller_statement(effect: &str) -> Value {
    json!({
        "Sid": "Caller use",
        "Effect": effect,
        "Principal": {"AWS": account_principal()},
        "Action": ["kms:GenerateDataKey", "kms:Encrypt", "kms:Decrypt"],
        "Resource": "*",
    })
}

/// The statement granting THIS SERVICE the operations a job's encryption performs, scoped by
/// `condition` when one is given.
fn service_statement(condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Sid": "Bedrock AgentCore job encryption",
        "Effect": "Allow",
        "Principal": {"Service": AGENTCORE_PRINCIPAL},
        "Action": ["kms:GenerateDataKey", "kms:Encrypt", "kms:Decrypt"],
        "Resource": "*",
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// A key policy built from the statements a row states, beside the administrative statement
/// every key keeps.
fn key_policy(statements: Vec<Value>) -> String {
    let mut all = vec![administration_statement()];
    all.extend(statements);
    json!({ "Version": "2012-10-17", "Statement": all }).to_string()
}

/// Mint a key under `policy` and answer its ARN.
async fn given_key(router: &MultiServiceRouter, case: &str, policy: &str) -> String {
    let created = kms_ok(router, case, "CreateKey", &json!({ "Policy": policy })).await;
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no KeyMetadata.Arn in {created}"))
        .to_string()
}

/// A `cloudWatchLogs` data source, which every start of this suite reads its traces from.
fn cloudwatch_source() -> Value {
    json!({"cloudWatchLogs": {
        "serviceNames": ["checkout-agent"],
        "logGroupNames": ["/aws/bedrock-agentcore/checkout"],
    }})
}

/// The smallest `StartBatchEvaluation` request the model admits, with `kms_key_arn` named when
/// the row states one.
fn start_body(name: &str, kms_key_arn: Option<&str>) -> Value {
    let mut body = json!({
        "batchEvaluationName": name,
        "dataSourceConfig": cloudwatch_source(),
    });
    if let Some(kms_key_arn) = kms_key_arn {
        body["kmsKeyArn"] = json!(kms_key_arn);
    }
    body
}

/// `StartBatchEvaluation`: `POST /evaluations/batch-evaluate`.
async fn start_batch_evaluation(
    router: &MultiServiceRouter,
    name: &str,
    kms_key_arn: Option<&str>,
) -> (u16, Value) {
    agentcore_call(
        router,
        "POST",
        "/evaluations/batch-evaluate",
        Some(start_body(name, kms_key_arn)),
    )
    .await
}

/// `GetBatchEvaluation`: `GET /evaluations/batch-evaluate/{batchEvaluationId}`.
async fn get_batch_evaluation(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    agentcore_call(
        router,
        "GET",
        &format!("/evaluations/batch-evaluate/{id}"),
        None,
    )
    .await
}

/// `StartRecommendation`: `POST /recommendations`.
async fn start_recommendation(
    router: &MultiServiceRouter,
    name: &str,
    kms_key_arn: Option<&str>,
) -> (u16, Value) {
    let mut body = json!({
        "name": name,
        "type": "SYSTEM_PROMPT_RECOMMENDATION",
        "recommendationConfig": {"systemPromptRecommendationConfig": {
            "systemPrompt": {"text": "You are a careful checkout assistant."},
            "agentTraces": {"sessionSpans": [{"name": "agent.turn.0"}]},
        }},
    });
    if let Some(kms_key_arn) = kms_key_arn {
        body["kmsKeyArn"] = json!(kms_key_arn);
    }
    agentcore_call(router, "POST", "/recommendations", Some(body)).await
}

/// `GetRecommendation`: `GET /recommendations/{recommendationId}`.
async fn get_recommendation(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    agentcore_call(router, "GET", &format!("/recommendations/{id}"), None).await
}

/// How many batch evaluation jobs this emulator holds, so a refused start can be shown to have
/// stored nothing.
fn batch_evaluation_count(engine: &engine::InMemoryEngine) -> usize {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store.batch_evaluations.len()
}

/// Every record of a data key this service DREW in the account's event history, as the
/// documents `LookupEvents` reports — the store CloudTrail serves from, which is where a client
/// auditing a key's usage reads it.
///
/// Only the calls that were SERVED: a dry run is recorded against the key too, under the
/// refusal that says the request would have succeeded, and it draws no data key.
fn data_key_records(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    let log = engine.state::<service_common::management_events::ManagementEventLog>();
    let held = log.lock();
    held.iter()
        .map(service_common::management_events::ManagementEvent::to_cloudtrail_event_json)
        .filter(|event| {
            event["eventSource"] == json!(KMS_EVENT_SOURCE)
                && event["eventName"] == json!(DATA_KEY_OPERATION)
                && event["errorCode"].as_str().unwrap_or_default().is_empty()
        })
        .collect()
}

/// The encryption context a data key drawn for `resource_arn` must have been drawn under: one
/// entry, naming that job.
fn context_naming(context_key: &str, resource_arn: &str) -> Value {
    Value::Object(Map::from_iter([(
        context_key.to_string(),
        Value::String(resource_arn.to_string()),
    )]))
}

/// What one row expects of a start that names its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The start is served and the job is stored.
    Served,
    /// The start is refused, with the sentence naming the key and the state it is in.
    NotEnabled(&'static str),
    /// The start is refused, with the sentence naming the key the encryption could not be
    /// performed under.
    CannotEncrypt,
}

/// What KMS is asked to do to a row's key once it is minted: the operation and the request to
/// make of it, built from the key's ARN.
type AfterMinting = (&'static str, fn(&str) -> Value);

/// One row of the table: the key a start is given, and what the start is answered with.
struct Row {
    case: &'static str,
    /// The key's policy, built from the ARN of a job this row's key is confined to — the start
    /// below names a DIFFERENT job, so a policy written for that one is a policy written for
    /// another job entirely.
    policy: fn(&str) -> String,
    /// What KMS is asked to do to the key once it is minted.
    after_minting: Option<AfterMinting>,
    expected: Expected,
}

/// A job ARN of this account and Region, in the form every reader of this service reports one:
/// the ARN a key policy's encryption-context condition is written against.
fn batch_evaluation_arn(id: &str) -> String {
    format!(
        "arn:aws:bedrock-agentcore:{REGION}:{}:batch-evaluate/{id}",
        account()
    )
}

/// The job a row's confined key is written for, which is never the job the start names.
const ANOTHER_JOB_ID: &str = "another_job-0A1B2C3D4E";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the key policy grants this service the operations unconditioned",
            policy: |_| key_policy(vec![caller_statement("Allow"), service_statement(None)]),
            after_minting: None,
            expected: Expected::Served,
        },
        Row {
            case: "the key policy names every job of this account by pattern",
            policy: |_| {
                key_policy(vec![
                    caller_statement("Allow"),
                    service_statement(Some(json!({"ArnLike": {
                        BATCH_EVALUATION_CONTEXT_CONDITION_KEY: format!(
                            "arn:aws:bedrock-agentcore:{REGION}:{}:batch-evaluate/*",
                            account()
                        )
                    }}))),
                ])
            },
            after_minting: None,
            expected: Expected::Served,
        },
        Row {
            case: "the key policy grants this service nothing",
            policy: |_| key_policy(vec![caller_statement("Allow")]),
            after_minting: None,
            expected: Expected::CannotEncrypt,
        },
        Row {
            case: "the service statement is scoped to another job's encryption context",
            policy: |another| {
                key_policy(vec![
                    caller_statement("Allow"),
                    service_statement(Some(json!({"StringEquals": {
                        BATCH_EVALUATION_CONTEXT_CONDITION_KEY: another
                    }}))),
                ])
            },
            after_minting: None,
            expected: Expected::CannotEncrypt,
        },
        Row {
            case: "the service statement is scoped to another job's source ARN",
            policy: |another| {
                key_policy(vec![
                    caller_statement("Allow"),
                    service_statement(Some(json!({"ArnEquals": {"aws:SourceArn": another}}))),
                ])
            },
            after_minting: None,
            expected: Expected::CannotEncrypt,
        },
        Row {
            case: "the key policy denies the caller the operations the start performs for it",
            policy: |_| {
                key_policy(vec![
                    caller_statement("Allow"),
                    caller_statement("Deny"),
                    service_statement(None),
                ])
            },
            after_minting: None,
            expected: Expected::CannotEncrypt,
        },
        Row {
            case: "the key is disabled",
            policy: |_| key_policy(vec![caller_statement("Allow"), service_statement(None)]),
            after_minting: Some(("DisableKey", |key| json!({ "KeyId": key }))),
            expected: Expected::NotEnabled("Disabled"),
        },
        Row {
            case: "the key is scheduled for deletion",
            policy: |_| key_policy(vec![caller_statement("Allow"), service_statement(None)]),
            after_minting: Some((
                "ScheduleKeyDeletion",
                |key| json!({ "KeyId": key, "PendingWindowInDays": 7 }),
            )),
            expected: Expected::NotEnabled("PendingDeletion"),
        },
    ]
}

/// Every row: a start is served exactly where the key's own authorities admit the data key the
/// job's data is sealed under, a key that admits no cryptographic operation is refused as the
/// invalid parameter it is, and every refused start stores no job — while the same start naming
/// NO key is served whatever the row's key admits.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_is_admitted_by_the_keys_own_authorities_for_the_job_it_names() {
    let (router, engine) = emulator(true);
    let another_job = batch_evaluation_arn(ANOTHER_JOB_ID);

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let key = given_key(&router, case, &(row.policy)(&another_job)).await;
        if let Some((operation, request)) = row.after_minting {
            kms_ok(&router, case, operation, &request(&key)).await;
        }

        let held_before = batch_evaluation_count(&engine);
        let name = format!("keyed_job_{index}");
        let (status, answered) = start_batch_evaluation(&router, &name, Some(&key)).await;
        match row.expected {
            Expected::Served => {
                assert_eq!(
                    status, 202,
                    "case {case:?}: expected the start to be served, got {status} {answered}"
                );
                let id = answered["batchEvaluationId"].as_str().unwrap_or_default();
                assert_eq!(
                    answered["kmsKeyArn"].as_str(),
                    Some(key.as_str()),
                    "case {case:?}: expected the job to report the key it was started with, got \
                     {answered}"
                );
                let (read_status, read) = get_batch_evaluation(&router, id).await;
                assert_eq!(
                    read_status, 200,
                    "case {case:?}: expected the job to read back, got {read_status} {read}"
                );
            }
            Expected::NotEnabled(state) => {
                assert_eq!(
                    (status, error_code(&answered)),
                    VALIDATION_EXCEPTION,
                    "case {case:?}: expected the modelled parameter refusal, got {status} \
                     {answered}"
                );
                let expected = format!(
                    "The KMS key '{key}' is not enabled (current state: {state}). Provide an \
                     enabled KMS key."
                );
                assert_eq!(
                    error_message(&answered),
                    expected,
                    "case {case:?}: expected {expected:?}, got {answered}"
                );
            }
            Expected::CannotEncrypt => {
                assert_eq!(
                    (status, error_code(&answered)),
                    VALIDATION_EXCEPTION,
                    "case {case:?}: expected the modelled parameter refusal, got {status} \
                     {answered}"
                );
                let message = error_message(&answered);
                assert!(
                    message.contains(&key) && message.contains("encryption"),
                    "case {case:?}: expected the refusal to name the key {key:?} and the \
                     encryption it could not perform, got {answered}"
                );
            }
        }
        if row.expected != Expected::Served {
            assert_eq!(
                batch_evaluation_count(&engine),
                held_before,
                "case {case:?}: a refused start must store no job"
            );
        }

        // ...and the keyless twin of the very same start is served whatever this row's key
        // admits: the judgement is about the key a request names, not about the request.
        let (twin_status, twin) =
            start_batch_evaluation(&router, &format!("keyless_twin_{index}"), None).await;
        assert_eq!(
            twin_status, 202,
            "case {case:?}: expected the start naming no key to be served, got {twin_status} \
             {twin}"
        );
        assert!(
            twin.get("kmsKeyArn").is_none(),
            "case {case:?}: a job started under no key reports none, got {twin}"
        );
    }
}

/// A start under a key this service may use DRAWS the data key the job's data is sealed under,
/// against that very key and under an encryption context naming the job — which is what a client
/// auditing its key's usage reads. A start naming no key draws none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_encrypted_job_draws_a_data_key_under_its_own_key_naming_the_job() {
    let (router, engine) = emulator(true);
    let key = given_key(
        &router,
        "the suite",
        &key_policy(vec![caller_statement("Allow"), service_statement(None)]),
    )
    .await;

    let drawn_before = data_key_records(&engine).len();
    let (status, started) = start_batch_evaluation(&router, "audited_job", Some(&key)).await;
    assert_eq!(
        status, 202,
        "expected the start under a key this service may use to be served, got {status} {started}"
    );
    let job_arn = started["batchEvaluationArn"].as_str().unwrap_or_default();

    let records = data_key_records(&engine);
    assert_eq!(
        records.len(),
        drawn_before + 1,
        "expected exactly one data key to be drawn for this job, got {records:?}"
    );
    let record = records.last().expect("the data-key record just written");
    assert_eq!(
        record["requestParameters"]["encryptionContext"],
        context_naming(BATCH_EVALUATION_CONTEXT_KEY, job_arn),
        "expected the data key to be drawn under a context naming the job, got {record}"
    );
    assert_eq!(
        record["requestParameters"]["keyId"].as_str(),
        Some(key.as_str()),
        "expected the data key to be drawn under the job's own key, got {record}"
    );
    assert!(
        record["errorCode"].as_str().unwrap_or_default().is_empty(),
        "expected the data-key call to be served, got {record}"
    );

    // ...and a job started under no key touches no key at all.
    let (twin_status, _) = start_batch_evaluation(&router, "unaudited_job", None).await;
    assert_eq!(twin_status, 202, "expected the keyless start to be served");
    assert_eq!(
        data_key_records(&engine).len(),
        records.len(),
        "expected a job under no key to draw no data key"
    );
}

/// Reading an encrypted job means opening the data key its start drew, so the read is decided
/// for the caller making it AT THAT MOMENT: a key policy that stops admitting the caller's
/// `kms:Decrypt` refuses the read from then on, and restoring it serves the read again. The job
/// itself is left alone either way.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_of_an_encrypted_job_is_decided_by_the_callers_decrypt_on_its_key() {
    let (router, engine) = emulator(true);
    let admitting = key_policy(vec![caller_statement("Allow"), service_statement(None)]);
    let key = given_key(&router, "the suite", &admitting).await;
    let (status, started) = start_batch_evaluation(&router, "revoked_job", Some(&key)).await;
    assert_eq!(
        status, 202,
        "expected the start under an admitting key to be served, got {status} {started}"
    );
    let id = started["batchEvaluationId"]
        .as_str()
        .expect("the started job's id")
        .to_string();

    // The policies this job's key is moved through, and whether the read is served under each.
    let denying = key_policy(vec![
        caller_statement("Allow"),
        caller_statement("Deny"),
        service_statement(None),
    ]);
    let withholding = key_policy(vec![service_statement(None)]);
    for (case, policy, served) in [
        ("the caller's decrypt is denied outright", &denying, false),
        ("the caller's decrypt is withheld", &withholding, false),
        ("the caller's decrypt is restored", &admitting, true),
    ] {
        kms_ok(
            &router,
            case,
            "PutKeyPolicy",
            &json!({ "KeyId": &key, "PolicyName": "default", "Policy": policy }),
        )
        .await;
        let (read_status, read) = get_batch_evaluation(&router, &id).await;
        if served {
            assert_eq!(
                read_status, 200,
                "case {case:?}: expected the read to be served, got {read_status} {read}"
            );
            assert_eq!(
                read["kmsKeyArn"].as_str(),
                Some(key.as_str()),
                "case {case:?}: expected the job to report its key, got {read}"
            );
        } else {
            assert_eq!(
                (read_status, error_code(&read)),
                ACCESS_DENIED_EXCEPTION,
                "case {case:?}: expected the modelled authorization refusal, got {read_status} \
                 {read}"
            );
            assert!(
                error_message(&read).contains(&key),
                "case {case:?}: expected the refusal to name the key {key:?}, got {read}"
            );
        }
        // Whatever the read answered, the job is still held: a refused READ changes nothing.
        assert_eq!(
            batch_evaluation_count(&engine),
            1,
            "case {case:?}: the job must still be held"
        );
    }
}

/// A key's authority may come from a GRANT rather than from its key policy, and a grant to a
/// service principal is scoped by the resource it is made for and by the encryption context: a
/// grant that names ANOTHER job — the only job a grant written before this one existed can name
/// — admits no start of this job, whichever of the two it is scoped by.
///
/// KMS requires a grant to a service principal to carry a `SourceArn` constraint (source:
/// smithy_query query="doc" shape="CreateGrantRequest" member="GranteeServicePrincipal"), so
/// every row carries one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_grant_to_this_service_admits_only_the_job_its_constraints_name() {
    let (router, engine) = emulator(true);
    // The key's own policy grants this service nothing at all, so a start under it is admitted
    // only by the grant each row adds.
    let policy = key_policy(vec![caller_statement("Allow")]);
    let another_job = batch_evaluation_arn(ANOTHER_JOB_ID);

    for (case, constraints) in [
        (
            "a grant made for another job",
            json!({"SourceArn": another_job.clone()}),
        ),
        (
            "a grant constrained to another job's encryption context",
            json!({
                "SourceArn": another_job.clone(),
                "EncryptionContextEquals": {BATCH_EVALUATION_CONTEXT_KEY: another_job.clone()},
            }),
        ),
    ] {
        let key = given_key(&router, case, &policy).await;
        kms_ok(
            &router,
            case,
            "CreateGrant",
            &json!({
                "KeyId": &key,
                "GranteeServicePrincipal": AGENTCORE_PRINCIPAL,
                "RetiringPrincipal": account_principal(),
                "Operations": ["GenerateDataKey", "Decrypt"],
                "Constraints": constraints,
            }),
        )
        .await;

        let held_before = batch_evaluation_count(&engine);
        let (status, answered) = start_batch_evaluation(&router, "granted_job", Some(&key)).await;
        assert_eq!(
            (status, error_code(&answered)),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected the modelled parameter refusal, got {status} {answered}"
        );
        assert_eq!(
            batch_evaluation_count(&engine),
            held_before,
            "case {case:?}: a refused start must store no job"
        );
    }
}

/// The same rule on the RECOMMENDATION surface, whose jobs are encrypted under their own key the
/// same way: a disabled key is refused with the sentence naming it and the state it is in, a key
/// this service may use is served and reads back, and a recommendation under no key is held to
/// none of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_recommendation_is_admitted_by_the_keys_own_authorities_too() {
    let (router, engine) = emulator(true);
    let usable = given_key(
        &router,
        "a key this service may use",
        &key_policy(vec![caller_statement("Allow"), service_statement(None)]),
    )
    .await;
    let disabled = given_key(
        &router,
        "a disabled key",
        &key_policy(vec![caller_statement("Allow"), service_statement(None)]),
    )
    .await;
    kms_ok(
        &router,
        "a disabled key",
        "DisableKey",
        &json!({ "KeyId": &disabled }),
    )
    .await;
    let withholding = given_key(
        &router,
        "a key granting this service nothing",
        &key_policy(vec![caller_statement("Allow")]),
    )
    .await;

    let drawn_before = data_key_records(&engine).len();
    let (status, started) = start_recommendation(&router, "prompt_tuning", Some(&usable)).await;
    assert_eq!(
        status, 202,
        "expected the start under a key this service may use to be served, got {status} {started}"
    );
    let id = started["recommendationId"]
        .as_str()
        .expect("the started recommendation's id")
        .to_string();
    let arn = started["recommendationArn"]
        .as_str()
        .expect("the started recommendation's ARN")
        .to_string();
    let (read_status, read) = get_recommendation(&router, &id).await;
    assert_eq!(
        read_status, 200,
        "expected the recommendation to read back, got {read_status} {read}"
    );
    assert_eq!(
        read["kmsKeyArn"].as_str(),
        Some(usable.as_str()),
        "expected the recommendation to report the key it was started with, got {read}"
    );
    let records = data_key_records(&engine);
    assert_eq!(
        records.len(),
        drawn_before + 1,
        "expected exactly one data key to be drawn for this recommendation, got {records:?}"
    );
    assert_eq!(
        records.last().expect("the record just written")["requestParameters"]["encryptionContext"],
        context_naming(RECOMMENDATION_CONTEXT_KEY, &arn),
        "expected the data key to be drawn under a context naming the recommendation, got \
         {records:?}"
    );

    let (status, answered) = start_recommendation(&router, "disabled_key", Some(&disabled)).await;
    assert_eq!(
        (status, error_code(&answered)),
        VALIDATION_EXCEPTION,
        "case a disabled key: expected the modelled parameter refusal, got {status} {answered}"
    );
    let expected = format!(
        "The KMS key '{disabled}' is not enabled (current state: Disabled). Provide an enabled \
         KMS key."
    );
    assert_eq!(
        error_message(&answered),
        expected,
        "case a disabled key: expected {expected:?}, got {answered}"
    );

    let (status, answered) = start_recommendation(&router, "no_grant", Some(&withholding)).await;
    assert_eq!(
        (status, error_code(&answered)),
        VALIDATION_EXCEPTION,
        "case a key granting this service nothing: expected the modelled parameter refusal, got \
         {status} {answered}"
    );
    assert!(
        error_message(&answered).contains(&withholding)
            && error_message(&answered).contains("encryption"),
        "case a key granting this service nothing: expected the refusal to name the key and the \
         encryption it could not perform, got {answered}"
    );

    let (status, answered) = start_recommendation(&router, "no_key_at_all", None).await;
    assert_eq!(
        status, 202,
        "case no key at all: expected the start to be served, got {status} {answered}"
    );
}

/// With no key service to ask, nothing is established about what a key admits — so no start is
/// refused on it. A refusal has to be grounded in what the key service answered, never assumed
/// from silence.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_no_key_service_to_ask_every_job_is_started() {
    let (router, engine) = emulator(false);
    let key = format!(
        "arn:aws:kms:{REGION}:{}:key/55555555-5555-4555-8555-555555555555",
        account()
    );

    for name in ["unasked_one", "unasked_two"] {
        let (status, answered) = start_batch_evaluation(&router, name, Some(&key)).await;
        assert_eq!(
            status, 202,
            "case {name:?}: expected the start to be served, got {status} {answered}"
        );
        let id = answered["batchEvaluationId"].as_str().unwrap_or_default();
        let (read_status, read) = get_batch_evaluation(&router, id).await;
        assert_eq!(
            read_status, 200,
            "case {name:?}: expected the job to read back, got {read_status} {read}"
        );
    }
    assert_eq!(
        batch_evaluation_count(&engine),
        2,
        "both jobs must be held"
    );
}
