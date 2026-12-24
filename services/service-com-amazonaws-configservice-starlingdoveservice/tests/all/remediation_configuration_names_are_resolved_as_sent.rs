// SPDX-License-Identifier: CC0-1.0

//! The value a request names a Config rule's REMEDIATION CONFIGURATION by, end to end over
//! the wire.
//!
//! The rule pinned here: **the value a `ConfigRuleName` member carries is RESOLVED, stored and
//! reported exactly as the request sent it, and this surface holds it to no character rule of
//! its own — so every value the member's own modelled constraints admit reaches the
//! remediation-configuration lookup, a value nothing is held under is answered with the
//! modelled `NoSuchRemediationConfigurationException` quoting that value verbatim, and a
//! configuration created under a value is found by that same value and by no rewriting of
//! it.**
//!
//! The rows differ along what the value is written with — both letter cases, digits, the
//! underscore, the hyphen, one character of each kind, the longest value the member admits, and
//! values carrying the padding, the dots and the colons a Config rule's own name is never
//! written with — which is what the rule generalises over.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds — reusing the `Emulator`
//! harness `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};

use crate::config_setup_and_rule_loop::{managed_rule, with_recorder_and_channel, Emulator};

/// The only published `RemediationTargetType` value (`smithy_query(query="shape",
/// shape="RemediationTargetType")`: `SSM_DOCUMENT`).
const SSM_DOCUMENT: &str = "SSM_DOCUMENT";

/// An automation document Systems Manager holds, which a remediation configuration this
/// suite writes targets.
const TARGET_DOCUMENT: &str = "AWS-PublishSNSNotification";

/// A role ARN a remediation hands to Systems Manager; only ever read back.
const AUTOMATION_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/config-remediation";

/// Values a Config rule name may be written with, each different: both letter cases, digits,
/// the underscore, the hyphen, one character of each of those kinds, and the longest value the
/// member's own `@length(1, 128)` admits.
fn admitted_names() -> Vec<String> {
    vec![
        "plain-rule_1".to_string(),
        "Rule".to_string(),
        "RULE1".to_string(),
        "0".to_string(),
        "-".to_string(),
        "_".to_string(),
        "a-b_c-1".to_string(),
        "z".repeat(128),
    ]
}

/// Values no rule name Config writes is spelled with, each still inside the member's own
/// modelled constraints (a non-whitespace character, inside `@length(1, 128)`): surrounding
/// padding, interior padding, a dot, a colon, a slash, the ARN of a rule sent where its name
/// belongs, and a non-ASCII letter. This surface resolves each of them as the address it is.
fn names_outside_the_character_set() -> Vec<String> {
    vec![
        " q ".to_string(),
        " rule".to_string(),
        "rule ".to_string(),
        "my rule".to_string(),
        "norule.dotted".to_string(),
        "rule:one".to_string(),
        "rule/one".to_string(),
        "arn:aws:config:us-west-2:000000000000:config-rule/config-rule-abc123".to_string(),
        "r\u{e8}gle".to_string(),
    ]
}

/// A manual remediation configuration for the Config rule `rule`, carrying the role it
/// runs as.
fn configuration_for(rule: &str) -> Value {
    json!({
        "ConfigRuleName": rule,
        "TargetType": SSM_DOCUMENT,
        "TargetId": TARGET_DOCUMENT,
        "Parameters": {
            "AutomationAssumeRole": { "StaticValue": { "Values": [AUTOMATION_ROLE_ARN] } },
        },
    })
}

/// The status, error code and message of a refusal.
async fn refusal(emulator: &Emulator, operation: &str, body: &Value) -> (u16, String, String) {
    let (status, parsed) = emulator.call(operation, body).await;
    let code = parsed["__type"]
        .as_str()
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"));
    let message = parsed["message"]
        .as_str()
        .unwrap_or("<no message>")
        .to_string();
    (status, code, message)
}

#[tokio::test]
async fn a_delete_naming_no_remediation_configuration_answers_the_lookup() {
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;

    for name in admitted_names()
        .into_iter()
        .chain(names_outside_the_character_set())
    {
        let case = format!("a delete naming {name:?}");
        // The lookup's own refusal, with the name the request carried as its one variable
        // part — the value as sent, padding and all.
        let expected = format!("No RemediationConfiguration for rule {name} exists");
        let (status, code, message) = refusal(
            &emulator,
            "DeleteRemediationConfiguration",
            &json!({ "ConfigRuleName": name }),
        )
        .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "NoSuchRemediationConfigurationException", expected.as_str()),
            "case {case:?}: expected the remediation-configuration lookup's own refusal, got \
             {status} {code} with {message:?}"
        );
    }
}

#[tokio::test]
async fn a_remediation_configuration_is_found_by_the_value_that_created_it() {
    for name in admitted_names() {
        let case = format!("a configuration created for {name:?}");
        let emulator = Emulator::new();
        with_recorder_and_channel(&emulator).await;
        emulator.ok("PutConfigRule", &managed_rule(&name)).await;
        emulator
            .ok(
                "PutRemediationConfigurations",
                &json!({ "RemediationConfigurations": [configuration_for(&name)] }),
            )
            .await;

        // The read reports the configuration under the value that created it, unrewritten.
        let described = emulator
            .ok(
                "DescribeRemediationConfigurations",
                &json!({ "ConfigRuleNames": [&name] }),
            )
            .await;
        assert_eq!(
            described["RemediationConfigurations"][0]["ConfigRuleName"].as_str(),
            Some(name.as_str()),
            "case {case:?}: expected the configuration to be reported under the name as sent, \
             got {described}"
        );

        // A delete naming the value with its padding removed names a configuration this
        // account does not hold, so it finds nothing — which is what pins that the value is
        // the key rather than some reading of it. Only the padded rows differ from their
        // own trimmed form, so the rest skip this.
        if name.trim() != name {
            let trimmed = name.trim().to_string();
            let expected = format!("No RemediationConfiguration for rule {trimmed} exists");
            let (status, code, message) = refusal(
                &emulator,
                "DeleteRemediationConfiguration",
                &json!({ "ConfigRuleName": &trimmed }),
            )
            .await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (
                    400,
                    "NoSuchRemediationConfigurationException",
                    expected.as_str()
                ),
                "case {case:?}: expected the trimmed value to name no configuration, got \
                 {status} {code} with {message:?}"
            );
        }

        // The value as sent deletes it, and the read records that it is gone.
        emulator
            .ok(
                "DeleteRemediationConfiguration",
                &json!({ "ConfigRuleName": &name }),
            )
            .await;
        let after = emulator
            .ok(
                "DescribeRemediationConfigurations",
                &json!({ "ConfigRuleNames": [&name] }),
            )
            .await;
        let left = after["RemediationConfigurations"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            left, 0,
            "case {case:?}: expected the delete to take the configuration away, got {after}"
        );
    }
}
