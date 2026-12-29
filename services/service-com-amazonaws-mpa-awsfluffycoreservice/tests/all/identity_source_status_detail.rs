// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the status DETAIL both identity-source reads report.
//!
//! The rule under test: an identity source's `StatusCode` is a recorded FAILURE reason and
//! its `StatusMessage` explains that failure — every token `IdentitySourceStatusCode`
//! declares is a failure (`ACCESS_DENIED`, `DELETION_FAILED`, `IDC_INSTANCE_NOT_FOUND`,
//! `IDC_INSTANCE_NOT_VALID`) — so a source this store recorded no failure on reports
//! neither member, whatever status it is in, and BOTH reads answer that detail from the one
//! decision on the stored record ([`state::IdentitySource::status_report`]), so
//! `GetIdentitySource` and `ListIdentitySources` cannot report different detail for one
//! source.
//!
//! The table spans the class the rule generalises over: the status the stored record is in
//! when it is read — `CREATING`, `ACTIVE` and `DELETING`, every status this service puts a
//! source in, each reached through the transition this service drives it with — and WHICH
//! read reports it. Every status a row names is checked against the model's own catalog
//! (`IdentitySourceStatus`: `smithy_query(query="shape",shape="IdentitySourceStatus")`), and
//! the rows together are asserted to cover every token of that catalog but one, so a status
//! this service starts reaching cannot escape the table.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the `GET /identity-sources/{IdentitySourceArn}`
//! and `POST /identity-sources/?List` routes, the URI label and the HTTP status are all
//! exercised.

use std::collections::BTreeSet;
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;
use service_com_amazonaws_mpa_awsfluffycoreservice::ops::types::shared_types as model;
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{text, Harness};
use crate::identity_source_deletion::{create_source, delete_source, stored};
use crate::identity_source_detail::get_source;
use crate::identity_source_in_use_by_pending_update::{CLOCK_DEADLINE, POLL_INTERVAL};

/// How far a due instant is pushed to hold a clock-owed transition open for the rest of a
/// row, so the row reads the status it arranged instead of racing the clock. Only the DUE
/// INSTANT is moved, the way the neighbouring identity-source suites move one; the
/// transitions themselves stay the service's own.
const HOLD: Duration = Duration::from_secs(3600);

/// The status a row reads its source in, and the transition that puts the record there.
#[derive(Clone, Copy, Debug)]
enum Arrangement {
    /// Read while the activation the clock owes is still owed.
    Creating,
    /// Read once that activation has come due.
    Active,
    /// Read once `DeleteIdentitySource` has been accepted and before the removal it
    /// scheduled comes due.
    Deleting,
}

impl Arrangement {
    /// The token `IdentitySourceStatus` declares for the status this row reads.
    fn status(self) -> &'static str {
        match self {
            Self::Creating => state::IdentitySourceStatus::Creating.as_wire(),
            Self::Active => state::IdentitySourceStatus::Active.as_wire(),
            Self::Deleting => state::IdentitySourceStatus::Deleting.as_wire(),
        }
    }
}

/// Every row of the table: one per status this service puts a stored source in.
const ARRANGEMENTS: [Arrangement; 3] = [
    Arrangement::Creating,
    Arrangement::Active,
    Arrangement::Deleting,
];

fn with_stored_source(harness: &Harness, arn: &str, edit: impl FnOnce(&mut state::IdentitySource)) {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let mut guard = store.lock();
    let source = guard
        .identity_source_mut(arn)
        .expect("a stored identity source to arrange");
    edit(source);
}

/// Put the source into the row's status, through the transition this service drives it
/// with, and hold it there for the rest of the row.
async fn arrange(harness: &Harness, label: &str, arn: &str, arrangement: Arrangement) {
    match arrangement {
        Arrangement::Creating => with_stored_source(harness, arn, |source| {
            source.activation_due = Some(SystemTime::now() + HOLD);
        }),
        Arrangement::Active => with_stored_source(harness, arn, |source| {
            source.activation_due = Some(SystemTime::now() - Duration::from_secs(1));
        }),
        Arrangement::Deleting => {
            let (status, body) = delete_source(harness, arn).await;
            assert_eq!(
                status, 200,
                "case {label:?}: the delete returned {status} with {body:?}"
            );
            with_stored_source(harness, arn, |source| {
                source.deletion_due = Some(SystemTime::now() + HOLD);
            });
        }
    }
}

/// The entry `ListIdentitySources` carries for `arn`, or `None` when the page omits it.
async fn listed_entry(harness: &Harness, arn: &str) -> Option<Value> {
    let (status, page) = harness.call("POST", "/identity-sources/?List", None).await;
    assert_eq!(status, 200, "ListIdentitySources returned {page:?}");
    page.get("IdentitySources")
        .and_then(Value::as_array)
        .and_then(|sources| {
            sources
                .iter()
                .find(|source| text(source, "IdentitySourceArn") == arn)
                .cloned()
        })
}

/// Look again until `GetIdentitySource` reports the source in `status`, and answer that
/// read.
///
/// The CONDITION is what this waits for, never a span of time: a clock-owed transition is
/// materialised by the next call, so how fast the host runs decides only how many times
/// this looks.
async fn wait_until_status(harness: &Harness, label: &str, arn: &str, status: &str) -> Value {
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let (code, read) = get_source(harness, arn).await;
        assert_eq!(
            code, 200,
            "case {label:?}: GetIdentitySource for {arn} returned {code} with {read:?}"
        );
        if text(&read, "Status") == status {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {label:?}: the identity source {arn} is still not {status}: {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One read's status detail: the status it reports, and that it reports no failure for a
/// source no failure was recorded on.
fn assert_no_failure_reported(label: &str, reader: &str, body: &Value, status: &str) {
    let reported = text(body, "Status");
    assert!(
        model::IDENTITY_SOURCE_STATUS_VALUES.contains(&reported.as_str()),
        "case {label:?}, {reader}: Status {reported:?} is not a token the model declares \
         ({:?})",
        model::IDENTITY_SOURCE_STATUS_VALUES
    );
    assert_eq!(
        reported, status,
        "case {label:?}, {reader}: expected Status {status:?}, got {body:?}"
    );
    assert!(
        body.get("StatusCode").is_none_or(Value::is_null),
        "case {label:?}, {reader}: every IdentitySourceStatusCode is a failure reason and \
         no failure was recorded on this source, so it reports none, got {body:?}"
    );
    assert!(
        body.get("StatusMessage").is_none_or(Value::is_null),
        "case {label:?}, {reader}: StatusMessage explains a recorded failure and none was \
         recorded on this source, so it reports none, got {body:?}"
    );
}

/// The rule over the whole table: in every status this service puts a source in, both reads
/// report that status and neither reports a failure code or message for it, and the two
/// reads of one source report the same detail.
#[tokio::test]
async fn neither_identity_source_read_reports_a_failure_for_a_source_without_one() {
    for (row, arrangement) in ARRANGEMENTS.into_iter().enumerate() {
        let label = format!("{arrangement:?}");
        let status = arrangement.status();
        // Creating an identity source is restricted to the organization's management
        // account, so the table runs as it; that gate is tested in `authorization_gate.rs`.
        let harness = Harness::new();
        let arn = create_source(&harness, row, 0).await;

        arrange(&harness, &label, &arn, arrangement).await;

        // The record really is in the row's status, so what the reads report below is the
        // detail of a source in it.
        let read = wait_until_status(&harness, &label, &arn, status).await;
        assert_eq!(
            stored(&harness, &arn).map(|(stored, _)| stored),
            Some(status),
            "case {label:?}: the stored record is not {status:?}"
        );

        let entry = listed_entry(&harness, &arn)
            .await
            .unwrap_or_else(|| panic!("case {label:?}: the listing omits {arn}"));

        assert_no_failure_reported(&label, "GetIdentitySource", &read, status);
        assert_no_failure_reported(&label, "ListIdentitySources", &entry, status);
        for member in ["Status", "StatusCode", "StatusMessage"] {
            assert_eq!(
                read.get(member),
                entry.get(member),
                "case {label:?}: the two reads disagree about {member}: {read:?} vs {entry:?}"
            );
        }
    }

    // Every status this service puts a source in is a row above. `ERROR` is the one token
    // of the model's catalog no row names, because no operation of this model reports the
    // association failure it stands for, so nothing stores a source in it.
    let covered: BTreeSet<&str> = ARRANGEMENTS
        .into_iter()
        .map(Arrangement::status)
        .collect();
    let uncovered: Vec<&str> = model::IDENTITY_SOURCE_STATUS_VALUES
        .iter()
        .copied()
        .filter(|token| !covered.contains(token))
        .collect();
    assert_eq!(
        uncovered,
        vec!["ERROR"],
        "the table must read a source in every status this service reaches, covered \
         {covered:?} of {:?}",
        model::IDENTITY_SOURCE_STATUS_VALUES
    );
}
