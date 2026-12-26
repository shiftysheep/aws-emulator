// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHERE a data quality result a Glue ETL run published is reported.
//!
//! THE RULE UNDER TEST: a data quality result published from inside a job run is a result OF
//! that run — the publish states the job and the run its evaluation ran in as its dimensions, so
//! every read of this account's result namespace reports that job and that run, and a listing
//! narrowed to either admits exactly the results published out of it.
//!
//! That is what makes the publishing differential readable at all: a client that turns
//! publishing on and lists the results of its job sees the one its run published, and a client
//! that turns it off sees none for that run.
//!
//! The rows are a TABLE over what the rule generalises over: which member narrows the listing
//! (the job, the run, neither, and one naming another job), and whether the run that produced
//! the result published it.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, the script and the
//! data it reads are staged through Amazon S3's own `PutObject`, and each run is read back until
//! it has come to rest ([`crate::job_runs::run_at_rest`], through
//! [`crate::job_script_execution::run_to_rest`]) with the owed span made due THROUGH THE STORE —
//! so no outcome here depends on how fast the host runs.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::JOB_RUN_STATE_SUCCEEDED;

use crate::job_script_execution::{
    create_bucket, emulator_with_s3, run_to_rest, stage_script, BUCKET, ROLE_ARN, SCRIPTS,
};
use crate::wire::ok;

/// The `GlueVersion` the job here runs under.
const GLUE_VERSION: &str = "4.0";

/// The job whose runs publish, and the one no result is published out of.
const JOB: &str = "dq-published-identity";

/// A job of this account that published nothing: the listing narrowed to it admits no result.
const OTHER_JOB: &str = "dq-published-identity-other";

/// The records the ruleset is evaluated over.
const SOURCE: &str = "{\"id\": 1, \"city\": \"Berlin\"}\n{\"id\": 2, \"city\": \"Oslo\"}\n";

/// The ruleset every run evaluates: two rules the records satisfy, so the run succeeds.
const RULESET: &str = "Rules = [ RowCount > 0, IsComplete \"city\" ]";

/// The script every run executes: it evaluates the ruleset over the frame, with results
/// publishing decided by the run's own argument.
const EVALUATES_A_RULESET: &str = r#"
import sys

from awsglue.context import GlueContext
from awsglue.job import Job
from awsglue.utils import getResolvedOptions
from awsgluedq.transforms import EvaluateDataQuality
from pyspark.context import SparkContext

args = getResolvedOptions(
    sys.argv, ["JOB_NAME", "SOURCE_PATH", "RULESET", "CONTEXT", "PUBLISH"]
)
glue_context = GlueContext(SparkContext.getOrCreate())
job = Job(glue_context)
job.init(args["JOB_NAME"], args)
frame = glue_context.create_dynamic_frame.from_options(
    connection_type="s3",
    connection_options={"paths": [args["SOURCE_PATH"]]},
    format="json",
)
EvaluateDataQuality.apply(
    frame=frame,
    ruleset=args["RULESET"],
    publishing_options={
        "dataQualityEvaluationContext": args["CONTEXT"],
        "enableDataQualityResultsPublishing": args["PUBLISH"] == "true",
    },
)
job.commit()
"#;

/// The `CreateJob` body of a job whose script evaluates a ruleset.
fn job_body(name: &str, location: &str) -> Value {
    json!({
        "Name": name,
        "Role": ROLE_ARN,
        "GlueVersion": GLUE_VERSION,
        "WorkerType": "G.1X",
        "NumberOfWorkers": 2,
        "Command": { "Name": "glueetl", "ScriptLocation": location, "PythonVersion": "3" },
    })
}

/// The `ResultId`s `ListDataQualityResults` reports for `filter`.
async fn listed_results(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    filter: Value,
) -> Vec<String> {
    let request = if filter.as_object().is_some_and(|members| members.is_empty()) {
        json!({})
    } else {
        json!({ "Filter": filter })
    };
    let listed = ok(router, "ListDataQualityResults", &request).await;
    listed["Results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing reports a Results list, got {listed}"))
        .iter()
        .map(|result| {
            result["ResultId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every listed result carries a ResultId, got {listed}")
                })
                .to_string()
        })
        .collect()
}

/// A result a job run published is reported as a result of that run, and a listing narrowed to a
/// job or a run admits exactly the results published out of it.
#[tokio::test]
async fn a_published_result_names_the_job_run_it_was_evaluated_in() {
    let (router, engine) = emulator_with_s3();
    create_bucket(&router).await;
    stage_script(&router, "dq/source/input.json", SOURCE).await;
    let location = stage_script(
        &router,
        &format!("{SCRIPTS}published_identity.py"),
        EVALUATES_A_RULESET,
    )
    .await;
    ok(&router, "CreateJob", &job_body(JOB, &location)).await;
    ok(&router, "CreateJob", &job_body(OTHER_JOB, &location)).await;

    let case = "a run that leaves publishing on";
    let run = run_to_rest(
        &router,
        &engine,
        JOB,
        &json!({
            "--SOURCE_PATH": format!("s3://{BUCKET}/dq/source/"),
            "--RULESET": RULESET,
            "--CONTEXT": "published_identity",
            "--PUBLISH": "true",
        }),
    )
    .await;
    assert_eq!(
        run.get("JobRunState").and_then(Value::as_str),
        Some(JOB_RUN_STATE_SUCCEEDED),
        "case {case:?}: expected the run to come to rest in {JOB_RUN_STATE_SUCCEEDED}, got {run}"
    );
    let run_id = run
        .get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the run reports its own id, got {run}"))
        .to_string();

    // The whole namespace holds exactly the one result that run published, which is the result
    // every narrowed listing below is judged against.
    let published = listed_results(&router, case, json!({})).await;
    assert_eq!(
        published.len(),
        1,
        "case {case:?}: the run publishes exactly one result, got {published:?}"
    );
    let result_id = published[0].clone();

    // (case, the criteria the listing is narrowed by, the results it must admit)
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "narrowed to the job that published it",
            json!({ "JobName": JOB }),
            vec![result_id.clone()],
        ),
        (
            "narrowed to the run that published it",
            json!({ "JobRunId": run_id.clone() }),
            vec![result_id.clone()],
        ),
        (
            "narrowed to that job AND that run",
            json!({ "JobName": JOB, "JobRunId": run_id.clone() }),
            vec![result_id.clone()],
        ),
        (
            "narrowed to another job of this account",
            json!({ "JobName": OTHER_JOB }),
            Vec::new(),
        ),
        (
            "narrowed to a run this account never held",
            json!({ "JobRunId": "jr_0000000000000000000000000000000000000000000000000000000000000000" }),
            Vec::new(),
        ),
        (
            "narrowed to the right job and the wrong run",
            json!({ "JobName": JOB, "JobRunId": "jr_1111111111111111111111111111111111111111111111111111111111111111" }),
            Vec::new(),
        ),
    ];
    for (row, filter, expected) in rows {
        let admitted = listed_results(&router, row, filter.clone()).await;
        assert_eq!(
            admitted, expected,
            "case {row:?}: expected {expected:?} for {filter}, got {admitted:?}"
        );
    }

    // And the result itself reports the run it was evaluated in, so a client that read it by id
    // and one that listed it by job see one answer.
    let read = ok(
        &router,
        "GetDataQualityResult",
        &json!({ "ResultId": result_id }),
    )
    .await;
    assert_eq!(
        read["JobName"].as_str(),
        Some(JOB),
        "case {case:?}: the result names the job its evaluation ran in, got {read}"
    );
    assert_eq!(
        read["JobRunId"].as_str(),
        Some(run_id.as_str()),
        "case {case:?}: the result names the run its evaluation ran in, got {read}"
    );

    // The other half of the differential: a run of the SAME job that turns publishing off
    // publishes nothing, so the listing narrowed to that run admits none while the one narrowed
    // to the job still reports what the first run published.
    let withheld = "a run that turns publishing off";
    let second = run_to_rest(
        &router,
        &engine,
        JOB,
        &json!({
            "--SOURCE_PATH": format!("s3://{BUCKET}/dq/source/"),
            "--RULESET": RULESET,
            "--CONTEXT": "withheld_identity",
            "--PUBLISH": "false",
        }),
    )
    .await;
    assert_eq!(
        second.get("JobRunState").and_then(Value::as_str),
        Some(JOB_RUN_STATE_SUCCEEDED),
        "case {withheld:?}: expected the run to come to rest in {JOB_RUN_STATE_SUCCEEDED}, got \
         {second}"
    );
    let second_run_id = second
        .get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {withheld:?}: the run reports its own id, got {second}"))
        .to_string();
    let for_the_second_run =
        listed_results(&router, withheld, json!({ "JobRunId": second_run_id })).await;
    assert_eq!(
        for_the_second_run,
        Vec::<String>::new(),
        "case {withheld:?}: a run that publishes nothing is reported no result, got \
         {for_the_second_run:?}"
    );
    let for_the_job = listed_results(&router, withheld, json!({ "JobName": JOB })).await;
    assert_eq!(
        for_the_job.len(),
        1,
        "case {withheld:?}: the job still reports the result its first run published, got \
         {for_the_job:?}"
    );
}
