// SPDX-License-Identifier: CC0-1.0

//! What the DATA plane reads out of one web request, and what it serves for it.
//!
//! Eight rules, each asserted over a table that spans its class rather than one recorded
//! request:
//!
//! * a `FieldToMatch$Cookies` match pattern selects cookies by their EXACT key, because a
//!   cookie key is case-sensitive, while a header pattern selects without regard to case;
//! * `FieldToMatch$HeaderOrder` presents the request's header names lower-cased, in the
//!   order sent, joined by `:` ("WAF separates the header names in the string using colons
//!   and no added spaces");
//! * a `GeoMatchStatement` labels every request it inspects with the country and region of
//!   the address it reads, whether or not it matches, and a `LabelMatchStatement` keyed on
//!   that namespace acts on the labelled request;
//! * a SAMPLE of a request reports the labels applied by rules whose statement MATCHED it
//!   and no others, while the request itself carries every label anything attached while
//!   inspecting it;
//! * the token inspection of a Bot Control group at `InspectionLevel` `TARGETED` labels a
//!   request by what it made of its WAF token, for the same kind of acting rule;
//! * an `IPSetReferenceStatement` judges the address the CONNECTION came from, and reads a
//!   forwarded-for header only where its `IPSetForwardedIPConfig` names one;
//! * a `Captcha` or `Challenge` interception serves the JavaScript interstitial to a client
//!   whose `Accept` asks for HTML, and a custom response serves what WAF substituted for
//!   the placeholders its values carry;
//! * a terminating `Block` that configures no custom response serves nothing of WAF's own,
//!   so the protected resource's service words the whole refusal, while one that configures
//!   a custom response serves exactly the payload the configuration holds.
//!
//! The web ACLs are built over the wire through WAFv2's own control plane, and the requests
//! are driven through the data plane's own entry point
//! ([`service_com_amazonaws_wafv2_awswaf_20190729::service::edge::decide`]) on the SAME
//! shared engine — this service models no data-plane endpoint of its own, because the
//! requests a web ACL decides arrive at the protected resource's endpoint.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{
    self, EdgeAction, EdgeDecision, InspectedRequest, ACTION_HEADER, IN_PROCESS_CLIENT_IP,
};

use crate::web_acl_lifecycle::{base64_of, visibility, Waf, TEST_REGION};

/// The `Scope` every web ACL here lives in: an API Gateway stage is a REGIONAL protected
/// resource.
const SCOPE: &str = "REGIONAL";

/// A stub protected resource: an API Gateway REST API stage, the one ARN form
/// `AssociateWebACLRequest$ResourceArn` documents for one. Each web ACL binds its own, so
/// no two of them decide one request.
fn stage_arn(row: &str) -> String {
    format!("arn:aws:apigateway:{TEST_REGION}::/restapis/{row}/stages/prod")
}

/// One web ACL rule: the name, the evaluation order, the statement and the action.
fn acl_rule(name: &str, priority: i64, statement: Value, action: Value) -> Value {
    json!({
        "Name": name,
        "Priority": priority,
        "Statement": statement,
        "Action": action,
        "VisibilityConfig": visibility(name),
    })
}

/// A `ByteMatchStatement` searching `field` for `value` under `constraint`, with the
/// transformations `transformations`.
fn byte_match(field: Value, value: &str, constraint: &str, transformations: Value) -> Value {
    json!({
        "ByteMatchStatement": {
            "SearchString": base64_of(value),
            "FieldToMatch": field,
            "TextTransformations": transformations,
            "PositionalConstraint": constraint,
        }
    })
}

/// The one transformation chain a row that transforms nothing carries (`NONE` is "no
/// transformation", and the member is required).
fn no_transformations() -> Value {
    json!([{ "Priority": 0, "Type": "NONE" }])
}

/// Create the web ACL `name` with `rules` and `extra` members, put it in front of its own
/// stage, and answer `(web ACL ARN, stage ARN)`.
async fn in_front(waf: &Waf, name: &str, rules: Value, extra: Value) -> (String, String) {
    let mut body = json!({
        "Name": name,
        "Scope": SCOPE,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": rules,
    });
    for (member, value) in extra.as_object().cloned().unwrap_or_default() {
        body[member] = value;
    }
    let created = waf.ok("CreateWebACL", body).await;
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

/// One request as the edge inspects it, read the ONE way a host service in front of a
/// protected resource reads an inbound request: `connection_source` is the address it
/// accepted the connection from, and `headers` are the ones the client sent.
fn request_from(
    connection_source: &str,
    path: &str,
    query_string: &str,
    headers: &[(&str, &str)],
) -> InspectedRequest {
    InspectedRequest::of_parts(
        "GET",
        path,
        query_string,
        headers
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
        Vec::new(),
        connection_source,
    )
}

/// The decision the web ACL in front of `stage` makes about `request`.
fn decided(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    stage: &str,
    request: &InspectedRequest,
    case: &str,
) -> EdgeDecision {
    edge::decide(&**engine, stage, request)
        .unwrap_or_else(|| panic!("case {case:?}: the associated web ACL must decide the request"))
}

/// Seconds since the Unix epoch, now.
fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// The labels `GetSampledRequests` reports for the `metric` dimension of `web_acl_arn`,
/// over every sample it holds.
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

/// A cookie pattern selects by the EXACT key a client sent, and a header pattern selects
/// without regard to case: the two components are addressed differently, so one table over
/// both pins which comparison each uses.
#[tokio::test]
async fn a_cookie_pattern_selects_by_exact_key_and_a_header_pattern_without_case() {
    /// What one row configures and sends.
    struct Case {
        case: &'static str,
        /// The `FieldToMatch` the blocking rule inspects.
        field: Value,
        /// The headers the request sends.
        headers: Vec<(&'static str, &'static str)>,
        /// Whether the rule must block the request.
        blocked: bool,
    }

    /// The `Cookies` field selecting `pattern` under `scope`.
    fn cookies(pattern: Value, scope: &str) -> Value {
        json!({
            "Cookies": {
                "MatchPattern": pattern,
                "MatchScope": scope,
                "OversizeHandling": "CONTINUE",
            }
        })
    }

    /// The `Headers` field selecting `pattern` under scope `VALUE`.
    fn headers(pattern: Value) -> Value {
        json!({
            "Headers": {
                "MatchPattern": pattern,
                "MatchScope": "VALUE",
                "OversizeHandling": "CONTINUE",
            }
        })
    }

    let cases = [
        Case {
            case: "IncludedCookies names the key exactly as the client spelled it",
            field: cookies(json!({ "IncludedCookies": ["SessionId"] }), "VALUE"),
            headers: vec![("Cookie", "SessionId=seek-me")],
            blocked: true,
        },
        Case {
            case: "IncludedCookies names another spelling of the key, so that cookie is \
                   not inspected",
            field: cookies(json!({ "IncludedCookies": ["sessionid"] }), "VALUE"),
            headers: vec![("Cookie", "SessionId=seek-me")],
            blocked: false,
        },
        Case {
            case: "IncludedCookies names one of several cookies, and only that one is \
                   inspected",
            field: cookies(json!({ "IncludedCookies": ["SessionId"] }), "VALUE"),
            headers: vec![("Cookie", "other=seek-me; SessionId=plain")],
            blocked: false,
        },
        Case {
            case: "ExcludedCookies names another spelling, so the cookie the client sent \
                   is still inspected",
            field: cookies(json!({ "ExcludedCookies": ["sessionid"] }), "VALUE"),
            headers: vec![("Cookie", "SessionId=seek-me")],
            blocked: true,
        },
        Case {
            case: "ExcludedCookies names the key exactly, so that cookie is left out",
            field: cookies(json!({ "ExcludedCookies": ["SessionId"] }), "VALUE"),
            headers: vec![("Cookie", "SessionId=seek-me")],
            blocked: false,
        },
        Case {
            case: "All inspects every cookie, whatever its key",
            field: cookies(json!({ "All": {} }), "VALUE"),
            headers: vec![("Cookie", "SessionId=seek-me")],
            blocked: true,
        },
        Case {
            case: "MatchScope KEY inspects the keys, not the values",
            field: cookies(json!({ "All": {} }), "KEY"),
            headers: vec![("Cookie", "seek-me=plain")],
            blocked: true,
        },
        Case {
            case: "MatchScope VALUE does not inspect the keys",
            field: cookies(json!({ "All": {} }), "VALUE"),
            headers: vec![("Cookie", "seek-me=plain")],
            blocked: false,
        },
        Case {
            case: "a request carrying no cookie at all has nothing to inspect",
            field: cookies(json!({ "IncludedCookies": ["SessionId"] }), "VALUE"),
            headers: Vec::new(),
            blocked: false,
        },
        Case {
            case: "IncludedHeaders names another spelling of a header name, which \
                   addresses the same header",
            field: headers(json!({ "IncludedHeaders": ["x-marker"] })),
            headers: vec![("X-Marker", "seek-me")],
            blocked: true,
        },
        Case {
            case: "ExcludedHeaders names another spelling, which excludes that header",
            field: headers(json!({ "ExcludedHeaders": ["x-marker"] })),
            headers: vec![("X-Marker", "seek-me")],
            blocked: false,
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in cases.iter().enumerate() {
        let name = format!("selects-{row}");
        let (_, stage) = in_front(
            &waf,
            &name,
            json!([acl_rule(
                "select",
                0,
                byte_match(case.field.clone(), "seek-me", "CONTAINS", no_transformations()),
                json!({ "Block": {} }),
            )]),
            json!({}),
        )
        .await;
        let request = request_from(IN_PROCESS_CLIENT_IP, "/prod/orders", "", &case.headers);
        let decision = decided(&engine, &stage, &request, case.case);
        let blocked = !decision.action.is_allow();
        assert_eq!(
            blocked, case.blocked,
            "case {:?}: expected blocked={}, got blocked={} from the action {:?} with \
             headers {:?}",
            case.case, case.blocked, blocked, decision.action, case.headers
        );
    }
}

/// The header-order field is the request's header NAMES, lower-cased, in the order sent,
/// joined by `:` — so a search for two adjacent names matches the request that sent them
/// that way and no other.
#[tokio::test]
async fn the_header_order_field_is_the_colon_joined_lower_cased_names() {
    /// What one row sends, and whether the rule searching for `search` must block it.
    struct Case {
        case: &'static str,
        search: &'static str,
        constraint: &'static str,
        headers: Vec<(&'static str, &'static str)>,
        blocked: bool,
    }

    let cases = [
        Case {
            case: "two names sent adjacently, in that order",
            search: "x-first:x-second",
            constraint: "CONTAINS",
            headers: vec![("X-First", "1"), ("X-Second", "2")],
            blocked: true,
        },
        Case {
            case: "the same two names sent in the other order",
            search: "x-first:x-second",
            constraint: "CONTAINS",
            headers: vec![("X-Second", "2"), ("X-First", "1")],
            blocked: false,
        },
        Case {
            case: "the two names with a third between them",
            search: "x-first:x-second",
            constraint: "CONTAINS",
            headers: vec![("X-First", "1"), ("X-Middle", "m"), ("X-Second", "2")],
            blocked: false,
        },
        Case {
            case: "the names are lower-cased, whatever case the client sent",
            search: "x-first:x-second",
            constraint: "CONTAINS",
            headers: vec![("X-FIRST", "1"), ("x-SECOND", "2")],
            blocked: true,
        },
        Case {
            case: "a comma is not the separator",
            search: "x-first,x-second",
            constraint: "CONTAINS",
            headers: vec![("X-First", "1"), ("X-Second", "2")],
            blocked: false,
        },
        Case {
            case: "the string names every header the request carries, in the order it \
                   carries them: the headers WAF inspects are the ones the CLIENT sent, so \
                   the addressing a host service's own forwarding carried the request here \
                   by is no part of the string",
            search: "x-first:x-middle:x-second",
            constraint: "EXACTLY",
            headers: vec![("X-First", "1"), ("X-Middle", "m"), ("X-Second", "2")],
            blocked: true,
        },
        Case {
            case: "the first name sent heads the string",
            search: "x-first:",
            constraint: "STARTS_WITH",
            headers: vec![("X-First", "1"), ("X-Second", "2")],
            blocked: true,
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in cases.iter().enumerate() {
        let name = format!("order-{row}");
        let (_, stage) = in_front(
            &waf,
            &name,
            json!([acl_rule(
                "order",
                0,
                byte_match(
                    json!({ "HeaderOrder": { "OversizeHandling": "CONTINUE" } }),
                    case.search,
                    case.constraint,
                    no_transformations(),
                ),
                json!({ "Block": {} }),
            )]),
            json!({}),
        )
        .await;
        // The row's headers are the ones the client sent, which are the headers WAF
        // inspects: the address the host service in front of the resource forwards for a
        // request carrying no forwarded-for header of its own is stated beside them, not
        // written into them.
        let request = request_from(IN_PROCESS_CLIENT_IP, "/prod/orders", "", &case.headers);
        let decision = decided(&engine, &stage, &request, case.case);
        let blocked = !decision.action.is_allow();
        assert_eq!(
            blocked, case.blocked,
            "case {:?}: expected blocked={} searching for {:?} under {}, got blocked={} \
             from the action {:?}",
            case.case, case.blocked, case.search, case.constraint, blocked, decision.action
        );
    }
}

/// A geo match rule LABELS every request it inspects, whether or not its own criterion
/// matches, and a label-match rule keyed on the namespace those labels live in acts on
/// every request so labelled. A sample of the request reports a label only where the rule
/// that applied it MATCHED.
#[tokio::test]
async fn a_geo_match_rule_labels_every_request_it_inspects() {
    /// What one row's geo rule matches against, and what the acting rule is keyed on.
    struct Case {
        case: &'static str,
        /// `GeoMatchStatement$CountryCodes`.
        countries: Value,
        /// The `LabelMatchStatement` the acting rule carries.
        label_match: Value,
        /// Whether the acting rule must block the request.
        blocked: bool,
        /// Whether the GEO rule's own criterion matches the request, which is what decides
        /// whether a sample reports the labels it attached.
        geo_matched: bool,
    }

    let cases = [
        Case {
            case: "the namespace rule acts on a geo rule that matched",
            countries: json!(["US", "CA"]),
            label_match: json!({ "Scope": "NAMESPACE", "Key": "awswaf:clientip:geo:country" }),
            blocked: true,
            geo_matched: true,
        },
        Case {
            case: "the namespace rule acts on a geo rule that did NOT match, because the \
                   labels are added either way",
            countries: json!(["NZ"]),
            label_match: json!({ "Scope": "NAMESPACE", "Key": "awswaf:clientip:geo:country" }),
            blocked: true,
            geo_matched: false,
        },
        Case {
            case: "the region namespace is labelled too",
            countries: json!(["NZ"]),
            label_match: json!({ "Scope": "NAMESPACE", "Key": "awswaf:clientip:geo:region" }),
            blocked: true,
            geo_matched: false,
        },
        Case {
            case: "a label rule keyed on a namespace nothing labelled acts on nothing",
            countries: json!(["NZ"]),
            label_match: json!({ "Scope": "NAMESPACE", "Key": "awswaf:forwardedip:geo:country" }),
            blocked: false,
            geo_matched: false,
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in cases.iter().enumerate() {
        let name = format!("geo-{row}");
        let (web_acl_arn, stage) = in_front(
            &waf,
            &name,
            json!([
                acl_rule(
                    "label-by-country",
                    0,
                    json!({ "GeoMatchStatement": { "CountryCodes": case.countries } }),
                    json!({ "Count": {} }),
                ),
                acl_rule(
                    "act-on-the-label",
                    1,
                    json!({ "LabelMatchStatement": case.label_match }),
                    json!({ "Block": {} }),
                ),
            ]),
            json!({}),
        )
        .await;
        let request = request_from(IN_PROCESS_CLIENT_IP, "/prod/orders", "", &[]);
        let decision = decided(&engine, &stage, &request, case.case);
        let blocked = !decision.action.is_allow();
        assert_eq!(
            blocked, case.blocked,
            "case {:?}: expected blocked={}, got blocked={} from the action {:?} with the \
             labels {:?}",
            case.case, case.blocked, blocked, decision.action, decision.labels
        );
        // The country label is carried whatever the statement's own verdict was, and it
        // names the country of the Region the web ACL enforces in.
        assert!(
            decision
                .labels
                .iter()
                .any(|label| label == "awswaf:clientip:geo:country:US"),
            "case {:?}: expected the request to carry the country label of the Region \
             {TEST_REGION}, got {:?}",
            case.case,
            decision.labels
        );
        // `SampledHTTPRequest$Labels` is "labels applied to the web request by matching
        // rules", so whichever dimension SETTLED the request reports the geographic labels
        // only where the geo rule's own criterion matched; where it did not, the labels are
        // carried by the request but no matching rule applied them.
        let settled_metric = if case.blocked {
            "act-on-the-label".to_string()
        } else {
            name.clone()
        };
        let reported = sampled_labels(&waf, &web_acl_arn, &settled_metric).await;
        assert_eq!(
            reported
                .iter()
                .any(|label| label == "awswaf:clientip:geo:country:US"),
            case.geo_matched,
            "case {:?}: expected the sample under {settled_metric:?} to report the country \
             label={}, got {reported:?}",
            case.case,
            case.geo_matched
        );
    }
}

/// A SAMPLE of a request reports the labels applied by rules whose statement MATCHED it,
/// and no others: `SampledHTTPRequest$Labels` is "labels applied to the web request by
/// matching rules"
/// (`smithy_query(query="doc",shape="SampledHTTPRequest",member="Labels")`), while the
/// request itself carries every label anything attached while inspecting it.
///
/// The rows span what the rule generalises over — where a label came from (an inspection
/// the statement performs, a rule's own `RuleLabels`) crossed with whether the rule that
/// attached it matched — so a label's being reported follows from the verdict of the rule
/// that applied it and not from the request carrying it.
#[tokio::test]
async fn a_sample_reports_only_the_labels_matching_rules_applied() {
    /// What one row's first rule inspects and labels with, and what the sample of the
    /// request must report once the second rule has settled it.
    struct Case {
        case: &'static str,
        /// The `Statement` of the first rule, which only COUNTS what it matches.
        inspect: Value,
        /// The `RuleLabels` that rule carries.
        rule_labels: &'static [&'static str],
        /// The `Statement` of the second rule, which BLOCKS what it matches.
        act: Value,
        /// The labels the sample under the settling dimension must report, each as the
        /// whole label or the suffix a namespace this test does not know qualifies.
        expected: &'static [&'static str],
    }

    let cases = [
        Case {
            case: "a geo statement that matched applied the geographic labels it attached",
            inspect: json!({ "GeoMatchStatement": { "CountryCodes": ["US"] } }),
            rule_labels: &[],
            act: json!({
                "LabelMatchStatement": {
                    "Scope": "NAMESPACE",
                    "Key": "awswaf:clientip:geo:country",
                }
            }),
            expected: &[
                "awswaf:clientip:geo:country:US",
                "awswaf:clientip:geo:region:US-OR",
            ],
            },
        Case {
            case: "a geo statement that did NOT match applied nothing, though the request \
                   carries its labels and the acting rule fires on them",
            inspect: json!({ "GeoMatchStatement": { "CountryCodes": ["AQ"] } }),
            rule_labels: &[],
            act: json!({
                "LabelMatchStatement": {
                    "Scope": "NAMESPACE",
                    "Key": "awswaf:clientip:geo:country",
                }
            }),
            expected: &[],
        },
        Case {
            case: "a matching rule's own RuleLabels are what it applied",
            inspect: byte_match(
                json!({ "UriPath": {} }),
                "orders",
                "CONTAINS",
                no_transformations(),
            ),
            rule_labels: &["probe:seen"],
            act: byte_match(
                json!({ "UriPath": {} }),
                "orders",
                "CONTAINS",
                no_transformations(),
            ),
            expected: &[":probe:seen"],
        },
        Case {
            case: "a rule that did not match applied none of its RuleLabels",
            inspect: byte_match(
                json!({ "UriPath": {} }),
                "statements",
                "CONTAINS",
                no_transformations(),
            ),
            rule_labels: &["probe:seen"],
            act: byte_match(
                json!({ "UriPath": {} }),
                "orders",
                "CONTAINS",
                no_transformations(),
            ),
            expected: &[],
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in cases.iter().enumerate() {
        let name = format!("sampled-labels-{row}");
        let mut inspect = acl_rule("inspect", 0, case.inspect.clone(), json!({ "Count": {} }));
        if !case.rule_labels.is_empty() {
            inspect["RuleLabels"] = json!(case
                .rule_labels
                .iter()
                .map(|label| json!({ "Name": label }))
                .collect::<Vec<Value>>());
        }
        let (web_acl_arn, stage) = in_front(
            &waf,
            &name,
            json!([
                inspect,
                acl_rule("act", 1, case.act.clone(), json!({ "Block": {} })),
            ]),
            json!({}),
        )
        .await;
        let request = request_from(IN_PROCESS_CLIENT_IP, "/prod/orders", "", &[]);
        let decision = decided(&engine, &stage, &request, case.case);
        assert!(
            !decision.action.is_allow(),
            "case {:?}: expected the acting rule to block the request, got {:?} with the \
             labels {:?}",
            case.case,
            decision.action,
            decision.labels
        );
        let reported = sampled_labels(&waf, &web_acl_arn, "act").await;
        assert_eq!(
            reported.len(),
            case.expected.len(),
            "case {:?}: expected the sample to report {} label(s), {:?}, got {reported:?}",
            case.case,
            case.expected.len(),
            case.expected
        );
        for expected in case.expected {
            assert!(
                reported.iter().any(|got| got.ends_with(expected)),
                "case {:?}: expected the sample to report {expected:?}, got {reported:?}",
                case.case
            );
        }
    }
}

/// The token inspection a Bot Control group runs at the TARGETED protection level labels a
/// request by what it made of the request's WAF token, and a rule keyed on that label
/// terminates the request with its own action.
#[tokio::test]
async fn targeted_bot_control_labels_a_request_by_its_waf_token() {
    /// What one row configures and sends.
    struct Case {
        case: &'static str,
        /// `AWSManagedRulesBotControlRuleSet$InspectionLevel`.
        inspection_level: &'static str,
        /// The label the acting rule is keyed on.
        key: &'static str,
        /// The cookies the request sends.
        cookie: Option<&'static str>,
        /// Whether the acting rule must terminate the request.
        acted: bool,
    }

    let cases = [
        Case {
            case: "a tokenless request under TARGETED carries the token-absent label",
            inspection_level: "TARGETED",
            key: "awswaf:managed:token:absent",
            cookie: None,
            acted: true,
        },
        Case {
            case: "a request presenting a token no WAF issued is not absent but rejected",
            inspection_level: "TARGETED",
            key: "awswaf:managed:token:absent",
            cookie: Some("aws-waf-token=presented"),
            acted: false,
        },
        Case {
            case: "that request carries the token-rejected label instead",
            inspection_level: "TARGETED",
            key: "awswaf:managed:token:rejected",
            cookie: Some("aws-waf-token=presented"),
            acted: true,
        },
        Case {
            case: "the COMMON protection level runs no token inspection, so nothing is \
                   labelled",
            inspection_level: "COMMON",
            key: "awswaf:managed:token:absent",
            cookie: None,
            acted: false,
        },
    ];

    /// The status the acting rule's custom response serves, so a row can tell it from
    /// every other refusal.
    const ACTED_STATUS: u16 = 409;

    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in cases.iter().enumerate() {
        let name = format!("bot-token-{row}");
        let (_, stage) = in_front(
            &waf,
            &name,
            json!([
                {
                    "Name": "bot-control",
                    "Priority": 0,
                    "Statement": {
                        "ManagedRuleGroupStatement": {
                            "VendorName": "AWS",
                            "Name": "AWSManagedRulesBotControlRuleSet",
                            "ManagedRuleGroupConfigs": [{
                                "AWSManagedRulesBotControlRuleSet": {
                                    "InspectionLevel": case.inspection_level,
                                },
                            }],
                        }
                    },
                    "OverrideAction": { "Count": {} },
                    "VisibilityConfig": visibility("botcontrol"),
                },
                acl_rule(
                    "require-a-token",
                    1,
                    json!({ "LabelMatchStatement": { "Scope": "LABEL", "Key": case.key } }),
                    json!({
                        "Block": {
                            "CustomResponse": { "ResponseCode": ACTED_STATUS },
                        }
                    }),
                ),
            ]),
            json!({}),
        )
        .await;
        let headers: Vec<(&str, &str)> = case
            .cookie
            .map(|cookie| vec![("Cookie", cookie)])
            .unwrap_or_default();
        let request = request_from(IN_PROCESS_CLIENT_IP, "/prod/orders", "", &headers);
        let decision = decided(&engine, &stage, &request, case.case);
        let served = decision
            .custom_response
            .as_ref()
            .map(|response| response.status);
        assert_eq!(
            served == Some(ACTED_STATUS),
            case.acted,
            "case {:?}: expected the label rule to act={}, got the action {:?} serving \
             {served:?} with the labels {:?}",
            case.case,
            case.acted,
            decision.action,
            decision.labels
        );
    }
}

/// An IP set reference judges the address the CONNECTION came from. An address a client
/// merely claims in a forwarded-for header is not that address — the statement reads the
/// header only where its own `IPSetForwardedIPConfig` names one, and then it reads the
/// address the host service in front of the resource forwards for a client that sent none.
#[tokio::test]
async fn an_ip_set_reference_judges_the_connection_the_request_arrived_on() {
    /// An address the referenced set lists, and one no row's set holds.
    const LISTED: &str = "198.51.100.7";
    const UNLISTED: &str = "203.0.113.9";

    /// What one row sends, and whether the referenced set must match it.
    struct Case {
        case: &'static str,
        /// Whether the rule carries an `IPSetForwardedIPConfig`.
        forwarded: bool,
        /// The address the host service accepted the connection from.
        connection_source: &'static str,
        /// The headers the client sent.
        headers: Vec<(&'static str, &'static str)>,
        blocked: bool,
    }

    let cases = [
        Case {
            case: "no forwarded configuration: the connection came from a listed address",
            forwarded: false,
            connection_source: LISTED,
            headers: Vec::new(),
            blocked: true,
        },
        Case {
            case: "no forwarded configuration: a listed address claimed only in the \
                   forwarded-for header is not the address the request came from",
            forwarded: false,
            connection_source: UNLISTED,
            headers: vec![("X-Forwarded-For", LISTED)],
            blocked: false,
        },
        Case {
            case: "no forwarded configuration: a chain of proxies claiming listed \
                   addresses changes nothing",
            forwarded: false,
            connection_source: UNLISTED,
            headers: vec![("X-Forwarded-For", "198.51.100.7, 198.51.100.7")],
            blocked: false,
        },
        Case {
            case: "a forwarded configuration reads the claimed address, which is what it \
                   is for",
            forwarded: true,
            connection_source: UNLISTED,
            headers: vec![("X-Forwarded-For", LISTED)],
            blocked: true,
        },
        Case {
            case: "a forwarded configuration reads the address the host service forwards \
                   when the client sent no such header, so the fallback does not decide",
            forwarded: true,
            connection_source: UNLISTED,
            headers: Vec::new(),
            blocked: false,
        },
        Case {
            case: "that forwarded address is the connection's own, so a listed connection \
                   is matched through the header too",
            forwarded: true,
            connection_source: LISTED,
            headers: Vec::new(),
            blocked: true,
        },
        Case {
            case: "a forwarded configuration whose position holds no address at all falls \
                   back",
            forwarded: true,
            connection_source: UNLISTED,
            headers: vec![("X-Forwarded-For", "not-an-address")],
            blocked: true,
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    let created = waf
        .ok(
            "CreateIPSet",
            json!({
                "Name": "judged",
                "Scope": SCOPE,
                "IPAddressVersion": "IPV4",
                "Addresses": [format!("{LISTED}/32")],
            }),
        )
        .await;
    let set_arn = created["Summary"]["ARN"]
        .as_str()
        .expect("CreateIPSet must answer Summary.ARN")
        .to_string();

    for (row, case) in cases.iter().enumerate() {
        let name = format!("judges-{row}");
        let mut reference = json!({ "ARN": &set_arn });
        if case.forwarded {
            reference["IPSetForwardedIPConfig"] = json!({
                "HeaderName": "X-Forwarded-For",
                "FallbackBehavior": "MATCH",
                "Position": "FIRST",
            });
        }
        let (_, stage) = in_front(
            &waf,
            &name,
            json!([acl_rule(
                "judge",
                0,
                json!({ "IPSetReferenceStatement": reference }),
                json!({ "Block": {} }),
            )]),
            json!({}),
        )
        .await;
        let request = request_from(
            case.connection_source,
            "/prod/orders",
            "",
            &case.headers,
        );
        let decision = decided(&engine, &stage, &request, case.case);
        let blocked = !decision.action.is_allow();
        assert_eq!(
            blocked, case.blocked,
            "case {:?}: expected blocked={}, got blocked={} from the action {:?} for a \
             request from {} carrying {:?}",
            case.case,
            case.blocked,
            blocked,
            decision.action,
            case.connection_source,
            case.headers
        );
    }
}

/// `PreParseTextTransformations` rewrite the RAW query string before WAF parses it into
/// arguments, so a rule matching one argument sees the arguments the rewritten string
/// yields — which is what the member exists for, since the evasion it defeats is written
/// into the raw string and gone once it has been parsed.
#[tokio::test]
async fn pre_parse_transformations_rewrite_the_query_before_it_is_parsed() {
    /// What one row sends, and what the rule inspecting an argument must make of it.
    struct Case {
        case: &'static str,
        /// `ByteMatchStatement$PreParseTextTransformations`.
        pre_parse: Value,
        /// The raw query string, without its leading `?`.
        query: &'static str,
        /// The argument the rule inspects, and the value it searches for.
        argument: &'static str,
        search: &'static str,
        blocked: bool,
    }

    let cases = [
        Case {
            case: "duplicate argument names are combined into one value, comma-joined",
            pre_parse: json!([{ "Priority": 0, "Type": "COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA" }]),
            query: "a=1&x=2&a=3",
            argument: "a",
            search: "1,3",
            blocked: true,
        },
        Case {
            case: "without that transformation the same query yields the values apart",
            pre_parse: json!([]),
            query: "a=1&x=2&a=3",
            argument: "a",
            search: "1,3",
            blocked: false,
        },
        Case {
            case: "the arguments the combining does not touch are still parsed",
            pre_parse: json!([{ "Priority": 0, "Type": "COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA" }]),
            query: "a=1&x=2&a=3",
            argument: "x",
            search: "2",
            blocked: true,
        },
        Case {
            case: "a semicolon becomes an argument separator before the parse",
            pre_parse: json!([{ "Priority": 0, "Type": "REPLACE_SEMICOLONS_WITH_AMPERSANDS" }]),
            query: "a=1;evil=payload",
            argument: "evil",
            search: "payload",
            blocked: true,
        },
        Case {
            case: "without it the semicolon stays inside the first argument's value",
            pre_parse: json!([]),
            query: "a=1;evil=payload",
            argument: "evil",
            search: "payload",
            blocked: false,
        },
        Case {
            case: "an encoded separator is decoded before the parse, so the argument it \
                   splits off exists",
            pre_parse: json!([{ "Priority": 0, "Type": "URL_DECODE" }]),
            query: "a=1%26evil=payload",
            argument: "evil",
            search: "payload",
            blocked: true,
        },
        Case {
            case: "without it the encoded separator stays inside the first argument's \
                   value",
            pre_parse: json!([]),
            query: "a=1%26evil=payload",
            argument: "evil",
            search: "payload",
            blocked: false,
        },
        Case {
            case: "the transformations run in ascending priority, lowest first",
            pre_parse: json!([
                { "Priority": 1, "Type": "COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA" },
                { "Priority": 0, "Type": "URL_DECODE" },
            ]),
            query: "a=1%26a=2",
            argument: "a",
            search: "1,2",
            blocked: true,
        },
        Case {
            case: "NONE rewrites nothing, so the query is parsed as it arrived",
            pre_parse: json!([{ "Priority": 0, "Type": "NONE" }]),
            query: "a=1&x=2&a=3",
            argument: "a",
            search: "3",
            blocked: true,
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in cases.iter().enumerate() {
        let name = format!("preparse-{row}");
        let mut statement = byte_match(
            json!({ "SingleQueryArgument": { "Name": case.argument } }),
            case.search,
            "EXACTLY",
            no_transformations(),
        );
        statement["ByteMatchStatement"]["PreParseTextTransformations"] = case.pre_parse.clone();
        let (_, stage) = in_front(
            &waf,
            &name,
            json!([acl_rule("argument", 0, statement, json!({ "Block": {} }))]),
            json!({}),
        )
        .await;
        let request = request_from(IN_PROCESS_CLIENT_IP, "/prod/q", case.query, &[]);
        let decision = decided(&engine, &stage, &request, case.case);
        let blocked = !decision.action.is_allow();
        assert_eq!(
            blocked, case.blocked,
            "case {:?}: expected blocked={} for the query {:?} inspecting the argument \
             {:?}, got blocked={} from the action {:?}",
            case.case, case.blocked, case.query, case.argument, blocked, decision.action
        );
    }
}

/// A `Captcha` or `Challenge` interception is answered out of WAF's own envelope, and the
/// JavaScript interstitial is served to a client whose `Accept` asks for HTML — the content
/// type is what decides whether a browser can run it at all.
#[tokio::test]
async fn an_interception_serves_the_interstitial_to_a_client_that_asked_for_html() {
    /// What one row's rule does and what the client said it accepts.
    struct Case {
        case: &'static str,
        /// The rule's `Action`.
        action: Value,
        /// The status WAF answers the interception under.
        status: u16,
        /// The `x-amzn-waf-action` value the answer carries.
        token: &'static str,
        /// The `Accept` header the client sent.
        accept: Option<&'static str>,
        /// Whether the answer must carry the HTML interstitial.
        html: bool,
    }

    let cases = [
        Case {
            case: "a CAPTCHA interception of a client accepting HTML",
            action: json!({ "Captcha": {} }),
            status: 405,
            token: "captcha",
            accept: Some("text/html"),
            html: true,
        },
        Case {
            case: "a CAPTCHA interception of a browser listing HTML among other ranges",
            action: json!({ "Captcha": {} }),
            status: 405,
            token: "captcha",
            accept: Some("text/html,application/xhtml+xml,application/xml;q=0.9"),
            html: true,
        },
        Case {
            case: "a challenge interception of a client accepting HTML",
            action: json!({ "Challenge": {} }),
            status: 202,
            token: "challenge",
            accept: Some("text/html"),
            html: true,
        },
        Case {
            case: "a client accepting any type at all can render the page",
            action: json!({ "Captcha": {} }),
            status: 405,
            token: "captcha",
            accept: Some("*/*"),
            html: true,
        },
        Case {
            case: "a client that asked for JSON is served no page",
            action: json!({ "Captcha": {} }),
            status: 405,
            token: "captcha",
            accept: Some("application/json"),
            html: false,
        },
        Case {
            case: "a client that said nothing about what it accepts is served no page",
            action: json!({ "Captcha": {} }),
            status: 405,
            token: "captcha",
            accept: None,
            html: false,
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    for (row, case) in cases.iter().enumerate() {
        let name = format!("interstitial-{row}");
        let (_, stage) = in_front(
            &waf,
            &name,
            json!([acl_rule(
                "intercept",
                0,
                byte_match(
                    json!({ "UriPath": {} }),
                    "/prod/orders",
                    "EXACTLY",
                    no_transformations(),
                ),
                case.action.clone(),
            )]),
            json!({}),
        )
        .await;
        let headers: Vec<(&str, &str)> = case
            .accept
            .map(|accept| vec![("Accept", accept)])
            .unwrap_or_default();
        let request = request_from(IN_PROCESS_CLIENT_IP, "/prod/orders", "", &headers);
        let decision = decided(&engine, &stage, &request, case.case);
        assert_eq!(
            decision
                .response_headers
                .iter()
                .find(|(header, _)| header == ACTION_HEADER)
                .map(|(_, value)| value.as_str()),
            Some(case.token),
            "case {:?}: expected the answer to name the action that intercepted the \
             request, got {:?}",
            case.case,
            decision.response_headers
        );
        let served = decision.custom_response.as_ref();
        if !case.html {
            assert!(
                served.is_none(),
                "case {:?}: expected no page for a client that cannot render one, so the \
                 protected resource's own service words the refusal, got {served:?}",
                case.case
            );
            continue;
        }
        let served = served.unwrap_or_else(|| {
            panic!(
                "case {:?}: WAF answers an interception of an HTML client with the \
                 interstitial",
                case.case
            )
        });
        assert_eq!(
            served.status, case.status,
            "case {:?}: expected the documented status {}, got {}",
            case.case, case.status, served.status
        );
        let media_type = served.content_type.clone().unwrap_or_default();
        let body = String::from_utf8_lossy(&served.body).into_owned();
        assert!(
            media_type.starts_with("text/html"),
            "case {:?}: expected the interstitial to be served as text/html, got \
             {media_type:?}",
            case.case
        );
        assert!(
            body.contains("<script") && body.contains(".js"),
            "case {:?}: expected the interstitial to load the client integration script, \
             got {body:?}",
            case.case
        );
    }
}

/// A custom response serves what WAF SUBSTITUTED for the placeholders its values carry —
/// a label's terminal value, the address the request came from, the id WAF gave it — and
/// never the template text.
#[tokio::test]
async fn a_custom_response_carries_what_waf_substituted_for_its_placeholders() {
    let (waf, engine) = Waf::sharing_engine();
    // The namespace the web ACL's own rules qualify their labels with, read from the web
    // ACL itself: a label placeholder names a label by its fully qualified namespace.
    let name = "interpolated";
    let stage = stage_arn(name);
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "CustomResponseBodies": {
                    "told": {
                        "ContentType": "TEXT_PLAIN",
                        "Content": "blocked; request ${awswaf:request_id:}",
                    },
                },
                "Rules": [
                    acl_rule(
                        "label-the-request",
                        0,
                        byte_match(
                            json!({ "UriPath": {} }),
                            "/prod/orders",
                            "EXACTLY",
                            no_transformations(),
                        ),
                        json!({ "Count": {} }),
                    ),
                    acl_rule(
                        "refuse-the-request",
                        1,
                        json!({ "LabelMatchStatement": { "Scope": "LABEL", "Key": "app:tier:gold" } }),
                        json!({
                            "Block": {
                                "CustomResponse": {
                                    "ResponseCode": 403,
                                    "CustomResponseBodyKey": "told",
                                    "ResponseHeaders": [
                                        { "Name": "x-plain", "Value": "constant" },
                                        { "Name": "x-tier", "Value": "${PLACEHOLDER_TIER}" },
                                        { "Name": "x-client", "Value": "${awswaf:clientip}" },
                                        { "Name": "x-request", "Value": "${awswaf:request_id:}" },
                                        { "Name": "x-unknown", "Value": "${awswaf:nothing:names:this:}" },
                                    ],
                                }
                            }
                        }),
                    ),
                ],
            }),
        )
        .await;
    let id = created["Summary"]["Id"]
        .as_str()
        .expect("CreateWebACL must answer Summary.Id")
        .to_string();
    let read = waf
        .ok("GetWebACL", json!({ "Name": name, "Scope": SCOPE, "Id": &id }))
        .await;
    let namespace = read["WebACL"]["LabelNamespace"]
        .as_str()
        .expect("GetWebACL must answer the web ACL's LabelNamespace")
        .to_string();
    let lock_token = read["LockToken"]
        .as_str()
        .expect("GetWebACL must answer a LockToken")
        .to_string();
    // The first rule applies the label the second one acts on, and the placeholder names
    // that label's own namespace, so the header carries its terminal value.
    let mut rules = read["WebACL"]["Rules"].clone();
    rules[0]["RuleLabels"] = json!([{ "Name": "app:tier:gold" }]);
    let placeholder = format!("${{{namespace}app:tier:}}");
    rules[1]["Action"]["Block"]["CustomResponse"]["ResponseHeaders"][1]["Value"] =
        json!(placeholder);
    waf.ok(
        "UpdateWebACL",
        json!({
            "Name": name,
            "Scope": SCOPE,
            "Id": &id,
            "LockToken": &lock_token,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(name),
            "CustomResponseBodies": read["WebACL"]["CustomResponseBodies"].clone(),
            "Rules": rules,
        }),
    )
    .await;
    waf.ok(
        "AssociateWebACL",
        json!({ "WebACLArn": created["Summary"]["ARN"].clone(), "ResourceArn": &stage }),
    )
    .await;

    let source = "198.51.100.23";
    let request = request_from(source, "/prod/orders", "", &[]);
    let decision = decided(&engine, &stage, &request, "an interpolated custom response");
    let served = decision
        .custom_response
        .as_ref()
        .expect("the blocking rule serves its own custom response");
    let header = |name: &str| {
        served
            .headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| panic!("the custom response carries the header {name}"))
    };
    assert_eq!(
        header("x-plain"),
        "constant",
        "case a value carrying no placeholder: expected it served as written, got {:?}",
        header("x-plain")
    );
    assert_eq!(
        header("x-tier"),
        "gold",
        "case a label-namespace placeholder: expected the terminal value of the label the \
         request carries, got {:?} for {placeholder:?} with the labels {:?}",
        header("x-tier"),
        decision.labels
    );
    assert_eq!(
        header("x-client"),
        source,
        "case the client-IP placeholder: expected the address the request came from, got \
         {:?}",
        header("x-client")
    );
    let request_id = header("x-request");
    // The id WAF gave the request: opaque, and rendered in the URL-safe base64 alphabet —
    // fifteen characters of it and the `=` that pads the last group
    // (`crate::state::new_request_id`).
    let url_safe = |character: char| character.is_ascii_alphanumeric() || "-_".contains(character);
    assert!(
        request_id.len() == 16
            && request_id.ends_with('=')
            && request_id[..15].chars().all(url_safe),
        "case the request-id placeholder: expected the id WAF gave the request, got \
         {request_id:?}"
    );
    assert_eq!(
        header("x-unknown"),
        "",
        "case a placeholder naming a namespace this request carries no label in: expected \
         the empty value, got {:?}",
        header("x-unknown")
    );
    let body = String::from_utf8_lossy(&served.body).into_owned();
    assert_eq!(
        body,
        format!("blocked; request {request_id}"),
        "case a custom response BODY carrying a placeholder: expected the same id the \
         header carries, got {body:?}"
    );
}

/// RULE: a terminating `Block` action that configures no custom response makes WAF serve NO
/// response of its own — the decision carries no body, no header and no status WAF sent — so
/// the protected resource's own service words the whole refusal and WAF contributes not one
/// byte to it; where the blocking action DOES configure one, the decision carries exactly the
/// status it names and the payload it references, byte for byte.
///
/// `BlockAction$CustomResponse` is the OPTIONAL member that "Defines a custom response for the
/// web request" and `CustomResponse$ResponseCode` is `@required`
/// (`smithy_query(query="shape",shape="BlockAction,CustomResponse")`): with that member absent
/// nothing in the configuration selects a status, a header or a payload, so there is no
/// response of WAF's for the decision to carry at all. `CustomResponseBody$Content` is "the
/// payload of the custom response", `@pattern ^[\s\S]*$`
/// (`smithy_query(query="shape",shape="CustomResponseBody")`) — any text at all, served as the
/// configuration holds it, so a payload whose own last byte is a line terminator keeps it and
/// one that has none gains none.
///
/// The rows span what the rule generalises over: WHICH part of the evaluation terminated the
/// request (a named rule, a named rule reached only after a non-terminating `Count` rule
/// matched the same request, and the web ACL's own `DefaultAction`), WHAT the rule inspected
/// to decide (the URI path, one header, the query string), and — for the configured half — the
/// payload's FORM (a compact JSON object, text that is not JSON, and text whose own last byte
/// IS a line feed) under two of the status codes `ResponseCode` admits. Every row whose web
/// ACL admits anything also drives a request it does not block, so each assertion is about
/// what the BLOCK carries rather than what every decision carries.
#[tokio::test]
async fn a_block_carries_only_the_response_its_own_configuration_holds() {
    /// The header a row inspecting one header matches on, and the value it matches.
    const TRIGGER_HEADER: &str = "x-waf-trigger";
    const TRIGGER_VALUE: &str = "deny";
    /// The query string a row inspecting the query string matches on.
    const TRIGGER_QUERY: &str = "deny=now";
    /// The path a row's rule matches on, and the one its web ACL lets through.
    const MATCHED_PATH: &str = "/prod/orders";
    const ADMITTED_PATH: &str = "/prod/catalogue";
    /// The key a configured row references its payload by
    /// (`CustomResponse$CustomResponseBodyKey`).
    const BODY_KEY: &str = "told";

    /// What WAF ITSELF serves for a block: the status the `CustomResponse` names, the payload
    /// `CustomResponseBodies` holds under the key it references, and the media type that
    /// payload's `ContentType` names.
    struct Served {
        status: u16,
        payload: &'static str,
        media_type: &'static str,
    }

    /// One row: the web ACL it stands up and the request it drives at the stage that ACL is
    /// in front of.
    struct Case {
        case: &'static str,
        /// The name the web ACL, its metric and its own protected stage are built under.
        acl: &'static str,
        /// Members written onto the web ACL document: a `DefaultAction` of its own, and the
        /// `CustomResponseBodies` a configured row references.
        extra: Value,
        /// The rules the web ACL carries, in evaluation order.
        rules: Value,
        /// The request the row drives: its path, query string and headers.
        path: &'static str,
        query: &'static str,
        headers: Vec<(&'static str, &'static str)>,
        /// A path this web ACL does NOT block, or `None` for one that blocks everything.
        admits: Option<&'static str>,
        /// What WAF serves for the block, or `None` where the action configures nothing.
        served: Option<Served>,
    }

    /// The `FieldToMatch` naming one header by name (`SingleHeader$Name`).
    fn single_header(name: &str) -> Value {
        json!({ "SingleHeader": { "Name": name } })
    }

    /// A blocking action configuring the payload [`BODY_KEY`] names, answered under `status`.
    fn block_with_custom_response(status: u16) -> Value {
        json!({
            "Block": {
                "CustomResponse": {
                    "ResponseCode": status,
                    "CustomResponseBodyKey": BODY_KEY,
                }
            }
        })
    }

    /// The `CustomResponseBodies` map defining [`BODY_KEY`] as `content` of `content_type`.
    fn bodies(content_type: &str, content: &str) -> Value {
        json!({
            "CustomResponseBodies": {
                BODY_KEY: { "ContentType": content_type, "Content": content },
            }
        })
    }

    /// A rule matching [`MATCHED_PATH`] exactly, under `action`.
    fn on_matched_path(name: &str, priority: i64, action: Value) -> Value {
        acl_rule(
            name,
            priority,
            byte_match(
                json!({ "UriPath": {} }),
                MATCHED_PATH,
                "EXACTLY",
                no_transformations(),
            ),
            action,
        )
    }

    let cases = [
        Case {
            case: "a named rule blocking on the URI path, configuring nothing",
            acl: "block-by-path",
            extra: json!({}),
            rules: json!([on_matched_path("deny-path", 0, json!({ "Block": {} }))]),
            path: MATCHED_PATH,
            query: "",
            headers: Vec::new(),
            admits: Some(ADMITTED_PATH),
            served: None,
        },
        Case {
            case: "a named rule blocking on one header, configuring nothing",
            acl: "block-by-header",
            extra: json!({}),
            rules: json!([acl_rule(
                "deny-header",
                0,
                byte_match(
                    single_header(TRIGGER_HEADER),
                    TRIGGER_VALUE,
                    "EXACTLY",
                    no_transformations(),
                ),
                json!({ "Block": {} }),
            )]),
            path: ADMITTED_PATH,
            query: "",
            headers: vec![(TRIGGER_HEADER, TRIGGER_VALUE)],
            admits: Some(ADMITTED_PATH),
            served: None,
        },
        Case {
            case: "a named rule blocking on the query string, configuring nothing",
            acl: "block-by-query",
            extra: json!({}),
            rules: json!([acl_rule(
                "deny-query",
                0,
                byte_match(
                    json!({ "QueryString": {} }),
                    TRIGGER_QUERY,
                    "EXACTLY",
                    no_transformations(),
                ),
                json!({ "Block": {} }),
            )]),
            path: ADMITTED_PATH,
            query: TRIGGER_QUERY,
            headers: Vec::new(),
            admits: Some(ADMITTED_PATH),
            served: None,
        },
        Case {
            case: "a named rule reached only after a Count rule matched the same request",
            acl: "block-after-count",
            extra: json!({}),
            rules: json!([
                on_matched_path("count-path", 0, json!({ "Count": {} })),
                on_matched_path("deny-counted-path", 1, json!({ "Block": {} })),
            ]),
            path: MATCHED_PATH,
            query: "",
            headers: Vec::new(),
            admits: Some(ADMITTED_PATH),
            served: None,
        },
        Case {
            case: "the web ACL's own DefaultAction, which carries no rule at all",
            acl: "block-by-default",
            extra: json!({ "DefaultAction": { "Block": {} } }),
            rules: json!([]),
            path: MATCHED_PATH,
            query: "",
            headers: Vec::new(),
            admits: None,
            served: None,
        },
        Case {
            case: "a blocking rule configuring a compact JSON payload",
            acl: "custom-json",
            extra: bodies("APPLICATION_JSON", r#"{"blocked":true}"#),
            rules: json!([on_matched_path(
                "deny-with-json",
                0,
                block_with_custom_response(403),
            )]),
            path: MATCHED_PATH,
            query: "",
            headers: Vec::new(),
            admits: Some(ADMITTED_PATH),
            served: Some(Served {
                status: 403,
                payload: r#"{"blocked":true}"#,
                media_type: "application/json",
            }),
        },
        Case {
            case: "a blocking rule configuring text that is not JSON, under another status",
            acl: "custom-text",
            extra: bodies("TEXT_PLAIN", "blocked by waf"),
            rules: json!([on_matched_path(
                "deny-with-text",
                0,
                block_with_custom_response(429),
            )]),
            path: MATCHED_PATH,
            query: "",
            headers: Vec::new(),
            admits: Some(ADMITTED_PATH),
            served: Some(Served {
                status: 429,
                payload: "blocked by waf",
                media_type: "text/plain",
            }),
        },
        Case {
            case: "a blocking rule whose configured payload ends in a line feed",
            acl: "custom-line-feed",
            extra: bodies("TEXT_PLAIN", "blocked by waf\n"),
            rules: json!([on_matched_path(
                "deny-with-line-feed",
                0,
                block_with_custom_response(403),
            )]),
            path: MATCHED_PATH,
            query: "",
            headers: Vec::new(),
            admits: Some(ADMITTED_PATH),
            served: Some(Served {
                status: 403,
                payload: "blocked by waf\n",
                media_type: "text/plain",
            }),
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    for case in &cases {
        let (_, stage) = in_front(&waf, case.acl, case.rules.clone(), case.extra.clone()).await;
        let request = request_from(IN_PROCESS_CLIENT_IP, case.path, case.query, &case.headers);
        let decision = decided(&engine, &stage, &request, case.case);
        assert_eq!(
            decision.action,
            EdgeAction::Block,
            "case {:?}: expected the request to be blocked, got {:?}",
            case.case,
            decision.action
        );
        match &case.served {
            None => {
                let served = decision.custom_response.as_ref();
                assert!(
                    served.is_none(),
                    "case {:?}: expected no response of WAF's own for a block that \
                     configures none, got {served:?}",
                    case.case
                );
                // WAF sent nothing, so it reports no status of its own for the answer and
                // stamps no header on it: both belong to the protected resource's refusal.
                let status = decision.action.served_status();
                assert_eq!(
                    status, None,
                    "case {:?}: expected WAF to report no status it served, got {status:?}",
                    case.case
                );
                assert!(
                    decision.response_headers.is_empty(),
                    "case {:?}: expected WAF to stamp no header on the refusal, got {:?}",
                    case.case,
                    decision.response_headers
                );
            }
            Some(expected) => {
                let served = decision.custom_response.as_ref().unwrap_or_else(|| {
                    panic!(
                        "case {:?}: a block configuring a custom response serves it",
                        case.case
                    )
                });
                assert_eq!(
                    served.status, expected.status,
                    "case {:?}: expected the configured status {}, got {}",
                    case.case, expected.status, served.status
                );
                assert_eq!(
                    served.content_type.as_deref(),
                    Some(expected.media_type),
                    "case {:?}: expected the media type {:?}, got {:?}",
                    case.case,
                    expected.media_type,
                    served.content_type
                );
                // The payload the configuration holds, byte for byte: neither a terminator
                // appended to it nor one of its own taken off.
                let payload = String::from_utf8_lossy(&served.body).into_owned();
                assert_eq!(
                    payload, expected.payload,
                    "case {:?}: expected the configured payload {:?}, got {payload:?}",
                    case.case, expected.payload
                );
            }
        }
        let Some(admitted) = case.admits else {
            continue;
        };
        // The same web ACL, a request it does not block: so what the row asserted above is
        // the BLOCK's doing rather than something every decision of this ACL carries.
        let request = request_from(IN_PROCESS_CLIENT_IP, admitted, "", &[]);
        let decision = decided(&engine, &stage, &request, case.case);
        assert_eq!(
            decision.action,
            EdgeAction::Allow,
            "case {:?}: expected {admitted} to reach the origin, got {:?}",
            case.case,
            decision.action
        );
        assert!(
            decision.custom_response.is_none(),
            "case {:?}: expected no response of WAF's own for a request it allows, got {:?}",
            case.case,
            decision.custom_response
        );
    }
}
