// SPDX-License-Identifier: CC0-1.0

//! The CLEANUP PHASE of a deployment whose REPLACEMENT had to be judged before it could take
//! over: taking the superseded physical resource down, once the replacement really is in
//! force.
//!
//! ## The rule this module implements
//!
//! A replacement is CREATE-before-delete: CloudFormation builds the new physical resource
//! beside the one the stack has and takes the old one down afterwards, in a phase of its own —
//! "UPDATE_COMPLETE_CLEANUP_IN_PROGRESS — the stack update was successful, but CloudFormation
//! is cleaning up the old resources". So the old resource is taken down only once the change
//! itself has GONE THROUGH, and a deployment whose new physical resource is still being judged
//! has changed nothing yet: "CloudFormation doesn't proceed with a stack creation or update
//! until resources receive the required number of signals or the timeout period is exceeded"
//! (`SignalResource`), and a declaration's `CreationPolicy` `ResourceSignal` is exactly that
//! judgement on the resource the deployment has just created.
//!
//! The walk therefore leaves such a resource's predecessor alone and reports it as superseded
//! without having been taken down ([`super::Materialised::superseded`]), which is what makes a
//! deployment the signals REJECT harmless to it: the rollback finds the resource exactly where
//! it was, re-declares the configuration it already has and asks its owning service for
//! nothing, so every identifier a client recorded before the update is still the one serving
//! after it. A deployment the signals RELEASE is the one that replaced anything, and this is
//! where its cleanup is carried out: the delete is a CALL to the service that owns the
//! resource, which neither the store under its lock nor a stack's clock can make, so it is
//! performed by the next operation of this service that can reach that service — exactly as
//! every other call a stack's own progress owes is ([`super::advance_stabilisations_in`]
//! drives this).
//!
//! The operation is not complete until it has:
//! [`crate::state::StoredStack::owes_a_replacement_cleanup`] is the one guard that says so, so
//! no stack reports an update finished while the resource it replaced is still there.
//!
//! ## Bounds
//!
//! One delete per superseded record, each taken off the stack by the pass that performs it, so
//! no resource is asked about twice and the whole set is bounded by the resources a stack may
//! hold ([`crate::state::template::MAX_RESOURCES_PER_TEMPLATE`]).

use super::*;

/// Whether the replacement of `existing` IS the very physical resource that record names, so
/// this deployment has nothing to take down for it: `recorded` holds the same logical resource
/// under the same PHYSICAL RESOURCE ID ([`replacement_keeps_the_identifier`] is that question,
/// asked of each record in turn).
///
/// "Ref returns the physical ID of the resource", and the physical resource id is the ONE
/// handle CloudFormation addresses a resource it manages by: the clean-up delete of a
/// create-before-delete replacement is made against that id, so where the replacement carries
/// the identifier the resource it replaces was created under, the delete would act on the
/// resource the stack has just put in force. There is therefore no clean-up to perform, and
/// the physical resource the record named is left where it is — orphaned, outside the stack,
/// exactly as it stands.
///
/// A replacement reaches that position when the identifier is the one the TEMPLATE states
/// while something else about the resource's identity moved — the declaration re-points a
/// child resource at another parent, whose own name space the identifier is unique in
/// ([`crate::state::template::name_scope_properties`]) — so both parents end up holding a
/// resource under it. A replacement CloudFormation names itself never does: the rename pass
/// gives it a generated name of its own ([`crate::state::replacing_update`]), and one whose
/// identity its owning service mints is answered a fresh identifier by the create.
///
/// A replacement the declaration being deployed RETAINS is NOT in that position
/// ([`replacement_retains_what_it_supersedes`]): nothing is asked of the owning service about
/// a resource that attribute keeps, so the identifier the replacement carries cannot address
/// the wrong resource — there is no call to mis-address — and what became of the resource the
/// record names is still the deployment's to report. Such a record goes to the cleanup phase
/// like every other create-before-delete replacement's, which records its deletion SKIPPED
/// ([`Policies::Replaced`]) and names no instance on that event, the identifier being the one
/// the stack now records ([`name_no_instance_where_the_identifier_was_kept`]).
pub(super) fn replacement_keeps_the_physical_resource(
    existing: &StoredResource,
    recorded: &[StoredResource],
) -> bool {
    recorded.iter().any(|recorded| {
        replacement_keeps_the_identifier(existing, recorded)
            && !replacement_retains_what_it_supersedes(recorded)
    })
}

/// Whether the declaration this deployment applies KEEPS the physical resource the
/// replacement it declares supersedes: its `UpdateReplacePolicy` states `Retain`, the value
/// that asks the owning service for NOTHING.
///
/// What that decides is the PHASE the replacement is carried out in. A replacement whose old
/// physical resource has to be taken down before the new one can be created is announced
/// before the create and deletes first ([`take_down_replaced_resource`]); under `Retain`
/// there is nothing to take down at all, so the replacement is create-before-delete like
/// every other — CloudFormation creates the new physical resource, completes the logical
/// resource's update on it and reports what became of the resource it superseded in the
/// update's CLEANUP phase, where a retained resource's deletion is recorded SKIPPED.
///
/// The attribute read is the one the declaration being DEPLOYED carries, which is the one
/// that governs the resource this deployment replaces
/// ([`replacement_policies_as_declared`] is the same reading, on the record being taken
/// down): a resource attribute takes effect with the template that states it.
pub(super) fn replacement_retains_what_it_supersedes(replacement: &StoredResource) -> bool {
    replacement.update_replace_policy.as_deref() == Some(crate::state::deletion_policy::RETAIN)
}

/// Whether `replacement` would be created under the very identifier `existing` holds, so a
/// delete that disposes of `existing` addresses the resource the stack RECORDS rather than the
/// one it supersedes: both records are the same logical resource of the same type, and the
/// identifier is the same string.
///
/// That is the position a child resource the TEMPLATE names reaches when a declaration re-points
/// it at another parent — its name is unique only inside one
/// ([`crate::state::template::name_scope_properties`]), so the identity moved while the
/// identifier stood still — and it is why such a replacement is not create-before-delete: once
/// the create has run there is no second resource for a clean-up delete to be addressed to, so
/// CloudFormation announces the superseded resource's disposal BEFORE the create and leaves the
/// physical resource itself where it is ([`take_down_replaced_resource`] is what performs that).
/// A replacement CloudFormation names itself never reaches it: the rename pass gives it a
/// generated name of its own ([`crate::state::replacing_update`]).
///
/// An EMPTY identifier names no physical resource, so it answers nothing about one.
pub(super) fn replacement_keeps_the_identifier(
    existing: &StoredResource,
    replacement: &StoredResource,
) -> bool {
    if existing.physical_resource_id.is_empty() {
        return false;
    }
    replacement.logical_id == existing.logical_id
        && replacement.resource_type == existing.resource_type
        && replacement.physical_resource_id == existing.physical_resource_id
}

/// What one stack's replacement cleanup owes: the superseded physical resources to take down,
/// claimed off the stack by the pass that is about to perform it.
struct Owed {
    stack_id: String,
    /// The superseded physical resources: the set this walk takes down.
    superseded: Vec<StoredResource>,
    /// Their logical ids, which is what says the stack HELD each of them
    /// ([`Teardown::held`]).
    held: BTreeSet<String>,
}

/// Take down the physical resources the deployments of this Region's stacks have superseded,
/// for every stack whose deployment has gone through.
///
/// Claimed and read under one lock, performed with it released and recorded under a second,
/// exactly as [`super::advance_stabilisations_in`] — which drives this — performs every other
/// call a stack's own progress owes.
pub(super) async fn settle_due_replacement_cleanups(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    state: &::engine::ServiceState<super::super::ComAmazonawsCloudformationCloudformationState>,
    region: &str,
) {
    let due: Vec<Owed> = {
        let mut store = state.lock();
        store
            .stacks
            .iter_mut()
            .filter(|stack| stack.region == region)
            .filter_map(claimed_cleanup)
            .collect()
    };
    for owed in due {
        // The relation these records are judged against is EMPTY, for the reason the walk's
        // own cleanup of a replacement states: what this takes down is what one deployment
        // superseded, and the dependency relation of a template is not a relation over the
        // resources it replaced.
        let no_relation = Dependencies::new();
        // BOXED, for the reason every other pass's calls are: the delete is the whole handler
        // of the service that owns the resource, so its state is held off this function's
        // future rather than on the stack of the read that drove it.
        let deleted = Box::pin(delete(
            ctx,
            region,
            &owed.superseded,
            &Teardown {
                stack_id: &owed.stack_id,
                held: &owed.held,
                needs: &no_relation,
                // The change this cleanup follows is already in force, so a delete the owning
                // service refuses cannot undo it: the refusal is reported on the resource and
                // the old physical resource is left behind, no longer held by the stack —
                // which is the reading the walk's own cleanup of a replacement makes.
                on_refusal: OnRefusal::Orphan,
                // ...and what becomes of the old physical resource of a replacement is its
                // `UpdateReplacePolicy`, which is the attribute that walk reads too.
                policies: Policies::Replaced,
                left_alone: NOTHING_LEFT_ALONE,
            },
        ))
        .await;
        let now = SystemTime::now();
        let mut store = state.lock();
        let Some(stack) = store.resolve_mut(region, &owed.stack_id) else {
            continue;
        };
        // A resource whose owning service accepted the delete and still holds it holds the
        // operation open, exactly as the resource being replaced held it — recorded BEFORE
        // the walk's events, as every other teardown records them.
        stack.record_stabilisations(&deleted.removing, now);
        // ...and the status that says the change itself landed and the old resources are
        // going away ([`crate::state::StoredStack::report_update_cleanup`]).
        stack.report_update_cleanup(now);
        stack.schedule_resource_events(&deleted.transitions);
    }
}

/// What `stack`'s replacement cleanup owes NOW, claimed off the stack; `None` for a stack
/// that owes none.
fn claimed_cleanup(stack: &mut super::super::StoredStack) -> Option<Owed> {
    if !stack.owes_a_replacement_cleanup() {
        return None;
    }
    let mut superseded = stack.take_superseded_resources();
    // What becomes of each of them is the `UpdateReplacePolicy` the declaration the deployment
    // in flight is applying states, which is the one that replaced the resource
    // ([`replacement_policies_as_declared`]); the attribute each record carries is the one of
    // the template it was created under. Read off the deployment's own records — the set that
    // becomes the stack's when it completes — and written onto the copy THIS walk takes down,
    // never onto the record the stack holds, so a deployment the signals reject still rolls back
    // onto a record carrying the attribute of the template still in force for it.
    if let Some(deployment) = &stack.pending_deployment {
        replacement_policies_as_declared(&mut superseded, &deployment.resources);
    }
    Some(Owed {
        stack_id: stack.stack_id.clone(),
        held: superseded
            .iter()
            .map(|resource| resource.logical_id.clone())
            .collect(),
        superseded,
    })
}

/// Whether the deployment in flight on `stack` has gone through, so what it superseded is its
/// to take down.
///
/// The operation has to be SETTLING INTO its completion: one headed anywhere else has replaced
/// nothing — a failure is rolled back onto the resource the stack still holds, and one that
/// RESTS in its failed status (`DisableRollback`) leaves that resource serving — so the
/// superseded resource stays where it is and nothing is asked of any owning service about it.
/// A failure the operation has already reached but not reported yet
/// ([`crate::state::StoredStack::hold_failed_deployment`]) is one of those, and so is an
/// operation still held at a wait of its own: the replacement is not in force until the
/// signals it waits for have arrived, nor until the service that owns the new physical
/// resource reports it there and every resource the deployment WITHHELD has been acted on
/// ([`super::deferred`]) — a resource still outstanding is one whose own old half is yet to be
/// taken down, which has to happen before what that half depends on
/// ([`super::reconcile`] holds those halves back for exactly this phase).
fn cleanup_is_due(stack: &super::super::StoredStack) -> bool {
    stack.held_failure.is_none()
        && !stack.waiting_for_signals()
        && !stack.waiting_for_stabilisation()
        && stack
            .pending
            .as_ref()
            .is_some_and(|pending| pending.status == super::super::status::UPDATE_COMPLETE)
}

impl super::super::StoredStack {
    /// Whether the deployment in flight on this stack still holds a physical resource it
    /// SUPERSEDED — which is what [`Self::settle`] will not complete an operation over.
    ///
    /// An update is not finished while the resource it replaced is still there: the pass that
    /// takes it down is [`settle_due_replacement_cleanups`], which only a handler can run, so
    /// the clock owes nothing until it has.
    pub fn owes_a_replacement_cleanup(&self) -> bool {
        !self.superseded.is_empty() && cleanup_is_due(self)
    }
}

/// Take down the physical resource a REPLACEMENT supersedes, BEFORE the replacement is
/// created, and report that removal on the resource's own transitions.
///
/// For a type whose owning service cannot hold two of the resource at once — a subnet has
/// exactly one route-table association — a replacement is delete-before-create
/// ([`super::template::replacement_deletes_first`]): the old resource is deleted first, so the
/// create that follows is one that service admits and there is never a moment in which both
/// exist. The deletion is reported as the pair every other removal is reported with — the
/// `DELETE_IN_PROGRESS` naming the identifier being removed, then `DELETE_COMPLETE` — each
/// carrying the sentence CloudFormation words for THIS removal: why the resource is being
/// deleted at all ([`super::RESOURCE_REPLACEMENT_DELETES_FIRST`]) and then which instance was
/// deleted ([`super::resource_delete_complete`]). That is the order, and the account, a client
/// reading the stack's events sees it in.
///
/// `released` is whether the stack RELEASES this physical resource instead of deleting it: the
/// replacement is created under the very identifier this record holds
/// ([`replacement_keeps_the_identifier`]), so the delete that would dispose of it addresses the
/// resource the stack now records. Nothing is therefore asked of the owning service, and the
/// physical resource is left where it is — orphaned, outside the stack, exactly as it stands —
/// while the disposal of the record is reported as every other one is: CloudFormation's events
/// report what became of the LOGICAL resource, which was superseded either way.
///
/// A resource the deployed declaration RETAINS never reaches this function: there is nothing to
/// take down for it, so its replacement is create-before-delete and the cleanup phase is what
/// reports it ([`replacement_retains_what_it_supersedes`]).
///
/// `Err` is the owning service's own refusal of the removal, worded as a handler's failure:
/// nothing was taken down, so the replacement cannot be created and the caller fails the
/// resource with it.
pub(super) async fn take_down_replaced_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    replaced: &mut StoredResource,
    released: bool,
    outcome: &mut Materialised,
) -> Result<(), String> {
    outcome.transitions.push(
        ResourceTransition::starting(
            replaced,
            crate::state::resource_status::DELETE_IN_PROGRESS,
        )
        .because(crate::state::RESOURCE_REPLACEMENT_DELETES_FIRST),
    );
    let owner = owner_for(&replaced.resource_type);
    let taken_down = match owner {
        // The physical resource the stack RELEASES rather than deletes: nothing is asked of
        // anybody about it, for the reason above.
        _ if released => Ok(()),
        // A record that stands for no resource in the owning service has nothing to take down
        // ([`records_a_resource`], the one rule every teardown judges a record by): a
        // replacement whose own create was REFUSED leaves exactly such a record behind, and the
        // revert that replaces it in turn asks that service for nothing — the removal is
        // already in the state the delete asks for.
        Some(_) if !records_a_resource(replaced) => Ok(()),
        // Boxed for the reason every other provider call of this walk is boxed.
        Some(provisioner) => {
            let accepted = Box::pin(crate::state::service_role::on_resource(
                crate::state::service_role::target_of(replaced),
                provisioner.delete(ctx, region, replaced, None),
            ))
            .await;
            // ...and the create that follows is made only once that service no longer HOLDS the
            // resource. A delete it accepted need not be carried out when it answers — a service
            // that reports the resource on its way out carries the removal out afterwards — and
            // until it has, the identity the replacement is to be created under is still taken,
            // which is the very refusal deleting first is what avoids. So the removal is awaited
            // from that service's own read of the resource, never from a span this crate assumed
            // ([`await_accepted_removal`]).
            if accepted.is_ok() {
                Box::pin(await_accepted_removal(ctx, region, provisioner, replaced)).await;
            }
            accepted
        }
        // Nothing exists in any owning service for this type, so there is nothing to take
        // down: the stack's own record IS the resource, and the record it is being replaced by
        // is the one the stack now keeps.
        None => Ok(()),
    };
    match taken_down {
        Ok(()) => {
            // The old physical resource is gone, so the record the stack held for it no longer
            // stands for anything an owning service holds.
            replaced.materialised = false;
            outcome.transitions.push(ResourceTransition::finished(
                replaced,
                crate::state::resource_status::DELETE_COMPLETE,
                Some(crate::state::resource_delete_complete(
                    &replaced.physical_resource_id,
                )),
            ));
            Ok(())
        }
        Err(refusal) => {
            let reason =
                handler_failure_reason(owner, &refusal, &replaced.physical_resource_id);
            outcome.transitions.push(ResourceTransition::finished(
                replaced,
                crate::state::resource_status::DELETE_FAILED,
                Some(reason.clone()),
            ));
            Err(reason)
        }
    }
}

/// Wait for the owning service to report the resource a DELETE-BEFORE-CREATE replacement just
/// deleted as GONE, before the create that replaces it is made.
///
/// A delete an owning service ACCEPTS need not be carried out when it answers: a service that
/// reports the resource on its way out — a registry answering `DELETING` — removes it afterwards,
/// and until it has, the resource is still there under the identity the replacement is to be
/// created under. That identity is exactly what makes such a type delete first
/// ([`crate::state::template::replacement_deletes_first`]), so a create made while the removal is
/// still in flight is the very refusal the ordering exists to avoid.
///
/// The answer comes from that service's OWN read of the resource
/// ([`super::provisioner::Provisioner::removal`]) and never from a span this crate assumed, under
/// the bound and the interval every other wait for an accepted removal is read at
/// ([`super::ACCEPTED_REMOVAL_ATTEMPTS`]). A removal that service has not carried out inside the
/// bound leaves the create to be made anyway: what a client is then told is that service's own
/// refusal of it, rather than a sentence this crate invented. A read that is REFUSED is no
/// evidence about the resource either way, so it ends the wait like an answered one.
async fn await_accepted_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    provisioner: owner::Owner,
    replaced: &StoredResource,
) {
    for attempt in 0..super::ACCEPTED_REMOVAL_ATTEMPTS {
        if attempt > 0 {
            ::tokio::time::sleep(super::ACCEPTED_REMOVAL_RETRY_DELAY).await;
        }
        match Box::pin(provisioner.removal(
            ctx,
            region,
            &replaced.physical_resource_id,
            // The declaration the stack holds for the resource, which is what a CHILD resource
            // is read back by its parent from.
            Some(&replaced.properties),
        ))
        .await
        {
            Ok(Removal::Pending(_)) => continue,
            _ => return,
        }
    }
}
