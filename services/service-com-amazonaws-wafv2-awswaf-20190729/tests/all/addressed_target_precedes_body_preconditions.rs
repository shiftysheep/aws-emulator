// SPDX-License-Identifier: CC0-1.0

//! WHEN the resource an update addresses is resolved, end to end over the wire.
//!
//! `WAFNonexistentItemException` is "WAF couldn't perform the operation because your
//! resource doesn't exist" and `WAFInvalidOperationException` is "the operation isn't
//! valid": a caller tells them apart because the first is waited out or re-created and the
//! second is a configuration it has to rewrite. The rule asserted here is: an update
//! resolves the resource its `Name`/`Id`/`Scope` address BEFORE every precondition WAF
//! takes on the DOCUMENT the save would store, so a request aimed at a resource the
//! namespace does not hold is the nonexistent-item refusal whatever else that document
//! would have violated — and the identical body, aimed at a resource that DOES exist, is
//! still refused for what the document got wrong.
//!
//! What the REQUEST earns on its own is judged ahead of that resolution: a feature the
//! namespace does not offer at all is answered for a resource WAF never looked up, which is
//! the one row below that reads a different class against the absent target.
//!
//! Asserted over a table of bodies that each break a different precondition, through both
//! operations that save over an addressed document (`UpdateWebACL`, `UpdateRuleGroup`),
//! rather than over the one request that exposed it. Every call goes through the same front
//! door a real client uses (the `Waf` harness in [`crate::web_acl_lifecycle`]).

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    MIN_CHALLENGE_IMMUNITY_TIME_SEC, NONEXISTENT_ITEM_MESSAGE,
};

use crate::rule_group_lifecycle::create_rule_group;
use crate::web_acl_lifecycle::{base64_of, create_web_acl, visibility, Waf};

/// An `EntityId`/`LockToken`-shaped value no resource below carries
/// (`smithy_query(query="shape",shape="LockToken")` pins the form).
const WELL_FORMED_UUID: &str = "11111111-2222-3333-4444-555555555555";

/// A name no resource below carries.
const ABSENT_NAME: &str = "absent-target";

/// One body that breaks exactly one precondition WAF takes on a save.
struct BadBody {
    case: &'static str,
    /// The namespace the row is sent in.
    scope: &'static str,
    /// The members the row adds to the save, beside the ones every save carries.
    members: Value,
    /// The error code the body earns against a target the namespace does NOT hold: the
    /// nonexistent-item class for a precondition on the saved document, and the refusal
    /// itself for a judgement the request earns on its own.
    missing_class: &'static str,
    /// The error code the SAME body earns against a resource that exists.
    live_class: &'static str,
}

/// The class a request addressing a resource the namespace does not hold earns.
const NONEXISTENT_ITEM: &str = "WAFNonexistentItemException";

/// The error code of a refusal, as its body carries it.
fn error_code(body: &Value) -> &str {
    body["__type"].as_str().unwrap_or_default()
}

/// The error body's message member, whichever casing the shape models.
fn error_message(body: &Value) -> &str {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// A rule running the Bot Control managed rule group at `inspection_level`: the rule that
/// QUALIFIES a web ACL for challenge SDK injection when the level is TARGETED.
fn bot_control_rule(inspection_level: &str) -> Value {
    json!({
        "Name": "managed-group",
        "Priority": 0,
        "Statement": {
            "ManagedRuleGroupStatement": {
                "VendorName": "AWS",
                "Name": "AWSManagedRulesBotControlRuleSet",
                "ManagedRuleGroupConfigs": [{
                    "AWSManagedRulesBotControlRuleSet": { "InspectionLevel": inspection_level }
                }],
            }
        },
        "OverrideAction": { "None": {} },
        "VisibilityConfig": visibility("managed-group"),
    })
}

/// A blocking rule named `name` over a byte match.
fn blocking_rule(name: &str) -> Value {
    json!({
        "Name": name,
        "Priority": 0,
        "Statement": {
            "ByteMatchStatement": {
                "SearchString": base64_of("admin"),
                "FieldToMatch": { "UriPath": {} },
                "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                "PositionalConstraint": "CONTAINS",
            }
        },
        "Action": { "Block": {} },
        "VisibilityConfig": visibility(name),
    })
}

/// One row per precondition a web ACL save can break.
///
/// The rows differ along what the rule generalises over: which member is at fault (an
/// association setting, a data protection, a challenge immunity, a token domain, two rules
/// of one list, a statement written where its kind may not appear), which namespace the
/// save names, whether the judgement is one the request earns on its own or one about the
/// document the save would store, and which error class the body earns once the target
/// resolves — so an answer that reported a document precondition ahead of a target the
/// update cannot resolve shows up as a difference between the rows.
fn bad_web_acl_bodies() -> Vec<BadBody> {
    // One second under the floor a challenge immunity has: the nearest value the member
    // takes that the save must refuse.
    let below_the_immunity_floor = MIN_CHALLENGE_IMMUNITY_TIME_SEC - 1;
    vec![
        BadBody {
            case: "challenge SDK injection with no qualifying managed rule group",
            scope: "CLOUDFRONT",
            members: json!({
                "AssociationConfig": { "ChallengeJavascriptSdkInjection": { "CLOUDFRONT": {} } },
                "Rules": [bot_control_rule("COMMON")],
            }),
            missing_class: NONEXISTENT_ITEM,
            live_class: "WAFInvalidOperationException",
        },
        BadBody {
            // The ONE row whose judgement the request earns on its own: the namespace does
            // not offer the feature at all, which WAF answers without looking the resource
            // up — so this row reads the same class against both targets.
            case: "challenge SDK injection in the namespace that does not offer it",
            scope: "REGIONAL",
            members: json!({
                "AssociationConfig": { "ChallengeJavascriptSdkInjection": { "CLOUDFRONT": {} } },
            }),
            missing_class: "WAFInvalidOperationException",
            live_class: "WAFInvalidOperationException",
        },
        BadBody {
            case: "a single-key data protection naming no key",
            scope: "REGIONAL",
            members: json!({
                "DataProtectionConfig": {
                    "DataProtections": [{
                        "Field": { "FieldType": "SINGLE_HEADER", "FieldKeys": [] },
                        "Action": "SUBSTITUTION",
                    }],
                },
            }),
            missing_class: NONEXISTENT_ITEM,
            live_class: "WAFInvalidParameterException",
        },
        BadBody {
            case: "a challenge immunity below the floor",
            scope: "REGIONAL",
            members: json!({
                "ChallengeConfig": {
                    "ImmunityTimeProperty": { "ImmunityTime": below_the_immunity_floor },
                },
            }),
            missing_class: NONEXISTENT_ITEM,
            live_class: "WAFInvalidParameterException",
        },
        BadBody {
            case: "a token domain that is a public suffix",
            scope: "REGIONAL",
            members: json!({ "TokenDomains": ["co.uk"] }),
            missing_class: NONEXISTENT_ITEM,
            live_class: "WAFInvalidParameterException",
        },
        BadBody {
            case: "two rules claiming one name",
            scope: "REGIONAL",
            members: json!({ "Rules": [blocking_rule("twice"), blocking_rule("twice")] }),
            missing_class: NONEXISTENT_ITEM,
            live_class: "WAFInvalidParameterException",
        },
        BadBody {
            case: "a rate-based statement nested inside a logical statement",
            scope: "REGIONAL",
            members: json!({
                "Rules": [{
                    "Name": "nested-rate",
                    "Priority": 0,
                    "Statement": {
                        "NotStatement": {
                            "Statement": {
                                "RateBasedStatement": {
                                    "Limit": 1000,
                                    "AggregateKeyType": "IP",
                                }
                            }
                        }
                    },
                    "Action": { "Block": {} },
                    "VisibilityConfig": visibility("nested-rate"),
                }],
            }),
            missing_class: NONEXISTENT_ITEM,
            live_class: "WAFInvalidParameterException",
        },
    ]
}

/// The `UpdateWebACL` body of one row, addressing `(name, id, lock_token)`.
fn web_acl_update(row: &BadBody, name: &str, id: &str, lock_token: &str) -> Value {
    let mut body = json!({
        "Name": name,
        "Scope": row.scope,
        "Id": id,
        "LockToken": lock_token,
        "DefaultAction": { "Allow": {} },
        "VisibilityConfig": visibility(name),
        "Rules": [],
    });
    for (member, value) in row.members.as_object().expect("the row's members") {
        body[member] = value.clone();
    }
    body
}

/// The refusal a request addressing nothing must earn when the judgement at fault is one
/// about the saved document: the nonexistent-item class and WAF's own sentence for it.
fn assert_missing_target(body: &Value, case: &str) {
    assert_eq!(
        error_code(body),
        NONEXISTENT_ITEM,
        "case {case:?}: the target the update addresses is resolved first, got {body}"
    );
    assert_eq!(
        error_message(body),
        NONEXISTENT_ITEM_MESSAGE,
        "case {case:?}: expected WAF's own sentence, got {body}"
    );
}

/// RULE, for `UpdateWebACL`: a triple no web ACL of the namespace holds is the
/// nonexistent-item refusal whatever precondition on the saved document the body would have
/// broken, the one judgement the request earns on its own is answered without the target
/// being resolved at all, and the same body against the web ACL that DOES exist is refused
/// for what the document got wrong.
#[tokio::test]
async fn a_web_acl_update_resolves_its_target_before_judging_its_body() {
    let waf = Waf::new();
    for (row, bad) in bad_web_acl_bodies().into_iter().enumerate() {
        let case = bad.case;
        // The target nothing holds: the namespace is empty of this name and id.
        let (status, body) = waf
            .call(
                "UpdateWebACL",
                web_acl_update(&bad, ABSENT_NAME, WELL_FORMED_UUID, WELL_FORMED_UUID),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a refusal, got status {status} and body {body}"
        );
        if bad.missing_class == NONEXISTENT_ITEM {
            assert_missing_target(&body, case);
        } else {
            assert!(
                error_code(&body).ends_with(bad.missing_class),
                "case {case:?}: expected {} for a request judged ahead of the resolution, \
                 got {body}",
                bad.missing_class
            );
        }

        // The same body against a web ACL of that namespace: now the body is what the
        // caller is told about.
        let live = format!("ordered-acl-{row}");
        let (id, _arn, lock_token) = create_web_acl(&waf, bad.scope, &live, json!([])).await;
        let (status, body) = waf
            .call("UpdateWebACL", web_acl_update(&bad, &live, &id, &lock_token))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the body refusal against the live target, got status \
             {status} and body {body}"
        );
        assert!(
            error_code(&body).ends_with(bad.live_class),
            "case {case:?}: expected {} against the live target, got {body}",
            bad.live_class
        );
    }
}

/// RULE, for `UpdateRuleGroup`: the same order over the other addressed save — a triple no
/// rule group holds is the nonexistent-item refusal, and the same rules against the group
/// that exists are refused for what they got wrong.
#[tokio::test]
async fn a_rule_group_update_resolves_its_target_before_judging_its_rules() {
    let waf = Waf::new();
    let scope = "REGIONAL";
    // (case, the rules the update carries, the class they earn once the target resolves)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "two rules claiming one name",
            json!([blocking_rule("twice"), blocking_rule("twice")]),
            "WAFInvalidParameterException",
        ),
        (
            "a rule group reference inside a rule group",
            json!([{
                "Name": "nested-group",
                "Priority": 0,
                "Statement": {
                    "RuleGroupReferenceStatement": {
                        "ARN": "arn:aws:wafv2:us-west-2:000000000000:regional/rulegroup/other/\
                                11111111-2222-3333-4444-555555555555",
                    }
                },
                "OverrideAction": { "None": {} },
                "VisibilityConfig": visibility("nested-group"),
            }]),
            "WAFInvalidParameterException",
        ),
        (
            "a regular expression that does not parse",
            json!([{
                "Name": "bad-regex",
                "Priority": 0,
                "Statement": {
                    "RegexMatchStatement": {
                        "RegexString": "^(unclosed",
                        "FieldToMatch": { "UriPath": {} },
                        "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
                    }
                },
                "Action": { "Block": {} },
                "VisibilityConfig": visibility("bad-regex"),
            }]),
            "WAFInvalidParameterException",
        ),
    ];

    for (row, (case, rules, live_class)) in rows.into_iter().enumerate() {
        let update = |name: &str, id: &str, lock_token: &str| {
            json!({
                "Name": name,
                "Scope": scope,
                "Id": id,
                "LockToken": lock_token,
                "Rules": rules.clone(),
                "VisibilityConfig": visibility(name),
            })
        };
        let (status, body) = waf
            .call(
                "UpdateRuleGroup",
                update(ABSENT_NAME, WELL_FORMED_UUID, WELL_FORMED_UUID),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a refusal, got status {status} and body {body}"
        );
        assert_missing_target(&body, case);

        let live = format!("ordered-group-{row}");
        let (id, _arn, lock_token) = create_rule_group(&waf, scope, &live, 100, json!([])).await;
        let (status, body) = waf
            .call("UpdateRuleGroup", update(&live, &id, &lock_token))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the body refusal against the live target, got status \
             {status} and body {body}"
        );
        assert!(
            error_code(&body).ends_with(live_class),
            "case {case:?}: expected {live_class} against the live target, got {body}"
        );
    }
}
