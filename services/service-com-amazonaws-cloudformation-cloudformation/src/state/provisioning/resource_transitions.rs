// SPDX-License-Identifier: CC0-1.0

use super::*;

/// One transition a stack operation made ONE of its resources go through, as
/// CloudFormation records a `StackEvent` for it.
///
/// A stack operation is not one transition but a walk over the template's resources, and
/// CloudFormation records the walk: an `*_IN_PROGRESS` event when it starts acting on a
/// resource, a second one that says the create was initiated in the service that owns it,
/// and a `*_COMPLETE` or `*_FAILED` event when that service has answered.
/// That is what names the resource a deployment failed on, and what carries the owning
/// service's own refusal ([`Self::reason`]) — neither of which the STACK's own events can
/// say, since they describe the operation as a whole.
///
/// WHEN each of those happened is not recorded here. The calls below run in-process, one
/// after another, so the wall clock while they return says nothing about the walk: the
/// instant a resource was scheduled and the instant it finished follow from the dependency
/// graph and from the signals a wait condition waited for, which is
/// [`crate::state::timeline`]'s to compute.
///
/// Collected here rather than written straight to the store because the calls that make a
/// resource exist run with the store UNLOCKED: the operation that drove them records them
/// on the stack ([`crate::state::StoredStack::schedule_resource_events`]) when it takes the lock
/// again.
#[derive(Debug, Clone)]
pub struct ResourceTransition {
    /// `StackEvent$LogicalResourceId`: the name the template gives the resource.
    pub logical_id: String,
    /// `StackEvent$ResourceType`.
    pub resource_type: String,
    /// `StackEvent$PhysicalResourceId`, which a resource nothing has created yet — and one
    /// whose create was refused — does not have.
    pub physical_resource_id: Option<String>,
    /// `StackEvent$ResourceStatus`, from the model's `ResourceStatus` enum
    /// ([`crate::state::resource_status`]).
    pub status: String,
    /// `StackEvent$ResourceStatusReason`: "Success/failure message associated with the
    /// resource" — the owning service's refusal for a failed transition, and nothing for
    /// one that succeeded.
    pub reason: Option<String>,
    /// `StackEvent$DetailedStatus`, for a transition that carries one — a record a resumed
    /// operation replays from an event that already carried it. The records a provisioning
    /// makes itself carry none: nothing about a resource's own progress is reported through
    /// this member ([`crate::state::detailed_status`]).
    pub detailed_status: Option<&'static str>,
    /// `StackEvent$ResourceProperties`: "BLOB of the properties used to create the
    /// resource" — the properties document the template declares for it, which is what the
    /// deployment asked the owning service for.
    pub resource_properties: Option<String>,
    /// The HOOK INVOCATION this record reports, for an event that reports one rather than a
    /// transition of the resource ([`hooks::HookInvocation`]): a Hook is invoked AGAINST a
    /// resource, so both records of each invocation are recorded on that resource's event
    /// stream, carrying the resource's in-progress status and the Hook members.
    ///
    /// `None` for every event that reports what the deployment itself did to the resource.
    pub hook: Option<hooks::HookInvocation>,
    /// The NAME-CONFLICT validation result this transition's failure also owes, for a
    /// transition that reports a custom-named resource CloudFormation itself refused because
    /// the identifier its declaration states is already taken
    /// ([`crate::state::early_validation::name_conflict_failure`]).
    ///
    /// The conflict is CloudFormation's own finding rather than an owning service's report, so
    /// the operation records WHICH validation failed on the declaration beside the resource's
    /// own failed transition: the resource event says what happened to the resource, and the
    /// validation result says which check found the collision and at which element of the
    /// template ([`crate::state::StoredStack::schedule_resource_events`] is what records it).
    ///
    /// `None` for every other transition — nothing but a name conflict is a validation result.
    pub name_conflict: Option<crate::state::StoredValidationFailure>,
}

impl ResourceTransition {
    /// The transition a resource is STARTING: `*_IN_PROGRESS`, reporting the identifier the
    /// resource has at that point — the one it already carries for a change to, or the
    /// removal of, a resource that exists.
    ///
    /// The walk opens a transition this way only for a resource that IS there: a create's own
    /// opening transition names no instance yet ([`Self::creating`]).
    pub(super) fn starting(resource: &StoredResource, status: &str) -> Self {
        Self {
            logical_id: resource.logical_id.clone(),
            resource_type: resource.resource_type.clone(),
            physical_resource_id: crate::state::physical_resource_id(resource),
            status: status.to_string(),
            reason: None,
            detailed_status: None,
            resource_properties: resource.properties_blob(),
            hook: None,
            name_conflict: None,
        }
    }

    /// The transition that OPENS a resource's create before anything exists: `status` is
    /// `CREATE_IN_PROGRESS` for a resource the stack does not have, and the UPDATE's own
    /// in-progress status for one this deployment REPLACES ([`Replacing`]), with that
    /// replacement's `reason` beside it.
    ///
    /// `StackEvent$PhysicalResourceId` is "the name or unique identifier associated with
    /// the physical instance of the resource", and there is no such instance yet, so this
    /// event names an EMPTY one — the member is reported, and what it reports is that
    /// nothing has been created under it so far.
    pub(super) fn creating(resource: &StoredResource, status: &str, reason: Option<&'static str>) -> Self {
        Self {
            physical_resource_id: Some(String::new()),
            reason: reason.map(ToString::to_string),
            ..Self::starting(resource, status)
        }
    }

    /// The transition that OPENS the update of a resource whose replacement has to DELETE the
    /// physical resource the stack has before creating the one that replaces it
    /// ([`crate::state::template::replacement_deletes_first`]).
    ///
    /// `StackEvent$PhysicalResourceId` is "the name or unique identifier associated with the
    /// physical instance of the resource", and the instance this transition is about is the one
    /// the logical resource still carries: nothing has been created yet, and what happens next
    /// is that THIS instance is taken down. The records of the create that follows name the
    /// instance that replaces it.
    pub(super) fn opening_on(resource: &StoredResource, replaced: &StoredResource, status: &str) -> Self {
        Self {
            physical_resource_id: crate::state::physical_resource_id(replaced),
            ..Self::starting(resource, status)
        }
    }

    /// The transition that reports the create of a resource was INITIATED: the second — and
    /// LAST — in-progress event CloudFormation records for it, once the request to create it
    /// has gone to the service that owns it, naming the identifier it is being created
    /// under. `status` is the one the opening transition carried.
    ///
    /// A provisioning records exactly these two in-progress events for a logical resource and
    /// then its terminal one: nothing stands between this record and the `*_COMPLETE` or
    /// `*_FAILED` that ends the transition, whatever the type and whichever operation is
    /// creating it.
    pub(super) fn initiated(resource: &StoredResource, status: &str) -> Self {
        Self {
            reason: Some(crate::state::RESOURCE_CREATION_INITIATED.to_string()),
            ..Self::finished(resource, status, None)
        }
    }

    /// Record every TERMINAL transition a resource this walk created owes: the status its
    /// create reached, and — where the create's records are not the logical resource's last
    /// word ([`Reporting::closing`]) — the status its own operation closes on.
    ///
    /// Appended one at a time, holding no pair of them in the caller's frame: the walk that
    /// calls this is one async state machine over every resource of a template, and what it
    /// keeps live across the calls it makes is what takes a deployment of a wide template
    /// past the thread's stack.
    pub(super) fn record_completed(
        transitions: &mut Vec<Self>,
        resource: &StoredResource,
        reporting: Reporting,
    ) {
        transitions.push(Self::finished(resource, reporting.completed, None));
        if let Some(closing) = reporting.closing {
            transitions.push(Self::finished(resource, closing, None));
        }
    }

    /// The transition a resource FINISHED: the status it reached, the identifier it carries
    /// now, and the reason a failure came with.
    /// Record every FAILED transition a resource this walk could not create owes: the
    /// create's own failed status where the walk had already begun that create
    /// ([`Reporting::create_failed`]), and the status the logical resource's own operation
    /// closes on — both carrying the reason nothing was created.
    ///
    /// A replacement that DELETED the resource it replaces before creating the one that
    /// replaces it has already reported the delete pair of the instance that is gone, so a
    /// create that then fails is reported as the create it was and the logical resource's
    /// UPDATE closes on its own failure after it: a client reading the event stream sees that
    /// the old instance was removed, that the new one was not created, and that the update
    /// failed. Every other walk's create has one failed status, which is the one its failure
    /// is reported under.
    ///
    /// Appended one at a time for the reason [`Self::record_completed`] records.
    pub(super) fn record_failed(
        transitions: &mut Vec<Self>,
        resource: &StoredResource,
        reporting: Reporting,
        reason: String,
    ) {
        if let Some(create_failed) = reporting.create_failed {
            // The resource this one replaces has already been taken down by the time any of
            // these failures lands, so what the logical resource is doing is being CREATED:
            // its create's own in-progress record stands ahead of the failure, exactly as the
            // opening transition of a first create does.
            transitions.push(Self::initiated(resource, reporting.in_progress));
            transitions.push(Self::failed(resource, create_failed, reason.clone()));
        }
        transitions.push(Self::failed(resource, reporting.failed, reason));
    }

    pub(super) fn finished(resource: &StoredResource, status: &str, reason: Option<String>) -> Self {
        Self {
            logical_id: resource.logical_id.clone(),
            resource_type: resource.resource_type.clone(),
            physical_resource_id: crate::state::physical_resource_id(resource),
            status: status.to_string(),
            reason,
            detailed_status: None,
            resource_properties: resource.properties_blob(),
            hook: None,
            name_conflict: None,
        }
    }

    /// The transition a resource failed: as [`Self::finished`], with no identifier — the
    /// event names the physical INSTANCE of the resource, and a create that failed made none.
    ///
    /// The RECORD is the other reading, and the other member: a resource CloudFormation issued
    /// a create for goes on reporting the identifier it issued that create under
    /// ([`crate::state::physical_resource_id`]), which is the handle a client auditing the failed
    /// deployment has.
    pub(super) fn failed(resource: &StoredResource, status: &str, reason: String) -> Self {
        Self {
            physical_resource_id: None,
            ..Self::finished(resource, status, Some(reason))
        }
    }

    /// The same transition, carrying the sentence CloudFormation words for what it is DOING
    /// — as distinct from a refusal, which is the reason a failed transition carries.
    ///
    /// `StackEvent$ResourceStatusReason` is "Success/failure message associated with the
    /// resource", and the events that report a resource being put back carry such a message
    /// on both halves of the pair ([`failed_resource`]).
    pub(super) fn because(mut self, reason: &str) -> Self {
        self.reason = Some(reason.to_string());
        self
    }

    /// The same transition, reporting the properties the deployment ASKED the owning service
    /// for rather than the ones the resource carries now.
    ///
    /// `StackEvent$ResourceProperties` is "BLOB of the properties used to create the
    /// resource": what each event reports is the declaration THIS transition applied. For a
    /// resource the stack already has, the record carries the configuration really in force
    /// until the owning service has taken the new one ([`carry_forward`]) — so a transition of
    /// a change in flight, and the failed transition of a change that service refused, would
    /// otherwise report the document the deployment was replacing instead of the one it
    /// submitted, and a client reading the event stream of a failed update could not see what
    /// was asked for. The revert of such a change reports the configuration IT applies, which
    /// is the one in force, so nothing there goes through here.
    pub(super) fn applying(mut self, properties: &::serde_json::Value) -> Self {
        self.resource_properties = crate::state::template::event_properties_blob(properties);
        self
    }
}

/// The statuses one resource's transitions are reported under in the walk that CREATES it,
/// the verb its failure is summarised with, and the reason its opening transition carries.
///
/// A resource the stack does not have is CREATED, and its events are the `CREATE_*` ones. A
/// resource the stack HAS, under an identity this deployment no longer asks for, is being
/// REPLACED: CloudFormation creates the new physical resource as part of the update that
/// asked for it, so the events are that UPDATE's own and the one that opens them says why
/// the resource is being created at all ([`crate::state::RESOURCE_REPLACEMENT_IN_PROGRESS`]) — which
/// is what tells a client polling the stack that the resource it had was replaced rather than
/// created for the first time. The old physical resource's removal is reported separately,
/// when the update's cleanup takes it down.
///
/// A replacement whose owning service cannot hold both resources at once is reported
/// differently, because what it DOES is different: it deletes the resource the stack has
/// before it creates the one that replaces it
/// ([`crate::state::template::replacement_deletes_first`]), so its records are the logical
/// resource's UPDATE opening on the instance it still has, the delete pair of that instance
/// ([`take_down_replaced_resource`]), the CREATE pair of the instance that replaces it, and
/// then the UPDATE this resource closes on ([`Self::closing`]). There is no window in which
/// both exist, and the events are what say so.
#[derive(Debug, Clone, Copy)]
pub(super) struct Reporting {
    /// The status the resource's LEADING transition carries — the one that reports the
    /// deployment has reached this resource, before anything is asked of the owning service.
    pub(super) opening: &'static str,
    /// The status the resource's initiated transition carries.
    pub(super) in_progress: &'static str,
    /// The status it reaches once the owning service has created it.
    pub(super) completed: &'static str,
    /// The status it reaches when nothing created it.
    pub(super) failed: &'static str,
    /// The verb the stack-level summary names this resource's failure under
    /// ([`crate::state::resource_failure_summary`]).
    pub(super) action: &'static str,
    /// The reason the opening transition carries, which only a replacement has.
    pub(super) opening_reason: Option<&'static str>,
    /// The status the LOGICAL resource's own operation closes on where the create's terminal
    /// record is not the last one it owes: a replacement reported as the CREATE of the
    /// instance that replaces the deleted one still closes on the UPDATE that asked for it.
    /// `None` for a walk whose create's own terminal status is the resource's last word.
    pub(super) closing: Option<&'static str>,
    /// The status the CREATE's own failure is reported under, where that create is not the
    /// whole of what the logical resource reports ([`Self::closing`] is its counterpart on the
    /// way that ends well): the create of the instance that replaces a DELETED one failed as a
    /// create, and the resource's own update then closes on [`Self::failed`].
    ///
    /// `None` for a walk whose create's own failed status IS the resource's last word, which
    /// is every create that had nothing to take down first.
    pub(super) create_failed: Option<&'static str>,
}

impl Reporting {
    /// How a resource of the creating walk is reported: `replacing` is whether the stack
    /// already has this logical resource under an identity this declaration no longer asks
    /// for, `deletes_first` whether that replacement has to take the resource it has down
    /// before creating the one that replaces it, and `express` the deployment mode a create's
    /// verb depends on ([`crate::state::create_action`]).
    pub(super) fn of(replacing: bool, deletes_first: bool, express: bool) -> Self {
        if deletes_first {
            return Self {
                opening: crate::state::resource_status::UPDATE_IN_PROGRESS,
                // What this walk does to the resource that replaces the deleted one is CREATE
                // it, which is what its own records report; the announcement a
                // create-before-delete replacement opens with is the delete's own reason
                // here instead ([`crate::state::RESOURCE_REPLACEMENT_DELETES_FIRST`]).
                in_progress: crate::state::resource_status::CREATE_IN_PROGRESS,
                completed: crate::state::resource_status::CREATE_COMPLETE,
                failed: crate::state::resource_status::UPDATE_FAILED,
                action: crate::state::failed_action::UPDATE,
                opening_reason: None,
                closing: Some(crate::state::resource_status::UPDATE_COMPLETE),
                // ...and a create that fails once that delete has gone through is reported as
                // the failed create it was, before the resource's own update closes on its
                // failure ([`ResourceTransition::record_failed`]).
                create_failed: Some(crate::state::resource_status::CREATE_FAILED),
            };
        }
        if replacing {
            Self {
                opening: crate::state::resource_status::UPDATE_IN_PROGRESS,
                in_progress: crate::state::resource_status::UPDATE_IN_PROGRESS,
                completed: crate::state::resource_status::UPDATE_COMPLETE,
                failed: crate::state::resource_status::UPDATE_FAILED,
                action: crate::state::failed_action::UPDATE,
                opening_reason: Some(crate::state::RESOURCE_REPLACEMENT_IN_PROGRESS),
                closing: None,
                create_failed: None,
            }
        } else {
            Self {
                opening: crate::state::resource_status::CREATE_IN_PROGRESS,
                in_progress: crate::state::resource_status::CREATE_IN_PROGRESS,
                completed: crate::state::resource_status::CREATE_COMPLETE,
                failed: crate::state::resource_status::CREATE_FAILED,
                action: crate::state::create_action(express),
                opening_reason: None,
                closing: None,
                create_failed: None,
            }
        }
    }
}
