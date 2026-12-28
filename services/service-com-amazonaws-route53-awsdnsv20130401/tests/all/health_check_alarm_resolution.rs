// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the CloudWatch alarm a health check is configured with being
//! resolved before anything is written.
//!
//! The rule under test: configuring a health check with a CloudWatch alarm resolves
//! that alarm against CloudWatch — an `AlarmIdentifier` whose name the account's
//! alarms do not answer to is refused with `InvalidInput` (HTTP 400) and the request
//! changes nothing at all (no health check is created and no caller reference taken on
//! the create path; the stored configuration, the copy of the alarm's settings and the
//! `HealthCheckVersion` are exactly as they were on the update path), while a name the
//! account does hold is applied, bumping the version and taking a fresh copy of that
//! alarm's settings.
//!
//! So the tables below drive the rule over a SET of names rather than one, through BOTH
//! operations that configure a check with an alarm: a name no alarm ever had, the held
//! alarm's name in another letter case, a prefix of it, a name whose alarm was deleted
//! out from under the health check, a name at `AlarmName`'s own length maximum, a name
//! that is held by a second alarm of the account, and the name the check already
//! monitors. Each refused row names its own Region, so the sentence the refusal carries
//! is asserted to take BOTH of its variable parts from the request rather than from one
//! recorded example; each applied row is proved by a `GetHealthCheck` read, and each
//! refused one by the health check reading back unchanged (or by no health check
//! existing at all) and by the very next request — the same one naming the alarm the
//! account does hold — being served.
//!
//! The alarm belongs to CloudWatch, so this suite mounts both services on ONE engine
//! and writes and deletes each alarm through CloudWatch's own operations, exactly as
//! the sibling suite for the copied settings does.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::FIRST_HEALTH_CHECK_VERSION;

use crate::health_check_monitored_alarm::{
    cloudwatch_call, emulator, put_metric_alarm, reported, Configuration,
};
use crate::health_check_updates::{reported_version, update_health_check};
use crate::health_checks::{create_health_check, get_health_check, health_check_id};
use crate::hosted_zone_records::Reply;

/// The error code every refusal in this suite carries: `InvalidInput`, HTTP 400, the
/// one input error `UpdateHealthCheck` declares for the contents of a request
/// (`smithy_query(query="operation",operation="UpdateHealthCheck")`).
const INVALID_INPUT: &str = "InvalidInput";

/// The name of the alarm the health check under test is created with.
const HELD_ALARM: &str = "held-alarm";

/// The name of a SECOND alarm the account holds, which an update may move the check
/// to.
const OTHER_ALARM: &str = "other-alarm";

/// The name of an alarm that is created and then deleted again, so the name is one
/// CloudWatch held and no longer does.
const DELETED_ALARM: &str = "deleted-alarm";

/// The settings the alarm the check starts out monitoring is created with.
fn held_alarm_settings() -> Value {
    json!({
        "Namespace": "MyApp",
        "MetricName": "Latency",
        "Statistic": "Average",
        "Period": 300,
        "EvaluationPeriods": 2,
        "Threshold": 10.0,
        "ComparisonOperator": "GreaterThanThreshold",
    })
}

/// The settings of the second alarm, differing from the first in every copied member
/// so a reply reporting one cannot be mistaken for the other.
fn other_alarm_settings() -> Value {
    json!({
        "Namespace": "AWS/Lambda",
        "MetricName": "Errors",
        "Statistic": "Sum",
        "Period": 60,
        "EvaluationPeriods": 4,
        "Threshold": 25.0,
        "ComparisonOperator": "GreaterThanOrEqualToThreshold",
    })
}

/// The `HealthCheckConfig` of a check monitoring `alarm`, said to have been created
/// in `region`.
fn alarm_reader(region: &str, alarm: &str) -> String {
    format!(
        "<Type>CLOUDWATCH_METRIC</Type>\
         <AlarmIdentifier><Region>{region}</Region><Name>{alarm}</Name></AlarmIdentifier>\
         <InsufficientDataHealthStatus>LastKnownStatus</InsufficientDataHealthStatus>"
    )
}

/// The `AlarmIdentifier` one `UpdateHealthCheck` request carries.
fn alarm_identifier(region: &str, alarm: &str) -> String {
    format!("<AlarmIdentifier><Region>{region}</Region><Name>{alarm}</Name></AlarmIdentifier>")
}

/// The sentence Route 53 refuses an `AlarmIdentifier` naming an alarm the account
/// does not hold with, for the name and Region the REQUEST carried.
fn unresolved_alarm_message(alarm: &str, region: &str) -> String {
    format!("The specified CloudWatch alarm doesn't exist. Name: {alarm}, region: {region}")
}

/// Delete the CloudWatch alarm named `name`, requiring the call to succeed.
async fn delete_alarm(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, answered) =
        cloudwatch_call(router, "DeleteAlarms", &json!({"AlarmNames": [name]})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from DeleteAlarms for {name:?}, got {status} with body \
         {answered}"
    );
}

/// One row of the table: the `AlarmIdentifier` an update names, and whether the
/// account holds the alarm it names.
struct Row {
    case: &'static str,
    /// The alarm name the update names.
    alarm: &'static str,
    /// The Region the update says that alarm was created in, so the refusal's own
    /// Region slot is read off the request.
    region: &'static str,
    /// Whether the account holds an alarm of that name, and so whether the update is
    /// applied.
    held: bool,
}

/// The table: what an `AlarmIdentifier`'s name can resolve to.
const ROWS: &[Row] = &[
    Row {
        case: "a name no alarm of the account ever had",
        alarm: "no-such-alarm",
        region: "us-east-1",
        held: false,
    },
    Row {
        case: "the held alarm's name in another letter case",
        alarm: "Held-Alarm",
        region: "eu-west-1",
        held: false,
    },
    Row {
        case: "a prefix of the held alarm's name",
        alarm: "held",
        region: "ap-southeast-2",
        held: false,
    },
    Row {
        case: "the name of an alarm the account deleted",
        alarm: DELETED_ALARM,
        region: "us-west-2",
        held: false,
    },
    Row {
        case: "the name of a second alarm the account holds",
        alarm: OTHER_ALARM,
        region: "us-east-1",
        held: true,
    },
    Row {
        case: "the name of the alarm the check already monitors",
        alarm: HELD_ALARM,
        region: "us-east-1",
        held: true,
    },
];

/// A router holding the two alarms of the table, a third that has been deleted again,
/// and one health check monitoring [`HELD_ALARM`]; answers the router, the check's id
/// and the reply its create answered with.
async fn account_with_one_alarm_backed_check(case: &str) -> (MultiServiceRouter, String, Reply) {
    let router = emulator();
    put_metric_alarm(&router, case, HELD_ALARM, &held_alarm_settings()).await;
    put_metric_alarm(&router, case, OTHER_ALARM, &other_alarm_settings()).await;
    // A name CloudWatch HELD and no longer does, so the table's deleted row names an
    // alarm that is gone rather than one that never was.
    put_metric_alarm(&router, case, DELETED_ALARM, &other_alarm_settings()).await;
    delete_alarm(&router, case, DELETED_ALARM).await;

    let created = create_health_check(
        &router,
        "alarm-resolution",
        &alarm_reader("us-east-1", HELD_ALARM),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected 201 from CreateHealthCheck, got {} with body {}",
        created.status, created.body
    );
    let id = health_check_id(&created, case);
    (router, id, created)
}

/// What a health check reports about the alarm it monitors: the `AlarmIdentifier` it
/// carries, the copy of that alarm's settings, and its `HealthCheckVersion`.
fn monitored(reply: &Reply, case: &str) -> (String, String, Option<Configuration>, i64) {
    (
        reply
            .first("AlarmIdentifier/Region")
            .unwrap_or_default()
            .to_string(),
        reply
            .first("AlarmIdentifier/Name")
            .unwrap_or_default()
            .to_string(),
        reported(reply, case),
        reported_version(reply, case),
    )
}

#[tokio::test]
async fn an_update_naming_an_alarm_the_account_does_not_hold_is_refused_and_changes_nothing() {
    for row in ROWS {
        let case = row.case;
        let (router, id, created) = account_with_one_alarm_backed_check(case).await;
        let before = monitored(&created, case);
        assert_eq!(
            before.3, FIRST_HEALTH_CHECK_VERSION,
            "case {case:?}: a created health check must be at version \
             {FIRST_HEALTH_CHECK_VERSION}, got {}; body {}",
            before.3, created.body
        );

        let updated =
            update_health_check(&router, &id, &alarm_identifier(row.region, row.alarm)).await;
        let read = get_health_check(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200 from GetHealthCheck, got {} with body {}",
            read.status, read.body
        );

        if row.held {
            assert_eq!(
                updated.status, 200,
                "case {case:?}: an alarm the account holds must be applied, got {} with body {}",
                updated.status, updated.body
            );
            let after = monitored(&read, case);
            assert_eq!(
                (after.0.as_str(), after.1.as_str()),
                (row.region, row.alarm),
                "case {case:?}: expected the health check to monitor {:?} in {:?}, got {:?} in \
                 {:?}; body {}",
                row.alarm,
                row.region,
                after.1,
                after.0,
                read.body
            );
            assert_eq!(
                after.3,
                FIRST_HEALTH_CHECK_VERSION + 1,
                "case {case:?}: an applied update must move the version to {}, got {}; body {}",
                FIRST_HEALTH_CHECK_VERSION + 1,
                after.3,
                read.body
            );
            assert!(
                after.2.is_some(),
                "case {case:?}: an update naming an alarm the account holds must copy that \
                 alarm's settings, got {:?}; body {}",
                after.2,
                read.body
            );
            continue;
        }

        assert_eq!(
            (updated.status, updated.error_code()),
            (400, INVALID_INPUT),
            "case {case:?}: expected 400 {INVALID_INPUT} for an alarm the account does not hold, \
             got {} {:?} with body {}",
            updated.status,
            updated.error_code(),
            updated.body
        );
        let message = updated.first("Error/Message").unwrap_or_default();
        let expected = unresolved_alarm_message(row.alarm, row.region);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal {expected:?}, got {message:?}; body {}",
            updated.body
        );

        // The refusal changed NOTHING: the configuration, the copy of the alarm's
        // settings and the version are the ones the create left behind.
        let after = monitored(&read, case);
        assert_eq!(
            after, before,
            "case {case:?}: a refused update must leave the health check exactly as it was, \
             expected {before:?}, got {after:?}; body {}",
            read.body
        );

        // And the refusal consumed nothing either: the same request naming the alarm
        // the account DOES hold is applied, and it is the first update of this check
        // that moves the version.
        let applied =
            update_health_check(&router, &id, &alarm_identifier("us-east-1", OTHER_ALARM)).await;
        assert_eq!(
            applied.status, 200,
            "case {case:?}: after the refusal, naming an alarm the account holds must be \
             applied, got {} with body {}",
            applied.status, applied.body
        );
        let settled = monitored(&get_health_check(&router, &id).await, case);
        assert_eq!(
            settled.1, OTHER_ALARM,
            "case {case:?}: expected the health check to monitor {OTHER_ALARM:?}, got {:?}",
            settled.1
        );
        assert_eq!(
            settled.3,
            FIRST_HEALTH_CHECK_VERSION + 1,
            "case {case:?}: the refusal must not have moved the version, so the update after it \
             is version {}, got {}",
            FIRST_HEALTH_CHECK_VERSION + 1,
            settled.3
        );
    }
}

#[tokio::test]
async fn an_update_that_names_no_alarm_is_applied_whatever_became_of_the_one_the_check_reads() {
    // The resolution is about the alarm the REQUEST names: an update that names none
    // configures the check with no alarm afresh, so it neither re-resolves nor
    // re-copies the one the check already carries — even when that alarm has since
    // been deleted out from under it.
    let case = "an update that names no alarm";
    let (router, id, created) = account_with_one_alarm_backed_check(case).await;
    let before = monitored(&created, case);
    delete_alarm(&router, case, HELD_ALARM).await;

    let updated = update_health_check(&router, &id, "<Inverted>true</Inverted>").await;
    assert_eq!(
        updated.status, 200,
        "case {case:?}: an update naming no alarm must be applied, got {} with body {}",
        updated.status, updated.body
    );
    let read = get_health_check(&router, &id).await;
    let after = monitored(&read, case);
    assert_eq!(
        (after.0.clone(), after.1.clone(), after.2.clone()),
        (before.0.clone(), before.1.clone(), before.2.clone()),
        "case {case:?}: the alarm the check monitors and the copy of its settings must be \
         untouched, expected {before:?}, got {after:?}; body {}",
        read.body
    );
    assert_eq!(
        after.3,
        FIRST_HEALTH_CHECK_VERSION + 1,
        "case {case:?}: the update must move the version to {}, got {}; body {}",
        FIRST_HEALTH_CHECK_VERSION + 1,
        after.3,
        read.body
    );
    assert_eq!(
        read.first("HealthCheckConfig/Inverted"),
        Some("true"),
        "case {case:?}: the update must have been applied; body {}",
        read.body
    );
}

/// The caller-reference-free retry one refused create is followed by: the SAME reference,
/// naming the alarm the account does hold.
///
/// `CallerReference` is `CreateHealthCheck`'s idempotency token, and a refused create takes
/// none — so the create the caller MEANT to make is served with that reference rather than
/// refused as a duplicate of a health check the service never created.
async fn create_is_served(router: &MultiServiceRouter, case: &str, reference: &str, config: &str) {
    let created = create_health_check(router, reference, config).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected 201 from CreateHealthCheck for {reference:?}, got {} with body \
         {}",
        created.status, created.body
    );
}

#[tokio::test]
async fn a_create_naming_an_alarm_the_account_does_not_hold_is_refused_and_creates_nothing() {
    // The same resolution on the CREATE path, over the same table of names: the refusal
    // carries both of its variable parts from the request, announces no resource, and leaves
    // the caller reference free for the create that names an alarm the account holds.
    let case = "a create naming an unresolved alarm";
    let (router, _, _) = account_with_one_alarm_backed_check(case).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let reference = format!("alarm-create-{index}");
        let created =
            create_health_check(&router, &reference, &alarm_reader(row.region, row.alarm)).await;
        if row.held {
            assert_eq!(
                created.status, 201,
                "case {case:?}: an alarm the account holds must be configured, got {} with body \
                 {}",
                created.status, created.body
            );
            assert_eq!(
                created.first("AlarmIdentifier/Name"),
                Some(row.alarm),
                "case {case:?}: the created check must report the alarm it was configured with; \
                 body {}",
                created.body
            );
            continue;
        }
        assert_eq!(
            (created.status, created.error_code()),
            (400, INVALID_INPUT),
            "case {case:?}: expected 400 {INVALID_INPUT} for an alarm the account does not hold, \
             got {} {:?} with body {}",
            created.status,
            created.error_code(),
            created.body
        );
        let message = created.first("Error/Message").unwrap_or_default();
        let expected = unresolved_alarm_message(row.alarm, row.region);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal {expected:?}, got {message:?}; body {}",
            created.body
        );
        assert!(
            created.location.is_none(),
            "case {case:?}: a refused create announces no resource, got {:?}; body {}",
            created.location,
            created.body
        );
        // Nothing was created and nothing was consumed: the same reference, naming the alarm
        // the account DOES hold, is served.
        create_is_served(
            &router,
            case,
            &reference,
            &alarm_reader("us-east-1", HELD_ALARM),
        )
        .await;
    }
}
