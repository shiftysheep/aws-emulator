// SPDX-License-Identifier: CC0-1.0

//! A Clean Rooms protected JOB runs the PySpark analysis its template holds, over the data
//! behind the configured tables its collaboration associates, and what the analysis returned
//! lands in the object store — driven across the services the question spans, mounted on ONE
//! engine exactly as `core/router/src/lib.rs` mounts them.
//!
//! RULE: a protected job a membership starts advances from SUBMITTED to the outcome of its own
//! run — SUCCESS for an analysis that ran to its end, carrying
//! `statistics.totalDurationInMillis` and `result.output.s3.location`, the address under the
//! result bucket and key prefix in effect that its results were written at, and FAILED carrying
//! the category of the failure for one that raised or could not be run. The rows it returns are
//! COMPUTED by that analysis over the rows the Data Catalog tables behind its relations really
//! hold, read through the columns their analysis rules expose.
//!
//! Three crates have to agree for that to hold (Clean Rooms runs the analysis, Glue holds the
//! catalog its relations resolve in, and Amazon S3 holds the data under those tables, the
//! analysis's own artifacts and the result objects), and THIS crate carries all three, so the
//! suite is mounted here rather than in the router's one test target, which links every service
//! crate of the workspace and has to stay inside the link budget the merge gate measures.
//!
//! Nothing here asserts a value this emulator invented: the result location is rebuilt from the
//! ids the service minted and the configuration the calls carried, and each result object is
//! read back through Amazon S3's own `ListObjectsV2` and `GetObject` — so a location Clean Rooms
//! reports for an object the object store does not serve fails the suite.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cleanrooms_awsbastioncontrolplaneservicelambda::state as cleanrooms_state;

use crate::cleanrooms_protected_query_execution::{
    cleanrooms, emulator, given_association, given_bucket, given_object, given_table, glue,
    listed_keys, object_body, object_bytes, Exposed, DATABASE, DATA_BUCKET, PATIENCE,
    PENDING_STATUSES, POLL, RESULTS_BUCKET,
};

/// The bucket an analysis held as ARTIFACTS lives in, which is neither the data bucket nor the
/// results bucket: the program is an object of the collaboration's own, read where it is.
const ANALYSIS_BUCKET: &str = "cleanrooms-job-analyses";

/// The `keyPrefix` the membership's default job result configuration names, which every job's
/// results go under.
const JOB_RESULT_PREFIX: &str = "jobs/";

/// The role a result configuration and an analysis's artifacts name. Nothing here reads it: the
/// members are modelled as ARNs and echoed.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/clean-rooms";

/// The alias the membership associates the job's relation under, which is the name its analysis
/// reads it by (model shape `TableAlias`).
const ASSOCIATION_ALIAS: &str = "rows_assoc";

/// The data behind that relation: five rows over three join keys, so a grouping of them answers
/// counts and sums that differ per group and could not be mistaken for the rows themselves.
const ROWS: &str = "id,value,joinkey\n1,10,A\n2,20,B\n3,30,A\n4,40,B\n5,50,C\n";

/// An analysis that groups the rows of its referenced table with the DATASET api, and returns
/// the counts under one name.
const GROUPED_BY_DATASET: &str = r#"
def entrypoint(context):
    rows = context["referencedTables"]["rows_assoc"]
    return {"results": {"by_key": {"result": rows.groupBy("joinkey").count()}}}
"#;

/// An analysis that groups them with a STATEMENT its session runs, and returns the sums.
const GROUPED_BY_STATEMENT: &str = r#"
def entrypoint(context):
    session = context["sparkSession"]
    totals = session.sql(
        "SELECT joinkey, SUM(value) AS total FROM rows_assoc GROUP BY joinkey ORDER BY joinkey"
    )
    return {"results": {"totals": {"result": totals}}}
"#;

/// An analysis that returns TWO named results, so a job writes one object per result.
const GROUPED_TWICE: &str = r#"
def entrypoint(context):
    rows = context["referencedTables"]["rows_assoc"]
    session = context["sparkSession"]
    return {
        "results": {
            "by_key": {"result": rows.groupBy("joinkey").count()},
            "totals": {
                "result": session.sql(
                    "SELECT joinkey, SUM(value) AS total FROM rows_assoc GROUP BY joinkey "
                    "ORDER BY joinkey"
                )
            },
        }
    }
"#;

/// Start a protected job of `membership_id` against the analysis template `template_arn`.
async fn start_job(router: &MultiServiceRouter, case: &str, membership_id: &str, template_arn: &str) -> Value {
    cleanrooms(
        router,
        case,
        "POST",
        &format!("/memberships/{membership_id}/protectedJobs"),
        Some(&json!({
            "type": "PYSPARK",
            "jobParameters": { "analysisTemplateArn": template_arn },
            "computeConfiguration": { "worker": { "type": "CR.1X", "number": 4 } },
        })),
    )
    .await
}

/// Read the job back until it reports a terminal status, and answer it. Waits for the
/// CONDITION, never for a fixed time.
async fn settled(
    router: &MultiServiceRouter,
    case: &str,
    membership_id: &str,
    job_id: &str,
) -> Value {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let read = cleanrooms(
            router,
            case,
            "GET",
            &format!("/memberships/{membership_id}/protectedJobs/{job_id}"),
            None,
        )
        .await;
        let job = read["protectedJob"].clone();
        let status = job["status"].as_str().unwrap_or_default().to_string();
        if !PENDING_STATUSES.contains(&status.as_str()) {
            return job;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job never reached a terminal status, last read {job}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// Create a PySpark analysis template of `membership_id` whose analysis is `source`, and answer
/// its ARN. `artifacts` puts the program in the object store and names it as the template's
/// entry point instead of carrying it as text.
async fn given_analysis(
    router: &MultiServiceRouter,
    case: &str,
    membership_id: &str,
    name: &str,
    source: &str,
    artifacts: bool,
) -> String {
    let held = if artifacts {
        let key = format!("analyses/{name}.py");
        given_object(router, case, ANALYSIS_BUCKET, &key, source).await;
        json!({
            "artifacts": {
                "entryPoint": { "location": { "bucket": ANALYSIS_BUCKET, "key": key } },
                "roleArn": ROLE_ARN,
            }
        })
    } else {
        json!({ "text": source })
    };
    let created = cleanrooms(
        router,
        case,
        "POST",
        &format!("/memberships/{membership_id}/analysistemplates"),
        Some(&json!({
            "name": name,
            "format": "PYSPARK_1_0",
            "source": held,
            // A PySpark analysis is program text, so the relations it reads are the ones it
            // declares: the association alias its own statements name.
            "schema": { "referencedTables": [ASSOCIATION_ALIAS] },
        })),
    )
    .await;
    created["analysisTemplate"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no analysisTemplate.arn in {created}"))
        .to_string()
}

/// A collaboration this account can run jobs in, joined with a membership whose default JOB
/// result configuration writes `result_format` under [`JOB_RESULT_PREFIX`]: the membership id.
async fn given_job_membership(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    result_format: Option<&str>,
) -> String {
    let collaboration = cleanrooms(
        router,
        case,
        "POST",
        "/collaborations",
        Some(&json!({
            "name": name,
            "creatorDisplayName": "job-creator",
            "creatorMemberAbilities": ["CAN_QUERY", "CAN_RUN_JOB", "CAN_RECEIVE_RESULTS"],
            "members": [],
            "queryLogStatus": "ENABLED",
            "jobLogStatus": "ENABLED",
        })),
    )
    .await;
    let collaboration_id = collaboration["collaboration"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no collaboration.id in {collaboration}"))
        .to_string();
    let mut membership = json!({
        "collaborationIdentifier": collaboration_id,
        "queryLogStatus": "ENABLED",
        "jobLogStatus": "ENABLED",
    });
    if let Some(result_format) = result_format {
        membership["defaultJobResultConfiguration"] = json!({
            "outputConfiguration": {
                "s3": {
                    "resultFormat": result_format,
                    "bucket": RESULTS_BUCKET,
                    "keyPrefix": JOB_RESULT_PREFIX,
                },
            },
            "roleArn": ROLE_ARN,
        });
    }
    let joined = cleanrooms(router, case, "POST", "/memberships", Some(&membership)).await;
    joined["membership"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no membership.id in {joined}"))
        .to_string()
}

/// Stage the buckets, the Data Catalog database and the one table the jobs read, and answer a
/// membership that can run jobs in a collaboration exposing it under [`ASSOCIATION_ALIAS`].
async fn given_collaboration_with_data(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    result_format: Option<&str>,
) -> String {
    given_bucket(router, case, DATA_BUCKET).await;
    given_bucket(router, case, RESULTS_BUCKET).await;
    given_bucket(router, case, ANALYSIS_BUCKET).await;
    given_object(router, case, DATA_BUCKET, "jobrows/rows.csv", ROWS).await;
    glue(
        router,
        case,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    given_table(
        router,
        case,
        "jobrows",
        "jobrows",
        &[("id", "int"), ("value", "int"), ("joinkey", "string")],
    )
    .await;
    let membership_id = given_job_membership(router, case, name, result_format).await;
    given_association(
        router,
        case,
        &membership_id,
        &Exposed {
            table: "jobrows",
            alias: ASSOCIATION_ALIAS,
            allowed_columns: &["id", "value", "joinkey"],
            join_columns: &["joinkey"],
            list_columns: &["id", "value"],
        },
    )
    .await;
    membership_id
}

/// One row of the run table: where the analysis is held, what it computes, in which format its
/// results are written, and the objects and rows that run must leave behind.
struct RunCase<'case> {
    case: &'case str,
    /// `true` when the analysis is held as ARTIFACTS in the object store; `false` when the
    /// template carries it as text.
    artifacts: bool,
    source: &'case str,
    /// A `ResultFormat` the model declares (shape `ResultFormat`: CSV | PARQUET).
    result_format: &'case str,
    /// The result names the analysis returned, which is what the objects are named after.
    results: &'case [&'case str],
    /// For a CSV run: the result name, the header and the sorted records each named result
    /// must hold.
    rows: &'case [(&'case str, &'case str, &'case [&'case str])],
}

/// The four bytes a Parquet file begins and ends with — the magic of the format itself.
const PARQUET_MAGIC: &[u8] = b"PAR1";

/// The whole round trip: the data is staged in the object store, the catalog table over it is
/// registered, the collaboration exposes it through a `list` analysis rule, and the protected
/// job over it SUCCEEDS with what its analysis computed written where it says.
///
/// The rows vary what the rule generalises over: where the analysis is held (the template's own
/// text, an entry point object in Amazon S3), how it computes its answer (the dataset api, a
/// statement its session runs), how many results it returns, and the format they are written
/// in.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_protected_job_runs_its_pyspark_analysis_and_writes_what_it_computed() {
    let cases: Vec<RunCase<'_>> = vec![
        RunCase {
            case: "an analysis held as text, grouped with the dataset api, written as CSV",
            artifacts: false,
            source: GROUPED_BY_DATASET,
            result_format: "CSV",
            results: &["by_key"],
            rows: &[("by_key", "joinkey,count", &["A,2", "B,2", "C,1"])],
        },
        RunCase {
            case: "an analysis held as artifacts, grouped by a statement, written as CSV",
            artifacts: true,
            source: GROUPED_BY_STATEMENT,
            result_format: "CSV",
            results: &["totals"],
            rows: &[("totals", "joinkey,total", &["A,40", "B,60", "C,50"])],
        },
        RunCase {
            case: "an analysis returning two named results, written as PARQUET",
            artifacts: false,
            source: GROUPED_TWICE,
            result_format: "PARQUET",
            results: &["by_key", "totals"],
            rows: &[],
        },
    ];

    for (index, held) in cases.iter().enumerate() {
        let RunCase {
            case,
            artifacts,
            source,
            result_format,
            results,
            rows,
        } = *held;
        let router = emulator();
        let membership_id = given_collaboration_with_data(
            &router,
            case,
            &format!("protected-job-run-{index}"),
            Some(result_format),
        )
        .await;
        let template_arn = given_analysis(
            &router,
            case,
            &membership_id,
            &format!("grouping-{index}"),
            source,
            artifacts,
        )
        .await;

        let started = start_job(&router, case, &membership_id, &template_arn).await;
        let job = started["protectedJob"].clone();
        assert_eq!(
            job["status"].as_str(),
            Some("SUBMITTED"),
            "case {case:?}: a job the service has accepted and not run is SUBMITTED, got {job}"
        );
        let job_id = job["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no protectedJob.id in {started}"))
            .to_string();

        let job = settled(&router, case, &membership_id, &job_id).await;
        assert_eq!(
            job["status"].as_str(),
            Some("SUCCESS"),
            "case {case:?}: an analysis that ran to its end succeeds, got {job}"
        );
        assert!(
            job.get("error").is_none(),
            "case {case:?}: a successful job carries no error, got {job}"
        );
        assert!(
            job["statistics"]["totalDurationInMillis"]
                .as_i64()
                .is_some_and(|millis| millis > 0),
            "case {case:?}: the completion carries a positive duration, got {job}"
        );

        // The location is the folder every object of THIS job's results is under: the
        // configured prefix, then the job's own id.
        let folder = format!("{JOB_RESULT_PREFIX}{job_id}/");
        assert_eq!(
            job["result"]["output"]["s3"]["location"].as_str(),
            Some(format!("s3://{RESULTS_BUCKET}/{folder}").as_str()),
            "case {case:?}: the result location is the folder the objects were written at, got \
             {job}"
        );

        // BACKED: the object store itself serves one object per result the analysis returned,
        // each under the name the analysis gave that result.
        let keys = listed_keys(&router, case, RESULTS_BUCKET, &folder).await;
        assert_eq!(
            keys.len(),
            results.len(),
            "case {case:?}: the run wrote one object per returned result under {folder:?}, got \
             {keys:?}"
        );
        for name in results {
            assert!(
                keys.iter().any(|key| key.starts_with(&format!("{folder}{name}/"))),
                "case {case:?}: no object holds the result {name:?}, got {keys:?}"
            );
        }
        for (name, expected_header, expected_rows) in rows {
            let key = keys
                .iter()
                .find(|key| key.starts_with(&format!("{folder}{name}/")))
                .unwrap_or_else(|| panic!("case {case:?}: no object for {name:?} in {keys:?}"));
            let body = object_body(&router, case, RESULTS_BUCKET, key).await;
            let mut lines: Vec<&str> = body.lines().collect();
            let header = lines.first().copied().unwrap_or_default().to_string();
            if !lines.is_empty() {
                lines.remove(0);
            }
            lines.sort_unstable();
            assert_eq!(
                (header.as_str(), lines.as_slice()),
                (*expected_header, *expected_rows),
                "case {case:?}: the result {name:?} holds what the analysis computed, got {body:?}"
            );
        }
        if result_format == "PARQUET" {
            for key in &keys {
                assert!(
                    key.ends_with(".parquet"),
                    "case {case:?}: a Parquet result is named for its format, got {key:?}"
                );
                let bytes = object_bytes(&router, case, RESULTS_BUCKET, key).await;
                assert!(
                    bytes.starts_with(PARQUET_MAGIC) && bytes.ends_with(PARQUET_MAGIC),
                    "case {case:?}: {key:?} is not a Parquet file: {} bytes",
                    bytes.len()
                );
            }
        }
    }
}

/// One row of the failure table: the analysis submitted, and the category the job must report
/// having failed in.
struct FailureCase<'case> {
    case: &'case str,
    source: &'case str,
    code: &'case str,
    /// A fragment the failure's own message must carry — the analysis's own exception, never a
    /// sentence this suite composed.
    message_holds: &'case str,
}

/// A job whose analysis could not be run to its end FAILS, reporting the category of that
/// failure out of the catalog the model documents and whether running it again might succeed —
/// never a SUCCESS with results nothing computed.
///
/// The rows vary WHAT about the analysis failed: its own code raised, it defines no entry point
/// at all, it reads a column no analysis rule exposes, and it names a relation the membership
/// associates nothing under.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_analysis_that_could_not_run_fails_in_the_category_that_names_it() {
    let cases: Vec<FailureCase<'_>> = vec![
        FailureCase {
            case: "an analysis whose own code raises",
            source: "def entrypoint(context):\n    raise ValueError(\"no rows to group\")\n",
            code: cleanrooms_state::PROTECTED_JOB_ERROR_CODE_MALFORMED_SCRIPT,
            message_holds: "no rows to group",
        },
        FailureCase {
            case: "an analysis that defines no entrypoint",
            source: "def main(context):\n    return None\n",
            code: cleanrooms_state::PROTECTED_JOB_ERROR_CODE_MALFORMED_SCRIPT,
            message_holds: "entrypoint",
        },
        FailureCase {
            case: "an analysis reading a column no analysis rule exposes",
            source: "def entrypoint(context):\n    session = context[\"sparkSession\"]\n    \
                     return {\"results\": {\"secret\": {\"result\": session.sql(\
                     \"SELECT secret FROM rows_assoc\")}}}\n",
            code: cleanrooms_state::PROTECTED_JOB_ERROR_CODE_MALFORMED_SCRIPT,
            message_holds: "secret",
        },
        FailureCase {
            case: "an analysis naming a relation the membership associates nothing under",
            source: "def entrypoint(context):\n    session = context[\"sparkSession\"]\n    \
                     return {\"results\": {\"other\": {\"result\": session.sql(\
                     \"SELECT id FROM other_assoc\")}}}\n",
            code: cleanrooms_state::PROTECTED_JOB_ERROR_CODE_MALFORMED_SCRIPT,
            message_holds: "other_assoc",
        },
    ];

    for (index, held) in cases.iter().enumerate() {
        let FailureCase {
            case,
            source,
            code,
            message_holds,
        } = *held;
        let router = emulator();
        let membership_id = given_collaboration_with_data(
            &router,
            case,
            &format!("protected-job-failure-{index}"),
            Some("CSV"),
        )
        .await;
        let template_arn = given_analysis(
            &router,
            case,
            &membership_id,
            &format!("failing-{index}"),
            source,
            false,
        )
        .await;
        let started = start_job(&router, case, &membership_id, &template_arn).await;
        let job_id = started["protectedJob"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no protectedJob.id in {started}"))
            .to_string();

        let job = settled(&router, case, &membership_id, &job_id).await;
        assert_eq!(
            job["status"].as_str(),
            Some("FAILED"),
            "case {case:?}: an analysis that could not run to its end fails, got {job}"
        );
        assert_eq!(
            job["error"]["code"].as_str(),
            Some(code),
            "case {case:?}: unexpected failure category, got {job}"
        );
        let message = job["error"]["message"].as_str().unwrap_or_default();
        assert!(
            message.contains(message_holds),
            "case {case:?}: the failure must say what the analysis failed on ({message_holds:?}), \
             got {message:?}"
        );
        // A script this collaboration refuses is refused the same way however often it is
        // submitted, so the failure reports that running it again is not expected to succeed.
        assert_eq!(
            job["error"]["retry"]["retryable"].as_bool(),
            Some(false),
            "case {case:?}: a script the service refuses is no more runnable on a retry, got \
             {job}"
        );
        assert!(
            job.get("result").is_none(),
            "case {case:?}: a job that produced nothing reports no result, got {job}"
        );
        // Its processing still ENDED, so the duration it occupied is reported: the statistics
        // are about the job's execution, not about what it produced.
        assert!(
            job["statistics"]["totalDurationInMillis"]
                .as_i64()
                .is_some_and(|millis| millis > 0),
            "case {case:?}: a job whose run ended in a failure still reports how long it took, \
             got {job}"
        );
        // And nothing was written where its results would have gone.
        let keys = listed_keys(
            &router,
            case,
            RESULTS_BUCKET,
            &format!("{JOB_RESULT_PREFIX}{job_id}/"),
        )
        .await;
        assert!(
            keys.is_empty(),
            "case {case:?}: a failed job wrote no result object, got {keys:?}"
        );
    }
}

/// A membership that configured no default job result configuration names nowhere for the
/// results to go, so a job of it runs and reports no result rather than one nothing holds — and
/// no object is written anywhere.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_whose_membership_names_no_result_location_reports_no_result() {
    let case = "a membership with no default job result configuration";
    let router = emulator();
    let membership_id =
        given_collaboration_with_data(&router, case, "protected-job-no-target", None).await;
    let template_arn = given_analysis(
        &router,
        case,
        &membership_id,
        "grouping-no-target",
        GROUPED_BY_DATASET,
        false,
    )
    .await;

    let started = start_job(&router, case, &membership_id, &template_arn).await;
    let job = started["protectedJob"].clone();
    assert!(
        job.get("resultConfiguration").is_none(),
        "case {case:?}: nothing names a result configuration, so the job reports none, got {job}"
    );
    let job_id = job["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no protectedJob.id in {started}"))
        .to_string();

    let job = settled(&router, case, &membership_id, &job_id).await;
    assert_eq!(
        job["status"].as_str(),
        Some("SUCCESS"),
        "case {case:?}: the analysis ran to its end, got {job}"
    );
    assert!(
        job.get("result").is_none(),
        "case {case:?}: no location was named, so no result is reported, got {job}"
    );
    let keys = listed_keys(&router, case, RESULTS_BUCKET, "").await;
    assert!(
        keys.is_empty(),
        "case {case:?}: no result object was written anywhere, got {keys:?}"
    );
}

/// A start call can name only ONE destination — the MEMBER that receives the results
/// (`ProtectedJobOutputConfigurationInput` declares `member` alone) — and that member is where
/// the results are DELIVERED, not a reason to write them nowhere: the rows land at the Amazon S3
/// location that member's own membership configured for its job results, and the job reports the
/// member that received them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_job_delivered_to_a_member_writes_where_that_members_membership_says() {
    let case = "the results are delivered to the member that started the job";
    let account = ::engine::emulator_account_id();
    let router = emulator();
    let membership_id =
        given_collaboration_with_data(&router, case, "protected-job-member-output", Some("CSV"))
            .await;
    let template_arn = given_analysis(
        &router,
        case,
        &membership_id,
        "grouping-member-output",
        GROUPED_BY_STATEMENT,
        false,
    )
    .await;

    let started = cleanrooms(
        &router,
        case,
        "POST",
        &format!("/memberships/{membership_id}/protectedJobs"),
        Some(&json!({
            "type": "PYSPARK",
            "jobParameters": { "analysisTemplateArn": template_arn },
            "computeConfiguration": { "worker": { "type": "CR.1X", "number": 4 } },
            "resultConfiguration": {
                "outputConfiguration": { "member": { "accountId": account } },
            },
        })),
    )
    .await;
    let job = started["protectedJob"].clone();
    assert_eq!(
        job["resultConfiguration"]["outputConfiguration"]["member"]["accountId"].as_str(),
        Some(account),
        "case {case:?}: the job reports the member the call named, got {job}"
    );
    let job_id = job["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no protectedJob.id in {started}"))
        .to_string();

    let job = settled(&router, case, &membership_id, &job_id).await;
    assert_eq!(
        job["status"].as_str(),
        Some("SUCCESS"),
        "case {case:?}: an analysis that ran to its end succeeds, got {job}"
    );
    // The member that received the results is what a member delivery reports.
    assert_eq!(
        job["result"]["output"]["memberList"][0]["accountId"].as_str(),
        Some(account),
        "case {case:?}: the result names the member that received it, got {job}"
    );

    // BACKED: the rows are at the location the receiving member's membership configured, under
    // this job's own folder, and they are what the analysis computed.
    let folder = format!("{JOB_RESULT_PREFIX}{job_id}/");
    let keys = listed_keys(&router, case, RESULTS_BUCKET, &folder).await;
    assert_eq!(
        keys.len(),
        1,
        "case {case:?}: the run wrote the result it returned under {folder:?}, got {keys:?}"
    );
    let body = object_body(&router, case, RESULTS_BUCKET, &keys[0]).await;
    let mut lines: Vec<&str> = body.lines().collect();
    let header = lines.first().copied().unwrap_or_default().to_string();
    if !lines.is_empty() {
        lines.remove(0);
    }
    lines.sort_unstable();
    assert_eq!(
        (header.as_str(), lines.as_slice()),
        ("joinkey,total", ["A,40", "B,60", "C,50"].as_slice()),
        "case {case:?}: the delivered result holds what the analysis computed, got {body:?}"
    );
}
