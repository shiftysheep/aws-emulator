// SPDX-License-Identifier: CC0-1.0

//! What the INTELLIGENT-THREAT managed rule groups make of one web request.
//!
//! Two rules, each asserted over a table that spans its class rather than one request:
//!
//! * the Bot Control group DETECTS the bot a request's client identifies itself as and
//!   labels the request with the category and the signals it recognised, under the group's
//!   own published namespace; its `Signal…` rules then block a client that is no browser,
//!   its `Category…` rules count the self-identifying bots it knows, and a rule of the web
//!   ACL keyed on one of those labels acts on the request after the group ran;
//! * the account-takeover group inspects the login endpoint its own configuration points it
//!   at — a `POST` to the configured `LoginPath` — and blocks one whose payload carries no
//!   value in a configured credential field, while a request to any other path, of any
//!   other method, or carrying both credentials is served.
//!
//! The web ACLs are built over the wire through WAFv2's own control plane and the requests
//! are driven through the data plane's own entry point, exactly as
//! [`crate::data_plane_request_inspection`] does it, because a managed rule group runs
//! where every other rule does.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{
    self, EdgeAction, EdgeDecision, InspectedRequest, IN_PROCESS_CLIENT_IP,
};

use crate::web_acl_lifecycle::{visibility, Waf, TEST_REGION};

/// The `Scope` every web ACL here lives in: an API Gateway stage is a REGIONAL protected
/// resource, which is the resource kind the recorded configurations protect.
const SCOPE: &str = "REGIONAL";

/// The stage prefix every path below is addressed under, which is what an API Gateway stage
/// forwards as the path WAF inspects (`/{stage}/{resource-path}`).
const STAGE_PREFIX: &str = "/prod";

/// The namespace every label the Bot Control group adds carries
/// (`DescribeManagedRuleGroupResponse$LabelNamespace`: "awswaf:managed:<vendor>:<rule group
/// name>:", with the slug that group publishes).
const BOT_NAMESPACE: &str = "awswaf:managed:aws:bot-control:";

/// A stub protected resource: an API Gateway REST API stage, one per web ACL, so no two of
/// them decide one request.
fn stage_arn(row: &str) -> String {
    format!("arn:aws:apigateway:{TEST_REGION}::/restapis/{row}/stages/prod")
}

/// Create the web ACL `name` with `rules`, put it in front of its own stage, and answer the
/// stage's ARN.
async fn in_front(waf: &Waf, name: &str, rules: Value) -> String {
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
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
    stage
}

/// One request as the edge inspects it: the method, the path within the stage, the headers
/// the client sent and the payload it posted.
fn request(method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> InspectedRequest {
    InspectedRequest::of_parts(
        method,
        path,
        "",
        headers
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect(),
        body.as_bytes().to_vec(),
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

/// A rule running the Bot Control managed rule group at `inspection_level`, with
/// `override_action` as the web ACL's word on the group's own actions.
fn bot_control_rule(inspection_level: &str, override_action: Value) -> Value {
    json!({
        "Name": "bot-control",
        "Priority": 0,
        "Statement": {
            "ManagedRuleGroupStatement": {
                "VendorName": "AWS",
                "Name": "AWSManagedRulesBotControlRuleSet",
                "ManagedRuleGroupConfigs": [{
                    "AWSManagedRulesBotControlRuleSet": {
                        "InspectionLevel": inspection_level,
                    },
                }],
            }
        },
        "OverrideAction": override_action,
        "VisibilityConfig": visibility("botcontrol"),
    })
}

/// A rule running the account-takeover group over the login endpoint `login_path`, whose
/// payload is written as `payload_type` and carries its credentials in `username` and
/// `password`.
fn atp_rule(login_path: &str, payload_type: &str, username: &str, password: &str) -> Value {
    json!({
        "Name": "account-takeover",
        "Priority": 0,
        "Statement": {
            "ManagedRuleGroupStatement": {
                "VendorName": "AWS",
                "Name": "AWSManagedRulesATPRuleSet",
                "ManagedRuleGroupConfigs": [{
                    "AWSManagedRulesATPRuleSet": {
                        "LoginPath": login_path,
                        "RequestInspection": {
                            "PayloadType": payload_type,
                            "UsernameField": { "Identifier": username },
                            "PasswordField": { "Identifier": password },
                        },
                    },
                }],
            }
        },
        "OverrideAction": { "None": {} },
        "VisibilityConfig": visibility("atp"),
    })
}

/// The Bot Control group recognises the bot a client identifies itself as: it labels the
/// request with that category and with the signals it read off the user agent, blocks a
/// client that is no browser, and leaves a browser alone.
///
/// A request one of the group's rules matches also carries the label named after that rule,
/// which is one of the labels this group's vendor publishes for it
/// (`DescribeManagedRuleGroupResponse$AvailableLabels`, "the labels that one or more rules
/// in this rule group add to matching web requests", pinned over the wire in
/// [`crate::managed_group_published_labels`]).
///
/// The rows span the classes of client the group's published rules act on — an HTTP
/// library, a command-line HTTP client, a scraping framework, a self-identifying search
/// engine, a driven browser, an ordinary browser and a client that sends no user agent at
/// all — rather than the one agent the report named.
#[tokio::test]
async fn bot_control_labels_and_blocks_by_the_client_a_request_names() {
    /// What one row sends, and what the group must make of it.
    struct Case {
        case: &'static str,
        /// The `User-Agent` the client sends, or none at all.
        user_agent: Option<&'static str>,
        /// The labels the request must carry, each unqualified: the ones the group's
        /// detection added for the client it recognised, and the one named after each rule
        /// of the group that matched.
        labels: &'static [&'static str],
        /// Whether a rule of the group must block the request.
        blocked: bool,
        /// The rule of the group a blocked request is attributed to
        /// (`SampledHTTPRequest$RuleNameWithinRuleGroup`, "`<vendor name>#<managed rule
        /// group name>#<rule name>`"), and `None` for a request no rule of it blocked.
        blocked_by: Option<&'static str>,
    }

    let cases = [
        Case {
            case: "an HTTP library is a bot category the group blocks, and is no browser",
            user_agent: Some("python-requests/2.32.3"),
            labels: &[
                "bot:category:http_library",
                "signal:non_browser_user_agent",
                "CategoryHttpLibrary",
            ],
            blocked: true,
            blocked_by: Some("AWS#AWSManagedRulesBotControlRuleSet#CategoryHttpLibrary"),
        },
        Case {
            case: "a command line HTTP client is the same category and is blocked with it",
            user_agent: Some("curl/8.7.1"),
            labels: &[
                "bot:category:http_library",
                "signal:non_browser_user_agent",
                "CategoryHttpLibrary",
            ],
            blocked: true,
            blocked_by: Some("AWS#AWSManagedRulesBotControlRuleSet#CategoryHttpLibrary"),
        },
        Case {
            case: "a scraping framework is blocked by its own category rule",
            user_agent: Some("Scrapy/2.11.0 (+https://scrapy.org)"),
            labels: &[
                "bot:category:scraping_framework",
                "signal:non_browser_user_agent",
                "CategoryScrapingFramework",
            ],
            blocked: true,
            blocked_by: Some("AWS#AWSManagedRulesBotControlRuleSet#CategoryScrapingFramework"),
        },
        Case {
            case: "a self-identifying search engine is counted, not blocked",
            user_agent: Some(
                "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
            ),
            labels: &["bot:category:search_engine", "CategorySearchEngine"],
            blocked: false,
            blocked_by: None,
        },
        Case {
            case: "a driven browser carries the automated-browser signal, which blocks it",
            user_agent: Some(
                "Mozilla/5.0 (X11; Linux x86_64) HeadlessChrome/120.0.0.0 Safari/537.36",
            ),
            labels: &["signal:automated_browser", "SignalAutomatedBrowser"],
            blocked: true,
            blocked_by: Some("AWS#AWSManagedRulesBotControlRuleSet#SignalAutomatedBrowser"),
        },
        Case {
            case: "an ordinary browser is no bot at all",
            user_agent: Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Safari/605.1.15"),
            labels: &[],
            blocked: false,
            blocked_by: None,
        },
        Case {
            case: "a request that sends no user agent identifies itself as nothing",
            user_agent: None,
            labels: &[],
            blocked: false,
            blocked_by: None,
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    let stage = in_front(
        &waf,
        "bot-control-detection",
        json!([bot_control_rule("COMMON", json!({ "None": {} }))]),
    )
    .await;
    for case in &cases {
        let headers: Vec<(&str, &str)> = case
            .user_agent
            .map(|agent| vec![("User-Agent", agent)])
            .unwrap_or_default();
        let path = format!("{STAGE_PREFIX}/orders");
        let decision = decided(&engine, &stage, &request("GET", &path, &headers, ""), case.case);
        let expected: Vec<String> = case
            .labels
            .iter()
            .map(|label| format!("{BOT_NAMESPACE}{label}"))
            .collect();
        for label in &expected {
            assert!(
                decision.labels.contains(label),
                "case {:?}: expected the request to carry {label:?}, got {:?}",
                case.case,
                decision.labels
            );
        }
        assert_eq!(
            decision.labels.len(),
            expected.len(),
            "case {:?}: expected exactly the labels {expected:?}, got {:?}",
            case.case,
            decision.labels
        );
        assert_eq!(
            decision.action == EdgeAction::Block,
            case.blocked,
            "case {:?}: expected blocked={}, got the action {:?}",
            case.case,
            case.blocked,
            decision.action
        );
        assert_eq!(
            decision.rule_name_within_rule_group.as_deref(),
            case.blocked_by,
            "case {:?}: expected the decision to be attributed to {:?}, got {:?}",
            case.case,
            case.blocked_by,
            decision.rule_name_within_rule_group
        );
    }
}

/// A label the group's detection added is carried for the rest of the evaluation, so a rule
/// of the WEB ACL keyed on it serves its own custom status — which is how a published bot
/// label drives an answer of the caller's choosing.
#[tokio::test]
async fn a_bot_label_drives_a_later_rule_of_the_web_acl() {
    /// The status the acting rule's custom response serves, so a row can tell it from every
    /// other refusal.
    const SIGNALLED_STATUS: u16 = 418;

    let (waf, engine) = Waf::sharing_engine();
    let stage = in_front(
        &waf,
        "bot-control-label-rule",
        json!([
            // Counted, so the group labels the request without ending the evaluation and
            // the rule below gets to act on what it found.
            bot_control_rule("COMMON", json!({ "Count": {} })),
            {
                "Name": "act-on-the-signal",
                "Priority": 1,
                "Statement": {
                    "LabelMatchStatement": {
                        "Scope": "LABEL",
                        "Key": format!("{BOT_NAMESPACE}signal:non_browser_user_agent"),
                    }
                },
                "Action": { "Block": { "CustomResponse": { "ResponseCode": SIGNALLED_STATUS } } },
                "VisibilityConfig": visibility("signalled"),
            },
        ]),
    )
    .await;

    let cases: &[(&str, &str, bool)] = &[
        (
            "a bare HTTP library carries the signal the later rule is keyed on",
            "python-requests/2.32.3",
            true,
        ),
        (
            "a browser carries no such signal, so the rule does not act",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/120.0.0.0 Safari/537.36",
            false,
        ),
    ];
    for (case, user_agent, acted) in cases {
        let path = format!("{STAGE_PREFIX}/orders");
        let decision = decided(
            &engine,
            &stage,
            &request("GET", &path, &[("User-Agent", user_agent)], ""),
            case,
        );
        let served = decision
            .custom_response
            .as_ref()
            .map(|response| response.status);
        assert_eq!(
            served == Some(SIGNALLED_STATUS),
            *acted,
            "case {case:?}: expected the label rule to act={acted}, got the action {:?} \
             serving {served:?} with the labels {:?}",
            decision.action,
            decision.labels
        );
    }
}

/// The samples `GetSampledRequests` holds for the `metric` dimension of `web_acl_arn`.
async fn samples(waf: &Waf, web_acl_arn: &str, metric: &str) -> Vec<Value> {
    let now = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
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
}

/// A sample of a request a MANAGED group's rule decided names that rule within the group,
/// and reports none of the labels the group contributed — while a sample of a request a
/// rule of the WEB ACL itself labelled reports that rule's own label.
///
/// The two rows are the contrast the rule rests on: a label's being reported on a sample
/// follows from WHO applied it, not from the request.
#[tokio::test]
async fn a_sample_reports_the_rule_within_the_group_and_not_the_group_s_labels() {
    let (waf, engine) = Waf::sharing_engine();

    // A web ACL that runs the group, and a request its detection recognises.
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": "bot-control-sample",
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility("bot-control-sample"),
                "Rules": [bot_control_rule("COMMON", json!({ "None": {} }))],
            }),
        )
        .await;
    let group_acl = created["Summary"]["ARN"]
        .as_str()
        .expect("Summary.ARN")
        .to_string();
    let group_stage = stage_arn("bot-control-sample");
    waf.ok(
        "AssociateWebACL",
        json!({ "WebACLArn": &group_acl, "ResourceArn": &group_stage }),
    )
    .await;
    let path = format!("{STAGE_PREFIX}/orders");
    decided(
        &engine,
        &group_stage,
        &request(
            "GET",
            &path,
            &[("User-Agent", "python-requests/2.32.3")],
            "",
        ),
        "a sampled bot",
    );
    let sampled = samples(&waf, &group_acl, "botcontrol").await;
    let sample = sampled
        .first()
        .unwrap_or_else(|| panic!("the group's dimension must hold a sample, got {sampled:?}"));
    assert_eq!(
        sample["RuleNameWithinRuleGroup"].as_str(),
        Some("AWS#AWSManagedRulesBotControlRuleSet#CategoryHttpLibrary"),
        "the sample must name the rule within the group that decided, got {sample}"
    );
    assert!(
        sample["Labels"].is_null(),
        "the sample must report none of the group's own labels, got {sample}"
    );

    // A web ACL whose OWN rule labels the request: that label is the web ACL's, so the
    // sample of the request reports it.
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": "own-label-sample",
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility("own-label-sample"),
                "Rules": [{
                    "Name": "label-the-request",
                    "Priority": 0,
                    "Statement": {
                        "ByteMatchStatement": {
                            "SearchString": "b3JkZXJz",
                            "FieldToMatch": { "UriPath": {} },
                            "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                            "PositionalConstraint": "CONTAINS",
                        }
                    },
                    "Action": { "Count": {} },
                    "RuleLabels": [{ "Name": "app:tier:gold" }],
                    "VisibilityConfig": visibility("ownlabel"),
                }],
            }),
        )
        .await;
    let own_acl = created["Summary"]["ARN"]
        .as_str()
        .expect("Summary.ARN")
        .to_string();
    let own_stage = stage_arn("own-label-sample");
    waf.ok(
        "AssociateWebACL",
        json!({ "WebACLArn": &own_acl, "ResourceArn": &own_stage }),
    )
    .await;
    decided(
        &engine,
        &own_stage,
        &request("GET", &path, &[], ""),
        "a labelled request",
    );
    let sampled = samples(&waf, &own_acl, "ownlabel").await;
    let reported: Vec<String> = sampled
        .iter()
        .flat_map(|sample| sample["Labels"].as_array().cloned().unwrap_or_default())
        .filter_map(|label| label["Name"].as_str().map(str::to_string))
        .collect();
    assert!(
        reported
            .iter()
            .any(|label| label.ends_with(":app:tier:gold")),
        "the sample must report the label the web ACL's own rule applied, got {reported:?}"
    );
}

/// The account-takeover group inspects the login endpoint its configuration names and
/// blocks a login request that carries no value in a configured credential field; every
/// other request is served.
///
/// The rows span what the inspection generalises over: which credential is missing, a
/// credential that is present and blank, a request carrying both, the method, the path
/// (inside the configured endpoint, below it, and outside it) and the two payload forms a
/// `PayloadType` declares.
#[tokio::test]
async fn account_takeover_blocks_a_login_request_missing_a_credential() {
    /// What one row sends, and whether the group must refuse it.
    struct Case {
        case: &'static str,
        /// `JSON` or `FORM_ENCODED`, which picks the web ACL the row is decided by.
        payload_type: &'static str,
        method: &'static str,
        path: String,
        body: &'static str,
        blocked: bool,
    }

    let login = format!("{STAGE_PREFIX}/login");
    let cases = vec![
        Case {
            case: "a JSON login carrying a username and no password at all",
            payload_type: "JSON",
            method: "POST",
            path: login.clone(),
            body: r#"{"username":"ada"}"#,
            blocked: true,
        },
        Case {
            case: "a JSON login whose password member is present and blank",
            payload_type: "JSON",
            method: "POST",
            path: login.clone(),
            body: r#"{"username":"ada","password":""}"#,
            blocked: true,
        },
        Case {
            case: "a JSON login carrying a password and no username",
            payload_type: "JSON",
            method: "POST",
            path: login.clone(),
            body: r#"{"password":"s3cret"}"#,
            blocked: true,
        },
        Case {
            case: "a JSON login carrying both credentials is served",
            payload_type: "JSON",
            method: "POST",
            path: login.clone(),
            body: r#"{"username":"ada","password":"s3cret"}"#,
            blocked: false,
        },
        Case {
            case: "a path BELOW the configured login path is the login endpoint too",
            payload_type: "JSON",
            method: "POST",
            path: format!("{login}/step-two"),
            body: r#"{"username":"ada"}"#,
            blocked: true,
        },
        Case {
            case: "the same payload to a path outside the login path is served",
            payload_type: "JSON",
            method: "POST",
            path: format!("{STAGE_PREFIX}/orders"),
            body: r#"{"username":"ada"}"#,
            blocked: false,
        },
        Case {
            case: "a login path NOT carrying the stage prefix is another path",
            payload_type: "JSON",
            method: "POST",
            path: "/login".to_string(),
            body: r#"{"username":"ada"}"#,
            blocked: false,
        },
        Case {
            case: "the group inspects POST requests, so a GET of the login path is served",
            payload_type: "JSON",
            method: "GET",
            path: login.clone(),
            body: r#"{"username":"ada"}"#,
            blocked: false,
        },
        Case {
            case: "a form-encoded login carrying a username and no password",
            payload_type: "FORM_ENCODED",
            method: "POST",
            path: login.clone(),
            body: "username=ada",
            blocked: true,
        },
        Case {
            case: "a form-encoded login carrying both credentials is served",
            payload_type: "FORM_ENCODED",
            method: "POST",
            path: login.clone(),
            body: "username=ada&password=s3cret",
            blocked: false,
        },
    ];

    let (waf, engine) = Waf::sharing_engine();
    // One web ACL per payload form, because the form is part of the group's own
    // configuration rather than of the request.
    let json_stage = in_front(
        &waf,
        "atp-json",
        json!([atp_rule(&login, "JSON", "/username", "/password")]),
    )
    .await;
    let form_stage = in_front(
        &waf,
        "atp-form",
        json!([atp_rule(&login, "FORM_ENCODED", "username", "password")]),
    )
    .await;

    for case in &cases {
        let stage = if case.payload_type == "JSON" {
            &json_stage
        } else {
            &form_stage
        };
        let decision = decided(
            &engine,
            stage,
            &request(
                case.method,
                &case.path,
                &[("Content-Type", "application/json")],
                case.body,
            ),
            case.case,
        );
        assert_eq!(
            decision.action == EdgeAction::Block,
            case.blocked,
            "case {:?}: expected blocked={}, got the action {:?} from the rule {:?}",
            case.case,
            case.blocked,
            decision.action,
            decision.rule_name_within_rule_group
        );
    }
}
