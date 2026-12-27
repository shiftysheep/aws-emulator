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
//! write a report may make, because it was due whether or not anybody called.
//!
//! Nothing SLEEPS for a due instant. A reader that waited the remainder of a
//! bring-up out before answering would report the settled status to the first read a
//! client takes, and a window the next request out-waits is indistinguishable from
//! none at all: the transient status Amazon Redshift reports to that read
//! (`creating` for a cluster a `CreateCluster` has just announced) would never be on
//! the wire, and a client reconciling on it — one that polls until a cluster leaves
//! `creating`, or that expects the state refusals the in-flight status raises — would
//! read a different sequence from this emulator than from Amazon Redshift.
//!
//! So the client polls, exactly as it does against Amazon Redshift, and both sides of
//! every transition are reported from the record as it stands: the transient status
//! until the recorded instant falls due, and the settled one from the first report
//! taken after it. The span is short enough ([`PROVISIONING_SPAN`]) that such a poll
//! loop converges in a few rounds, and the clock it is measured against can be
//! STOPPED (`::service_common::clock::stop`) and ADVANCED
//! (`::service_common::clock::advance`), so a test crosses the window without waiting
//! for it at all.

use super::*;

/// How long after the call that starts it a provisioning transition falls due:
/// a cluster or a snapshot reported `creating` becomes `available` this long
/// after the `CreateCluster` / `CreateClusterSnapshot` / `DeleteCluster` call
/// that minted it.
///
/// The span is the emulator's own choice — AWS documents no provisioning
/// duration, which takes minutes there — and the one this emulator compresses
/// every provisioning transition into: long enough that a caller ACTING on the
/// resource straight after the announcing call is served from inside the window,
/// short enough that a client's poll loop converges in a few rounds. A window the
/// next request out-waits is indistinguishable from none at all — every read then
/// finds the work already done and every gate keyed on the in-flight state
/// passes — so this one outlasts the round trip of the calls a client makes
/// straight after the announcing one, whether they are made over the wire or
/// inside this process. That is what keeps the state gates Amazon Redshift raises
/// from the in-flight states (`PauseCluster` against a cluster that is still
/// coming up, a second namespace call while a registration applies,
/// `ModifyClusterDbRevision` against a cluster a resize is rebuilding,
/// `DeleteIntegration` against an integration its warehouse has not finished
/// taking) reachable rather than dead code, and a zero-ETL integration a delete
/// accepted readable in `deleting` while the delete drains.
///
/// Every call that REPORTS on the record materialises what the clock owes it by
/// then ([`ComAmazonawsRedshiftRedshiftserviceversion20121201State::settle`]) —
/// the one write a report may make, because it was due whether or not anybody
/// called.
///
/// It is never zero, and it is three seconds: short enough for a client's poll
/// loop, and far longer than the calls a client makes inside the window take.
///
/// BOTH sides of every transition are reported from the record as it stands, and
/// nothing in this service sleeps for the span: a client reads the transient status
/// until the stored instant falls due and the settled one afterwards, which is the
/// sequence Amazon Redshift's own reader answers. A test crosses the window without
/// waiting for it by STOPPING the clock the span is measured against
/// (`::service_common::clock::stop`) and ADVANCING it
/// (`::service_common::clock::advance`): a stopped clock stands where the announcing
/// call read it, so the transient status and the state gates that go with it stay
/// reported for as long as it stands still, and one advance by this span crosses it.
pub const PROVISIONING_SPAN: Duration = Duration::from_secs(3);

/// How long after the call that asks for it an IN-PLACE configuration change
/// falls due: a cluster reported `modifying` because its IAM role set changed
/// becomes `available` again, and each association leaves `adding` / `removing`,
/// this long after the `ModifyClusterIamRoles` call that asked for it.
///
/// The same span as [`PROVISIONING_SPAN`], and for the same reason: Amazon
/// Redshift documents neither duration, and both are long enough for a client
/// reconciling a cluster's roles — attach one, read the association, see it
/// `adding`, poll until it is `in-sync`, repeat per role — to observe the
/// in-flight side on the read it takes next, and short enough for that poll loop
/// to converge in a few rounds.
///
/// Named apart from [`PROVISIONING_SPAN`] because it is a different transition:
/// an in-place change to a resource that already exists. The due instant is
/// stored and nothing ever sleeps for it.
pub const IAM_ROLE_APPLY_SPAN: Duration = PROVISIONING_SPAN;
