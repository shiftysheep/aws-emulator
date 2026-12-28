// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `StartMLEvaluationTaskRun`: the task run that estimates the quality
//! of ONE machine learning transform.
//!
//! RULE: an evaluation "uses some of those examples to learn from them. The rest of the
//! labels are used as a test to estimate quality", so the labelled examples a transform has
//! been taught are what the task is carried out over. A transform this account holds that
//! holds labels therefore starts an evaluation: the call mints a `TaskRunId`, records the run
//! on that transform in `STARTING` with the `EVALUATION` task type and no other kind's
//! properties, and answers that id — which is then one of the historic runs the transform's
//! task run listing reports. A transform holding NO label, whether it never held one or no
//! longer holds one, has neither half of what the task needs and is refused with the
//! operation's modelled `MLTransformNotReadyException`, worded in the fixed sentence that
//! states the state such a call needs and carries no part of the request at all; a
//! `TransformId` this account holds no transform under is refused with its modelled
//! `EntityNotFoundException`, which does name the handle it could not resolve. Neither refusal
//! records a run, and no start moves the transform's own definition — a start runs a task
//! over the transform rather than modifying it.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, and the labels a
//! transform is taught arrive the one way this service learns them: a label file staged
//! through Amazon S3's own `PutObject` and imported with `StartImportLabelsTaskRun`. So what
//! is asserted is HTTP behaviour over state the data plane really holds.
//!
//! The rows differ along what the rule generalises over: how many labels the transform holds
//! and under how many columns, how it came to hold them (one upload, two combined uploads, an
//! upload that replaced the set), why a transform holds none (never taught, taught a file of
//! labels that holds none, an import the object store could not serve, a set replaced by an
//! empty one) and the form of a `TransformId` that addresses no transform.
//!
//! The due instant a run's terminal status falls at is moved THROUGH THE STORE rather than
//! slept for ([`crate::ml_task_runs::set_due_instant`]), so every transition here is
//! deterministic.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    messages, ML_TASK_RUN_STATUS_STARTING, ML_TASK_RUN_STATUS_TIMEOUT,
    ML_TASK_RUN_TIMED_OUT_MESSAGE, ML_TASK_TYPE_EVALUATION, TRANSFORM_STATUS_NOT_READY,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::column_statistics_computation::emulator_with_s3;
use crate::ml_task_runs::{set_due_instant, walk_already_past};
use crate::ml_transforms::given_transform;
use crate::wire::{call, error_code, error_message, ok, s3_client, ACCOUNT_ID};

/// The bucket every label file below is staged in.
const BUCKET: &str = "glue-ml-evaluation-labels";

/// An emulator with Glue AND Amazon S3 on one engine, holding the bucket the label files
/// live in: an import really reads the object a test stages, so the labels an evaluation is
/// gated on are labels the data plane holds.
async fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = emulator_with_s3();
    s3_client(&router)
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the bucket {BUCKET} must be created, got {error:?}"));
    (router, engine)
}

/// Where the label file of one case lives.
fn input_path(case_key: &str) -> String {
    format!("s3://{BUCKET}/uploads/{case_key}.csv")
}

/// Stage one label file at `path` (an `s3://bucket/key` value).
async fn stage_label_file(router: &MultiServiceRouter, path: &str, body: &str) {
    let key = path
        .strip_prefix(&format!("s3://{BUCKET}/"))
        .unwrap_or_else(|| panic!("the staged path {path} must live in {BUCKET}"));
    s3_client(router)
        .put_object()
        .bucket(BUCKET)
        .key(key)
        .body(aws_sdk_s3::primitives::ByteStream::from(
            body.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("the label file {key} must be stored, got {error:?}"));
}

/// Teach `transform` the labels of the file `body`, staged for `case_key`, either combining
/// them with the labels already held or replacing those.
async fn import_labels(
    router: &MultiServiceRouter,
    transform: &str,
    case_key: &str,
    body: &str,
    replace: bool,
) {
    let path = input_path(case_key);
    stage_label_file(router, &path, body).await;
    ok(
        router,
        "StartImportLabelsTaskRun",
        &json!({
            "TransformId": transform,
            "InputS3Path": path,
            "ReplaceAllLabels": replace,
        }),
    )
    .await;
}

/// Start an evaluation of `transform` and answer the status and body the service sent.
async fn start_evaluation(router: &MultiServiceRouter, transform: &str) -> (u16, Value) {
    call(
        router,
        "StartMLEvaluationTaskRun",
        &json!({ "TransformId": transform }),
    )
    .await
}

/// The `TaskRunId` a served start reports.
async fn evaluation_run(router: &MultiServiceRouter, transform: &str) -> String {
    let (status, answered) = start_evaluation(router, transform).await;
    assert_eq!(
        status, 200,
        "an evaluation of a labelled transform must be served, got {status} with {answered}"
    );
    answered
        .get("TaskRunId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("StartMLEvaluationTaskRun must answer a TaskRunId, got {answered}")
        })
        .to_string()
}

/// What `GetMLTaskRun` reports for one run of one transform.
async fn get_run(router: &MultiServiceRouter, transform: &str, run_id: &str) -> Value {
    ok(
        router,
        "GetMLTaskRun",
        &json!({ "TransformId": transform, "TaskRunId": run_id }),
    )
    .await
}

/// Every task run `GetMLTaskRuns` reports for one transform.
async fn run_history(router: &MultiServiceRouter, transform: &str) -> Vec<Value> {
    let listed = ok(
        router,
        "GetMLTaskRuns",
        &json!({ "TransformId": transform }),
    )
    .await;
    listed
        .get("TaskRuns")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("GetMLTaskRuns must report TaskRuns, got {listed}"))
        .clone()
}

/// How many `EVALUATION` runs a transform's history holds.
async fn evaluation_runs_recorded(router: &MultiServiceRouter, transform: &str) -> usize {
    run_history(router, transform)
        .await
        .iter()
        .filter(|run| {
            run.pointer("/Properties/TaskType").and_then(Value::as_str)
                == Some(ML_TASK_TYPE_EVALUATION)
        })
        .count()
}

/// What `GetMLTransform` reports for one transform.
async fn get_transform(router: &MultiServiceRouter, transform: &str) -> Value {
    ok(
        router,
        "GetMLTransform",
        &json!({ "TransformId": transform }),
    )
    .await
}

/// One row of the served table: the case, its key in the object store, the label file
/// staged for it and how many LABELS that file holds — counted in the row rather than from
/// its lines, because a quoted cell may hold a newline of its own.
type LabelledRow<'a> = (&'a str, &'a str, &'a str, i64);

#[tokio::test]
async fn a_transform_holding_labels_starts_an_evaluation_task_run() {
    let rows: &[LabelledRow<'_>] = &[
        (
            "one label",
            "one-label",
            "labeling_set_id,label,name\nset-1,0,alice\n",
            1,
        ),
        (
            "three labels",
            "three-labels",
            "labeling_set_id,label,name\nset-1,0,alice\nset-1,0,alicia\nset-1,1,bob\n",
            3,
        ),
        (
            "a wider header",
            "wide-header",
            "labeling_set_id,label,id,first,last,town\nset-1,0,1,alice,a,ajo\nset-1,1,2,bob,b,bly\n",
            2,
        ),
        (
            "columns of the labeller's own naming",
            "own-columns",
            "set,answer,who\ns1,yes,alice\n",
            1,
        ),
    ];

    for (case, key, file, labels) in rows {
        let (router, engine) = emulator().await;
        let transform = given_transform(&router, "evaluated", Value::Null).await;
        import_labels(&router, &transform, key, file, false).await;
        // The labels really arrived: the transform reports the set it was taught.
        let taught = get_transform(&router, &transform).await;
        assert_eq!(
            taught.get("LabelCount").and_then(Value::as_i64),
            Some(*labels),
            "case {case:?}: expected the transform to hold {labels} labels, got {taught}"
        );

        let run_id = evaluation_run(&router, &transform).await;
        assert!(
            !run_id.is_empty(),
            "case {case:?}: the start must mint a TaskRunId"
        );

        // The run is in flight when the start answers: the clock owes it its end.
        let started = get_run(&router, &transform, &run_id).await;
        assert_eq!(
            started.get("Status").and_then(Value::as_str),
            Some(ML_TASK_RUN_STATUS_STARTING),
            "case {case:?}: expected the run in {ML_TASK_RUN_STATUS_STARTING}, got {started}"
        );
        assert_eq!(
            started.pointer("/Properties/TaskType").and_then(Value::as_str),
            Some(ML_TASK_TYPE_EVALUATION),
            "case {case:?}: expected an {ML_TASK_TYPE_EVALUATION} run, got {started}"
        );
        assert_eq!(
            started.get("TransformId").and_then(Value::as_str),
            Some(transform.as_str()),
            "case {case:?}: expected the run to belong to the transform evaluated, got {started}"
        );
        // An evaluation has no per-kind properties of its own, so the run carries none of
        // the other task kinds' either.
        for member in [
            "ImportLabelsTaskRunProperties",
            "ExportLabelsTaskRunProperties",
            "LabelingSetGenerationTaskRunProperties",
            "FindMatchesTaskRunProperties",
        ] {
            assert!(
                started
                    .pointer(&format!("/Properties/{member}"))
                    .is_none(),
                "case {case:?}: an evaluation run carries no {member}, got {started}"
            );
        }

        // It is one of the historic runs the transform's listing reports, and the only
        // evaluation of it.
        let evaluations = evaluation_runs_recorded(&router, &transform).await;
        assert_eq!(
            evaluations, 1,
            "case {case:?}: expected the one evaluation started to be recorded, got \
             {evaluations}"
        );

        // Nothing here runs a machine learning task, so the run consumes its transform's
        // budget and is terminated there, saying why, rather than reporting a quality
        // estimate nothing computed.
        set_due_instant(&engine, walk_already_past());
        let settled = get_run(&router, &transform, &run_id).await;
        assert_eq!(
            settled.get("Status").and_then(Value::as_str),
            Some(ML_TASK_RUN_STATUS_TIMEOUT),
            "case {case:?}: expected the run to come to rest in \
             {ML_TASK_RUN_STATUS_TIMEOUT}, got {settled}"
        );
        assert_eq!(
            settled.get("ErrorString").and_then(Value::as_str),
            Some(ML_TASK_RUN_TIMED_OUT_MESSAGE),
            "case {case:?}: expected the terminated run to say why, got {settled}"
        );

        // The start ran a task over the transform rather than modifying it: its definition,
        // its labels and its status are where the import left them, and no quality has been
        // estimated.
        let after = get_transform(&router, &transform).await;
        assert_eq!(
            after.get("LabelCount").and_then(Value::as_i64),
            Some(*labels),
            "case {case:?}: an evaluation must not move the labels held, got {after}"
        );
        assert_eq!(
            after.get("Status").and_then(Value::as_str),
            Some(TRANSFORM_STATUS_NOT_READY),
            "case {case:?}: an evaluation must not move the transform's status, got {after}"
        );
        assert!(
            after.get("EvaluationMetrics").is_none(),
            "case {case:?}: no quality was estimated, so no metrics are reported, got {after}"
        );
        assert_eq!(
            after.get("LastModifiedOn"),
            taught.get("LastModifiedOn"),
            "case {case:?}: an evaluation must not modify the transform, got {after}"
        );
    }
}

#[tokio::test]
async fn two_uploads_of_labels_leave_the_transform_ready_to_evaluate() {
    const FIRST: &str = "labeling_set_id,label,name\nset-1,0,alice\n";
    const SECOND: &str = "labeling_set_id,label,name\nset-2,0,carol\n";

    // The rows differ along how the labels the evaluation is carried out over came to be
    // held: two uploads combined, and a second upload that replaced the first set.
    for (case, replace, expected_labels) in [("combining", false, 2), ("replacing", true, 1)] {
        let (router, _engine) = emulator().await;
        let transform = given_transform(&router, "taught-twice", Value::Null).await;
        import_labels(&router, &transform, "first", FIRST, false).await;
        import_labels(&router, &transform, "second", SECOND, replace).await;

        let held = get_transform(&router, &transform).await;
        assert_eq!(
            held.get("LabelCount").and_then(Value::as_i64),
            Some(expected_labels),
            "case {case:?}: expected {expected_labels} labels held, got {held}"
        );
        let run_id = evaluation_run(&router, &transform).await;
        let started = get_run(&router, &transform, &run_id).await;
        assert_eq!(
            started.pointer("/Properties/TaskType").and_then(Value::as_str),
            Some(ML_TASK_TYPE_EVALUATION),
            "case {case:?}: expected an {ML_TASK_TYPE_EVALUATION} run, got {started}"
        );
    }
}

/// One row of the unlabelled table: the case and what is done to the transform before the
/// evaluation is asked for.
type UnlabelledRow<'a> = (&'a str, &'a str, Option<(&'a str, bool)>);

#[tokio::test]
async fn an_evaluation_of_an_unlabelled_transform_is_refused_and_starts_no_run() {
    // A header naming columns and no label under it, which is what a labelling file holds
    // before a human has answered any of its questions.
    const HEADER_ONLY: &str = "labeling_set_id,label,name\n";
    const ONE_LABEL: &str = "labeling_set_id,label,name\nset-1,0,alice\n";

    let rows: &[UnlabelledRow<'_>] = &[
        ("a transform nobody has taught", "untaught", None),
        (
            "a label file holding no label",
            "header-only",
            Some((HEADER_ONLY, false)),
        ),
        (
            "an upload that replaced the labels held with none",
            "replaced-by-none",
            Some((HEADER_ONLY, true)),
        ),
    ];

    for (case, key, upload) in rows {
        let (router, _engine) = emulator().await;
        let transform = given_transform(&router, "unlabelled", Value::Null).await;
        if let Some((file, replace)) = upload {
            // A set that was REPLACED by an empty one was taught labels first, so what is
            // refused is the state of the transform now and not whether it ever held one.
            if *replace {
                import_labels(&router, &transform, "taught-then-replaced", ONE_LABEL, false)
                    .await;
            }
            import_labels(&router, &transform, key, file, *replace).await;
        }

        let (status, answered) = start_evaluation(&router, &transform).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled MLTransformNotReadyException's 400, got \
             {status} with {answered}"
        );
        assert!(
            error_code(&answered).ends_with("MLTransformNotReadyException"),
            "case {case:?}: expected MLTransformNotReadyException, got {}",
            error_code(&answered)
        );
        let refusal = error_message(&answered);
        assert_eq!(
            refusal, messages::ML_TRANSFORM_NOT_IN_READY_STATE,
            "case {case:?}: expected the fixed state sentence, got {answered}"
        );
        // The sentence has NO variable part, so a transform of any id is refused in exactly
        // these words: neither the handle the request addressed nor the ambient account is in
        // it.
        for (part, value) in [
            ("the transform handle", transform.as_str()),
            ("the account", ACCOUNT_ID),
        ] {
            assert!(
                !refusal.contains(value),
                "case {case:?}: the refusal must not carry {part} {value:?}, got {refusal:?}"
            );
        }

        // A refusal starts nothing.
        let evaluations = evaluation_runs_recorded(&router, &transform).await;
        assert_eq!(
            evaluations, 0,
            "case {case:?}: a refused start must record no run, got {evaluations}"
        );

        // And teaching that same transform one label is all it takes for the very same call
        // to be served: readiness is read off the labels it holds.
        import_labels(&router, &transform, "taught", ONE_LABEL, true).await;
        let run_id = evaluation_run(&router, &transform).await;
        let started = get_run(&router, &transform, &run_id).await;
        assert_eq!(
            started.pointer("/Properties/TaskType").and_then(Value::as_str),
            Some(ML_TASK_TYPE_EVALUATION),
            "case {case:?}: expected the taught transform's {ML_TASK_TYPE_EVALUATION} run, got \
             {started}"
        );
    }
}

#[tokio::test]
async fn an_evaluation_of_a_transform_that_does_not_exist_is_refused() {
    let (router, _engine) = emulator().await;
    let deleted = given_transform(&router, "deleted", Value::Null).await;
    ok(
        &router,
        "DeleteMLTransform",
        &json!({ "TransformId": deleted }),
    )
    .await;

    // The `TransformId` forms that address no transform: one of the minted shape, one of
    // another shape entirely, and the id of a transform that was deleted.
    let rows: &[(&str, String)] = &[
        (
            "an id of the minted shape",
            "0123456789abcdef0123456789abcdef".to_string(),
        ),
        ("an id of another shape", "tfm-not-a-handle".to_string()),
        ("the id of a deleted transform", deleted.clone()),
    ];

    for (case, transform_id) in rows {
        let (status, answered) = start_evaluation(&router, transform_id).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled EntityNotFoundException's 400, got {status} \
             with {answered}"
        );
        assert!(
            error_code(&answered).ends_with("EntityNotFoundException"),
            "case {case:?}: expected EntityNotFoundException, got {}",
            error_code(&answered)
        );
        assert_eq!(
            error_message(&answered),
            format!("Cannot find MLTransform in account {ACCOUNT_ID} with handle {transform_id}"),
            "case {case:?}: expected the shared transform-miss sentence, got {answered}"
        );
    }
}
