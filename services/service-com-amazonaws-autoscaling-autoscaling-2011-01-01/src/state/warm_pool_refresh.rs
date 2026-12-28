// SPDX-License-Identifier: CC0-1.0

//! The WARM POOL half of an instance refresh.
//!
//! # The rule this module implements
//!
//! A group's warm pool holds instances of that group — the model spells the warmed states in
//! the SAME `LifecycleState` value set as `InService` ([`super::warm_pools`]) — so an
//! instance refresh of such a group replaces them too, and the refresh reports the two pools
//! APART: "reports progress on replacing instances in an Auto Scaling group that has a warm
//! pool. This includes separate details for instances in the warm pool and instances in the
//! Auto Scaling group (the live pool)"
//! (`smithy_query(query="shape",shape="InstanceRefreshProgressDetails")`), one half
//! "report[ing] progress on replacing instances that are in the Auto Scaling group" and the
//! other "progress on replacing instances that are in the warm pool".
//!
//! The two halves are replaced IN ORDER: the instances serving the workload come first, and
//! the pool's own are replaced once the live pool is done — so a caller polling the refresh
//! sees the warm pool's progress begin only after the group's own instances have all been
//! replaced. That is the order this module keeps: the refresh takes its warm-pool step only
//! when nothing is left of the group's own members to replace
//! ([`AutoScalingState::advance_warm_pool_refresh`]).
//!
//! # One replacement
//!
//! Replacing a pooled instance is taking it out of the pool: the instance is reported
//! `Warmed:Terminating` and shut down where it lives, and the pool — which "launches and
//! maintains" the size it is configured for ([`super::warm_pools`]) — prepares a fresh
//! instance in its place on its own clock. So this module makes ONE move per instance, a
//! refresh span apart ([`super::INSTANCE_REFRESH_REPLACEMENT`]), and the replacement itself
//! is the pool's own convergence, exactly as an in-place live replacement leaves the launch
//! to the group's.

use std::time::SystemTime;

use super::{
    warm_pools::{warm_pool_termination_description, WARMED_TERMINATING},
    ActivityMilestone, ActivityRecord, AutoScalingState, StoredGroup, StoredInstance,
    WarmPoolRefreshProgress, INSTANCE_REFRESH_REPLACEMENT, LIFECYCLE_TRANSITION,
};

/// The instances of `group`'s warm pool an instance refresh SETS OUT to replace: every one
/// the pool still holds that is not already on its way out of it.
///
/// A pooled instance is in no class a refresh's preferences govern — `StandbyInstances` and
/// `ScaleInProtectedInstances` are about members of the group itself
/// ([`super::refresh_members`]) — so the selection is the pool's whole depth at the instant
/// the refresh starts, in the order the pool holds them, which is launch order.
pub fn warm_pool_members_to_replace(group: &StoredGroup) -> impl Iterator<Item = &StoredInstance> {
    group
        .warm_pool_instances()
        .iter()
        .filter(|instance| instance.lifecycle_state != WARMED_TERMINATING)
}

impl WarmPoolRefreshProgress {
    /// What a refresh of `group` records about the warm pool it is about to replace: the
    /// instances it sets out to replace there, and the progress it starts from.
    ///
    /// `None` for a group with no warm pool, which has no second pool to replace and reports
    /// no `ProgressDetails` at all.
    pub fn starting(group: &StoredGroup) -> Option<Self> {
        group.warm_pool.as_ref()?;
        let pending_instance_ids: Vec<String> = warm_pool_members_to_replace(group)
            .map(|instance| instance.instance_id.clone())
            .collect();
        let instances_at_start = i32::try_from(pending_instance_ids.len()).unwrap_or(i32::MAX);
        Some(Self {
            instances_at_start,
            pending_instance_ids,
            // Nothing of the pool has been replaced yet — and a pool that was holding nothing
            // when the refresh started has nothing to replace, so its progress is complete
            // from the outset, the way a refresh with no instance to replace reports itself.
            percentage_complete: if instances_at_start > 0 { 0 } else { 100 },
            instances_to_update: instances_at_start,
        })
    }

    /// Record that the instance `instance_id` of the pool has been replaced: it is no longer
    /// pending, and the progress that makes is what a reader sees.
    ///
    /// The same arithmetic the live pool's progress is kept by
    /// ([`AutoScalingState::advance_instance_refreshes`]): the percentage is the share of what
    /// the refresh set out to replace that it has replaced, and what is left to update is what
    /// it still has pending.
    fn replaced(&mut self, instance_id: &str) {
        self.pending_instance_ids
            .retain(|pending| pending != instance_id);
        let outstanding = i32::try_from(self.pending_instance_ids.len()).unwrap_or(i32::MAX);
        self.instances_to_update = outstanding;
        let replaced = (self.instances_at_start - outstanding).max(0);
        self.percentage_complete = if self.instances_at_start > 0 {
            (replaced.saturating_mul(100) / self.instances_at_start).clamp(0, 100)
        } else {
            100
        };
    }
}

impl AutoScalingState {
    /// Take the one warm-pool step the refresh at `index` owes at `due`, answering whether it
    /// had one.
    ///
    /// `false` says the refresh has replaced every instance of the pool it set out to — or
    /// that it has no warm pool to replace at all — which is what lets the caller bring it to
    /// a terminal status. `true` says this call replaced one and left the next step due.
    ///
    /// Reached only once the group's OWN members are done (see the module docs), so the
    /// warm pool's progress begins after the live pool's is complete. A ROLLBACK takes no
    /// warm-pool step: it replaces back the instances the refresh ADDED to the group, and the
    /// pool prepared the instances it holds itself.
    pub(super) fn advance_warm_pool_refresh<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        index: usize,
        due: SystemTime,
    ) -> bool {
        let Some(refresh) = self.instance_refreshes.get(index) else {
            return false;
        };
        if refresh.is_rolling_back() {
            return false;
        }
        let group_name = refresh.auto_scaling_group_name.clone();
        let instance_refresh_id = refresh.instance_refresh_id.clone();
        let Some(warm_pool) = refresh.warm_pool.as_ref() else {
            return false;
        };
        // The instance of the pool this step replaces: the first one it has left that the pool
        // still holds and is not already taking out. An id the pool no longer holds is one
        // there is nothing left to do for, so it is retired without a termination.
        let Some(instance_id) = warm_pool.pending_instance_ids.first().cloned() else {
            return false;
        };
        let holds = self.groups.get(&group_name).is_some_and(|group| {
            warm_pool_members_to_replace(group)
                .any(|instance| instance.instance_id == instance_id)
        });
        if holds {
            // Out of the pool and shut down where it lives, exactly as the pool's own resize
            // takes a surplus instance out ([`super::warm_pools`]): the pool is then short of
            // the instance that went, which is what owes its replacement — prepared by the
            // pool's own convergence, on the pool's own clock.
            let settles_at = due + LIFECYCLE_TRANSITION;
            let arn = self
                .groups
                .get(&group_name)
                .map(|group| group.arn.clone())
                .unwrap_or_default();
            if let Some(pool) = self
                .groups
                .get_mut(&group_name)
                .and_then(|group| group.warm_pool.as_mut())
            {
                for instance in &mut pool.instances {
                    if instance.instance_id == instance_id {
                        instance.lifecycle_state = WARMED_TERMINATING.to_string();
                        instance.transition_due = Some(settles_at);
                    }
                }
            }
            super::ec2_instances::terminate(engine, std::slice::from_ref(&instance_id), due);
            // Recorded under the refresh's own cause, the way every replacement it makes is,
            // and described as what it did: a termination of an instance in the warm pool.
            let cause = Self::instance_refresh_cause(due, &instance_refresh_id);
            self.record_activity(
                engine,
                &ActivityRecord {
                    group_name: &group_name,
                    group_arn: &arn,
                    description: warm_pool_termination_description(&instance_id),
                    cause,
                    start_time: due,
                    completes_at: Some(settles_at),
                    milestone: ActivityMilestone::InProgress,
                    instance_id: Some(&instance_id),
                },
            );
        }
        if let Some(warm_pool) = self
            .instance_refreshes
            .get_mut(index)
            .and_then(|refresh| refresh.warm_pool.as_mut())
        {
            warm_pool.replaced(&instance_id);
        }
        if let Some(refresh) = self.instance_refreshes.get_mut(index) {
            refresh.next_step_due = Some(due + INSTANCE_REFRESH_REPLACEMENT);
        }
        true
    }
}
