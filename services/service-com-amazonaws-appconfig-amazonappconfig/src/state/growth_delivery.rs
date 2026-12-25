// SPDX-License-Identifier: CC0-1.0

//! WHEN inside its own interval the share of targets one growth step of a paced rollout
//! reaches has actually received the configuration.
//!
//! A growth step is the service deploying the configuration to a further share of the
//! targets, and that delivery happens INSIDE the interval the step occupies rather than at
//! the end of it: `GrowthFactor` is "the percentage of targets to receive a deployed
//! configuration during each interval"
//! (`smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthFactor")`),
//! and a `LINEAR` rollout "deploys the configuration to [the step's] percent of the hosts.
//! After those deployments are complete, the system deploys the configuration to the next
//! [share]"
//! (`smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthType")`)
//! — the hosts of a step receive the configuration first and the rest of the interval is
//! what separates that step from the next one. So a rollout that declares a window of
//! minutes has its FIRST share in service within moments of starting, not a whole interval
//! later, and a client watching a gradual rollout sees the mixed fleet the window exists to
//! give it rather than a fleet that is wholly on the previous configuration for the length
//! of one interval.
//!
//! The delivery itself is a transition the service owes, so it takes the span an owed
//! transition takes here ([`super::STAGE_DURATION`]): a caller reading the deployment
//! straight after starting it still sees a rollout that has reached nobody yet, which is
//! what `StartDeployment` answers.

use std::time::Duration;

use super::STAGE_DURATION;

/// How long after its interval begins the share a growth step reaches has received the
/// configuration, for a rollout paced by `interval`.
///
/// Never longer than the interval itself: the next step is due when that interval runs out,
/// so a step whose interval is shorter than an owed transition's span has delivered its
/// share by the end of it — which is also the whole rollout of a strategy that paces no
/// interval at all (a zero interval delivers at the instant the deployment started, the
/// deployment the recorded service performs inside the `StartDeployment` call).
pub fn delivery_span(interval: Duration) -> Duration {
    STAGE_DURATION.min(interval)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a step's share is delivered one owed transition into its interval, and never
    /// later than the interval's own end.
    #[test]
    fn a_step_delivers_its_share_inside_its_own_interval() {
        // (case, the rollout's growth interval, when its share has been delivered)
        let rows: [(&str, Duration, Duration); 5] = [
            ("no interval at all", Duration::ZERO, Duration::ZERO),
            (
                "an interval shorter than an owed transition",
                Duration::from_millis(600),
                Duration::from_millis(600),
            ),
            (
                "an interval exactly an owed transition long",
                STAGE_DURATION,
                STAGE_DURATION,
            ),
            (
                "a one-minute interval",
                Duration::from_secs(60),
                STAGE_DURATION,
            ),
            (
                "a quarter-hour interval",
                Duration::from_secs(15 * 60),
                STAGE_DURATION,
            ),
        ];
        for (case, interval, expected) in rows {
            let actual = delivery_span(interval);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the share delivered {expected:?} into the interval, \
                 got {actual:?}"
            );
            assert!(
                actual <= interval,
                "case {case:?}: a share is delivered inside its own interval of {interval:?}, \
                 got {actual:?}"
            );
        }
    }
}
