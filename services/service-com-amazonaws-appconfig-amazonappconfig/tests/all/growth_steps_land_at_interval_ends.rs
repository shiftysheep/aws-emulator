// SPDX-License-Identifier: CC0-1.0

//! Every growth step of a paced rollout has its share of targets in force for its OWN
//! interval, so the interval a strategy declares is the window a client watching the rollout
//! actually has.
//!
//! RULE: `DeploymentDurationInMinutes` is the "total amount of time for a deployment to last"
//! and `GrowthFactor` is "the percentage of targets to receive a deployed configuration
//! during each interval" (`smithy_query(query="shape",shape="DeploymentStrategy")`,
//! `smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthFactor")`),
//! so one growth interval is the declared window divided across the steps the growth type
//! takes to reach every target — `LINEAR` adding the factor per step and `EXPONENTIAL`
//! reaching `G*(2^N)` at step `N` — and the share of a step has received the configuration
//! DURING that step's own interval. Step `N` therefore begins `N` intervals after the
//! deployment started and its share is in force one delivery into that interval
//! (`state::growth_delivery`), still in force when the interval ends and until the next step
//! delivers: the first share within moments of the start, and the share that reaches every
//! target inside the last interval of the declared window. Nothing of the rollout is in force
//! before that first delivery.
//!
//! The rows span what the rule generalises over: both `GrowthType` values, growth factors
//! from the smallest the model's `Percentage` (`@range 1..100`) admits to the largest that
//! still GROWS across its window, declared windows across `MinutesBetween0And24Hours`
//! (`@range 0..1440`) from one minute to the published maximum, and grids from two steps to a
//! hundred of them — so an interval here is anything from under a second to a quarter of an
//! hour. A growth factor of 100 reaches every target in the step AppConfig begins with, so no
//! interval of a declared window paces it at all; that end of the range is pinned by
//! `crate::rollout_with_no_growth_to_pace`.
//!
//! Nothing waits: each row reads the deployment record at the instants its own schedule
//! names, so what this asserts is the strategy's schedule and no part of it is the host's
//! speed.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_appconfig_amazonappconfig::state::{
    self, Deployment, DeploymentStrategy,
};

use crate::appconfig_workflow::new_deployment;

/// How far two percentages may differ and still be the same share: the share is a float.
const SHARE_SLACK: f32 = 0.01;

/// How far either side of an instant this suite reads the record, so a step that falls due AT
/// that instant is read once before it and once after it. Far shorter than the shortest
/// interval any row declares (0.6 s), so the two reads stay inside the step's own interval.
const EITHER_SIDE: Duration = Duration::from_millis(1);

/// One paced rollout: how its strategy grows, the window it declares, the interval that
/// window divides into, and the cumulative shares its growth reaches.
///
/// The interval and the grid are stated here rather than read back from the code under test:
/// the grid is the model's own formula for the growth type, and the interval is the declared
/// window divided across it.
struct Paced {
    case: &'static str,
    growth_type: &'static str,
    growth_factor: f32,
    window_in_minutes: i32,
    /// One growth interval, in seconds — the window divided across `grid`.
    interval_in_seconds: u64,
    grid: &'static [f32],
}

/// The rows. The first two are the cadences AppConfig's own published catalogue names — a 10%
/// canary over twenty minutes grows every four minutes, and 20% over thirty minutes every six
/// — and the rest take the rule to both bounds of each member it reads.
const PACED: &[Paced] = &[
    Paced {
        case: "a ten-percent exponential canary over twenty minutes",
        growth_type: state::GROWTH_EXPONENTIAL,
        growth_factor: 10.0,
        window_in_minutes: 20,
        interval_in_seconds: 4 * 60,
        grid: &[10.0, 20.0, 40.0, 80.0, 100.0],
    },
    Paced {
        case: "a fifth of the fleet per interval over thirty minutes",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 20.0,
        window_in_minutes: 30,
        interval_in_seconds: 6 * 60,
        grid: &[20.0, 40.0, 60.0, 80.0, 100.0],
    },
    Paced {
        case: "half the fleet per interval over the shortest window the model allows",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 50.0,
        window_in_minutes: 1,
        interval_in_seconds: 30,
        grid: &[50.0, 100.0],
    },
    Paced {
        case: "the smallest growth factor the model allows, in a hundred steps over a minute",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 1.0,
        window_in_minutes: 1,
        // 60 s across 100 steps: 600 ms, the shortest interval any row here declares.
        interval_in_seconds: 0,
        grid: &[
            1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0,
            16.0, 17.0, 18.0, 19.0, 20.0, 21.0, 22.0, 23.0, 24.0, 25.0, 26.0, 27.0, 28.0, 29.0,
            30.0, 31.0, 32.0, 33.0, 34.0, 35.0, 36.0, 37.0, 38.0, 39.0, 40.0, 41.0, 42.0, 43.0,
            44.0, 45.0, 46.0, 47.0, 48.0, 49.0, 50.0, 51.0, 52.0, 53.0, 54.0, 55.0, 56.0, 57.0,
            58.0, 59.0, 60.0, 61.0, 62.0, 63.0, 64.0, 65.0, 66.0, 67.0, 68.0, 69.0, 70.0, 71.0,
            72.0, 73.0, 74.0, 75.0, 76.0, 77.0, 78.0, 79.0, 80.0, 81.0, 82.0, 83.0, 84.0, 85.0,
            86.0, 87.0, 88.0, 89.0, 90.0, 91.0, 92.0, 93.0, 94.0, 95.0, 96.0, 97.0, 98.0, 99.0,
            100.0,
        ],
    },
    Paced {
        case: "the largest growth factor that still grows across its window",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 99.0,
        window_in_minutes: 10,
        interval_in_seconds: 5 * 60,
        grid: &[99.0, 100.0],
    },
    Paced {
        case: "an exponential quarter over the longest window the model allows",
        growth_type: state::GROWTH_EXPONENTIAL,
        growth_factor: 25.0,
        window_in_minutes: 1440,
        interval_in_seconds: 1440 * 60 / 3,
        grid: &[25.0, 50.0, 100.0],
    },
];

impl Paced {
    /// A strategy record as `CreateDeploymentStrategy` stores one, with this row's pacing.
    fn strategy(&self) -> DeploymentStrategy {
        DeploymentStrategy {
            id: "step001".to_string(),
            name: "stepped".to_string(),
            description: None,
            deployment_duration_in_minutes: self.window_in_minutes,
            growth_type: self.growth_type.to_string(),
            growth_factor: self.growth_factor,
            final_bake_time_in_minutes: 0,
            replicate_to: state::REPLICATE_TO_NONE.to_string(),
            tags: HashMap::new(),
        }
    }

    /// One growth interval of this row: the window it declares divided across its grid, which
    /// for every row but the hundred-step one is also the whole seconds it states.
    fn interval(&self) -> Duration {
        let window = state::rollout_window(self.window_in_minutes);
        let steps = u32::try_from(self.grid.len()).expect("a grid length fits");
        let divided = window / steps;
        if self.interval_in_seconds > 0 {
            assert_eq!(
                divided,
                Duration::from_secs(self.interval_in_seconds),
                "case {:?}: a {} minute window across {} steps is {} seconds per interval",
                self.case,
                self.window_in_minutes,
                self.grid.len(),
                self.interval_in_seconds
            );
        }
        divided
    }
}

/// RULE: every growth step's share is in force for its own interval — delivered one owed
/// transition into it, still in force when that interval ends and until the next step
/// delivers — the first of them within moments of the start, and nothing at all before that
/// first delivery.
#[test]
fn every_growth_step_falls_due_at_the_end_of_its_interval() {
    let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);

    for row in PACED {
        let case = row.case;
        let paced_by = row.strategy();
        let interval = row.interval();
        let delivery = state::growth_delivery::delivery_span(interval);

        // Nothing is in force before the first step has delivered, the call that asked for
        // the deployment included.
        for inside in [Duration::ZERO, EITHER_SIDE, delivery - EITHER_SIDE] {
            let mut deployment = Deployment::start(new_deployment(), &paced_by, started_at);
            deployment.materialize(started_at + inside);
            assert_eq!(
                deployment.percentage_complete, 0.0,
                "case {case:?}: {inside:?} in, before the first delivery of {delivery:?}, no \
                 share has received the configuration yet, got {}",
                deployment.percentage_complete
            );
        }

        // Each step's share is there one delivery into its own interval, and not one instant
        // before — and it is still there when that interval ends.
        for (step, reached) in row.grid.iter().enumerate() {
            let elapsed = u32::try_from(step).expect("a step index fits");
            let due = interval * elapsed + delivery;
            let before = *row.grid.get(step.wrapping_sub(1)).unwrap_or(&0.0);

            let mut just_before = Deployment::start(new_deployment(), &paced_by, started_at);
            just_before.materialize(started_at + due - EITHER_SIDE);
            assert!(
                (just_before.percentage_complete - before).abs() < SHARE_SLACK,
                "case {case:?} step {step}: just before interval {step} delivers, the rollout \
                 has reached {before}% of its targets, got {}",
                just_before.percentage_complete
            );

            let mut just_after = Deployment::start(new_deployment(), &paced_by, started_at);
            just_after.materialize(started_at + due + EITHER_SIDE);
            assert!(
                (just_after.percentage_complete - reached).abs() < SHARE_SLACK,
                "case {case:?} step {step}: once interval {step} has delivered, the rollout \
                 has reached {reached}% of its targets, got {}",
                just_after.percentage_complete
            );

            // And the share stands for the rest of that interval: the next step delivers one
            // interval after this one did, so the interval's own end still reports it.
            let mut at_the_interval_end =
                Deployment::start(new_deployment(), &paced_by, started_at);
            at_the_interval_end.materialize(started_at + interval * (elapsed + 1));
            assert!(
                (at_the_interval_end.percentage_complete - reached).abs() < SHARE_SLACK,
                "case {case:?} step {step}: the share holds to the end of interval {step}, \
                 {reached}% of its targets, got {}",
                at_the_interval_end.percentage_complete
            );
        }

        // Which keeps the LAST interval inside the declared window: the rollout lasts exactly
        // the window its strategy declares.
        let window = state::rollout_window(row.window_in_minutes);
        let steps = u32::try_from(row.grid.len()).expect("a grid length fits");
        let rollout = Deployment::start(new_deployment(), &paced_by, started_at);
        assert!(
            rollout.rollout_duration().abs_diff(window) < EITHER_SIDE * steps,
            "case {case:?}: a rollout lasts the window its strategy declares, {window:?}, got \
             {:?}",
            rollout.rollout_duration()
        );
    }
}
