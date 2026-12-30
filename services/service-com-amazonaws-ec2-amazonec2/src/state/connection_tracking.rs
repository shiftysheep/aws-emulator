// SPDX-License-Identifier: CC0-1.0

//! The CONNECTION TRACKING configuration a network interface carries: the three idle timeouts
//! a request may ask for, the inclusive range each of them is documented with, and the one
//! reading of a requested specification.
//!
//! "A connection tracking specification for the network interface"
//! (`CreateNetworkInterfaceRequest$ConnectionTrackingSpecification`, and
//! `ModifyNetworkInterfaceAttributeRequest$ConnectionTrackingSpecification` for one already
//! created): the same three members are asked for on the way in and reported on the way out
//! (`NetworkInterface$ConnectionTrackingConfiguration`), so the bounds and the reading live
//! HERE rather than in the operation that happens to be asked first — a timeout a create
//! stores and one a modify writes are held to one range, and a caller cannot reach a value
//! through one operation that the other refuses.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;

/// "Timeout (in seconds) for idle TCP connections in an established state. Min: 60 seconds.
/// Max: 432000 seconds (5 days)"
/// (`ConnectionTrackingSpecificationRequest$TcpEstablishedTimeout`), as the inclusive bounds
/// [`connection_tracking_timeout_in_range`] holds that member to.
pub const TCP_ESTABLISHED_TIMEOUT_SECONDS: (i32, i32) = (60, 432_000);

/// "Timeout (in seconds) for idle UDP flows classified as streams which have seen more than
/// one request-response transaction. Min: 60 seconds. Max: 180 seconds (3 minutes)"
/// (`ConnectionTrackingSpecificationRequest$UdpStreamTimeout`).
pub const UDP_STREAM_TIMEOUT_SECONDS: (i32, i32) = (60, 180);

/// "Timeout (in seconds) for idle UDP flows that have seen traffic only in a single
/// direction or a single request-response transaction. Min: 30 seconds. Max: 60 seconds"
/// (`ConnectionTrackingSpecificationRequest$UdpTimeout`).
pub const UDP_TIMEOUT_SECONDS: (i32, i32) = (30, 60);

/// The EC2 member name of each timeout, beside the range that member documents, in the order
/// the shape declares them.
///
/// The ONE table both readings of a specification walk, so the member a refusal NAMES is the
/// member the request carried the value under, spelled the way EC2 spells it on the wire.
pub const CONNECTION_TRACKING_TIMEOUT_MEMBERS: [(&str, (i32, i32)); 3] = [
    ("tcpEstablishedTimeout", TCP_ESTABLISHED_TIMEOUT_SECONDS),
    ("udpStreamTimeout", UDP_STREAM_TIMEOUT_SECONDS),
    ("udpTimeout", UDP_TIMEOUT_SECONDS),
];

/// One connection tracking timeout, held to the inclusive range its own member documents
/// ([`TCP_ESTABLISHED_TIMEOUT_SECONDS`] and the two beside it).
///
/// A member the request left out asks for no timeout at all and is answered `None`; one
/// outside its range is refused with `InvalidParameterValue` naming the member, the value
/// and the range, the way this crate refuses every member value outside a documented bound.
pub fn connection_tracking_timeout_in_range<E>(
    member: &str,
    value: Option<i32>,
    (minimum, maximum): (i32, i32),
) -> Result<Option<i32>, Scaffolded<E>> {
    match value {
        Some(seconds) if !(minimum..=maximum).contains(&seconds) => {
            Err(invalid_parameter_value(format!(
                "Value ({seconds}) for parameter {member} is invalid. \
                 It must be between {minimum} and {maximum} seconds"
            )))
        }
        other => Ok(other),
    }
}

/// The connection tracking configuration a request's specification asks for, with every
/// timeout held to its documented range.
///
/// The ONE reading of `ConnectionTrackingSpecificationRequest`, shared by the create that
/// stores one on a new interface and the modify that writes one onto an interface that
/// already exists: both carry the same three members, so neither can admit a value the other
/// refuses, and the configuration the interface REPORTS is built once.
pub fn requested_connection_tracking<E>(
    requested: &ConnectionTrackingSpecificationRequest,
) -> Result<ConnectionTrackingConfiguration, Scaffolded<E>> {
    let [tcp_established, udp_stream, udp] = CONNECTION_TRACKING_TIMEOUT_MEMBERS;
    Ok(ConnectionTrackingConfiguration {
        tcp_established_timeout: connection_tracking_timeout_in_range(
            tcp_established.0,
            requested.tcp_established_timeout,
            tcp_established.1,
        )?,
        udp_stream_timeout: connection_tracking_timeout_in_range(
            udp_stream.0,
            requested.udp_stream_timeout,
            udp_stream.1,
        )?,
        udp_timeout: connection_tracking_timeout_in_range(udp.0, requested.udp_timeout, udp.1)?,
    })
}

/// Whether `tracking` asks for no timeout at all — a specification that names none.
pub fn connection_tracking_is_empty(tracking: &ConnectionTrackingConfiguration) -> bool {
    tracking.tcp_established_timeout.is_none()
        && tracking.udp_stream_timeout.is_none()
        && tracking.udp_timeout.is_none()
}
