// SPDX-License-Identifier: CC0-1.0

//! What becomes of a checkpoint announcement whose publication CANNOT BE MADE.
//!
//! RULE under test: the envelope announcing a checkpoint is the only report that a refresh
//! reached a threshold and which threshold it was — the refresh carries on through its delay
//! whatever the bus answered, and no later read of this service reports the threshold again —
//! so an announcement whose publication could not be made is still OWED: it goes back on the
//! queue for a later attempt rather than being dropped where its request failed, and the
//! attempts are bounded so an announcement nothing can ever publish is not owed for ever.
//!
//! The emulator here mounts Auto Scaling and Amazon EC2 and NO EventBridge at all, which is the
//! one way a publication is certain to fail for every attempt: there is nowhere to publish to.
//! What the store then holds is read through this service's own reporting accessors — the count
//! of announcements still queued and the attempts they have already cost — so the assertion is
//! about what the emulator still OWES rather than about any log.
//!
//! Every wait here is a wait for the CONDITION (one more look at the group, or at what the store
//! still owes) and ends as soon as it holds, so a loaded or a fast host changes only how many
//! looks it takes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use service_com_amazonaws_ec2_amazonec2 as ec2_service;

use crate::support::{borrowed, create_launch_template, p, query, seed_subnets};

/// The launch source the group launches from.
const TEMPLATE: &str = "lt-unpublishable-checkpoints";

/// The group this suite refreshes, and the thresholds its request states: a group of two whose
/// first replacement carries the progress to half of it reaches 40, and the 100 the list ends
/// with is reached by the replacement that finishes the group.
const GROUP: &str = "asg-unpublishable-checkpoints";
const THRESHOLDS: [&str; 3] = ["10", "40", "100"];

/// The delay the refresh holds at each checkpoint for, stated in the seconds a request states
/// it in: a couple of seconds, so the refresh reaches its thresholds without sitting out a long
/// wait.
const CHECKPOINT_DELAY: &str = "2";

/// How often a wait looks again, and how long it keeps looking. Generous against every span
/// this service owes a refresh.
const POLL: Duration = Duration::from_millis(50);
const PATIENCE: Duration = Duration::from_secs(90);

/// One emulator with NO EventBridge mounted: Auto Scaling and the Amazon EC2 whose instances it
/// replaces, over one engine.
fn emulator_without_a_bus() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(autoscaling::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ec2_service::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// What this service's store still owes: how many checkpoint announcements are queued, and how
/// many publication attempts they have already cost.
fn owed(engine: &Arc<engine::InMemoryEngine>) -> (usize, u32) {
    let state = autoscaling::state::service_state(&**engine).expect("this service's own store");
    let held = state.lock();
    (
        held.pending_refresh_checkpoint_event_count(),
        held.pending_refresh_checkpoint_publication_attempts(),
    )
}

/// One look at the group, which is what a client polling a refresh makes: it also arms the
/// drain that attempts what this store owes, so the attempts a failed publication costs are
/// made while the client is looking rather than only while a pump happens to be awake.
async fn look(router: &MultiServiceRouter, case: &str) {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", GROUP)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
    );
}

/// RULE: an announcement the emulator could not publish is owed again, with its attempts
/// counted, and is given up on only once those attempts have run out.
#[tokio::test]
async fn an_unpublishable_checkpoint_announcement_is_owed_again() {
    let case = "two instances, three thresholds and no bus to publish to";
    let (router, engine) = emulator_without_a_bus();
    create_launch_template(&router, TEMPLATE).await;
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();

    let parameters = vec![
        p("AutoScalingGroupName", GROUP),
        p("MinSize", "2"),
        p("MaxSize", "2"),
        p("DesiredCapacity", "2"),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("VPCZoneIdentifier", subnet),
    ];
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&parameters)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
    );
    let deadline = Instant::now() + PATIENCE;
    loop {
        let (status, body) = query(
            &router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", GROUP)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
        );
        let in_service = crate::support::tag_values(&body, "LifecycleState")
            .into_iter()
            .filter(|state| state == "InService")
            .count();
        if in_service == 2 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected both members in service, got {body}"
        );
        tokio::time::sleep(POLL).await;
    }

    let mut parameters = vec![
        p("AutoScalingGroupName", GROUP),
        p("Preferences.MinHealthyPercentage", "50"),
        p("Preferences.InstanceWarmup", "0"),
        p("Preferences.CheckpointDelay", CHECKPOINT_DELAY),
    ];
    for (position, threshold) in THRESHOLDS.iter().enumerate() {
        parameters.push(p(
            &format!("Preferences.CheckpointPercentages.member.{}", position + 1),
            *threshold,
        ));
    }
    let (status, body) = query(&router, "StartInstanceRefresh", &borrowed(&parameters)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh expected 200, got {status}: {body}"
    );

    // The refresh reaches its first threshold, the publication of that announcement cannot be
    // made, and what the store then holds is the announcement itself — owed again, with the
    // attempt that failed counted against it.
    let deadline = Instant::now() + PATIENCE;
    loop {
        let (queued, attempts) = owed(&engine);
        if queued > 0 && attempts > 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a checkpoint announcement owed again after a failed \
             publication, got {queued} queued over {attempts} attempt(s)"
        );
        look(&router, case).await;
        tokio::time::sleep(POLL).await;
    }

    // And it is not owed for ever: the attempts run out and the queue empties, with the refresh
    // itself carrying on either way.
    let deadline = Instant::now() + PATIENCE;
    loop {
        let (queued, attempts) = owed(&engine);
        if queued == 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the attempts to run out, got {queued} queued over \
             {attempts} attempt(s)"
        );
        look(&router, case).await;
        tokio::time::sleep(POLL).await;
    }
}
