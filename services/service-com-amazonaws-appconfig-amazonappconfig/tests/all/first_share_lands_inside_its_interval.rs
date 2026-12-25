// SPDX-License-Identifier: CC0-1.0

//! The share the FIRST interval of a paced rollout receives is in force INSIDE that interval,
//! however many minutes the strategy declares the rollout over — so a client watching a
//! gradual rollout reaches the mixed fleet the window exists to give it, and does so whether
//! the window is a minute or a day.
//!
//! RULE: `GrowthFactor` is "the percentage of targets to receive a deployed configuration
//! during each interval" and a `LINEAR` rollout "deploys the configuration to [that] percent
//! of the hosts. After those deployments are complete, the system deploys the configuration to
//! the next [share]. This continues until 100% of the targets have successfully received the
//! configuration"
//! (`smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthFactor")`,
//! `smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthType")`), so
//! the targets of a growth step receive the configuration DURING that step's own interval
//! rather than at the end of it: the first share is delivered one owed transition into the
//! rollout and the interval that follows is what separates it from the next share. The span to
//! the first share therefore does NOT grow with the declared window — a rollout paced over a
//! day reaches its canary as promptly as one paced over a minute — and `PercentageComplete`,
//! "the percentage of targets for which the deployment is available"
//! (`smithy_query(query="doc",shape="Deployment",member="PercentageComplete")`), reports a
//! share strictly between the two ends from that instant, with the fleet reading at that
//! moment split between the two versions.
//!
//! The rows span what the rule generalises over: both `GrowthType` values, growth factors from
//! the smallest the model's `Percentage` (`@range 1..100`) admits upwards, and declared windows
//! across `MinutesBetween0And24Hours` (`@range 0..1440`) from the shortest above zero to the
//! published maximum — so the intervals they pace range from under a second to a quarter of an
//! hour, and the share each row's first interval receives is the growth factor itself.
//!
//! Nothing waits a declared window out: the record rows read the deployment at instants this
//! file names, and the leg that goes over the wire polls for the CONDITION — a share strictly
//! between the two ends — rather than for a span.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_appconfig_amazonappconfig::state::{
    self, Deployment, DeploymentStrategy,
};

use crate::appconfig_workflow::{
    create_application, create_environment, create_profile, deployment_in_state, host_version,
    instant_deployment_strategy, json_call, new_deployment, send, Answer,
    TERMINAL_DEPLOYMENT_STATES,
};

/// How far two percentages may differ and still be the same share: the share is a float.
const SHARE_SLACK: f32 = 0.01;

/// How far either side of an instant a row reads the record, so a delivery that falls AT that
/// instant is read once before it and once after it. Shorter than the shortest delivery any
/// row here has (0.6 s).
const EITHER_SIDE: Duration = Duration::from_millis(1);

/// One paced rollout: how its strategy grows, the window it declares, and the share its first
/// interval receives.
///
/// The first share is the model's own formula for the growth type rather than this emulator's:
/// `LINEAR` adds the factor per step and `EXPONENTIAL` reaches `G*(2^N)` at step `N`, so at the
/// first step both are the growth factor itself.
struct Paced {
    case: &'static str,
    growth_type: &'static str,
    growth_factor: f32,
    window_in_minutes: i32,
    first_share: f32,
}

/// The rows: both growth types, growth factors from the smallest the model admits, and windows
/// from the shortest above zero to the published maximum.
const PACED: &[Paced] = &[
    Paced {
        case: "a fifth of the fleet per interval over five minutes",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 20.0,
        window_in_minutes: FIVE_MINUTE_WINDOW,
        first_share: 20.0,
    },
    Paced {
        case: "the smallest growth factor the model allows, over the longest window",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 1.0,
        window_in_minutes: 1_440,
        first_share: 1.0,
    },
    Paced {
        case: "an exponential canary over twenty minutes",
        growth_type: state::GROWTH_EXPONENTIAL,
        growth_factor: 10.0,
        window_in_minutes: 20,
        first_share: 10.0,
    },
    Paced {
        case: "a fifth of the fleet per interval over the shortest window the model allows",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 20.0,
        window_in_minutes: 1,
        first_share: 20.0,
    },
    Paced {
        case: "the smallest growth factor over the shortest window, in intervals under a \
               second",
        growth_type: state::GROWTH_LINEAR,
        growth_factor: 1.0,
        window_in_minutes: 1,
        first_share: 1.0,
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
/// growth interval receives is in force one owed transition into the rollout — never a whole
/// interval later — and nothing is in force before that.
#[test]
fn the_first_share_lands_inside_its_interval_whatever_window_is_declared() {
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

        let interval = at_start.growth_interval();
        let delivery = state::growth_delivery::delivery_span(interval);
        // The span to the first share is one owed transition, whatever the window: that is
        // what makes a rollout paced over a day observable as promptly as one paced over a
        // minute, and a rollout whose interval is shorter than that delivers inside it.
        assert!(
            delivery <= state::STAGE_DURATION && delivery <= interval,
            "case {case:?}: the first share of a rollout paced in {interval:?} intervals is \
             delivered within one owed transition of {:?}, got {delivery:?}",
            state::STAGE_DURATION
        );

        let mut before = Deployment::start(new_deployment(), &paced_by, started_at);
        before.materialize(started_at + delivery - EITHER_SIDE);
        assert_eq!(
            before.percentage_complete, 0.0,
            "case {case:?}: before the first delivery of {delivery:?} no share has received \
             the configuration yet, got {}",
            before.percentage_complete
        );

        let mut after = Deployment::start(new_deployment(), &paced_by, started_at);
        after.materialize(started_at + delivery + EITHER_SIDE);
        assert!(
            (after.percentage_complete - row.first_share).abs() < SHARE_SLACK,
            "case {case:?}: one delivery of {delivery:?} into a window of {} minute(s) the \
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

/// The window the wire leg paces its rollout over, in minutes: long enough that one growth
/// interval of it is a minute — the pacing the report was filed against — so a client that
/// only ever saw the first share at the END of an interval would not see one here at all.
const FIVE_MINUTE_WINDOW: i32 = 5;

/// The growth factor the wire leg's strategy declares (`Percentage`, range 1..100).
const WIRE_GROWTH_FACTOR: f64 = 20.0;

/// The two hosted versions the wire leg deploys, told apart by their bytes.
const PREVIOUS: &[u8] = br#"{"rollout":"previous"}"#;
/// See [`PREVIOUS`].
const NEW: &[u8] = br#"{"rollout":"new"}"#;

/// How many independent configuration sessions the wire leg opens before the rollout starts,
/// to establish that the whole fleet is on the previous version.
///
/// Each session's position in the rollout is minted by the data plane and carried by every
/// poll of it, so a sample of this many spans the positions a fleet holds rather than one of
/// them.
const SESSION_SAMPLE: usize = 12;

/// The most sessions the leg opens while looking for the split, so a rollout that serves one
/// version wholesale is reported rather than looked for forever.
///
/// A ceiling on the SEARCH, not a statement about how many sessions a split needs: a fifth of
/// the fleet shows on the new version within a handful of sessions, and the leg stops at the
/// first session of each version it sees.
const SPLIT_WITHIN: usize = 120;

/// How long the wire leg looks for the partial rollout before giving up, and how often it
/// looks again.
///
/// A generous ceiling on the WAIT rather than a statement about when the share falls due: a
/// rollout that has not reached its first share by here is one whose first share is paced by
/// the whole interval instead of by the delivery, which is the defect this suite pins.
const OBSERVED_BY: Duration = Duration::from_secs(60);
/// See [`OBSERVED_BY`].
const LOOK_AGAIN_EVERY: Duration = Duration::from_millis(50);

/// AppConfig and its DATA plane on ONE engine: what a rollout has reached is asserted where a
/// running application reads it, through a configuration session.
fn emulator_with_data_plane() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_appconfig_amazonappconfig::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_appconfigdata_appconfigdata::EmulatedService::new(engine),
    );
    router
}

/// RULE over the wire, end to end: a rollout paced over MINUTES reports a share strictly
/// between the two ends while it is still in flight, and the fleet reading at that moment —
/// independent configuration sessions opened through the data plane — is split between the
/// previous version's bytes and the new one's.
#[tokio::test]
async fn a_rollout_paced_over_minutes_serves_a_split_fleet_while_it_is_partial() {
    let case = "a fifth of the fleet per interval over five minutes, over the wire";
    let router = emulator_with_data_plane();
    let application = create_application(&router, "paced-rollout").await;
    let environment = create_environment(&router, &application, "production").await;
    let profile = create_profile(&router, &application, "flags").await;
    host_version(&router, &application, &profile, case, PREVIOUS, None).await;
    host_version(&router, &application, &profile, case, NEW, None).await;

    // The previous version goes out with a strategy that paces nothing, so the whole fleet
    // holds it before the gradual rollout starts.
    let instant = instant_deployment_strategy(&router, "instant").await;
    let seeded =
        start_deployment(&router, case, &application, &environment, &profile, &instant, "1").await;
    deployment_in_state(&router, case, &application, &environment, seeded, &["COMPLETE"]).await;
    let served = sample_the_fleet(
        &router,
        case,
        (&application, &environment, &profile),
        SESSION_SAMPLE,
    )
    .await;
    assert_eq!(
        served.on_new, 0,
        "case {case:?}: before the rollout every session is served the previous version, \
         {} of {SESSION_SAMPLE} were not",
        served.on_new
    );

    // The new version then rolls out gradually, over a window whose every interval is a
    // minute long.
    let gradual = paced_strategy(&router, case, "gradual").await;
    let number =
        start_deployment(&router, case, &application, &environment, &profile, &gradual, "2").await;

    // The first share is AppConfig's own transition, so the client polls for it — and finds a
    // share strictly between the two ends long before one interval of the window has run out.
    let partial = partial_share(&router, case, &application, &environment, number).await;
    assert!(
        partial >= WIRE_GROWTH_FACTOR - f64::from(SHARE_SLACK) && partial < 100.0,
        "case {case:?}: the first interval of the window receives {WIRE_GROWTH_FACTOR}% of \
         the targets and the rollout is short of every target, got {partial}"
    );

    // And that share is what the fleet is served at: both versions are in service, each
    // session on one version's exact bytes.
    let split = sample_the_fleet(
        &router,
        case,
        (&application, &environment, &profile),
        SPLIT_WITHIN,
    )
    .await;
    assert!(
        split.on_new > 0 && split.on_previous > 0,
        "case {case:?}: a rollout at {partial}% of its targets must leave BOTH versions in \
         service, got {} of {} sessions on the new version",
        split.on_new,
        split.sampled
    );
}

/// What one sample of the fleet found: how many of its sessions were served the NEW version,
/// how many the previous one, and how many sessions it took.
struct Sampled {
    on_new: usize,
    on_previous: usize,
    sampled: usize,
}

/// Open independent configuration sessions through the data plane, poll each once, and answer
/// what they were served — stopping as soon as BOTH versions have been seen, and after at most
/// `bound` of them.
///
/// A fresh session each time because a poll serves the configuration only when it differs
/// from the version that session was last served: a client that has just started is the one
/// whose poll always carries the content in force for it. Which version a session is served
/// follows from the position the data plane minted for it, so the sample stops at the first
/// session of each version rather than opening a fixed fleet's worth every time.
async fn sample_the_fleet(
    router: &MultiServiceRouter,
    case: &str,
    triple: (&str, &str, &str),
    bound: usize,
) -> Sampled {
    let (application, environment, profile) = triple;
    let mut found = Sampled {
        on_new: 0,
        on_previous: 0,
        sampled: 0,
    };
    while found.sampled < bound {
        let session = found.sampled;
        found.sampled += 1;
        let started = json_call(
            router,
            "POST",
            "/configurationsessions",
            &json!({
                "ApplicationIdentifier": application,
                "EnvironmentIdentifier": environment,
                "ConfigurationProfileIdentifier": profile,
            }),
        )
        .await;
        assert_eq!(
            started.status,
            201,
            "case {case:?}: session {session}: StartConfigurationSession answered {} / {}",
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let token = started.string("InitialConfigurationToken").unwrap_or_else(|| {
            panic!("case {case:?}: session {session}: no InitialConfigurationToken")
        });
        let polled = send(
            router,
            "GET",
            &format!("/configuration?configuration_token={token}"),
            "application/json",
            Vec::new(),
            &[],
        )
        .await;
        assert_eq!(
            polled.status,
            200,
            "case {case:?}: session {session}: GetLatestConfiguration answered {} / {}",
            polled.status,
            String::from_utf8_lossy(&polled.body)
        );
        let bytes = polled.body.as_ref();
        assert!(
            bytes == NEW || bytes == PREVIOUS,
            "case {case:?}: session {session} must be served one of the two deployed versions' \
             exact bytes, got {:?}",
            String::from_utf8_lossy(bytes)
        );
        if bytes == NEW {
            found.on_new += 1;
        } else {
            found.on_previous += 1;
        }
        if found.on_new > 0 && found.on_previous > 0 {
            break;
        }
    }
    found
}

/// Poll `GetDeployment` until the rollout reports a share strictly between the two ends, and
/// answer that share.
///
/// The share is owed by the CLOCK, so this waits for the CONDITION: it re-reads until the
/// rollout is partial instead of sleeping for a span, and fails the case — naming the last
/// share and state it read — when it never is. The deployment is asserted to be still in
/// flight on every pass, so a rollout that collapsed to a terminal state is reported as that
/// rather than as a timeout.
async fn partial_share(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    environment: &str,
    number: i64,
) -> f64 {
    let deadline = Instant::now() + OBSERVED_BY;
    loop {
        let read = json_call(
            router,
            "GET",
            &format!(
                "/applications/{application}/environments/{environment}/deployments/{number}"
            ),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: GetDeployment must answer 200, got {} / {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let state = read.string("State").unwrap_or_default();
        assert!(
            !TERMINAL_DEPLOYMENT_STATES.contains(&state.as_str()),
            "case {case:?}: a rollout paced over {FIVE_MINUTE_WINDOW} minutes must still be \
             under way while it is watched, got {state:?} in {}",
            read.json()
        );
        let share = read.json()["PercentageComplete"]
            .as_f64()
            .unwrap_or_default();
        if share > 0.0 && share < 100.0 {
            return share;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no share strictly between the two ends was ever reported within \
             {}s; the last was {share} in state {state:?}",
            OBSERVED_BY.as_secs()
        );
        tokio::time::sleep(LOOK_AGAIN_EVERY).await;
    }
}

/// Create the gradual strategy the wire leg paces its rollout with, answering its minted id.
async fn paced_strategy(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let answer = json_call(
        router,
        "POST",
        "/deploymentstrategies",
        &json!({
            "Name": name,
            "DeploymentDurationInMinutes": FIVE_MINUTE_WINDOW,
            "GrowthFactor": WIRE_GROWTH_FACTOR,
            "GrowthType": "LINEAR",
            "FinalBakeTimeInMinutes": 0,
            "ReplicateTo": "NONE",
        }),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "case {case:?}: CreateDeploymentStrategy must answer 201, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: CreateDeploymentStrategy answered no Id"))
}

/// `StartDeployment` of one hosted version, asserted to answer 201, as the deployment number
/// it minted.
async fn start_deployment(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    environment: &str,
    profile: &str,
    strategy_id: &str,
    version: &str,
) -> i64 {
    let answer: Answer = json_call(
        router,
        "POST",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &json!({
            "DeploymentStrategyId": strategy_id,
            "ConfigurationProfileId": profile,
            "ConfigurationVersion": version,
        }),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "case {case:?}: StartDeployment({version}) must answer 201, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer.json()["DeploymentNumber"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: StartDeployment answered no DeploymentNumber"))
}
