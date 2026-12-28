// SPDX-License-Identifier: CC0-1.0

//! The country a geo match statement labels a request with, and what a sample of that
//! request reports, end to end over the wire.
//!
//! The rules asserted here:
//!
//! * "A geo match rule labels every request that it inspects regardless of whether it
//!   finds a match", with "the label formats … `awswaf:clientip:geo:country:<ISO country
//!   code>`" for the request origin and `awswaf:forwardedip:geo:country:<ISO country
//!   code>` for the address a `ForwardedIPConfig` names
//!   (`smithy_query(query="shape",shape="GeoMatchStatement")`). A request whose address
//!   cannot be placed in a country is labelled with the code WAF uses for exactly that,
//!   `XX`, which is not one of the alpha-2 codes `CountryCodes` matches against
//!   (`smithy_query(query="shape",shape="CountryCode")`) — so such a request satisfies no
//!   country criterion and is acted on through the label alone.
//! * A statement whose configured header holds nothing it can judge the request by — no
//!   valid address at all, or an address whose country cannot be determined — is decided
//!   by its `FallbackBehavior`: "the match status to assign to the web request if the
//!   request doesn't have a valid IP address in the specified position".
//! * `SampledHTTPRequest$Labels` is "labels applied to the web request by matching rules"
//!   (`smithy_query(query="doc",shape="SampledHTTPRequest",member="Labels")`), so the
//!   sample of a request reports a geographic label only where the rule that inspected
//!   MATCHED the request: a geo rule labels every request it inspects, but a rule whose
//!   criterion the request does not satisfy applied nothing.
//!
//! The table spans the address a statement reads (the request origin, an address a client
//! forwarded, a header carrying no address at all, a header the request does not carry),
//! each fallback behavior, and both label namespaces.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{self, InspectedRequest};

use crate::web_acl_lifecycle::{visibility, Waf, TEST_REGION};

/// The namespace these web ACLs live in.
const SCOPE: &str = "REGIONAL";

/// The country label of a request whose address WAF could not place in a country.
const UNDETERMINED_COUNTRY_LABEL: &str = "awswaf:forwardedip:geo:country:XX";

/// The country label of a request read on its ORIGIN, which this emulator places at the
/// published location of the Region the web ACL enforces in — [`TEST_REGION`] is US West
/// (Oregon), so the country is the United States.
const ORIGIN_COUNTRY_LABEL: &str = "awswaf:clientip:geo:country:US";

/// What one row's geo rule reads, and what the request carries.
struct Case {
    case: &'static str,
    /// The `ForwardedIPConfig` the geo statement carries, or `None` to read the origin.
    forwarded: Option<(&'static str, &'static str)>,
    /// The headers the client sends.
    headers: &'static [(&'static str, &'static str)],
    /// The label the request must carry, or `None` where the statement labels nothing.
    label: Option<&'static str>,
    /// Whether the geo rule's own criterion matches, and so counts the request.
    matched: bool,
}

/// The header a forwarded address is commonly carried in.
const FORWARDED_FOR: &str = "X-Forwarded-For";

/// One row per address a geo statement can end up reading.
///
/// The addresses the rows forward are documentation addresses (`203.0.113.0/24`,
/// `2001:db8::/32`) and a private one: an address naming a host nowhere near this
/// process, which is the case a client forwards an address for.
const CASES: &[Case] = &[
    Case {
        case: "the request origin is placed at the Region the web ACL enforces in",
        forwarded: None,
        headers: &[],
        label: Some(ORIGIN_COUNTRY_LABEL),
        matched: true,
    },
    Case {
        case: "a forwarded address cannot be placed in a country",
        forwarded: Some((FORWARDED_FOR, "NO_MATCH")),
        headers: &[(FORWARDED_FOR, "203.0.113.7")],
        label: Some(UNDETERMINED_COUNTRY_LABEL),
        matched: false,
    },
    Case {
        case: "a forwarded IPv6 address cannot be placed either, and the MATCH fallback \
               decides the match status",
        forwarded: Some((FORWARDED_FOR, "MATCH")),
        headers: &[(FORWARDED_FOR, "2001:db8::1")],
        label: Some(UNDETERMINED_COUNTRY_LABEL),
        matched: true,
    },
    Case {
        case: "a forwarded address under another header name is read there",
        forwarded: Some(("X-Client-Address", "NO_MATCH")),
        headers: &[("X-Client-Address", "192.168.4.4")],
        label: Some(UNDETERMINED_COUNTRY_LABEL),
        matched: false,
    },
    Case {
        case: "a configured header carrying no valid address labels nothing and the \
               fallback MATCHes",
        forwarded: Some(("X-Client-Address", "MATCH")),
        headers: &[("X-Client-Address", "not-an-address")],
        label: None,
        matched: true,
    },
    Case {
        case: "the same header with the NO_MATCH fallback labels nothing and matches \
               nothing",
        forwarded: Some(("X-Client-Address", "NO_MATCH")),
        headers: &[("X-Client-Address", "not-an-address")],
        label: None,
        matched: false,
    },
];

/// The country codes every row's geo statement matches against: the country the origin is
/// placed at and one that is nowhere near it, so a row's verdict follows the address the
/// statement read rather than a criterion that takes everything or nothing.
const COUNTRY_CODES: &[&str] = &["US", "NZ"];

/// A stub protected resource: an API Gateway REST API stage, the one ARN form
/// `AssociateWebACLRequest$ResourceArn` documents for one. Each web ACL binds its own, so
/// no two of them decide one request.
fn stage_arn(row: &str) -> String {
    format!("arn:aws:apigateway:{TEST_REGION}::/restapis/{row}/stages/prod")
}

/// Seconds since the Unix epoch, now.
fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// The labels `GetSampledRequests` reports for the `metric` dimension of `web_acl_arn`.
async fn sampled_labels(waf: &Waf, web_acl_arn: &str, metric: &str) -> Vec<String> {
    let now = now_seconds();
    let answered = waf
        .ok(
            "GetSampledRequests",
            json!({
                "WebAclArn": web_acl_arn,
                "RuleMetricName": metric,
                "Scope": SCOPE,
                "MaxItems": 500,
                "TimeWindow": { "StartTime": now - 300, "EndTime": now + 300 },
            }),
        )
        .await;
    answered["SampledRequests"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|sample| sample["Labels"].as_array().cloned().unwrap_or_default())
        .filter_map(|label| label["Name"].as_str().map(str::to_string))
        .collect()
}

/// Every row's web ACL: one geo rule that only COUNTS what it matches, named `geo`, and
/// nothing else, so the labels are the inspection's and the decision is the default one.
async fn in_front(waf: &Waf, name: &str, case: &Case) -> (String, String) {
    let mut geo = json!({ "CountryCodes": COUNTRY_CODES });
    if let Some((header, fallback)) = case.forwarded {
        geo["ForwardedIPConfig"] = json!({
            "HeaderName": header,
            "FallbackBehavior": fallback,
        });
    }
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
                    "Statement": { "GeoMatchStatement": geo },
                    "Action": { "Count": {} },
                    "VisibilityConfig": visibility("geo"),
                }],
            }),
        )
        .await;
    let web_acl_arn = created["Summary"]["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWebACL {name} must answer Summary.ARN"))
        .to_string();
    let stage = stage_arn(name);
    waf.ok(
        "AssociateWebACL",
        json!({ "WebACLArn": &web_acl_arn, "ResourceArn": &stage }),
    )
    .await;
    (web_acl_arn, stage)
}

/// A geo match statement labels the request with the country of the address it read — the
/// undetermined-country code for an address it cannot place — and the sample of the
/// request reports that label where the statement's own criterion MATCHED, since a sample
/// reports the labels matching rules applied.
#[tokio::test]
async fn a_geo_statement_labels_the_country_of_the_address_it_reads() {
    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in CASES.iter().enumerate() {
        let name = format!("fwdgeo-{row}");
        let (web_acl_arn, stage) = in_front(&waf, &name, case).await;
        let request = InspectedRequest::of_parts(
            "GET",
            "/prod/orders",
            "",
            case.headers
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
            Vec::new(),
            edge::IN_PROCESS_CLIENT_IP,
        );
        let decision = edge::decide(&*engine, &stage, &request)
            .unwrap_or_else(|| panic!("case {:?}: the associated web ACL must decide", case.case));

        match case.label {
            Some(label) => assert!(
                decision.labels.iter().any(|carried| carried == label),
                "case {:?}: expected the request to carry {label:?}, got {:?}",
                case.case,
                decision.labels
            ),
            None => assert!(
                !decision
                    .labels
                    .iter()
                    .any(|carried| carried.contains(":geo:")),
                "case {:?}: expected no geographic label at all, got {:?}",
                case.case,
                decision.labels
            ),
        }

        // The sample of the dimension that ACTED on the request reports the labels a
        // MATCHING rule applied: the geo rule's own dimension where its criterion counted
        // the request, which is also the only case its geographic labels were applied by a
        // rule that matched; where the criterion did not match, the web ACL's
        // `DefaultAction` dimension holds the sample and no rule applied a label at all.
        let metric = if case.matched { "geo".to_string() } else { name.clone() };
        let reported = sampled_labels(&waf, &web_acl_arn, &metric).await;
        match case.label.filter(|_| case.matched) {
            Some(label) => assert!(
                reported.iter().any(|carried| carried == label),
                "case {:?}: expected the sample under {metric:?} to report {label:?}, got \
                 {reported:?}",
                case.case
            ),
            None => assert!(
                !reported.iter().any(|carried| carried.contains(":geo:")),
                "case {:?}: expected the sample under {metric:?} to report no geographic \
                 label, got {reported:?}",
                case.case
            ),
        }
    }
}

/// The undetermined country is a LABEL and not a criterion: a rule keyed on that label
/// acts on the request a geo rule could not place, which is how a geo decision is chained
/// to a second rule ("configure your geo match rule with Count action so that it only
/// labels requests. Then, add one or more label match rules to run after the geo match
/// rule", `GeoMatchStatement`) — while the sample of that request reports no label, because
/// the rule that attached it did not match and the rule that matched applied none.
#[tokio::test]
async fn a_label_rule_acts_on_the_country_a_geo_rule_could_not_determine() {
    let (waf, engine) = Waf::sharing_engine();
    let name = "fwdgeo-chained";
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "Rules": [
                    {
                        "Name": "geo",
                        "Priority": 0,
                        "Statement": {
                            "GeoMatchStatement": {
                                "CountryCodes": COUNTRY_CODES,
                                "ForwardedIPConfig": {
                                    "HeaderName": FORWARDED_FOR,
                                    "FallbackBehavior": "NO_MATCH",
                                },
                            },
                        },
                        "Action": { "Count": {} },
                        "VisibilityConfig": visibility("geo"),
                    },
                    {
                        "Name": "act-on-the-country",
                        "Priority": 1,
                        "Statement": {
                            "LabelMatchStatement": {
                                "Scope": "LABEL",
                                "Key": UNDETERMINED_COUNTRY_LABEL,
                            },
                        },
                        "Action": { "Block": {} },
                        "VisibilityConfig": visibility("act-on-the-country"),
                    },
                ],
            }),
        )
        .await;
    let web_acl_arn = created["Summary"]["ARN"]
        .as_str()
        .expect("CreateWebACL must answer Summary.ARN")
        .to_string();
    let stage = stage_arn(name);
    waf.ok(
        "AssociateWebACL",
        json!({ "WebACLArn": &web_acl_arn, "ResourceArn": &stage }),
    )
    .await;

    let request = InspectedRequest::of_parts(
        "GET",
        "/prod/orders",
        "",
        vec![(FORWARDED_FOR.to_string(), "203.0.113.7".to_string())],
        Vec::new(),
        edge::IN_PROCESS_CLIENT_IP,
    );
    let decision = edge::decide(&*engine, &stage, &request)
        .expect("the associated web ACL must decide the request");
    assert!(
        !decision.action.is_allow(),
        "case a rule keyed on the undetermined-country label: expected the request to be \
         blocked, got {:?} with the labels {:?}",
        decision.action,
        decision.labels
    );
    // The geo rule's own criterion did NOT match this request — its fallback says so — so
    // the label it attached while inspecting was applied by no matching rule, and the
    // sample of the request under the rule that blocked it reports no label:
    // `SampledHTTPRequest$Labels` is "labels applied to the web request by matching rules",
    // and the blocking rule carries no `RuleLabels` of its own.
    let reported = sampled_labels(&waf, &web_acl_arn, "act-on-the-country").await;
    assert!(
        reported.is_empty(),
        "case the blocked request: expected the sample to report no label, since the geo \
         rule that attached {UNDETERMINED_COUNTRY_LABEL:?} did not match, got {reported:?}"
    );
}
