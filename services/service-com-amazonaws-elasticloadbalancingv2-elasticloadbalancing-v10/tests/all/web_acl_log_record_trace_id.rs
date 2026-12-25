// SPDX-License-Identifier: CC0-1.0

//! The ID a WAF log record names one Application Load Balancer request by, end to end over
//! the wire.
//!
//! The rule under test: **a record names the request by the id the service that TOOK the
//! request gave it, and for an Application Load Balancer that id is the trace identifier the
//! load balancer stamps on every request it serves.** `HTTPRequest` carries the request's
//! own `requestId` beside the components the request was read into, and Elastic Load
//! Balancing's request tracing is what gives an ALB request an id: "the load balancer adds a
//! header with a trace identifier to each request it receives", a chain in the form X-Ray
//! gives a trace id (`1-<8 hex>-<24 hex>`). A request that arrives already naming a chain is
//! served on THAT chain — the load balancer inserts a leg of its own and leaves the chain
//! alone — so the record of such a request names the chain the client stated, which is what
//! lets a client join the record to its own trace.
//!
//! One identifier per request: the record, the request the target is handed and the load
//! balancer's own reports name the same one, so two requests never share an id and no reader
//! of a record is left with an id nothing else knows.
//!
//! The rows differ along what the rule generalises over: whether the client named a chain of
//! its own, whether what it named is a chain at all, and how many requests the load balancer
//! serves in a row. Every call is driven through the router's front door with WAFv2 (the
//! binding, the evaluation and the record) and CloudWatch Logs (the destination) mounted
//! beside this service on one engine, so a record is read back through the owning service's
//! own reader.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::alb_data_plane::{create_load_balancer, send, settle};
use crate::web_acl_log_records_per_request::{
    create_listener, log_destination, log_to, path_of, record_for, records_in, web_acl_in_front,
    WAF_LOGS_PREFIX,
};

/// The header a load balancer traces a request in.
const TRACE_HEADER: &str = "x-amzn-trace-id";

/// A chain a CLIENT states, in the form X-Ray gives a trace id, and the header naming it.
const CLIENT_CHAIN: &str = "1-67891233-abcdef012345678912345678";

/// What a client that already traces its own requests sends.
fn client_trace_header() -> String {
    format!("Root={CLIENT_CHAIN}")
}

/// Whether `value` is a trace id of the published form: `1-<8 hex>-<24 hex>`.
///
/// Checked structurally rather than against any one id: the id a load balancer mints is
/// fresh per request, so what a record must carry is the FORM, and the one case with a value
/// to compare against is the chain the client itself stated.
fn is_a_trace_id(value: &str) -> bool {
    let mut fields = value.split('-');
    let (Some("1"), Some(time), Some(unique), None) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return false;
    };
    let hex = |field: &str, digits: usize| {
        field.len() == digits && field.bytes().all(|byte| byte.is_ascii_hexdigit())
    };
    hex(time, 8) && hex(unique, 24)
}

/// What one request of the sequence carries, and what the record of it must name it by.
struct Case {
    case: &'static str,
    /// The tracing header the client sends, or `None` for a client that sends none.
    supplied: Option<&'static str>,
    /// The chain the record must name the request by, or `None` where the load balancer
    /// generated one of its own and only its FORM is known.
    chain: Option<&'static str>,
}

/// One row per request the load balancer serves, in the order they are sent.
const CASES: &[Case] = &[
    Case {
        case: "a client that traces nothing is served on a chain the load balancer generates",
        supplied: None,
        chain: None,
    },
    Case {
        case: "a client that named a chain of its own is served on that chain",
        supplied: Some(CLIENT_CHAIN),
        chain: Some(CLIENT_CHAIN),
    },
    Case {
        case: "a header naming no chain at all is served on a generated one",
        supplied: Some("nothing-of-a-trace"),
        chain: None,
    },
    Case {
        case: "a second untraced request is served on a chain of its own",
        supplied: None,
        chain: None,
    },
];

/// The `requestId` the record of the request for `path` names it by.
fn request_id_of(case: &str, records: &[Value], path: &str) -> String {
    let record = record_for(case, records, path);
    record["httpRequest"]["requestId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the record of {path:?} must name the request, got {record}")
        })
        .to_string()
}

/// Every record of a load balancer's traffic names its request by the trace identifier the
/// load balancer serves that request under: a chain the client stated where it stated one,
/// a generated chain otherwise, and a different one per request.
#[tokio::test]
async fn every_record_names_the_request_by_the_trace_the_load_balancer_serves_it_under() {
    let name = "waf-trace-id-alb";
    let (router, engine) = crate::web_acl_log_records_per_request::emulator_with_waf_and_logs();
    let (lb_arn, dns_name) = create_load_balancer(&router, name).await;
    create_listener(&router, &lb_arn).await;
    settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));
    let web_acl = web_acl_in_front(&router, name, json!([]), &lb_arn).await;
    let group = format!("{WAF_LOGS_PREFIX}{name}");
    let destination = log_destination(&router, &group).await;
    log_to(&router, &web_acl, &destination).await;

    // Every request of the sequence addresses its own path, so no record can stand in for
    // another's.
    for (index, case) in CASES.iter().enumerate() {
        let supplied = case.supplied.map(|supplied| match supplied == CLIENT_CHAIN {
            true => client_trace_header(),
            false => supplied.to_string(),
        });
        let headers: Vec<(&str, &str)> = supplied
            .as_deref()
            .map(|value| vec![(TRACE_HEADER, value)])
            .unwrap_or_default();
        let answered = send(&router, "GET", &dns_name, &path_of(index), &headers).await;
        assert_eq!(
            answered.status, 200,
            "case {:?}: the web ACL lets the request through to the listener, got status {} \
             with {:?}",
            case.case, answered.status, answered.body
        );
    }

    let records = records_in(&router, "the traced sequence", &group, CASES.len()).await;
    let mut named: Vec<String> = Vec::new();
    for (index, case) in CASES.iter().enumerate() {
        let path = path_of(index);
        let request_id = request_id_of(case.case, &records, &path);
        assert!(
            is_a_trace_id(&request_id),
            "case {:?}: expected the record to name the request by a trace id of the form \
             1-<8 hex>-<24 hex>, got {request_id:?}",
            case.case
        );
        if let Some(chain) = case.chain {
            assert_eq!(
                request_id, chain,
                "case {:?}: expected the record to name the chain the client stated, got \
                 {request_id:?}",
                case.case
            );
        }
        named.push(request_id);
    }

    // One identifier per request: the two requests the load balancer traced itself are named
    // by two different chains, so a reader of the destination can tell them apart.
    let generated: Vec<&String> = CASES
        .iter()
        .zip(named.iter())
        .filter(|(case, _)| case.chain.is_none())
        .map(|(_, named)| named)
        .collect();
    for (position, one) in generated.iter().enumerate() {
        for other in generated.iter().skip(position + 1) {
            assert_ne!(
                one, other,
                "case the generated chains: each request the load balancer traced must be \
                 named by a chain of its own, got {generated:?}"
            );
        }
    }
}
