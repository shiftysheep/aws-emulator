// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two things an answer about a Glue data quality EVALUATION
//! CONFIGURATION owes beyond the members the create stated: the precondition an update has to
//! meet before it is applied, and the zone a stored schedule is interpreted in.
//!
//! The rules under test:
//!
//! * an `UpdateDataQualityEvaluationConfig` that states ANY member of the configuration other
//!   than `PauseRuns` has to name the `Role` the evaluations are performed as — every other
//!   member states what those evaluations do, what they read or when they run — so a request
//!   that states one without a `Role` is refused `InvalidInputException` (HTTP 400, "the input
//!   provided was not valid") with the fixed sentence the service words that condition in, and
//!   NOTHING of the refused request is written: the response of the next update and every
//!   later read answer the configuration exactly as it stood;
//! * a configuration that runs on a `ScheduleExpression` is interpreted in a TIMEZONE, which
//!   both answers that report the expression — the read and the update's own response — report
//!   beside it; a configuration with no schedule has no zone to report.
//!
//! Each suite is a table whose rows differ along what the rule generalises over: which member
//! of the configuration the update states and of which kind (a string, an enumerated value, an
//! integer, a timestamp, a list, a nested structure and a map), whether it states one member
//! or several, and whether `PauseRuns` travels with it (the precondition); and the form of the
//! schedule expression, whether the configuration was created with one or gained it from an
//! update, and whether it has one at all (the zone).
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{assert_echoed, call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The error class "the input provided was not valid"
/// (`smithy_query operation=UpdateDataQualityEvaluationConfig`).
const INVALID_INPUT: &str = "InvalidInputException";

/// The sentence the service refuses a `Role`-less update of anything beyond `PauseRuns` with.
/// Written out here, not read off the service's own constant, so this suite pins the wording.
const ROLE_REQUIRED: &str = "Role is required unless the Update only sets PauseRuns";

/// The zone a schedule is interpreted in when nothing names another, which is the zone the
/// expression itself is documented in ("a cron or rate expression, in UTC, for the SCHEDULE
/// trigger", `smithy_query operation=CreateDataQualityEvaluationConfig`).
const DEFAULT_TIMEZONE: &str = "UTC";

/// The role the configurations here run their evaluations as. No IAM is mounted beside Glue in
/// this suite, so nothing is known about the role and no request is refused for it.
const ROLE: &str = "GlueDataQualityEvaluationRole";

/// The database and the tables the rows put in scope.
const DATABASE: &str = "sales";
const TABLE: &str = "orders";
const OTHER_TABLE: &str = "returns";

/// A `DataSource` naming the Glue Data Catalog tables a configuration applies to.
fn data_source(pattern: &str) -> Value {
    json!({
        "GlueTables": {
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": DATABASE,
            "TableNamePattern": pattern,
        },
    })
}

/// The create body every row starts from: a table-level configuration with the built-in
/// ruleset and the timeout a row's update then tries to change.
fn create_body(name: &str) -> Value {
    json!({
        "Name": name,
        "Level": "TABLE",
        "DataSource": data_source(TABLE),
        "Role": ROLE,
        "ManagedRulesetName": "SIMPLE",
        "Timeout": 30,
    })
}

/// Register one DQDL ruleset, so the row that repoints a configuration at its own ruleset
/// names one this account holds.
async fn given_ruleset(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateDataQualityRuleset",
        &json!({
            "Name": name,
            "Ruleset": "Rules = [ ColumnExists \"order_id\" ]",
        }),
    )
    .await;
}

/// The `GetDataQualityEvaluationConfig` response for `name`.
async fn get(router: &MultiServiceRouter, name: &str) -> Value {
    ok(
        router,
        "GetDataQualityEvaluationConfig",
        &json!({ "Name": name }),
    )
    .await
}

/// One update request: the patch, addressed to `name`, with `Role` stated or not.
fn update_body(name: &str, patch: &Value, with_role: bool) -> Value {
    let mut body = json!({ "Name": name });
    for (member, value) in patch.as_object().expect("a patch is an object") {
        body[member] = value.clone();
    }
    if with_role {
        body["Role"] = json!(ROLE);
    }
    body
}

/// The patches spanning the axis the precondition generalises over: which member of the
/// configuration the update states, of which kind, how many at a time and whether `PauseRuns`
/// travels with them. The member set is the one the request declares
/// (`smithy_query operation=UpdateDataQualityEvaluationConfig`), so every member a request can
/// state other than `Name` and `PauseRuns` appears in some row.
fn patches(ruleset: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "a new schedule expression",
            json!({ "ScheduleExpression": "cron(30 5 1 1 ? *)" }),
        ),
        (
            "a built-in ruleset and a timeout",
            json!({ "ManagedRulesetName": "ADVANCED", "Timeout": 45 }),
        ),
        (
            "its own DQDL ruleset",
            json!({ "RulesetName": ruleset }),
        ),
        (
            "another set of triggers",
            json!({ "Triggers": ["ONCE", "METADATA_CHANGE"] }),
        ),
        (
            "the tables in scope",
            json!({ "DataSource": data_source(OTHER_TABLE) }),
        ),
        ("the worker count", json!({ "NumberOfWorkers": 9 })),
        (
            "the schedule window",
            json!({ "StartAt": 1_767_225_600, "EndAt": 1_798_761_600 }),
        ),
        (
            "the options a run writes its results with",
            json!({
                "AdditionalRunOptions": {
                    "CloudWatchMetricsEnabled": true,
                    "ResultsS3Prefix": "s3://dq-results/orders/",
                },
            }),
        ),
        (
            "the additional data sources a run reads",
            json!({
                "AdditionalDataSources": {
                    "reference": {
                        "GlueTable": { "DatabaseName": DATABASE, "TableName": OTHER_TABLE },
                    },
                },
            }),
        ),
        (
            "PauseRuns beside another member",
            json!({ "PauseRuns": true, "Timeout": 90 }),
        ),
    ]
}

// ---------------------------------------------------------------------------
// The role precondition
// ---------------------------------------------------------------------------

/// RULE: an update stating any member of the configuration other than `PauseRuns` is refused
/// `InvalidInputException` with the service's sentence unless it names the `Role` the
/// evaluations are performed as, and the refused request is written nowhere — the stored
/// record, including the instant it was last modified, is exactly what it was.
#[tokio::test]
async fn an_update_of_more_than_pause_runs_without_a_role_is_refused_and_writes_nothing() {
    let router = emulator();
    let ruleset = "precondition-ruleset";
    given_ruleset(&router, ruleset).await;

    for (index, (case, patch)) in patches(ruleset).into_iter().enumerate() {
        let name = format!("precondition-config-{index}");
        ok(
            &router,
            "CreateDataQualityEvaluationConfig",
            &create_body(&name),
        )
        .await;
        let before = get(&router, &name).await;

        let (status, refused) = call(
            &router,
            "UpdateDataQualityEvaluationConfig",
            &update_body(&name, &patch, false),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {refused}"
        );
        assert!(
            error_code(&refused).ends_with(INVALID_INPUT),
            "case {case:?}: expected {INVALID_INPUT}, got {:?} in {refused}",
            error_code(&refused)
        );
        assert_eq!(
            error_message(&refused),
            ROLE_REQUIRED,
            "case {case:?}: expected Message {ROLE_REQUIRED:?}, got {:?}",
            error_message(&refused)
        );

        // Nothing the refused request carried is observable afterwards: the read answers the
        // record it answered before, member for member and instant for instant.
        let after = get(&router, &name).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused update must leave the stored configuration alone; \
             expected {before}, got {after}"
        );

        // The same patch, with the role the evaluations are performed as, IS applied — so what
        // the refusal above is about is the missing role and not the patch.
        let updated = ok(
            &router,
            "UpdateDataQualityEvaluationConfig",
            &update_body(&name, &patch, true),
        )
        .await;
        assert_echoed(case, &patch, &updated);
        let read = get(&router, &name).await;
        assert_eq!(
            read, updated,
            "case {case:?}: the read must answer the record the served update wrote; expected \
             {updated}, got {read}"
        );
    }
}

/// RULE: the precondition is judged on the request's OWN members, so it is answered before the
/// resources those members name are resolved: an update that states a ruleset this account
/// holds none under and no `Role` is refused for the role, and the same request naming the
/// role is then refused for the ruleset.
#[tokio::test]
async fn the_role_precondition_is_answered_before_the_ruleset_the_update_names_is_resolved() {
    let router = emulator();
    let name = "unresolved-ruleset-config";
    ok(
        &router,
        "CreateDataQualityEvaluationConfig",
        &create_body(name),
    )
    .await;

    let patch = json!({ "RulesetName": "no-such-ruleset" });
    let (status, refused) = call(
        &router,
        "UpdateDataQualityEvaluationConfig",
        &update_body(name, &patch, false),
    )
    .await;
    assert_eq!(
        status, 400,
        "case an absent ruleset with no role: expected 400, got {status} with {refused}"
    );
    assert_eq!(
        error_message(&refused),
        ROLE_REQUIRED,
        "case an absent ruleset with no role: the role is what the request is refused for, got \
         {refused}"
    );

    let (status, refused) = call(
        &router,
        "UpdateDataQualityEvaluationConfig",
        &update_body(name, &patch, true),
    )
    .await;
    assert_eq!(
        status, 400,
        "case an absent ruleset with the role: expected 400, got {status} with {refused}"
    );
    assert!(
        error_code(&refused).ends_with("EntityNotFoundException"),
        "case an absent ruleset with the role: the ruleset is what the request is then refused \
         for, got {refused}"
    );

    // Neither refusal wrote anything: the configuration still evaluates with the built-in
    // ruleset the create named.
    let read = get(&router, name).await;
    assert_eq!(
        read.get("ManagedRulesetName").and_then(Value::as_str),
        Some("SIMPLE"),
        "case the record after both refusals: expected the stored ruleset, got {read}"
    );
    assert!(
        read.get("RulesetName").is_none_or(Value::is_null),
        "case the record after both refusals: no DQDL ruleset must have been written, got {read}"
    );
}

/// RULE: an update that states nothing but `PauseRuns` — the member that suspends and resumes
/// the runs of the configuration already stored — is served with no `Role`, in either
/// direction, and an update that states nothing at all is not refused for the role either.
#[tokio::test]
async fn pausing_and_resuming_runs_needs_no_role() {
    let router = emulator();
    let name = "paused-config";
    ok(
        &router,
        "CreateDataQualityEvaluationConfig",
        &create_body(name),
    )
    .await;

    let cases: Vec<(&str, Value, Option<bool>)> = vec![
        ("pausing the runs", json!({ "PauseRuns": true }), Some(true)),
        (
            "resuming them again",
            json!({ "PauseRuns": false }),
            Some(false),
        ),
        ("an update that states nothing", json!({}), Some(false)),
    ];

    for (case, patch, expected) in cases {
        let updated = ok(
            &router,
            "UpdateDataQualityEvaluationConfig",
            &update_body(name, &patch, false),
        )
        .await;
        assert_eq!(
            updated.get("PauseRuns").and_then(Value::as_bool),
            expected,
            "case {case:?}: expected PauseRuns {expected:?}, got {updated}"
        );
        let read = get(&router, name).await;
        assert_eq!(
            read.get("PauseRuns").and_then(Value::as_bool),
            expected,
            "case {case:?}: the read must agree about PauseRuns, got {read}"
        );
        // The members the update did not state are the stored ones.
        assert_eq!(
            read.get("Timeout").and_then(Value::as_i64),
            Some(30),
            "case {case:?}: a member the update did not state must be preserved, got {read}"
        );
    }
}

// ---------------------------------------------------------------------------
// The zone a schedule is interpreted in
// ---------------------------------------------------------------------------

/// RULE: both answers that report a configuration's `ScheduleExpression` report the zone that
/// expression is interpreted in beside it, whatever form the expression takes and whether the
/// create or a later update stated it; a configuration with no schedule reports no zone.
#[tokio::test]
async fn every_answer_reporting_a_schedule_reports_the_zone_it_is_read_in() {
    let router = emulator();

    // The forms a schedule takes: "a cron or rate expression … The schedule can run at most
    // once an hour" (`smithy_query operation=CreateDataQualityEvaluationConfig`).
    let schedules = [
        ("a cron expression", "cron(0 4 1 1 ? *)"),
        ("a cron expression over every day", "cron(0 6 * * ? *)"),
        ("a rate expression in hours", "rate(1 hour)"),
        ("a rate expression in days", "rate(7 days)"),
    ];

    for (index, (case, schedule)) in schedules.iter().enumerate() {
        let name = format!("scheduled-config-{index}");
        let mut body = create_body(&name);
        body["Triggers"] = json!(["SCHEDULE"]);
        body["ScheduleExpression"] = json!(schedule);
        ok(&router, "CreateDataQualityEvaluationConfig", &body).await;

        let read = get(&router, &name).await;
        assert_eq!(
            read.get("ScheduleExpression").and_then(Value::as_str),
            Some(*schedule),
            "case {case:?}: the read must report the stored schedule, got {read}"
        );
        assert_eq!(
            read.get("ScheduleExpressionTimezone").and_then(Value::as_str),
            Some(DEFAULT_TIMEZONE),
            "case {case:?}: the read must report the zone the schedule is read in, got {read}"
        );

        // The update's own response mirrors the read, zone included.
        let updated = ok(
            &router,
            "UpdateDataQualityEvaluationConfig",
            &update_body(&name, &json!({ "NumberOfWorkers": 6 }), true),
        )
        .await;
        assert_eq!(
            updated
                .get("ScheduleExpressionTimezone")
                .and_then(Value::as_str),
            Some(DEFAULT_TIMEZONE),
            "case {case:?}: the update must report the zone beside the schedule, got {updated}"
        );
        assert_eq!(
            get(&router, &name).await,
            updated,
            "case {case:?}: the read and the update must answer one record"
        );
    }
}

/// RULE: a configuration with no schedule has no zone to interpret one in — neither answer
/// reports one — and the update that gives it a schedule gives it the zone in the same breath,
/// in its own response and in every read after it.
#[tokio::test]
async fn a_configuration_gains_the_zone_with_the_schedule_it_runs_on() {
    let router = emulator();
    let name = "unscheduled-config";
    ok(
        &router,
        "CreateDataQualityEvaluationConfig",
        &create_body(name),
    )
    .await;

    let read = get(&router, name).await;
    assert!(
        read.get("ScheduleExpression").is_none_or(Value::is_null),
        "case a configuration created with no schedule: expected no schedule, got {read}"
    );
    assert!(
        read.get("ScheduleExpressionTimezone")
            .is_none_or(Value::is_null),
        "case a configuration created with no schedule: a configuration with no schedule has \
         no zone, got {read}"
    );

    let updated = ok(
        &router,
        "UpdateDataQualityEvaluationConfig",
        &update_body(
            name,
            &json!({ "Triggers": ["SCHEDULE"], "ScheduleExpression": "cron(0 9 * * ? *)" }),
            true,
        ),
    )
    .await;
    assert_eq!(
        updated
            .get("ScheduleExpressionTimezone")
            .and_then(Value::as_str),
        Some(DEFAULT_TIMEZONE),
        "case the update that gives the configuration a schedule: expected the zone beside the \
         new schedule, got {updated}"
    );
    let read = get(&router, name).await;
    assert_eq!(
        read.get("ScheduleExpressionTimezone").and_then(Value::as_str),
        Some(DEFAULT_TIMEZONE),
        "case the read after that update: expected the zone beside the new schedule, got {read}"
    );
}
