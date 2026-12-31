// SPDX-License-Identifier: CC0-1.0

//! The WINDOW an instance refresh replaces a group's instances inside, and the moves one
//! replacement is made of.
//!
//! A refresh does not swap an instance for its replacement in one indivisible step: it
//! either makes room for the replacement FIRST or takes the instance it replaces out
//! first, and which of the two it does is what the healthy-percentage window the refresh
//! runs under decides.
//!
//! * `MaxHealthyPercentage` "specifies the maximum percentage of the group that can be in
//!   service and healthy, or pending, to support your workload when replacing instances.
//!   The value is expressed as a percentage of the desired capacity of the Auto Scaling
//!   group. Value range is 100 to 200"
//!   (`smithy_query(query="doc",shape="RefreshPreferences",member="MaxHealthyPercentage")`).
//!   A refresh that runs under a ceiling ABOVE its group's desired capacity may therefore
//!   hold more instances than that capacity while it works, and it uses that room: it
//!   launches the replacement before taking out the instance it replaces, so the group —
//!   and the account's Amazon EC2 instances — SURGE above the capacity for as long as the
//!   two exist side by side ([`ReplacementWindow::Surge`]).
//! * A refresh that runs under no such ceiling has no room to surge into, so it replaces
//!   in place: the instance it replaces goes out of service first and its replacement is
//!   launched after, which is why the group dips BELOW its desired capacity while a
//!   replacement is in flight ([`ReplacementWindow::InPlace`]).
//!
//! `MinHealthyPercentage` is "the amount of capacity in the Auto Scaling group that must
//! pass your group's health checks to allow the operation to continue" and, of the pair,
//! "a larger range increases the number of instances that can be replaced at the same
//! time" (the same two members' own documentation). This service replaces ONE instance at
//! a time — the fewest any window admits, and so inside every range a request can state —
//! so the window decides the ORDER of the two moves and nothing here replaces more at once
//! than the narrowest range would allow.
//!
//! That one instance is taken out first unless a STATED ceiling leaves it nowhere to be taken
//! out to. `MaxHealthyPercentage`'s own documentation draws that line: "explicitly setting
//! MaxHealthyPercentage to 100 is not equivalent to omitting it. When MaxHealthyPercentage is
//! explicitly set and it is mathematically impossible to replace instances while honoring both
//! MinHealthyPercentage and MaxHealthyPercentage bounds simultaneously, Auto Scaling launches a
//! new instance before terminating an old one (temporarily exceeding the desired capacity).
//! When MaxHealthyPercentage is omitted, Auto Scaling terminates an instance and launches its
//! replacement simultaneously." So the floor — "the minimum percentage of the group to keep in
//! service, healthy, and ready to use to support your workload to allow the operation to
//! continue", expressed as a percentage of the group's desired capacity, with "90 percent" its
//! documented default — sends a replacement the other way round only where a ceiling was stated
//! at all: a group serving a single instance under the default floor and a stated ceiling
//! launches the replacement first and takes the instance it replaces out once that replacement
//! is in service, while the same group under NO stated ceiling replaces in place and never
//! holds more instances than its desired capacity
//! ([`StoredInstanceRefresh::replacement_window`]).
//!
//! # One replacement, two moves and the span between them
//!
//! A replacement is a COMPOSITE of two moves the service owes an instance, and neither is
//! instant: the instance that is launched is reported `Pending` until it is in service, and
//! the one that is taken out is reported `Terminating` until it has left. The second move is
//! made ONE [`super::INSTANCE_REFRESH_REPLACEMENT`] after the first — the same span the moved
//! instance's own lifecycle transition takes, so the instance the first move started has
//! reached its steady state by then — and a move a lifecycle hook is HOLDING waits a further
//! span for that hold to resolve. The instants are stored and never slept for. A refresh of a
//! group holding several instances therefore takes [`STEPS_PER_REPLACEMENT`] spans per
//! instance plus one for its own completion, which is what lets a caller polling it see the
//! group's membership — and the account's instances — surge or dip while it runs, and what
//! puts each checkpoint it reaches ([`super::refresh_checkpoint_events`]) inside the window a
//! client that waits for one allows.

use std::time::SystemTime;

use crate::ops::types::DesiredConfiguration;

use super::{
    refresh_members::NextRefreshMember, AutoScalingState, FailedLifecycleStep, GroupLaunch,
    InstanceLifecycle, InstanceLifecycleChange, LaunchDestination, StoredGroup,
    StoredInstanceRefresh, INSTANCE_REFRESH_REPLACEMENT, LAUNCH_TRANSITION, MEMBER_TERMINATION,
    REFRESH_FAILED, REFRESH_IN_PROGRESS, REFRESH_ROLLBACK_FAILED, UNPLACED_INSTANCE_MESSAGE,
};

/// What the status reason of a refresh Amazon EC2 could not place a replacement for says.
const UNLAUNCHABLE_REPLACEMENT_REASON: &str =
    "The instance refresh failed because a replacement instance could not be launched.";

/// And what the status reason of its ROLLBACK says, when the rollback is what could not
/// place one: a different sentence, because a different thing could not be done.
const UNLAUNCHABLE_ROLLBACK_REPLACEMENT_REASON: &str =
    "The instance refresh rollback failed because a replacement instance could not be launched.";

/// How a refresh makes room for the replacement of one instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplacementWindow {
    /// The replacement is launched FIRST and the instance it replaces is taken out after,
    /// so the group holds one instance more than its desired capacity in between: the
    /// window a `MaxHealthyPercentage` above that capacity opens.
    Surge,
    /// The instance is taken out FIRST and its replacement launched after, so the group
    /// holds one instance fewer in between: what a refresh with no such ceiling does.
    InPlace,
}

/// How many of a refresh's own steps ONE replacement takes: the move the window makes room
/// with, and the move that completes it one span later (see the module docs).
///
/// So the steps a refresh of a group holding `n` instances owes are `n` times this, plus
/// the one that brings the refresh itself to a terminal status.
pub const STEPS_PER_REPLACEMENT: u32 = 2;

/// The replacement of ONE instance, while the refresh is part way through it.
#[derive(Debug, Clone)]
pub struct RefreshReplacement {
    /// The instance being replaced.
    pub replaced_instance_id: String,
    /// The replacement launched for it, once this replacement has launched one.
    pub launched_instance_id: Option<String>,
}

/// What STOPPED a refresh that was part way through a replacement.
///
/// The two calls that stop one, told apart because a rollback is itself a refresh replacing
/// the group's instances BACK: the stop that starts one is reading a refresh whose status
/// still says it was going forward, while a cancellation reads whatever the refresh is doing
/// now ([`AutoScalingState::settle_stopped_replacement`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshStop {
    /// `RollbackInstanceRefresh`, which starts the rollback.
    Rollback,
    /// `CancelInstanceRefresh`, which stops the refresh — or the rollback — where it stands.
    Cancellation,
}

/// What the SECOND of a replacement's two moves is made from: the replacement it completes,
/// the launch source a move that launches launches from, what the activity it records says
/// and the instant it is made at. WHICH way round the pair is made is the replacement's own
/// ([`RefreshReplacement::window`]).
#[derive(Debug)]
struct ReplacementMove<'a> {
    replacement: &'a RefreshReplacement,
    desired_configuration: Option<&'a DesiredConfiguration>,
    cause: &'a str,
    at: SystemTime,
}

impl StoredInstanceRefresh {
    /// The window this refresh replaces instances inside (see the module docs).
    ///
    /// The ceiling is the refresh's OWN `MaxHealthyPercentage` where it states one, and
    /// otherwise the one the group's instance maintenance policy states — the same pair of
    /// thresholds, stated for the group rather than for this refresh — so a refresh that
    /// states none runs under the window its group is configured with. A ceiling of 100
    /// percent is the desired capacity itself: it opens no room, so such a refresh replaces
    /// in place exactly as one under no ceiling at all does.
    ///
    /// The ceiling is read against the group's DESIRED capacity and nothing else: the member
    /// is "expressed as a percentage of the desired capacity of the Auto Scaling group"
    /// (`smithy_query(query="doc",shape="RefreshPreferences",member="MaxHealthyPercentage")`),
    /// so what decides the window is whether the one extra instance a replacement launches
    /// fits inside the count that percentage of the capacity admits — a group whose `MaxSize`
    /// leaves no room above that capacity still surges, because its maximum bounds the
    /// capacity a CHANGE may ask the group to hold (which the handlers refuse outside it),
    /// not the instances a refresh holds side by side while it replaces one. The one ceiling
    /// on the instances themselves is this store's own
    /// ([`StoredGroup::launch_headroom`]).
    ///
    /// A refresh under a STATED ceiling surges all the same when the FLOOR leaves it no room
    /// to dip into, and one under no stated ceiling never does: "explicitly setting
    /// MaxHealthyPercentage to 100 is not equivalent to omitting it. When MaxHealthyPercentage
    /// is explicitly set and it is mathematically impossible to replace instances while
    /// honoring both MinHealthyPercentage and MaxHealthyPercentage bounds simultaneously, Auto
    /// Scaling launches a new instance before terminating an old one (temporarily exceeding the
    /// desired capacity). When MaxHealthyPercentage is omitted, Auto Scaling terminates an
    /// instance and launches its replacement simultaneously" (that member's own
    /// documentation). `MinHealthyPercentage` "specifies the minimum percentage of the group to
    /// keep in service, healthy, and ready to use to support your workload to allow the
    /// operation to continue. The value is expressed as a percentage of the desired capacity of
    /// the Auto Scaling group" (that member's own documentation, whose default is "90 percent,
    /// or the percentage set in the instance maintenance policy for the Auto Scaling group, if
    /// defined" — resolved onto the refresh when it is recorded,
    /// [`super::refresh_preferences::effective`]). An instance cannot serve a fraction of
    /// itself, so the count that has to keep serving is that percentage of the capacity
    /// rounded UP, and a refresh under a stated ceiling may take an instance out BEFORE its
    /// replacement is in service only while the instances left behind still meet it. One
    /// in-service instance under the default floor is the case this decides: with a ceiling
    /// stated, taking it out would leave the group serving nothing, so the replacement is
    /// launched first and the instance it replaces stays in service until that replacement is
    /// in service too; with none stated the group never holds more than its desired capacity,
    /// whatever the floor.
    #[must_use]
    pub fn replacement_window(&self, group: Option<&StoredGroup>) -> ReplacementWindow {
        let stated = self
            .preferences
            .as_ref()
            .and_then(|preferences| preferences.max_healthy_percentage)
            .or_else(|| {
                group
                    .and_then(|group| group.instance_maintenance_policy.as_ref())
                    .and_then(|policy| policy.max_healthy_percentage)
            });
        // How many instances that ceiling ADMITS, which is what says whether the one extra
        // a replacement launches fits inside it: the percentage is of the group's desired
        // capacity, so a ceiling that rounds down to that capacity itself (105 percent of
        // ten instances is ten) opens no room, exactly as 100 percent opens none.
        let desired_capacity = group.map_or(0, |group| group.desired_capacity).max(0);
        let Some(ceiling) = stated else {
            // No ceiling was stated anywhere, so the default is "100 percent" of the desired
            // capacity and the two moves are made the one way that never exceeds it.
            return ReplacementWindow::InPlace;
        };
        let admitted = i64::from(desired_capacity).saturating_mul(i64::from(ceiling.max(0))) / 100;
        // And how many it HOLDS towards that capacity at this instant, which is what says
        // whether the extra one fits: a group already holding every instance the ceiling
        // admits — the group a stop left holding the surge a refresh had launched, or one an
        // unrelated capacity change left above its capacity — has no room left to launch into,
        // so the next replacement is made the way that needs none
        // ([`StoredGroup::active_instance_count`]).
        let held = i64::from(group.map_or(0, StoredGroup::active_instance_count).max(0));
        if held < admitted || self.dips_below_its_floor(desired_capacity, held) {
            ReplacementWindow::Surge
        } else {
            ReplacementWindow::InPlace
        }
    }

    /// Whether taking ONE of the `held` instances of a group configured for
    /// `desired_capacity` out of service would leave fewer serving than this refresh's floor
    /// keeps.
    ///
    /// The floor is the refresh's own `MinHealthyPercentage`, which every recorded refresh
    /// carries ([`super::refresh_preferences::effective`] resolves the request's, the group's
    /// instance maintenance policy's and the member's documented default in that order), read
    /// against the group's desired capacity exactly as the ceiling above is — while what is
    /// left serving is read off the instances the group is HOLDING, since those are the ones
    /// that would be one fewer. The count that has to keep serving is that percentage of the
    /// capacity rounded UP, because a fraction of an instance serves nothing.
    fn dips_below_its_floor(&self, desired_capacity: i32, held: i64) -> bool {
        let Some(floor) = self
            .preferences
            .as_ref()
            .and_then(|preferences| preferences.min_healthy_percentage)
        else {
            return false;
        };
        let capacity = i64::from(desired_capacity);
        // The instances left serving while one is out, against the count the floor keeps:
        // fewer than that count is a dip. Both sides are multiplied by 100 so the percentage
        // is weighed without a division — which is also what rounds the count the floor keeps
        // UP, since any remainder leaves the left side short.
        (held - 1).saturating_mul(100) < capacity.saturating_mul(i64::from(floor.clamp(0, 100)))
    }
}

impl RefreshReplacement {
    /// Which way round this replacement is BEING made, read off the move it has already made
    /// rather than from the window the refresh would start a replacement in now.
    ///
    /// A replacement that launched an instance first is a surge whatever the group holds by
    /// the time its second move falls due, and one that took an instance out first is an
    /// in-place replacement: the pair of moves is decided once, when the first of them is
    /// made ([`StoredInstanceRefresh::replacement_window`]), so the second cannot be made the
    /// other way round.
    pub(super) fn window(&self) -> ReplacementWindow {
        if self.launched_instance_id.is_some() {
            ReplacementWindow::Surge
        } else {
            ReplacementWindow::InPlace
        }
    }
}

impl AutoScalingState {
    /// Retire the one move the refresh at `index` owes at `due` while it still has an
    /// instance to replace, answering whether it had one.
    ///
    /// `false` says the refresh has replaced every instance it set out to and nothing is in
    /// flight, which is what brings it to a terminal status — the caller's own step
    /// ([`AutoScalingState::advance_instance_refreshes`]). `true` says this call retired a
    /// move of its own and left the next one due.
    pub(super) fn advance_refresh_replacement<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        index: usize,
        due: SystemTime,
    ) -> bool {
        let Some(refresh) = self.instance_refreshes.get(index) else {
            return false;
        };
        let group_name = refresh.auto_scaling_group_name.clone();
        let instance_refresh_id = refresh.instance_refresh_id.clone();
        let rolling_back = refresh.is_rolling_back();
        // A rollback launches from the group's OWN launch source — the configuration it was
        // using before the refresh started, since a desired configuration reaches the
        // group's settings only once the refresh has succeeded — while the refresh's own
        // replacements launch from the configuration it is moving the group to.
        let desired_configuration = if rolling_back {
            None
        } else {
            refresh.desired_configuration.clone()
        };
        let cause = if rolling_back {
            AutoScalingState::instance_refresh_rollback_cause(due, &instance_refresh_id)
        } else {
            AutoScalingState::instance_refresh_cause(due, &instance_refresh_id)
        };
        let starting_window = refresh.replacement_window(self.groups.get(&group_name));
        let in_flight = refresh.in_flight.clone();
        let percentage_before = refresh.percentage_complete;

        match in_flight {
            // Nothing in flight: the next instance's replacement starts with the move the
            // window makes room with.
            None => {
                // WHICH member it replaces next is what its preferences decide: one they say
                // to leave alone is not among them at all, and one they say to wait on is
                // passed over while the refresh replaces the members it may
                // ([`super::refresh_members`]).
                let instance_id = match self.next_refresh_member(index) {
                    NextRefreshMember::Member(instance_id) => instance_id,
                    NextRefreshMember::Waiting(condition) => {
                        self.wait_for_refresh_member(index, condition, due);
                        return true;
                    }
                    NextRefreshMember::None => return false,
                };
                // That member is one a lifecycle hook of the group is HOLDING: its own
                // transition has not finished and nothing but the resolution of that hold
                // moves it, so the refresh waits for the hold exactly as it waits for the
                // hold on a move it has already started
                // ([`AutoScalingState::replacement_move_is_held`]) rather than starting a
                // replacement whose moves it could not make.
                if self.instance_is_held_by_lifecycle_hook(&group_name, &instance_id) {
                    if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                        refresh.next_step_due = Some(due + INSTANCE_REFRESH_REPLACEMENT);
                    }
                    return true;
                }
                let launched = match starting_window {
                    ReplacementWindow::Surge => {
                        let Some(launched) = self.launch_refresh_replacement(
                            engine,
                            &group_name,
                            desired_configuration.as_ref(),
                            &cause,
                            due,
                        ) else {
                            self.fail_refresh(index, rolling_back, due);
                            return true;
                        };
                        self.remember_refresh_replacement(index, &launched, rolling_back);
                        Some(launched)
                    }
                    ReplacementWindow::InPlace => {
                        self.take_refresh_instance_out(
                            engine,
                            &group_name,
                            &instance_id,
                            &cause,
                            due,
                        );
                        None
                    }
                };
                if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                    // A refresh that has started replacing instances is IN PROGRESS, which
                    // is what it reports from its first move until it has none left.
                    if !rolling_back {
                        refresh.status = REFRESH_IN_PROGRESS.to_string();
                    }
                    refresh.in_flight = Some(RefreshReplacement {
                        replaced_instance_id: instance_id,
                        launched_instance_id: launched,
                    });
                    refresh.next_step_due = Some(due + INSTANCE_REFRESH_REPLACEMENT);
                }
                true
            }
            // The instance that move started reaches its own steady state over the span
            // before the replacement's second move: the launch comes into service, the
            // termination leaves the group. Unless a lifecycle hook of the group is HOLDING
            // it there: a launch waiting at an `autoscaling:EC2_INSTANCE_LAUNCHING` hook has
            // not come into service and a termination waiting at an
            // `autoscaling:EC2_INSTANCE_TERMINATING` hook has not left, so the refresh waits
            // for that hold to resolve — the instance its second move is for stays exactly
            // where it is, which is what keeps the member a surge is replacing in service
            // until its replacement serves
            // ([`AutoScalingState::replacement_move_is_held`]).
            Some(replacement) if self.replacement_move_is_held(&group_name, &replacement) => {
                if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                    refresh.next_step_due = Some(due + INSTANCE_REFRESH_REPLACEMENT);
                }
                true
            }
            // And the second move completes the replacement, which is the progress a
            // reader sees.
            Some(replacement) => {
                if !self.complete_refresh_replacement(
                    engine,
                    index,
                    &ReplacementMove {
                        replacement: &replacement,
                        desired_configuration: desired_configuration.as_ref(),
                        cause: &cause,
                        at: due,
                    },
                ) {
                    self.fail_refresh(index, rolling_back, due);
                    return true;
                }
                // The replacement this step launched came into service over the refresh's
                // own span, and only once it is in service does the refresh's warmup start
                // running: "a time period, in seconds, during which an instance refresh
                // waits before moving on to replacing the next instance after a new
                // instance enters the `InService` state"
                // ([`StoredInstanceRefresh::instance_warmup`]). So the next move — the next
                // replacement's first, or this refresh's own completion once none is left —
                // comes due at the end of that wait, plus the delay the refresh holds for
                // where this replacement's progress reached a checkpoint it runs under
                // ([`StoredInstanceRefresh::checkpoint_hold`]); a rollback replaces the
                // refresh's own replacements back rather than making progress through it, so
                // it passes no checkpoint.
                let mut progressed_to = None;
                if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                    let warmup = refresh.instance_warmup();
                    let checkpoint_hold = if rolling_back {
                        std::time::Duration::ZERO
                    } else {
                        progressed_to = Some(refresh.percentage_complete);
                        refresh.checkpoint_hold(percentage_before, refresh.percentage_complete)
                    };
                    refresh.next_step_due =
                        Some(due + INSTANCE_REFRESH_REPLACEMENT + warmup + checkpoint_hold);
                }
                // A checkpoint the refresh HELD at is also one it ANNOUNCES: the delay exists
                // for work outside this service to be done in, so the step that reached the
                // threshold goes onto the account's default event bus at the instant it
                // reached it ([`super::refresh_checkpoint_events`]). The hold above and the
                // announcement read the same threshold, so a refresh cannot wait at a
                // checkpoint it never announced.
                if let Some(progressed_to) = progressed_to {
                    self.announce_refresh_checkpoint(index, percentage_before, progressed_to, due);
                }
                true
            }
        }
    }

    /// Make the SECOND of a replacement's two moves and record the replacement it
    /// completed, answering whether the move could be made.    ///
    /// `false` says Amazon EC2 could not place the replacement this move had to launch,
    /// which is a launch failure the caller ends the refresh on ([`Self::fail_refresh`]).
    /// The move itself is the other half of the window's pair: a surge takes the instance
    /// its replacement already stands in for out of service, and an in-place replacement
    /// launches the replacement for the instance it already took out.
    fn complete_refresh_replacement<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        index: usize,
        second: &ReplacementMove<'_>,
    ) -> bool {
        let Some(refresh) = self.instance_refreshes.get(index) else {
            return true;
        };
        let rolling_back = refresh.is_rolling_back();
        let group_name = refresh.auto_scaling_group_name.clone();
        let replaced_instance_id = second.replacement.replaced_instance_id.clone();
        match second.replacement.window() {
            ReplacementWindow::Surge => {
                self.take_refresh_instance_out(
                    engine,
                    &group_name,
                    &replaced_instance_id,
                    second.cause,
                    second.at,
                );
            }
            ReplacementWindow::InPlace => {
                // The replacement for the instance this refresh took out is launched only
                // while the group is still SHORT of the capacity it is configured for: a
                // convergence of its own (an unrelated capacity change, a health check's
                // replacement) may have filled that gap while the replacement was in
                // flight, and the capacity is met either way — so the refresh records the
                // replacement rather than launching a second instance for capacity the
                // group already holds. The instance it set out to replace is gone whichever
                // happened, so there is nothing left for the refresh to do for it and
                // leaving it pending would be a step no later pass could ever retire.
                let short = self
                    .groups
                    .get(&group_name)
                    .is_some_and(|group| group.launches_needed(group.desired_capacity) > 0);
                if short {
                    let Some(launched) = self.launch_refresh_replacement(
                        engine,
                        &group_name,
                        second.desired_configuration,
                        second.cause,
                        second.at,
                    ) else {
                        return false;
                    };
                    self.remember_refresh_replacement(index, &launched, rolling_back);
                }
            }
        }
        self.record_completed_replacement(index, &replaced_instance_id, rolling_back);
        true
    }

    /// Remember that the refresh at `index` LAUNCHED `instance_id` as a replacement.
    ///
    /// Recorded as soon as the instance exists, which is what makes
    /// [`StoredInstanceRefresh::replaced_instance_ids`] the whole of what the refresh added
    /// to the group at every instant: a rollback asked for while a replacement is still in
    /// flight replaces that instance back like any other. A ROLLBACK's own launches are not
    /// among them — they put the group back rather than moving it on, so nothing replaces
    /// them back in turn.
    fn remember_refresh_replacement(
        &mut self,
        index: usize,
        instance_id: &str,
        rolling_back: bool,
    ) {
        if rolling_back {
            return;
        }
        if let Some(refresh) = self.instance_refreshes.get_mut(index) {
            refresh.replaced_instance_ids.push(instance_id.to_string());
        }
    }

    /// Record a replacement the refresh at `index` has COMPLETED: the instance it replaced
    /// is no longer pending, and the progress that makes is what a reader sees.
    fn record_completed_replacement(
        &mut self,
        index: usize,
        replaced_instance_id: &str,
        rolling_back: bool,
    ) {
        let Some(refresh) = self.instance_refreshes.get_mut(index) else {
            return;
        };
        refresh.in_flight = None;
        refresh
            .pending_instance_ids
            .retain(|instance_id| instance_id != replaced_instance_id);
        let outstanding = i32::try_from(refresh.pending_instance_ids.len()).unwrap_or(i32::MAX);
        if rolling_back {
            // The instances the refresh never got to "don't need to be replaced as part
            // of the rollback" (smithy_query(query="doc",shape="InstanceRefresh",
            // member="InstancesToUpdate")), so what is left to update is what it was
            // when the rollback started; what comes down is the progress the refresh had
            // made, one replaced-back instance at a time.
            refresh.percentage_complete = if refresh.instances_at_start > 0 {
                (outstanding.saturating_mul(100) / refresh.instances_at_start).clamp(0, 100)
            } else {
                0
            };
        } else {
            refresh.instances_to_update = outstanding;
            let replaced = (refresh.instances_at_start - outstanding).max(0);
            refresh.percentage_complete = if refresh.instances_at_start > 0 {
                (replaced.saturating_mul(100) / refresh.instances_at_start).clamp(0, 100)
            } else {
                100
            };
        }
    }

    /// End the refresh at `index` because Amazon EC2 could not place a replacement for it.
    ///
    /// The model documents that "an instance refresh might fail for several reasons, such
    /// as EC2 launch failures", so the instance stays pending, unreplaced, and the refresh
    /// fails rather than reporting progress nothing made.
    fn fail_refresh(&mut self, index: usize, rolling_back: bool, due: SystemTime) {
        let Some(refresh) = self.instance_refreshes.get_mut(index) else {
            return;
        };
        refresh.in_flight = None;
        refresh.status = if rolling_back {
            REFRESH_ROLLBACK_FAILED.to_string()
        } else {
            REFRESH_FAILED.to_string()
        };
        refresh.status_reason = Some(
            if rolling_back {
                UNLAUNCHABLE_ROLLBACK_REPLACEMENT_REASON
            } else {
                UNLAUNCHABLE_REPLACEMENT_REASON
            }
            .to_string(),
        );
        refresh.end_time = Some(due);
        refresh.next_step_due = None;
    }

    /// Launch ONE replacement into `group_name`, from the configuration
    /// `desired_configuration` names or the group's own launch source, recording the
    /// activity the launch produces under `cause`.
    ///
    /// Answers the id of the instance it launched, and `None` for a launch Amazon EC2 could
    /// not place — which records the failed launch instead.
    pub(super) fn launch_refresh_replacement<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        group_name: &str,
        desired_configuration: Option<&DesiredConfiguration>,
        cause: &str,
        now: SystemTime,
    ) -> Option<String> {
        let arn = self.groups.get(group_name).map(|group| group.arn.clone())?;
        // The replacement is an instance coming INTO service, so it settles at the launch
        // span ([`LAUNCH_TRANSITION`]).
        let launch_due = now + LAUNCH_TRANSITION;
        let launch = self.launch_into_group(
            engine,
            &GroupLaunch {
                group_name,
                count: 1,
                launched_at: now,
                due: launch_due,
                desired_configuration,
                destination: LaunchDestination::Group,
                // A replacement places across the whole of the group's own configuration.
                placement: None,
            },
        );
        let launched_ids = launch.launched_ids.clone();
        let unplaced_message = launch.unplaced_message(UNPLACED_INSTANCE_MESSAGE);
        let unplaced_status_code = launch.unplaced_status_code();
        let unplaced_steps = launch.unplaced_steps(&unplaced_message);
        for launched_id in &launched_ids {
            self.record_instance_lifecycle_change(
                engine,
                &InstanceLifecycleChange {
                    kind: InstanceLifecycle::Launched,
                    group_name,
                    group_arn: &arn,
                    instance_id: launched_id,
                    cause,
                    start_time: now,
                    due: launch_due,
                },
            );
        }
        for (instance_id, description) in unplaced_steps {
            self.record_failed_lifecycle_step(
                engine,
                &FailedLifecycleStep {
                    kind: InstanceLifecycle::Launched,
                    group_name,
                    group_arn: &arn,
                    instance_id: instance_id.as_deref(),
                    description,
                    status_message: unplaced_message.clone(),
                    status_code: unplaced_status_code,
                    cause,
                    at: now,
                },
            );
        }
        launched_ids.first().cloned()
    }

    /// Take ONE instance of `group_name` out of service because a refresh is replacing it,
    /// recording the activity that produces under `cause`.
    ///
    /// The instance leaves through the one path a member of a group leaves it by: it is
    /// reported `Terminating` until its span is due, the Amazon EC2 instance is shut down
    /// where it lives, and a termination hook of the group holds it exactly as it holds
    /// every other termination ([`AutoScalingState::terminate_group_instances`]).
    pub(super) fn take_refresh_instance_out<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        group_name: &str,
        instance_id: &str,
        cause: &str,
        now: SystemTime,
    ) {
        let Some(arn) = self.groups.get(group_name).map(|group| group.arn.clone()) else {
            return;
        };
        let due = now + MEMBER_TERMINATION;
        let replaced = [instance_id.to_string()];
        self.terminate_group_instances(engine, group_name, &replaced, now, due);
        self.record_instance_lifecycle_change(
            engine,
            &InstanceLifecycleChange {
                kind: InstanceLifecycle::Terminated,
                group_name,
                group_arn: &arn,
                instance_id,
                cause,
                start_time: now,
                due,
            },
        );
    }

    /// Whether a lifecycle hook of `group_name` is still HOLDING the instance the first move
    /// of `replacement` moved.
    ///
    /// The move a replacement starts is not over while a hook of the group is in front of it:
    /// an instance held at a launching hook's wait state has not come into service and one
    /// held at a terminating hook's has not left the group, and both are what the hold is for
    /// — "a user data script that runs while an instance is in a wait state due to a lifecycle
    /// hook … If you finish before the timeout period ends, send a callback by using the
    /// CompleteLifecycleAction API call"
    /// (`smithy_query(query="operation",operation="CompleteLifecycleAction")`). WHICH instance
    /// that move moved follows from the window the replacement is made inside: a surge
    /// launched one, and an in-place replacement took one out
    /// ([`RefreshReplacement::launched_instance_id`]).
    fn replacement_move_is_held(&self, group_name: &str, replacement: &RefreshReplacement) -> bool {
        let moved = replacement
            .launched_instance_id
            .as_ref()
            .unwrap_or(&replacement.replaced_instance_id);
        self.instance_is_held_by_lifecycle_hook(group_name, moved)
    }

    /// Whether a lifecycle hook of `group_name` is holding `instance_id` at this instant.
    ///
    /// The ONE reading of "this instance is waiting at a hook" the refresh driver makes, for
    /// every step that would move an instance: a hold ends when the client passes its token
    /// back or when the hook's own deadline runs out, so a refresh — and the stop of one —
    /// waits for it rather than moving the instance out from under it.
    pub(super) fn instance_is_held_by_lifecycle_hook(
        &self,
        group_name: &str,
        instance_id: &str,
    ) -> bool {
        self.groups.get(group_name).is_some_and(|group| {
            group.instances.iter().any(|instance| {
                instance.instance_id == *instance_id && instance.is_held_by_lifecycle_hook()
            })
        })
    }

    /// Finish the replacement a refresh was part way through when it was STOPPED — rolled
    /// back or cancelled — so what stopped it leaves the group holding exactly the capacity
    /// it is configured for rather than the gap, or the surge, that replacement had opened.
    ///
    /// A refresh replacing IN PLACE has already taken an instance out, and the replacement
    /// it owed for it has not been launched yet, so the launch is made here. WHICH launch
    /// source it comes from is the one every other launch of this module reads: the
    /// configuration the refresh is moving the group to, and the group's own — the one a
    /// rollback restores — while the refresh is being rolled back. A cancellation finds that
    /// out from the refresh's own status, because `CancelInstanceRefresh` "cancels an
    /// instance refresh OR ROLLBACK that is in progress"
    /// ([`StoredInstanceRefresh::is_cancellable`]), so cancelling a rollback mid-replacement
    /// finishes the replacement THAT rollback was making.
    ///
    /// A refresh replacing with a SURGE has already launched its replacement while the
    /// instance it stands in for is still in service, so that instance is capacity the group
    /// holds TWICE. A cancellation completes the replacement, taking the older of the two
    /// out; a rollback is putting the group back, so it takes the SURGE out instead — the
    /// instance the refresh was replacing simply stays, and the replacement the refresh had
    /// launched stops being one of its own
    /// ([`StoredInstanceRefresh::replaced_instance_ids`]), since a rollback that replaced it
    /// back would launch a third instance for capacity the group already holds.
    ///
    /// Neither of those happens while a lifecycle hook is HOLDING the move that replacement
    /// started: a held instance is moved by nothing but the resolution of its own hold, so a
    /// stop that finds one leaves both instances exactly where they stand — the surge is not
    /// taken back out and the member it stands in for is not taken out either — and the hold
    /// stays the client's to complete.
    ///
    /// Leaves the refresh's next due instant alone: WHEN the stop itself completes is the
    /// caller's own ([`AutoScalingState::cancel_instance_refresh`],
    /// [`AutoScalingState::roll_back_instance_refresh`]).
    pub(super) fn settle_stopped_replacement<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        index: usize,
        stop: RefreshStop,
        now: SystemTime,
    ) {
        let Some(refresh) = self.instance_refreshes.get(index) else {
            return;
        };
        let Some(replacement) = refresh.in_flight.clone() else {
            return;
        };
        let instance_refresh_id = refresh.instance_refresh_id.clone();
        let group_name = refresh.auto_scaling_group_name.clone();
        // Whether what is being stopped is replacing the group's instances BACK: the stop
        // that starts a rollback is one (its status has not been written yet), and so is a
        // cancellation of a rollback already under way.
        let rolling_back = stop == RefreshStop::Rollback || refresh.is_rolling_back();
        // A rollback launches from the group's OWN launch source — the configuration it was
        // using before the refresh started — while the refresh's own replacements launch
        // from the configuration it is moving the group to.
        let desired_configuration = if rolling_back {
            None
        } else {
            refresh.desired_configuration.clone()
        };
        let cause = if rolling_back {
            AutoScalingState::instance_refresh_rollback_cause(now, &instance_refresh_id)
        } else {
            AutoScalingState::instance_refresh_cause(now, &instance_refresh_id)
        };
        // A replacement whose own move a lifecycle hook is still HOLDING is not one a stop can
        // act on, whichever stop it is: the instance the refresh launched has not come into
        // service and the one it was replacing has not left, and nothing but the hold's own
        // resolution moves either — "if you finish before the timeout period ends, send a
        // callback by using the CompleteLifecycleAction API call"
        // ([`AutoScalingState::replacement_move_is_held`]). So neither finishing the
        // replacement nor taking its surge back out happens here: the stop leaves both
        // instances exactly where they are, the hold stays the client's to complete, and the
        // capacity the group then holds twice is what its own convergence settles.
        if self.replacement_move_is_held(&group_name, &replacement) {
            if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                refresh.in_flight = None;
            }
            return;
        }
        if stop == RefreshStop::Rollback {
            if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                refresh.in_flight = None;
            }
            if replacement.window() == ReplacementWindow::Surge {
                // The surge goes back out, and the refresh stops counting it among the
                // replacements it made, so nothing replaces it back in turn.
                let Some(launched) = replacement.launched_instance_id.clone() else {
                    return;
                };
                if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                    refresh
                        .replaced_instance_ids
                        .retain(|instance_id| *instance_id != launched);
                }
                self.take_refresh_instance_out(engine, &group_name, &launched, &cause, now);
                return;
            }
            // The gap the replacement left is filled from the group's own launch source —
            // and only while the group is still short of its capacity, for the reason
            // [`Self::complete_refresh_replacement`] states.
            let short = self
                .groups
                .get(&group_name)
                .is_some_and(|group| group.launches_needed(group.desired_capacity) > 0);
            if short {
                self.launch_refresh_replacement(engine, &group_name, None, &cause, now);
            }
            return;
        }
        if !self.complete_refresh_replacement(
            engine,
            index,
            &ReplacementMove {
                replacement: &replacement,
                desired_configuration: desired_configuration.as_ref(),
                cause: &cause,
                at: now,
            },
        ) {
            // A replacement Amazon EC2 could not place leaves nothing in flight either: the
            // instance it was for stays pending, unreplaced, and the refresh stops where it
            // stands.
            if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                refresh.in_flight = None;
            }
        }
    }
}
