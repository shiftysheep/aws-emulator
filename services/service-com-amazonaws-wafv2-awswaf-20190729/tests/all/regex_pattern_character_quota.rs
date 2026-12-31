// SPDX-License-Identifier: CC0-1.0

//! How many characters one caller-supplied regular expression may hold, end to end over
//! the wire.
//!
//! The rule asserted here: "WAF enforces a quota on the maximum number of characters in a
//! regex pattern. For the current limit, see WAF quotas"
//! (`smithy_query(query="shape",shape="Regex")`, and the same sentence on
//! `RegexMatchStatement$RegexString`), while the member's own `@length` admits 512. So a
//! pattern between the quota and that bound is well formed and refused as the QUOTA it
//! exceeds: `WAFLimitsExceededException` (HTTP 400), whose whole message is the
//! resource-limit sentence ending in the quota's own token and carrying no name, id or
//! value from the request — because the quota is a property of the account's limits
//! rather than of the call. A pattern AT the quota is accepted and stored.
//!
//! The rule is over every member that carries a regular expression, not over the one
//! operation the defect was found on: `RegularExpressionList[].RegexString` on
//! `CreateRegexPatternSet`/`UpdateRegexPatternSet`, `RegexMatchStatement$RegexString` on
//! the rule-carrying operations, and the
//! `ClientSideAction$ExemptUriRegularExpressions` a managed rule group's configuration
//! carries.
//!
//! The rows differ along LENGTH — the modelled floor, one short of the quota, the quota
//! itself, one past it, and the modelled length ceiling — so the rule turns on the bound
//! and not on a magnitude, and the length is counted in characters, which a non-ASCII row
//! tells from bytes.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::web_acl_lifecycle::{rule, visibility, Waf};

/// The namespace these calls are made in: a scope is only the namespace a call is made in
/// and this judgement is about one member's value.
const SCOPE: &str = "REGIONAL";

/// The error code a pattern past the quota carries.
const LIMITS_EXCEEDED: &str = "WAFLimitsExceededException";

/// The whole sentence that refusal carries: the resource-limit sentence (with WAF's own
/// right single quotation mark) ending in the quota's token. Written out here rather than
/// imported, so this suite pins the text and not merely its reuse.
const NUM_CHARS_MESSAGE: &str = "AWS WAF couldn’t perform the operation because you \
     exceeded your resource limit NUM_CHARS_IN_REGEX_PATTERN";

/// The most characters one pattern may hold.
const QUOTA: usize = 200;

/// The error body's message member, whichever casing the shape models.
fn error_message(body: &Value) -> &str {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// One row: the case, the pattern, and whether the quota admits it.
fn rows() -> Vec<(String, String, bool)> {
    vec![
        (
            "a one-character pattern, the modelled length floor".to_string(),
            "z".to_string(),
            true,
        ),
        (
            format!("{} characters, one short of the quota", QUOTA - 1),
            "z".repeat(QUOTA - 1),
            true,
        ),
        (
            format!("{QUOTA} characters, the quota itself"),
            "z".repeat(QUOTA),
            true,
        ),
        (
            format!("{} characters, one past the quota", QUOTA + 1),
            "z".repeat(QUOTA + 1),
            false,
        ),
        (
            "512 characters, the modelled length ceiling".to_string(),
            "z".repeat(512),
            false,
        ),
        (
            format!("{QUOTA} non-ASCII characters, which are more than {QUOTA} bytes"),
            "é".repeat(QUOTA),
            true,
        ),
        (
            format!("{} non-ASCII characters, one past the quota", QUOTA + 1),
            "é".repeat(QUOTA + 1),
            false,
        ),
    ]
}

/// `[{ "RegexString": … }, …]` — a `RegularExpressionList` over `patterns`.
fn regular_expression_list<S: AsRef<str>>(patterns: &[S]) -> Value {
    Value::Array(
        patterns
            .iter()
            .map(|pattern| json!({ "RegexString": pattern.as_ref() }))
            .collect(),
    )
}

/// A `RegexMatchStatement` over the URI path, carrying `pattern`.
fn regex_match_statement(pattern: &str) -> Value {
    json!({
        "RegexMatchStatement": {
            "RegexString": pattern,
            "FieldToMatch": { "UriPath": {} },
            "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
        }
    })
}

/// A rule running the anti-DDoS managed rule group, whose configuration carries the other
/// member of this service that takes caller-supplied expressions.
fn anti_ddos_rule(pattern: &str) -> Value {
    json!([{
        "Name": "anti-ddos",
        "Priority": 0,
        "Statement": {
            "ManagedRuleGroupStatement": {
                "VendorName": "AWS",
                "Name": "AWSManagedRulesAntiDDoSRuleSet",
                "ManagedRuleGroupConfigs": [{
                    "AWSManagedRulesAntiDDoSRuleSet": {
                        "ClientSideActionConfig": {
                            "Challenge": {
                                "UsageOfAction": "ENABLED",
                                "ExemptUriRegularExpressions": regular_expression_list(&[pattern]),
                            }
                        }
                    }
                }],
            }
        },
        "OverrideAction": { "None": {} },
        "VisibilityConfig": visibility("anti-ddos"),
    }])
}

/// The pattern-set operations hold a pattern at the quota and refuse one past it, leaving
/// the stored list and the caller's token untouched.
#[tokio::test]
async fn a_pattern_set_refuses_a_pattern_past_the_character_quota() {
    let waf = Waf::new();
    let stored = vec!["^/kept$".to_string()];
    let created = waf
        .ok(
            "CreateRegexPatternSet",
            json!({
                "Name": "quota-set",
                "Scope": SCOPE,
                "RegularExpressionList": regular_expression_list(&stored),
            }),
        )
        .await;
    let id = created["Summary"]["Id"].as_str().expect("Summary.Id").to_string();
    let lock = created["Summary"]["LockToken"]
        .as_str()
        .expect("Summary.LockToken")
        .to_string();

    for (index, (case, pattern, accepted)) in rows().into_iter().enumerate() {
        let name = format!("quota-create-{index}");
        // On an accepted row the pattern is stored and read back; on a refused one it is
        // the SECOND element of the list, so the refusal is shown to judge every element.
        let submitted: Vec<String> = if accepted {
            vec![pattern.clone()]
        } else {
            vec!["^/first$".to_string(), pattern.clone()]
        };
        let create = json!({
            "Name": &name,
            "Scope": SCOPE,
            "RegularExpressionList": regular_expression_list(&submitted),
        });
        if accepted {
            // The create alone: an accepted UPDATE rotates the stored token, which the
            // refused rows below reuse — the update path's accepted side is spanned by
            // [`crate::regex_pattern_set_updates`].
            let answered = waf.ok("CreateRegexPatternSet", create).await;
            assert!(
                answered["Summary"]["Id"].as_str().is_some(),
                "case {case:?}: an accepted pattern must be stored, got {answered}"
            );
            continue;
        }
        for (operation, request) in [
            ("CreateRegexPatternSet", create),
            (
                "UpdateRegexPatternSet",
                json!({
                    "Name": "quota-set",
                    "Scope": SCOPE,
                    "Id": &id,
                    "LockToken": &lock,
                    "RegularExpressionList": regular_expression_list(&submitted),
                }),
            ),
        ] {
            let case = format!("{operation}: {case}");
            let body = waf.refused(operation, request, LIMITS_EXCEEDED, &case).await;
            assert_eq!(
                error_message(&body),
                NUM_CHARS_MESSAGE,
                "case {case:?}: the refusal must name the quota and nothing from the \
                 request, got {body}"
            );
        }
    }

    // The refusals changed nothing: the stored list stands and the token still saves.
    let got = waf
        .ok(
            "GetRegexPatternSet",
            json!({ "Name": "quota-set", "Scope": SCOPE, "Id": &id }),
        )
        .await;
    assert_eq!(
        got["RegexPatternSet"]["RegularExpressionList"],
        regular_expression_list(&stored),
        "a refused update must leave the stored list as it was, got {got}"
    );
    assert_eq!(
        got["LockToken"].as_str(),
        Some(lock.as_str()),
        "a refused update must not rotate the token, got {got}"
    );
}

/// The same quota bounds an expression a RULE carries, whichever member carries it and
/// whichever operation saves or prices the rules.
#[tokio::test]
async fn a_rule_carrying_a_pattern_past_the_character_quota_is_refused() {
    for (index, (case, pattern, accepted)) in rows().into_iter().enumerate() {
        let waf = Waf::new();
        for (member_index, (member, rules)) in [
            (
                "a RegexMatchStatement",
                json!([rule("inspect", regex_match_statement(&pattern))]),
            ),
            (
                "a managed rule group's exempt URI expressions",
                anti_ddos_rule(&pattern),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("quota-acl-{index}-{member_index}");
            for (operation, request) in [
                (
                    "CheckCapacity",
                    json!({ "Scope": SCOPE, "Rules": rules.clone() }),
                ),
                (
                    "CreateWebACL",
                    json!({
                        "Name": &name,
                        "Scope": SCOPE,
                        "DefaultAction": { "Allow": {} },
                        "VisibilityConfig": visibility(&name),
                        "Rules": rules.clone(),
                    }),
                ),
            ] {
                let case = format!("{operation} with {member}: {case}");
                let (status, body) = waf.call(operation, request).await;
                if accepted {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: a pattern inside the quota must be served, got \
                         status {status} and body {body}"
                    );
                    continue;
                }
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the quota refusal, got status {status} and \
                     body {body}"
                );
                assert_eq!(
                    body["__type"].as_str().unwrap_or_default().rsplit('#').next(),
                    Some(LIMITS_EXCEEDED),
                    "case {case:?}: expected {LIMITS_EXCEEDED}, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    NUM_CHARS_MESSAGE,
                    "case {case:?}: the refusal must name the quota, got {body}"
                );
            }
            // A refused save leaves no web ACL behind.
            if !accepted {
                let listed = waf.ok("ListWebACLs", json!({ "Scope": SCOPE })).await;
                assert!(
                    !listed.to_string().contains(name.as_str()),
                    "case {case:?}: a refused create must leave no web ACL named {name:?}, \
                     got {listed}"
                );
            }
        }
    }
}
