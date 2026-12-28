// SPDX-License-Identifier: CC0-1.0

//! The labels a MANAGED rule group's own rules put on the requests they match, and what a
//! later rule of the web ACL does with them.
//!
//! The rule asserted here: a rule of a managed rule group that matches a request attaches,
//! before the rules after it run, every label its vendor publishes for that rule — the
//! label the group's own detection states for it and, for a group whose vendor publishes
//! one label per rule, the label named after the rule itself, which is what
//! `DescribeManagedRuleGroupResponse$AvailableLabels` reports as "the labels that one or
//! more rules in this rule group add to matching web requests"
//! (`smithy_query(query="operation",operation="DescribeManagedRuleGroup")`). The Bot
//! Control group's token rules are rules of that kind whose criterion is the verdict WAF's
//! own token inspection recorded for the request, and they run at the protection level
//! their names belong to: "the targeted level includes all common level rules and adds
//! rules with more advanced inspection"
//! (`smithy_query(query="shape",shape="AWSManagedRulesBotControlRuleSet")`), so the common
//! level runs the group's other rules alone.
//!
//! The rows span what the rule generalises over: the protection level the group runs at,
//! which rule of the group the request matches (a token rule, a bot-category rule, a
//! bot-signal rule, and a targeted rule whose criterion nothing here meets), the key the
//! acting rule is written on, and whether the client presents a WAF token at all.
//!
//! The web ACLs are built over the wire through WAFv2's own control plane and the requests
//! are driven through the data plane's own entry point, as
//! [`crate::intelligent_threat_rule_groups`] does it.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{
    self, EdgeDecision, InspectedRequest, IN_PROCESS_CLIENT_IP,
};

use crate::web_acl_lifecycle::{visibility, Waf, TEST_REGION};

/// The `Scope` every web ACL here lives in: an API Gateway stage is a REGIONAL protected
/// resource.
const SCOPE: &str = "REGIONAL";

/// The vendor that publishes the Bot Control group.
const VENDOR: &str = "AWS";

/// The managed rule group these rows run.
const GROUP: &str = "AWSManagedRulesBotControlRuleSet";

/// The namespace every label the Bot Control group's rules add carries
/// (`DescribeManagedRuleGroupResponse$LabelNamespace`: "awswaf:managed:<vendor>:<rule group
/// name>:", with the slug the vendor publishes the group under).
const BOT_NAMESPACE: &str = "awswaf:managed:aws:bot-control:";

/// The path within the stage every row addresses (`/{stage}/{resource-path}`).
const PATH: &str = "/prod/orders";

/// The `User-Agent` of an ordinary desktop browser, which the group's detection recognises
/// as no bot at all.
const BROWSER: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
                       AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.1 Safari/605.1.15";

/// The `User-Agent` of a command-line HTTP client, which the detection recognises as the
/// HTTP-library bot category.
const HTTP_LIBRARY: &str = "curl/8.7.1";

/// The `User-Agent` of a DRIVEN browser, which the detection recognises by its signal.
const AUTOMATED_BROWSER: &str =
    "Mozilla/5.0 (X11; Linux x86_64) HeadlessChrome/120.0.0.0 Safari/537.36";

/// The status the acting rule's custom response serves, so a row can tell its refusal from
/// every other one.
const ACTED_STATUS: u16 = 409;

/// The key of the custom response body the acting rule serves.
const BODY_KEY: &str = "tokenless";

/// The content of that body, which a row that is refused must be served verbatim.
const BODY_CONTENT: &str = "this client presented no WAF token";

/// The metric dimension the acting rule reports under, which is where a sample of a
/// request it refused is held.
const ACTING_METRIC: &str = "actonthelabel";

/// A stub protected resource: an API Gateway REST API stage, one per web ACL, so no two of
/// them decide one request.
fn stage_arn(row: &str) -> String {
    format!("arn:aws:apigateway:{TEST_REGION}::/restapis/{row}/stages/prod")
}

/// The web ACL rules one row runs: the Bot Control group at `inspection_level`, counted so
/// that the group labels the request without ending the evaluation, and a rule keyed on
/// `key` that refuses what carries it with the web ACL's own custom response.
fn rules(inspection_level: &str, key: &str) -> Value {
    json!([
        {
            "Name": "bot-control",
            "Priority": 0,
            "Statement": {
                "ManagedRuleGroupStatement": {
                    "VendorName": VENDOR,
                    "Name": GROUP,
                    "ManagedRuleGroupConfigs": [{
                        "AWSManagedRulesBotControlRuleSet": {
                            "InspectionLevel": inspection_level,
                            "EnableMachineLearning": false,
                        },
                    }],
                }
            },
            "OverrideAction": { "Count": {} },
            "VisibilityConfig": visibility("botcontrol"),
        },
        {
            "Name": "act-on-the-label",
            "Priority": 1,
            "Statement": { "LabelMatchStatement": { "Scope": "LABEL", "Key": key } },
            "Action": {
                "Block": {
                    "CustomResponse": {
                        "ResponseCode": ACTED_STATUS,
                        "CustomResponseBodyKey": BODY_KEY,
                    }
                }
            },
            "VisibilityConfig": visibility(ACTING_METRIC),
        },
    ])
}

/// Create the web ACL `name` with `rules`, put it in front of its own stage, and answer
/// `(web ACL ARN, stage ARN)`.
async fn in_front(waf: &Waf, name: &str, rules: Value) -> (String, String) {
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "CustomResponseBodies": {
                    BODY_KEY: { "ContentType": "TEXT_PLAIN", "Content": BODY_CONTENT },
                },
                "Rules": rules,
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

/// One request as the edge inspects it: a `GET` of [`PATH`] carrying `headers`.
fn request(headers: &[(&str, &str)]) -> InspectedRequest {
    InspectedRequest::of_parts(
        "GET",
        PATH,
        "",
        headers
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
        Vec::new(),
        IN_PROCESS_CLIENT_IP,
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

/// What one row runs and sends, and what the acting rule must do about it.
struct Case {
    case: &'static str,
    /// `AWSManagedRulesBotControlRuleSet$InspectionLevel`.
    inspection_level: &'static str,
    /// The `User-Agent` the client sends.
    user_agent: &'static str,
    /// The `Cookie` header it sends, where it sends one at all — a WAF token travels in a
    /// cookie of WAF's own.
    cookie: Option<&'static str>,
    /// The label the acting rule is keyed on, relative to the group's namespace.
    key: &'static str,
    /// Whether the acting rule must refuse the request, which is so exactly when the
    /// request carries that label.
    acted: bool,
}

/// A request a rule of the Bot Control group matches carries the label named after that
/// rule, so a `LabelMatchStatement` of the web ACL keyed on it refuses the request with the
/// web ACL's own custom response — and the group's token rules act on the verdict WAF's
/// token inspection recorded, at the protection level those rules belong to.
#[tokio::test]
async fn a_matching_group_rule_labels_the_request_with_the_label_named_after_it() {
    let cases = [
        Case {
            case: "a tokenless browser request matches the targeted token-absent rule",
            inspection_level: "TARGETED",
            user_agent: BROWSER,
            cookie: None,
            key: "TGT_TokenAbsent",
            acted: true,
        },
        Case {
            case: "a request presenting a token is not the absent verdict, so that rule \
                   does not match it",
            inspection_level: "TARGETED",
            user_agent: BROWSER,
            cookie: Some("aws-waf-token=presented"),
            key: "TGT_TokenAbsent",
            acted: false,
        },
        Case {
            case: "the common protection level runs none of the targeted rules",
            inspection_level: "COMMON",
            user_agent: BROWSER,
            cookie: None,
            key: "TGT_TokenAbsent",
            acted: false,
        },
        Case {
            case: "a targeted rule whose criterion the request does not meet labels nothing",
            inspection_level: "TARGETED",
            user_agent: BROWSER,
            cookie: None,
            key: "TGT_TokenReuseIp",
            acted: false,
        },
        Case {
            case: "a bot-category rule labels the client it recognised at the common level",
            inspection_level: "COMMON",
            user_agent: HTTP_LIBRARY,
            cookie: None,
            key: "CategoryHttpLibrary",
            acted: true,
        },
        Case {
            case: "the targeted level runs the common rules too, so it labels the same \
                   client",
            inspection_level: "TARGETED",
            user_agent: HTTP_LIBRARY,
            cookie: None,
            key: "CategoryHttpLibrary",
            acted: true,
        },
        Case {
            case: "a browser is no such category, so that rule labels nothing",
            inspection_level: "COMMON",
            user_agent: BROWSER,
            cookie: None,
            key: "CategoryHttpLibrary",
            acted: false,
        },
        Case {
            case: "a bot-signal rule labels a driven browser",
            inspection_level: "COMMON",
            user_agent: AUTOMATED_BROWSER,
            cookie: None,
            key: "SignalAutomatedBrowser",
            acted: true,
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    // Discovery: every key a row is written on is one the describe publishes for the group,
    // which is where a client reads it (`AvailableLabels`).
    let described = waf
        .ok(
            "DescribeManagedRuleGroup",
            json!({ "Scope": SCOPE, "VendorName": VENDOR, "Name": GROUP }),
        )
        .await;
    let published: Vec<String> = described["AvailableLabels"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|label| label["Name"].as_str().map(str::to_string))
        .collect();

    for (row, case) in cases.iter().enumerate() {
        let key = format!("{BOT_NAMESPACE}{}", case.key);
        assert!(
            published.contains(&key),
            "case {:?}: expected the key {key:?} among the labels the describe publishes \
             for the group, got {published:?}",
            case.case
        );
        let name = format!("bot-label-{row}");
        let (_, stage) = in_front(&waf, &name, rules(case.inspection_level, &key)).await;
        let mut headers: Vec<(&str, &str)> = vec![("User-Agent", case.user_agent)];
        if let Some(cookie) = case.cookie {
            headers.push(("Cookie", cookie));
        }
        let decision = decided(&engine, &stage, &request(&headers), case.case);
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
        assert_eq!(
            decision.labels.contains(&key),
            case.acted,
            "case {:?}: expected the request to carry {key:?}={}, got the labels {:?}",
            case.case,
            case.acted,
            decision.labels
        );
        if case.acted {
            let body = decision
                .custom_response
                .as_ref()
                .map(|response| String::from_utf8_lossy(&response.body).to_string());
            assert_eq!(
                body.as_deref(),
                Some(BODY_CONTENT),
                "case {:?}: expected the refusal to serve the web ACL's own body {:?}, got \
                 {body:?}",
                case.case,
                BODY_CONTENT
            );
        }
    }
}

/// The sample WAF keeps of the refused request names the acting rule's own dimension, the
/// action it applied and the status it served, which is what a client reads back about a
/// request a label rule refused.
#[tokio::test]
async fn the_refused_request_is_sampled_under_the_acting_rule() {
    let (waf, engine) = Waf::sharing_engine();
    let key = format!("{BOT_NAMESPACE}TGT_TokenAbsent");
    let (web_acl_arn, stage) = in_front(&waf, "bot-label-sampled", rules("TARGETED", &key)).await;
    let decision = decided(
        &engine,
        &stage,
        &request(&[("User-Agent", BROWSER)]),
        "a tokenless browser request",
    );
    assert_eq!(
        decision
            .custom_response
            .as_ref()
            .map(|response| response.status),
        Some(ACTED_STATUS),
        "case a tokenless browser request: expected the label rule to refuse it with \
         {ACTED_STATUS}, got the action {:?}",
        decision.action
    );
    let now = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
    let answered = waf
        .ok(
            "GetSampledRequests",
            json!({
                "WebAclArn": &web_acl_arn,
                "RuleMetricName": ACTING_METRIC,
                "Scope": SCOPE,
                "MaxItems": 500,
                "TimeWindow": { "StartTime": now - 300, "EndTime": now + 300 },
            }),
        )
        .await;
    let sampled = answered["SampledRequests"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let sample = sampled.first().unwrap_or_else(|| {
        panic!("the acting rule's dimension must hold a sample of the request, got {answered}")
    });
    assert_eq!(
        sample["Action"].as_str(),
        Some("BLOCK"),
        "case the sample of the refused request: expected the action BLOCK, got {sample}"
    );
    assert_eq!(
        sample["ResponseCodeSent"].as_i64(),
        Some(i64::from(ACTED_STATUS)),
        "case the sample of the refused request: expected the status {ACTED_STATUS} it was \
         served, got {sample}"
    );
}
