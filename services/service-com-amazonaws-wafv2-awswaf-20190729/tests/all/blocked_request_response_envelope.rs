// SPDX-License-Identifier: CC0-1.0

//! What a `Block` serves when the rule that blocked lives in a RULE GROUP rather than in the
//! web ACL itself.
//!
//! THE RULE UNDER TEST: a terminating `Block` serves exactly the response its own
//! configuration states and nothing else — with a `CustomResponse`, the payload its
//! `CustomResponseBodyKey` names IN THE DOCUMENT THE BLOCKING ACTION IS WRITTEN IN, byte for
//! byte under the status it states; with no `CustomResponse`, WAF serves no response of its own
//! at all, so the protected resource's own service words the whole `403` refusal and WAF
//! contributes not one byte to it. Which PART of the evaluation blocked decides nothing about
//! that: a rule of a rule group the web ACL references, a rule of a managed rule group, a group
//! rule the web ACL put a `Block` of its own in the place of, and a rule referencing an `IPSet`
//! the caller's address is in all serve the same thing a rule of the web ACL would.
//!
//! `BlockAction$CustomResponse` is the OPTIONAL member that "Defines a custom response for the
//! web request" (`smithy_query(query="shape",shape="BlockAction")`), and
//! `CustomResponse$CustomResponseBodyKey` "references the response body that you want WAF to
//! return to the web request client… you first define the response body key and value in the
//! `CustomResponseBodies` setting for the `WebACL` or `RuleGroup` where you want to use it.
//! Then, in the rule action or web ACL default action `BlockAction` setting, you reference the
//! response body using this key" (`smithy_query(query="shape",shape="CustomResponse")`) — so a
//! group's own rule resolves its key in `RuleGroup$CustomResponseBodies`, "a map of custom
//! response keys and content bodies… you define these for the rule group, and then use them in
//! the rules that you define in the rule group"
//! (`smithy_query(query="shape",shape="RuleGroup")`), while an action the WEB ACL writes — a
//! `RuleActionOverride`'s `ActionToUse`, a rule's own action, the `DefaultAction` — resolves it
//! in the web ACL's own map. `CustomResponseBody$Content` is "the payload of the custom
//! response", `@pattern ^[\s\S]*$` (`smithy_query(query="shape",shape="CustomResponseBody")`):
//! any text at all, served as the configuration holds it, so a payload whose own last byte is a
//! line terminator keeps it and one that has none gains none.
//!
//! The rows differ along what the rule generalises over: WHICH part of the evaluation
//! terminated the request (a customer-owned group's own rule, a managed group's own rule, a
//! group rule overridden by the web ACL, a rule of the web ACL that references an `IPSet`),
//! WHICH document defines the payload (the rule group's own map, the web ACL's), the FORM of
//! that payload (a compact JSON object, text that is not JSON, text whose own last byte IS a
//! line feed) and the status it is served under. Every row also drives a request its web ACL
//! does not block, so each assertion is about what the BLOCK carries rather than what every
//! decision of that ACL carries.
//!
//! `crate::data_plane_request_inspection` pins the same rule for the parts of the evaluation
//! the web ACL itself holds (a named rule, a rule reached after a `Count` rule, the
//! `DefaultAction`); this suite is the rule-group half of it.
//!
//! The web ACLs, the rule groups and the IP sets are built over the wire through WAFv2's own
//! control plane, and the requests are driven through the data plane's own entry point
//! ([`service_com_amazonaws_wafv2_awswaf_20190729::service::edge::decide`]) on the SAME shared
//! engine — this service models no data-plane endpoint of its own, because the requests a web
//! ACL decides arrive at the protected resource's endpoint.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{
    self, EdgeAction, EdgeDecision, InspectedRequest,
};

use crate::rule_group_lifecycle::create_body;
use crate::sampled_rule_provenance::VENDOR;
use crate::web_acl_lifecycle::{base64_of, create_ip_set, visibility, Waf, TEST_REGION};

/// The `Scope` every entity here lives in: an API Gateway stage is a REGIONAL protected
/// resource.
const SCOPE: &str = "REGIONAL";

/// The status a `Block` that configures no custom response is refused under, which is the
/// status WAF leaves the protected resource's own service to word its refusal with.
const BLOCK_STATUS: u16 = 403;

/// A managed rule group whose published rules inspect the PATH, so a row drives it with a
/// path alone (`crate::overridden_group_rule_names` reads the same group).
const ADMIN_GROUP: &str = "AWSManagedRulesAdminProtectionRuleSet";

/// The path the managed group above blocks, the path a customer-owned group's rule blocks, and
/// one no row's web ACL blocks.
const ADMIN_PATH: &str = "/prod/admin";
const UPLOAD_PATH: &str = "/prod/upload";
const ADMITTED_PATH: &str = "/prod/catalogue";

/// An address inside the `IPSet` [`create_ip_set`] defines (`10.0.0.0/8`), and one outside it.
const LISTED_ADDRESS: &str = "10.1.2.3";
const UNLISTED_ADDRESS: &str = "198.51.100.5";

/// The key every configured row references its payload by
/// (`CustomResponse$CustomResponseBodyKey`).
const BODY_KEY: &str = "told";

/// A stub protected resource: an API Gateway REST API stage, the one ARN form
/// `AssociateWebACLRequest$ResourceArn` documents for one. Each row binds its own, so no two
/// web ACLs decide one request.
fn stage_arn(row: &str) -> String {
    format!("arn:aws:apigateway:{TEST_REGION}::/restapis/{row}/stages/prod")
}

/// One request as the edge inspects it, read the ONE way a host service in front of a protected
/// resource reads an inbound request: `connection_source` is the address it accepted the
/// connection from.
fn request_from(connection_source: &str, path: &str) -> InspectedRequest {
    InspectedRequest::of_parts(
        "GET",
        path,
        "",
        Vec::new(),
        Vec::new(),
        connection_source,
    )
}

/// The `CustomResponseBodies` map defining [`BODY_KEY`] as `content` of `content_type`.
fn bodies(content_type: &str, content: &str) -> Value {
    json!({ BODY_KEY: { "ContentType": content_type, "Content": content } })
}

/// A blocking action referencing [`BODY_KEY`], answered under `status`.
fn block_with_custom_response(status: u16) -> Value {
    json!({
        "Block": {
            "CustomResponse": { "ResponseCode": status, "CustomResponseBodyKey": BODY_KEY }
        }
    })
}

/// A rule named `name` whose `ByteMatchStatement` matches a path ending in `path`, under
/// `action`.
fn on_path(name: &str, path: &str, action: Value) -> Value {
    json!({
        "Name": name,
        "Priority": 0,
        "Statement": {
            "ByteMatchStatement": {
                "SearchString": base64_of(path),
                "FieldToMatch": { "UriPath": {} },
                "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                "PositionalConstraint": "ENDS_WITH",
            }
        },
        "Action": action,
        "VisibilityConfig": visibility(name),
    })
}

/// A web ACL rule running the rule group `arn` with the group's own actions in force.
fn runs_group(name: &str, arn: &str, statement_members: Value) -> Value {
    let mut statement = json!({ "RuleGroupReferenceStatement": { "ARN": arn } });
    for (member, value) in statement_members.as_object().into_iter().flatten() {
        statement["RuleGroupReferenceStatement"][member] = value.clone();
    }
    json!({
        "Name": name,
        "Priority": 0,
        "Statement": statement,
        "OverrideAction": { "None": {} },
        "VisibilityConfig": visibility(name),
    })
}

/// A web ACL rule running the managed rule group `(VENDOR, group)` with the group's own actions
/// in force, carrying `statement_members` (`RuleActionOverrides`) beside the statement's own.
fn runs_managed_group(name: &str, group: &str, statement_members: Value) -> Value {
    let mut statement =
        json!({ "ManagedRuleGroupStatement": { "VendorName": VENDOR, "Name": group } });
    for (member, value) in statement_members.as_object().into_iter().flatten() {
        statement["ManagedRuleGroupStatement"][member] = value.clone();
    }
    json!({
        "Name": name,
        "Priority": 0,
        "Statement": statement,
        "OverrideAction": { "None": {} },
        "VisibilityConfig": visibility(name),
    })
}

/// `RuleActionOverrides` putting `action_to_use` in the place of the own action of each rule in
/// `declared`.
fn overriding(declared: &[String], action_to_use: Value) -> Value {
    Value::Array(
        declared
            .iter()
            .map(|name| json!({ "Name": name, "ActionToUse": action_to_use }))
            .collect(),
    )
}

/// The rule names `DescribeManagedRuleGroup` declares for `(VENDOR, group)`.
async fn declared_rule_names(waf: &Waf, group: &str) -> Vec<String> {
    let described = waf
        .ok(
            "DescribeManagedRuleGroup",
            json!({ "Scope": SCOPE, "VendorName": VENDOR, "Name": group }),
        )
        .await;
    described["Rules"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|declared| declared["Name"].as_str().map(str::to_string))
        .collect()
}

/// Create the rule group `name` holding `rules`, defining `custom_response_bodies`, and answer
/// its ARN.
async fn rule_group(waf: &Waf, name: &str, rules: Value, custom_response_bodies: Option<Value>) -> String {
    let created = waf
        .ok(
            "CreateRuleGroup",
            create_body(name, SCOPE, 100, None, &rules, custom_response_bodies.as_ref()),
        )
        .await;
    created["Summary"]["ARN"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateRuleGroup {name} must answer Summary.ARN"))
        .to_string()
}

/// Create the web ACL `name` with `rules` and `extra` members, put it in front of its own stage,
/// and answer that stage's ARN.
async fn in_front(waf: &Waf, name: &str, rules: Value, extra: Value) -> String {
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
        json!({ "WebACLArn": web_acl_arn, "ResourceArn": &stage }),
    )
    .await;
    stage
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

/// What WAF ITSELF serves for a block: the status the `CustomResponse` names, the payload the
/// document that defines the key holds, and the media type that payload's `ContentType` names.
struct Served {
    status: u16,
    payload: &'static str,
    media_type: &'static str,
}

/// One row: the web ACL it stands up and the two requests it drives at the stage that ACL is in
/// front of.
struct Case {
    case: &'static str,
    /// The name the web ACL and its own protected stage are built under.
    acl: String,
    /// Members written onto the web ACL document: the `CustomResponseBodies` a row whose
    /// blocking action the WEB ACL writes references.
    extra: Value,
    /// The rules the web ACL carries.
    rules: Value,
    /// The address and path of the request the row expects to be blocked.
    blocked: (&'static str, &'static str),
    /// The address and path of a request the same web ACL does not block.
    admitted: (&'static str, &'static str),
    /// What WAF serves for the block, or `None` where the blocking action configures nothing.
    served: Option<Served>,
}

#[tokio::test]
async fn a_block_in_a_rule_group_serves_only_what_its_own_configuration_holds() {
    let (waf, engine) = Waf::sharing_engine();

    // The rule names the managed group declares, read from the group's own declaration: the
    // overriding row takes them out of force BY NAME.
    let admin_declared = declared_rule_names(&waf, ADMIN_GROUP).await;
    assert!(
        !admin_declared.is_empty(),
        "case \"the group's own declaration\": DescribeManagedRuleGroup must declare the rules \
         of {ADMIN_GROUP}, got none"
    );

    // A group whose own rule blocks and configures nothing, and one whose own rule blocks with
    // a payload the GROUP's own `CustomResponseBodies` defines.
    let plain_group = rule_group(
        &waf,
        "group-plain-block",
        json!([on_path("deny-upload", UPLOAD_PATH, json!({ "Block": {} }))]),
        None,
    )
    .await;
    let telling_group = rule_group(
        &waf,
        "group-telling-block",
        json!([on_path(
            "deny-upload-told",
            UPLOAD_PATH,
            block_with_custom_response(503),
        )]),
        Some(bodies("APPLICATION_JSON", r#"{"by":"the-group"}"#)),
    )
    .await;

    // An IP set a rule of the web ACL REFERENCES rather than criteria the rule carries itself.
    let (_, ip_set_arn, _) = create_ip_set(&waf, SCOPE, "blocked-sources").await;

    let cases = [
        Case {
            case: "a rule of a referenced rule group, blocking with the group's own action, \
                   which configures nothing",
            acl: "group-own-block".to_string(),
            extra: json!({}),
            rules: json!([runs_group("runs-plain", &plain_group, json!({}))]),
            blocked: (UNLISTED_ADDRESS, UPLOAD_PATH),
            admitted: (UNLISTED_ADDRESS, ADMITTED_PATH),
            served: None,
        },
        Case {
            case: "a rule of a referenced rule group whose own blocking action names a payload \
                   the GROUP defines",
            acl: "group-own-payload".to_string(),
            extra: json!({}),
            rules: json!([runs_group("runs-telling", &telling_group, json!({}))]),
            blocked: (UNLISTED_ADDRESS, UPLOAD_PATH),
            admitted: (UNLISTED_ADDRESS, ADMITTED_PATH),
            served: Some(Served {
                status: 503,
                payload: r#"{"by":"the-group"}"#,
                media_type: "application/json",
            }),
        },
        Case {
            case: "a referenced group rule the web ACL overrode to a Block naming a payload the \
                   WEB ACL defines, which is not JSON",
            acl: "group-overridden-payload".to_string(),
            extra: json!({
                "CustomResponseBodies": bodies("TEXT_PLAIN", "blocked by the web acl"),
            }),
            rules: json!([runs_group(
                "runs-overridden",
                &plain_group,
                json!({
                    "RuleActionOverrides": overriding(
                        &["deny-upload".to_string()],
                        block_with_custom_response(429),
                    )
                }),
            )]),
            blocked: (UNLISTED_ADDRESS, UPLOAD_PATH),
            admitted: (UNLISTED_ADDRESS, ADMITTED_PATH),
            served: Some(Served {
                status: 429,
                payload: "blocked by the web acl",
                media_type: "text/plain",
            }),
        },
        Case {
            case: "a managed rule group's own blocking rule, which configures nothing",
            acl: "managed-own-block".to_string(),
            extra: json!({}),
            rules: json!([runs_managed_group("runs-admin", ADMIN_GROUP, json!({}))]),
            blocked: (UNLISTED_ADDRESS, ADMIN_PATH),
            admitted: (UNLISTED_ADDRESS, ADMITTED_PATH),
            served: None,
        },
        Case {
            case: "a managed group's rules the web ACL overrode to a Block whose payload's own \
                   last byte is a line feed",
            acl: "managed-overridden-payload".to_string(),
            extra: json!({
                "CustomResponseBodies": bodies("TEXT_PLAIN", "blocked by waf\n"),
            }),
            rules: json!([runs_managed_group(
                "runs-admin-overridden",
                ADMIN_GROUP,
                json!({
                    "RuleActionOverrides": overriding(
                        &admin_declared,
                        block_with_custom_response(403),
                    )
                }),
            )]),
            blocked: (UNLISTED_ADDRESS, ADMIN_PATH),
            admitted: (UNLISTED_ADDRESS, ADMITTED_PATH),
            served: Some(Served {
                status: 403,
                payload: "blocked by waf\n",
                media_type: "text/plain",
            }),
        },
        Case {
            case: "a rule of the web ACL referencing an IPSet the caller's address is in, \
                   blocking with no custom response",
            acl: "ip-set-block".to_string(),
            extra: json!({}),
            rules: json!([{
                "Name": "deny-listed-source",
                "Priority": 0,
                "Statement": { "IPSetReferenceStatement": { "ARN": &ip_set_arn } },
                "Action": { "Block": {} },
                "VisibilityConfig": visibility("deny-listed-source"),
            }]),
            blocked: (LISTED_ADDRESS, ADMITTED_PATH),
            admitted: (UNLISTED_ADDRESS, ADMITTED_PATH),
            served: None,
        },
    ];

    for case in &cases {
        let stage = in_front(&waf, &case.acl, case.rules.clone(), case.extra.clone()).await;
        let (source, path) = case.blocked;
        let decision = decided(&engine, &stage, &request_from(source, path), case.case);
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
                    "case {:?}: expected no response of WAF's own for a block that configures \
                     none, got {served:?}",
                    case.case
                );
                // WAF sent nothing, so it reports no status of its own and stamps no header on
                // the answer: both belong to the protected resource's own refusal, which it
                // words under the status a block is refused with.
                let sent = decision.action.served_status();
                assert_eq!(
                    sent, None,
                    "case {:?}: expected WAF to report no status it served, got {sent:?}",
                    case.case
                );
                let status = decision.action.default_status();
                assert_eq!(
                    status,
                    Some(BLOCK_STATUS),
                    "case {:?}: expected the refusal to be taken under {BLOCK_STATUS}, got \
                     {status:?}",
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
                // The payload the defining document holds, byte for byte: neither a terminator
                // appended to it nor one of its own taken off.
                let payload = String::from_utf8_lossy(&served.body).into_owned();
                assert_eq!(
                    payload, expected.payload,
                    "case {:?}: expected the configured payload {:?}, got {payload:?}",
                    case.case, expected.payload
                );
            }
        }

        // The same web ACL, a request it does not block: so what the row asserted above is the
        // BLOCK's doing rather than something every decision of this ACL carries.
        let (source, path) = case.admitted;
        let decision = decided(&engine, &stage, &request_from(source, path), case.case);
        assert_eq!(
            decision.action,
            EdgeAction::Allow,
            "case {:?}: expected {path} from {source} to reach the origin, got {:?}",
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
