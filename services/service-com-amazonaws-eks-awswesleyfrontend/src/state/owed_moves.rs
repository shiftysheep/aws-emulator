// SPDX-License-Identifier: CC0-1.0

//! The asynchronous moves this service's clock owes its records: WHEN they fall due, and
//! what a caller reading inside the span one runs in is told.
//!
//! Every asynchronous move of this service is recorded the same way: the call that accepts
//! it writes the transient status onto the record together with the instant the clock owes
//! the next status at, and whichever later call finds that instant passed materialises the
//! move ([`ComAmazonawsEksAwswesleyfrontendState::materialize_due_transitions`]).
//!
//! THE RULE, for a reporting call as much as for a mutating one: a call is answered from
//! the store as it stands at the instant the request ARRIVES. It materialises the
//! transitions that are already due by then — a move the clock owed at that instant
//! whether or not anybody called — and nothing else: no call starts, skips, brings forward
//! or WAITS OUT a transition that is not yet due. So the transient status a record carries
//! from the accepting call until the clock owes the next one is reported to every caller
//! that reads inside that span (`CREATING`, `UPDATING`, `DELETING`, a certificate
//! authority's `ACTIVATING` signing status, its `IN_PROGRESS` trust distribution, an
//! insights refresh's `IN_PROGRESS`, an `Update`'s `InProgress`), and every state refusal
//! that goes with it — the second change refused while an update runs, the activation
//! refused before the trust distribution completes — stands for that whole span. Amazon
//! EKS publishes those statuses as the ones a client polls on ("During an update, the
//! cluster status moves to UPDATING... When the update is complete... the cluster status
//! moves to Active", `UpdateClusterConfig`; "you can track this through the CA's
//! distributionStatus", `CreateCertificateAuthority`), which a caller can only read if the
//! call it makes inside the span answers with them.

use super::*;

/// The window inside which every move this service's clock owes a record falls due: the
/// LONGEST span it owes any of them ([`CLUSTER_DELETION_DELAY`], which is also
/// [`NODEGROUP_DELETION_DELAY`] and [`FARGATE_PROFILE_DELETION_DELAY`]).
///
/// Nothing that is NOT one of this service's compressed transitions — a term, a validity
/// period, a window measured in days — falls inside it, so an instant further out than
/// this window is one no transition of this service is owed at.
pub const OWED_MOVE_SETTLEMENT_WINDOW: Duration = CLUSTER_DELETION_DELAY;

/// How long a move the clock owes a resource a client DRIVES A FLOW THROUGH
/// reports its transitional status before the next one is owed.
///
/// A client installs an add-on, reconfigures it, waits for the workload it runs and
/// removes it again — several accepted calls in ONE session, each followed by the reads
/// that observe what it started. The transitional status is what those reads are FOR, and
/// it is also what the state refusals of that span are judged against (the install
/// refused while the add-on of that name is still on its way off the cluster, the read
/// that still finds it there), so the span has to OUTLAST the calls a client makes next
/// instead of being outrun by them. A span of a millisecond is read past by every later
/// call of the flow, which leaves the resource indistinguishable from one whose move had
/// already happened when the accepting call answered — no caller can see the status that
/// call reported, and no refusal that status carries is ever served.
///
/// It is bounded from the OTHER side as well, and by the same client: a flow of several
/// such moves is driven by a client that POLLS for each terminal status, and a client
/// polls on an interval of its own — one sized for the service it is talking to, which
/// takes minutes over these moves. Every span that outlasts the gap between the accepting
/// call and that client's next probe therefore costs the flow a WHOLE poll interval, not
/// the span itself, and a flow of three such moves costs three of them; a span the probe
/// after the accepting call already finds settled costs none. So the span is the one this
/// service owes the other moves a client waits on — a cluster's activation, a node
/// group's, a cluster update's ([`CLUSTER_ACTIVATION_DELAY`], [`UPDATE_COMPLETION_DELAY`])
/// — rather than the longer one it owes a teardown ([`CLUSTER_DELETION_DELAY`]): an
/// add-on's install, change and removal are no slower to settle than the cluster and node
/// group they run on, so install, reconfigure and remove reach their verdicts inside one
/// session rather than one poll interval each.
///
/// * The call that starts the move answers with the transitional status (`CREATING`,
///   `UPDATING`, `DELETING`), which is where a client reads it.
/// * The due instant is stored on the record and materialised when the clock reaches it,
///   so two callers read the same status and nothing sleeps for it.
/// * A suite that has to observe the window DRIVES the clock to hold that instant past
///   [`OWED_MOVE_SETTLEMENT_WINDOW`] rather than racing the span.
///
/// A CLUSTER's own activation is owed in that same span for the same two reasons, which
/// is why this names it rather than restating a number: a caller reading straight after
/// the create lands inside it, so the state errors of a cluster that is not running yet
/// stay observable, and the probe after it finds the cluster running.
pub const DRIVEN_MOVE_SETTLEMENT_DELAY: Duration = CLUSTER_ACTIVATION_DELAY;

/// How long the asynchronous update of an ADD-ON reports `InProgress`, and the add-on it
/// changes `UPDATING`, before the clock owes the change ([`AddonRecord::apply_update`]).
///
/// An add-on update is a step of the same client-driven flow its install is, so it
/// settles in [`DRIVEN_MOVE_SETTLEMENT_DELAY`], which is the span a CLUSTER's own updates
/// take as well ([`UPDATE_COMPLETION_DELAY`]) and for the same reasons.
pub const ADDON_UPDATE_COMPLETION_DELAY: Duration = DRIVEN_MOVE_SETTLEMENT_DELAY;
