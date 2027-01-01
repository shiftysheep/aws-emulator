// SPDX-License-Identifier: CC0-1.0

//! A `forward` to an `ip` registration whose address is one an INTERFACE VPC ENDPOINT answers
//! on: where the connection the load balancer opens ARRIVES, and what answers it.
//!
//! "ip - Targets are specified by IP address" (`TargetGroup$TargetType`) and "the port on which
//! the target is listening" (`TargetDescription$Port`): such a registration names an address of
//! this account and a port of it, and what answers there is whatever holds that socket. For most
//! registrations that is a workload — a container, an instance's guest — which
//! [`super::instance_target`] reaches through the one reading of a target's own server
//! ([`crate::state::target_servers`]).
//!
//! An address can also be one of an INTERFACE VPC ENDPOINT's own endpoint network interfaces.
//! "An endpoint network interface is created … in an Availability Zone" and
//! `VpcEndpoint$DnsEntries` are "(Interface endpoint) The DNS entries for the endpoint": the
//! endpoint IS those interfaces, so a connection opened to one of their addresses arrives AT the
//! endpoint, and what answers it is the service the endpoint reaches
//! (`VpcEndpoint$ServiceName`) — exactly as it answers a request addressed to the endpoint's own
//! DNS name, because that name resolves to these very addresses. Registering those addresses in a
//! target group is how a load balancer is put in front of a privatised service, which is the
//! standard way an on-premises or cross-VPC caller reaches a private API Gateway REST API.
//!
//! So this module is one HOP, and it invents nothing about it:
//!
//! * WHICH endpoint an address belongs to, and the name it answers on, are Amazon EC2's records,
//!   read through that service's own reading of them
//!   (`service_com_amazonaws_ec2_amazonec2::state::vpc_endpoint_at_address`) — so an endpoint
//!   created a moment ago is reached at once, one still being provisioned answers nothing, and no
//!   copy of an endpoint's interfaces is kept here;
//! * the request is carried to that endpoint over the IN-PROCESS transport the operation serving
//!   this plane is handed (`OperationContext::callback`), the same transport a `forward` to a
//!   `lambda` target invokes its function over ([`super::lambda_target`]) and the one every
//!   onward hop of this emulator is made on: no socket is opened, no name is resolved and nothing
//!   of the host this emulator runs on or the network it sits in is reached. What answers is the
//!   service that CLAIMS the endpoint's own name, deciding the request on its own records. A chain
//!   of such hops is bounded by the transport itself, which stamps each request with the depth of
//!   the callback chain it belongs to and refuses one past the router's own limit;
//! * an address this emulator serves no endpoint at, and an endpoint whose name nothing in this
//!   emulator answers for, reach no target at all: the answer is then the load balancer's own
//!   [`super::data_plane::TARGET_UNREACHABLE_STATUS`], which is what its caller already answers
//!   for a registration nothing stands behind, rather than the front door's refusal passed off as
//!   a target's response.
//!
//! Nothing here writes: carrying a request to an endpoint moves no status of the endpoint, of its
//! interfaces or of the registration, and no store of this service is held while the hop is made
//! (the caller releases it, as it does for every other hand-off).

use ::aws_smithy_runtime_api::client::http::HttpConnector as _;
use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::OperationContext;

use super::data_plane::{DataPlaneRequest, Served};

/// The port an interface VPC endpoint to an AWS service answers a connection on.
///
/// Every endpoint service AWS publishes for its own services is reached over HTTPS — the names
/// `CreateVpcEndpointRequest$PrivateDnsEnabled` gives as "the default public DNS name for the
/// service for the Region" are the https endpoints a client of that service dials — so an
/// endpoint that privatises one answers on that port and on no other. A registration naming any
/// other port of such an address names a port the endpoint is not listening on, which is a
/// connection nothing accepts.
pub(super) const ENDPOINT_HTTPS_PORT: i32 = 443;

/// The header fields the load balancer does not carry onward.
///
/// `host` addresses the ENDPOINT on the leg the load balancer opens ([`onward_request`]), and the
/// framing of that leg is its own, so the client's framing and connection-level fields — which are
/// about a connection that ends AT the load balancer (RFC 9110 §7.6.1) — are not carried either.
///
/// The SigV4 AUTHENTICATION headers are not carried, and that is the substantive one. A client's
/// signature is computed over the address, the path and the headers of the request IT made — the
/// load balancer's own published address — so at the endpoint the connection arrives at it
/// authenticates nothing: carrying it would make the onward request LOOK credentialed to a method
/// whose `authorizationType` is `AWS_IAM` on the strength of a signature over somebody else's
/// address. It is the same list, for the same reason, that the api plane on the other side of this
/// hop withholds from a request it passes on
/// (`service_com_amazonaws_apigateway_backplanecontrolservice::service::invoke`'s own
/// `HEADERS_NOT_PASSED_THROUGH`). Everything else the client sent travels on.
const NOT_CARRIED_ONWARD: [&str; 8] = [
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "authorization",
    "x-amz-security-token",
    "x-amz-date",
    "x-amz-content-sha256",
];

/// The header fields the load balancer does not take off the endpoint's answer: the framing of
/// the response it sends its own client is its own to write ([`super::data_plane`] renders it).
const NOT_TAKEN_FROM_THE_ANSWER: [&str; 4] = [
    "content-type",
    "content-length",
    "transfer-encoding",
    "connection",
];

/// Which interface VPC endpoint one registration's address arrives at, and the name that endpoint
/// answers on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Arrival {
    /// The endpoint's own id, which is what a service behind it can condition a decision on.
    pub(super) vpc_endpoint_id: String,
    /// The endpoint's own endpoint-specific regional DNS name — the name the service behind the
    /// endpoint answers on, which is where the request is addressed.
    pub(super) host: String,
}

/// The interface VPC endpoint the registration `target_id` of a `target_type` group arrives at on
/// `port`, or `None` for a registration that names no such endpoint.
///
/// Only an `ip` registration names an ADDRESS at all — every other target type names a resource by
/// its own id — and only [`ENDPOINT_HTTPS_PORT`] is a port such an endpoint answers on. The
/// address itself is resolved against Amazon EC2's own records under that service's own guard,
/// which is released before anything is carried anywhere.
pub(super) fn arrival_at<Eng: Send + Sync + 'static>(
    engine: &Eng,
    target_type: &str,
    target_id: &str,
    port: i32,
) -> Option<Arrival> {
    if target_type != crate::state::target_servers::IP_TARGET_TYPE || port != ENDPOINT_HTTPS_PORT {
        return None;
    }
    let state = ::service_com_amazonaws_ec2_amazonec2::state::service_state(engine)?;
    let store = state.lock();
    let at = ::service_com_amazonaws_ec2_amazonec2::state::vpc_endpoint_at_address(
        &store, target_id,
    )?;
    Some(Arrival {
        vpc_endpoint_id: at.vpc_endpoint_id,
        host: at.dns_name,
    })
}

/// What the service behind the endpoint `arrival` names answered the request the load balancer
/// forwarded — `None` when the hop reached no service of this emulator at all, which is a
/// connection the load balancer could not make rather than a response.
///
/// `body` is the request's own bytes; a body this emulator cannot read carries no request to the
/// endpoint, so nothing is sent and nothing is invented for it.
pub(super) async fn answered(
    ctx: &OperationContext<'_>,
    arrival: &Arrival,
    request: &DataPlaneRequest,
    body: Option<&[u8]>,
) -> Option<Served> {
    let Some(body) = body else {
        ::tracing::warn!(
            vpc_endpoint = %arrival.vpc_endpoint_id,
            "the request carries a body this emulator cannot read, so it was not carried to the \
             interface VPC endpoint the target's address answers on"
        );
        return None;
    };
    let Some(passed) = onward_request(arrival, request, body) else {
        ::tracing::warn!(
            vpc_endpoint = %arrival.vpc_endpoint_id,
            "the request cannot be addressed at the name the interface VPC endpoint answers on, \
             so it was not carried there"
        );
        return None;
    };
    let answer = match ctx.callback().http_connector().call(passed).await {
        Ok(answer) => answer,
        Err(error) => {
            ::tracing::warn!(
                vpc_endpoint = %arrival.vpc_endpoint_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the interface VPC endpoint the target's address answers on did not answer the \
                 request the load balancer forwarded to it"
            );
            return None;
        }
    };
    // The front door's own refusal is not the endpoint answering: nothing of this emulator serves
    // the name that endpoint announces, so the connection reached no service at all and the load
    // balancer answers its own status rather than passing that envelope off as a target's.
    let bytes = answer.body().bytes()?;
    if ::service_common::in_process_refusal::is_transport_refusal(bytes) {
        ::tracing::warn!(
            vpc_endpoint = %arrival.vpc_endpoint_id,
            "nothing of this emulator serves the name the interface VPC endpoint announces, so \
             the connection the load balancer opened to it reached no service"
        );
        return None;
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    for (name, value) in answer.headers().iter() {
        if NOT_TAKEN_FROM_THE_ANSWER.contains(&name.to_ascii_lowercase().as_str()) {
            continue;
        }
        headers.push((name.to_string(), value.to_string()));
    }
    Some(Served {
        status: answer.status().as_u16(),
        content_type: answer
            .headers()
            .get("content-type")
            .map(ToString::to_string),
        location: None,
        headers,
        body: bytes.to_vec(),
        ..Served::default()
    })
}

/// The request the load balancer carries to the endpoint: the client's own verb, request target,
/// headers and bytes, ADDRESSED at the name that endpoint answers on.
///
/// The leg is addressed to the ENDPOINT because that is the target the registration names — an
/// address of the endpoint's own interfaces — and the name is how the service behind it is reached
/// at all. The host the CLIENT addressed travels beside it
/// ([`super::data_plane::FORWARDED_HOST_HEADER`]), the same field this plane already carries a
/// client's own host on when it re-addresses a leg to a listener of its own
/// ([`super::listener_socket`]).
///
/// `None` for a verb, a target or a host the HTTP layer will not build a request from.
fn onward_request(
    arrival: &Arrival,
    request: &DataPlaneRequest,
    body: &[u8],
) -> Option<RtRequest> {
    let mut passed = RtRequest::new(SdkBody::from(body.to_vec()));
    passed.set_method(request.method.as_str()).ok()?;
    passed
        .set_uri(format!(
            "https://{}{}",
            arrival.host,
            request.request_target()
        ))
        .ok()?;
    for (name, value) in &request.headers {
        if NOT_CARRIED_ONWARD.contains(&name.as_str()) {
            continue;
        }
        // APPENDED, so a field the client sent more than once reaches the endpoint with every
        // value it arrived with; a value the HTTP layer cannot carry leaves the field off rather
        // than failing the hop.
        if let Err(refused) = passed
            .headers_mut()
            .try_append(name.clone(), value.clone())
        {
            ::tracing::warn!(
                header = %name,
                error = %refused,
                "the header the client sent cannot be carried onward and is left off the request \
                 the load balancer forwards to the endpoint"
            );
        }
    }
    passed
        .headers_mut()
        .try_insert("host", arrival.host.clone())
        .ok()?;
    if !request.host.is_empty() {
        let _ = passed.headers_mut().try_insert(
            super::data_plane::FORWARDED_HOST_HEADER,
            request.host.clone(),
        );
    }
    Some(passed)
}

#[cfg(test)]
mod tests {
    use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;
    use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

    use super::*;

    /// The endpoint the rows below are about, served through one interface.
    const ENDPOINT: &str = "vpce-0123456789abcdef0";
    const ENDPOINT_ADDRESS: &str = "10.70.1.10";
    const ENDPOINT_HOST: &str =
        "vpce-0123456789abcdef0-7k2qd.execute-api.us-west-2.vpce.amazonaws.com";

    /// An engine carrying one AVAILABLE `execute-api` interface endpoint of the account, written
    /// through Amazon EC2's own store — the very records the reading under test resolves an
    /// address against.
    fn engine_holding_the_endpoint() -> ::engine::InMemoryEngine {
        let engine = ::engine::InMemoryEngine::new();
        let state = ec2::service_state(&engine).expect("the engine vends Amazon EC2's store");
        let mut store = state.lock();
        store.network_interfaces.insert(
            "eni-0aa".to_string(),
            ec2_types::NetworkInterface {
                network_interface_id: Some("eni-0aa".to_string()),
                availability_zone: Some("us-west-2a".to_string()),
                private_ip_address: Some(ENDPOINT_ADDRESS.to_string()),
                ..ec2_types::NetworkInterface::default()
            },
        );
        store.vpc_endpoints.insert(
            ENDPOINT.to_string(),
            ec2_types::VpcEndpoint {
                vpc_endpoint_id: Some(ENDPOINT.to_string()),
                vpc_endpoint_type: Some("Interface".to_string()),
                vpc_id: Some("vpc-0aa".to_string()),
                service_name: Some("com.amazonaws.us-west-2.execute-api".to_string()),
                state: Some(ec2::VPC_ENDPOINT_STATE_AVAILABLE.to_string()),
                network_interface_ids: Some(vec!["eni-0aa".to_string()]),
                dns_entries: Some(vec![ec2_types::DnsEntry {
                    dns_name: Some(ENDPOINT_HOST.to_string()),
                    hosted_zone_id: None,
                }]),
                ..ec2_types::VpcEndpoint::default()
            },
        );
        drop(store);
        engine
    }

    /// RULE: a `forward` arrives at an interface VPC endpoint exactly where the registration names
    /// an ADDRESS one of that endpoint's own interfaces holds and the port the endpoint answers on
    /// — and it arrives at the name that endpoint announces.
    ///
    /// The rows span what the reading generalises over: the target type (`ip`, `instance`,
    /// `lambda`, `alb`), the port the registration receives traffic on (the endpoint's own, one
    /// below it, one above it), and the address (the endpoint's own, one no interface of the
    /// account holds).
    #[test]
    fn a_forward_arrives_at_the_endpoint_its_registrations_address_answers_on() {
        let engine = engine_holding_the_endpoint();
        // (case, target type, address, port, the endpoint it arrives at)
        let rows: &[(&str, &str, &str, i32, Option<&str>)] = &[
            (
                "an ip registration of the endpoint's address on its own port",
                "ip",
                ENDPOINT_ADDRESS,
                ENDPOINT_HTTPS_PORT,
                Some(ENDPOINT),
            ),
            (
                "the same registration on another port",
                "ip",
                ENDPOINT_ADDRESS,
                80,
                None,
            ),
            (
                "the same registration on a higher port",
                "ip",
                ENDPOINT_ADDRESS,
                8443,
                None,
            ),
            (
                "an address no interface of the account holds",
                "ip",
                "10.70.9.9",
                ENDPOINT_HTTPS_PORT,
                None,
            ),
            (
                "an instance registration, which names no address",
                "instance",
                ENDPOINT_ADDRESS,
                ENDPOINT_HTTPS_PORT,
                None,
            ),
            (
                "a lambda registration",
                "lambda",
                ENDPOINT_ADDRESS,
                ENDPOINT_HTTPS_PORT,
                None,
            ),
            (
                "a load balancer registration",
                "alb",
                ENDPOINT_ADDRESS,
                ENDPOINT_HTTPS_PORT,
                None,
            ),
        ];
        for (case, target_type, address, port, expected) in rows {
            let arrival = arrival_at(&engine, target_type, address, *port);
            let reached = arrival.as_ref().map(|at| at.vpc_endpoint_id.as_str());
            assert_eq!(
                reached, *expected,
                "case {case:?}: expected the registration to arrive at {expected:?}, got \
                 {reached:?}"
            );
            // And it arrives at the name the endpoint announces, which is where the service
            // behind it is reached.
            if let Some(at) = arrival {
                assert_eq!(
                    at.host, ENDPOINT_HOST,
                    "case {case:?}: expected the endpoint's own name, got {:?}",
                    at.host
                );
            }
        }
    }

    /// RULE: an engine that vends no Amazon EC2 store at all holds no endpoint of the account, so
    /// no registration arrives at one — the position every address was in before an endpoint
    /// existed.
    #[test]
    fn an_engine_holding_no_ec2_records_has_no_endpoint_behind_any_address() {
        struct NoStores;
        let arrival = arrival_at(&NoStores, "ip", ENDPOINT_ADDRESS, ENDPOINT_HTTPS_PORT);
        assert!(
            arrival.is_none(),
            "expected no endpoint behind the registration, got {arrival:?}"
        );
    }
}
