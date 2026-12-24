// SPDX-License-Identifier: CC0-1.0

//! How a service reports a placement its scheduler CANNOT make: the event it writes, the run
//! status it carries and the failures it counts while the shortfall lasts.
//!
//! The scheduler keeps a service at the count it wants, and where the capacity to do that
//! does not exist it reports the shortfall in three places at once — the service's event
//! stream (`Service$events`, "The event stream for your service"), `Service$runStatus`, and
//! the failure counters of the deployment whose launches it is. The three are one verdict
//! with three spellings, so they are decided together here and cannot disagree:
//!
//! * the EVENT is the Amazon ECS service event message for a placement that found nowhere
//!   to run ([`super::unable_to_place_message`]), whose `reason` clause says WHICH capacity
//!   was missing;
//! * the RUN STATUS is the error code that classifies the same condition for a client that
//!   reads codes rather than sentences ([`PlacementShortfall::run_status`]), which is what a
//!   caller needs to tell "still converging" from "will never converge" without parsing
//!   text;
//! * the FAILURE COUNT is the launch attempt itself, counted against the rollout that asked
//!   for it ([`UnplaceableLaunches`]) — `Deployment$failedTasks` counts a task "if the
//!   service scheduler can't launch the task", which is exactly what such an attempt is.
//!
//! `Service$runStatus` is not in the Smithy model — it is one of the members the real
//! service returns beside the modelled ones — so its values are the ones recorded responses
//! carry: the `Error.`-prefixed code of the condition while the scheduler cannot place, and
//! the scheduler-progress value otherwise
//! ([`super::ComAmazonawsEcsAmazonec2containerservicev20141113State::service_run_status`]).

use super::*;

/// `Service$runStatus` of a service whose tasks are placed on capacity REGISTERED to its
/// cluster, of which the cluster holds none.
pub const RUN_STATUS_CLUSTER_EMPTY: &str = "Error.ClusterEmpty";

/// `Service$runStatus` of a service whose tasks are placed through a CAPACITY PROVIDER that
/// holds no capacity to place them on.
pub const RUN_STATUS_CAPACITY_PROVIDER_EMPTY: &str = "Error.CapacityProviderEmpty";

/// The `reason` clause of the placement-failure event when the capacity the placement needs
/// is a container instance of the service's own cluster, of which there is none.
///
/// The same sentence `RunTask` refuses that condition with
/// ([`super::NO_CONTAINER_INSTANCES_MESSAGE`]), because both describe the one condition.
pub const NO_CLUSTER_CAPACITY_REASON: &str = NO_CONTAINER_INSTANCES_MESSAGE;

/// The `reason` clause of the same event when the placement runs through a CAPACITY
/// PROVIDER that holds none.
///
/// A FIXED sentence, worded over the capacity provider the placement took rather than over
/// the cluster: the event names the service it is about, so the clause names no provider.
pub const NO_CAPACITY_PROVIDER_CAPACITY_REASON: &str =
    "No Container Instances were found in your capacity provider.";

/// A placement the scheduler cannot make, as the service REPORTS it: the sentence its event
/// stream carries and the code `Service$runStatus` classifies it with.
///
/// One value for both spellings, so a service whose events say the cluster is empty cannot
/// report a run status about a capacity provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacementShortfall {
    /// The `reason` clause of the event ([`super::unable_to_place_message`]).
    pub reason: &'static str,
    /// The `Service$runStatus` code for the same condition.
    pub run_status: &'static str,
}

impl PlacementShortfall {
    /// The shortfall of a cluster that holds no container instance to place the service's
    /// tasks on.
    pub const CLUSTER_EMPTY: Self = Self {
        reason: NO_CLUSTER_CAPACITY_REASON,
        run_status: RUN_STATUS_CLUSTER_EMPTY,
    };

    /// The shortfall of a capacity provider that holds no capacity to place them on.
    pub const CAPACITY_PROVIDER_EMPTY: Self = Self {
        reason: NO_CAPACITY_PROVIDER_CAPACITY_REASON,
        run_status: RUN_STATUS_CAPACITY_PROVIDER_EMPTY,
    };
}

/// What the scheduler has COUNTED against a rollout for the launches of it that it could not
/// place: how many attempts in a row found no capacity, and when the latest of them was made.
///
/// `Deployment$failedTasks` is "the number of consecutively failed tasks in the deployment. A
/// task is considered a failure if the service scheduler can't launch the task", so an attempt
/// the scheduler could not place is one of them. Such an attempt leaves NO task record to read
/// the count off — a placement with nowhere to go is not made at all
/// ([`super::ComAmazonawsEcsAmazonec2containerservicev20141113State::scale_service`]) — so the
/// attempts are counted on the service's own record and reported beside the tasks the rollout
/// placed and lost ([`super::LaunchFailures`]). A deployment whose placement cannot be
/// satisfied therefore keeps its requested count with nothing running and visibly accumulates
/// failures, instead of looking like an idle, healthy service.
///
/// The count is CONSECUTIVE and belongs to ONE deployment: it starts again at nothing for the
/// rollout that replaces this one ([`super::ServiceRecord::supersede_deployment`]) and is
/// cleared the moment the scheduler can place that service's tasks again, which is the reset
/// the same doc states ("Once a service deployment has one or more successfully running tasks,
/// the failed task count resets to zero").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnplaceableLaunches {
    /// How many attempts in a row the scheduler could not place.
    pub count: i32,
    /// When the LATEST of them was made — the instant everything those attempts then owe is
    /// dated by — and `None` before the first one.
    pub latest: Option<SystemTime>,
}

impl UnplaceableLaunches {
    /// Whether the scheduler owes this service another launch attempt as of `now`: the first
    /// one the instant the shortfall is there, and each further one once the span the
    /// scheduler holds the next launch of a service it cannot make launches for back by has
    /// passed ([`super::launch_retry_span`] — the ONE cadence this scheduler slows a service's
    /// launches down on, so an attempt it cannot place and a launch it loses are tried again
    /// at the same rate).
    #[must_use]
    pub fn attempt_due(&self, now: SystemTime) -> bool {
        self.next_attempt_due_at().is_none_or(|due| now >= due)
    }

    /// WHEN that attempt falls due, for a service the scheduler has already made one for —
    /// one of the instants the clock pump waits for, since the attempt is owed whether or not
    /// anybody calls again.
    #[must_use]
    pub fn next_attempt_due_at(&self) -> Option<SystemTime> {
        self.latest
            .map(|at| at + super::launch_retry_span(u32::try_from(self.count).unwrap_or(u32::MAX)))
    }

    /// Count the attempt the scheduler made at `at` and could not place.
    pub fn record_attempt(&mut self, at: SystemTime) {
        self.count = self.count.saturating_add(1);
        self.latest = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the first attempt is owed at once and each further one at the instant the
    /// scheduler's own retry ladder holds it back to, so the count follows the CLOCK rather
    /// than how often anything asks.
    #[test]
    fn each_further_attempt_is_owed_one_retry_span_after_the_last() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut attempts = UnplaceableLaunches::default();
        assert!(
            attempts.attempt_due(start) && attempts.next_attempt_due_at().is_none(),
            "case {:?}: the first attempt is owed at once, got {attempts:?}",
            "no attempt made yet"
        );
        // (the attempts counted so far, the span the next one is held back by)
        for counted in 1..=5 {
            attempts.record_attempt(start);
            let case = format!("{counted} attempt(s) counted");
            let span = launch_retry_span(counted);
            assert_eq!(
                attempts.count,
                i32::try_from(counted).unwrap_or(i32::MAX),
                "case {case:?}: expected the attempts counted, got {attempts:?}"
            );
            assert_eq!(
                attempts.next_attempt_due_at(),
                Some(start + span),
                "case {case:?}: expected the next attempt {span:?} after the last, got \
                 {attempts:?}"
            );
            assert!(
                !attempts.attempt_due(start) && !attempts.attempt_due(start + span - MOMENT),
                "case {case:?}: no attempt is owed before {span:?} has passed, got {attempts:?}"
            );
            assert!(
                attempts.attempt_due(start + span) && attempts.attempt_due(start + span + MOMENT),
                "case {case:?}: the attempt is owed once {span:?} has passed, got {attempts:?}"
            );
        }
    }

    /// The smallest step either side of a due instant the rows above check the bound on.
    const MOMENT: Duration = Duration::from_millis(1);

    /// RULE: a service the scheduler can place for again counts none of the attempts it could
    /// not make — the run of CONSECUTIVE failures has ended.
    #[test]
    fn a_fresh_record_counts_nothing() {
        let attempts = UnplaceableLaunches::default();
        assert_eq!(
            (attempts.count, attempts.latest),
            (0, None),
            "case {:?}: expected no attempt counted, got {attempts:?}",
            "the record a placement that was made leaves"
        );
    }
}
