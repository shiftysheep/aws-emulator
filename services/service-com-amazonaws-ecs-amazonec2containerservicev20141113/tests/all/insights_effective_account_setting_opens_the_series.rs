// SPDX-License-Identifier: CC0-1.0

//! The EFFECTIVE account setting a cluster created with no setting of its own resolves, and the
//! Container Insights series that resolved value opens.
//!
//! The rule under test:
//!
//! > `ClusterSetting$value`: "If a cluster value is specified, it will override the
//! > `containerInsights` value set with PutAccountSetting or PutAccountSettingDefault", and
//! > `ListAccountSettings$effectiveSettings`: "If `true`, the account settings for the root user or
//! > the default setting for the `principalArn` are returned" — so the value of that setting in
//! > force for a caller is the principal's own where it wrote one and the account-wide default
//! > otherwise, exactly one value per setting name, and a create that names no value for the
//! > setting captures THAT value. `Cluster$settings` "indicates whether CloudWatch Container
//! > Insights is on or off for a cluster", so a cluster whose captured value turns the setting on
//! > publishes the `ECS/ContainerInsights` series of its own dimension while it holds a workload to
//! > sample, and a cluster the value turns off publishes none of it at all.
//!
//! The rows span what the rule generalises over: where the value in force comes from (the caller's
//! own principal setting, the account-wide default standing in for a principal setting that was
//! cleared again, an account that only ever wrote the default) and which of the values the setting
//! takes it is (`enabled`, `enhanced`, `disabled`).
//!
//! Nothing here reaches into a state struct: the settings are written through
//! `PutAccountSetting`/`PutAccountSettingDefault`/`DeleteAccountSetting` and read back through
//! `ListAccountSettings` and `DescribeClusters`, and the telemetry is read through CloudWatch's OWN
//! `GetMetricData` and `ListMetrics` and CloudWatch Logs' OWN `DescribeLogGroups` — the stores a
//! client's `PutMetricData` and `PutLogEvents` write into.
//!
//! What this suite reads that its siblings do not: that the account value in force RESOLVES TO
//! EXACTLY ONE setting for the name and names the principal it came from, including after the
//! caller's own value has been cleared again, and that the series that value opens is reachable
//! through `GetMetricData` — the windowed, `MetricStat`-shaped read a dashboard and an
//! autoscaling policy make, narrowed to the unit the counts are published in — rather than
//! through the `GetMetricStatistics` its siblings read
//! ([`crate::container_insights_inherited_account_setting`],
//! [`crate::insights_inherited_default_standalone_task`]), which is the whole path a client that
//! enables the setting once at the account level and then watches the namespace takes.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, caller_principal, cloudwatch, emulator_with_cloudwatch_and_logs,
    list, logs, ok, poll_until, service, string, ACCOUNT,
};

/// The namespace Amazon ECS publishes Container Insights metrics in, the metric this suite reads,
/// the unit a count is published in and the dimension a cluster-level metric carries — spelled out
/// here rather than imported, so a wrong constant in the implementation cannot make a test pass.
const NAMESPACE: &str = "ECS/ContainerInsights";
const TASK_COUNT: &str = "TaskCount";
const COUNT_UNIT: &str = "Count";
const CLUSTER_DIMENSION: &str = "ClusterName";

/// A unit the counts of that namespace are NOT published in, so a read asking for it reads
/// nothing: one of the modelled `StandardUnit` values
/// (`smithy_query(query="shape",shape="StandardUnit",model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`).
const OTHER_UNIT: &str = "Percent";

/// The account setting, and the cluster setting, named `containerInsights`
/// (`smithy_query(query="shape", shape="ClusterSettingName")` — the single value that enum holds),
/// and the values this suite writes for it.
const SETTING: &str = "containerInsights";
const ENABLED: &str = "enabled";
const ENHANCED: &str = "enhanced";
const DISABLED: &str = "disabled";

/// The image every container below names, and a program that names a long wait with nothing after
/// it to do: a task placed with it is running while its cluster's series is read.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";
const WAITS: [&str; 3] = ["sh", "-c", "sleep 3600"];

/// How often a poll re-reads, and how long one keeps trying before it gives up. Generous: a
/// collection is owed on the clock, this suite runs beside every other test of the workspace, and
/// every poll stops the instant its own condition holds.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const POLL_BUDGET: Duration = Duration::from_secs(90);

/// How many COLLECTIONS the inheriting cluster's own series must have taken before the silence of
/// its explicitly disabled sibling is accepted. Anchoring that silence on collections that really
/// happened, rather than on a span of this host's clock, is what makes it a window the SETTING
/// suppressed rather than one read before anything could have been published at all.
const COLLECTIONS_WATCHED: f64 = 3.0;

/// The statistics this suite reads the series by: the count a collection recorded, and how many
/// collections the window holds.
const MAXIMUM: &str = "Maximum";
const SAMPLE_COUNT: &str = "SampleCount";

/// One row of the resolution table: the account state in force when a cluster with no settings of
/// its own is created, and the value that create therefore captures.
struct Row {
    case: &'static str,
    cluster: &'static str,
    /// The account-wide default in force at the create (`PutAccountSettingDefault`).
    account_default: &'static str,
    /// The value written for the CALLER's own principal before the create (`PutAccountSetting`),
    /// and `None` for a caller that writes none of its own.
    principal_setting: Option<&'static str>,
    /// Whether the caller's own setting is CLEARED again before the create
    /// (`DeleteAccountSetting`), so the account-wide default is what is left in force for it.
    cleared: bool,
    /// The value `ListAccountSettings(effectiveSettings=true)` must resolve, and so the value the
    /// create captures.
    effective: &'static str,
    /// Whether that value belongs to the ROOT user — the principal the account-wide defaults are
    /// those of — rather than to the caller itself.
    from_root: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the caller's own enabled setting over a disabled default",
        cluster: "effective-own-enabled",
        account_default: DISABLED,
        principal_setting: Some(ENABLED),
        cleared: false,
        effective: ENABLED,
        from_root: false,
    },
    Row {
        case: "the caller's own enhanced setting over a disabled default",
        cluster: "effective-own-enhanced",
        account_default: DISABLED,
        principal_setting: Some(ENHANCED),
        cleared: false,
        effective: ENHANCED,
        from_root: false,
    },
    Row {
        case: "the caller's own disabled setting over an enabled default",
        cluster: "effective-own-disabled",
        account_default: ENABLED,
        principal_setting: Some(DISABLED),
        cleared: false,
        effective: DISABLED,
        from_root: false,
    },
    Row {
        case: "the caller's own setting cleared again, so the enabled default stands",
        cluster: "effective-cleared-default",
        account_default: ENABLED,
        principal_setting: Some(DISABLED),
        cleared: true,
        effective: ENABLED,
        from_root: true,
    },
    Row {
        case: "an account that wrote only the enhanced default",
        cluster: "effective-default-only",
        account_default: ENHANCED,
        principal_setting: None,
        cleared: false,
        effective: ENHANCED,
        from_root: true,
    },
];

/// RULE (the resolution): the setting in force for a caller is the principal's own where it wrote
/// one and the account-wide default otherwise — exactly ONE value for the name, named with the
/// principal it came from — and a cluster created with no setting of its own carries that very
/// value.
#[tokio::test]
async fn the_effective_account_setting_is_what_a_bare_create_captures() {
    for row in ROWS {
        let case = row.case;
        // Each row on its own emulator, so nothing another row wrote is what it resolves.
        let router = service();
        ok(
            &router,
            "PutAccountSettingDefault",
            json!({ "name": SETTING, "value": row.account_default }),
            case,
        )
        .await;
        if let Some(value) = row.principal_setting {
            let written = ok(
                &router,
                "PutAccountSetting",
                json!({ "name": SETTING, "value": value }),
                case,
            )
            .await;
            assert_eq!(
                written["setting"]["principalArn"],
                json!(caller_principal()),
                "case {case:?}: expected the write to name the caller's own principal, got \
                 {written}"
            );
        }
        if row.cleared {
            let cleared = ok(
                &router,
                "DeleteAccountSetting",
                json!({ "name": SETTING }),
                case,
            )
            .await;
            assert_eq!(
                cleared["setting"]["value"],
                json!(row.principal_setting),
                "case {case:?}: expected the disable to report the value it cleared, got {cleared}"
            );
        }

        // "If true, the account settings for the root user or the default setting for the
        // principalArn are returned": every name has an effective value, so a read narrowed to one
        // name answers exactly one setting.
        let effective = effective_settings(&router, case).await;
        assert_eq!(
            effective.len(),
            1,
            "case {case:?}: expected exactly one {SETTING} setting in force, got {effective:?}"
        );
        let resolved = &effective[0];
        assert_eq!(
            resolved["name"],
            json!(SETTING),
            "case {case:?}: expected the setting to name {SETTING}, got {resolved}"
        );
        assert_eq!(
            resolved["value"],
            json!(row.effective),
            "case {case:?}: expected {SETTING} to resolve to {:?}, got {resolved}",
            row.effective
        );
        let owner = match row.from_root {
            true => root_principal(),
            false => caller_principal(),
        };
        assert_eq!(
            resolved["principalArn"],
            json!(owner),
            "case {case:?}: expected the value in force to come from {owner}, got {resolved}"
        );

        // "If false, the account settings for the principalArn are returned if they're set.
        // Otherwise, no account settings are returned" — so a caller whose own setting was never
        // written, or was cleared again, has none of its own however the value in force resolves.
        let explicit = explicit_settings(&router, case).await;
        let expected_explicit = match (row.principal_setting, row.cleared) {
            (Some(value), false) => vec![json!(value)],
            _ => Vec::new(),
        };
        let written_values: Vec<Value> = explicit
            .iter()
            .map(|setting| setting["value"].clone())
            .collect();
        assert_eq!(
            written_values, expected_explicit,
            "case {case:?}: expected the caller's own {SETTING} settings to be \
             {expected_explicit:?}, got {explicit:?}"
        );
        // The create names NO settings of its own, so what the cluster carries is what was in
        // force for the caller at that instant.
        ok(&router, "CreateCluster", json!({ "clusterName": row.cluster }), case).await;
        let carried = reported_setting(&router, row.cluster, case).await;
        assert_eq!(
            carried.as_deref(),
            Some(row.effective),
            "case {case:?}: expected {} to carry {:?}, got {carried:?}",
            row.cluster,
            row.effective
        );
    }
}

/// RULE (the series that value opens): a cluster whose captured value turns Container Insights on
/// publishes the `ECS/ContainerInsights` series of its own dimension — the count of the tasks it
/// holds, in the unit a count is published in, beside the performance log group — while a sibling
/// whose create named `disabled` over that same account value publishes nothing at all.
#[tokio::test]
async fn an_inherited_enabled_setting_publishes_the_task_count_and_a_disabled_sibling_does_not() {
    let case = "a bare cluster inheriting the caller's enabled setting beside a disabled sibling";
    // ONE emulator, so both clusters resolve the same account value and run against one clock: the
    // contrast is read rather than inferred from two runs.
    let router = emulator_with_cloudwatch_and_logs();
    ok(
        &router,
        "PutAccountSetting",
        json!({ "name": SETTING, "value": ENABLED }),
        case,
    )
    .await;
    let effective = effective_settings(&router, case).await;
    assert_eq!(
        effective.len(),
        1,
        "case {case:?}: expected exactly one {SETTING} setting in force, got {effective:?}"
    );
    assert_eq!(
        effective[0]["value"],
        json!(ENABLED),
        "case {case:?}: expected the value in force to be {ENABLED:?}, got {:?}",
        effective[0]
    );

    let inheriting = "insights-account-default-inherited";
    let sibling = "insights-account-default-overridden";
    ok(&router, "CreateCluster", json!({ "clusterName": inheriting }), case).await;
    ok(
        &router,
        "CreateCluster",
        json!({
            "clusterName": sibling,
            "settings": [{ "name": SETTING, "value": DISABLED }],
        }),
        case,
    )
    .await;
    for (cluster, carried) in [(inheriting, ENABLED), (sibling, DISABLED)] {
        let reported = reported_setting(&router, cluster, case).await;
        assert_eq!(
            reported.as_deref(),
            Some(carried),
            "case {case:?}: expected {cluster} to carry {carried:?}, got {reported:?}"
        );
    }

    // A workload for each to report on: the series exists for the tasks a cluster HOLDS, so both
    // clusters hold one and only the setting tells them apart.
    for (cluster, family) in [
        (inheriting, "insightsaccountinherited"),
        (sibling, "insightsaccountoverridden"),
    ] {
        let task = run_task(&router, cluster, family, case).await;
        await_running(&router, cluster, &task, case).await;
    }

    // What the inheriting cluster owes: the count of its one running task, read the way the client
    // of a dashboard reads it.
    let counted = poll_until(
        case,
        &format!("a {TASK_COUNT} datapoint counting the running task of {inheriting}"),
        || async {
            json!(task_count_values(&router, inheriting, MAXIMUM, COUNT_UNIT)
                .await
                .into_iter()
                .find(|value| *value >= 1.0))
        },
        |answered| !answered.is_null(),
    )
    .await;
    assert_eq!(
        counted,
        json!(1.0),
        "case {case:?}: expected {inheriting} to count its one running task, got {counted}"
    );
    // The same series asked for in a unit it is not published in reads nothing, so the unit the
    // datapoint above was read under is the unit it carries rather than one the read ignored.
    let other_unit = task_count_values(&router, inheriting, MAXIMUM, OTHER_UNIT).await;
    assert!(
        other_unit.is_empty(),
        "case {case:?}: expected no {TASK_COUNT} for {inheriting} in {OTHER_UNIT}, got \
         {other_unit:?}"
    );
    let listed = listed_metrics(&router, inheriting).await;
    assert!(
        listed.contains(&TASK_COUNT.to_string()),
        "case {case:?}: expected {NAMESPACE} to list {TASK_COUNT} for {inheriting}, got {listed:?}"
    );
    let wanted_group = performance_group(inheriting);
    poll_until(
        case,
        &format!("the performance log group {wanted_group}"),
        || async { json!(insights_log_groups(&router).await) },
        |answered| {
            answered
                .as_array()
                .is_some_and(|groups| groups.contains(&json!(wanted_group)))
        },
    )
    .await;

    // And what the sibling owes: nothing, across a window in which the inheriting cluster's own
    // collections DID happen.
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let points = task_count_values(&router, sibling, MAXIMUM, COUNT_UNIT).await;
        assert!(
            points.is_empty(),
            "case {case:?}: expected no {TASK_COUNT} datapoint for {sibling}, got {points:?}"
        );
        let listed = listed_metrics(&router, sibling).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected {NAMESPACE} to list no metric for {sibling}, got {listed:?}"
        );
        let groups = insights_log_groups(&router).await;
        assert!(
            !groups.contains(&performance_group(sibling)),
            "case {case:?}: expected no performance log group for {sibling}, got {groups:?}"
        );
        let collections: f64 = task_count_values(&router, inheriting, SAMPLE_COUNT, COUNT_UNIT)
            .await
            .into_iter()
            .sum();
        if collections >= COLLECTIONS_WATCHED {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {inheriting} to take at least {COLLECTIONS_WATCHED} \
             collections, got {collections}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The ARN of the account's ROOT user, the principal whose account settings ARE the account-wide
/// defaults — spelled out here rather than imported.
fn root_principal() -> String {
    format!("arn:aws:iam::{ACCOUNT}:root")
}

/// The `containerInsights` settings in force for the caller
/// (`ListAccountSettings$effectiveSettings`).
async fn effective_settings(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let body = ok(
        router,
        "ListAccountSettings",
        json!({ "name": SETTING, "effectiveSettings": true }),
        case,
    )
    .await;
    list(&body, "settings", case)
}

/// The `containerInsights` settings the CALLER itself has written, which is what the same read
/// answers with no `effectiveSettings`.
async fn explicit_settings(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let body = ok(
        router,
        "ListAccountSettings",
        json!({ "name": SETTING }),
        case,
    )
    .await;
    body["settings"].as_array().cloned().unwrap_or_default()
}

/// The `containerInsights` value `DescribeClusters` reports for one cluster
/// (`DescribeClusters$include`: the `SETTINGS` field).
async fn reported_setting(
    router: &MultiServiceRouter,
    cluster: &str,
    case: &str,
) -> Option<String> {
    let body = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [cluster], "include": ["SETTINGS"] }),
        case,
    )
    .await;
    let described = list(&body, "clusters", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the cluster back, got {body}"));
    list(&described, "settings", case)
        .into_iter()
        .find(|setting| setting["name"] == json!(SETTING))
        .map(|setting| string(&setting, "value", case))
}

/// Register a FARGATE/`awsvpc` revision of `family` and place ONE standalone task of it in
/// `cluster`, answering the task's ARN.
async fn run_task(router: &MultiServiceRouter, cluster: &str, family: &str, case: &str) -> String {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [{
                "name": "app",
                "image": IMAGE,
                "essential": true,
                "command": WAITS,
            }],
        }),
        case,
    )
    .await;
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": cluster,
            "taskDefinition": family,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    assert!(
        list(&placed, "failures", case).is_empty(),
        "case {case:?}: expected the placement to report no failure, got {placed}"
    );
    let task = list(&placed, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected RunTask to place one task, got {placed}")
        });
    string(&task, "taskArn", case)
}

/// Wait until `DescribeTasks` reports one task `RUNNING`.
async fn await_running(router: &MultiServiceRouter, cluster: &str, task_arn: &str, case: &str) {
    poll_until(
        case,
        &format!("{task_arn} to reach RUNNING"),
        || async {
            let body = ok(
                router,
                "DescribeTasks",
                json!({ "cluster": cluster, "tasks": [task_arn] }),
                case,
            )
            .await;
            list(&body, "tasks", case)
                .into_iter()
                .next()
                .unwrap_or(Value::Null)
        },
        |task| task["lastStatus"] == json!("RUNNING"),
    )
    .await;
}

/// Epoch seconds, for the window a metric read asks about.
fn epoch_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// Every `TaskCount` figure CloudWatch answers for one cluster, read the way the client of a
/// dashboard reads it: ONE `GetMetricData` query over the cluster's dimension, folded by `stat`
/// into the one-minute periods those series are published at, and narrowed to the `unit` the
/// caller expects them in.
async fn task_count_values(
    router: &MultiServiceRouter,
    cluster: &str,
    stat: &str,
    unit: &str,
) -> Vec<f64> {
    let now = epoch_seconds();
    let answer = cloudwatch(
        router,
        "GetMetricData",
        json!({
            "MetricDataQueries": [{
                "Id": "taskcount",
                "MetricStat": {
                    "Metric": {
                        "Namespace": NAMESPACE,
                        "MetricName": TASK_COUNT,
                        "Dimensions": [{ "Name": CLUSTER_DIMENSION, "Value": cluster }],
                    },
                    "Period": 60,
                    "Stat": stat,
                    "Unit": unit,
                },
                "ReturnData": true,
            }],
            "StartTime": now - 1200.0,
            "EndTime": now + 1200.0,
        }),
    )
    .await;
    let results = answer["MetricDataResults"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        results.len(),
        1,
        "expected one result for the one query asked about {cluster}, got {answer}"
    );
    assert_eq!(
        results[0]["Id"],
        json!("taskcount"),
        "expected the result to carry the query's own id, got {answer}"
    );
    results[0]["Values"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .collect()
}

/// The metric names CloudWatch lists in the namespace for one cluster's dimension — every metric
/// that carries it, whatever it carries beside it ("[i]f you specify one dimension name and a
/// metric has that dimension and also other dimensions, it will be returned",
/// `ListMetricsInput$Dimensions`).
async fn listed_metrics(router: &MultiServiceRouter, cluster: &str) -> Vec<String> {
    let listed = cloudwatch(
        router,
        "ListMetrics",
        json!({
            "Namespace": NAMESPACE,
            "Dimensions": [{ "Name": CLUSTER_DIMENSION, "Value": cluster }],
        }),
    )
    .await;
    let mut names: Vec<String> = listed["Metrics"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|metric| metric["MetricName"].as_str().map(str::to_string))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The performance log group Container Insights keeps for one cluster, by the naming it keeps them
/// under — spelled out here rather than imported.
fn performance_group(cluster: &str) -> String {
    format!("/aws/ecs/containerinsights/{cluster}/performance")
}

/// The names of the log groups CloudWatch Logs holds under the Container Insights prefix.
async fn insights_log_groups(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = logs(
        router,
        "DescribeLogGroups",
        json!({ "logGroupNamePrefix": "/aws/ecs/containerinsights/" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected DescribeLogGroups to answer 200, got {status} with {body}"
    );
    body["logGroups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|group| group["logGroupName"].as_str().map(str::to_string))
        .collect()
}
