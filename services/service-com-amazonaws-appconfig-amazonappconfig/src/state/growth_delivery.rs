// SPDX-License-Identifier: CC0-1.0

//! WHEN the share of targets one growth step of a paced rollout reaches has actually received
//! the configuration.
//!
//! A growth step is the service deploying the configuration to a further share of the targets
//! over the interval that step occupies, and the share has received it once that interval has
//! ELAPSED: `GrowthFactor` is "the percentage of targets to receive a deployed configuration
//! during each interval"
//! (`smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthFactor")`),
//! and a `LINEAR` rollout "deploys the configuration to [the step's] percent of the hosts.
//! After those deployments are complete, the system deploys the configuration to the next
//! [share]"
//! (`smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthType")`) —
//! the hosts of a step receive the configuration over that step's interval, which is also what
//! the published strategies state in their own names: a rollout that grows by 20% EVERY 6
//! MINUTES has its first fifth in service six minutes in, not at the start of that interval.
//!
//! So step `index` is in force `index + 1` intervals after the deployment started, and the step
//! that reaches every target falls at the end of the declared window. A rollout that paces no
//! interval at all has every step in force at the instant it started, which is the whole
//! deployment the recorded service performs inside the `StartDeployment` call.

use std::time::Duration;

/// How long after the deployment started the share the growth step at `index` reaches has
/// received the configuration, for a rollout paced by `interval`.
///
/// `None` where no instant can represent it — a stored window nothing can add to the start
/// instant — which the caller reads as "already there" rather than panicking.
pub fn step_due_in(interval: Duration, index: usize) -> Option<Duration> {
    let intervals = u32::try_from(index)
        .unwrap_or(u32::MAX - 1)
        .saturating_add(1);
    interval.checked_mul(intervals)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a step's share is in force at the END of its own interval, so the span to it is
    /// the step's position plus one, counted in intervals.
    ///
    /// The rows span what the rule generalises over: the interval a rollout is paced by, from
    /// none at all to a quarter of an hour, and the step's position, from the first to the
    /// hundredth — the most steps a grid takes.
    #[test]
    fn a_step_is_in_force_once_its_own_interval_has_elapsed() {
        // (case, the rollout's growth interval, the step's position, when its share is in
        // force)
        let rows: [(&str, Duration, usize, Duration); 7] = [
            ("no interval at all", Duration::ZERO, 0, Duration::ZERO),
            ("no interval, a later step", Duration::ZERO, 9, Duration::ZERO),
            (
                "the first step of a sub-second interval",
                Duration::from_millis(600),
                0,
                Duration::from_millis(600),
            ),
            (
                "the hundredth step of a sub-second interval",
                Duration::from_millis(600),
                99,
                Duration::from_secs(60),
            ),
            (
                "the first step of a one-minute interval",
                Duration::from_secs(60),
                0,
                Duration::from_secs(60),
            ),
            (
                "the fifth step of a four-minute interval",
                Duration::from_secs(4 * 60),
                4,
                Duration::from_secs(20 * 60),
            ),
            (
                "the first step of a quarter-hour interval",
                Duration::from_secs(15 * 60),
                0,
                Duration::from_secs(15 * 60),
            ),
        ];
        for (case, interval, index, expected) in rows {
            let actual = step_due_in(interval, index);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: expected the share in force {expected:?} after the start, got \
                 {actual:?}"
            );
            assert!(
                actual.is_some_and(|span| span >= interval),
                "case {case:?}: a share is in force no earlier than the end of its own interval \
                 of {interval:?}, got {actual:?}"
            );
        }
    }

    /// A span nothing can represent answers `None` rather than panicking, so a stored window a
    /// caller chose cannot reach the arithmetic through this.
    #[test]
    fn a_span_nothing_can_represent_is_answered_rather_than_panicking() {
        assert_eq!(
            step_due_in(Duration::MAX, 1),
            None,
            "expected no instant for a span past what a Duration holds"
        );
    }
}
