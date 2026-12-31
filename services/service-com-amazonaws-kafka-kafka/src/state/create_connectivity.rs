// SPDX-License-Identifier: CC0-1.0

//! What a CREATE admits as the NETWORK TYPE of the cluster it brings up, and what
//! an UPDATE admits as the one it moves a cluster to.
//!
//! Amazon MSK brings every new cluster up on ONE of the network types its model's
//! `NetworkType` names — the default the member documents
//! ([`DEFAULT_NETWORK_TYPE`]: "By default, a cluster uses the IPv4 network type")
//! — and a cluster reaches the other by being UPDATED to it
//! (`UpdateConnectivity`), not by asking for it at create time. A create asking
//! for the other therefore describes a cluster this service does not bring up, and
//! MSK answers it with one fixed sentence that NAMES the member and states the
//! value a create does support ([`CREATE_NETWORK_TYPE_MESSAGE`]).
//!
//! That is the answer for a value that NAMES one of the network types this
//! service's model declares, in whatever case it is written
//! ([`names_a_network_type`]) — the admitted one is the exact token
//! [`DEFAULT_NETWORK_TYPE`], so a create naming the other, or naming the right one
//! in the wrong case, is told which value a create does support. A value that names
//! no network type at all is a body the operation could not read as its shape, and
//! that is what it is answered with: [`INVALID_REQUEST_BODY_MESSAGE`], naming no
//! member, the modelled walk's own answer (`crate::service`) — which is what MSK's
//! recorded answers for that member show.
//!
//! The rule this module states is which values a create ADMITS, so it is stated
//! over the value as the REQUEST spelled it ([`network_type_violation`]) rather
//! than over the model's own enum membership.
//!
//! One rule for both creates (`CreateCluster` and `CreateClusterV2`'s provisioned
//! body carry the same `BrokerNodeGroupInfo$ConnectivityInfo`), so the two cannot
//! disagree about WHICH network type a new cluster may be brought up on. A create
//! that names NO network type asks for that same default, so it is admitted.
//!
//! The UPDATE is the mirror of it ([`update_network_type_violation`]): the one move
//! `UpdateConnectivity` makes is the one off that default, so the only value it
//! admits is [`UPDATED_NETWORK_TYPE`] and every other — inside the model's enum or
//! outside it — earns the update's own fixed sentence
//! ([`UPDATE_NETWORK_TYPE_MESSAGE`]), which is what tells a caller a bad value
//! apart from a stale `CurrentVersion`. An update that names no network type asks
//! for no change to it.
//!
//! Decided from the request alone, which is why it sits beside the state module
//! rather than in it.

use super::*;

/// What Amazon MSK answers a create whose `ConnectivityInfo$NetworkType` is a value
/// its enum names that MSK does not bring a cluster up on: fixed text end to end,
/// stating the member's own structure and the value a create does bring one up on,
/// and carrying nothing of the request.
pub const CREATE_NETWORK_TYPE_MESSAGE: &str = "Invalid NetworkType value in ConnectivityInfo. \
     When creating a cluster, only IPV4 is supported.";

/// The member a create names the network type in, as the wire spells it
/// (`ConnectivityInfo$NetworkType`'s `jsonName`) — what a refusal of it reports
/// as the parameter at fault.
pub const NETWORK_TYPE_MEMBER: &str = "networkType";

/// Why the `connectivity_info` a create carries cannot bring a cluster up — the
/// member at fault and the sentence stating the rule — or `None` when it can.
pub fn create_connectivity_violation(
    connectivity_info: Option<&ConnectivityInfo>,
) -> Option<(&'static str, String)> {
    network_type_violation(
        connectivity_info
            .and_then(|info| info.network_type.as_deref())
            // A create that names none asks for the member's documented default.
            .unwrap_or(DEFAULT_NETWORK_TYPE),
    )
}

/// The same rule over the network type ALONE: the member at fault and the sentence
/// stating it, or `None` when `network_type` is the one a create brings a cluster
/// up on.
///
/// `None` as well for a value that NAMES no network type of this service
/// ([`names_a_network_type`]), which is no value for this rule to judge: the
/// operation cannot read such a body as its shape, and that is what the modelled
/// walk answers it with ([`INVALID_REQUEST_BODY_MESSAGE`], naming no member) — so
/// the two readings of a refused value are told apart by which of them refused it,
/// as MSK's own recorded answers for this member are.
///
/// Named so the rule can be applied to the value as the request SPELLED it, which
/// is the reading each create takes ahead of the model's own
/// (`crate::service::BodyMemberEndpoint`).
pub fn network_type_violation(network_type: &str) -> Option<(&'static str, String)> {
    if network_type == DEFAULT_NETWORK_TYPE {
        return None;
    }
    names_a_network_type(network_type)
        .then(|| (NETWORK_TYPE_MEMBER, CREATE_NETWORK_TYPE_MESSAGE.to_string()))
}

/// Whether `value` NAMES one of the network types this service's model declares
/// (`NetworkType`, whose value set is `crate::ops::types::NETWORK_TYPE_VALUES`),
/// whatever case it is written in.
///
/// Case-insensitively, because naming a type is not the same question as being the
/// value a create is ADMITTED at: the admitted value is the exact token
/// [`DEFAULT_NETWORK_TYPE`], so a type named in another case is a network type this
/// create does not bring a cluster up on rather than a body it could not read.
fn names_a_network_type(value: &str) -> bool {
    crate::ops::types::NETWORK_TYPE_VALUES
        .iter()
        .any(|named| named.eq_ignore_ascii_case(value))
}

/// The network type an UPDATE moves a cluster TO: the other value the model's
/// `NetworkType` names, the one a cluster reaches by being updated to it, since
/// every cluster is brought up on [`DEFAULT_NETWORK_TYPE`].
pub const UPDATED_NETWORK_TYPE: &str = "DUAL";

/// What Amazon MSK answers an UPDATE whose `ConnectivityInfo$NetworkType` is not
/// the one a cluster can be moved to: fixed text end to end, stating the one
/// change the operation makes, and carrying nothing of the request — so two calls
/// naming two different unusable values are told the same thing.
///
/// A DIFFERENT sentence from the generic parameter one
/// ([`BAD_REQUEST_MESSAGE`]), which the update keeps for a `CurrentVersion` the
/// cluster does not hold: the two refusals are told apart by their message, so a
/// client can see that no retry fixes a value error while a fresh read fixes a
/// stale version.
pub const UPDATE_NETWORK_TYPE_MESSAGE: &str =
    "You can change the network type from IPv4 to DUAL only. No other values are supported.";

/// Why the network type an UPDATE asks for cannot be applied — the member at
/// fault and the sentence stating the rule — or `None` when it can.
///
/// Stated over the value as the request SPELLED it, for the reason
/// [`network_type_violation`] is: the model's own reading reports a value outside
/// its enum as a body it could not read, and this rule is what MSK answers such a
/// value with instead, so the value is judged ahead of that reading
/// (`crate::service::BodyMemberEndpoint`) as well as here.
pub fn update_network_type_violation(network_type: &str) -> Option<(&'static str, String)> {
    (network_type != UPDATED_NETWORK_TYPE)
        .then(|| (NETWORK_TYPE_MEMBER, UPDATE_NETWORK_TYPE_MESSAGE.to_string()))
}

/// The same rule over the whole `ConnectivityInfo` an update submits: an update
/// that names NO network type asks for no change to it, which is every
/// connectivity update that reconfigures something else.
pub fn update_connectivity_violation(
    connectivity_info: Option<&ConnectivityInfo>,
) -> Option<(&'static str, String)> {
    update_network_type_violation(connectivity_info?.network_type.as_deref()?)
}
