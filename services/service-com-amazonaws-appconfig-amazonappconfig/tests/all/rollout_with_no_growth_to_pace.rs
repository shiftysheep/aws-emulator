// SPDX-License-Identifier: CC0-1.0

//! A rollout that reaches every target in the step AppConfig BEGINS with has no growth for
//! a declared window to pace, so it is not held for that window — it reaches its one owed
//! transition and the deployment goes on to the stage that follows.
//!
//! RULE: `GrowthFactor` is "the percentage of targets to receive a deployed configuration
//! during each interval" and AppConfig "deploys the configuration to [that] percent of the
//! hosts. After those deployments are complete, the system deploys the configuration to the
//! next [share]. This continues until 100% of the targets have successfully received the
//! configuration"
//! (`smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthType")`),
//! so the declared `DeploymentDurationInMinutes` paces the growth a rollout GROWS THROUGH
//! and the rollout is over once the configuration has reached every target. A growth factor
//! that reaches them all in its first step — the factor AppConfig's own published
//! `AppConfig.AllAtOnce` strategy asks for — leaves no further share for the window to grow
//! to: such a rollout is the single transition AppConfig owes after the call that asked for
//! the deployment, whatever window the strategy declared, and the bake and the completion
//! that follow it are measured from there. A factor that still grows keeps the window: each
//! of its shares is in force for one interval of the declared minutes.
//!
//! The rows span what the rule generalises over: both `GrowthType` values, declared windows
//! across `MinutesBetween0And24Hours` (`@range 0..1440`) — the shortest above zero, a value
//! between the bounds, the published maximum and the zero that declares no window at all —
//! declared bake times either side of zero, and growth factors on both sides of the rule:
//! ones that reach every target in one step and ones that grow through the window.
//!
//! The wire test is the client the report came from: a deployment started in an environment
//! that carries an extension association, under a strategy that declares a one-minute window
//! and a growth factor that reaches every target at once, LEAVES `DEPLOYING` on its own and
//! its lifecycle notifications are delivered. Nothing here waits a declared window out: the
//! record rows read the deployment at instants this file names, and the wire test polls for
//! the CONDITION — a terminal state — rather than for a span.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use service_com_amazonaws_appconfig_amazonappconfig::state::{
    self, Deployment, DeploymentStrategy,
};

use crate::appconfig_workflow::{
    create_application, create_environment, create_profile, new_deployment,
};
use crate::deployment_event_notifications_to_sqs::{discover_sqs_extension, QUEUE_PARAMETER};
use crate::extension_action_points::{
    associate, create_version, drain, emulator, get_deployment, given_growing_strategy,
    given_queue, start_deployment,
};
use crate::resource_tags::arn;

/// How far two spans or percentages may differ and still be the same one: a window divided
/// across its steps is truncated to whole nanoseconds, and the shares are floats.
const SLACK: Duration = Duration::from_millis(1);
/// See [`SLACK`].
const SHARE_SLACK: f32 = 0.01;

/// One paced rollout: how its strategy grows, the window and bake it declares, and how many
/// steps its growth takes to reach every target.
///
/// The step count is the model's own formula for the growth type rather than this emulator's:
/// `LINEAR` adds the factor per step and `EXPONENTIAL` reaches `G*(2^N)` at step `N`, both
/// capped at every target.
struct Paced {
    case: &'static str,
    growth_type: &'static str,
    growth_factor: f32,
    window_in_minutes: i32,
    bake_in_minutes: i32,
    steps: u32,
}

/// The rows: growth factors that reach every target in one step and factors that grow
/// through the window, over both growth types, windows across the published range of
/// `MinutesBetween0And24Hours` and bakes either side of zero.
const PACED: &[Paced] = &[
    Paced {
        case: "every target at once over the shortest window the model allows",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 100.0,
        window_in_minutes: 1,
        bake_in_minutes: 0,
        steps: 1,
    },
    Paced {
        case: "every target at once over the longest window the model allows",
        growth_type: state::GROWTH_EXPONENTIAL,
        growth_factor: 100.0,
        window_in_minutes: 1440,
        bake_in_minutes: 0,
        steps: 1,
    },
    Paced {
        case: "every target at once over a declared window, with a bake after it",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 100.0,
        window_in_minutes: 10,
        bake_in_minutes: 5,
        steps: 1,
    },
    Paced {
        case: "every target at once with no declared window at all, and a bake after it",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 100.0,
        window_in_minutes: 0,
        bake_in_minutes: 1,
        steps: 1,
    },
    Paced {
        case: "half the fleet per interval over the shortest window the model allows",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 50.0,
        window_in_minutes: 1,
        bake_in_minutes: 0,
        steps: 2,
    },
    Paced {
        case: "an exponential quarter over the longest window the model allows, with a bake",
        growth_type: state::GROWTH_EXPONENTIAL,
        growth_factor: 25.0,
        window_in_minutes: 1440,
        bake_in_minutes: 5,
        steps: 3,
    },
];

impl Paced {
    /// A strategy record as `CreateDeploymentStrategy` stores one, with this row's pacing.
    fn strategy(&self) -> DeploymentStrategy {
        DeploymentStrategy {
            id: "atonce1".to_string(),
            name: "at-once".to_string(),
            description: None,
            deployment_duration_in_minutes: self.window_in_minutes,
            growth_type: self.growth_type.to_string(),
            growth_factor: self.growth_factor,
            final_bake_time_in_minutes: self.bake_in_minutes,
            replicate_to: state::REPLICATE_TO_NONE.to_string(),
            tags: HashMap::new(),
        }
    }

    /// How long this row's rollout lasts: the declared window for a rollout that grows
    /// through it, and the one owed transition's stage span for one that reaches every
    /// target in its first step — whatever window was declared.
    fn rollout(&self) -> Duration {
        if self.steps > 1 {
            state::rollout_window(self.window_in_minutes)
        } else {
            state::STAGE_DURATION
        }
    }

    /// How long after it started this row's rollout delivers the share that reaches every
    /// target: one delivery into the LAST interval of its growth
    /// (`state::growth_delivery`), which for a rollout that reaches them all in its first
    /// step is its one owed transition.
    fn every_target_reached_in(&self) -> Duration {
        let interval = self.rollout() / self.steps;
        interval * (self.steps - 1) + state::growth_delivery::delivery_span(interval)
    }

    /// The state the deployment is in once the stage that follows the rollout has begun: the
    /// declared bake window holds it, and a strategy that declares none has it complete.
    fn after_the_rollout(&self) -> &'static str {
        if self.bake_in_minutes > 0 {
            state::DEPLOYMENT_BAKING
        } else {
            state::DEPLOYMENT_COMPLETE
        }
    }

    /// How long after the rollout that stage begins: a declared bake window begins at the
    /// rollout's own end, while the completion a strategy that declares none owes falls one
    /// stage span later (`state::Deployment::completion_due`), so the growth step that reached
    /// every target precedes it instead of falling at the same instant.
    fn after_the_rollout_in(&self) -> Duration {
        if self.bake_in_minutes > 0 {
            Duration::ZERO
        } else {
            state::STAGE_DURATION
        }
    }

    /// A deployment of this row, materialised `elapsed` after it started.
    fn at(&self, started_at: SystemTime, elapsed: Duration) -> Deployment {
        let mut deployment = Deployment::start(new_deployment(), &self.strategy(), started_at);
        deployment.materialize(started_at + elapsed);
        deployment
    }
}

/// RULE, against the state records: a rollout that reaches every target in its first step
/// lasts one stage span whatever window was declared, a rollout that grows lasts the
/// declared window, and in both cases the stage that follows the rollout begins there.
#[test]
fn a_rollout_with_no_growth_to_pace_is_not_held_for_the_declared_window() {
    let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);

    for row in PACED {
        let case = row.case;
        let expected = row.rollout();

        // The rollout is as long as the growth it has to pace, not as long as the minutes
        // the strategy declared.
        let rollout = Deployment::start(new_deployment(), &row.strategy(), started_at)
            .rollout_duration();
        assert!(
            rollout.abs_diff(expected) < SLACK * row.steps,
            "case {case:?}: a rollout of {} step(s) over a {} minute window lasts \
             {expected:?}, got {rollout:?}",
            row.steps,
            row.window_in_minutes
        );

        // Just before the share that reaches every target is delivered, the deployment is
        // still rolling out and short of every target: the rollout is a transition AppConfig
        // performs AFTER the call that asked for the deployment, so the caller still sees it
        // under way.
        let before = row.at(started_at, row.every_target_reached_in() - SLACK);
        assert_eq!(
            before.state,
            state::DEPLOYMENT_DEPLOYING,
            "case {case:?}: inside its rollout the deployment is still DEPLOYING, got {:?} \
             at {}%",
            before.state,
            before.percentage_complete
        );
        assert!(
            before.percentage_complete < 100.0 - SHARE_SLACK,
            "case {case:?}: inside its rollout the deployment is short of every target, got \
             {}%",
            before.percentage_complete
        );

        // And once it is over every target holds the configuration, and the stage that
        // follows the rollout has begun — the declared bake, which begins at the rollout's
        // own end, or the completion a strategy that declares none owes one stage span after
        // the step that reached every target.
        let after = row.at(started_at, expected + SLACK);
        assert!(
            (after.percentage_complete - 100.0).abs() < SHARE_SLACK,
            "case {case:?}: once its rollout is over the deployment has reached every \
             target, got {}%",
            after.percentage_complete
        );
        if row.bake_in_minutes == 0 {
            assert_eq!(
                after.state,
                state::DEPLOYMENT_DEPLOYING,
                "case {case:?}: the completion follows the step that reached every target, so \
                 at the rollout's end the deployment is still DEPLOYING, got {:?}",
                after.state
            );
        }
        let settled = row.at(started_at, expected + row.after_the_rollout_in() + SLACK);
        assert_eq!(
            settled.state,
            row.after_the_rollout(),
            "case {case:?}: once its rollout is over the deployment is {:?}, got {:?}",
            row.after_the_rollout(),
            settled.state
        );

        // A declared bake is measured from the end of that rollout and keeps its declared
        // minutes, so the deployment completes exactly there and not before.
        if row.bake_in_minutes > 0 {
            let bake = state::bake_duration(row.bake_in_minutes);
            let baking = row.at(started_at, expected + bake - SLACK);
            assert_eq!(
                baking.state,
                state::DEPLOYMENT_BAKING,
                "case {case:?}: a second short of the declared bake the deployment is still \
                 BAKING, got {:?}",
                baking.state
            );
            let completed = row.at(started_at, expected + bake + SLACK);
            assert_eq!(
                completed.state,
                state::DEPLOYMENT_COMPLETE,
                "case {case:?}: once the declared bake has elapsed the deployment is \
                 COMPLETE, got {:?}",
                completed.state
            );
        }
    }
}

/// The window the wire test's strategy declares, in minutes: the shortest the model allows
/// above zero, so the deployment is in flight when the start answers.
const WINDOW_IN_MINUTES: i32 = 1;

/// The growth factor it declares: every target in the step AppConfig begins with.
const GROWTH_FACTOR: f64 = 100.0;

/// How long the wire test waits for the deployment to settle, and how often it looks again.
///
/// A generous ceiling on the WAIT rather than a statement about when a stage falls due: a
/// deployment that has not settled by here is one nothing is carrying, which is the defect
/// this suite pins.
const SETTLE_BY: Duration = Duration::from_secs(60);
/// See [`SETTLE_BY`].
const LOOK_AGAIN_EVERY: Duration = Duration::from_millis(50);

/// The action points the notification extension reports for a deployment nobody stopped, as
/// the event's `Type` spells them.
const DELIVERED_TYPES: &[&str] = &["OnDeploymentStart", "OnDeploymentComplete"];

/// RULE over the wire: a deployment started in an environment that carries a deployment-event
/// extension association, under a strategy declaring a window and a growth factor that reaches
/// every target at once, leaves `DEPLOYING` on its own — and the lifecycle notifications the
/// association asked for are delivered.
#[tokio::test]
async fn a_deployment_under_an_extension_association_leaves_deploying_on_its_own() {
    let case = "a one-minute window, every target at once, under an association";
    let router = emulator();
    let (queue_url, queue_arn) = given_queue(&router, "at-once-deployment-events").await;
    let (extension, _name) = discover_sqs_extension(&router).await;

    let application = create_application(&router, "at-once-app").await;
    let environment = create_environment(&router, &application, "at-once-env").await;
    let profile = create_profile(&router, &application, "at-once-profile").await;
    let written = create_version(
        &router,
        &application,
        &profile,
        "application/json",
        br#"{"enabled":true}"#,
    )
    .await;
    assert_eq!(
        written.status,
        201,
        "case {case:?}: the configuration to deploy must be hosted first, got {} / {}",
        written.status,
        String::from_utf8_lossy(&written.body)
    );

    // The association the report's client creates: the AWS-authored notification extension,
    // bound to the environment the deployment runs in.
    let environment_arn = arn(&format!(
        "application/{application}/environment/{environment}"
    ));
    associate(
        &router,
        case,
        &extension,
        &environment_arn,
        &json!({ QUEUE_PARAMETER: queue_arn }),
    )
    .await;

    let strategy = given_growing_strategy(
        &router,
        "at-once-paced",
        WINDOW_IN_MINUTES,
        0,
        GROWTH_FACTOR,
    )
    .await;
    let started = start_deployment(
        &router,
        &application,
        &environment,
        &json!({
            "DeploymentStrategyId": strategy,
            "ConfigurationProfileId": profile,
            "ConfigurationVersion": "1",
        }),
    )
    .await;
    assert_eq!(
        started.status,
        201,
        "case {case:?}: StartDeployment must answer 201, got {} / {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    let document = started.json();
    assert_eq!(
        document.get("State").and_then(Value::as_str),
        Some(state::DEPLOYMENT_DEPLOYING),
        "case {case:?}: a strategy that declares a window leaves the start answering the \
         deployment at its first stage, got {document}"
    );
    let number = document
        .get("DeploymentNumber")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| {
            panic!("case {case:?}: StartDeployment answered no DeploymentNumber, got {document}")
        }) as i32;

    // Nothing drives the clock here: the deployment must reach a terminal state by itself,
    // which is what the report found it never did.
    let deadline = Instant::now() + SETTLE_BY;
    let settled = loop {
        let read = get_deployment(&router, &application, &environment, number).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: GetDeployment must answer 200, got {} / {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let body = read.json();
        let state = body
            .get("State")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if state == state::DEPLOYMENT_COMPLETE {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: deployment {number} still {state:?} after {}s",
            SETTLE_BY.as_secs()
        );
        tokio::time::sleep(LOOK_AGAIN_EVERY).await;
    };
    assert_eq!(
        settled.get("PercentageComplete").and_then(Value::as_f64),
        Some(100.0),
        "case {case:?}: a completed deployment reached every target, got {settled}"
    );
    assert_eq!(
        settled
            .get("DeploymentDurationInMinutes")
            .and_then(Value::as_i64),
        Some(i64::from(WINDOW_IN_MINUTES)),
        "case {case:?}: the deployment reports the window its strategy declared, got {settled}"
    );

    // And the lifecycle the association subscribed to was reported, both stages of it.
    let delivered = drain(&router, &queue_url).await;
    let types: Vec<String> = delivered
        .iter()
        .map(|event| {
            event
                .get("Type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    for expected in DELIVERED_TYPES {
        assert!(
            types.iter().any(|delivered| delivered == expected),
            "case {case:?}: the association asked for the deployment's lifecycle, so \
             {expected:?} must be delivered, got {types:?}"
        );
    }
}
