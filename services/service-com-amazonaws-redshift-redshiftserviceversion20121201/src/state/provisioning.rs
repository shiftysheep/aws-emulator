// SPDX-License-Identifier: CC0-1.0

//! The SPAN a resource this service is still BRINGING UP takes, and who waits it
//! out: the client's own poll loop, never this process.
//!
//! A resource Amazon Redshift provisions is announced in a transient status by the
//! call that asks for it and becomes usable by itself; the only documented way a
//! client learns it is up is to read it back ("create, poll the reader, use").
//! This emulator compresses that bring-up into one span ([`PROVISIONING_SPAN`])
//! and records the instant it falls due on the record itself, so the transition is
//! owed to the CLOCK and to nothing else: every call that REPORTS on the record
//! materialises what the clock owes it by then
//! ([`ComAmazonawsRedshiftRedshiftserviceversion20121201State::settle`]) — the one
//! write a report may make, because it was due whether or not anybody called. A
//! read never brings a due instant forward: how often a resource is reported, and
//! by whom, changes nothing about when its transition falls due.
//!
//! Nothing SLEEPS for a due instant either. A reader that waited the remainder of a
//! bring-up out before answering would hold a request open for the length of the
//! wait and report the settled status to the first read a client takes; the client
//! polls instead, exactly as it does against Amazon Redshift, and both sides of
//! every transition are reported from the record as it stands: the transient status
//! until the recorded instant falls due, and the settled one from the first report
//! taken after it.
//!
//! WHICH side of a span a given call sees is therefore decided by the clock alone,
//! and the span this emulator chose is SHORT ([`PROVISIONING_SPAN`]) — shorter than
//! the round trip of the next call a client of the served emulator makes, so that
//! the documented sequence converges on the first poll a client takes rather than
//! after however much wall-clock time its session has left to spend. A caller that
//! has to observe the IN-FLIGHT side takes the clock over: `::service_common::clock::stop`
//! stands it still, so every due instant this service records stays in the future
//! and the transient status — with the state refusals Amazon Redshift raises from
//! it — is reported for as long as the holder wants, and `::service_common::clock::advance`
//! crosses the span when it chooses to. That is how this service's own suites
//! observe both sides without depending on how fast the host runs.

use super::*;

/// How long after the call that starts it a provisioning transition falls due:
/// a cluster or a snapshot reported `creating` becomes `available` this long
/// after the `CreateCluster` / `CreateClusterSnapshot` / `DeleteCluster` call
/// that minted it.
///
/// The span is the emulator's own choice — AWS documents no provisioning
/// duration, which takes minutes there — and the one this emulator compresses
/// every provisioning transition into. It is never zero: the record carries the
/// transient status the announcing call answers with, and a caller served inside
/// the span reads it, which is what keeps the state gates Amazon Redshift raises
/// from the in-flight states (`PauseCluster` against a cluster that is still
/// coming up, a second namespace call while a registration applies,
/// `ModifyClusterDbRevision` against a cluster a resize is rebuilding,
/// `DeleteIntegration` against an integration its warehouse has not finished
/// taking) reachable rather than dead code.
///
/// It is also SHORT — two milliseconds — because the only thing a client of the
/// served emulator can do to learn the resource is up is to read it back, and the
/// read it takes next has to find it up: a span longer than that round trip makes
/// convergence depend on how much wall-clock time the client's session has left
/// rather than on the calls it makes, and a client given none then reads the
/// transient status forever and cannot tell a resource that is still coming up
/// from one that will never come up. Two milliseconds is under the round trip of
/// a client's next request and above zero, so the sequence Amazon Redshift
/// documents — create, poll the reader, use the resource — converges on the first
/// poll while the transient side stays on the record the announcing call answers
/// from.
///
/// Every call that REPORTS on the record materialises what the clock owes it by
/// then ([`ComAmazonawsRedshiftRedshiftserviceversion20121201State::settle`]) —
/// the one write a report may make, because it was due whether or not anybody
/// called. No call brings a due instant forward.
///
/// Nothing in this service sleeps for the span. A caller that has to observe the
/// in-flight side takes the clock over instead: STOPPING it
/// (`::service_common::clock::stop`) leaves every due instant this service records
/// in the future, so the transient status and the state gates that go with it stay
/// reported for as long as it stands still, and one ADVANCE
/// (`::service_common::clock::advance`) by this span crosses it. That is how this
/// service's own suites observe both sides of a window without depending on how
/// fast the host runs.
pub const PROVISIONING_SPAN: Duration = Duration::from_millis(2);

/// How long after the call that asks for it an IN-PLACE configuration change
/// falls due: a cluster reported `modifying` because its IAM role set changed
/// becomes `available` again, and each association leaves `adding` / `removing`,
/// this long after the `ModifyClusterIamRoles` call that asked for it.
///
/// The same span as [`PROVISIONING_SPAN`], and for the same reason: Amazon
/// Redshift documents neither duration, and a client reconciling a cluster's
/// roles — attach one, read the association, see it `adding`, poll until it is
/// `in-sync`, repeat per role — converges through the reads it takes rather than
/// through the wall-clock time it has left, while the in-flight side stays
/// observable to a caller served inside the span and to any holder of the clock.
///
/// Named apart from [`PROVISIONING_SPAN`] because it is a different transition:
/// an in-place change to a resource that already exists. The due instant is
/// stored and nothing ever sleeps for it.
pub const IAM_ROLE_APPLY_SPAN: Duration = PROVISIONING_SPAN;
