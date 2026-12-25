// SPDX-License-Identifier: CC0-1.0

//! What `CreateEvaluationJob` admits of the customer managed key and the task types a
//! submission carries, driven over the real wire path (a restJson1 request through the
//! multi-service router into this service, mounted beside AWS KMS, AWS IAM and AWS STS on one
//! engine where a rule needs them), so what is asserted is what a client sees.
//!
//! Three rules, each asserted over a table rather than over one request:
//!
//! 1. **`customerEncryptionKeyId` is an ARN.** The member targets the shape four spellings of a
//!    key share, while this operation documents and enforces the ARN alone, so a bare key id and
//!    a bare alias name are refused with the modelled `ValidationException` stating the member,
//!    the value and the expression the whole value must satisfy — and no job is created under
//!    the name the request carried.
//! 2. **`taskType` is validated for a MODEL evaluation only.** The member "applies only to model
//!    evaluation jobs and is ignored for knowledge base evaluation jobs", so a knowledge-base
//!    (RAG) job carrying a task type outside the model evaluation's set is admitted and reported
//!    back with the task type it carried, while a model evaluation naming the same one is
//!    refused with the enum clause stating that set.
//! 3. **The calling session has to be able to READ the key.** A job encrypted under a customer
//!    managed key is accepted only where the authorities in force on the key reach it for the
//!    principal submitting the job; a session they do not reach is refused with the modelled
//!    `ValidationException` and no job is created, and the identical request is served once that
//!    principal is granted the permission.
//!
//! The session, the role, the trust policy and the job body are the harnesses
//! `crate::custom_model_authorization` and `crate::control_plane_authorization` own, reused
//! rather than copied.

use serde_json::{json, Value};

use crate::control_plane_authorization::{evaluation_job_body, given_role, trust, JOB_ROLE};
use crate::custom_model_authorization::{given_role_policy, given_session, SESSION_KEY_ID};
use crate::customer_managed_key_grants::{assert_refused, create_key};
use crate::support::{emulator, emulator_with_kms_and_iam, label, Emulator, ACCOUNT, REGION};

/// The sentence Amazon Bedrock refuses a submission whose key the calling session may not read
/// with: the FIXED text of its error class, spelled here so this suite pins the wording a client
/// sees rather than reading it off the service.
const NO_PERMISSION_TO_DESCRIBE_KEY: &str =
    "Session does not have permission to describe KMS keyArn.";

/// The expression this operation holds `customerEncryptionKeyId` to, as a refusal states it:
/// the ARN alternative of the key shape's own `@pattern`, with the anchors that make the match
/// total carried away.
const CUSTOMER_ENCRYPTION_KEY_ARN: &str = "arn:aws(-[^:]+)?:kms:[a-zA-Z0-9-]*:[0-9]{12}:\
     ((key/[a-zA-Z0-9-]{36})|(alias/[a-zA-Z0-9-_/]+))";

/// The task types `EvaluationTaskType` declares, in the order the model declares them — which
/// is the order the enum clause states the set in
/// (`smithy_query(query="shape",shape="EvaluationTaskType")`).
const MODEL_EVALUATION_TASK_TYPES: &str =
    "[Summarization, Classification, QuestionAndAnswer, Generation, Custom]";

/// A task type OUTSIDE that set, within the shape's own `@length` and `@pattern`: the one a
/// knowledge-base evaluation job carries.
const KNOWLEDGE_BASE_TASK_TYPE: &str = "General";

/// A `RoleArn` the job creates hand Amazon Bedrock.
fn job_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{JOB_ROLE}")
}

/// `evaluation_job_body` with `members` merged over it.
fn with(mut body: Value, members: Value) -> Value {
    if let (Some(body), Some(members)) = (body.as_object_mut(), members.as_object()) {
        for (name, value) in members {
            body.insert(name.clone(), value.clone());
        }
    }
    body
}

/// Whether `ListEvaluationJobs` reports a job whose name contains `name`.
async fn job_is_listed(emu: &Emulator, case: &str, name: &str) -> bool {
    let listed = emu
        .call("GET", &format!("/evaluation-jobs?nameContains={name}"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListEvaluationJobs must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .get("jobSummaries")
        .as_array()
        .is_some_and(|summaries| !summaries.is_empty())
}

// ---------------------------------------------------------------------------------------
// 1. The ARN the encryption key has to be.
// ---------------------------------------------------------------------------------------

/// RULE: `customerEncryptionKeyId` admits a KMS key ARN and an alias ARN and nothing else; a
/// value outside that expression is refused stating the member, the value and the expression,
/// and leaves no job behind.
///
/// The rows differ along the SPELLING the shape admits (a key ARN, an alias ARN, a bare key id,
/// a bare alias name), along the partition and Region the ARN names, and along the request
/// naming no key at all.
#[tokio::test]
async fn the_customer_encryption_key_must_be_a_kms_arn() {
    let emu = emulator();
    let key_id = "11111111-2222-3333-4444-555555555555";
    // (case, the value the request carries, whether this operation admits it)
    let rows: Vec<(&str, Option<String>, bool)> = vec![
        ("no key at all", None, true),
        (
            "a key ARN of the signing region",
            Some(format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{key_id}")),
            true,
        ),
        (
            "a key ARN of another region",
            Some(format!("arn:aws:kms:eu-west-1:{ACCOUNT}:key/{key_id}")),
            true,
        ),
        (
            "an alias ARN",
            Some(format!("arn:aws:kms:{REGION}:{ACCOUNT}:alias/evaluation-jobs")),
            true,
        ),
        ("a bare key id", Some(key_id.to_string()), false),
        (
            "a bare alias name",
            Some("alias/evaluation-jobs".to_string()),
            false,
        ),
        (
            "an ARN of another service",
            Some(format!("arn:aws:s3:{REGION}:{ACCOUNT}:key/{key_id}")),
            false,
        ),
    ];
    for (index, (case, value, admitted)) in rows.iter().enumerate() {
        let name = format!("encryption-key-{index}");
        let body = match value {
            None => evaluation_job_body(&name, &job_role_arn()),
            Some(value) => with(
                evaluation_job_body(&name, &job_role_arn()),
                json!({ "customerEncryptionKeyId": value }),
            ),
        };
        let answered = emu.call("POST", "/evaluation-jobs", Some(body)).await;
        if *admitted {
            assert_eq!(
                answered.status, 202,
                "case {case:?}: CreateEvaluationJob must answer 202, got {} {:?}",
                answered.status, answered.body
            );
            continue;
        }
        let value = value.as_deref().unwrap_or_default();
        assert_refused(
            &answered,
            case,
            400,
            "ValidationException",
            &format!(
                "1 validation error detected: Value '{value}' at 'customerEncryptionKeyId' \
                 failed to satisfy constraint: Member must satisfy regular expression pattern: \
                 {CUSTOMER_ENCRYPTION_KEY_ARN}"
            ),
        );
        assert!(
            !job_is_listed(&emu, case, &name).await,
            "case {case:?}: a refused create leaves no job under the name it carried"
        );
    }
}

// ---------------------------------------------------------------------------------------
// 2. Where the task type is validated.
// ---------------------------------------------------------------------------------------

/// RULE: a knowledge-base (RAG) evaluation job may carry a task type outside the model
/// evaluation's task set — the member applies to a model evaluation alone — while a model
/// evaluation naming the same one is refused with the enum clause stating that set.
///
/// The rows differ along the application type the request states, along the task type itself —
/// one outside the set and one the model declares — and along the position in the list the
/// offending entry sits at.
#[tokio::test]
async fn a_task_type_is_validated_for_a_model_evaluation_only() {
    let emu = emulator();
    // (case, the task types the list carries, the application type, the clause's member path —
    // `None` where the request is admitted)
    type Row = (&'static str, Vec<&'static str>, Option<&'static str>, Option<&'static str>);
    let rows: Vec<Row> = vec![
        (
            "a knowledge-base job outside the set",
            vec![KNOWLEDGE_BASE_TASK_TYPE],
            Some("RagEvaluation"),
            None,
        ),
        (
            "a knowledge-base job behind a modelled task type",
            vec!["Summarization", KNOWLEDGE_BASE_TASK_TYPE],
            Some("RagEvaluation"),
            None,
        ),
        (
            "a knowledge-base job inside the set",
            vec!["Summarization"],
            Some("RagEvaluation"),
            None,
        ),
        (
            "a model evaluation inside the set",
            vec!["Summarization"],
            Some("ModelEvaluation"),
            None,
        ),
        (
            "a model evaluation outside the set",
            vec![KNOWLEDGE_BASE_TASK_TYPE],
            Some("ModelEvaluation"),
            Some("evaluationConfig.automated.datasetMetricConfigs.1.member.taskType"),
        ),
        (
            "a job stating no application type",
            vec![KNOWLEDGE_BASE_TASK_TYPE],
            None,
            Some("evaluationConfig.automated.datasetMetricConfigs.1.member.taskType"),
        ),
    ];
    for (index, (case, task_types, application_type, path)) in rows.iter().enumerate() {
        let name = format!("task-type-{index}");
        let configs: Vec<Value> = task_types
            .iter()
            .map(|task_type| {
                json!({
                    "taskType": task_type,
                    "dataset": { "name": "custom-prompts" },
                    "metricNames": ["Builtin.Accuracy"],
                })
            })
            .collect();
        let mut body = with(
            evaluation_job_body(&name, &job_role_arn()),
            json!({
                "evaluationConfig": { "automated": { "datasetMetricConfigs": configs } },
            }),
        );
        if let Some(application_type) = application_type {
            body["applicationType"] = json!(application_type);
        }
        let answered = emu.call("POST", "/evaluation-jobs", Some(body)).await;
        match path {
            Some(path) => {
                assert_refused(
                    &answered,
                    case,
                    400,
                    "ValidationException",
                    &format!(
                        "1 validation error detected: Value '{KNOWLEDGE_BASE_TASK_TYPE}' at \
                         '{path}' failed to satisfy constraint: Member must satisfy enum value \
                         set: {MODEL_EVALUATION_TASK_TYPES}"
                    ),
                );
                assert!(
                    !job_is_listed(&emu, case, &name).await,
                    "case {case:?}: a refused create leaves no job behind"
                );
            }
            None => {
                assert_eq!(
                    answered.status, 202,
                    "case {case:?}: CreateEvaluationJob must answer 202, got {} {:?}",
                    answered.status, answered.body
                );
                // Read back through the job's own read, so the task type the create accepted is
                // the one a later caller finds.
                let arn = answered.text("jobArn");
                let read = emu
                    .call("GET", &format!("/evaluation-jobs/{}", label(&arn)), None)
                    .await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: GetEvaluationJob must answer 200, got {} {:?}",
                    read.status, read.body
                );
                let configured = read.get("evaluationConfig");
                let reported: Vec<String> = configured
                    .get("automated")
                    .and_then(|automated| automated.get("datasetMetricConfigs"))
                    .and_then(Value::as_array)
                    .map(|entries| {
                        entries
                            .iter()
                            .filter_map(|entry| entry.get("taskType").and_then(Value::as_str))
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                assert_eq!(
                    reported,
                    task_types.iter().map(|task| (*task).to_string()).collect::<Vec<_>>(),
                    "case {case:?}: the read reports the task types the create carried, got \
                     {reported:?}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// 3. The session that has to be able to read the key.
// ---------------------------------------------------------------------------------------

/// RULE: a job encrypted under a customer managed key is accepted only where the authorities in
/// force on that key reach it for the principal submitting the job; a session they do not reach
/// is refused and leaves no job, and the identical request is served once that principal is
/// granted the permission.
///
/// Driven for an assumed-role session, because the account's own published credential holds no
/// identity-based policies at all: the rows differ along exactly the KMS grant in force on the
/// session.
#[tokio::test]
async fn a_session_that_cannot_read_the_key_creates_no_job() {
    let emu = emulator_with_kms_and_iam();
    given_session(&emu.engine);
    given_role(&emu.engine, JOB_ROLE, Some(&trust(None)));
    let key = create_key(&emu, "the job's encryption key").await;

    /// Everything this service's own gate and the job's pass-role step ask for, with `extra`
    /// added to it.
    fn policy(extra: Value) -> Value {
        let mut statements = vec![
            json!({ "Effect": "Allow", "Action": "bedrock:*", "Resource": "*" }),
            json!({ "Effect": "Allow", "Action": "iam:PassRole", "Resource": "*" }),
        ];
        if let Some(extra) = extra.as_object() {
            statements.push(Value::Object(extra.clone()));
        }
        json!({ "Version": "2012-10-17", "Statement": statements })
    }

    // (case, the KMS statement in force on the calling session, whether the create is served)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("no KMS permission at all", Value::Null, false),
        (
            "a KMS permission over another action",
            json!({ "Effect": "Allow", "Action": "kms:ListAliases", "Resource": "*" }),
            false,
        ),
        (
            "the read permission the submission needs",
            json!({ "Effect": "Allow", "Action": "kms:DescribeKey", "Resource": "*" }),
            true,
        ),
    ];
    for (index, (case, statement, served)) in rows.iter().enumerate() {
        given_role_policy(&emu.engine, Some(&policy(statement.clone())));
        let name = format!("session-key-{index}");
        let body = with(
            evaluation_job_body(&name, &job_role_arn()),
            json!({ "customerEncryptionKeyId": key.arn }),
        );
        let answered = emu
            .call_as(SESSION_KEY_ID, "POST", "/evaluation-jobs", Some(body))
            .await;
        if *served {
            assert_eq!(
                answered.status, 202,
                "case {case:?}: the identical request must be served, got {} {:?}",
                answered.status, answered.body
            );
            continue;
        }
        assert_refused(
            &answered,
            case,
            400,
            "ValidationException",
            NO_PERMISSION_TO_DESCRIBE_KEY,
        );
        assert!(
            !job_is_listed(&emu, case, &name).await,
            "case {case:?}: a refused create leaves no job behind"
        );
    }
}
