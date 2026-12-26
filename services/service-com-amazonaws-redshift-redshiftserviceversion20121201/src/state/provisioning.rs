// SPDX-License-Identifier: CC0-1.0

//! WHO waits out the span a resource this service is still BRINGING UP takes:
//! the emulator, never the client.
//!
//! A resource Amazon Redshift provisions is announced in a transient status and
//! becomes usable by itself; the only documented way a client learns it is up is
//! to read it back ("create, poll the reader, use"). This emulator compresses
//! that bring-up into one span ([`PROVISIONING_SPAN`]) and records the instant it
//! falls due on the record itself, so the transition is owed to the clock and to
//! nothing else — but a client has only the calls it makes, not the wall-clock
//! time between them, so a reader that answered the transient status to every
//! read inside the span would strand a client whose session has no budget to wait
//! it out.
//!
//! So the READER waits instead: a reporting call that would report a resource of
//! this service as still coming up first waits out the remainder of THAT
//! resource's recorded bring-up instant ([`await_provisioned`]) and then reports,
//! which is the same answer the client's own poll loop would have reached one span
//! later. Nothing is written by the wait, and no due instant is moved: the
//! transition the reporting call then materialises
//! ([`ComAmazonawsRedshiftRedshiftserviceversion20121201State::settle`]) is one
//! the clock has genuinely reached by the time it is applied.
//!
//! Three things are deliberately left alone:
//!
//! * a call that WRITES never waits, so the state refusals Amazon Redshift raises
//!   from an in-flight resource (`PauseCluster` against a cluster that is still
//!   coming up, `DeleteIntegration` against an integration its warehouse has not
//!   finished taking) are reached by the very next call a client makes;
//! * an IN-PLACE change (a modify, a reboot, a resize, a suspension) and a
//!   REMOVAL are not a bring-up: the resource is readable throughout, and a client
//!   reads the transient status the call that asked for it announced — so those
//!   reads are answered at once, from the record as it stands;
//! * a STOPPED clock (`::service_common::clock::stop`) holds every window open
//!   deliberately, and on it a due instant never arrives by itself: a reader asked
//!   to wait for one would wait for nothing, so it reports the transient status
//!   straight away and only an advance across the span settles it.
//!
//! What this COSTS, stated plainly: on a free-running clock a reader of a resource
//! still being brought up no longer reports the transient status at all — Amazon
//! Redshift reports `creating` to such a read for as long as the bring-up takes,
//! and this emulator reports the status the resource comes up in instead, having
//! waited the remainder of its own compressed span out. That is a deliberate
//! divergence, not the service's own answer: a client of a served emulator has the
//! calls it makes to spend and not the wall-clock time between them, and a
//! transient status no client's session is long enough to see past is worth less
//! than a sequence that converges. Both sides of the window stay observable
//! through the clock seam, and the state gates keyed on the in-flight resource stay
//! reachable to every WRITE a client makes inside it.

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
/// A client cannot be asked to WAIT it out, though: the wait-then-use sequence
/// Amazon Redshift documents (create, read the resource back, use it) has to
/// converge on the reads a client takes, whatever wall-clock budget its session
/// has left, so the READER a client waits a bring-up out on answers from the
/// state the resource comes up in — it waits the remainder of the span out
/// itself and then reports ([`await_provisioned`]). The span is what the work
/// takes; who waits for it is the emulator.
///
/// BOTH sides of every transition stay observable without waiting for the span,
/// because the clock it is measured against can be STOPPED
/// (`::service_common::clock::stop`) and ADVANCED
/// (`::service_common::clock::advance`): a stopped clock stands where the
/// announcing call read it, which is before the due instant, so the transient
/// status and the state gates that go with it stay reported for as long as the
/// clock stands still — however long the host takes over the calls inside the
/// window — and one advance by this span crosses it. The due instant is stored,
/// and no call that WRITES ever waits for it.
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
/// an in-place change to a resource that already exists, which a client reads
/// the transient side of on the very next read — it is not a bring-up, so no
/// reader waits it out. The due instant is stored and nothing ever sleeps for
/// it.
pub const IAM_ROLE_APPLY_SPAN: Duration = PROVISIONING_SPAN;

/// WHICH resource a reporting call answers about, and therefore which bring-up it
/// waits out.
///
/// One variant per collection of this store whose records are announced in a
/// transient status by the call that CREATES them and reach their usable status
/// by themselves: everything a client has to wait for before it can go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provisioning {
    /// A cluster a `CreateCluster`, a `RestoreFromClusterSnapshot` or a
    /// `DeleteCluster` (its final snapshot's source) is bringing up, reported by
    /// `DescribeClusters`.
    Cluster,
    /// A snapshot a `CreateClusterSnapshot`, a `CopyClusterSnapshot` or a
    /// `DeleteCluster` is taking, reported by `DescribeClusterSnapshots`.
    Snapshot,
    /// A Redshift-managed VPC endpoint a `CreateEndpointAccess` is publishing,
    /// reported by `DescribeEndpointAccess`.
    EndpointAccess,
    /// A zero-ETL integration a `CreateIntegration` is establishing, reported by
    /// `DescribeIntegrations` and `DescribeInboundIntegrations`.
    Integration,
}

impl ComAmazonawsRedshiftRedshiftserviceversion20121201State {
    /// When the bring-up of the resource of `of` a report NAMES falls due, or — for a
    /// report that names none, and so reports every one of them — when the LAST of
    /// their bring-ups does; `None` once there is nothing left ahead of `now`.
    ///
    /// Read off the records themselves: the status each one reports, the name it is
    /// addressed by and the due instant the announcing call stored on it. A report
    /// that names one resource waits for THAT resource and for nothing else, so a
    /// read of a settled resource is never held up by a sibling still coming up; a
    /// report that names none answers about all of them, so it waits for the last of
    /// them. Either way it answers `None` the moment nothing of that kind is coming
    /// up, which is every read of a settled store.
    #[must_use]
    pub fn provisioning_due(
        &self,
        of: Provisioning,
        named: Option<&str>,
        now: Instant,
    ) -> Option<Instant> {
        /// The due instant of each record still coming up, narrowed to the one a
        /// report names: the LAST when it names none, since it reports them all.
        fn due_of(
            coming_up: impl Iterator<Item = (Option<String>, Instant)>,
            named: Option<&str>,
        ) -> Option<Instant> {
            coming_up
                .filter(|(name, _)| {
                    named.is_none_or(|wanted| name.as_deref() == Some(wanted))
                })
                .map(|(_, due)| due)
                .max()
        }
        let due = match of {
            Provisioning::Cluster => due_of(
                self.clusters
                    .iter()
                    .filter(|stored| {
                        stored.cluster.cluster_status.as_deref() == Some(STATUS_CREATING)
                    })
                    .map(|stored| {
                        (stored.cluster.cluster_identifier.clone(), stored.available_at)
                    }),
                named,
            ),
            Provisioning::Snapshot => due_of(
                self.snapshots
                    .iter()
                    .filter(|stored| stored.snapshot.status.as_deref() == Some(STATUS_CREATING))
                    .map(|stored| {
                        (stored.snapshot.snapshot_identifier.clone(), stored.available_at)
                    }),
                named,
            ),
            Provisioning::EndpointAccess => due_of(
                self.endpoint_accesses
                    .iter()
                    .filter(|stored| {
                        stored.endpoint.endpoint_status.as_deref()
                            == Some(ENDPOINT_STATUS_CREATING)
                    })
                    .map(|stored| (stored.endpoint.endpoint_name.clone(), stored.active_at)),
                named,
            ),
            Provisioning::Integration => due_of(
                self.integrations
                    .iter()
                    .filter(|stored| {
                        stored.integration.status.as_deref() == Some(INTEGRATION_STATUS_CREATING)
                    })
                    .map(|stored| (stored.integration.integration_arn.clone(), stored.active_at)),
                named,
            ),
        };
        due.filter(|due| *due > now)
    }
}

/// Wait until the bring-up `named` of kind `of` has fallen due, so the reporting
/// call that follows answers from the state that resource comes up in.
///
/// `named` is the resource the request addresses — the `ClusterIdentifier`,
/// `SnapshotIdentifier`, `EndpointName` or `IntegrationArn` it carries — and
/// `None` for a report that names none and so answers about every one of them.
///
/// The wait is for the instant the ANNOUNCING call recorded, taken from the
/// record under the store's lock and then released — nothing is held while
/// waiting and nothing is written here — and it is bounded by the span itself
/// ([`PROVISIONING_SPAN`]), which is the whole of what the bring-up takes. A
/// store with nothing of that kind coming up, and a clock that has been stopped,
/// return at once (see this module's own documentation).
pub async fn await_provisioned<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ComAmazonawsRedshiftRedshiftserviceversion20121201State>,
    of: Provisioning,
    named: Option<&str>,
) {
    if ::service_common::clock::is_stopped(engine) {
        return;
    }
    let now = ::service_common::clock::now(engine);
    let due = {
        let store = state.lock();
        store.provisioning_due(of, named, now)
    };
    let Some(due) = due else {
        return;
    };
    let remaining = due.saturating_duration_since(now).min(PROVISIONING_SPAN);
    if remaining.is_zero() {
        return;
    }
    ::tokio::time::sleep(remaining).await;
}
