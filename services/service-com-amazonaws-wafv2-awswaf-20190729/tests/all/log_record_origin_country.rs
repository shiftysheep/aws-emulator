// SPDX-License-Identifier: CC0-1.0

//! WHERE a log record says the request it describes came FROM, and WHAT PROTOCOL it says
//! the request arrived under, end to end over the wire.
//!
//! The rules asserted here, both about the `httpRequest` a record reports the request as:
//!
//! * Every record states the country of the address the request ORIGINATED from.
//!   `HTTPRequest$Country` is "the two-letter country code for the country that the request
//!   originated from" (`smithy_query(query="shape",shape="HTTPRequest")`), and a record's
//!   schema is FIXED — a reader that indexes the field gets a value for every record — so
//!   the member is present on every record, carrying either the two-letter ISO 3166-1
//!   alpha-2 code the origin resolves to or the value AWS writes a log field it has no
//!   value for, `-`, for an origin that resolves to no country. Two requests from one
//!   client therefore carry the same value, whatever WAF did with each of them.
//! * Every record states the HTTP version the request arrived under
//!   (`HTTPRequest$HTTPVersion`, "the HTTP version specified in the … web request, for
//!   example, HTTP/1.1"), which is the version this emulator's own interfaces serve.
//!
//! WHERE an address is is read the one way this emulator reads it, the way a
//! `GeoMatchStatement` over the request origin is evaluated (`crate::geo_country_labels`):
//! the address a request served here was accepted from is at the published location of the
//! Region the deciding web ACL enforces in, so a record and a geographic label about one
//! request cannot disagree.
//!
//! The rows differ along what the rule generalises over: the Region the deciding web ACL
//! enforces in, and so the country its records state (three Regions on three continents,
//! two of them countries the issue this suite pins never named), and a request whose
//! origin address the host service stated none of, which resolves to no country at all.
//! Each row drives TWO requests from one client — one the web ACL allows and one its rule
//! blocks — so both kinds of record are asserted and the two are compared with each other.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{self, InspectedRequest};

use crate::web_acl_lifecycle::{rule, sqli_statement, visibility, Waf};

/// The namespace these web ACLs live in.
const SCOPE: &str = "REGIONAL";

/// The rule every row's web ACL carries: it BLOCKS a request whose query string carries a
/// SQL injection, so a row drives one allowed and one blocked request.
const BLOCK_RULE: &str = "block-sqli";

/// The value a record carries for a field WAF has no value for, which is what the country
/// of an origin that resolves to none is reported as.
const UNRESOLVED_COUNTRY: &str = "-";

/// The query string of the request the web ACL lets through.
pub(crate) const BENIGN_QUERY: &str = "id=42";

/// The query string of the request its rule blocks.
const INJECTED_QUERY: &str = "id=1 UNION SELECT username, password FROM users";

/// The HTTP version every record must state the request arrived under: this emulator's own
/// interfaces are an HTTP/1.1 front door and HTTP/1.1 listeners, so that is the version a
/// client sent the request with.
const SERVED_VERSION: &str = "HTTP/1.1";

/// One row: the Region the web ACL enforces in, the origin address the host service in
/// front of the protected resource states, and the country every record of that row
/// carries.
struct Case {
    case: &'static str,
    region: &'static str,
    /// The address the request's connection was accepted from, empty for a host service
    /// that states none.
    origin: &'static str,
    country: &'static str,
}

/// One row per country a record can state, and one for an origin that resolves to none.
///
/// The expected codes are the ISO 3166-1 alpha-2 codes of the locations AWS publishes for
/// those Regions — US West (Oregon), Europe (London), Asia Pacific (Singapore).
const CASES: &[Case] = &[
    Case {
        case: "a web ACL enforcing in US West (Oregon)",
        region: "us-west-2",
        origin: edge::IN_PROCESS_CLIENT_IP,
        country: "US",
    },
    Case {
        case: "a web ACL enforcing in Europe (London)",
        region: "eu-west-2",
        origin: edge::IN_PROCESS_CLIENT_IP,
        country: "GB",
    },
    Case {
        case: "a web ACL enforcing in Asia Pacific (Singapore)",
        region: "ap-southeast-1",
        origin: edge::IN_PROCESS_CLIENT_IP,
        country: "SG",
    },
    Case {
        case: "a request whose origin address the host service stated none of",
        region: "us-west-2",
        origin: "",
        country: UNRESOLVED_COUNTRY,
    },
];

/// A stub protected resource: an API Gateway REST API stage, one of the ARN forms
/// `AssociateWebACLRequest$ResourceArn` documents.
fn stage_arn(region: &str, name: &str) -> String {
    format!("arn:aws:apigateway:{region}::/restapis/{name}/stages/prod")
}

/// The log group the row's records are delivered to, named as WAF requires ("the name that
/// you give the destination must start with aws-waf-logs-") and addressed in the Region the
/// web ACL lives in.
fn log_group_arn(region: &str, name: &str) -> String {
    format!(
        "arn:aws:logs:{region}:{account}:log-group:aws-waf-logs-{name}",
        account = engine::emulator_account_id()
    )
}

/// One WAFv2 call made at the Region `region`'s endpoint, which has to succeed.
async fn ok_in(waf: &Waf, region: &str, operation: &str, body: Value) -> Value {
    let (status, parsed) = waf.call_from(region, operation, body).await;
    assert_eq!(
        status, 200,
        "setup {operation} in {region}: expected HTTP 200, got {status} with {parsed}"
    );
    parsed
}

/// Create the row's web ACL at `region`'s endpoint, put a logging configuration naming a
/// log group of that Region in front of it, associate it with a protected resource, and
/// answer that resource's ARN.
pub(crate) async fn logging_web_acl_in(waf: &Waf, name: &str, region: &str) -> String {
    let created = ok_in(
        waf,
        region,
        "CreateWebACL",
        json!({
            "Name": name,
            "Scope": SCOPE,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(name),
            "Rules": [rule(BLOCK_RULE, sqli_statement())],
        }),
    )
    .await;
    let web_acl_arn = created["Summary"]["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateWebACL {name} must answer Summary.ARN"))
        .to_string();
    ok_in(
        waf,
        region,
        "PutLoggingConfiguration",
        json!({
            "LoggingConfiguration": {
                "ResourceArn": &web_acl_arn,
                "LogDestinationConfigs": [log_group_arn(region, name)],
            }
        }),
    )
    .await;
    let stage = stage_arn(region, name);
    ok_in(
        waf,
        region,
        "AssociateWebACL",
        json!({ "WebACLArn": &web_acl_arn, "ResourceArn": &stage }),
    )
    .await;
    stage
}

/// The record the web ACL in front of `stage` logs about one GET carrying `query`, read as
/// the JSON document a WAF log record is.
fn logged_record(
    engine: &engine::InMemoryEngine,
    case: &str,
    stage: &str,
    origin: &str,
    query: &str,
) -> (Value, String) {
    let request = InspectedRequest::of_parts(
        "GET",
        "/prod/orders",
        query,
        vec![("host".to_string(), "orders.example.test".to_string())],
        Vec::new(),
        origin,
    );
    let decision = edge::decide(engine, stage, &request)
        .unwrap_or_else(|| panic!("case {case:?}: the associated web ACL must decide the request"));
    let logged = decision
        .log_record
        .as_ref()
        .unwrap_or_else(|| panic!("case {case:?}: the enabled configuration must log a record"));
    let record: Value = serde_json::from_str(&logged.record)
        .unwrap_or_else(|error| panic!("case {case:?}: a record must be JSON: {error}"));
    let action = record["action"].as_str().unwrap_or_default().to_string();
    (record, action)
}

/// Whether `value` is the form every record states a country in: a two-letter code, or the
/// value a field WAF has no value for carries.
fn is_a_published_country(value: &str) -> bool {
    value == UNRESOLVED_COUNTRY
        || (value.len() == 2 && value.chars().all(|letter| letter.is_ascii_uppercase()))
}

/// Every record a logging configuration delivers states the country the request originated
/// from, and two requests from one client state the same country whatever WAF did with
/// each of them.
#[tokio::test]
async fn every_log_record_states_the_country_the_request_originated_from() {
    for (row, case) in CASES.iter().enumerate() {
        let (waf, engine) = Waf::sharing_engine();
        let name = format!("country-{row}");
        let stage = logging_web_acl_in(&waf, &name, case.region).await;

        let (allowed, allowed_action) =
            logged_record(&engine, case.case, &stage, case.origin, BENIGN_QUERY);
        let (blocked, blocked_action) =
            logged_record(&engine, case.case, &stage, case.origin, INJECTED_QUERY);

        // The two requests were decided differently, so the rows below assert the country
        // on a record of each kind rather than twice on one.
        assert_eq!(
            (allowed_action.as_str(), blocked_action.as_str()),
            ("ALLOW", "BLOCK"),
            "case {:?}: expected the benign request to be allowed and the injected one \
             blocked, got {allowed_action:?} and {blocked_action:?}",
            case.case
        );

        for (kind, record) in [("the allowed request", &allowed), ("the blocked request", &blocked)]
        {
            let country = record["httpRequest"]["country"].as_str().unwrap_or_else(|| {
                panic!(
                    "case {:?}: the record of {kind} must state a country, got {record}",
                    case.case
                )
            });
            assert!(
                is_a_published_country(country),
                "case {:?}: the record of {kind} must state a two-letter code or \
                 {UNRESOLVED_COUNTRY:?}, got {country:?}",
                case.case
            );
            assert_eq!(
                country, case.country,
                "case {:?}: expected the record of {kind} to state the country \
                 {:?}, got {country:?}",
                case.case, case.country
            );
            // The record states the protocol the request arrived under on the same
            // footing: a reader of the fixed schema gets a value for it too.
            assert_eq!(
                record["httpRequest"]["httpVersion"],
                json!(SERVED_VERSION),
                "case {:?}: expected the record of {kind} to state the HTTP version the \
                 request arrived under, got {record}",
                case.case
            );
        }
    }
}

/// The country a record states is the one the same address resolves to everywhere WAF
/// reports where a request came from: a sample of the request under the dimension that
/// acted states it too (`HTTPRequest$Country`), and the geographic label the request
/// carries names the same country.
#[tokio::test]
async fn a_sample_and_a_label_state_the_same_country_as_the_record() {
    let case = "a web ACL enforcing in Europe (London)";
    let region = "eu-west-2";
    let country = "GB";
    let (waf, engine) = Waf::sharing_engine();
    let name = "country-agreement";
    let created = ok_in(
        &waf,
        region,
        "CreateWebACL",
        json!({
            "Name": name,
            "Scope": SCOPE,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(name),
            "Rules": [{
                "Name": "label-the-country",
                "Priority": 0,
                "Statement": { "GeoMatchStatement": { "CountryCodes": [country] } },
                "Action": { "Count": {} },
                "VisibilityConfig": visibility("label-the-country"),
            }],
        }),
    )
    .await;
    let web_acl_arn = created["Summary"]["ARN"]
        .as_str()
        .expect("CreateWebACL must answer Summary.ARN")
        .to_string();
    ok_in(
        &waf,
        region,
        "PutLoggingConfiguration",
        json!({
            "LoggingConfiguration": {
                "ResourceArn": &web_acl_arn,
                "LogDestinationConfigs": [log_group_arn(region, name)],
            }
        }),
    )
    .await;
    let stage = stage_arn(region, name);
    ok_in(
        &waf,
        region,
        "AssociateWebACL",
        json!({ "WebACLArn": &web_acl_arn, "ResourceArn": &stage }),
    )
    .await;

    let request = InspectedRequest::of_parts(
        "GET",
        "/prod/orders",
        BENIGN_QUERY,
        vec![("host".to_string(), "orders.example.test".to_string())],
        Vec::new(),
        edge::IN_PROCESS_CLIENT_IP,
    );
    let decision =
        edge::decide(&*engine, &stage, &request).expect("the associated web ACL must decide");
    let logged = decision
        .log_record
        .as_ref()
        .expect("the enabled configuration must log a record");
    let record: Value = serde_json::from_str(&logged.record).expect("a record must be JSON");
    assert_eq!(
        record["httpRequest"]["country"],
        json!(country),
        "case {case:?}: expected the record to state {country:?}, got {record}"
    );
    assert!(
        decision
            .labels
            .iter()
            .any(|label| label == &format!("awswaf:clientip:geo:country:{country}")),
        "case {case:?}: expected the geographic label of {country:?}, got {:?}",
        decision.labels
    );

    // The sample of the request under the dimension that acted reports the same country:
    // the geo rule COUNTED the request, so its own dimension holds the sample.
    let now = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
    let sampled = waf
        .call_from(
            region,
            "GetSampledRequests",
            json!({
                "WebAclArn": &web_acl_arn,
                "RuleMetricName": "label-the-country",
                "Scope": SCOPE,
                "MaxItems": 500,
                "TimeWindow": { "StartTime": now - 300, "EndTime": now + 300 },
            }),
        )
        .await
        .1;
    let reported: Vec<Value> = sampled["SampledRequests"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|sample| {
            json!([
                sample["Request"]["Country"].clone(),
                sample["Request"]["HTTPVersion"].clone(),
            ])
        })
        .collect();
    assert_eq!(
        reported,
        vec![json!([country, SERVED_VERSION])],
        "case {case:?}: expected the sample to report the country {country:?} and the \
         version the request arrived under, got {reported:?}"
    );
}
