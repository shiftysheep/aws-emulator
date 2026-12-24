// SPDX-License-Identifier: CC0-1.0

//! The AWS IoT THING a wireless resource is associated with: what a request's `ThingArn`
//! resolves to, and the sentence an association naming one that does not exist is refused
//! with.
//!
//! # The rule
//!
//! A `ThingArn` names "the thing to associate with the wireless device"
//! (`AssociateWirelessDeviceWithThing$ThingArn`), and that record belongs to the AWS IoT
//! control plane rather than to this service: nothing here registers a thing, and an
//! association stored against a thing nobody created would name a resource this account does
//! not hold. So an association is accepted only where that plane HOLDS the thing the request
//! names, and refused with the modelled 404 otherwise ([`thing_not_found`]).
//!
//! # What establishes what
//!
//! The question is put to the component that HOLDS the answer, over the emulator's in-process
//! callback (which opens no socket and reaches nothing outside this process), through this
//! workspace's one reading of a `ThingArn` and of that plane's answer about it
//! ([`::service_common::iot_thing_registry`]). Nothing here decides it itself.
//!
//! A stored association is the same fact asked again: it holds for exactly as long as that
//! plane holds the THING RECORD it was written against, so one that plane has since stopped
//! holding is a binding that is RELEASED ([`thing_binding_is_released`]) — the wireless
//! resource reports no thing, a lookup by that thing's name resolves no resource
//! ([`record_for_thing_name_not_found`]) and the resource is free to take another thing. The
//! record, not the name: a thing deleted and created again under the same name is another
//! record of that plane, which is why the association stores the identity that plane minted
//! for the one it was written against ([`ResolvedThing::thing_id`]) and weighs it against the
//! identity that plane reports now.
//!
//! Only what was ANSWERED refuses an association: an IoT control plane that is not there to
//! ask establishes NOTHING, so the association is accepted — refusing on evidence this
//! emulator does not have would deny an association AWS permits. A value that names no thing
//! at all is the other way round, and is refused: no thing of that name exists to associate
//! with, because the request spells none.

use super::*;

/// The THING RECORD a request's `ThingArn` resolved to: the name this service stores and
/// reports for it (`GetWirelessDevice$ThingName`), and the identity the plane that owns it
/// minted for that one creation of the name.
#[derive(Debug, Clone)]
pub struct ResolvedThing {
    /// The name the ARN spells.
    pub name: String,
    /// `DescribeThing$thingId`, which identifies the RECORD rather than the name, so a thing
    /// deleted and created again is told apart from the one an association was written
    /// against. `None` when that plane's answer spelled none.
    pub thing_id: Option<String>,
}

/// The thing `thing_arn` names, or the modelled 404 for a thing the AWS IoT registry does not
/// hold.
///
/// `request_region` is the Region the request was signed for, used only when the ARN names
/// none of its own.
///
/// Call it with NO store guard held — it awaits.
pub async fn resolve_thing(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    thing_arn: &str,
) -> Result<ResolvedThing, ResourceNotFoundException> {
    // A value that names no thing of that plane — not an `iot` thing ARN, or a name outside
    // the IoT family's own `ThingName` grammar — spells no existing thing, and no reader of
    // that plane addresses it either.
    let Some(thing_name) = ::service_common::iot_thing_registry::thing_name_of_arn(thing_arn)
    else {
        return Err(thing_not_found());
    };
    // The record lives in the Region its own ARN names; a value whose Region field names no
    // endpoint falls back to the request's Region, and this service's default answers for a
    // request that names none.
    let region = ::service_common::iot_thing_registry::registry_region(thing_arn, request_region)
        .unwrap_or(DEFAULT_REGION);
    match ::service_common::iot_thing_registry::thing_record(ctx.callback(), region, thing_name)
        .await
    {
        ::service_common::iot_thing_registry::ThingRecord::Absent => Err(thing_not_found()),
        // A plane that answered nothing establishes nothing, so the thing is taken as named:
        // the identity it would have carried is unknown, and a binding written with none is
        // weighed by the name alone.
        ::service_common::iot_thing_registry::ThingRecord::Unanswered => Ok(ResolvedThing {
            name: thing_name.to_string(),
            thing_id: None,
        }),
        ::service_common::iot_thing_registry::ThingRecord::Held { thing_id } => Ok(ResolvedThing {
            name: thing_name.to_string(),
            thing_id,
        }),
    }
}

/// The NAME the thing `thing_arn` names is stored and reported under, or the modelled 404 for
/// a thing the AWS IoT registry does not hold — [`resolve_thing`] for a caller that stores the
/// name alone.
///
/// Call it with NO store guard held — it awaits.
pub async fn resolve_thing_name(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    thing_arn: &str,
) -> Result<String, ResourceNotFoundException> {
    resolve_thing(ctx, request_region, thing_arn)
        .await
        .map(|thing| thing.name)
}

/// Whether a binding this store holds against `thing_arn`, written when that plane reported
/// the record `bound_thing_id` identifies, has been RELEASED.
///
/// A stored association is a fact about a record of ANOTHER plane, and this service registers
/// no thing: the association holds for exactly as long as that plane holds THAT record, so it
/// is released when the plane answers it holds no such thing, and equally when the plane
/// answers with another record of the same name — a thing deleted and created again is not the
/// thing the association was written against. The same asymmetry as [`resolve_thing`] applies:
/// a plane that answers nothing releases nothing.
///
/// Call it with NO store guard held — it awaits.
pub async fn thing_binding_is_released(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    thing_arn: &str,
    bound_thing_id: Option<&str>,
) -> bool {
    match resolve_thing(ctx, request_region, thing_arn).await {
        Err(_) => true,
        Ok(thing) => binding_names_another_record(bound_thing_id, thing.thing_id.as_deref()),
    }
}

/// Whether a binding written against the record `bound_thing_id` identifies names a record the
/// plane that owns things no longer reports under that name, because the thing it reports NOW
/// (`reported_thing_id`) is another record: the name was deleted and created again, so the
/// association names a thing that is gone whatever still carries its name.
///
/// `false` where either side has no identity to compare: an unanswered question and an answer
/// spelling no identity establish nothing, so a binding is left standing.
#[must_use]
pub fn binding_names_another_record(
    bound_thing_id: Option<&str>,
    reported_thing_id: Option<&str>,
) -> bool {
    matches!(
        (bound_thing_id, reported_thing_id),
        (Some(bound), Some(reported)) if bound != reported
    )
}

/// Whether the plane that owns thing records ANSWERED that it holds no thing NAMED
/// `thing_name`, asked in the Region the request was signed for — the question a lookup
/// addressed by a thing name rather than by a `ThingArn` can put.
///
/// Call it with NO store guard held — it awaits.
pub async fn thing_name_is_absent(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    thing_name: &str,
) -> bool {
    let region = ::service_common::arn::region_label(request_region).unwrap_or(DEFAULT_REGION);
    ::service_common::iot_thing_registry::thing_is_absent(ctx.callback(), region, thing_name).await
}

/// The `ResourceNotFoundException` body for a lookup addressed by the NAME of a thing the
/// plane that owns thing records holds nothing under: the fixed text `Record for ` and
/// ` not found` around the name the request addressed, which is the key no record is held
/// under.
///
/// The two optional members REPORT the resource the lookup could not resolve, as every
/// wireless-device refusal of this service does: `ResourceId` the identifier the request
/// addressed and `ResourceType` the kind of resource the operation reads.
///
/// RECORDED: reading a wireless device by the name of a thing the registry no longer holds is
/// answered `ResourceNotFoundException` with exactly this sentence.
pub fn record_for_thing_name_not_found(thing_name: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!("Record for {thing_name} not found")),
        resource_id: Some(thing_name.to_string()),
        resource_type: Some(WIRELESS_DEVICE_RESOURCE_TYPE.to_string()),
    }
}
