// SPDX-License-Identifier: CC0-1.0

//! The ORDER an operation resolves the resource its call is OF in, where EC2 resolves it ahead
//! of refusing the request for a rule the MODEL declares.
//!
//! ## The rule this implements
//!
//! A refusal states the FIRST thing the service found wrong, and WHICH of two faults it finds
//! first is part of the contract: a client probing whether a resource is still there has to
//! read "that resource is gone" rather than "your request was malformed", or it fixes a
//! parameter that was never the problem. EC2 resolves the resource a request NAMES — the form
//! of its id, then whether the account holds anything under it — before it answers for the
//! request's own parameter values, so a request that both names an absent resource and carries
//! a value outside a modelled rule is refused with that resource's own
//! `Invalid<Kind>ID.NotFound`, naming the id as the request sent it.
//!
//! The recorded refusals this is read off span every rule the model declares: a value outside a
//! declared enum catalog (`CreateMacSystemIntegrityProtectionModificationTask` with a SIP
//! setting outside its catalog, `CreateVpnConcentrator` with a type outside its own,
//! `ModifyInstanceCpuOptions` with a nested-virtualization value outside its own,
//! `ModifyTransitGatewayAttachmentNatConfiguration` with a system-route value outside its own,
//! and `CreateInstanceExportTask` with a container format outside its own — each answered with
//! the id's own refusal rather than with the constraint), a list LONGER than
//! its `@length` publishes (`DisableInstanceSqlHaStandbyDetections` with one entry past the
//! bound), a `@required` member the request left out (`SearchTransitGatewayRoutes` sent with no
//! filter at all, answered with the route table's own `InvalidRouteTableID.NotFound`) and a
//! page size outside its member's `@range` (`GetIpamPoolAllocations` for a pool the account does
//! not hold).
//!
//! ## Where it falls in the sequence
//!
//! The framework's own reader applies every rule the model declares while it BUILDS the input,
//! so by the time a handler runs there is nothing left to resolve first: the resolution is
//! therefore stated at the one seam where the framework asks this service to word such a
//! refusal ([`super::EmulatedService::override_refusal`]). The request's own id members are read
//! ahead of dispatch, where the request and the Region it was signed for are both at hand
//! ([`reading_addressed_resource`]), and the STORE is read only once the framework has actually
//! refused the request ([`unresolved_resource_refusal`]) — so a request the framework accepts is
//! served by its operation exactly as before, and the resolution costs it nothing.
//!
//! The refusal is worded by the SAME `crate::state` resolvers the operation's own handler
//! answers with, so the answer given here and the answer given there cannot drift apart.
//!
//! ## What it costs a request it is not about
//!
//! One comparison of the routing key per request, and for an operation this module carries a
//! single pass over the request's form fields. The store is read only for a request the
//! framework refused, which is a request nothing was performed for.

use ::std::cell::RefCell;

use aws_smithy_runtime_api::http::Request as RtRequest;
use smithy_server_runtime::Refused;

use crate::scaffolded::Scaffolded;
use crate::state::ComAmazonawsEc2Amazonec2State as Ec2State;

/// How one operation resolves the ids a request names it: the resolution ITSELF, which is the
/// one `crate::state` reader the operation's handler resolves them through, so the two answer
/// one refusal.
///
/// The ids are handed over as a list because the member may be one (`InstanceId`) or many
/// (`InstanceId.1`, `InstanceId.2`, …), and a resolver that takes one id answers for each in
/// the order the request named them.
type Resolution = fn(&Ec2State, &str, &[String]) -> Result<(), Scaffolded<()>>;

/// One operation whose resource resolution is answered ahead of a refusal the MODEL's own rules
/// have earned the request.
struct AddressedResource {
    /// The operation's own name, which is the routing key a request names it by.
    operation: &'static str,
    /// The field the request carries the id under, as the ec2Query wire keys the member — its
    /// `@ec2QueryName`, else its `@xmlName`, else the member name. Matched without regard to
    /// case, and with the `.<index>` suffix a flattened list writes its entries under, the way
    /// this front door reads every request key.
    field: &'static str,
    /// How the id resolves.
    resolve: Resolution,
}

/// Every operation this front door makes the resolution for, with the member it names its
/// resource through.
///
/// An operation belongs here once this crate can resolve the id its call is OF: the resolution
/// is then the one its handler makes, stated ahead of the framework's constraint walk rather
/// than behind it. Each row names the member as
/// `smithy_query(query="operation",operation="<Op>")` declares it.
const ADDRESSED_RESOURCES: &[AddressedResource] = &[
    AddressedResource {
        operation: "CreateMacSystemIntegrityProtectionModificationTask",
        field: "InstanceId",
        resolve: resolve_instance,
    },
    AddressedResource {
        operation: "CreateInstanceExportTask",
        field: "InstanceId",
        resolve: resolve_exported_instance,
    },
    AddressedResource {
        operation: "ModifyInstanceCpuOptions",
        field: "InstanceId",
        resolve: resolve_instance,
    },
    AddressedResource {
        operation: "EnableInstanceSqlHaStandbyDetections",
        field: "InstanceId",
        resolve: resolve_instance_batch,
    },
    AddressedResource {
        operation: "DisableInstanceSqlHaStandbyDetections",
        field: "InstanceId",
        resolve: resolve_instance_batch,
    },
    AddressedResource {
        operation: "CreateVpnConcentrator",
        field: "TransitGatewayId",
        resolve: resolve_transit_gateway,
    },
    AddressedResource {
        operation: "ModifyTransitGatewayAttachmentNatConfiguration",
        field: "TransitGatewayAttachmentId",
        resolve: resolve_transit_gateway_attachment,
    },
    AddressedResource {
        operation: "SearchTransitGatewayRoutes",
        field: "TransitGatewayRouteTableId",
        resolve: resolve_transit_gateway_route_table,
    },
    AddressedResource {
        operation: "GetIpamPoolAllocations",
        field: "IpamPoolId",
        resolve: resolve_ipam_pool,
    },
    AddressedResource {
        operation: "AssociateNetworkingFlexCostAllocationPolicy",
        field: "FcaPolicyId",
        resolve: resolve_flex_cost_allocation_policy,
    },
];

/// Resolve ONE instance the request names, through the reading that tells a value outside the
/// form EC2 issues from an id inside it the account holds no instance under
/// (`crate::state::require_known_instance`).
fn resolve_instance(store: &Ec2State, region: &str, ids: &[String]) -> Result<(), Scaffolded<()>> {
    for instance_id in ids {
        crate::state::require_known_instance(store, region, instance_id)?;
    }
    Ok(())
}

/// Resolve the instance an EXPORT TASK is OF, the way
/// `crate::ops::create_instance_export_task` resolves it: the VM export surface reports an id
/// the account holds no instance under as a PARAMETER it cannot accept rather than as a
/// resource that is missing ([`crate::state::require_exportable_instance`]), so this
/// resolution answers that surface's own sentence rather than the `NotFound` the instance
/// operations answer.
fn resolve_exported_instance(
    store: &Ec2State,
    region: &str,
    ids: &[String],
) -> Result<(), Scaffolded<()>> {
    for instance_id in ids {
        crate::state::require_exportable_instance(store, region, instance_id)?;
    }
    Ok(())
}

/// Resolve a BATCH of instances, the way the batches that name one id in their refusal resolve
/// theirs (`crate::state::require_known_instances_in_order`).
fn resolve_instance_batch(
    store: &Ec2State,
    region: &str,
    ids: &[String],
) -> Result<(), Scaffolded<()>> {
    crate::state::require_known_instances_in_order(store, region, ids)
}

/// Resolve the transit gateway a create attaches its resource to: the FORM of the id first,
/// through the one screen every operation that resolves a `TransitGatewayId` asks, and then
/// whether the account holds a gateway in service under it — the resolution
/// `crate::ops::create_vpn_concentrator` makes, in the sentence it was recorded answering.
fn resolve_transit_gateway(
    store: &Ec2State,
    region: &str,
    ids: &[String],
) -> Result<(), Scaffolded<()>> {
    // A transit gateway is placed in a Region by its own ARN rather than by the request's
    // scope, and the create resolves it without regard to the signed Region, so the Region is
    // not read here either.
    let _ = region;
    for transit_gateway_id in ids {
        crate::state::require_well_formed_transit_gateway_id(transit_gateway_id)?;
        if !store.holds_transit_gateway_in_service(transit_gateway_id) {
            return Err(crate::state::transit_gateway_id_does_not_exist(
                transit_gateway_id,
            ));
        }
    }
    Ok(())
}

/// Resolve the transit gateway attachment a modification is OF, the way
/// `crate::ops::modify_transit_gateway_attachment_nat_configuration` resolves it: the form of
/// the id before any lookup, then the one id space every attachment kind shares.
fn resolve_transit_gateway_attachment(
    store: &Ec2State,
    region: &str,
    ids: &[String],
) -> Result<(), Scaffolded<()>> {
    // An attachment is reached by id alone, as the handler reaches it.
    let _ = region;
    for attachment_id in ids {
        crate::state::require_well_formed_transit_gateway_attachment_id(attachment_id)?;
        if !store.transit_gateway_attachments.contains_key(attachment_id) {
            return Err(crate::state::invalid_transit_gateway_attachment_id_not_found(
                attachment_id,
            ));
        }
    }
    Ok(())
}

/// Resolve the transit gateway route table a search is OF
/// (`crate::state::require_known_transit_gateway_route_table`).
fn resolve_transit_gateway_route_table(
    store: &Ec2State,
    region: &str,
    ids: &[String],
) -> Result<(), Scaffolded<()>> {
    let _ = region;
    for route_table_id in ids {
        crate::state::require_known_transit_gateway_route_table(store, route_table_id)?;
    }
    Ok(())
}

/// Resolve the IPAM pool a read of allocations is OF
/// (`crate::state::require_known_ipam_pool`).
fn resolve_ipam_pool(store: &Ec2State, region: &str, ids: &[String]) -> Result<(), Scaffolded<()>> {
    let _ = region;
    for ipam_pool_id in ids {
        crate::state::require_known_ipam_pool(store, ipam_pool_id)?;
    }
    Ok(())
}

/// Resolve the flex cost allocation policy an association is OF: the FORM of its id, which is
/// read where the id is read — a value outside the form
/// `FlexCostAllocationPolicyId`'s own pattern publishes names no policy this account was ever
/// issued, so it is answered with that id kind's own `Malformed` code whatever else the request
/// got wrong (`crate::state::flex_cost_allocation_policy_id_is_well_formed`).
///
/// Whether the account HOLDS a policy under a well-formed id is left to the operation's own
/// handler: the recorded refusals of this operation answer a request whose other parameters break
/// a rule of the model with THAT parameter's refusal, so the store is only reached for a request
/// the model admits.
fn resolve_flex_cost_allocation_policy(
    store: &Ec2State,
    region: &str,
    ids: &[String],
) -> Result<(), Scaffolded<()>> {
    // A policy belongs to the account rather than to one Region of it, the Region it was created
    // in being carried by its own ARN, so neither the Region nor the store decides anything here.
    let _ = (region, store);
    for fca_policy_id in ids {
        if !crate::state::flex_cost_allocation_policy_id_is_well_formed(fca_policy_id) {
            return Err(crate::state::invalid_flex_cost_allocation_policy_id(
                fca_policy_id,
            ));
        }
    }
    Ok(())
}

/// The ids ONE request names its resource by, and how they resolve: what
/// [`reading_addressed_resource`] reads out of the request and
/// [`unresolved_resource_refusal`] answers from.
#[derive(Debug, Clone)]
struct Addressed {
    /// The Region the request was signed for, which is the Region its resources are in.
    region: String,
    /// The ids the request stated under the operation's own id member, in the order it stated
    /// them and each exactly as it was sent.
    ids: Vec<String>,
    /// The resolution the operation makes of them.
    resolve: Resolution,
}

thread_local! {
    /// The resource this thread's request names, held from the read of the request until the
    /// call is answered.
    ///
    /// # The invariant this rests on
    ///
    /// The two sides of it are one poll apart and nothing is awaited between them: this front
    /// door reads the request's id members in front of dispatch, and the framework's sequence
    /// then builds the input, walks it against the model's rules and asks the service to word
    /// any violation it found without yielding
    /// (`smithy_server_runtime::run_operation_http`). So the ids read back are the ids of the
    /// call being refused. A refusal against the model's rules is only ever found while that
    /// input is built, which is inside the dispatch this slot was filled ahead of.
    ///
    /// The run about to serve a call CLEARS the slot ([`forget_addressed_resource`]) before
    /// anything is dispatched, so an empty slot — which is what every operation this module
    /// carries no row for reads — words the refusal the way it was worded before, never from
    /// another call's request.
    static ADDRESSED: RefCell<Option<Addressed>> = const { RefCell::new(None) };
}

/// Forget whatever resource this thread may still hold, before a call is served.
pub fn forget_addressed_resource() {
    ADDRESSED.with(|slot| *slot.borrow_mut() = None);
}

/// Hold the resource `req` names, for an operation this front door makes the resolution for.
///
/// `operation` is the operation's own name, which is the routing key the request named and only
/// for a key the routing table serves, so nothing here can be reached by a value the body chose.
/// A request that states no value at all for the member names no resource to resolve — the
/// member it left out is the refusal IT has earned — so the slot is left empty for one, as it is
/// for a DRY RUN, whose verdict every operation answers from its own place in its own sequence.
pub fn reading_addressed_resource(
    operation: &str,
    req: &RtRequest,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) {
    let Some(addressed) = ADDRESSED_RESOURCES
        .iter()
        .find(|row| row.operation == operation)
    else {
        return;
    };
    // The one reading of an ec2Query parameter list this front door's gates share, under the
    // bound they all read it with ([`super::request_parameters`]).
    let fields: Vec<(String, String)> = super::request_parameters::request_parameters(
        req,
        super::request_parameters::MAX_PARAMETERS_READ,
    )
    .map(|(name, value)| (name.into_owned(), value.into_owned()))
    .collect();
    // "Checks whether you have the required permissions for the action, without actually making
    // the request" (`DryRun`): the flag's verdict is about the CALLER, and each operation
    // answers it from its own place in its own sequence — several of them ahead of resolving
    // anything at all ([`super::dry_run`]) — so a dry run is left to the operation whichever one
    // this is.
    if fields.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case(DRY_RUN_FIELD) && value.eq_ignore_ascii_case("true")
    }) {
        return;
    }
    // The ids the request stated under the member, in the order the framework's own reader
    // hands them to a handler rather than in the order the form fields happen to sit: a
    // flattened list is read by ASCENDING INDEX ([`stated_at`]), and one instance gets one
    // answer however many times the request names it — the same reading the batch handlers take
    // ([`crate::state::deduplicate_ids`]) — so the refusal this answers names the id the
    // handler's own refusal would name, whatever order or repetition the request wrote.
    let mut stated: Vec<(u64, String)> = fields
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .filter_map(|(name, value)| Some((stated_at(addressed.field, &name)?, value)))
        .collect();
    stated.sort_by_key(|(index, _)| *index);
    let mut ids: Vec<String> = Vec::with_capacity(stated.len());
    for (_, id) in stated {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return;
    }
    let held = Addressed {
        region: crate::state::request_region(ctx.parts()),
        ids,
        resolve: addressed.resolve,
    };
    ADDRESSED.with(|slot| *slot.borrow_mut() = Some(held));
}

/// The field carrying the `DryRun` flag, whose own verdict this resolution never stands in
/// front of.
const DRY_RUN_FIELD: &str = "DryRun";

/// WHERE the request key `name` states the member keyed as `field`: `Some(0)` for the member's
/// own key, `Some(<index>)` for one of the `<field>.<index>` positions a flattened list writes
/// its entries under, and `None` for a key that states something else.
///
/// A key is caller text of any shape, so the reading is total over it: the field is compared
/// over BYTES, because a character boundary inside its width is not an index this may take, and
/// what follows it has to be an INDEX — decided by the one reading of a flattened-list position
/// this front door has ([`super::unrecognized_parameters::is_an_index`]), so the two gates that
/// place one cannot drift. A key that merely CONTAINS the member's name, or states a member of
/// a structure nested under it, names something else.
fn stated_at(field: &str, name: &str) -> Option<u64> {
    if name.eq_ignore_ascii_case(field) {
        return Some(0);
    }
    let bytes = name.as_bytes();
    if !bytes
        .get(..field.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(field.as_bytes()))
        || bytes.get(field.len()) != Some(&b'.')
    {
        return None;
    }
    let index = name.get(field.len() + 1..)?;
    if !super::unrecognized_parameters::is_an_index(index) {
        return None;
    }
    index.parse::<u64>().ok()
}

/// The refusal the resolution of the resource this request names gives, or `None` when it
/// resolves — or when the request names none this front door resolves, which is every request
/// but one naming an operation [`ADDRESSED_RESOURCES`] carries.
///
/// Asked by [`super::EmulatedService::override_refusal`] for a request the framework refused
/// against a rule the MODEL declares, so a request that was going to be SERVED never reaches
/// this and the store is not read for one.
pub fn unresolved_resource_refusal<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Refused> {
    let held = ADDRESSED.with(|slot| slot.borrow().clone())?;
    let handle = crate::state::service_state(engine)?;
    let mut store = handle.lock();
    // A move the clock already made due was owed whether or not anybody called, so it is
    // applied before this read, exactly as the handler applies it.
    store.materialize_due_transitions();
    refused((held.resolve)(&store, &held.region, &held.ids).err()?)
}

/// `refusal` as the code and the sentence the caller is answered with.
///
/// Only this service's own coded refusals can be stated this way, which is every refusal the
/// resolutions above answer; anything else keeps the framework's own rendering rather than
/// being restated here.
fn refused(refusal: Scaffolded<()>) -> Option<Refused> {
    match refusal {
        Scaffolded::ServiceError(error) => {
            // The AUDIT leg of this refusal ([`super::management_events`]): a call refused for
            // the resource it named was still a call this account's API answered, so the code
            // and the sentence the caller is answered with are what the management event
            // records for it — the status included, which the framework's own refusal tail does
            // not carry.
            super::management_events::hold_refusal(
                error.code,
                &error.message,
                error.status,
                false,
            );
            Some(Refused {
                code: error.code.to_string(),
                message: error.message,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a request key states an operation's id member when it IS that member's key or one
    /// of the indexed positions a flattened list writes its entries under — and nothing else
    /// does, whatever shape the key takes. What it answers is WHERE the entry sits, which is the
    /// order the framework's own reader hands the entries over in.
    #[test]
    fn only_the_members_own_key_and_its_indexed_entries_name_it() {
        // (the key, where it states the member keyed as `InstanceId`)
        let rows: [(&str, Option<u64>); 12] = [
            ("InstanceId", Some(0)),
            ("instanceid", Some(0)),
            ("InstanceId.1", Some(1)),
            ("InstanceId.31", Some(31)),
            ("InstanceId.", None),
            ("InstanceId.x", None),
            ("InstanceId.1.Value", None),
            ("InstanceIds", None),
            ("Filter.1.InstanceId", None),
            ("", None),
            // A key whose bytes do not divide where the field's own width ends.
            ("Instanceé", None),
            ("InstanceId.é", None),
        ];
        for (key, expected) in rows {
            let actual = stated_at("InstanceId", key);
            assert_eq!(
                actual, expected,
                "case {key:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: every row names an operation once, so one request cannot be read two ways.
    #[test]
    fn every_addressed_operation_is_named_once() {
        for row in ADDRESSED_RESOURCES {
            let named = ADDRESSED_RESOURCES
                .iter()
                .filter(|other| other.operation == row.operation)
                .count();
            assert_eq!(
                named, 1,
                "case {:?}: expected one row, got {named}",
                row.operation
            );
        }
    }
}
