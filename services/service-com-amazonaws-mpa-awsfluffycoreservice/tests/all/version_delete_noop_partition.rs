// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH `(Arn, VersionId)` pairs `DeleteInactiveApprovalTeamVersion`
//! answers as the idempotent success that changes nothing.
//!
//! The rule under test: the no-op answer belongs to a pair naming a version this store does
//! not hold, and a team holds TWO version ids — the one it is running on and the one it was
//! asked to approve — so a `VersionId` other than the team's current one is not thereby
//! absent. A pair naming either held version is answered from the status of the version
//! NAMED: a removal the reads then report, or `ConflictException` (409) while that version
//! is one the team is still moving to. Only a pair naming neither leaves a later read
//! byte-for-byte as it was, however many times it is asked.
//!
//! The table spans the class the rule generalises over: which position the `VersionId`
//! occupies (the live version, the version the approvers were asked to approve, and three
//! forms of id neither position carries — numeric, non-numeric, and one at `VersionId`'s
//! modelled `length(max: 1000)` bound), crossed with what the requested version is doing
//! (the approvers are still answering the change; the session that decided it was
//! cancelled, so the team will never move to that version). What each row asserts is
//! derived from whether the store HOLDS the id asked for, not from the row's own label, so
//! a held version answered as "already absent" fails whichever position it is in.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the `DELETE /approval-teams/{Arn}/{VersionId}`
//! route, both URI labels, the error envelope and the HTTP status are exercised.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{error_code, text, Harness};
use crate::inactive_team_version_deletion::{
    create_body, delete_version, move_invitation_responses, MAX_VERSION_ID,
};
use crate::pending_team_update::postpone_approval;
use crate::session_cancellation::cancel_session;

/// How many times a no-op is repeated: an idempotent success that changes nothing must
/// answer the same every time, not only the first.
const ATTEMPTS: usize = 3;

/// Which version the request names, and therefore whether this store holds it.
#[derive(Clone, Debug)]
enum Asked {
    /// The version the team is running on.
    Live,
    /// The version the team was asked to approve: a `VersionId` other than the team's
    /// current one that the store nonetheless holds.
    Requested,
    /// An id of the caller's own choosing that neither position carries.
    Unheld(String),
}

impl Asked {
    /// Whether the store holds the version this names.
    fn held(&self) -> bool {
        !matches!(self, Self::Unheld(_))
    }
}

/// What the version the team was asked to approve is doing when the delete is issued.
#[derive(Clone, Copy, Debug)]
enum Stage {
    /// The approvers are still answering the change, so the team is still moving to that
    /// version.
    Answering,
    /// The session that decided the change was cancelled, so it is a version the team will
    /// never move to.
    Abandoned,
}

/// One row: what the team holds, which of its ids is asked for, and the status this
/// service must answer.
struct Case {
    case: &'static str,
    stage: Stage,
    asked: Asked,
    expected_status: u16,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a version id no team carries, while the approvers are answering",
            stage: Stage::Answering,
            asked: Asked::Unheld("4294967296".to_string()),
            expected_status: 200,
        },
        Case {
            case: "a non-numeric version id, while the approvers are answering",
            stage: Stage::Answering,
            asked: Asked::Unheld("DRAFT".to_string()),
            expected_status: 200,
        },
        Case {
            case: "a version id at VersionId's modelled length bound",
            stage: Stage::Answering,
            asked: Asked::Unheld("9".repeat(MAX_VERSION_ID)),
            expected_status: 200,
        },
        Case {
            case: "a version id no team carries, once the change is abandoned",
            stage: Stage::Abandoned,
            asked: Asked::Unheld("4294967296".to_string()),
            expected_status: 200,
        },
        Case {
            case: "the version the team was asked to approve, while the approvers answer",
            stage: Stage::Answering,
            asked: Asked::Requested,
            expected_status: 409,
        },
        Case {
            case: "the version the team was asked to approve, once it will never go live",
            stage: Stage::Abandoned,
            asked: Asked::Requested,
            expected_status: 200,
        },
        Case {
            case: "the version the team is running on, while the approvers are answering",
            stage: Stage::Answering,
            asked: Asked::Live,
            expected_status: 409,
        },
        Case {
            case: "the version the team is running on, once the change is abandoned",
            stage: Stage::Abandoned,
            asked: Asked::Live,
            expected_status: 409,
        },
    ]
}

/// A stored team holding both of its versions, arranged for one row.
struct Arranged {
    arn: String,
    live_version: String,
    requested_version: String,
}

impl Arranged {
    fn version(&self, asked: &Asked) -> String {
        match asked {
            Asked::Live => self.live_version.clone(),
            Asked::Requested => self.requested_version.clone(),
            Asked::Unheld(id) => id.clone(),
        }
    }
}

/// `GetApprovalTeam`, the read a no-op must leave exactly as it was.
async fn read(harness: &Harness, arn: &str, label: &str) -> Value {
    let (status, team) = harness.get(arn).await;
    assert_eq!(status, 200, "case {label:?}: get returned {status} with {team:?}");
    team
}

/// An ACTIVE team carrying a change its approvers were asked to approve, so the store
/// holds two version ids for it. Only DUE INSTANTS are moved; every transition stays the
/// service's own, exactly as `inactive_team_version_deletion.rs` arranges its rows.
async fn arrange(harness: &Harness, label: &str, stage: Stage) -> Arranged {
    let (status, created) = harness.create(&create_body("version-partition")).await;
    assert_eq!(status, 200, "case {label:?}: create returned {status} with {created:?}");
    let arn = text(&created, "Arn");

    move_invitation_responses(harness, &arn, Duration::from_secs(1), false);
    let team = read(harness, &arn, label).await;
    assert_eq!(
        text(&team, "Status"),
        state::TeamStatus::Active.as_wire(),
        "case {label:?}: the team did not activate: {team:?}"
    );
    let live_version = text(&team, "VersionId");

    let (status, updated) = harness
        .update(&arn, &json!({ "Description": "a change" }))
        .await;
    assert_eq!(status, 200, "case {label:?}: update returned {status} with {updated:?}");
    let requested_version = text(&updated, "VersionId");
    assert_ne!(
        requested_version, live_version,
        "case {label:?}: the change recorded no second version id: {updated:?}"
    );
    // The approvers must not answer while the row runs, so the version stays the one the
    // team is moving to until the row decides otherwise.
    postpone_approval(harness, &arn);

    let team = read(harness, &arn, label).await;
    let session_arn = text(&team, "UpdateSessionArn");
    assert!(
        !session_arn.is_empty(),
        "case {label:?}: the change reports no session: {team:?}"
    );
    assert_eq!(
        text(&team["PendingUpdate"], "VersionId"),
        requested_version,
        "case {label:?}: the read does not report the requested version: {team:?}"
    );

    if matches!(stage, Stage::Abandoned) {
        let (status, cancelled) = cancel_session(harness, &session_arn).await;
        assert_eq!(
            status, 200,
            "case {label:?}: cancel session returned {status} with {cancelled:?}"
        );
        let team = read(harness, &arn, label).await;
        assert_eq!(
            text(&team["PendingUpdate"], "Status"),
            state::TeamStatus::Inactive.as_wire(),
            "case {label:?}: the abandoned version is still one the team moves to: {team:?}"
        );
    }

    Arranged {
        arn,
        live_version,
        requested_version,
    }
}

/// The rule, over the whole table.
#[tokio::test]
async fn only_a_version_this_store_does_not_hold_is_the_idempotent_no_op() {
    for case in cases() {
        let label = case.case;
        let harness = Harness::new();
        let arranged = arrange(&harness, label, case.stage).await;
        let asked_for = arranged.version(&case.asked);

        let before = read(&harness, &arranged.arn, label).await;
        let (status, body) = delete_version(&harness, &arranged.arn, &asked_for).await;
        assert_eq!(
            status, case.expected_status,
            "case {label:?}: expected HTTP {}, got {status} with {body:?}",
            case.expected_status
        );
        if status != 200 {
            assert_eq!(
                error_code(&body),
                "ConflictException",
                "case {label:?}: expected error code ConflictException, got {body:?}"
            );
        }
        let after = read(&harness, &arranged.arn, label).await;

        if !case.asked.held() {
            // The version named is not one this store holds, so the call is the no-op: a
            // success, every time it is asked, and the read is exactly as it was.
            for attempt in 2..=ATTEMPTS {
                let (status, body) = delete_version(&harness, &arranged.arn, &asked_for).await;
                assert_eq!(
                    status, 200,
                    "case {label:?}: attempt {attempt} expected HTTP 200, got {status} with \
                     {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "",
                    "case {label:?}: attempt {attempt} answered an error envelope: {body:?}"
                );
            }
            let repeated = read(&harness, &arranged.arn, label).await;
            assert_eq!(
                after, before,
                "case {label:?}: a version this store does not hold changed what a later \
                 read sees, expected {before:?}"
            );
            assert_eq!(
                repeated, before,
                "case {label:?}: repeating the no-op changed what a later read sees, \
                 expected {before:?}"
            );
            // Both versions the store DOES hold are still held, under both of their ids.
            assert_eq!(
                text(&after, "VersionId"),
                arranged.live_version,
                "case {label:?}: the team's live version moved: {after:?}"
            );
            assert_eq!(
                text(&after["PendingUpdate"], "VersionId"),
                arranged.requested_version,
                "case {label:?}: the version the team was asked to approve is gone: \
                 {after:?}"
            );
            continue;
        }

        if status != 200 {
            // A refusal is a refusal: the version is still held, in the position it was in.
            assert_eq!(
                after, before,
                "case {label:?}: a refused delete changed what a later read sees, expected \
                 {before:?}"
            );
            continue;
        }

        // The store held the version named, so the accepted delete is NOT the no-op: the
        // removal is what a later read reports.
        assert_ne!(
            after, before,
            "case {label:?}: deleting a version this store holds changed nothing a later \
             read sees: {after:?}"
        );
        if matches!(case.asked, Asked::Requested) {
            assert!(
                after.get("PendingUpdate").is_none_or(Value::is_null),
                "case {label:?}: the deleted version is still reported: {after:?}"
            );
            assert!(
                after.get("UpdateSessionArn").is_none_or(Value::is_null),
                "case {label:?}: the deleted version's session is still reported: {after:?}"
            );
            // Deleting the version the team was asked to approve leaves the team running
            // on the version it already had.
            assert_eq!(
                text(&after, "VersionId"),
                arranged.live_version,
                "case {label:?}: the team's live version moved under the delete: {after:?}"
            );
            assert_eq!(
                text(&after, "Status"),
                state::TeamStatus::Active.as_wire(),
                "case {label:?}: the team left ACTIVE under the delete: {after:?}"
            );
        }
    }
}

/// The two halves side by side in ONE store: for the same team, at the same instant, an id
/// the store does not hold is the no-op while the version the team was asked to approve —
/// also a `VersionId` other than the team's current one — is answered from that version's
/// own status.
#[tokio::test]
async fn the_version_a_team_was_asked_to_approve_is_not_already_absent() {
    let harness = Harness::new();
    let label = "the two halves in one store";
    let arranged = arrange(&harness, label, Stage::Answering).await;

    // Asked for an id neither position carries: a success that changes nothing.
    let before = read(&harness, &arranged.arn, label).await;
    let (status, body) = delete_version(&harness, &arranged.arn, "4294967296").await;
    assert_eq!(status, 200, "the unheld id expected HTTP 200, got {status} with {body:?}");
    let after = read(&harness, &arranged.arn, label).await;
    assert_eq!(
        after, before,
        "the unheld id changed what a later read sees, expected {before:?}"
    );

    // Asked for the version the team is moving to, at the same instant: refused, because
    // the store holds it.
    let (status, refused) = delete_version(
        &harness,
        &arranged.arn,
        &arranged.requested_version,
    )
    .await;
    assert_eq!(
        status, 409,
        "the version the team is moving to expected HTTP 409, got {status} with {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ConflictException",
        "the version the team is moving to earned {refused:?}"
    );

    // And once the team will never move to it, the same pair removes it — which the read
    // reports, so it was never "already absent".
    let session_arn = text(&before, "UpdateSessionArn");
    let (status, cancelled) = cancel_session(&harness, &session_arn).await;
    assert_eq!(status, 200, "cancel session returned {status} with {cancelled:?}");
    let (status, body) = delete_version(
        &harness,
        &arranged.arn,
        &arranged.requested_version,
    )
    .await;
    assert_eq!(status, 200, "the abandoned version expected HTTP 200, got {status} with {body:?}");
    let after = read(&harness, &arranged.arn, label).await;
    assert!(
        after.get("PendingUpdate").is_none_or(Value::is_null),
        "the removed version is still reported: {after:?}"
    );
    assert_eq!(
        text(&after, "VersionId"),
        arranged.live_version,
        "the team's live version moved under the delete: {after:?}"
    );
}
