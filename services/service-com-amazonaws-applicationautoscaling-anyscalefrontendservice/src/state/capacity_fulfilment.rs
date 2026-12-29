// SPDX-License-Identifier: CC0-1.0

//! FULFILMENT of a capacity movement: when the service that owns the scaled resource has
//! REALISED the capacity this service set on it.
//!
//! A capacity movement is two things, not one. This service DECIDES a capacity and sets it
//! on the resource, which is what the movement's activity records the instant it happens
//! ("Setting desired count to 3."); the owning service then has to make that capacity real,
//! which is what the same activity reports it is still waiting for ("Successfully set
//! desired count to 3. Waiting for change to be fulfilled by ecs.") until it has
//! ("Change successfully fulfilled by ecs."). So a movement is non-terminal for the span this
//! service gives it ([`super::ACTIVITY_FULFILMENT`]) and reaches `Successful` once the owning
//! service is serving the scaled property at the capacity the movement set.
//!
//! What is REALISED is the SCALING PROPERTY the dimension names, and the WORK that property asks
//! the owning service for. A scalable dimension "consists of the service namespace, resource type,
//! and scaling property", and the property this one names is the task count of an ECS service
//! (`RegisterScalableTarget$ScalableDimension`: "ecs:service:DesiredCount - The task count of an
//! ECS service") — `Service$desiredCount`, "the desired number of instantiations of the task
//! definition to keep running on the service". So the change this service asked for is on its way
//! once that service HOLDS the count on its own service record, which is a fact of its store and
//! is read there, and it has landed once that service is no longer short of the instantiations the
//! count asks for — the tasks it has taken on for it, running or still coming up, counted off its
//! own `Service$runningCount` ("the number of tasks in the cluster that are in the RUNNING state")
//! and `$pendingCount`.
//!
//! An estate the work cannot be placed on therefore keeps the movement OPEN while that service is
//! still SHORT of the work the new capacity asks for, and this service's wait for it is BOUNDED
//! ([`OWNER_WORK_WAIT`]). A cluster with no container instance — one "the EC2 launch type", which
//! "runs your tasks on Amazon EC2 instances registered to your cluster", has nowhere to put a task
//! at all — takes the new count on and places none of the tasks it asks for, so a client that has
//! just watched that service take the count on still reads this movement as being in progress,
//! which is the only thing that tells it a change still on its way from one that has landed. Past
//! the wait the capacity this service set is in effect and the shortfall is the owning service's
//! own to report, by its `runningCount` and its event stream, so the activity ends: holding it
//! open for ever instead would leave a client polling this ledger unable to tell a delivered
//! capacity change from a scaling engine that never ran.
//!
//! The same goes for a movement whose capacity the owning service is not being driven to at all:
//! while the resource is held at another capacity the activity is reported `InProgress` with no
//! `EndTime`. The statuses the model keeps for a change that was refused outright
//! (`Unfulfilled`, `Failed`) are not what a change still on its way has earned.
//!
//! Which capacity the owning service HAS TAKEN ON is a fact only that service has, so it is READ
//! there, once per pass ([`settle_activity_fulfilments`]), for the movements whose own span has
//! already elapsed — never before, because the capacity is written into the owning service's
//! store after the activity is recorded
//! ([`super::policy_execution::settle_policy_executions`]), so a reading taken at the recording
//! instant would be of the capacity the resource held BEFORE.
//!
//! One arm per namespace whose owning service reports what it has taken a capacity on as, in a
//! store this emulator can read: Amazon ECS does. For a namespace whose capacity cannot be read
//! back that way there is nothing to observe, and the movement is fulfilled by the span alone.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use super::{
    service_state, ComAmazonawsApplicationautoscalingAnyscalefrontendserviceState, TargetKey,
};

/// The `ecs` namespace, whose owning service runs the capacity `ecs:service:DesiredCount`
/// scales as the tasks of a `Service$desiredCount`.
const ECS_NAMESPACE: &str = "ecs";

/// Whether a movement of a target in this namespace has its fulfilment CONFIRMED in the
/// owning service rather than by this service's own span alone.
///
/// Namespace by namespace, because it is a property of the owning service and not of any one
/// request: a service whose stored capacity this emulator can read back is one whose
/// confirmation can be taken, and the next such namespace is a new arm of
/// [`owner_has_fulfilled`] plus a row here.
pub fn owner_confirms_fulfilment(service_namespace: &str) -> bool {
    service_namespace == ECS_NAMESPACE
}

/// How long a movement whose capacity the owning service HOLDS but is still SHORT of the work for
/// stays non-terminal.
///
/// CHOSEN, not documented: how long the owning service takes to put a capacity to work is that
/// service's own, and what this service does about a capacity it never puts to work is not stated
/// anywhere. It is this emulator's bound on the wait, and it is what a client reads the difference
/// off: one that has just watched the owning service take the new capacity on still finds the
/// movement in progress here, so the ledger reports a change on its way as on its way rather than
/// as landed, while a client polling the ledger still sees every movement settle rather than one
/// that hangs for ever on an estate the work cannot be placed on.
pub const OWNER_WORK_WAIT: Duration = Duration::from_secs(15);

/// How many activities ONE pass asks the owning service about.
///
/// The pass's OWN bound, the sibling of `policy_execution::MAX_EXECUTIONS_PER_PASS` and for
/// the same reason: how many movements are awaiting confirmation is the caller's choice, so
/// the work of a pass is fixed here. Nothing starves — the activities are taken oldest first,
/// so what this pass leaves out is what the next pass takes.
const MAX_CONFIRMATIONS_PER_PASS: usize = 32;

/// One movement this pass has to ask the owning service about.
#[derive(Debug, Clone)]
struct Awaiting {
    /// The activity, by the id it is reported under.
    activity_id: String,
    target: TargetKey,
    /// The capacity the movement set, which is the capacity the owning service has to have
    /// realised.
    capacity: i32,
    /// Whether this service's bounded wait for the owning service to put that capacity to WORK
    /// has run out ([`OWNER_WORK_WAIT`]), measured from the instant the movement was made.
    work_wait_over: bool,
}

/// Confirm, for every capacity movement of `region` still waiting on the service that owns
/// the scaled resource, whether that service has REALISED the capacity — and end the activity
/// at the instant it has.
///
/// Call it with NO store lock held: the activities are collected under this service's lock,
/// the owning service's store is read with it released, and the confirmations are written
/// under it again.
///
/// This is work the CLOCK owes and not any request's: the capacity was applied in the owning
/// service at an instant of its own, whether or not anybody called this service afterwards,
/// so a reporting operation may materialise it.
pub fn settle_activity_fulfilments<Eng: Send + Sync + 'static>(engine: &Eng, region: &str) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let now = SystemTime::now();
    let awaiting = awaiting_confirmation(&state.lock(), region, now);
    if awaiting.is_empty() {
        return;
    }
    // The owning services' OWN clocks first, once for the whole pass: what each of them owes
    // the resources this pass asks about fell due at an instant of that service's own, so a
    // reading taken without materialising it would report a capacity already in effect as
    // outstanding.
    settle_owner_clocks(engine, &awaiting);
    let confirmed: BTreeSet<String> = awaiting
        .into_iter()
        .filter(|movement| {
            owner_has_fulfilled(
                engine,
                &movement.target,
                movement.capacity,
                movement.work_wait_over,
            )
        })
        .map(|movement| movement.activity_id)
        .collect();
    if confirmed.is_empty() {
        return;
    }
    confirm_fulfilled(&mut state.lock(), &confirmed, SystemTime::now().max(now));
}

/// Materialise what the clock owes in each service that owns a resource this pass asks about,
/// one pass per owning service rather than one per movement.
///
/// Taken with NO store lock held, this service's or the owning service's: each pass takes the
/// locks it needs itself.
fn settle_owner_clocks<Eng: Send + Sync + 'static>(engine: &Eng, awaiting: &[Awaiting]) {
    use ::service_com_amazonaws_ecs_amazonec2containerservicev20141113 as ecs;

    let asks_ecs = awaiting
        .iter()
        .any(|movement| movement.target.service_namespace == ECS_NAMESPACE);
    if asks_ecs && ecs::state::service_state(engine).is_some() {
        ecs::state::advance_task_clock(engine, SystemTime::now());
    }
}

/// The movements of `region` whose fulfilment the owning service has still to confirm, and
/// whose own span has already elapsed.
fn awaiting_confirmation(
    store: &ComAmazonawsApplicationautoscalingAnyscalefrontendserviceState,
    region: &str,
    now: SystemTime,
) -> Vec<Awaiting> {
    store
        .activities
        .iter()
        .filter(|activity| activity.awaiting_owner && activity.target.region == region)
        .filter(|activity| activity.fulfilled_at.is_none_or(|due| due <= now))
        .take(MAX_CONFIRMATIONS_PER_PASS)
        .map(|activity| Awaiting {
            activity_id: activity.activity_id.clone(),
            target: activity.target.clone(),
            capacity: activity.capacity,
            work_wait_over: activity
                .start_time
                .checked_add(OWNER_WORK_WAIT)
                .is_some_and(|due| due <= now),
        })
        .collect()
}

/// End each confirmed movement at `at`: the capacity it set is the one the owning service is
/// serving, so the activity reaches the terminal status it was recorded with and its `EndTime`
/// is that instant.
///
/// Only a movement that is STILL waiting on that service: the owning service was read with this
/// store's lock released, so a movement another call resolved in the meantime — a later movement of
/// the same target displacing it
/// (`super::ComAmazonawsApplicationautoscalingAnyscalefrontendserviceState::override_unfulfilled_activities`)
/// — has already reached a terminal status of its own, and a confirmation taken before that is not
/// a reason to report it as fulfilled instead.
fn confirm_fulfilled(
    store: &mut ComAmazonawsApplicationautoscalingAnyscalefrontendserviceState,
    confirmed: &BTreeSet<String>,
    at: SystemTime,
) {
    for activity in store
        .activities
        .iter_mut()
        .filter(|activity| activity.awaiting_owner && confirmed.contains(&activity.activity_id))
    {
        activity.awaiting_owner = false;
        // Never earlier than the instant the movement started, so an activity cannot report
        // having ended before it began.
        activity.fulfilled_at = Some(at.max(activity.start_time));
    }
}

/// Whether the service that OWNS the scaled resource has REALISED `capacity` on it — or holds
/// nothing this movement can wait on, which is as far as the waiting can go.
///
/// `work_wait_over` says whether this service's bounded wait for that service to put the capacity
/// to work has run out ([`OWNER_WORK_WAIT`]), which is as long as a movement waits on work the
/// owning service cannot do.
///
/// One arm per namespace whose owning service reports what it has taken that capacity on as, in
/// a store this emulator can read; see the module docs.
fn owner_has_fulfilled<Eng: Send + Sync + 'static>(
    engine: &Eng,
    target: &TargetKey,
    capacity: i32,
    work_wait_over: bool,
) -> bool {
    match target.service_namespace.as_str() {
        ECS_NAMESPACE => ecs_has_fulfilled(engine, &target.resource_id, capacity, work_wait_over),
        _ => true,
    }
}

/// Whether the ECS service an `ecs` `ResourceId` names has REALISED the task count a movement set
/// on it: the property `ecs:service:DesiredCount` scales is `Service$desiredCount`, "the desired
/// number of instantiations of the task definition to keep running on the service", so the capacity
/// this movement set is realised once that service's own record carries it and it is no longer
/// short of the instantiations it asks for.
///
/// That count is READ BACK here rather than assumed from the queueing: a movement is queued for
/// the owning service and delivered with this service's lock released
/// (`super::policy_execution::deliver_pending_capacity`), so a count the service was not given yet
/// is a change still on its way. A LATER movement of the same target, which leaves the service
/// driving towards ITS capacity instead, resolves this activity as overridden rather than
/// fulfilled
/// (`super::ComAmazonawsApplicationautoscalingAnyscalefrontendserviceState::override_unfulfilled_activities`).
///
/// Whether the service is SHORT of the tasks that count asks for is the owning service's own
/// reading of its own work (`ecs::state::…::service_short_of_its_desired_count`, counted off the
/// tasks it holds for the count, running or still coming up), and it is what this movement waits
/// on past the count itself — for as long as `work_wait_over` says the wait lasts. Past it the
/// capacity is in effect and the shortfall is that service's own to report, by its `runningCount`,
/// `pendingCount` and event stream; see the module docs.
///
/// What the ECS clock has already made due is materialised by the pass before the count is read
/// ([`settle_owner_clocks`]): it was owed at an instant of that service's own, whether or not
/// anybody called it, so reading without taking it would report a change already realised as
/// outstanding.
///
/// There is nothing to wait on — so the movement is as fulfilled as it will get — where that
/// count says nothing about this movement at all: a resource id that names no ECS service, an
/// engine that holds no ECS store, and a service that is no longer active.
fn ecs_has_fulfilled<Eng: Send + Sync + 'static>(
    engine: &Eng,
    resource_id: &str,
    capacity: i32,
    work_wait_over: bool,
) -> bool {
    use ::service_com_amazonaws_ecs_amazonec2containerservicev20141113 as ecs;

    let Some((cluster, service_name)) = super::split_ecs_resource_id(resource_id) else {
        return true;
    };
    let Some(store) = ecs::state::service_state(engine) else {
        return true;
    };
    let store = store.lock();
    let Some(service) = store
        .services
        .get(&(cluster.to_string(), service_name.to_string()))
        .filter(|service| service.is_active())
    else {
        return true;
    };
    // The scaling property itself: a service being driven to another capacity is one this
    // movement's capacity is not in effect on.
    if service.desired_count != capacity {
        return false;
    }
    // And the work that property asks for: a service short of the tasks the new count asks for is
    // one still making the change real, which this movement reports it is waiting for — until the
    // wait this service gives that work runs out.
    work_wait_over || !store.service_short_of_its_desired_count(service)
}
