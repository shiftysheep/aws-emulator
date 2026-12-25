// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the `RoleArn` member of `StartPipelineExecution`: the identity
//! a pipeline run is performed as.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one recorded call: a run
//! of a pipeline the caller's own account holds is performed as the role that pipeline
//! carries — "you can't specify it for a pipeline that you create, because its executions use
//! the pipeline's role"
//! (`smithy_query(query="doc",shape="StartPipelineExecutionRequest",member="RoleArn")`) — so
//! a start naming a role for such a pipeline is refused 400 `ValidationException` and
//! records NOTHING: no run is listed for the pipeline, the pipeline reports no `LastRunTime`,
//! and the `ClientRequestToken` the refused call carried is still free to start a run.
//!
//! Nothing here sleeps or asserts on the wall clock: every assertion holds the instant the
//! call answers.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state;

use super::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
use super::pipeline_lifecycle::{create_body, definition, step, token};

/// `RoleArn`'s modelled bounds, which every value a case sends is inside
/// (`smithy_query(query="shape",shape="RoleArn")` answers `len 20..2048`, pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`). The SHORTEST value that
/// pattern admits is already longer than the modelled minimum, so the minimum is not a value
/// a case can send.
const ROLE_ARN_MAX: usize = 2048;

/// Create a one-step pipeline under `name`, answering its `PipelineArn`.
async fn pipeline(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .ok(
            "CreatePipeline",
            &create_body(name, &definition(json!([step("Only", &[])])), &token(name)),
        )
        .await;
    str_field(&created, "PipelineArn")
}

/// A `StartPipelineExecution` body naming `name` with `request_token`, plus whatever
/// optional members `extra` carries.
fn start_body(name: &str, request_token: &str, extra: &Value) -> Value {
    let mut body = json!({ "PipelineName": name, "ClientRequestToken": request_token });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            body[member.as_str()] = value.clone();
        }
    }
    body
}

/// The `PipelineExecutionArn`s `ListPipelineExecutions` reports for the pipeline `name`.
async fn listed(emulator: &Emulator, name: &str) -> Vec<String> {
    let listing = emulator
        .ok("ListPipelineExecutions", &json!({ "PipelineName": name }))
        .await;
    listing
        .get("PipelineExecutionSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a PipelineExecutionSummaries list in {listing}"))
        .iter()
        .map(|summary| str_field(summary, "PipelineExecutionArn"))
        .collect()
}

/// RULE: a start that names a `RoleArn` for a pipeline the caller's own account holds is
/// refused 400 `ValidationException` with the service's fixed sentence, whatever role the
/// value names and whichever other members the start carried, and the refused start records
/// nothing at all.
#[tokio::test]
async fn a_role_arn_named_for_this_accounts_pipeline_is_refused_and_records_nothing() {
    let emulator = Emulator::new();
    let pipeline_arn = pipeline(&emulator, "owned").await;

    // The longest role ARN the member admits: the modelled maximum, filled out in the role
    // name the pattern's character class allows.
    let prefix = format!("arn:aws:iam::{ACCOUNT}:role/");
    let longest = format!("{prefix}{}", "a".repeat(ROLE_ARN_MAX - prefix.len()));

    // Rows differ along WHICH role the start names — the pipeline's own, another role of
    // this account, one with a path, one written without the separator the pattern makes
    // optional, one of another account, one of another partition, and one at the modelled
    // maximum length — and along what else the start carried and how it named the pipeline.
    let cases: Vec<(&str, String, Value)> = vec![
        (
            "the-pipelines-own-role",
            format!("arn:aws:iam::{ACCOUNT}:role/service-role/pipeline-role"),
            json!({}),
        ),
        (
            "another-role-of-this-account",
            format!("arn:aws:iam::{ACCOUNT}:role/another-execution-role"),
            json!({ "PipelineExecutionDisplayName": "named-run" }),
        ),
        (
            "a-role-with-a-path",
            format!("arn:aws:iam::{ACCOUNT}:role/team/nested/pipeline-role"),
            json!({ "PipelineExecutionDescription": "a run the service never starts" }),
        ),
        (
            "a-role-without-the-optional-separator",
            format!("arn:aws:iam::{ACCOUNT}:rolepipeline"),
            json!({}),
        ),
        (
            "a-role-of-another-account",
            "arn:aws:iam::210987654321:role/cross-account-role".to_string(),
            json!({ "MlflowExperimentName": "an-experiment" }),
        ),
        (
            "a-role-of-another-partition",
            format!("arn:aws-us-gov:iam::{ACCOUNT}:role/gov-role"),
            json!({ "PipelineVersionId": 1 }),
        ),
        ("the-longest-admitted-role", longest, json!({})),
        (
            "the-pipeline-named-by-arn",
            format!("arn:aws:iam::{ACCOUNT}:role/by-arn-role"),
            json!({ "PipelineName": pipeline_arn.clone() }),
        ),
    ];

    for (case, role, extra) in cases {
        let mut body = start_body("owned", &token(case), &extra);
        body["RoleArn"] = json!(role);
        let (status, parsed) = emulator.call("StartPipelineExecution", &body).await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {parsed}"
        );
        assert_eq!(
            message(&parsed),
            state::EXECUTION_ROLE_ARN_NOT_SUPPORTED,
            "case {case:?}: expected the service's own sentence, got {parsed}"
        );
        assert!(
            parsed.get("PipelineExecutionArn").is_none(),
            "case {case:?}: a refused start mints no execution ARN, got {parsed}"
        );

        // Nothing was recorded: the pipeline's history holds no run, and the pipeline
        // itself was never run.
        let runs = listed(&emulator, "owned").await;
        assert!(
            runs.is_empty(),
            "case {case:?}: a refused start is in no execution history, got {runs:?}"
        );
        let described = emulator
            .ok("DescribePipeline", &json!({ "PipelineName": "owned" }))
            .await;
        assert!(
            described.get("LastRunTime").is_none(),
            "case {case:?}: a refused start leaves the pipeline unrun, got {described}"
        );
    }

    // The refusal is about the MEMBER, not about the pipeline or the tokens those calls
    // carried: the same pipeline starts a run the moment a start leaves `RoleArn` out, and
    // a token a refused call carried is still free to start one.
    let reused = token("the-pipelines-own-role");
    let started = emulator
        .ok(
            "StartPipelineExecution",
            &start_body("owned", &reused, &json!({})),
        )
        .await;
    let execution_arn = str_field(&started, "PipelineExecutionArn");
    assert!(
        execution_arn.starts_with(&format!("{pipeline_arn}/execution/")),
        "case \"no-role-arn\": the start records a run of the pipeline, got {started}"
    );
    let runs = listed(&emulator, "owned").await;
    assert_eq!(
        runs,
        vec![execution_arn],
        "case \"no-role-arn\": the account holds the one run that was started, got {runs:?}"
    );
}

/// RULE: the refusal is settled per pipeline, so it holds for every pipeline this account
/// holds — however many runs that pipeline has already had and whatever its definition
/// declares — and the history each of them reports is exactly the runs that were started.
#[tokio::test]
async fn the_refusal_holds_for_every_pipeline_this_account_holds() {
    let emulator = Emulator::new();
    let role = format!("arn:aws:iam::{ACCOUNT}:role/service-role/pipeline-role");

    // Rows differ along how many runs of the pipeline were already started before the start
    // that names a role: none, one, and two.
    for already_started in 0..3_usize {
        let case = format!("already-started-{already_started}");
        pipeline(&emulator, &case).await;
        // The listing has an order of its own, so a case compares the SET of runs it holds.
        let mut expected: Vec<String> = Vec::new();
        for run in 0..already_started {
            let started = emulator
                .ok(
                    "StartPipelineExecution",
                    &start_body(&case, &token(&format!("{case}-{run}")), &json!({})),
                )
                .await;
            expected.push(str_field(&started, "PipelineExecutionArn"));
        }

        let mut body = start_body(&case, &token(&format!("{case}-with-role")), &json!({}));
        body["RoleArn"] = json!(role);
        let (status, parsed) = emulator.call("StartPipelineExecution", &body).await;
        assert_eq!(
            (status, error_code(&parsed).as_str(), message(&parsed)),
            (
                400,
                "ValidationException",
                state::EXECUTION_ROLE_ARN_NOT_SUPPORTED.to_string()
            ),
            "case {case:?}: expected the fixed refusal, got {status} with {parsed}"
        );

        // The history holds the runs that WERE started and nothing else, read twice: a run
        // nothing started cannot appear in a later listing either.
        expected.sort();
        for reading in 0..2 {
            let mut runs = listed(&emulator, &case).await;
            runs.sort();
            assert_eq!(
                runs, expected,
                "case {case:?} reading {reading}: the history holds the started runs alone, \
                 got {runs:?}"
            );
        }
    }
}
