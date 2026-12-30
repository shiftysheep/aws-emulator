// SPDX-License-Identifier: CC0-1.0

//! ENA EXPRESS on a network interface ATTACHMENT: the configuration an attach asks for, the
//! configuration the attachment then REPORTS, and the refusal an interface nothing holds earns.
//!
//! "Configures ENA Express for the network interface that this action attaches to the instance"
//! (`AttachNetworkInterfaceRequest$EnaSrdSpecification`, and
//! `ModifyNetworkInterfaceAttributeRequest$EnaSrdSpecification` for one already attached): ENA
//! Express is a setting of the ATTACHMENT, so both the attach that makes one and the modify
//! that updates one write the same shape, and both read it HERE — a configuration the attach
//! stores and one the modify writes cannot then be reported two ways.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use crate::ops::types::AttachmentEnaSrdUdpSpecification;

use super::*;

/// The ENA Express configuration an attachment REPORTS for the settings a request asked for.
///
/// "Indicates whether ENA Express is enabled for the network interface"
/// (`EnaSrdSpecification$EnaSrdEnabled`) and "indicates whether UDP traffic to and from the
/// instance uses ENA Express" (`EnaSrdUdpSpecification$EnaSrdUdpEnabled`) are two SETTINGS of
/// one configuration, each either on or off: a request that did not ask for one asked for it
/// OFF, which is the state the attachment is in, so the attachment reports both members rather
/// than leaving the one nobody named absent. In particular an attachment given ENA Express
/// without UDP reports its UDP setting as `false` — the option the caller did not ask for is
/// off, and says so.
pub fn requested_ena_srd_specification(
    ena_srd_enabled: Option<bool>,
    ena_srd_udp_enabled: Option<bool>,
) -> AttachmentEnaSrdSpecification {
    AttachmentEnaSrdSpecification {
        ena_srd_enabled: Some(ena_srd_enabled.unwrap_or(false)),
        ena_srd_udp_specification: Some(AttachmentEnaSrdUdpSpecification {
            ena_srd_udp_enabled: Some(ena_srd_udp_enabled.unwrap_or(false)),
        }),
    }
}

/// Refuse an action on the ATTACHMENT of a network interface that is attached to nothing: HTTP
/// 400 `OperationNotPermitted`.
///
/// Recorded behaviour: the sentence is `Interface is not attached`, ENTIRELY fixed — it names
/// neither the interface nor the setting that was asked for, so no caller-supplied text reaches
/// it. The code is the one EC2 answers when "the request is well formed and the resource exists,
/// but an attribute on it forbids the action" ([`Scaffolded::operation_not_permitted`]): the
/// interface exists, and having no attachment is what forbids the action.
pub fn interface_is_not_attached<E>() -> Scaffolded<E> {
    Scaffolded::operation_not_permitted("Interface is not attached")
}
