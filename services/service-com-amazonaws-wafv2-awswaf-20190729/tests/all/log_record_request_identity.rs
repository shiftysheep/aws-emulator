// SPDX-License-Identifier: CC0-1.0

//! WHICH REQUEST a log record is about: the id a record names the request it describes by.
//!
//! The rule asserted here: **a record names the request by the id the service that TOOK the
//! request gave it, and by the id WAF itself gave the evaluation where that service gave
//! the request none.** `HTTPRequest` carries the request's own `requestId` beside the
//! components the request was read into, so every record names its request: the id is what
//! joins a record to the request the serving service answered and to the records that
//! service wrote about it. The host service's own id is what a client holds — an Application
//! Load Balancer's trace identifier is pinned over the wire in that service's own suite
//! (`web_acl_log_record_trace_id`) — and a plane that gives a request no id of its own
//! leaves WAF's, which is fresh per request.
//!
//! The rows differ along what the rule generalises over: whether the serving plane states an
//! id at all, what it states (a trace identifier, an edge request id), and how many requests
//! one web ACL decides in a row — a record names ONE request, so two requests are never
//! named the same.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use serde_json::Value;
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{
    self, InspectedRequest, ViewerContext,
};

use crate::log_record_origin_country::{logging_web_acl_in, BENIGN_QUERY};
use crate::web_acl_lifecycle::{Waf, TEST_REGION};

/// The value a record carries for a field WAF has no value for, which no record's id is.
const UNKNOWN: &str = "-";

/// What one row's serving plane states about the request beside the request itself.
struct Case {
    case: &'static str,
    /// The id that plane gave the request, or `None` for a plane that gives none.
    stated: Option<&'static str>,
}

/// One row per kind of id a serving plane states, and one for a plane that states none.
///
/// The stated ids are the forms the services that take a protected resource's traffic give
/// a request: an Application Load Balancer's trace identifier (`1-<8 hex>-<24 hex>`) and a
/// CloudFront distribution's own edge request id.
const CASES: &[Case] = &[
    Case {
        case: "a plane that states the trace identifier it serves the request under",
        stated: Some("1-67891233-abcdef012345678912345678"),
    },
    Case {
        case: "a plane that states an edge request id of its own",
        stated: Some("K3zVHjPMz7hLq2Qe1nF4bXwRtY6uIoPaSdFgHjKlZxCvBnM="),
    },
    Case {
        case: "a plane that gives the request no id of its own",
        stated: None,
    },
];

/// The record the web ACL in front of `stage` logs about one request the plane states
/// `stated` about, read as the JSON document a WAF log record is.
fn logged_record(
    engine: &engine::InMemoryEngine,
    case: &str,
    stage: &str,
    stated: Option<&str>,
) -> Value {
    let request = InspectedRequest::of_parts(
        "GET",
        "/prod/orders",
        BENIGN_QUERY,
        vec![("host".to_string(), "orders.example.test".to_string())],
        Vec::new(),
        edge::IN_PROCESS_CLIENT_IP,
    );
    let context = ViewerContext {
        request_id: stated.map(str::to_string),
        ..ViewerContext::default()
    };
    let decision = edge::decide_connection(engine, stage, &request, &context)
        .unwrap_or_else(|| panic!("case {case:?}: the associated web ACL must decide the request"));
    let logged = decision
        .log_record
        .as_ref()
        .unwrap_or_else(|| panic!("case {case:?}: the enabled configuration must log a record"));
    serde_json::from_str(&logged.record)
        .unwrap_or_else(|error| panic!("case {case:?}: a record must be JSON: {error}"))
}

/// The `requestId` a record names its request by.
fn named(case: &str, record: &Value) -> String {
    record["httpRequest"]["requestId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the record must name its request, got {record}"))
        .to_string()
}

/// Every record names the request it describes by the id the serving plane gave it, and by
/// an id of WAF's own where that plane gave none.
#[tokio::test]
async fn every_record_names_the_request_by_the_id_the_serving_plane_gave_it() {
    for (row, case) in CASES.iter().enumerate() {
        let (waf, engine) = Waf::sharing_engine();
        let name = format!("named-{row}");
        let stage = logging_web_acl_in(&waf, &name, TEST_REGION).await;

        let record = logged_record(&engine, case.case, &stage, case.stated);
        let named = named(case.case, &record);
        assert_ne!(
            named, UNKNOWN,
            "case {:?}: every record names its request, got {named:?} in {record}",
            case.case
        );
        match case.stated {
            Some(stated) => assert_eq!(
                named, stated,
                "case {:?}: expected the record to name the id the plane gave the request, \
                 got {named:?}",
                case.case
            ),
            None => {
                // The id WAF gave the evaluation: an id of its own, and never one of the
                // request's own components echoed back as one.
                assert!(
                    !named.is_empty() && named != BENIGN_QUERY,
                    "case {:?}: expected an id of WAF's own, got {named:?}",
                    case.case
                );
            }
        }
    }
}

/// A record names ONE request: two requests the same web ACL decides, neither of which the
/// serving plane gave an id, are named by two different ids.
#[tokio::test]
async fn two_requests_are_never_named_the_same() {
    let case = "two requests one web ACL decided";
    let (waf, engine) = Waf::sharing_engine();
    let stage = logging_web_acl_in(&waf, "named-apart", TEST_REGION).await;
    let first = named(case, &logged_record(&engine, case, &stage, None));
    let second = named(case, &logged_record(&engine, case, &stage, None));
    assert_ne!(
        first, second,
        "case {case:?}: each request is named by an id of its own, got {first:?} twice"
    );
}
