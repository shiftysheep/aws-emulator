// SPDX-License-Identifier: CC0-1.0

//! How the store PROGRESSES an instance refresh: the refreshes it holds for a group, the ones a
//! caller cancels or rolls back, and the step each of them takes as the clock makes one due.
//!
//! One concern of [`super::AutoScalingState`], kept beside the rest of the store rather than in it:
//! every member here is about the refresh log ([`super::AutoScalingState::instance_refreshes`]) —
//! which refresh of a group is the active one, what a cancel and a rollback do to it, why a
//! rollback is refused, and how a refresh advances. The capacity changes a refresh asks the group
//! for are the store's own ([`super::AutoScalingState::apply_capacity`] and the members beside it),
//! so this module calls them rather than restating them.
//!
//! Moved here unchanged from `state.rs`, which the group's own collections and capacity arithmetic
//! keep.

use super::*;

impl AutoScalingState {
    /// Store one instance refresh under a freshly minted id and answer that id,
    /// keeping the log bounded.
    ///
    /// The ONE writer of [`Self::instance_refreshes`], so every refresh's id comes
    /// from one minter and [`MAX_RETAINED_INSTANCE_REFRESHES`] is applied in one
    /// place: `instance_refresh_id` on the way in is ignored.
    pub fn push_instance_refresh(&mut self, refresh: StoredInstanceRefresh) -> String {
        let instance_refresh_id = self.mint_resource_id();
        self.instance_refreshes.push(StoredInstanceRefresh {
            instance_refresh_id: instance_refresh_id.clone(),
            ..refresh
        });
        // Keep the log bounded: the oldest refresh is the first to go.
        if self.instance_refreshes.len() > MAX_RETAINED_INSTANCE_REFRESHES {
            let excess = self.instance_refreshes.len() - MAX_RETAINED_INSTANCE_REFRESHES;
            self.instance_refreshes.drain(..excess);
        }
        instance_refresh_id
    }

    /// The group's ACTIVE instance refresh, if it has one: the one still running.
    pub fn active_instance_refresh(&self, group_name: &str) -> Option<&StoredInstanceRefresh> {
        self.instance_refreshes
            .iter()
            .find(|refresh| refresh.auto_scaling_group_name == group_name && refresh.is_active())
    }

    /// Cancel the group's in-progress instance refresh at `now`, answering the id of
    /// the refresh the cancellation acted on, or `None` when the group has none in
    /// progress.
    ///
    /// A cancellation starts no further replacement and rolls none back, so the
    /// progress the refresh had already made stands: it moves to `Cancelling` and the
    /// clock brings it to `Cancelled` ([`INSTANCE_REFRESH_CANCELLATION`]). The replacement
    /// it was part way through is FINISHED rather than abandoned, so the group is left
    /// holding the capacity it is configured for ([`refresh_plan`]) — and a cancellation of
    /// a ROLLBACK finishes the replacement that rollback was part way through, from the
    /// launch source the rollback was restoring. With
    /// `wait_for_transitioning_instances`, the cancellation is owed only once the group's
    /// in-flight launches and terminations have themselves settled; without it, the
    /// cancellation does not wait for them.
    pub fn cancel_instance_refresh<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        group_name: &str,
        wait_for_transitioning_instances: bool,
        now: SystemTime,
    ) -> Option<String> {
        let index = self.instance_refreshes.iter().position(|refresh| {
            refresh.auto_scaling_group_name == group_name && refresh.is_cancellable()
        })?;
        // Before the in-flight launches and terminations are counted below, so the
        // cancellation of a refresh that waits for them waits for this one too. The refresh
        // being cancelled may itself be a ROLLBACK — "cancels an instance refresh or
        // rollback that is in progress" ([`StoredInstanceRefresh::is_cancellable`]) — which
        // the settling reads off the refresh's own status, so the replacement it finishes is
        // made from the launch source that refresh was replacing from.
        self.settle_stopped_replacement(engine, index, RefreshStop::Cancellation, now);
        // The in-flight launches and terminations of the group: the instances whose
        // transient lifecycle state has not come due yet.
        let in_flight_settled = if wait_for_transitioning_instances {
            self.groups
                .get(group_name)
                .into_iter()
                .flat_map(|group| group.instances.iter())
                .filter_map(|instance| instance.transition_due)
                .chain([now])
                .max()
                .unwrap_or(now)
        } else {
            now
        };
        let refresh = self.instance_refreshes.get_mut(index)?;
        refresh.status = REFRESH_CANCELLING.to_string();
        // Why the refresh is in the status it now reports: a caller asked for the
        // cancellation, which is the only thing that cancels one
        // ([`CANCELLED_BY_USER_STATUS_REASON`]). It is written as the cancellation is asked
        // for, so the explanation is there for a reader of the refresh while it is
        // `Cancelling` and once the clock has left it `Cancelled`.
        refresh.status_reason = Some(CANCELLED_BY_USER_STATUS_REASON.to_string());
        refresh.next_step_due = Some(in_flight_settled + INSTANCE_REFRESH_CANCELLATION);
        Some(refresh.instance_refresh_id.clone())
    }

    /// Start the rollback of the group's instance refresh at `now`, answering the id of
    /// the refresh the rollback acts on.
    ///
    /// A rollback "cancels an instance refresh that is in progress and rolls back any
    /// changes that it made": the replacements the refresh had made are themselves
    /// replaced, from the group's own launch source — the configuration it was using
    /// before the refresh started, since a refresh's desired configuration reaches the
    /// group only once that refresh has succeeded. The replacements are owed by the
    /// clock, one per [`INSTANCE_REFRESH_REPLACEMENT`], exactly as the refresh's own
    /// were ([`Self::advance_instance_refreshes`]).
    ///
    /// A rollback already under way is the one this call finds: it answers that
    /// refresh's id and restarts nothing, so asking twice replaces no instance twice.
    pub fn roll_back_instance_refresh<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        group_name: &str,
        now: SystemTime,
    ) -> Result<String, RollbackRefusal> {
        if let Some(refresh) = self
            .instance_refreshes
            .iter()
            .find(|refresh| refresh.auto_scaling_group_name == group_name && refresh.is_rolling_back())
        {
            return Ok(refresh.instance_refresh_id.clone());
        }
        // Whether the GROUP's own configuration can be rolled back to at all is answered
        // BEFORE the question of whether there is a refresh to roll back: a group whose
        // launch template version floats pins no version to go back TO, so no refresh of
        // it could ever be reversed, whichever one a caller asks about.
        if let Some(reason) = self.group_rollback_refusal_reason(engine, group_name) {
            return Err(RollbackRefusal::Irreversible(reason));
        }
        // The refresh a rollback acts on: one still replacing instances, or one waiting
        // out the bake time it runs under — the two statuses the sentence this operation
        // refuses a group with nothing to roll back with names.
        let Some(index) = self.instance_refreshes.iter().position(|refresh| {
            refresh.auto_scaling_group_name == group_name
                && (refresh.is_in_progress() || refresh.is_baking())
        }) else {
            return Err(RollbackRefusal::NoneInProgress);
        };
        if let Some(reason) = self.irreversible_reason(engine, group_name, index) {
            return Err(RollbackRefusal::Irreversible(reason));
        }

        // The replacement the refresh was part way through when the rollback arrived is
        // settled FIRST, so what the rollback then has to replace back is read off a group
        // holding exactly the capacity it is configured for: the gap an in-place replacement
        // had opened is filled, and the surge another had launched is taken back out and is
        // no longer one of the refresh's own replacements ([`refresh_plan`]).
        self.settle_stopped_replacement(engine, index, RefreshStop::Rollback, now);

        // What the rollback has to replace back: the replacements the refresh made that
        // the group still holds. One the group has since lost is not replaced again —
        // the rollback restores the configuration, not a capacity change somebody else
        // made.
        let held: Vec<String> = self
            .groups
            .get(group_name)
            .into_iter()
            .flat_map(StoredGroup::active_instances)
            .map(|instance| instance.instance_id.clone())
            .collect();
        let Some(refresh) = self.instance_refreshes.get_mut(index) else {
            return Err(RollbackRefusal::NoneInProgress);
        };
        refresh.pending_instance_ids = refresh
            .replaced_instance_ids
            .iter()
            .filter(|instance_id| held.contains(instance_id))
            .cloned()
            .collect();
        refresh.rollback = Some(StoredRollback {
            reason: MANUAL_ROLLBACK_REASON.to_string(),
            start_time: now,
            percentage_complete_on_rollback: refresh.percentage_complete,
            instances_to_update_on_rollback: refresh.instances_to_update,
        });
        refresh.status = REFRESH_ROLLBACK_IN_PROGRESS.to_string();
        refresh.next_step_due = Some(now + INSTANCE_REFRESH_REPLACEMENT);
        Ok(refresh.instance_refresh_id.clone())
    }

    /// Why the refresh at `index` cannot be rolled back, when it cannot: the sentence
    /// the refusal carries, or `None` for a refresh a rollback can reverse.
    ///
    /// The situation this answers is the refresh's OWN: "a desired configuration was not
    /// found" (`smithy_query(query="shape",shape="IrreversibleInstanceRefreshFault")`) —
    /// without one the refresh changed nothing to go back from. The two situations that are
    /// facts of the GROUP's launch source instead are
    /// [`Self::group_rollback_refusal_reason`], which the rollback answers ahead of this.
    fn irreversible_reason<Eng: Send + Sync + 'static>(
        &self,
        engine: &Eng,
        group_name: &str,
        index: usize,
    ) -> Option<String> {
        let refresh = self.instance_refreshes.get(index)?;
        if refresh.desired_configuration.is_none() {
            return Some(ROLLBACK_WITHOUT_DESIRED_CONFIGURATION_MESSAGE.to_string());
        }
        self.group_rollback_refusal_reason(engine, group_name)
    }

    /// Why no refresh of `group_name` could be rolled back, when none could: the
    /// situations that are facts of the GROUP's own launch source rather than of any one
    /// refresh.
    ///
    /// "An incompatible launch template (uses a Systems Manager parameter instead of an
    /// AMI ID) or launch template version (`$Latest` or `$Default`) is present on the Auto
    /// Scaling group" (`smithy_query(query="shape",shape="IrreversibleInstanceRefreshFault")`):
    /// neither pins a configuration a rollback could go back to, whichever refresh is asked
    /// about — which is why a rollback is refused for them before the group is even looked
    /// at for a refresh in progress.
    fn group_rollback_refusal_reason<Eng: Send + Sync + 'static>(
        &self,
        engine: &Eng,
        group_name: &str,
    ) -> Option<String> {
        let group = self.groups.get(group_name)?;
        let specification = launch_template_of(
            group.launch_template.as_ref(),
            group.mixed_instances_policy.as_ref(),
        )?;
        let version = specification
            .version
            .as_deref()
            .unwrap_or(LAUNCH_TEMPLATE_VERSION_DEFAULT);
        if version == LAUNCH_TEMPLATE_VERSION_DEFAULT || version == LAUNCH_TEMPLATE_VERSION_LATEST {
            return Some(FLOATING_LAUNCH_TEMPLATE_VERSION_MESSAGE.to_string());
        }
        // What the template's own version says the instances run, from the account's
        // Amazon EC2 store: an image named through a Systems Manager parameter is not an
        // AMI id, so the image the group was running before the refresh is not pinned
        // either.
        ec2_instances::resolves_image_through_ssm_parameter(engine, specification)
            .then(|| SSM_PARAMETER_IMAGE_ID_MESSAGE.to_string())
    }

    /// Materialise every instance-refresh replacement the clock has made due at
    /// `now`, and finish each refresh that has none left.
    ///
    /// A refresh makes one MOVE per [`INSTANCE_REFRESH_REPLACEMENT`] ([`refresh_plan`]), so
    /// a refresh nobody has read for a while catches up over the moves it was owed,
    /// each anchored at the instant it came due rather than at the instant somebody
    /// looked. The loop therefore terminates: every pass either retires a move of the
    /// replacement in flight, starts the next one, moves a refresh that has replaced them
    /// all into the wait it owes at
    /// the end — which comes due strictly later — or brings a refresh to a terminal
    /// status, which clears its due instant.
    pub fn advance_instance_refreshes<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        now: SystemTime,
    ) {
        loop {
            let due: Vec<(usize, SystemTime)> = self
                .instance_refreshes
                .iter()
                .enumerate()
                .filter_map(|(index, refresh)| {
                    refresh
                        .next_step_due
                        .filter(|due| *due <= now)
                        .map(|due| (index, due))
                })
                .collect();
            if due.is_empty() {
                return;
            }
            for (index, due) in due {
                self.advance_one_instance_refresh(engine, index, due);
            }
        }
    }

    /// Retire the one move the refresh at `index` owes at `due`: complete its
    /// cancellation, make the next move of the replacement it is part way through
    /// ([`refresh_plan`]) — or of the replacement a rollback is putting back — or, with
    /// none left and nothing left to wait, finish it.
    fn advance_one_instance_refresh<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        index: usize,
        due: SystemTime,
    ) {
        let Some(refresh) = self.instance_refreshes.get(index) else {
            return;
        };
        let group_name = refresh.auto_scaling_group_name.clone();
        let desired_configuration = refresh.desired_configuration.clone();
        let cancelling = refresh.status == REFRESH_CANCELLING;
        let rolling_back = refresh.is_rolling_back();
        let baking = refresh.is_baking();
        let bake_time = refresh.bake_time();
        let updates_instances = refresh.updates_instances();

        // A cancellation replaces nothing further and rolls nothing back, so the only
        // step a refresh being cancelled owes is the end of that cancellation — which
        // leaves the progress its replacements made, and the instances it never got to,
        // exactly as they stood.
        if cancelling {
            if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                refresh.status = REFRESH_CANCELLED.to_string();
                refresh.end_time = Some(due);
                refresh.next_step_due = None;
            }
            return;
        }

        // A refresh whose group is gone has no instances left to replace and cannot
        // finish: the group it was started for no longer exists.
        if !self.groups.contains_key(&group_name) {
            if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                refresh.status = if rolling_back {
                    REFRESH_ROLLBACK_FAILED.to_string()
                } else {
                    REFRESH_FAILED.to_string()
                };
                refresh.status_reason = Some(
                    "The Auto Scaling group was deleted while the instance refresh was in \
                     progress."
                        .to_string(),
                );
                refresh.end_time = Some(due);
                refresh.next_step_due = None;
            }
            return;
        }

        // The move the replacement it is part way through owes, or the one that starts the
        // next instance's: a refresh makes each replacement in two moves, with the window it
        // runs under deciding their order ([`refresh_plan`]). `false` says it has none left,
        // which is what the rest of this call brings to a terminal status.
        if self.advance_refresh_replacement(engine, index, due) {
            return;
        }

        // Every member of the GROUP has been replaced, so the instances of its warm pool are
        // next: the two pools are replaced in that order and reported apart
        // ([`warm_pool_refresh`]). `false` says there is no pool, or none of it left.
        if self.advance_warm_pool_refresh(engine, index, due) {
            return;
        }

        if rolling_back {
            // Every replacement the refresh had made has been replaced back, so the
            // rollback has restored the group to the configuration it was using
            // before the refresh started. "PercentageComplete does not include
            // instances that are replaced during a rollback. This value gradually
            // goes back down to zero during a rollback"
            // (smithy_query(query="doc",shape="InstanceRefresh",
            // member="PercentageComplete")), so it has reached zero here.
            if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                refresh.status = REFRESH_ROLLBACK_SUCCESSFUL.to_string();
                refresh.percentage_complete = 0;
                refresh.end_time = Some(due);
                refresh.next_step_due = None;
            }
            return;
        }
        // "Baking - Waiting the specified bake time after an instance refresh has
        // finished updating instances" (smithy_query(query="doc",
        // shape="InstanceRefresh",member="Status")), so a refresh that has replaced
        // every instance it set out to is NOT complete while the wait it runs under is
        // still owed ([`StoredInstanceRefresh::bake_time`]): it reports every instance
        // updated and bakes, and the end of that wait is what completes it. A refresh
        // asked to wait nothing has nothing to wait and finishes here — and so does one
        // that had no instance to UPDATE at all
        // ([`StoredInstanceRefresh::updates_instances`]), whatever wait it was started
        // with: the wait stands at the end of the updating, and a refresh that updated
        // nothing never reached one.
        if !baking && !bake_time.is_zero() && updates_instances {
            if let Some(refresh) = self.instance_refreshes.get_mut(index) {
                refresh.status = REFRESH_BAKING.to_string();
                refresh.percentage_complete = 100;
                refresh.instances_to_update = 0;
                refresh.next_step_due = Some(due + bake_time);
            }
            return;
        }
        // Every instance the refresh set out to replace has been replaced, so the
        // refresh has succeeded — and the model documents that the group's own
        // settings then reflect the desired configuration it ran with.
        if let Some(desired) = desired_configuration {
            if let Some(group) = self.groups.get_mut(&group_name) {
                if desired.launch_template.is_some() {
                    group.launch_template = desired.launch_template.clone();
                    // A group launches from ONE source: a launch configuration, a top-level
                    // launch template or a mixed instances policy, never two of them
                    // (`AutoScalingGroup` carries the three as alternatives), so the source
                    // this refresh applied replaces whichever one the group was launching
                    // from — exactly as the create and the update of a group replace it.
                    group.launch_configuration_name = None;
                    group.mixed_instances_policy = None;
                }
                if desired.mixed_instances_policy.is_some() {
                    // The group spreads its capacity under the distribution the
                    // refresh's policy states, each member it left out at the default
                    // the group's own writers fill in ([`group_defaults`]).
                    group.mixed_instances_policy = group_defaults::mixed_instances_policy(
                        desired.mixed_instances_policy.clone(),
                    );
                    group.launch_configuration_name = None;
                    group.launch_template = None;
                }
                // Every launch-template specification a GROUP carries names its template both
                // ways: "conditional: you must specify either a `LaunchTemplateId` or a
                // `LaunchTemplateName`" (`LaunchTemplateSpecification`), so a specification
                // reaching the group states one of them and Amazon EC2 Auto Scaling resolves
                // the other against the account's own launch-template store — which is why
                // every read of a group reports both
                // ([`ec2_instances::complete_launch_template_specifications`], the same
                // resolution the create and the update make). A refresh's desired
                // configuration is such a specification: it is the group's launch source once
                // the refresh has applied it, so it is resolved here exactly as a request
                // that wrote the same source would have been.
                let (launch_template, mixed_instances_policy) = (
                    group.launch_template.as_mut(),
                    group.mixed_instances_policy.as_mut(),
                );
                ec2_instances::complete_launch_template_specifications(
                    engine,
                    launch_template,
                    mixed_instances_policy,
                );
            }
        }
        if let Some(refresh) = self.instance_refreshes.get_mut(index) {
            refresh.status = REFRESH_SUCCESSFUL.to_string();
            refresh.percentage_complete = 100;
            refresh.instances_to_update = 0;
            refresh.end_time = Some(due);
            refresh.next_step_due = None;
        }
    }

    /// The cause the replacements of an instance refresh record: when the replacement was
    /// made and which refresh asked for it.
    pub fn instance_refresh_cause(at: SystemTime, instance_refresh_id: &str) -> String {
        Self::reason_cause(
            at,
            &format!(
                "an instance refresh is replacing the instances of the group: instance refresh \
                 {instance_refresh_id}"
            ),
        )
    }

    /// The cause the replacements of an instance refresh ROLLBACK record: which
    /// refresh's rollback asked for them, so the activity log tells the replacements a
    /// refresh made apart from the ones that put them back.
    pub fn instance_refresh_rollback_cause(at: SystemTime, instance_refresh_id: &str) -> String {
        Self::reason_cause(
            at,
            &format!(
                "an instance refresh rollback is replacing the instances of the group: instance \
                 refresh {instance_refresh_id}"
            ),
        )
    }
}
