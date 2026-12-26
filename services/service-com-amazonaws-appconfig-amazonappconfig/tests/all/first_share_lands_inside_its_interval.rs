// SPDX-License-Identifier: CC0-1.0

//! WHEN the share the FIRST interval of a paced rollout receives is in force: at the END of
//! that interval, so the span to it is the declared window divided across the growth grid and
//! grows with the window the strategy declares.
//!
//! RULE: `GrowthFactor` is "the percentage of targets to receive a deployed configuration
//! during each interval" and a `LINEAR` rollout "deploys the configuration to [that] percent
//! of the hosts. After those deployments are complete, the system deploys the configuration to
//! the next [share]. This continues until 100% of the targets have successfully received the
//! configuration"
//! (`smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthFactor")`,
//! `smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthType")`), so
//! the targets of a growth step have received the configuration once that step's own interval
//! has elapsed. The span to the first share is therefore ONE growth interval — the declared
//! window across the growth grid — and `PercentageComplete`, "the percentage of targets for
//! which the deployment is available"
//! (`smithy_query(query="doc",shape="Deployment",member="PercentageComplete")`), reports no
//! target reached for the whole of that first interval and the growth factor's own share from
//! its end.
//!
//! The rows span what the rule generalises over: both `GrowthType` values, growth factors from
//! the smallest the model's `Percentage` (`@range 1..100`) admits upwards, and declared windows
//! across `MinutesBetween0And24Hours` (`@range 0..1440`) from the shortest above zero to the
//! published maximum — so the intervals they pace range from under a second to a quarter of an
//! hour, and the share each row's first interval receives is the growth factor itself.
//!
//! What a running fleet is served at while a rollout is partial is held over the wire by
//! `crate::first_growth_share_reaches_its_targets`; what this suite holds is the INSTANT the
//! first share falls due, read off the records at instants it names, so nothing here waits a
//! declared window out and no part of the outcome is the host's speed.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_appconfig_amazonappconfig::state::{
    self, Deployment, DeploymentStrategy,
};

use crate::appconfig_workflow::new_deployment;

/// How far two percentages may differ and still be the same share: the share is a float.
const SHARE_SLACK: f32 = 0.01;

/// How far either side of an instant a row reads the record, so a share that falls AT that
/// instant is read once before it and once after it. Shorter than the shortest interval any
/// row here paces (0.6 s).
const EITHER_SIDE: Duration = Duration::from_millis(1);

/// One paced rollout: how its strategy grows, the window it declares, the share its first
/// interval receives, and how many steps its grid takes to reach every target.
///
/// The first share and the step count are the model's own formula for the growth type rather
/// than this emulator's: `LINEAR` adds the factor per step and `EXPONENTIAL` reaches `G*(2^N)`
/// at step `N`, so at the first step both are the growth factor itself.
struct Paced {
    case: &'static str,
    growth_type: &'static str,
    growth_factor: f32,
    window_in_minutes: i32,
    first_share: f32,
    steps: u32,
}

/// The rows: both growth types, growth factors from the smallest the model admits, and windows
/// from the shortest above zero to the published maximum.
const PACED: &[Paced] = &[
    Paced {
        case: "a fifth of the fleet per interval over five minutes",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 20.0,
        window_in_minutes: 5,
        first_share: 20.0,
        steps: 5,
    },
    Paced {
        case: "the smallest growth factor the model allows, over the longest window",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 1.0,
        window_in_minutes: 1_440,
        first_share: 1.0,
        steps: 100,
    },
    Paced {
        case: "an exponential canary over twenty minutes",
        growth_type: state::GROWTH_EXPONENTIAL,
        growth_factor: 10.0,
        window_in_minutes: 20,
        first_share: 10.0,
        steps: 5,
    },
    Paced {
        case: "a fifth of the fleet per interval over the shortest window the model allows",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 20.0,
        window_in_minutes: 1,
        first_share: 20.0,
        steps: 5,
    },
    Paced {
        case: "the smallest growth factor over the shortest window, in intervals under a \
               second",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 1.0,
        window_in_minutes: 1,
        first_share: 1.0,
        steps: 100,
    },
];

/// A strategy record as `CreateDeploymentStrategy` stores one, with a row's pacing.
fn strategy(row: &Paced) -> DeploymentStrategy {
    DeploymentStrategy {
        id: "inside1".to_string(),
        name: "inside".to_string(),
        description: None,
        deployment_duration_in_minutes: row.window_in_minutes,
        growth_type: row.growth_type.to_string(),
        growth_factor: row.growth_factor,
        final_bake_time_in_minutes: 0,
        replicate_to: state::REPLICATE_TO_NONE.to_string(),
        tags: HashMap::new(),
    }
}

/// RULE, against the state records: whatever window a strategy declares, the share its first
/// growth interval receives is in force once that interval has ELAPSED — the declared window
/// divided across the growth grid — and nothing is in force before it.
#[test]
fn the_first_share_lands_at_the_end_of_its_interval_whatever_window_is_declared() {
    let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);

    for row in PACED {
        let case = row.case;
        let paced_by = strategy(row);
        let at_start = Deployment::start(new_deployment(), &paced_by, started_at);
        assert_eq!(
            at_start.percentage_complete, 0.0,
            "case {case:?}: the instant the deployment was asked for has reached no target, \
             got {}",
            at_start.percentage_complete
        );

        // The span to the first share is ONE growth interval, which is the declared window
        // across the grid the growth type takes to reach every target.
        let interval = at_start.growth_interval();
        let expected = state::rollout_window(row.window_in_minutes) / row.steps;
        assert!(
            interval.abs_diff(expected) < EITHER_SIDE,
            "case {case:?}: a window of {} minute(s) across {} steps paces {expected:?} \
             intervals, got {interval:?}",
            row.window_in_minutes,
            row.steps
        );

        let mut before = Deployment::start(new_deployment(), &paced_by, started_at);
        before.materialize(started_at + interval - EITHER_SIDE);
        assert_eq!(
            before.percentage_complete, 0.0,
            "case {case:?}: before the first interval of {interval:?} has elapsed no share has \
             received the configuration yet, got {}",
            before.percentage_complete
        );

        let mut after = Deployment::start(new_deployment(), &paced_by, started_at);
        after.materialize(started_at + interval + EITHER_SIDE);
        assert!(
            (after.percentage_complete - row.first_share).abs() < SHARE_SLACK,
            "case {case:?}: one interval of {interval:?} into a window of {} minute(s) the \
             {}% its first interval receives is available, got {}",
            row.window_in_minutes,
            row.first_share,
            after.percentage_complete
        );
        assert_eq!(
            after.state,
            state::DEPLOYMENT_DEPLOYING,
            "case {case:?}: a rollout serving its first share is still under way, got {:?}",
            after.state
        );
    }
}
