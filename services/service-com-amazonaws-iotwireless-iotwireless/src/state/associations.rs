// SPDX-License-Identifier: CC0-1.0

//! The ASSOCIATION one wireless resource holds with another: the two refusals a call that
//! does not match the association the store holds is answered with.
//!
//! Part of [`crate::state`] — the resource records themselves live there, and this module
//! holds what the service refuses about the links BETWEEN them.
//!
//! # The rule
//!
//! An association is a stored, single-valued fact on the resource that holds it, and these
//! operations address exactly ONE of them, so a call whose precondition on that stored fact
//! does not hold is refused on it rather than reported as a success that unwound or
//! re-pointed nothing:
//!
//! * releasing a membership the named resource does not hold is the modelled 404
//!   ([`not_associated`]) — there is nothing to release, so a caller tearing a fleet down is
//!   told the membership it addressed is not there rather than that it was removed;
//! * taking a binding the service holds only one of, where it is already held by ANOTHER
//!   resource, is the modelled 409 ([`thing_already_associated`],
//!   [`thing_attached_to_other_wireless_gateway`],
//!   [`thing_attached_to_other_wireless_device`]) — the caller is made to release the
//!   binding that is held before it can take it.
//!
//! Nothing here reads or writes the store: every function returns one refusal body, so a
//! handler decides on its own state and words the refusal through this one place.

use super::*;

/// The `ResourceNotFoundException` body for a call that addressed an association the store
/// does not hold: the resource named as the member, the resource named as the holder, and the
/// sentence this service words for a step it cannot complete because the two are not linked.
///
/// The resource kinds are spelled as the service's own messages spell them — the member kind
/// first, then the kind of the resource that would hold it. Both optional members carry
/// nothing: the sentence already names both ends, and what did not resolve is the LINK rather
/// than either resource, so there is no one resource id to report.
///
/// One function, so every operation that releases a membership refuses an absent one alike.
pub fn not_associated(
    member_type: &str,
    member_id: &str,
    holder_type: &str,
    holder_id: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!(
            "Cannot complete the step because {member_type} {member_id} is not associated \
             with {holder_type} {holder_id}"
        )),
        resource_id: None,
        resource_type: None,
    }
}

/// How this service's association messages name a wireless device, a FUOTA task and a
/// multicast group: the lower-camel member names the API itself uses for them
/// (`WirelessDeviceId`, `FuotaTaskId`, `MulticastGroupId` without their `Id` suffix), which
/// is the form a recorded refusal of an absent membership carries.
const WIRELESS_DEVICE_ASSOCIATION_TYPE: &str = "wirelessDevice";
const FUOTA_TASK_ASSOCIATION_TYPE: &str = "fuotaTask";
const MULTICAST_GROUP_ASSOCIATION_TYPE: &str = "multicastGroup";

/// The 404 for a `DisassociateWirelessDeviceFromFuotaTask` naming a device the FUOTA task
/// does not hold — one the task never held, one it has already released, or one another task
/// holds.
pub fn wireless_device_not_associated_with_fuota_task(
    wireless_device_id: &str,
    fuota_task_id: &str,
) -> ResourceNotFoundException {
    not_associated(
        WIRELESS_DEVICE_ASSOCIATION_TYPE,
        wireless_device_id,
        FUOTA_TASK_ASSOCIATION_TYPE,
        fuota_task_id,
    )
}

/// The 404 for a `DisassociateWirelessDeviceFromMulticastGroup` naming a device the multicast
/// group does not hold, for the same reason and in the same words.
pub fn wireless_device_not_associated_with_multicast_group(
    wireless_device_id: &str,
    multicast_group_id: &str,
) -> ResourceNotFoundException {
    not_associated(
        WIRELESS_DEVICE_ASSOCIATION_TYPE,
        wireless_device_id,
        MULTICAST_GROUP_ASSOCIATION_TYPE,
        multicast_group_id,
    )
}

/// The `ResourceNotFoundException` body the THING-association operations refuse a wireless
/// device the account does not hold with: the device named as this service's association
/// messages name it, in the sentence this pair of APIs words an absent resource with — the
/// same `<member> doesn't exist` form as the refusal of a thing the registry does not hold
/// ([`THING_NOT_FOUND_MESSAGE`]).
///
/// Both optional members carry nothing, as every sentence of this service's that spells out
/// no `resource type`/`resource Id` pair leaves them. One function, so taking the binding
/// and releasing it refuse a device the store does not hold alike.
pub fn wireless_device_thing_binding_device_not_found() -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(format!("{WIRELESS_DEVICE_ASSOCIATION_TYPE} doesn't exist")),
        resource_id: None,
        resource_type: None,
    }
}

/// How the sentence below names a wireless DEVICE as the holder.
///
/// RECORDED: associating a wireless device that already carries a thing with ANOTHER thing is
/// answered 409 `ConflictException` with exactly the text this spells.
pub const WIRELESS_DEVICE_THING_HOLDER: &str = "Wireless device";

/// The `ConflictException` body for a thing-association call naming a thing other than the one
/// the addressed resource already carries: the resource kind that already holds a thing, then
/// one wholly fixed text naming neither the resource nor either thing, which also tells the
/// caller what to do about it, with both optional members unset.
///
/// One function, so every single-valued thing binding words this conflict alike; the holder is
/// the only part that varies, and the constants above are the kinds this service holds things
/// on.
pub fn thing_already_associated(holder: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "{holder} already associated with another IoT thing, please call disassociate \
             before retrying"
        )),
        resource_id: None,
        resource_type: None,
    }
}

/// The 409 for an `AssociateWirelessDeviceWithThing` naming a second thing.
pub fn wireless_device_thing_already_associated() -> ConflictException {
    thing_already_associated(WIRELESS_DEVICE_THING_HOLDER)
}

/// The sentence a thing-association call is refused with when the AWS IoT thing it names is
/// already held by ANOTHER wireless resource of `holder_resource_type`'s kind: wholly fixed
/// text naming the member at fault and the resource kind that holds it, with no part of it
/// taken from the request or from the store.
///
/// RECORDED: associating a wireless resource with a thing that another resource of the same
/// kind already holds is answered 409 `ConflictException` with exactly this text, with the
/// holder's kind spelled as the model spells that resource
/// ([`WIRELESS_GATEWAY_RESOURCE_TYPE`], [`WIRELESS_DEVICE_RESOURCE_TYPE`]).
fn thing_attached_to_other(holder_resource_type: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "ThingName was attached to other {holder_resource_type}"
        )),
        resource_id: None,
        resource_type: None,
    }
}

/// The `ConflictException` body for an `AssociateWirelessGatewayWithThing` naming a thing
/// another gateway holds: a gateway's thing binding is exclusive on the THING — one thing is
/// held by at most one wireless gateway — so the thing must be released by the gateway that
/// holds it before another can take it.
///
/// Both optional members carry nothing, as every sentence of this service's that spells out
/// no `resource type`/`resource Id` pair leaves them.
pub fn thing_attached_to_other_wireless_gateway() -> ConflictException {
    thing_attached_to_other(WIRELESS_GATEWAY_RESOURCE_TYPE)
}

/// The `ConflictException` body for an `AssociateWirelessDeviceWithThing` naming a thing
/// another DEVICE holds: the device's thing binding is exclusive on the thing in the same way
/// a gateway's is — one thing is held by at most one wireless device — so the thing must be
/// released by the device that holds it before another can take it.
pub fn thing_attached_to_other_wireless_device() -> ConflictException {
    thing_attached_to_other(WIRELESS_DEVICE_RESOURCE_TYPE)
}
