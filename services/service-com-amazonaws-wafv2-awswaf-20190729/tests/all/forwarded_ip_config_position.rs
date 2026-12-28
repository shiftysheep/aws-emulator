// SPDX-License-Identifier: CC0-1.0

//! WHICH entry of a forwarded chain a `ForwardedIPConfig` reads, and what happens when that
//! entry is not an address.
//!
//! The rule asserted here: "WAF only evaluates the first IP address found in the specified
//! HTTP header" (`smithy_query(query="doc",shape="ForwardedIPConfig")`), and that
//! configuration names no position of its own — unlike an `IPSetForwardedIPConfig`, whose
//! `Position` chooses among the entries — so the ONE position it reads is the first entry of
//! the chain the client wrote. An entry that is not an address still occupies that position,
//! so one further along the chain never stands in for it: the position then holds no valid IP
//! address, which is exactly the case `FallbackBehavior` is defined for — "the match status
//! to assign to the web request if the request doesn't have a valid IP address in the
//! specified position", with `MATCH` meaning "treat the web request as matching the rule
//! statement. WAF applies the rule action to the request"
//! (`smithy_query(query="shape",shape="ForwardedIPConfig")`).
//!
//! The chain a web ACL inspects is the one the front end of the protected resource states:
//! such a hop appends the address it accepted the connection from to the end of the header's
//! value, so a client that claims a malformed value sends the inspection a chain whose FIRST
//! entry is not an address and whose last one is. That is the shape every row below is
//! written in.
//!
//! The rows differ along what the rule generalises over: whether the first entry is an
//! address, what kind of address it is (one this emulator can place at a country and one it
//! cannot), how many entries follow a malformed one, the form the malformed entry takes, each
//! `FallbackBehavior` the model declares, and a request carrying no such header at all.

use serde_json::json;
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{self, InspectedRequest};

use crate::web_acl_lifecycle::{visibility, Waf};

/// The namespace these web ACLs live in.
const SCOPE: &str = "REGIONAL";

/// The header the rows' statements read, the one a front end states the chain in.
const FORWARDED_FOR: &str = "X-Forwarded-For";

/// The country the geo rule matches against: one no row's address resolves to, so a row that
/// blocks does so through the fallback rather than through the criterion. `CountryCode`'s own
/// vocabulary carries it (`smithy_query(query="shape",shape="CountryCode")`).
const COUNTRY_CODE: &str = "AQ";

/// One row: the case, the chain the web ACL inspects, the statement's `FallbackBehavior`, and
/// whether the request is refused by the geo rule's `Block` action.
struct Case {
    case: &'static str,
    /// The value of the forwarded-for header the inspection reads, or `None` for a request
    /// carrying no such header — where the address the front end forwards is the whole chain.
    chain: Option<&'static str>,
    fallback: &'static str,
    blocked: bool,
}

/// The address a request served in process is accepted from, which a front end states at the
/// end of the chain.
const SOURCE: &str = edge::IN_PROCESS_CLIENT_IP;

const CASES: &[Case] = &[
    Case {
        case: "a chain whose first entry is not an address, with the MATCH fallback",
        chain: Some("not-an-ip, 127.0.0.1"),
        fallback: "MATCH",
        blocked: true,
    },
    Case {
        case: "the same chain with the NO_MATCH fallback",
        chain: Some("not-an-ip, 127.0.0.1"),
        fallback: "NO_MATCH",
        blocked: false,
    },
    Case {
        case: "a malformed first entry followed by several addresses, with the MATCH \
               fallback",
        chain: Some("not-an-ip, 198.51.100.9, 127.0.0.1"),
        fallback: "MATCH",
        blocked: true,
    },
    Case {
        case: "a first entry that is an address with a port rather than an address, with the \
               MATCH fallback",
        chain: Some("203.0.113.7:8443, 127.0.0.1"),
        fallback: "MATCH",
        blocked: true,
    },
    Case {
        case: "a first entry this emulator can place at a country, with the MATCH fallback",
        chain: Some("127.0.0.1"),
        fallback: "MATCH",
        blocked: false,
    },
    Case {
        case: "a first entry that is an address this emulator cannot place, with the MATCH \
               fallback",
        chain: Some("203.0.113.7, 127.0.0.1"),
        fallback: "MATCH",
        blocked: true,
    },
    Case {
        case: "the same chain with the NO_MATCH fallback",
        chain: Some("203.0.113.7, 127.0.0.1"),
        fallback: "NO_MATCH",
        blocked: false,
    },
    Case {
        case: "a request carrying no forwarded-for header at all, with the MATCH fallback",
        chain: None,
        fallback: "MATCH",
        blocked: false,
    },
];

/// A stub protected resource: an API Gateway REST API stage, the ARN form
/// `AssociateWebACLRequest$ResourceArn` documents for one. Each row binds its own, so no two
/// web ACLs decide one request.
fn stage_arn(row: &str) -> String {
    format!("arn:aws:apigateway:us-west-2::/restapis/{row}/stages/prod")
}

/// The row's web ACL: `DefaultAction` Allow and one rule that BLOCKS what its geo statement
/// matches, so the verdict on the request is the statement's own.
async fn in_front(waf: &Waf, name: &str, case: &Case) -> String {
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "Rules": [{
                    "Name": "geo",
                    "Priority": 0,
                    "Statement": {
                        "GeoMatchStatement": {
                            "CountryCodes": [COUNTRY_CODE],
                            "ForwardedIPConfig": {
                                "HeaderName": FORWARDED_FOR,
                                "FallbackBehavior": case.fallback,
                            },
                        },
                    },
                    "Action": { "Block": {} },
                    "VisibilityConfig": visibility("geo"),
                }],
            }),
        )
        .await;
    let web_acl_arn = created["Summary"]["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: CreateWebACL must answer Summary.ARN", case.case))
        .to_string();
    let stage = stage_arn(name);
    waf.ok(
        "AssociateWebACL",
        json!({ "WebACLArn": &web_acl_arn, "ResourceArn": &stage }),
    )
    .await;
    stage
}

/// RULE: the configuration reads the FIRST entry of the chain, and a first entry that is not
/// an address leaves the position with no valid IP address — which the statement's own
/// `FallbackBehavior` decides, whatever the entries behind it are.
#[tokio::test]
async fn a_forwarded_ip_config_decides_on_the_first_entry_of_the_chain() {
    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in CASES.iter().enumerate() {
        let name = format!("fwdpos-{row}");
        let stage = in_front(&waf, &name, case).await;
        let headers: Vec<(String, String)> = case
            .chain
            .map(|chain| vec![(FORWARDED_FOR.to_string(), chain.to_string())])
            .unwrap_or_default();
        let request =
            InspectedRequest::of_parts("GET", "/prod/orders", "", headers, Vec::new(), SOURCE);
        let decision = edge::decide(&*engine, &stage, &request)
            .unwrap_or_else(|| panic!("case {:?}: the associated web ACL must decide", case.case));
        assert_eq!(
            !decision.action.is_allow(),
            case.blocked,
            "case {:?}: expected the request to be {}, got the action {:?} with the labels {:?}",
            case.case,
            if case.blocked { "blocked" } else { "served" },
            decision.action,
            decision.labels
        );
    }
}
