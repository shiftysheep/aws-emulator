// SPDX-License-Identifier: CC0-1.0

//! The DQDL rule that asks whether a measurement is an ANOMALY: what an evaluation run of a
//! ruleset carrying `DetectAnomalies` measures, what it answers, and what it records.
//!
//! RULE: a `DetectAnomalies` rule names a statistic, and checking it MEASURES that statistic
//! over the data source's own rows — so the run evaluates it like any other rule, reaches the
//! terminal `SUCCEEDED`, publishes its result and records the measurement as a datapoint of
//! that statistic in the run's profile. The rule is answered against the statistic's OWN
//! HISTORY: a measurement inside the span the model trained over the datapoints already
//! recorded for that dataset predicts is no anomaly and the rule passes, one outside it fails,
//! and a statistic whose history is too short to predict a span at all
//! (`MIN_ANOMALY_DATAPOINTS`) has nothing a measurement can be an anomaly beside.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler. Amazon S3 is mounted on
//! the same engine, because the statistic is measured over the objects behind the data
//! source's table: the object a test stages is the data the run measures.
//!
//! The recorded case — a ruleset `[ RowCount > 0, DetectAnomalies "RowCount" ]` over a
//! four-row table — is ONE row of the first table below; the rows differ along which statistic
//! the rule names, whether it is measured over the whole dataset or over one column, how many
//! rows the data holds, and how many rules the ruleset declares beside it. The second table
//! walks one dataset's history as it grows, at the span's bounds and past them, and the third
//! the statistics this evaluation does not measure.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    ComAmazonawsGlueAwsglueState, DATA_QUALITY_PROFILE_ID_PREFIX, DATA_QUALITY_RULE_RESULT_FAIL,
    DATA_QUALITY_RULE_RESULT_PASS, DATA_QUALITY_RUN_STATE_FAILED, DATA_QUALITY_RUN_STATE_SUCCEEDED,
    MIN_ANOMALY_DATAPOINTS,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator_on, ok};

/// The IAM role a start names: "An IAM role supplied to encrypt the results of the run."
const ROLE: &str = "arn:aws:iam::000000000000:role/glue-data-quality-role";

/// The bucket every table of this suite points its data at.
const DATA_BUCKET: &str = "dq-anomaly-data";

/// The database every table of this suite lives in.
const DATABASE: &str = "dq_anomaly_db";

/// How close two measurements have to be to count as the same: a metric is a double, so a
/// fraction is compared with a tolerance rather than bit for bit.
const TOLERANCE: f64 = 1e-9;

/// An emulator with Glue AND Amazon S3 mounted on one shared engine, plus the engine itself
/// so a test can make the status the clock owes a run due instead of waiting for it.
fn emulator_with_s3() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = emulator_on(engine.clone());
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// The data of a table holding `rows` rows of three columns, the last `missing` of which hold
/// the layout's NULL marker in `note`: `id` counts the rows, so each of its values is
/// distinct, and `status` alternates between two values.
fn staged_rows(rows: usize, missing: usize) -> String {
    (0..rows)
        .map(|row| {
            let status = if row % 2 == 0 { "ACTIVE" } else { "INACTIVE" };
            let note = if row + missing >= rows {
                "\\N".to_string()
            } else {
                format!("note-{row}")
            };
            format!("{row},{status},{note}\n")
        })
        .collect()
}

/// Put the data `rows` at `table`'s location, replacing whatever stood there — which is how a
/// test gives one dataset a different measurement between two runs.
async fn stage(router: &MultiServiceRouter, table: &str, rows: &str) {
    let client = crate::wire::s3_client(router);
    // The bucket is shared by every table of this suite, so the create of an existing one is
    // no failure.
    let _ = client.create_bucket().bucket(DATA_BUCKET).send().await;
    client
        .put_object()
        .bucket(DATA_BUCKET)
        .key(format!("{table}/rows.csv"))
        .body(aws_sdk_s3::primitives::ByteStream::from(
            rows.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("the data of {table} must be staged, got {error:?}"));
}

/// Store the database and a table of three columns whose data is `rows`.
async fn store_table(router: &MultiServiceRouter, table: &str, rows: &str) {
    let (status, parsed) = crate::wire::call(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert!(
        status == 200 || crate::wire::error_code(&parsed).ends_with("AlreadyExistsException"),
        "CreateDatabase must answer 200 or report the database is already stored, got {status} \
         with {parsed}"
    );
    stage(router, table, rows).await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": table,
                "TableType": "EXTERNAL_TABLE",
                "StorageDescriptor": {
                    "Location": format!("s3://{DATA_BUCKET}/{table}/"),
                    "Columns": [
                        { "Name": "id", "Type": "string" },
                        { "Name": "status", "Type": "string" },
                        { "Name": "note", "Type": "string" },
                    ],
                    "InputFormat": "org.apache.hadoop.mapred.TextInputFormat",
                    "SerdeInfo": {
                        "SerializationLibrary": "org.apache.hadoop.hive.serde2.OpenCSVSerde",
                        "Parameters": { "separatorChar": "," },
                    },
                },
            },
        }),
    )
    .await;
}

/// Store a ruleset whose rule list is `rules`, each entry one rule.
async fn store_ruleset(router: &MultiServiceRouter, name: &str, rules: &[&str]) {
    ok(
        router,
        "CreateDataQualityRuleset",
        &json!({
            "Name": name,
            "Ruleset": format!("Rules = [\n    {}\n]", rules.join(",\n    ")),
        }),
    )
    .await;
}

/// Start an evaluation run of `ruleset` over `table` and answer the `RunId` it reports.
async fn start_run(router: &MultiServiceRouter, table: &str, ruleset: &str) -> String {
    let started = ok(
        router,
        "StartDataQualityRulesetEvaluationRun",
        &json!({
            "DataSource": { "GlueTable": { "DatabaseName": DATABASE, "TableName": table } },
            "Role": ROLE,
            "RulesetNames": [ruleset],
        }),
    )
    .await;
    started
        .get("RunId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the start must answer a RunId, got {started}"))
        .to_string()
}

/// Make the terminal status the clock owes every unsettled run due, so a run reaches it
/// without this test waiting on the wall clock. The transition is owed by the clock, so moving
/// its due instant is the same thing as the instant arriving.
fn make_terminal_status_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for run in &mut store.data_quality_ruleset_evaluation_runs {
        if run.settles_at.is_some() {
            run.settles_at = Some(past);
        }
    }
}

/// Run `ruleset` over `table` to its terminal status and answer what
/// `GetDataQualityRulesetEvaluationRun` then reports.
async fn settled_run(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    table: &str,
    ruleset: &str,
) -> Value {
    let run_id = start_run(router, table, ruleset).await;
    make_terminal_status_due(engine);
    ok(
        router,
        "GetDataQualityRulesetEvaluationRun",
        &json!({ "RunId": run_id }),
    )
    .await
}

/// The one result a finished run published, read back through `GetDataQualityResult`.
async fn published_result(router: &MultiServiceRouter, run: &Value, case: &str) -> Value {
    let ids: Vec<&str> = run
        .get("ResultIds")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert_eq!(
        ids.len(),
        1,
        "case {case:?}: the run evaluated one ruleset, so it publishes one result, got {run}"
    );
    ok(
        router,
        "GetDataQualityResult",
        &json!({ "ResultId": ids[0] }),
    )
    .await
}

/// The entry a result reports for the rule whose text is `rule`.
fn entry_of<'result>(result: &'result Value, rule: &str, case: &str) -> &'result Value {
    result
        .get("RuleResults")
        .and_then(Value::as_array)
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry.get("Description").and_then(Value::as_str) == Some(rule))
        })
        .unwrap_or_else(|| panic!("case {case:?}: the result reports the rule {rule:?}, got {result}"))
}

/// Assert that `entry` answered `passed` and measured `metric`.
fn assert_entry(entry: &Value, passed: bool, metric: (&str, f64), case: &str) {
    assert_eq!(
        entry.get("Result").and_then(Value::as_str),
        Some(if passed {
            DATA_QUALITY_RULE_RESULT_PASS
        } else {
            DATA_QUALITY_RULE_RESULT_FAIL
        }),
        "case {case:?}: expected the rule to be answered {passed}, got {entry}"
    );
    let (name, expected) = metric;
    let measured = entry
        .get("EvaluatedMetrics")
        .and_then(Value::as_object)
        .and_then(|metrics| metrics.get(name))
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the entry reports the metric {name:?} as a number, got {entry}")
        });
    assert!(
        (measured - expected).abs() < TOLERANCE,
        "case {case:?}: expected the metric {name:?} to measure {expected}, got {measured}"
    );
}

/// One row of the measurement table: the statistic a rule names, the data it is measured over
/// and what it then measures.
struct MeasuredCase {
    case: &'static str,
    /// The table this row stores, so each row's dataset has a history of its own.
    table: &'static str,
    /// How many rows its data holds, and how many of them are missing a `note`.
    rows: usize,
    missing: usize,
    /// The rules of the ruleset, in the order it declares them.
    rules: &'static [&'static str],
    /// The rule of that list this row is about, and the metric checking it measures.
    rule: &'static str,
    metric: (&'static str, f64),
}

/// A `DetectAnomalies` rule measures the statistic it names over the data source's own rows,
/// the run reaches `SUCCEEDED` and publishes a profile, and the rule passes: a dataset with no
/// history has nothing a measurement can be an anomaly beside.
#[tokio::test]
async fn a_detect_anomalies_rule_measures_its_statistic_over_the_data_sources_rows() {
    let (router, engine) = emulator_with_s3();

    let cases: Vec<MeasuredCase> = vec![
        MeasuredCase {
            case: "the recorded ruleset: a row count condition beside the anomaly rule",
            table: "anomaly_recorded",
            rows: 4,
            missing: 0,
            rules: &["RowCount > 0", "DetectAnomalies \"RowCount\""],
            rule: "DetectAnomalies \"RowCount\"",
            metric: ("Dataset.*.RowCount", 4.0),
        },
        MeasuredCase {
            case: "the row count of a table holding one row",
            table: "anomaly_one_row",
            rows: 1,
            missing: 0,
            rules: &["DetectAnomalies \"RowCount\""],
            rule: "DetectAnomalies \"RowCount\"",
            metric: ("Dataset.*.RowCount", 1.0),
        },
        MeasuredCase {
            case: "the count of the columns the table declares",
            table: "anomaly_columns",
            rows: 3,
            missing: 0,
            rules: &["DetectAnomalies \"ColumnCount\""],
            rule: "DetectAnomalies \"ColumnCount\"",
            metric: ("Dataset.*.ColumnCount", 3.0),
        },
        MeasuredCase {
            case: "a statistic of ONE column: how complete it is",
            table: "anomaly_completeness",
            rows: 4,
            missing: 1,
            rules: &["DetectAnomalies \"Completeness\" of \"note\""],
            rule: "DetectAnomalies \"Completeness\" of \"note\"",
            metric: ("Column.note.Completeness", 0.75),
        },
        MeasuredCase {
            case: "a statistic of one column: how unique it is",
            table: "anomaly_uniqueness",
            rows: 4,
            missing: 0,
            rules: &["DetectAnomalies \"Uniqueness\" of \"status\""],
            rule: "DetectAnomalies \"Uniqueness\" of \"status\"",
            metric: ("Column.status.Uniqueness", 0.0),
        },
        MeasuredCase {
            case: "a statistic of one column: how many distinct values it holds",
            table: "anomaly_distinct",
            rows: 4,
            missing: 0,
            rules: &["DetectAnomalies \"DistinctValuesCount\" of \"status\""],
            rule: "DetectAnomalies \"DistinctValuesCount\" of \"status\"",
            metric: ("Column.status.DistinctValuesCount", 2.0),
        },
    ];

    for (position, case) in cases.into_iter().enumerate() {
        let ruleset = format!("anomaly-ruleset-{position}");
        store_table(&router, case.table, &staged_rows(case.rows, case.missing)).await;
        store_ruleset(&router, &ruleset, case.rules).await;
        let run = settled_run(&router, &engine, case.table, &ruleset).await;
        assert_eq!(
            run.get("Status").and_then(Value::as_str),
            Some(DATA_QUALITY_RUN_STATE_SUCCEEDED),
            "case {:?}: the run evaluated its rules, so it reaches SUCCEEDED, got {run}",
            case.case
        );
        assert!(
            run.get("ErrorString")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty),
            "case {:?}: a run that evaluated its rules carries no ErrorString, got {run}",
            case.case
        );

        let result = published_result(&router, &run, case.case).await;
        let profile = result
            .get("ProfileId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the result carries the ProfileId of the measurements the run \
                     took, got {result}",
                    case.case
                )
            });
        assert!(
            profile.starts_with(DATA_QUALITY_PROFILE_ID_PREFIX),
            "case {:?}: expected a profile id under {DATA_QUALITY_PROFILE_ID_PREFIX:?}, got \
             {profile:?}",
            case.case
        );
        assert_entry(
            entry_of(&result, case.rule, case.case),
            true,
            case.metric,
            case.case,
        );
    }
}

/// One row of the history table: the data the dataset holds for this run, and whether the
/// anomaly rule then passes.
struct HistoryCase {
    case: &'static str,
    /// How many rows the data holds when this run reads it.
    rows: usize,
    /// The row count the run then measures, and whether that measurement is no anomaly.
    passed: bool,
}

/// The rule is answered against the statistic's OWN history: a measurement inside the span the
/// datapoints already recorded predict is no anomaly, one outside it is, and a history shorter
/// than [`MIN_ANOMALY_DATAPOINTS`] predicts no span at all.
#[tokio::test]
async fn a_measurement_outside_the_span_its_history_predicts_is_an_anomaly() {
    let (router, engine) = emulator_with_s3();
    const TABLE: &str = "anomaly_history";
    const RULE: &str = "DetectAnomalies \"RowCount\"";
    const RULESET: &str = "anomaly-history-ruleset";

    // Each run reads the data as it stands when it starts, so the dataset's history is the
    // row counts of the runs before it: 3, then 3, then 5.
    let cases: [HistoryCase; 4] = [
        HistoryCase {
            case: "the first run of the dataset, whose statistic has no history",
            rows: 3,
            passed: true,
        },
        HistoryCase {
            case: "one earlier datapoint, which predicts no span to be outside of",
            rows: 3,
            passed: true,
        },
        HistoryCase {
            case: "a row count outside the span two equal datapoints predict",
            rows: 5,
            passed: false,
        },
        HistoryCase {
            case: "the same row count once the history holds it, which widened the span",
            rows: 5,
            passed: true,
        },
    ];

    store_table(&router, TABLE, &staged_rows(cases[0].rows, 0)).await;
    store_ruleset(&router, RULESET, &[RULE]).await;
    assert_eq!(
        MIN_ANOMALY_DATAPOINTS, 2,
        "the rows below walk a history of two datapoints growing one at a time; a different \
         minimum needs different rows"
    );

    for case in cases {
        stage(&router, TABLE, &staged_rows(case.rows, 0)).await;
        let run = settled_run(&router, &engine, TABLE, RULESET).await;
        assert_eq!(
            run.get("Status").and_then(Value::as_str),
            Some(DATA_QUALITY_RUN_STATE_SUCCEEDED),
            "case {:?}: the run evaluated its rule, so it reaches SUCCEEDED, got {run}",
            case.case
        );
        let result = published_result(&router, &run, case.case).await;
        assert_entry(
            entry_of(&result, RULE, case.case),
            case.passed,
            ("Dataset.*.RowCount", case.rows as f64),
            case.case,
        );
    }
}

/// A `DetectAnomalies` rule naming a statistic this evaluation does not measure is one it
/// cannot decide, so the run reports that nothing was evaluated — it neither passes nor fails
/// such a rule, and publishes no result for it.
///
/// This pins a KNOWN GAP of this emulator rather than the modelled AWS behaviour: the real
/// service measures statistics this evaluation does not (a column's `Mean`, say) and answers a
/// rule over a column a table does not declare rather than abandoning the run. What the rows
/// below assert is the emulator's one honest answer for a rule nothing decided — the run
/// reports that it evaluated nothing instead of claiming a pass or a fail — which is the
/// behaviour the rest of this surface already had before the anomaly rule type was read at all
/// (`state::data_quality_results::evaluate_data_quality_rulesets`). Widening WHICH statistics
/// are measured is its own work.
#[tokio::test]
async fn a_statistic_this_evaluation_does_not_measure_leaves_the_run_evaluating_nothing() {
    let (router, engine) = emulator_with_s3();
    const TABLE: &str = "anomaly_undecidable";

    // (case, the rule the ruleset declares)
    let cases: [(&str, &str); 4] = [
        (
            "a statistic no rule type of this evaluation measures",
            "DetectAnomalies \"Mean\" of \"id\"",
        ),
        (
            "a statistic of the dataset, named over a column",
            "DetectAnomalies \"RowCount\" of \"id\"",
        ),
        (
            "a statistic of one column, named over none",
            "DetectAnomalies \"Completeness\"",
        ),
        (
            "a statistic of one column the table does not declare",
            "DetectAnomalies \"Completeness\" of \"absent_column\"",
        ),
    ];

    store_table(&router, TABLE, &staged_rows(3, 0)).await;
    for (position, (case, rule)) in cases.into_iter().enumerate() {
        let ruleset = format!("anomaly-undecidable-ruleset-{position}");
        store_ruleset(&router, &ruleset, &[rule]).await;
        let run = settled_run(&router, &engine, TABLE, &ruleset).await;
        assert_eq!(
            run.get("Status").and_then(Value::as_str),
            Some(DATA_QUALITY_RUN_STATE_FAILED),
            "case {case:?}: a rule nothing evaluated leaves the run reporting no result, got \
             {run}"
        );
        let reported = run
            .get("ErrorString")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: such a run reports why, got {run}"));
        assert!(
            reported.contains(rule),
            "case {case:?}: the reason names the rule {rule:?} that was not evaluated, got \
             {reported:?}"
        );
        assert!(
            run.get("ResultIds")
                .and_then(Value::as_array)
                .is_none_or(|ids| ids.is_empty()),
            "case {case:?}: a run that evaluated nothing publishes no result, got {run}"
        );
    }
}
