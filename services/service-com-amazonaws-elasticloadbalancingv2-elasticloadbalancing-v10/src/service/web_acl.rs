// SPDX-License-Identifier: CC0-1.0

//! The WAFv2 WEB ACL in front of an Application Load Balancer: how one request to the
//! name the load balancer publishes is decided before the listener's own actions run.
//!
//! A web ACL is put in front of a load balancer by WAFv2's `AssociateWebACL` over the
//! load balancer's own ARN — an Application Load Balancer is the first of the protected
//! resource forms that call documents — and from then on the load balancer's traffic is
//! decided by that web ACL: a request it refuses is answered at the edge and never
//! reaches the listener's action, and a request it allows reaches the listener carrying
//! the headers every `CustomRequestHandling` on the way inserted.
//!
//! The decision itself is WAFv2's own
//! ([`service_com_amazonaws_wafv2_awswaf_20190729::service::edge::decide`]): this module
//! holds no second reading of a rule tree. It does the two things the decision needs and
//! only this service can do — name WHICH protected resource the request addresses (the
//! load balancer's stored ARN, which is the ARN the binding was written under) and read
//! the inbound request into the components a `FieldToMatch` names — and says what the
//! edge answers:
//!
//! * a decision that lets the request through is [`Decision::Unchanged`], or
//!   [`Decision::Allowed`] with the headers to carry onto the request the listener's
//!   rules are evaluated against;
//! * a terminating action that configures its own `CustomResponse` is served BY WAF, with
//!   that response's status, headers and body;
//! * any other terminating action is answered with the status WAF serves it under
//!   (`403` for a `Block`) and no body — a body WAF renders for a blocked client is not
//!   this emulator's to invent, exactly as the sibling statuses this plane answers with
//!   carry none — carrying the headers WAF stamps on a response it generates itself, which
//!   for a `Captcha` or `Challenge` interception name the action that intercepted the
//!   request.

use aws_smithy_runtime_api::http::Request as RtRequest;
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge as waf_edge;
use service_com_amazonaws_wafv2_awswaf_20190729::service::logs as waf_logs;

use super::data_plane::{DataPlaneRequest, FORWARDED_HOST_HEADER};

/// The status a terminating action with no `CustomResponse` of its own is answered under
/// when the action names none — `EdgeAction::default_status` answers one for every
/// terminating action, so this is only the fallback for an action that answers nothing.
const EDGE_REFUSAL_STATUS: u16 = 403;

/// The header the host a request was ADDRESSED to travels in (RFC 9110 section 7.2), which
/// a record of the request reproduces as the client sent it ([`client_headers`]).
const HOST_HEADER: &str = "host";

/// What the web ACL in front of a load balancer made of one request.
#[derive(Debug)]
pub enum Decision {
    /// No web ACL is in front of this load balancer, or the one that is allowed the
    /// request and inserted nothing into it: the listener serves the request as it
    /// arrived.
    Unchanged,
    /// The web ACL allowed the request and a `CustomRequestHandling` on the way inserted
    /// these headers, which the listener's rules and its targets are to see.
    Allowed(Vec<(String, String)>),
    /// The web ACL did not let the request through: this is what the edge answers, and
    /// none of the listener's actions is performed.
    Refused(EdgeAnswer),
}

/// The response the EDGE serves for a request the web ACL did not let through.
#[derive(Debug)]
pub struct EdgeAnswer {
    /// The status the refusal is answered under.
    pub status: u16,
    /// The media type of [`Self::body`], when the web ACL's custom response names one.
    pub content_type: Option<String>,
    /// The body the web ACL's custom response serves, empty when it configures none.
    pub body: Vec<u8>,
    /// The headers the web ACL's custom response configures, in that order.
    pub headers: Vec<(String, String)>,
}

/// What the web ACL associated with `load_balancer_arn` decides about `request` — the
/// request as this plane read it off the wire, whose body `req` carries — beside the record
/// that web ACL's own `LoggingConfiguration` logs about the request.
///
/// `traced` is the tracing header the load balancer serves this request under
/// ([`super::request_tracing`]), for a load balancer that traces the requests it serves:
/// the chain it names is the id WAF reports the request under, because "the load balancer
/// adds a header with a trace identifier to each request it receives" and that identifier
/// is what joins a record of the request to the request its target saw. `None` for a load
/// balancer that traces nothing, in which case WAF reports the request under the id it gave
/// the request itself.
///
/// The record is WAFv2's ([`waf_logs`]); this plane only DELIVERS it, with
/// `waf_logs::deliver`, because the write is a call made from the operation serving the
/// request. `None` when the web ACL logs nothing about this request.
///
/// What WAF is handed is the request AS THE CLIENT SENT IT ([`client_headers`]): the
/// decision is made on the client's own components, and the record of it reports them, so
/// neither reads a header of this emulator's own addressing.
///
/// The two stores are locked one after the other and never at the same time, and the
/// wafv2 side locks nothing of this service's, so the two cannot deadlock: the caller
/// releases this service's store before asking, and `decide` reads its own records under a
/// shared lock, evaluates with the lock released, writes the data plane's own
/// bookkeeping — the sample `GetSampledRequests` draws from — under an exclusive one, and
/// publishes the `AWS/WAFV2` counters of the dimensions that acted once that lock is gone.
pub(super) fn decision<Eng: Send + Sync + 'static>(
    engine: &Eng,
    load_balancer_arn: &str,
    req: &RtRequest,
    request: &DataPlaneRequest,
    traced: Option<&str>,
) -> (Decision, Option<waf_logs::LoggedRecord>) {
    // The body as it arrived, which is what a rule inspecting `FieldToMatch$Body` reads.
    // A request this plane serves is one the front door handed over whole, so its body is in
    // memory; a body that cannot be read as bytes is reported rather than quietly inspected
    // as an empty one, because an empty body matches nothing a body rule looks for.
    let body = match req.body().bytes() {
        Some(bytes) => bytes.to_vec(),
        None => {
            tracing::warn!(
                load_balancer = %load_balancer_arn,
                "the request's body cannot be read as bytes, so the web acl's body inspection \
                 runs against no body"
            );
            Vec::new()
        }
    };
    // The connection the load balancer accepted this request on: a request this plane
    // serves arrived through the emulator's front door, so it came from this machine
    // rather than from any address a client claims in a forwarded-for header.
    let inspected = waf_edge::InspectedRequest::of_parts(
        &request.method,
        &request.path,
        &request.query,
        client_headers(request),
        body,
        waf_edge::IN_PROCESS_CLIENT_IP,
    );
    // What THIS plane states about the request beside the request itself: the id the load
    // balancer gave it, which is the chain of the trace it stamps on every request it
    // serves.
    let context = waf_edge::ViewerContext {
        request_id: traced
            .and_then(super::request_tracing::chain_of)
            .map(str::to_string),
        ..waf_edge::ViewerContext::default()
    };
    let Some(decided) =
        waf_edge::decide_connection(engine, load_balancer_arn, &inspected, &context)
    else {
        // No web ACL is in front of this load balancer — or the wafv2 service is not
        // mounted in this process at all, so no binding can exist.
        return (Decision::Unchanged, None);
    };
    let logged = decided.log_record.clone();
    if decided.action.is_allow() {
        if decided.inserted_headers.is_empty() {
            return (Decision::Unchanged, logged);
        }
        return (Decision::Allowed(decided.inserted_headers), logged);
    }
    tracing::info!(
        load_balancer = %load_balancer_arn,
        rule = decided.rule_name.as_deref().unwrap_or("<default action>"),
        "the web acl in front of this load balancer does not let the request through"
    );
    // A terminating action that configures its own `CustomResponse` is served BY WAF: the
    // status, the headers and the body are the web ACL's own, and the listener's actions
    // are not consulted, because the load balancer never produced the response. Either way
    // the answer carries the headers WAF stamps on a response it generates itself —
    // `EdgeDecision::response_headers`, which names the action of a `Captcha` or
    // `Challenge` interception.
    let stamped = decided.response_headers;
    let refused = Decision::Refused(match decided.custom_response {
        Some(custom) => EdgeAnswer {
            status: custom.status,
            content_type: custom.content_type,
            body: custom.body,
            headers: custom.headers.into_iter().chain(stamped).collect(),
        },
        None => EdgeAnswer {
            status: decided
                .action
                .default_status()
                .unwrap_or(EDGE_REFUSAL_STATUS),
            content_type: None,
            body: Vec::new(),
            headers: stamped,
        },
    });
    (refused, logged)
}

/// The headers of `request` AS THE CLIENT SENT THEM, which is what WAF inspects and what a
/// record of the request reproduces.
///
/// A request a load balancer's own socket accepted is handed to this plane re-addressed to
/// this service's own endpoint, with the host the client dialled carried beside it
/// ([`FORWARDED_HOST_HEADER`]) — addressing of this EMULATOR's own, which no client wrote
/// and which says nothing about the request. So the two are undone here: the `Host` header
/// reads the authority the client ADDRESSED, as the plane resolved it
/// ([`addressed_authority`]), and the header that carried it travels no further. Every
/// other header is the client's own and is passed on exactly as it arrived — including the
/// ones this load balancer's own attributes removed from the request before anything behind
/// it sees them ([`super::invalid_header_fields`]), which are gone from what it passes on
/// too.
fn client_headers(request: &DataPlaneRequest) -> Vec<(String, String)> {
    let addressed = addressed_authority(request);
    request
        .headers
        .iter()
        .filter(|(name, _)| name != FORWARDED_HOST_HEADER)
        .map(|(name, value)| match (name.as_str(), addressed.as_ref()) {
            (HOST_HEADER, Some(addressed)) => (name.clone(), addressed.clone()),
            _ => (name.clone(), value.clone()),
        })
        .collect()
}

/// The authority the CLIENT addressed, written as it would have sent it: the host this
/// plane resolved the request to have been addressed by
/// ([`DataPlaneRequest::addressed_the_published_name`]) and the port that same addressing
/// named, where it named one.
///
/// `None` for a request this plane resolved no addressed host for, which leaves the `Host`
/// header as it arrived: a host nothing resolved is not one to overwrite with an empty
/// value.
fn addressed_authority(request: &DataPlaneRequest) -> Option<String> {
    if request.host.is_empty() {
        return None;
    }
    let Some(port) = request.client_port.and_then(|port| u16::try_from(port).ok()) else {
        return Some(request.host.clone());
    };
    Some(::service_common::data_plane_addressing::host_port_authority(
        &request.host,
        port,
    ))
}
