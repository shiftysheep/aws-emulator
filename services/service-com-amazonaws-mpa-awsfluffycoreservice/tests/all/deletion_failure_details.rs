// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the services `GetApprovalTeam` reports as having prevented an
//! approval team's removal (`DeletionFailureDetails`).
//!
//! The rule under test: a read reports every member the model declares off the STORED
//! record and under the condition the model documents for that member — here, the services
//! that prevented a team's removal are reported only for a team whose stored status code
//! says its deletion failed validation, one `DeletionFailureDetail$ServiceName` per service
//! in the order the failure recorded them, and for a team reporting any other status code
//! (or none) the member is absent whatever the record carries.
//!
//! The table spans the class the rule generalises over: how many services the record
//! carries (none at all, one, several, and the modelled maximum), the order they were
//! recorded in (so a reported order that is not the recorded one is caught), and which
//! status code the team reports them under (the one the member belongs to, and another
//! deletion failure it does not).
//!
//! No operation of this model reports a service as using a team, so the condition is
//! arranged through the state the handlers share — the way this crate's suites arrange a
//! policy catalog, a management account or a due instant — and read back through the
//! operation over the wire, so the route, the URI label, the JSON envelope and the HTTP
//! status are exercised with it.

use serde_json::Value;
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::create_described_team;
use crate::approval_team_lifecycle::{text, Harness};
use crate::identity_source_in_use_by_pending_update::wait_until_team_is_active;

/// `DeletionFailureDetailsList` is `length(max: 100)`
/// (`smithy_query(query="shape",shape="DeletionFailureDetailsList")`), so this is the
/// most details one read can report.
const MAX_DELETION_FAILURE_DETAILS: usize = 100;

/// What a row arranges on the stored team before the read.
enum Arrangement {
    /// Nothing prevented the team's removal: none was ever asked for.
    NoFailure,
    /// A removal these services prevented, recorded as the failed validation it is.
    FailedValidation(Vec<String>),
    /// Those same services on the record, under the status code a deletion the team's
    /// approvers never approved reports instead.
    FailedApproval(Vec<String>),
}

/// One row: how the stored team was arranged, and the service names the read must report
/// (`None` where it must report the member not at all).
struct Case {
    case: &'static str,
    team: &'static str,
    arrangement: Arrangement,
    expected: Option<Vec<String>>,
}

/// A service name in the form `DeletionFailureDetail$ServiceName` carries: the name of a
/// service that still uses the team.
fn service(name: &str) -> String {
    name.to_string()
}

fn cases() -> Vec<Case> {
    // Recorded in an order that is NOT sorted, so a report that sorts or re-groups the
    // record fails the row rather than passing by accident.
    let several = vec![service("s3"), service("backup"), service("ec2")];
    let maximum: Vec<String> = (0..MAX_DELETION_FAILURE_DETAILS)
        .map(|n| service(&format!("service-{n:03}")))
        .collect();
    vec![
        Case {
            case: "no deletion was ever asked for",
            team: "failure-details-none",
            arrangement: Arrangement::NoFailure,
            expected: None,
        },
        Case {
            case: "one service prevented the removal",
            team: "failure-details-one",
            arrangement: Arrangement::FailedValidation(vec![service("backup")]),
            expected: Some(vec![service("backup")]),
        },
        Case {
            case: "several services, in the order they were recorded",
            team: "failure-details-several",
            arrangement: Arrangement::FailedValidation(several.clone()),
            expected: Some(several),
        },
        Case {
            case: "the modelled maximum number of details",
            team: "failure-details-maximum",
            arrangement: Arrangement::FailedValidation(maximum.clone()),
            expected: Some(maximum),
        },
        Case {
            case: "services on the record, under another deletion failure's status code",
            team: "failure-details-other-code",
            arrangement: Arrangement::FailedApproval(vec![service("backup")]),
            expected: None,
        },
    ]
}

/// The `ServiceName` of each reported detail, in the order the read lists them, or `None`
/// where the read reports no details at all.
fn reported_services(read: &Value) -> Option<Vec<String>> {
    let details = read.get("DeletionFailureDetails")?;
    if details.is_null() {
        return None;
    }
    Some(
        details
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|detail| text(detail, "ServiceName"))
            .collect(),
    )
}

/// Arrange one row on the stored team, through the state the handlers share.
fn arrange(harness: &Harness, team_arn: &str, arrangement: &Arrangement) {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let mut guard = store.lock();
    let team = guard.team_mut(team_arn).expect("a stored team to arrange");
    match arrangement {
        Arrangement::NoFailure => {}
        Arrangement::FailedValidation(services) => {
            team.record_deletion_validation_failure(services.clone());
        }
        Arrangement::FailedApproval(services) => {
            team.record_deletion_validation_failure(services.clone());
            // The same record, reporting the status code a deletion the approvers never
            // approved carries: the services are still on it, and the member they are
            // reported under is not this one.
            team.status_code = Some(state::TeamStatusCode::DeleteFailedApproval);
        }
    }
}

#[tokio::test]
async fn a_read_reports_the_services_that_prevented_a_removal_only_under_its_status_code() {
    let harness = Harness::new();
    let cases = cases();

    // Every team is created first and then waited for, so the rows share one clock-owed
    // activation rather than queuing one each.
    let mut arns = Vec::new();
    for case in &cases {
        let (status, created) =
            create_described_team(&harness, case.team, 1, 1, "deletion failure details").await;
        assert_eq!(
            status, 200,
            "case {:?}: create returned {status} with {created:?}",
            case.case
        );
        arns.push(text(&created, "Arn"));
    }

    for (case, arn) in cases.iter().zip(&arns) {
        wait_until_team_is_active(&harness, arn).await;
        arrange(&harness, arn, &case.arrangement);

        let (status, read) = harness.get(arn).await;
        assert_eq!(
            status, 200,
            "case {:?}: GetApprovalTeam returned {status} with {read:?}",
            case.case
        );
        assert_eq!(
            reported_services(&read),
            case.expected,
            "case {:?}: wrong DeletionFailureDetails in {read:?}",
            case.case
        );
        // The status code the member is reported under is the record's own, so a row that
        // reports details reports that code with them.
        let code = read.get("StatusCode").and_then(Value::as_str);
        assert_eq!(
            code == Some("DELETE_FAILED_VALIDATION"),
            case.expected.is_some(),
            "case {:?}: the details and the status code they belong to disagree in {read:?}",
            case.case
        );
    }
}
