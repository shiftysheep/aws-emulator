// SPDX-License-Identifier: CC0-1.0

//! The free readings a stack's writers take of one RESOURCE RECORD: whether two revisions of a
//! declaration ask for the same resource, whose identity is not the deployment's to compute,
//! what a deployment disposed of, and what it installed.
//!
//! One file of [`super`]'s own concern, split out so the stack's own state and the readings its
//! passes make of a resource record each live in one place.

use super::*;

/// Whether two revisions of one declaration ask for the SAME resource: they state every
/// property whose change would RECREATE it alike ([`template::replacing_properties`] — the
/// type's create-only properties, and the name it takes its identity from where that name is
/// one of them), and the create-only VALUE inside each property whose change recreates it
/// conditionally ([`template::conditionally_replacing_paths`]).
///
/// A resource is created with such a property and no call of its owning service changes it,
/// so a declaration that states one differently asks for a NEW resource rather than for a
/// change to the one the stack has. A property the owning service's own update call DOES take
/// is not one of them, so restating it is a change to the resource that exists and the
/// identity in force carries forward: a service that identifies a resource by an id IT minted
/// renames the resource in place, so such a rename moves neither the resource nor the
/// identifier the stack publishes for it.
///
/// The same reading of "Update requires: `Replacement`" a change set's `RequiresRecreation`
/// details are computed from, so a preview cannot say a change recreates a resource that the
/// deployment then updates in place. Both revisions' lists are consulted, since the name
/// property either of them states is read off its own declaration; a type that publishes none
/// has nothing to compare, so the test is vacuous for it.
///
/// Visible to the rest of this service's state because the pass that gives a REPLACEMENT a
/// physical name of its own asks the same question
/// ([`super::replacing_update::rename_replacements`]): one predicate, so the record a
/// re-deploy carries forward and the resource a replacement is created beside cannot disagree
/// about what asks for a new resource.
pub(crate) fn declares_the_same_replacing_properties(
    existing: &StoredResource,
    resource: &StoredResource,
) -> bool {
    let same_properties = template::replacing_properties(
        &resource.resource_type,
        &resource.properties,
    )
    .into_iter()
    .chain(template::replacing_properties(
        &existing.resource_type,
        &existing.properties,
    ))
    .all(|property| existing.properties.get(&property) == resource.properties.get(&property));
    same_properties
        // ...and a property the owning service cannot take back OFF the resource, where this
        // declaration no longer states it: there is no call that clears it, so the resource the
        // stack has cannot become the one declared now
        // ([`template::unclearable_properties`]).
        && !template::removal_replaces(
            &resource.resource_type,
            &existing.properties,
            &resource.properties,
        )
        && template::conditionally_replacing_paths(&resource.resource_type)
            .iter()
            .all(|path| {
                template::property_at(&existing.properties, path)
                    == template::property_at(&resource.properties, path)
            })
}

/// Whether the identifier a resource of `resource_type` is known by is one that this
/// deployment cannot recompute, so a re-deploy carries the one in force FORWARD rather than
/// treating the resource as a different one.
///
/// Three cases, for the one reason: the OWNING SERVICE assigned the identifier
/// ([`template::identity_is_service_assigned`]), the resource's own PROVIDER did — for a
/// CUSTOM RESOURCE — or CLOUDFORMATION ITSELF minted it when the resource was created. "Ref
/// returns the physical ID of the resource", and a custom resource's is "a required custom
/// resource provider-defined physical ID that is unique for that provider"; a wait condition
/// handle's is the pre-signed URL this service published for it
/// ([`provisioning::wait_condition_handle`]), whose signing query no deployment could
/// recompute. The value the naming rules compute is only the stand-in a declaration is
/// resolved against until the real identifier exists. Without this a re-declaration of such a
/// resource would be read as a different one — created all over again, under a second
/// identifier, with the first abandoned.
///
/// A type whose identifier is an ADDRESS of the endpoint this emulator is served at
/// ([`template::identity_is_a_reported_address`]) is NOT one of them: such a value is
/// recomputable down to its authority, so what carries the recorded one forward is the record
/// matching the declaration under another spelling of one address
/// ([`adopt_identities_in_force`]) rather than the type alone.
pub(super) fn identity_is_assigned_elsewhere(resource_type: &str) -> bool {
    template::identity_is_service_assigned(resource_type)
        || resource_types::is_custom_resource(resource_type)
        || provisioning::wait_condition_handle::is_handle(resource_type)
}

/// The resource records a stack keeps once an operation has DISPOSED of its resources: a
/// deletion that completed, and the rollback of a create that removed again what it was
/// deploying.
///
/// Every resource the stack had installed, and every resource the disposed-of deployment
/// had ACTED ON ([`PendingDeployment::attempted`]), keeps a record at `DELETE_COMPLETE` as
/// of that instant. CloudFormation reports a resource of such a stack rather than
/// forgetting it — "For deleted stacks, ListStackResources returns resource information
/// for up to 90 days after the stack has been deleted" — and for a stack whose create was
/// rolled back those rows are the only per-resource view left: they are what names the
/// resource the rollback disposed of, under the logical id and the type the template
/// declared, and what a client waiting for a resource's cleanup to be confirmed observes.
/// A declaration the deployment never reached is not among them: nothing was created under
/// it and nothing disposed of it.
///
/// The record states no reason: the status says what became of the resource, and the
/// reason the create failed with belongs to the create's own event and to the stack's
/// `StackStatusReason`, not to the disposal that followed it.
///
/// The instant a record's status was updated is that RESOURCE's own: `finished_at` is when
/// the operation's walk finished each one ([`timeline`]), and `at` is the fallback for a
/// resource the walk recorded nothing for — one no owning service holds, which has no
/// deletion to go through.
///
/// A disposed record no longer claims the resource EXISTS anywhere: the operation took it
/// away in the service that owns it, so the record is reported with its identity and
/// without `materialised` — a later deletion of the stack asks nothing about it
/// ([`StoredStack::current_resources`]) and a later deployment cannot adopt it as a
/// resource that is already there.
pub(super) fn disposed_resources(
    installed: &[DeployedResource],
    deployment: Option<PendingDeployment>,
    at: SystemTime,
    finished_at: &BTreeMap<String, SystemTime>,
) -> Vec<DeployedResource> {
    let mut records: Vec<DeployedResource> = installed.to_vec();
    let PendingDeployment {
        resources,
        attempted,
        ..
    } = deployment.unwrap_or_default();
    let acted_on = resources
        .into_iter()
        .filter(|resource| attempted.contains(&resource.logical_id));
    for resource in acted_on {
        match records
            .iter_mut()
            .find(|record| record.resource.logical_id == resource.logical_id)
        {
            // The stack already had a record under that logical id: the operation disposed
            // of the resource as the deployment last computed it, so that is the record.
            Some(record) => record.resource = resource,
            None => records.push(DeployedResource::new(
                resource,
                resource_status::DELETE_COMPLETE,
                at,
            )),
        }
    }
    for record in &mut records {
        record.status = resource_status::DELETE_COMPLETE.to_string();
        record.status_timestamp = finished_at
            .get(&record.resource.logical_id)
            .copied()
            .unwrap_or(at);
        record.status_reason = None;
        record.resource.materialised = false;
    }
    records
}

/// Whether the stack really HOLDS the resource a record describes, and so whether a
/// deployment that declares its logical id again CHANGES a resource or CREATES one.
///
/// A record the stack kept at `DELETE_COMPLETE` is a resource an operation took away, and one
/// whose create the service that owns the resource REFUSED describes a resource that does not
/// exist there ([`provisioning::already_deployed`]) — neither is a resource to change, so the
/// next deployment that declares it creates it and reports it as created.
///
/// The ONE place that question is answered for a stack's own records, so what a resource
/// reports while the operation is under way ([`StoredStack::in_progress_status_of`]), what it
/// reports once the operation finished ([`installed_resources`]) and what a PLAN over the
/// stack says about it ([`super::change_plan`]) cannot disagree, and none of them can
/// disagree with what the deployment walk really did.
pub(crate) fn holds_the_resource(record: &DeployedResource) -> bool {
    record.status != resource_status::DELETE_COMPLETE
        && provisioning::already_deployed(&record.resource)
}

/// The resources a completed create or update leaves the stack with, each carrying the
/// resource-level status that operation left it in.
///
/// `StackResource$ResourceStatus` is the resource's "Current status" and
/// `StackResource$Timestamp` the "Time the status was updated", so a resource the
/// operation materialised for the first time reports the create's completion, one it
/// changed reports that completion as an update, and one it left exactly as it found it
/// keeps the status and the instant it already carried: nothing about that resource's
/// status was updated, so its timestamp must not move.
///
/// A resource whose RECORD the operation left unchanged is not always one it left alone: the
/// stack's tags are the tags of the resources it manages, so a deployment that states them
/// differently updates a resource whose declaration is untouched and whose record therefore
/// compares equal. `walked` is what the operation's own walk did to each resource it acted on
/// ([`StoredStack::walked_resource_statuses`]), so such a resource reports that update rather
/// than the status it carried before it.
///
/// The instant a resource's status was updated is that RESOURCE's own: `finished_at` is
/// when the operation's walk finished each one ([`timeline`]), and `at` is the fallback for
/// a resource the walk recorded nothing for.
pub(super) fn installed_resources(
    previous: &[DeployedResource],
    deployed: Vec<StoredResource>,
    at: SystemTime,
    finished_at: &BTreeMap<String, SystemTime>,
    walked: &BTreeMap<String, String>,
) -> Vec<DeployedResource> {
    deployed
        .into_iter()
        .map(|resource| {
            let updated_at = finished_at
                .get(&resource.logical_id)
                .copied()
                .unwrap_or(at);
            match previous
                .iter()
                .find(|before| before.resource.logical_id == resource.logical_id)
            {
                // Deployed before and identical: this operation touched the resource only if
                // its walk acted on it, which a re-tagging does.
                Some(before) if before.resource == resource => {
                    match walked.get(&resource.logical_id) {
                        Some(status) => DeployedResource::new(resource, status, updated_at),
                        None => before.clone(),
                    }
                }
                // The stack HELD the resource under this logical id and it is now different:
                // the operation updated it.
                Some(before) if holds_the_resource(before) => DeployedResource::new(
                    resource,
                    resource_status::UPDATE_COMPLETE,
                    updated_at,
                ),
                // The stack held no such resource — it had no record at all, or one that
                // describes a resource the services that own it do not hold: the operation
                // created it.
                _ => DeployedResource::new(
                    resource,
                    resource_status::CREATE_COMPLETE,
                    updated_at,
                ),
            }
        })
        .collect()
}
