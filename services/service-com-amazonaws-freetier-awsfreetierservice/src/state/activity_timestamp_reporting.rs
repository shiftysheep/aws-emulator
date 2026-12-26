// SPDX-License-Identifier: CC0-1.0

//! Which of an activity's two lifecycle instants a reader reports, driven over the wire
//! through the one statement of that rule this module keeps
//! ([`super::Activity::reports_started_at`] and
//! [`super::Activity::reports_completed_at`]).
//!
//! The rule is written out HERE from the two member documentations it comes from, so the
//! accessors are held to the specification rather than to themselves, and the same table
//! is then asserted against what `GetAccountActivity` puts on the wire for a row in each
//! status — so a handler that stopped filtering through the accessors, or an accessor
//! that changed one of its two branches, fails here.

use ::aws_smithy_types::date_time::Format;
use ::aws_smithy_types::DateTime;
use ::serde_json::{json, Value};
use super::test_harness::{harness, ok};
use super::{
    Activity, ComAmazonawsFreetierAwsfreetierserviceState, ACTIVITY_STATUS_COMPLETED,
    ACTIVITY_STATUS_EXPIRING, ACTIVITY_STATUS_IN_PROGRESS, ACTIVITY_STATUS_NOT_STARTED,
};
use crate::ops::types::ACTIVITY_STATUS_VALUES;

/// Every `ActivityStatus` the model declares, with the two lifecycle instants a reader
/// reports for an activity in it.
///
/// Written out from the member documentation rather than asked of the accessors under
/// test: `smithy_query(query="doc",shape="GetAccountActivityResponse",member="startedAt")`
/// says "This field appears only for activities in the IN_PROGRESS or COMPLETED states",
/// and the same query for `completedAt` says "This field appears only for activities in
/// the COMPLETED state". The whole modelled value set is covered, including the status
/// that reports neither while holding both instants.
const REPORTED: [(&str, bool, bool); 4] = [
    // (status, the row reports `startedAt`, the row reports `completedAt`)
    (ACTIVITY_STATUS_NOT_STARTED, false, false),
    (ACTIVITY_STATUS_IN_PROGRESS, true, false),
    (ACTIVITY_STATUS_COMPLETED, true, true),
    (ACTIVITY_STATUS_EXPIRING, false, false),
];

/// The instants every staged row stores, far enough apart that a reader reporting one
/// member's instant under another member's name is visible.
const EXPIRES_AT_MILLIS: i64 = 1_699_000_000_000;
const STARTED_AT_MILLIS: i64 = 1_700_000_000_000;
const COMPLETED_AT_MILLIS: i64 = 1_700_003_600_500;

/// Put every row of the account's catalog in `status` with all three instants stored,
/// and answer the rows as the store now holds them.
///
/// Storing both lifecycle instants on every row is what makes the rule observable: a
/// member the status withholds is one the store HAS, so its absence from the response is
/// the reader's doing and not the catalog's.
fn staged(engine: &::engine::InMemoryEngine, status: &str) -> Vec<Activity> {
    let state = engine.state::<ComAmazonawsFreetierAwsfreetierserviceState>();
    let mut store = state.lock();
    let rows = store
        .activities
        .get_mut(super::caller_account_id())
        .expect("the seeded catalog is the caller's own");
    assert!(
        !rows.is_empty(),
        "case {status}: the catalog must hold at least one activity to assert the rule on"
    );
    for row in rows.iter_mut() {
        row.status = status.to_string();
        row.expires_at = Some(DateTime::from_millis(EXPIRES_AT_MILLIS));
        row.started_at = Some(DateTime::from_millis(STARTED_AT_MILLIS));
        row.completed_at = Some(DateTime::from_millis(COMPLETED_AT_MILLIS));
    }
    rows.clone()
}

/// The instant a reported date-time member names, in epoch milliseconds.
fn reported_millis(case: &str, payload: &Value, member: &str) -> i64 {
    let rendered = payload
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case}: expected {member} to be reported as a string, got {payload}")
        });
    DateTime::from_str(rendered, Format::DateTime)
        .unwrap_or_else(|error| panic!("case {case}: {member} = {rendered:?} must parse: {error}"))
        .to_millis()
        .unwrap_or_else(|error| panic!("case {case}: {member} = {rendered:?} is out of range: {error}"))
}

/// The accessors answer the documented rule for every `ActivityStatus` the model declares,
/// and the table above covers that whole value set — so a status added to the model has to
/// be answered here before it can be answered anywhere.
#[test]
fn the_row_reports_the_instants_its_status_documents() {
    let mut tabled: Vec<&str> = REPORTED.iter().map(|(status, _, _)| *status).collect();
    tabled.sort_unstable();
    let mut declared: Vec<&str> = ACTIVITY_STATUS_VALUES.to_vec();
    declared.sort_unstable();
    assert_eq!(
        tabled, declared,
        "case setup: every modelled ActivityStatus must have a row, got {tabled:?} of {declared:?}"
    );

    let catalog = super::seed_activities(super::now());
    for (status, reports_started, reports_completed) in REPORTED {
        for row in &catalog {
            let mut row = row.clone();
            row.status = status.to_string();
            assert_eq!(
                row.reports_started_at(),
                reports_started,
                "case {status} on {}: startedAt is reported only for an activity that has \
                 started, expected {reports_started}, got {}",
                row.activity_id,
                row.reports_started_at()
            );
            assert_eq!(
                row.reports_completed_at(),
                reports_completed,
                "case {status} on {}: completedAt is reported only for a completed activity, \
                 expected {reports_completed}, got {}",
                row.activity_id,
                row.reports_completed_at()
            );
        }
    }
}

/// `GetAccountActivity` reports exactly the instants the row's status reports, for a row
/// in every status the model declares, on a catalog that stores all three instants on
/// every row — so the response is checked against the documented rule and the row's own
/// answer against the same rule beside it.
#[tokio::test]
async fn the_activity_reader_reports_the_instants_the_row_reports() {
    for (status, reports_started, reports_completed) in REPORTED {
        let (router, engine) = harness();
        let rows = staged(&engine, status);

        for row in rows {
            let detail = ok(
                &router,
                "GetAccountActivity",
                &json!({"activityId": row.activity_id}),
            )
            .await;
            let case = format!("{status} on {}", row.activity_id);

            // The response is asserted against the TABLE below, and the row's own answer
            // against the same table here, so the handler, the accessors and the member
            // documentation are all held to one rule.
            assert_eq!(
                row.reports_started_at(),
                reports_started,
                "case {case}: the staged row must answer the tabled rule, got {}",
                row.reports_started_at()
            );
            assert_eq!(
                row.reports_completed_at(),
                reports_completed,
                "case {case}: the staged row must answer the tabled rule, got {}",
                row.reports_completed_at()
            );

            // The status does not gate `expiresAt` — "The time by which the activity
            // must be completed to receive a reward" is reported for every row — so a
            // reader that withheld every optional instant would not pass here.
            let expires_at = reported_millis(&case, &detail, "expiresAt");
            assert_eq!(
                expires_at, EXPIRES_AT_MILLIS,
                "case {case}: expiresAt is reported for a row in every status, and names the \
                 stored instant {EXPIRES_AT_MILLIS} ms, got {expires_at} ms from {detail}"
            );

            for (member, reported, stored_millis) in [
                ("startedAt", reports_started, STARTED_AT_MILLIS),
                ("completedAt", reports_completed, COMPLETED_AT_MILLIS),
            ] {
                if reported {
                    let got = reported_millis(&case, &detail, member);
                    assert_eq!(
                        got, stored_millis,
                        "case {case}: {member} must name the stored instant {stored_millis} ms, \
                         got {got} ms from {detail}"
                    );
                } else {
                    assert!(
                        detail[member].is_null(),
                        "case {case}: {member} is withheld in this status even though the row \
                         stores it, got {detail}"
                    );
                }
            }
        }
    }
}
