// SPDX-License-Identifier: CC0-1.0

//! WHICH value a `ValidationException` clause of this service quotes, and WHAT it quotes of
//! it, driven end to end over the same `MultiServiceRouter` the emulator boots
//! (`crate::support`).
//!
//! Three rules, each asserted over a SET of inputs rather than over one recorded request:
//!
//! 1. **An operation this service is recorded QUOTING states the value the member held for
//!    every member of its input and every constraint class**
//!    (`src/service/validation.rs`, `VALUE_QUOTING_OPERATIONS`): Amazon Bedrock's control
//!    plane answers one endpoint out of several request validators, and which one words an
//!    operation's refusals is a property of THAT OPERATION — so the clause quotes whatever
//!    the member's own shape and HTTP binding would otherwise have decided
//!    ([`a_quoting_operation_states_the_value_whatever_member_and_class_it_refuses`]).
//! 2. **A member the model marks `@sensitive` is quoted only where the service reads it off
//!    the request LINE**: the validator that words a refusal about the request BODY honours
//!    that marking and states the member's position alone, while a URI token is quoted as
//!    any other value is
//!    ([`a_sensitive_member_is_quoted_only_where_it_is_read_off_the_request_line`]).
//! 3. **What a clause quotes is the value the REQUEST carried, whole**: the framework's own
//!    validating walk stores what IT chose to — a prefix of a long value, the element count
//!    of a collection — and the clause states the value that arrived instead
//!    ([`a_clause_quotes_the_whole_value_the_request_carried`],
//!    [`a_collection_clause_quotes_the_list_the_member_held`]).
//!
//! Beside them, the two value sets this service PUBLISHES for the enums an evaluation job's
//! surface reaches ([`a_published_enum_listing_is_stated_wherever_that_enum_is_reached`]):
//! the membership and the ORDER are service metadata the public model does not carry, so an
//! enum clause states the published listing wherever that enum is reached rather than the
//! model's declaration order.
//!
//! Every member, bound, pattern and declared value set cited below comes from the model
//! (`smithy_query(query="operation",operation="CreateEvaluationJob,GetEvaluationJob,StopEvaluationJob,BatchDeleteEvaluationJob,ListEvaluationJobs,ListCustomModelDeployments")`,
//! `smithy_query(query="shape",shape="EvaluationJobIdentifier,EvaluationJobDescription,ApplicationType,EvaluationJobStatus,MaxResults")`).

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator};

/// `ApplicationType`'s value set as this service PUBLISHES it: the two values the model
/// declares (`ModelEvaluation`, `RagEvaluation`) and the one the live service advertises
/// beside them, in the order it lists them.
const APPLICATION_TYPE: &str = "[AgentEvaluation, ModelEvaluation, RagEvaluation]";

/// `EvaluationJobStatus`'s value set as this service PUBLISHES it: the six values the model
/// declares (`InProgress, Completed, Failed, Stopping, Stopped, Deleting`) in the order the
/// service lists them, which is no order the model carries.
const EVALUATION_JOB_STATUS: &str = "[Deleting, Completed, Stopped, InProgress, Stopping, Failed]";

/// `EvaluationJobIdentifier`'s `@length` maximum: the bound an over-long identifier breaks.
const EVALUATION_JOB_IDENTIFIER_MAX_LENGTH: usize = 1011;

/// `EvaluationJobDescription`'s `@length` maximum, the other bound a `@sensitive` member of
/// this surface carries.
const EVALUATION_JOB_DESCRIPTION_MAX_LENGTH: usize = 200;

/// A `CreateEvaluationJob` body carrying the four `@required` members, valid in every part
/// but whatever `extra` overrides — so the refusal a row drives states ONE clause.
fn evaluation_job_body(extra: Value) -> Value {
    let mut body = json!({
        "jobName": "quoted-subject-job",
        "roleArn": "arn:aws:iam::000000000000:role/evaluation",
        "outputDataConfig": { "s3Uri": "s3://evaluation-output/results" },
        "evaluationConfig": {
            "automated": {
                "datasetMetricConfigs": [{
                    "taskType": "Summarization",
                    "dataset": { "name": "custom-prompts" },
                    "metricNames": ["Builtin.Accuracy"],
                }],
            },
        },
        "inferenceConfig": {
            "models": [{
                "bedrockModel": {
                    "modelIdentifier": "amazon.titan-text-lite-v1",
                    "inferenceParams": "{}",
                },
            }],
        },
    });
    for (member, value) in extra.as_object().cloned().unwrap_or_default() {
        body[&member] = value;
    }
    body
}

/// The ARN of an evaluation job whose resource id is `id`: inside
/// `EvaluationJobIdentifier`'s `@pattern` for twelve characters of `[a-z0-9]` and outside it
/// for anything else. No job need exist — the refusals here are read off the request.
fn evaluation_job_arn(id: &str) -> String {
    format!("arn:aws:bedrock:us-west-2:000000000000:evaluation-job/{id}")
}

/// The `message` one refusal carries, asserting it IS the modelled refusal first.
async fn refusal(emu: &Emulator, case: &str, method: &str, path: &str, body: Option<Value>) -> String {
    let reply = emu.call(method, path, body).await;
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    reply
        .get("message")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The whole envelope over one clause.
fn one_clause(subject: &str, member: &str, requirement: &str) -> String {
    format!("1 validation error detected: {subject} at '{member}' failed to satisfy constraint: {requirement}")
}

/// One request whose single offending member is the one under test.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The member path the clause is reported at.
    member: &'static str,
    /// The requirement the clause states.
    requirement: String,
    /// The value the clause must quote, or `None` where it states the position alone.
    quoted: Option<String>,
}

impl Row {
    /// The subject the clause must open with.
    fn subject(&self) -> String {
        match &self.quoted {
            Some(value) => format!("Value '{value}'"),
            None => "Value".to_string(),
        }
    }
}

/// Rule 1: an operation recorded quoting states the value for every member of its input and
/// every constraint class.
///
/// The rows differ along what the rule generalises over: which of the four recorded
/// operations answers (an evaluation job's create and batch delete, two listings), which
/// constraint class failed (an enumerated value set, a `@pattern`, a `@range` at both its
/// bounds, a collection's `@length` at both of its), where the value travelled (the request
/// body, a query-string parameter) and what the member's own shape would otherwise have
/// decided — `MaxResults` is a shape this service is recorded stating by position alone on
/// other listings, and `SortOrder` an enum it is, so these rows are exactly the ones the
/// shape rules would have left unquoted.
#[tokio::test]
async fn a_quoting_operation_states_the_value_whatever_member_and_class_it_refuses() {
    let emu = emulator();
    let batch: Vec<String> = (0..26)
        .map(|position| evaluation_job_arn(&format!("{:0>12}", format!("job{position}"))))
        .collect();
    let rows: Vec<Row> = vec![
        Row {
            case: "CreateEvaluationJob applicationType: an enum member in the body",
            method: "POST",
            path: "/evaluation-jobs".to_string(),
            body: Some(evaluation_job_body(
                json!({ "applicationType": "ModelEvaluations" }),
            )),
            member: "applicationType",
            requirement: format!("Member must satisfy enum value set: {APPLICATION_TYPE}"),
            quoted: Some("ModelEvaluations".to_string()),
        },
        Row {
            case: "CreateEvaluationJob jobName: a @pattern in the body",
            method: "POST",
            path: "/evaluation-jobs".to_string(),
            body: Some(evaluation_job_body(json!({ "jobName": "Not A Job Name" }))),
            member: "jobName",
            requirement: "Member must satisfy regular expression pattern: \
                          [a-z0-9](-*[a-z0-9]){0,62}"
                .to_string(),
            quoted: Some("Not A Job Name".to_string()),
        },
        Row {
            case: "BatchDeleteEvaluationJob jobIdentifiers: a collection past its maximum",
            method: "POST",
            path: "/evaluation-jobs/batch-delete".to_string(),
            body: Some(json!({ "jobIdentifiers": batch })),
            member: "jobIdentifiers",
            requirement: "Member must have length less than or equal to 25".to_string(),
            quoted: Some(format!("[{}]", batch.join(", "))),
        },
        Row {
            case: "BatchDeleteEvaluationJob jobIdentifiers: a collection below its minimum",
            method: "POST",
            path: "/evaluation-jobs/batch-delete".to_string(),
            body: Some(json!({ "jobIdentifiers": [] })),
            member: "jobIdentifiers",
            requirement: "Member must have length greater than or equal to 1".to_string(),
            quoted: Some("[]".to_string()),
        },
        Row {
            case: "ListCustomModelDeployments maxResults: a @range maximum in the query string",
            method: "GET",
            path: "/model-customization/custom-model-deployments?maxResults=1001".to_string(),
            body: None,
            member: "maxResults",
            requirement: "Member must have value less than or equal to 1000".to_string(),
            quoted: Some("1001".to_string()),
        },
        Row {
            case: "ListCustomModelDeployments maxResults: the same shape at its minimum",
            method: "GET",
            path: "/model-customization/custom-model-deployments?maxResults=0".to_string(),
            body: None,
            member: "maxResults",
            requirement: "Member must have value greater than or equal to 1".to_string(),
            quoted: Some("0".to_string()),
        },
        Row {
            case: "ListCustomModelDeployments nameContains: a @pattern on the same operation",
            method: "GET",
            path: "/model-customization/custom-model-deployments?nameContains=not%20a%20name"
                .to_string(),
            body: None,
            member: "nameContains",
            requirement: "Member must satisfy regular expression pattern: \
                          ([0-9a-zA-Z][_-]?){1,63}"
                .to_string(),
            quoted: Some("not a name".to_string()),
        },
        Row {
            case: "ListEvaluationJobs maxResults: the page-size shape on a second listing",
            method: "GET",
            path: "/evaluation-jobs?maxResults=1001".to_string(),
            body: None,
            member: "maxResults",
            requirement: "Member must have value less than or equal to 1000".to_string(),
            quoted: Some("1001".to_string()),
        },
        Row {
            case: "ListEvaluationJobs sortOrder: an enum stated by position alone elsewhere",
            method: "GET",
            path: "/evaluation-jobs?sortOrder=sideways".to_string(),
            body: None,
            member: "sortOrder",
            requirement: "Member must satisfy enum value set: [Descending, Ascending]".to_string(),
            quoted: Some("sideways".to_string()),
        },
    ];

    for row in &rows {
        let stated = refusal(&emu, row.case, row.method, &row.path, row.body.clone()).await;
        let expected = one_clause(&row.subject(), row.member, &row.requirement);
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            row.case
        );
    }
}

/// Rule 2: a member the model marks `@sensitive` is quoted where the service reads it off
/// the request LINE and stated by its position alone where it reads it out of the BODY.
///
/// Both halves are driven over ONE resource's own members, so the only thing that differs is
/// where the value travelled: `EvaluationJobDescription` is marked and carried in
/// `CreateEvaluationJob`'s body — an operation every other member of which is quoted
/// ([`a_quoting_operation_states_the_value_whatever_member_and_class_it_refuses`]) — while
/// `EvaluationJobIdentifier` is marked and carried in the `@httpLabel` of the job's read and
/// stop. The rows differ along the constraint class as well, so the decision is the member's
/// and not the class's.
#[tokio::test]
async fn a_sensitive_member_is_quoted_only_where_it_is_read_off_the_request_line() {
    let emu = emulator();
    let overlong_description = "d".repeat(EVALUATION_JOB_DESCRIPTION_MAX_LENGTH + 1);
    let unreadable_identifier = evaluation_job_arn("NOT-AN-ID");
    let rows: Vec<Row> = vec![
        Row {
            case: "CreateEvaluationJob jobDescription: a marked member outside its @pattern",
            method: "POST",
            path: "/evaluation-jobs".to_string(),
            body: Some(evaluation_job_body(json!({ "jobDescription": "\n" }))),
            member: "jobDescription",
            requirement: "Member must satisfy regular expression pattern: .+".to_string(),
            quoted: None,
        },
        Row {
            case: "CreateEvaluationJob jobDescription: the same member past its @length",
            method: "POST",
            path: "/evaluation-jobs".to_string(),
            body: Some(evaluation_job_body(
                json!({ "jobDescription": overlong_description }),
            )),
            member: "jobDescription",
            requirement: format!(
                "Member must have length less than or equal to \
                 {EVALUATION_JOB_DESCRIPTION_MAX_LENGTH}"
            ),
            quoted: None,
        },
        Row {
            case: "GetEvaluationJob jobIdentifier: a marked member in a URI label",
            method: "GET",
            path: format!("/evaluation-jobs/{}", label(&unreadable_identifier)),
            body: None,
            member: "jobIdentifier",
            requirement: "Member must satisfy regular expression pattern: \
                          (arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:evaluation-job/\
                          [a-z0-9]{12})"
                .to_string(),
            quoted: Some(unreadable_identifier.clone()),
        },
        Row {
            case: "StopEvaluationJob jobIdentifier: the same member on a second operation",
            method: "POST",
            path: format!("/evaluation-job/{}/stop", label(&unreadable_identifier)),
            body: None,
            member: "jobIdentifier",
            requirement: "Member must satisfy regular expression pattern: \
                          (arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:evaluation-job/\
                          [a-z0-9]{12})"
                .to_string(),
            quoted: Some(unreadable_identifier.clone()),
        },
    ];

    for row in &rows {
        let stated = refusal(&emu, row.case, row.method, &row.path, row.body.clone()).await;
        let expected = one_clause(&row.subject(), row.member, &row.requirement);
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            row.case
        );
    }

    // The invariant the whole-message assertions rest on, stated on its own so a failure
    // names it: nothing of a marked BODY member's value reaches the sentence.
    let stated = refusal(
        &emu,
        "CreateEvaluationJob jobDescription: no part of the value is disclosed",
        "POST",
        "/evaluation-jobs",
        Some(evaluation_job_body(
            json!({ "jobDescription": "secret prompt text" }),
        )),
    )
    .await;
    assert!(
        !stated.contains("secret") && !stated.contains("Value '"),
        "case \"CreateEvaluationJob jobDescription: no part of the value is disclosed\": the \
         marked member's value must not reach the sentence, got {stated:?}"
    );
}

/// Rule 3: a clause quotes the WHOLE value the request carried, however long it is.
///
/// The rows differ along the length of the refused value, spanning the framework validating
/// walk's own 256-byte echo ceiling in both directions — below it, one byte past it, well
/// past it, and at the member's own declared `@length` maximum — and along the constraint
/// class, since the value one byte past that maximum breaks the bound rather than the
/// expression. Every row carries the value in the `@httpLabel` of an evaluation job's read,
/// a member the model marks `@sensitive`, so the quoting is the one rule 2 admits.
#[tokio::test]
async fn a_clause_quotes_the_whole_value_the_request_carried() {
    let emu = emulator();
    // (case, the identifier the request carries)
    let rows: Vec<(&str, String)> = vec![
        ("a value well inside the walk's echo ceiling", "x".repeat(32)),
        ("a value one byte inside it", "x".repeat(255)),
        ("a value one byte past it", "x".repeat(257)),
        ("a value several times past it", "x".repeat(900)),
        (
            "a value at the member's declared maximum",
            "x".repeat(EVALUATION_JOB_IDENTIFIER_MAX_LENGTH),
        ),
    ];
    for (case, identifier) in &rows {
        let stated = refusal(
            &emu,
            case,
            "GET",
            &format!("/evaluation-jobs/{}", label(identifier)),
            None,
        )
        .await;
        let expected = one_clause(
            &format!("Value '{identifier}'"),
            "jobIdentifier",
            "Member must satisfy regular expression pattern: \
             (arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:evaluation-job/[a-z0-9]{12})",
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // One byte PAST the declared maximum, which is a well-formed identifier of an over-long
    // partition: the length bound is the one requirement it breaks, and the clause quotes the
    // whole 1012-byte value rather than an elision of it.
    let padding = "p".repeat(EVALUATION_JOB_IDENTIFIER_MAX_LENGTH + 1 - 67);
    let overlong = format!(
        "arn:aws-{padding}:bedrock:us-west-2:000000000000:evaluation-job/abcdef123456"
    );
    assert_eq!(
        overlong.len(),
        EVALUATION_JOB_IDENTIFIER_MAX_LENGTH + 1,
        "case \"one byte past the declared maximum\": the row must carry one byte past the \
         bound, got {} bytes",
        overlong.len()
    );
    let stated = refusal(
        &emu,
        "one byte past the declared maximum",
        "POST",
        &format!("/evaluation-job/{}/stop", label(&overlong)),
        None,
    )
    .await;
    let expected = one_clause(
        &format!("Value '{overlong}'"),
        "jobIdentifier",
        &format!(
            "Member must have length less than or equal to {EVALUATION_JOB_IDENTIFIER_MAX_LENGTH}"
        ),
    );
    assert_eq!(
        stated, expected,
        "case \"one byte past the declared maximum\": expected {expected:?}, got {stated:?}"
    );
    assert!(
        !stated.contains("bytes]"),
        "case \"one byte past the declared maximum\": the clause states the value and not an \
         elision of it, got {stated:?}"
    );
}

/// Rule 3 for a COLLECTION member: the clause quotes the list that member HELD, not the
/// framework's count of its elements.
///
/// The rows differ along how many elements the list carries and along which of them offend —
/// none (the list's own maximum is what broke), one, and all of them — because the value
/// quoted is the member's own whatever its elements are.
#[tokio::test]
async fn a_collection_clause_quotes_the_list_the_member_held() {
    let emu = emulator();
    let valid = |position: usize| evaluation_job_arn(&format!("{:0>12}", format!("job{position}")));
    // (case, the list the request carries, the requirement the clause states)
    let rows: Vec<(&str, Vec<String>, String)> = vec![
        (
            "26 valid identifiers: the collection's own maximum",
            (0..26).map(valid).collect(),
            "Member must have length less than or equal to 25".to_string(),
        ),
        (
            "one identifier outside the element shape's pattern",
            vec![evaluation_job_arn("NOT-AN-ID")],
            format!(
                "Member must satisfy constraint: [Member must have length less than or equal to \
                 {EVALUATION_JOB_IDENTIFIER_MAX_LENGTH}, Member must have length greater than or \
                 equal to 0, Member must satisfy regular expression pattern: \
                 (arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{{1,20}}:[0-9]{{12}}:evaluation-job/\
                 [a-z0-9]{{12}})]"
            ),
        ),
        (
            "one valid identifier beside one that is no ARN at all",
            vec![valid(0), "not-a-job".to_string()],
            format!(
                "Member must satisfy constraint: [Member must have length less than or equal to \
                 {EVALUATION_JOB_IDENTIFIER_MAX_LENGTH}, Member must have length greater than or \
                 equal to 0, Member must satisfy regular expression pattern: \
                 (arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{{1,20}}:[0-9]{{12}}:evaluation-job/\
                 [a-z0-9]{{12}})]"
            ),
        ),
    ];
    for (case, submitted, requirement) in &rows {
        let stated = refusal(
            &emu,
            case,
            "POST",
            "/evaluation-jobs/batch-delete",
            Some(json!({ "jobIdentifiers": submitted })),
        )
        .await;
        let expected = one_clause(
            &format!("Value '[{}]'", submitted.join(", ")),
            "jobIdentifiers",
            requirement,
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        // The invariants the whole-message assertion rests on: every element the request
        // carried is in the value, and the count the framework stores for a collection is
        // not.
        for element in submitted {
            assert!(
                stated.contains(element.as_str()),
                "case {case:?}: the value quoted is the whole list the member held, got \
                 {stated:?}"
            );
        }
        assert!(
            !stated.contains(&format!("{} items", submitted.len())),
            "case {case:?}: the clause states the list and not a count of it, got {stated:?}"
        );
    }
}

/// The value set an enum clause states is the one this service PUBLISHES for that enum, in
/// the order it lists it, wherever that enum is reached.
///
/// Two enums, each reached from two surfaces: `ApplicationType` as a body member of the
/// evaluation job's create and as a query-string filter of its listing, and
/// `EvaluationJobStatus` as that listing's status filter over two values outside the set. The
/// rows also differ in the value they offend with, which the clause quotes beside the set.
#[tokio::test]
async fn a_published_enum_listing_is_stated_wherever_that_enum_is_reached() {
    let emu = emulator();
    let rows: Vec<Row> = vec![
        Row {
            case: "ApplicationType in CreateEvaluationJob's body",
            method: "POST",
            path: "/evaluation-jobs".to_string(),
            body: Some(evaluation_job_body(
                json!({ "applicationType": "AgentEvaluations" }),
            )),
            member: "applicationType",
            requirement: format!("Member must satisfy enum value set: {APPLICATION_TYPE}"),
            quoted: Some("AgentEvaluations".to_string()),
        },
        Row {
            case: "ApplicationType in ListEvaluationJobs' query string",
            method: "GET",
            path: "/evaluation-jobs?applicationTypeEquals=Model".to_string(),
            body: None,
            member: "applicationTypeEquals",
            requirement: format!("Member must satisfy enum value set: {APPLICATION_TYPE}"),
            quoted: Some("Model".to_string()),
        },
        Row {
            case: "EvaluationJobStatus differing from a modelled value only in case",
            method: "GET",
            path: "/evaluation-jobs?statusEquals=completed".to_string(),
            body: None,
            member: "statusEquals",
            requirement: format!("Member must satisfy enum value set: {EVALUATION_JOB_STATUS}"),
            quoted: Some("completed".to_string()),
        },
        Row {
            case: "EvaluationJobStatus over a word of no vocabulary at all",
            method: "GET",
            path: "/evaluation-jobs?statusEquals=Pending".to_string(),
            body: None,
            member: "statusEquals",
            requirement: format!("Member must satisfy enum value set: {EVALUATION_JOB_STATUS}"),
            quoted: Some("Pending".to_string()),
        },
    ];

    for row in &rows {
        let stated = refusal(&emu, row.case, row.method, &row.path, row.body.clone()).await;
        let expected = one_clause(&row.subject(), row.member, &row.requirement);
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            row.case
        );
    }
}
