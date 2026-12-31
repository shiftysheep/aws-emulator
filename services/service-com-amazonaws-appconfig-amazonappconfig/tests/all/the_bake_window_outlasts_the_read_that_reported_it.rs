// SPDX-License-Identifier: CC0-1.0

//! The final bake WINDOW outlasts the read that reported it, so a client can act on what it
//! read.
//!
//! RULE: `FinalBakeTimeInMinutes` is "the amount of time that AppConfig monitors for Amazon
//! CloudWatch alarms before considering the deployment to be complete and no longer eligible
//! for automatic rollback" (`smithy_query(query="shape",shape="DeploymentStrategy")`) — a
//! WINDOW the deployment is held non-terminal in, not an instant it passes through. The
//! emulator paces the window the strategy declared, bounded by the longest stage it paces
//! (`state::MAX_PACED_BAKE`), and nothing but the clock takes a deployment out of it. So a
//! client that reads `BAKING` and then ACTS on it — stops that rollout, or starts a second
//! deployment into the same environment — is answered as the client of a deployment that is
//! still baking: the second deployment is the environment's modelled `ConflictException`
//! (HTTP 409) and the stop is the modelled 202 that settles the record `ROLLED_BACK`. A
//! window that ended while the client was still acting would answer both as though the
//! deployment had finished, which is the one thing the window exists to prevent.
//!
//! The rows span what the rule generalises over: the declared bake minutes — the shortest the
//! model's `MinutesBetween0And24Hours` (`range 0..1440`) allows above zero, a value between
//! the bounds, the published maximum, and the zero that is the member's other bound and its
//! default — against rollouts with and without a declared window. The first test drives one
//! instant at a time, so it measures the window rather than waiting it out; the second drives
//! the whole exchange over the wire, polling for the CONDITION and then acting on it with no
//! re-dating of anything, which is exactly the sequence a client performs.

use std::time::{Duration, SystemTime};

use serde_json::Value;

use service_com_amazonaws_appconfig_amazonappconfig::state::{
    self, Deployment, DeploymentStrategy,
};

use crate::appconfig_workflow::{
    create_application, create_environment, create_profile, deployment_in_state, new_deployment,
    router,
};
use crate::deployment_wire_fidelity::{create_strategy, event_log, host_version, member, Row};
use crate::stop_deployment::{get_deployment, start, stop};

/// The shortest window a client's own exchange with the service can be expected to fit
/// inside: a read of the deployment, a decision, and the call that acts on it.
///
/// The THRESHOLD this suite holds the paced window to, written here rather than read back
/// out of the service, so a window collapsed to the span of a single unobserved transition
/// fails these rows. It is far longer than an exchange with this emulator takes and far
/// shorter than the shortest window a strategy can declare (one minute), so it separates
/// "a window a client can act inside" from "an instant the deployment passes through".
const AN_EXCHANGE: Duration = Duration::from_secs(10);

/// A second, as the instant either side of a boundary this suite reads the record at.
const EITHER_SIDE: Duration = Duration::from_secs(1);

/// The declared bake windows the rows run over, with the rollout window each follows: both
/// published bounds of `MinutesBetween0And24Hours`, a value between them, and the zero that
/// is also the member's default.
///
/// (case, `DeploymentDurationInMinutes`, `GrowthFactor`, `GrowthType`,
/// `FinalBakeTimeInMinutes`) — the shape `deployment_wire_fidelity::Row` carries.
const ROWS: &[Row] = &[
    ("the shortest declared bake, no rollout window", 0, 100.0, "LINEAR", 1),
    ("a bake of several minutes after a paced rollout", 2, 50.0, "LINEAR", 7),
    ("the longest declared bake the model allows", 0, 100.0, "LINEAR", 1440),
    ("no declared bake at all", 0, 100.0, "LINEAR", 0),
];

/// The strategy record a row describes, as `CreateDeploymentStrategy` would have stored it.
fn stored_strategy(row: &Row) -> DeploymentStrategy {
    let (_, duration, growth_factor, growth_type, bake) = *row;
    DeploymentStrategy {
        id: "bakewin".to_string(),
        name: "bake-window".to_string(),
        description: None,
        deployment_duration_in_minutes: duration,
        growth_type: growth_type.to_string(),
        growth_factor: growth_factor as f32,
        final_bake_time_in_minutes: bake,
        replicate_to: state::REPLICATE_TO_NONE.to_string(),
        tags: std::collections::HashMap::new(),
    }
}

/// RULE: the window a declared bake is paced over is long enough for a client to act inside
/// and never longer than the window the strategy declared, and the deployment is held
/// non-terminal for the whole of it.
#[test]
fn the_paced_bake_window_is_one_a_client_can_act_inside() {
    let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);

    for row in ROWS {
        let case = row.0;
        let declared = row.4;
        let strategy = stored_strategy(row);
        let paced = state::bake_duration(declared);
        let declared_window = Duration::from_secs(60 * u64::from(declared.unsigned_abs()));

        if declared == 0 {
            assert_eq!(
                paced,
                Duration::ZERO,
                "case {case:?}: a strategy that declares no bake has no bake window, got \
                 {paced:?}"
            );
            // And such a deployment never reports the state the window exists for.
            let mut deployment = Deployment::start(new_deployment(), &strategy, started_at);
            deployment.materialize(started_at + Duration::from_secs(3600));
            assert_ne!(
                deployment.state, "BAKING",
                "case {case:?}: a deployment with no bake window never reports BAKING"
            );
            continue;
        }

        assert!(
            paced >= AN_EXCHANGE,
            "case {case:?}: a declared bake of {declared} minute(s) must be paced over a \
             window a client can read and then act inside (at least {AN_EXCHANGE:?}), got \
             {paced:?}"
        );
        assert!(
            paced <= declared_window,
            "case {case:?}: the paced window never exceeds the {declared_window:?} the \
             strategy declared, got {paced:?}"
        );

        // The record is read at three instants of its own schedule, driven rather than
        // waited out: just inside the window, a second before it ends, and at its end.
        let mut deployment = Deployment::start(new_deployment(), &strategy, started_at);
        let rollout = deployment.rollout_duration();
        for (moment, at) in [
            ("just inside the window", started_at + rollout + EITHER_SIDE),
            (
                "a second before the window ends",
                started_at + rollout + paced - EITHER_SIDE,
            ),
        ] {
            let mut inside = deployment.clone();
            inside.materialize(at);
            assert_eq!(
                inside.state, "BAKING",
                "case {case:?}: {moment}, the deployment is still baking, got {:?}",
                inside.state
            );
            assert!(
                inside.is_active(),
                "case {case:?}: {moment}, the deployment is still one the service is working \
                 on, got {:?}",
                inside.state
            );
        }

        deployment.materialize(started_at + rollout + paced);
        assert_eq!(
            deployment.state, "COMPLETE",
            "case {case:?}: the clock, and only the clock, takes the deployment out of the \
             window at its end, got {:?}",
            deployment.state
        );
    }
}

/// RULE, over the wire: a client that polls until the deployment reports `BAKING` and then
/// acts is answered as the client of a baking deployment — a second deployment into the
/// environment is the modelled 409 naming the environment's own state and creates nothing,
/// the deployment still reads `BAKING`, and the stop is accepted and settles it
/// `ROLLED_BACK`.
#[tokio::test]
async fn a_client_that_read_baking_can_still_stop_the_deployment() {
    let router = router();
    let application = create_application(&router, "bake-window-exchange").await;
    let profile = create_profile(&router, &application, "baking").await;
    host_version(&router, &application, &profile).await;

    // Only the rows that DECLARE a bake have a window to act inside; the zero row is the
    // contrast the first test pins. A row whose strategy also declares a ROLLOUT window
    // keeps that declared window before the bake begins
    // (`state::rollout_window`), so the rows driven over the wire are the ones whose bake
    // follows a rollout with no window of its own — what the window is measured over is the
    // first test's subject, which drives every row at an instant instead.
    for (index, row) in ROWS
        .iter()
        .enumerate()
        .filter(|(_, row)| row.4 > 0 && row.1 == 0)
    {
        let case = row.0;
        let strategy = create_strategy(&router, 700 + index, row).await;
        // Its own environment per row: an environment takes one deployment at a time.
        let environment =
            create_environment(&router, &application, &format!("bake-window-{index}")).await;

        let started = start(&router, &application, &environment, &strategy, &profile).await;
        assert_eq!(
            started.status,
            201,
            "case {case:?}: the first deployment must answer 201, got {} / {}",
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let number = member(&started.json(), "DeploymentNumber")
            .as_i64()
            .unwrap_or_else(|| panic!("case {case:?}: StartDeployment answered no DeploymentNumber"));

        // The bake is a stage the CLOCK owes, so the client waits for the condition.
        deployment_in_state(
            &router,
            case,
            &application,
            &environment,
            number,
            &["BAKING"],
        )
        .await;

        // Acting on what was read: a second deployment into the same environment.
        let refused = start(&router, &application, &environment, &strategy, &profile).await;
        assert_eq!(
            refused.status,
            409,
            "case {case:?}: a second deployment into an environment whose deployment is \
             baking is the environment's conflict, got {} / {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        let expected = state::environment_not_ready_for_deployment(
            &environment,
            state::ENVIRONMENT_DEPLOYING,
        );
        let message = refused.string("Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // The deployment it was refused for is still in the window, and still the only one.
        let read = get_deployment(&router, &application, &environment, number as i32).await;
        assert_eq!(
            member(&read.json(), "State").as_str(),
            Some("BAKING"),
            "case {case:?}: the read that followed the refusal reports the same window, got {}",
            String::from_utf8_lossy(&read.body)
        );

        // And the stop a client reads a baking deployment in order to make is accepted.
        let stopped = stop(&router, &application, &environment, number as i32, None).await;
        assert_eq!(
            stopped.status,
            202,
            "case {case:?}: a stop inside the bake window is accepted, got {} / {}",
            stopped.status,
            String::from_utf8_lossy(&stopped.body)
        );
        let document = stopped.json();
        assert_eq!(
            member(&document, "State").as_str(),
            Some("ROLLED_BACK"),
            "case {case:?}: the stopped deployment settles ROLLED_BACK, got {document}"
        );
        assert_eq!(
            member(&document, "PercentageComplete").as_f64(),
            Some(0.0),
            "case {case:?}: a rolled-back deployment is available to no target, got {document}"
        );
        let newest = event_log(case, "the stopped deployment", &document)
            .first()
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            newest["EventType"].as_str(),
            Some("ROLLBACK_COMPLETED"),
            "case {case:?}: the newest event is the rollback the caller asked for, got {newest}"
        );
        assert_eq!(
            newest["TriggeredBy"].as_str(),
            Some("USER"),
            "case {case:?}: the rollback the caller asked for is attributed to the caller, got \
             {newest}"
        );

        // The refused deployment consumed no number: the next accepted one is the second of
        // this environment.
        let next = start(&router, &application, &environment, &strategy, &profile).await;
        assert_eq!(
            next.status,
            201,
            "case {case:?}: the environment takes a deployment again once the stop settled \
             it, got {} / {}",
            next.status,
            String::from_utf8_lossy(&next.body)
        );
        assert_eq!(
            member(&next.json(), "DeploymentNumber").as_i64(),
            Some(number + 1),
            "case {case:?}: a refused deployment consumes no deployment number, got {}",
            String::from_utf8_lossy(&next.body)
        );
    }
}
