// SPDX-License-Identifier: CC0-1.0

//! The ROLLBACK a failed stack operation owes the services that own the stack's resources:
//! what it has to put back there, and the pass that performs it.
//!
//! "If the stack update fails, CloudFormation rolls back the stack to the previous stack
//! configuration" — and putting that configuration back is CALLS into other services, which
//! the store cannot make under its own lock and a stack's clock cannot make at all. So the
//! work is recorded as owed ([`OwedRollback`], taken as [`DueRollback`]) and performed by the
//! next operation of this service that can reach those services ([`settle_due_rollbacks`]),
//! with the rollback's own terminal status held back until it has.

use super::*;

/// One stack's rollback work, taken off the store for the operation that is about to
/// perform it ([`ComAmazonawsCloudformationCloudformationState::take_due_rollbacks`]).
#[derive(Debug, Clone)]
pub struct DueRollback {
    /// The Region the stack's resources live in, which is the credential scope every call
    /// the rollback makes carries.
    pub region: String,
    pub stack_id: String,
    /// The stack's identity and tags, which a resource the rollback re-declares is created
    /// carrying ([`provisioning::StackProvenance`]).
    pub provenance: provisioning::StackProvenance,
    /// The service role in force on the stack, whose permissions decide the calls this
    /// rollback makes in the services that own its resources ([`service_role`]).
    pub role_arn: Option<String>,
    /// What this rollback does with the `DeletionPolicy` of a resource the failed operation
    /// had created, which the revert removes again
    /// ([`StoredStack::rolled_back_resource_policies`]).
    pub policies: provisioning::Policies,
    pub rollback: OwedRollback,
}

/// Perform the rollbacks the stacks of this store owe the services that own their
/// resources, and record what those services answered.
///
/// An update held at a wait condition is failed by the CLOCK when its wait runs out
/// ([`StoredStack::settle_wait_conditions`]), and CloudFormation rolls such an update back
/// to the previous stack configuration exactly as it rolls back one an owning service
/// refused. The rollback's own calls — putting back what the failed update changed there —
/// reach other services' handlers, which the store cannot do under its lock and a stack's
/// clock cannot do at all, so they are made HERE: by the next operation of this service to
/// be called, before it reads or writes the stack.
///
/// This materialises what was already due at the same instant whether or not anybody
/// called: the failure is the clock's, and the rollback is what that failure owes. It is
/// therefore correct for a REPORTING operation to drive it — the status a later caller reads
/// is the one the clock had already made due — and it is what keeps a stack from reporting a
/// rollback as complete that nothing carried out: [`StoredStack::settle`] holds the
/// rollback's terminal status back until the work recorded here is done.
///
/// Call it with the handler's `ctx` and `&*self.engine`, holding no store lock.
pub async fn settle_due_rollbacks<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    // The failures the clock has made due, and the rollback work each one owes — taken
    // under the lock, performed with it RELEASED.
    let due: Vec<DueRollback> = {
        let mut store = state.lock();
        store.settle(SystemTime::now());
        // ...and how this emulator is reached, so a provider answer that lands out of band
        // can drive this same work itself ([`provider_driver`]).
        store.remember_provisioning_reach(ctx);
        store.take_due_rollbacks()
    };
    for owed in due {
        let outstanding = owed.rollback;
        // The rollback's calls are the STACK's, made under its service role: a role denied
        // the call that would put a resource back cannot make it, which is what leaves the
        // stack in `UPDATE_ROLLBACK_FAILED` below.
        let role = service_role::ServiceRole::of(engine, owed.role_arn.as_deref());
        let mut reverted = service_role::acting_as(
            role,
            provisioning::reconcile(
                ctx,
                &owed.region,
                // This deployment PUTS BACK the configuration the stack's resources already
                // carried, which is what says a nested stack resting in the status its own
                // rollback left is in the state being asked for
                // ([`provisioning::StackProvenance::putting_back`]).
                &provisioning::StackProvenance {
                    putting_back: true,
                    ..owed.provenance.clone()
                },
                outstanding.previous.clone(),
                &outstanding.applied,
                // A rollback puts back a configuration this stack already deployed, so
                // there is nothing for CloudFormation to refuse about it.
                None,
                owed.policies,
            ),
        )
        .await;
        // ...and a resource whose change no call of its owning service can make is one this
        // rollback cannot put back either, which is the failure reported here.
        fail_unappliable_reverts(&outstanding.unappliable_change, &mut reverted);
        // ...and a resource that service does not HOLD is one there was nothing to put back for,
        // reported as back the way it was.
        report_absent_reverts(&outstanding.absent_from_owning_service, &mut reverted);
        let mut store = state.lock();
        let Some(stack) = store.resolve_mut(&owed.region, &owed.stack_id) else {
            continue;
        };
        // ...and a resource whose REPLACEMENT the owning service refused is reported as back the
        // way it was: nothing of it was changed there, so there is nothing to put back — and what
        // a client reading the stream has to see is that the resource it had survived
        // ([`StoredStack::reverted_without_a_call`]).
        //
        // It is an EVENT and nothing more. The resource itself keeps the failure that stopped the
        // update as its `ResourceStatusReason` — the field a client parses to learn WHY the stack
        // rolled back, and the status `ContinueUpdateRollback` reads — because nothing of this
        // resource was put back for a new status to report, which is why these transitions are
        // kept out of the status recorder below.
        let reported_without_a_call = stack
            .reverted_without_a_call(&outstanding.blocked_replacements, &reverted.transitions);
        // The walk's own transitions and that report are ONE timeline: the scheduler lays out the
        // whole walk at once and a second call would flush what the first one planned
        // ([`StoredStack::schedule_resource_events`]), so they are scheduled together.
        let scheduled: Vec<provisioning::ResourceTransition> = reverted
            .transitions
            .iter()
            .cloned()
            .chain(reported_without_a_call)
            .collect();
        // A resource whose owning service accepted the revert without having carried it out
        // — or whose PROVIDER has been sent the request and has not answered — holds this
        // rollback open, exactly as it holds the operation being rolled back open: the
        // rollback is not reported complete while a resource it put back is still coming up,
        // and a wait that runs out fails it ([`provisioning::advance_stabilisations`]).
        //
        // Recorded BEFORE the walk's events are scheduled, as every other deployment does
        // it: a resource still being put back is one the walk's own terminal event for it is
        // GATED behind ([`StoredStack::schedule_resource_events`]), so nothing reports the
        // revert as complete until the answer that decides it has landed.
        stack.record_stabilisations(&reverted.stabilising, SystemTime::now());
        stack.schedule_resource_events(&scheduled);
        stack.record_materialised_resources(reverted.resources);
        // What the rollback left each resource in, which is what a client reads back —
        // and what says which resource a resumed rollback may skip.
        stack.record_rollback_resource_statuses(&reverted.transitions, SystemTime::now());
        if let Some(failure) = reverted.failure {
            // "A stack goes into the UPDATE_ROLLBACK_FAILED state when CloudFormation can't
            // roll back all changes after a failed stack update": a resource the owning
            // service would not put back leaves the stack there — the state
            // `ContinueUpdateRollback` resumes from — with that service's own refusal as
            // the reason, rather than reporting a rollback that did not happen. What those
            // services are still holding is kept, because that is what a resumed rollback
            // has to put back — the plan the rollback was opened with
            // ([`StoredStack::begin_owed_update_rollback`] holds it as the outstanding one
            // for exactly this, so there is nothing to put back on the stack here).
            //
            // Reported when the clock makes the ROLLBACK's own conclusion due and not at the
            // call that performed it ([`StoredStack::hold_failed_deployment`]): the rollback
            // is in flight from the instant it was opened until then, whichever way it went,
            // so a client polling the stack reads `UPDATE_ROLLBACK_IN_PROGRESS` for that span
            // and then the status the rollback ended in.
            stack.hold_failed_deployment(
                SystemTime::now(),
                status::UPDATE_ROLLBACK_FAILED,
                failure,
                // An owning service's refusal, not a pre-deployment validation's verdict and
                // not a diagnostic of CloudFormation's own.
                false,
                false,
                &reverted.transitions,
            );
        }
    }
}

/// Fail the ROLLBACK of every resource whose declared change no call of the owning service can
/// make.
///
/// Nothing was changed anywhere for such a resource: the service that owns it publishes no call
/// that could apply the property the declaration stated differently, which is why its update
/// failed ([`provisioning::Materialised::unappliable_change`]). Putting that property back is
/// the SAME change in the other direction, and there is no call for that either — so the
/// rollback of that resource cannot be carried out, which is what leaves the stack in
/// `UPDATE_ROLLBACK_FAILED`, the state `ContinueUpdateRollback` resumes from, rather than
/// reporting a rollback nothing performed as complete. A resumption of that rollback asks the
/// same question again, and is answered the same way, until the resources it cannot put back
/// are the ones it is told to skip.
///
/// The resource's own event carries the refusal its provider answered with, the same report its
/// failed update carried ([`provisioning::Materialised::unappliable_change`] holds it). The
/// stack's own reason names the resources it could not put back, as the summary of resources a
/// failed operation reports ([`resource_failure_summary`]) — unless the walk already failed on
/// something else, whose reason is the one the rollback is already reporting.
pub fn fail_unappliable_reverts(
    unappliable: &::std::collections::BTreeMap<String, String>,
    reverted: &mut provisioning::Materialised,
) {
    let unrevertable: Vec<provisioning::ResourceTransition> = reverted
        .resources
        .iter()
        .filter_map(|resource| {
            let reason = unappliable.get(&resource.logical_id)?;
            Some(provisioning::ResourceTransition {
                logical_id: resource.logical_id.clone(),
                resource_type: resource.resource_type.clone(),
                physical_resource_id: physical_resource_id(resource),
                status: resource_status::UPDATE_ROLLBACK_FAILED.to_string(),
                reason: Some(reason.clone()),
                // Nothing was configured, so there is no stage of a provisioning to report
                // ([`detailed_status`]).
                detailed_status: None,
                resource_properties: resource.properties_blob(),
                // A transition of the resource, not a Hook invocation against it.
                hook: None,
                // ...and a revert nothing can carry out, not a name conflict.
                name_conflict: None,
            })
        })
        .collect();
    if unrevertable.is_empty() {
        return;
    }
    reverted.failure.get_or_insert_with(|| {
        resource_failure_summary(
            failed_action::UPDATE,
            unrevertable
                .iter()
                .map(|transition| transition.logical_id.as_str()),
        )
    });
    reverted.transitions.extend(unrevertable);
}

/// Report the ROLLBACK of every resource its owning service does NOT HOLD as carried out, without
/// asking that service for anything.
///
/// That service answered the change with its not-found code and then answered its own read of the
/// resource the same way ([`provisioning::Materialised::absent_from_owning_service`]): there is
/// nothing under the identifier for a call of the failed change to have altered, and nothing for a
/// call of the revert to alter either. The rollback of such a resource is therefore complete the
/// moment it is opened — the configuration in force before the failed operation is what the
/// stack's record states and what nothing was asked to change — and issuing the refused call in
/// the other direction would only collect the same refusal, reporting as FAILED a rollback that
/// had nothing left to carry out.
///
/// "CloudFormation rolls back the stack to the previous stack configuration", and what it reports
/// for a resource it rolled back is that resource reaching `UPDATE_COMPLETE` again under the
/// identity it had before the operation — which this resource still carries, since nothing touched
/// it. That is both the event a client reading the stream waits for and the status it reads back,
/// so the transition is recorded like every other revert this walk performs
/// ([`settle_due_rollbacks`] schedules it and records the status from it).
///
/// `absent` names those resources and `reverted` is what the walk produced, so a resource the walk
/// DID report is left exactly as the walk left it.
pub fn report_absent_reverts(
    absent: &::std::collections::BTreeSet<String>,
    reverted: &mut provisioning::Materialised,
) {
    let put_back: Vec<provisioning::ResourceTransition> = reverted
        .resources
        .iter()
        .filter(|resource| absent.contains(&resource.logical_id))
        .filter(|resource| {
            !reverted
                .transitions
                .iter()
                .any(|transition| transition.logical_id == resource.logical_id)
        })
        .map(|resource| provisioning::ResourceTransition {
            logical_id: resource.logical_id.clone(),
            resource_type: resource.resource_type.clone(),
            physical_resource_id: physical_resource_id(resource),
            status: resource_status::UPDATE_COMPLETE.to_string(),
            // A completion CloudFormation has nothing to explain carries no reason.
            reason: None,
            // Nothing was configured, so there is no stage of a provisioning to report
            // ([`detailed_status`]).
            detailed_status: None,
            resource_properties: resource.properties_blob(),
            // A transition of the resource, not a Hook invocation against it.
            hook: None,
            // ...and a revert that had nothing to ask for, not a name conflict.
            name_conflict: None,
        })
        .collect();
    reverted.transitions.extend(put_back);
}

impl StoredStack {
    /// The transitions this rollback owes the resources whose REPLACEMENT the failed update could
    /// not make.
    ///
    /// CloudFormation rolls a failed update "back to the previous stack configuration", and what
    /// it reports for a resource it rolled back is that resource reaching `UPDATE_COMPLETE` again
    /// under the identity it had before the update. For most failed resources the walk reports
    /// that itself, because it really put the previous configuration back in the owning service
    /// ([`OwedRollback::part_changed`]). A resource whose REPLACEMENT that service refused is the
    /// case where it cannot: nothing of the resource that exists was touched — the only call made
    /// was the CREATE of the replacement, which was refused — so the walk finds the record already
    /// stating the configuration in force and asks for nothing.
    ///
    /// The resource is still a resource the rollback put back, and the event that says so is the
    /// one a client reading the stream waits for before it retries: without it the stream ends on
    /// the failure and nothing says the original survived. So it is recorded here, naming the
    /// instance the record carries — which is the one in force, the resource the replacement could
    /// not replace — and carrying no reason, as every completion CloudFormation has nothing to
    /// explain does.
    ///
    /// `blocked` names those resources ([`OwedRollback::blocked_replacements`]) and `reported` is
    /// what the walk already produced, so a resource it did report — one really put back, and one
    /// it could not put back ([`fail_unappliable_reverts`]) — is left exactly as the walk left it.
    ///
    /// TWO events are owed, in the order a rollback performs them. The resource reaching
    /// `UPDATE_COMPLETE` again is the first. The second is the DISPOSAL of the replacement that
    /// update was creating: a rollback takes the new physical resource of every replacement it
    /// reverts back down, and reports that as the resource's own deletion reaching
    /// `DELETE_COMPLETE` — so a client reading the stream sees the replacement gone as well as the
    /// original back. Nothing was created for this one, so nothing is asked of the owning service
    /// and the event names no instance of its own, exactly as the event that OPENS a create does
    /// ([`provisioning::ResourceTransition::creating`]): the member is reported, and what it
    /// reports is that there was no physical resource under it.
    ///
    /// What this answers is reported as an EVENT only: the resource's own `ResourceStatusReason`
    /// goes on carrying the failure that stopped the update, because nothing of this resource was
    /// put back for a new status to report ([`settle_due_rollbacks`] keeps these out of the status
    /// recorder).
    pub fn reverted_without_a_call(
        &self,
        blocked: &::std::collections::BTreeSet<String>,
        reported: &[provisioning::ResourceTransition],
    ) -> Vec<provisioning::ResourceTransition> {
        self.resources
            .iter()
            .filter(|deployed| blocked.contains(&deployed.resource.logical_id))
            .filter(|deployed| {
                !reported
                    .iter()
                    .any(|transition| transition.logical_id == deployed.resource.logical_id)
            })
            .map(|deployed| provisioning::ResourceTransition {
                logical_id: deployed.resource.logical_id.clone(),
                resource_type: deployed.resource.resource_type.clone(),
                physical_resource_id: physical_resource_id(&deployed.resource),
                status: resource_status::UPDATE_COMPLETE.to_string(),
                // A completion CloudFormation has nothing to explain carries no reason.
                reason: None,
                // Nothing was configured, so there is no stage of a provisioning to report
                // ([`detailed_status`]).
                detailed_status: None,
                resource_properties: deployed.resource.properties_blob(),
                // A transition of the resource, not a Hook invocation against it.
                hook: None,
                // ...and a revert that had nothing to ask for, not a name conflict.
                name_conflict: None,
            })
            .flat_map(|put_back| {
                let disposed = provisioning::ResourceTransition {
                    status: resource_status::DELETE_COMPLETE.to_string(),
                    // The replacement this rollback disposes of, which nothing created: the
                    // event names no instance of its own.
                    physical_resource_id: Some(String::new()),
                    ..put_back.clone()
                };
                [put_back, disposed]
            })
            .collect()
    }

    /// Record what a LATER PASS of the operation in flight has applied in the services that own
    /// this stack's resources, so the rollback that operation owes runs against it.
    ///
    /// A deployment's walk is not always ONE pass. A resource whose declaration reads a value
    /// another resource of the same deployment only publishes once that one has been deployed is
    /// WITHHELD by the walk and deployed by the pass that resumes it
    /// ([`provisioning::deferred::resume`]) — a group launching from `LatestVersionNumber` of a
    /// launch template the same update gives a new version to is exactly that shape. The plan the
    /// deploying handler held states what each resource carried when its OWN walk finished
    /// ([`StoredStack::hold_rollback_plan`]), so for every withheld resource it names the
    /// configuration in force BEFORE the operation — and a revert that compares the configuration
    /// it is putting back against THAT one finds nothing to put back and asks the owning service
    /// for nothing, leaving the resource carrying the configuration the failed operation applied.
    ///
    /// What a rollback has to put back follows from what the operation really applied, whichever
    /// pass of it applied it, so each pass records its own answers here exactly as it records them
    /// on the stack ([`StoredStack::record_materialised_resources`]). It touches only the plan the
    /// operation in flight holds: a rollback already opened has been taken for the caller
    /// performing it ([`StoredStack::begin_owed_update_rollback`]).
    pub fn record_applied_by_a_later_pass(&mut self, applied: &[StoredResource]) {
        let Some(plan) = self.rollback_plan.as_mut() else {
            return;
        };
        for resource in applied {
            match plan
                .applied
                .iter_mut()
                .find(|held| held.logical_id == resource.logical_id)
            {
                Some(held) => *held = resource.clone(),
                None => plan.applied.push(resource.clone()),
            }
        }
    }

    /// Record the resources a LATER PASS of the operation in flight asked an owning service to
    /// change and had REFUSED, so the rollback that operation owes declares their previous
    /// configuration again rather than reading the records and concluding there is nothing to
    /// put back ([`provisioning::Materialised::part_changed`] records why a record is not
    /// enough).
    ///
    /// The pass that applied the change is what knows the change was refused, whichever pass of
    /// the operation it was — the group launching from a launch template version the same
    /// update moved is deployed by the pass that resumes it — so each pass records its own
    /// answer here, exactly as it records what it applied above. It touches only the plan the
    /// operation in flight holds, for the same reason.
    pub fn record_part_changed_by_a_later_pass(
        &mut self,
        part_changed: &::std::collections::BTreeSet<String>,
    ) {
        let Some(plan) = self.rollback_plan.as_mut() else {
            return;
        };
        plan.part_changed.extend(part_changed.iter().cloned());
    }
}

/// What the ROLLBACK of the UPDATE in flight would have to put back in the services that
/// own the stack's resources, held against the chance that the update fails with no call of
/// its own to compute it.
///
/// An update held at a wait condition has already asked the owning services for everything
/// it wanted ([`provisioning::reconcile`], driven by the handler), and the thing that can
/// still end it is its wait running out — which falls due on the CLOCK. CloudFormation
/// "rolls back the stack to the previous stack configuration" when an update fails,
/// whichever way it failed, so the work that rollback owes is computed by the handler that
/// knows what the update changed, carried here, and performed by the next operation that
/// can reach those services ([`settle_due_rollbacks`]).
///
/// One record per stack with an update in flight, carrying one entry per resource that
/// update declared ([`MAX_CONCURRENT_RESOURCES`] across the store), retired with the
/// operation that holds it.
#[derive(Debug, Clone)]
pub struct OwedRollback {
    /// The resources in force before the update — the configuration to put back.
    pub previous: Vec<StoredResource>,
    /// What the update left in the owning services, which the revert runs against.
    pub applied: Vec<StoredResource>,
    /// The resources whose change the owning service was ASKED for and REFUSED, which this
    /// rollback therefore declares the previous configuration of again whatever the records
    /// say ([`provisioning::Materialised::part_changed`] records why a record is not enough).
    pub part_changed: ::std::collections::BTreeSet<String>,
    /// The resources whose REPLACEMENT the owning service refused, which this rollback reports as
    /// back the way they were without asking that service for anything
    /// ([`provisioning::Materialised::blocked_replacements`] records why there is nothing to ask
    /// for).
    pub blocked_replacements: ::std::collections::BTreeSet<String>,
    /// The resources the owning service does not HOLD, which this rollback reports as back the
    /// way they were without asking that service for anything
    /// ([`provisioning::Materialised::absent_from_owning_service`] records why there is nothing
    /// to ask for).
    pub absent_from_owning_service: ::std::collections::BTreeSet<String>,
    /// The resources whose declared change the OWNING SERVICE cannot make at all, by the
    /// refusal its provider answered with: this rollback cannot carry such a change out either
    /// ([`provisioning::Materialised::unappliable_change`] records why).
    pub unappliable_change: ::std::collections::BTreeMap<String, String>,
}
