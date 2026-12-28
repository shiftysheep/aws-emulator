// SPDX-License-Identifier: CC0-1.0

//! Tests for the statuses the Firewall Manager administrator role holds while a
//! requested tear-down is in flight.
//!
//! The rule, asserted over a table of instants rather than one reading: a
//! tear-down the service records is a SEQUENCE of clock-due transitions, so the
//! role holds every non-terminal `AccountRoleStatus` the model carries for a
//! deletion in flight — `PENDING_DELETION`, then `DELETING` — in order, before
//! the terminal `DELETED`, and the status that holds at an instant is derived
//! from the ONE stored completion instant, never from which reader looked first.
//!
//! The class the rule ranges over is the INSTANT the reading is made at — every
//! leg of the tear-down and both of its boundaries, on either side and exactly on
//! them — crossed with where the stored completion instant sits, and with every
//! role the model's own `AccountRoleStatus` catalog carries for a record that no
//! tear-down is pending on.
//!
//! These assert the STORE rule the handlers answer from, beside the derivation
//! they are asserted against; what a client sees on the wire is the crate's
//! end-to-end suite `tests/all/admin_account_disassociation.rs`.

use super::*;

/// The account the association below names. The model constrains
/// `AWSAccountId` to `^[0-9]+$`, and which account it is decides nothing here.
const ACCOUNT: &str = "123456789012";

/// A base instant far enough from the epoch that a row can probe before it.
fn base() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(86_400)
}

/// How long the role stays `PENDING_DELETION`: the part of the tear-down that is
/// not its last leg, from the crate's own constants rather than a number written
/// out here.
fn pending_leg() -> Duration {
    DISASSOCIATION_SPAN
        .checked_sub(ROLE_DELETING_SPAN)
        .expect("the DELETING leg is part of the tear-down span")
}

/// The association as `DisassociateAdminAccount` records it at `started`:
/// `PENDING_DELETION` with the instant the tear-down completes.
fn tearing_down(started: SystemTime) -> AdminAccountRecord {
    AdminAccountRecord {
        account_id: ACCOUNT.to_string(),
        role_status: ROLE_STATUS_PENDING_DELETION.to_string(),
        associated_at: started - Duration::from_secs(3_600),
        removal_due: Some(started + DISASSOCIATION_SPAN),
    }
}

/// A store holding `record` as the organisation's default-administrator
/// association and nothing else.
fn store_with(record: AdminAccountRecord) -> ComAmazonawsFmsAwsfms20180101State {
    ComAmazonawsFmsAwsfms20180101State {
        admin_account: Some(record),
        ..Default::default()
    }
}

/// `status` as the model's own `AccountRoleStatus` catalog
/// ([`crate::ops::types::ACCOUNT_ROLE_STATUS_VALUES`]) spells it, so an
/// expectation below names a value the enum really carries.
fn modelled_role(status: &str) -> &'static str {
    crate::ops::types::ACCOUNT_ROLE_STATUS_VALUES
        .iter()
        .copied()
        .find(|value| *value == status)
        .unwrap_or_else(|| {
            panic!(
                "{status} must be a modelled AccountRoleStatus, catalog is {:?}",
                crate::ops::types::ACCOUNT_ROLE_STATUS_VALUES
            )
        })
}

/// The `OrganizationStatus` the enumeration reports for the DEFAULT
/// administrator at `now`, read off the store's own projection.
fn reported_organization_status(
    store: &ComAmazonawsFmsAwsfms20180101State,
    now: SystemTime,
) -> Option<String> {
    store
        .admin_account_summaries(now)
        .into_values()
        .find(|summary| summary.default_admin)
        .and_then(|summary| summary.status)
}

/// One row of the instant table: how far past the call that started the
/// tear-down the reading is made, and what the role is then.
struct Probe {
    name: &'static str,
    at: Duration,
    role_status: &'static str,
    still_an_administrator: bool,
    organization_status: &'static str,
}

/// Every leg of a tear-down and both of its boundaries, on either side and
/// exactly on them.
fn probes() -> Vec<Probe> {
    vec![
        Probe {
            name: "the instant the tear-down was requested",
            at: Duration::ZERO,
            role_status: ROLE_STATUS_PENDING_DELETION,
            still_an_administrator: true,
            organization_status: ORGANIZATION_STATUS_OFFBOARDING,
        },
        Probe {
            name: "a nanosecond into the tear-down",
            at: Duration::from_nanos(1),
            role_status: ROLE_STATUS_PENDING_DELETION,
            still_an_administrator: true,
            organization_status: ORGANIZATION_STATUS_OFFBOARDING,
        },
        Probe {
            name: "a nanosecond before the role starts being deleted",
            at: pending_leg() - Duration::from_nanos(1),
            role_status: ROLE_STATUS_PENDING_DELETION,
            still_an_administrator: true,
            organization_status: ORGANIZATION_STATUS_OFFBOARDING,
        },
        Probe {
            name: "exactly when the role starts being deleted",
            at: pending_leg(),
            role_status: ROLE_STATUS_DELETING,
            still_an_administrator: true,
            organization_status: ORGANIZATION_STATUS_OFFBOARDING,
        },
        Probe {
            name: "a nanosecond after the role starts being deleted",
            at: pending_leg() + Duration::from_nanos(1),
            role_status: ROLE_STATUS_DELETING,
            still_an_administrator: true,
            organization_status: ORGANIZATION_STATUS_OFFBOARDING,
        },
        Probe {
            name: "a nanosecond before the tear-down completes",
            at: DISASSOCIATION_SPAN - Duration::from_nanos(1),
            role_status: ROLE_STATUS_DELETING,
            still_an_administrator: true,
            organization_status: ORGANIZATION_STATUS_OFFBOARDING,
        },
        Probe {
            name: "exactly when the tear-down completes",
            at: DISASSOCIATION_SPAN,
            role_status: ROLE_STATUS_DELETED,
            still_an_administrator: false,
            organization_status: ORGANIZATION_STATUS_OFFBOARDING_COMPLETE,
        },
        Probe {
            name: "an hour after the tear-down completed",
            at: DISASSOCIATION_SPAN + Duration::from_secs(3_600),
            role_status: ROLE_STATUS_DELETED,
            still_an_administrator: false,
            organization_status: ORGANIZATION_STATUS_OFFBOARDING_COMPLETE,
        },
    ]
}

/// The role a tear-down carries at an instant is the one the clock owes it
/// there: both non-terminal statuses of a deletion in flight, in order, then the
/// terminal one — and the administrator predicate and the `OrganizationStatus`
/// the enumeration reports answer from that same reading.
#[test]
fn a_tear_down_holds_each_non_terminal_role_before_the_terminal_one() {
    let started = base();
    let record = tearing_down(started);
    let store = store_with(record.clone());
    for probe in probes() {
        let case = probe.name;
        let at = started + probe.at;
        let got = record.role_status_at(at);
        assert_eq!(
            got,
            modelled_role(probe.role_status),
            "case {case:?}: expected the role {:?} at {at:?}, got {got:?}",
            probe.role_status
        );
        let active = record.is_active_at(at);
        assert_eq!(
            active, probe.still_an_administrator,
            "case {case:?}: expected the association to be an administrator \
             {} there, got {active}",
            probe.still_an_administrator
        );
        let reported = reported_organization_status(&store, at);
        assert_eq!(
            reported.as_deref(),
            Some(probe.organization_status),
            "case {case:?}: expected the default administrator reported {:?}, got {reported:?}",
            probe.organization_status
        );
    }
}

/// Settling persists exactly the status the derivation answers, for every
/// instant of the tear-down alike: a reporting operation writes the step the
/// clock has already made due and nothing beyond it, a second settle at the same
/// instant changes nothing more, and only the completed tear-down stops owing a
/// completion instant.
#[test]
fn settling_persists_the_role_the_clock_owes_and_no_more() {
    let started = base();
    for probe in probes() {
        let case = probe.name;
        let at = started + probe.at;
        let mut store = store_with(tearing_down(started));
        store.settle_admin_account_at(at);
        let settled = store
            .admin_account
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the association must still be held"));
        assert_eq!(
            settled.role_status.as_str(),
            modelled_role(probe.role_status),
            "case {case:?}: settling must persist the role the clock owes, got {settled:?}"
        );
        assert_eq!(
            settled.removal_due.is_some(),
            probe.role_status != ROLE_STATUS_DELETED,
            "case {case:?}: only a completed tear-down owes no completion instant any more, \
             got {settled:?}"
        );

        store.settle_admin_account_at(at);
        let again = store
            .admin_account
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the association must still be held"));
        assert_eq!(
            (again.role_status.as_str(), again.removal_due),
            (settled.role_status.as_str(), settled.removal_due),
            "case {case:?}: settling twice at one instant must change nothing the first did not, \
             got {again:?}"
        );
    }
}

/// Walking the tear-down from the call to past its completion, the role never
/// goes backwards and visits each status of the sequence: a caller polling the
/// association sees `PENDING_DELETION`, then `DELETING`, then `DELETED`.
#[test]
fn polling_a_tear_down_walks_the_sequence_without_going_backwards() {
    let started = base();
    let mut store = store_with(tearing_down(started));
    // 64 evenly spaced readings over the whole tear-down and a little past it,
    // so no leg of the sequence can be stepped over.
    let readings = 64_u32;
    let step = (DISASSOCIATION_SPAN + DISASSOCIATION_SPAN / 8) / readings;
    let mut observed: Vec<String> = Vec::new();
    for reading in 0..=readings {
        let at = started + step * reading;
        store.settle_admin_account_at(at);
        let role = store
            .admin_account
            .as_ref()
            .map(|record| record.role_status.clone())
            .unwrap_or_else(|| panic!("reading {reading}: the association must still be held"));
        assert_eq!(
            role.as_str(),
            modelled_role(&role),
            "reading {reading}: the role reported must be a modelled AccountRoleStatus, \
             got {role:?}"
        );
        if observed.last().map(String::as_str) != Some(role.as_str()) {
            observed.push(role);
        }
    }
    let sequence: Vec<&str> = observed.iter().map(String::as_str).collect();
    assert_eq!(
        sequence,
        vec![
            modelled_role(ROLE_STATUS_PENDING_DELETION),
            modelled_role(ROLE_STATUS_DELETING),
            modelled_role(ROLE_STATUS_DELETED),
        ],
        "polling a tear-down must walk each status of the sequence once, in order, got {sequence:?}"
    );
}

/// Where the stored completion instant sits is what decides the sequence, not a
/// span written into a reader: a tear-down whose completion is further off than
/// its last leg is still only pending, and one nearer than that leg is already
/// being deleted.
#[test]
fn the_last_leg_of_a_tear_down_is_measured_from_its_completion_instant() {
    let now = base();
    // Each row: how far ahead of the reading the stored completion instant sits,
    // and the role that follows from it.
    let rows: &[(&str, Duration, &str)] = &[
        ("completing in an hour", Duration::from_secs(3_600), ROLE_STATUS_PENDING_DELETION),
        (
            "completing just after the last leg begins",
            ROLE_DELETING_SPAN + Duration::from_millis(1),
            ROLE_STATUS_PENDING_DELETION,
        ),
        ("completing in exactly the last leg", ROLE_DELETING_SPAN, ROLE_STATUS_DELETING),
        ("completing in a millisecond", Duration::from_millis(1), ROLE_STATUS_DELETING),
        ("completing in a nanosecond", Duration::from_nanos(1), ROLE_STATUS_DELETING),
    ];
    for (case, ahead, expected) in rows.iter().copied() {
        let record = AdminAccountRecord {
            removal_due: Some(now + ahead),
            ..tearing_down(now)
        };
        let got = record.role_status_at(now);
        assert_eq!(
            got,
            modelled_role(expected),
            "case {case:?}: a tear-down completing in {ahead:?} must be {expected:?}, got {got:?}"
        );
        assert!(
            record.is_active_at(now),
            "case {case:?}: a tear-down that has not completed still holds the slot, got {record:?}"
        );
    }
}

/// A record with no tear-down pending is reported exactly as it is stored, for
/// every role the model's catalog carries, and a role already `DELETED` is
/// terminal: no completion instant, wherever it sits, derives a non-terminal
/// status back onto it.
#[test]
fn no_derivation_invents_a_role_for_a_record_with_nothing_owed() {
    let now = base();
    for role_status in crate::ops::types::ACCOUNT_ROLE_STATUS_VALUES.iter().copied() {
        let record = AdminAccountRecord {
            role_status: role_status.to_string(),
            removal_due: None,
            ..tearing_down(now)
        };
        let got = record.role_status_at(now);
        assert_eq!(
            got, role_status,
            "case {role_status:?}: a record owing the clock nothing must be reported as stored, \
             got {got:?}"
        );

        if role_status != ROLE_STATUS_DELETED {
            continue;
        }
        for ahead in [
            Duration::from_nanos(1),
            ROLE_DELETING_SPAN,
            DISASSOCIATION_SPAN,
            Duration::from_secs(3_600),
        ] {
            let deleted = AdminAccountRecord {
                removal_due: Some(now + ahead),
                ..record.clone()
            };
            let got = deleted.role_status_at(now);
            assert_eq!(
                got,
                modelled_role(ROLE_STATUS_DELETED),
                "case {role_status:?} with a completion instant {ahead:?} ahead: a deleted role is \
                 terminal, got {got:?}"
            );
            assert!(
                !deleted.is_active_at(now),
                "case {role_status:?} with a completion instant {ahead:?} ahead: a deleted role \
                 holds the slot no longer, got {deleted:?}"
            );
        }
    }
}
