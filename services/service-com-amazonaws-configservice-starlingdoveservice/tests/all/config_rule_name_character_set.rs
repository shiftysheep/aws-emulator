// SPDX-License-Identifier: CC0-1.0

//! What a value naming ONE Config rule has to be WRITTEN with, and what the refusal of a
//! value that is not states — end to end over the wire.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one recorded call:
//!
//! 1. at a member naming one Config rule, outside the remediation surface, the value is held
//!    to the characters Config writes rule names with (`[A-Za-z0-9_-]+`): a value outside that
//!    set is refused as a malformed REQUEST — 400 `ValidationException`, the one clause naming
//!    the position the value was carried at, quoting the value as sent and advertising that
//!    set — and never reaches the lookup, so it is never reported as a rule that is not there;
//! 2. the same holds at a rule name carried inside a request FILTER, where the clause names
//!    the filter position;
//! 3. a value that set ADMITS reaches the lookup, so it is answered by the operation's own
//!    resolution of the name and earns no character clause;
//! 4. a value the set admits that breaks a requirement the MODEL declares as well as the
//!    character rule is stated against each requirement it broke, one clause each, in the
//!    envelope that counts them;
//! 5. the REMEDIATION surface states the shape's own non-blank pattern instead, in the
//!    whole-value spelling AWS publishes for it — which is why rule 1 is a property of the
//!    operation rather than of the shape.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds — reusing the `Emulator`
//! harness `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};

use crate::aggregate_config_rule_compliance_summary::{put_whole_account_aggregator, AGGREGATOR};
use crate::config_setup_and_rule_loop::Emulator;

/// The characters Config writes a rule name with, as the refusal advertises them. Written out
/// here rather than read from the crate's own constant so this suite PINS the expression.
const CHARACTER_SET: &str = "[A-Za-z0-9_-]+";

/// The expression the REMEDIATION surface advertises for the same shape instead: the
/// whole-value spelling of the `@pattern` the model declares on it
/// (`smithy_query(query="shape", shape="ConfigRuleName")` gives `@length(1, 128)` and
/// `@pattern("\\S")`).
const NON_BLANK_EXPRESSION: &str = r".*\S.*";

/// The one `ComplianceResourceType` an external evaluation may name
/// (`ExternalEvaluation$ComplianceResourceType`: "Config accepts `AWS::::Account` resource
/// type"), so a delivery below is refused for the NAME it carries and nothing else.
const ACCOUNT: &str = "AWS::::Account";

/// The status, error code and message of a refused call.
async fn refusal(emulator: &Emulator, operation: &str, body: &Value) -> (u16, String, String) {
    let (status, parsed) = emulator.call(operation, body).await;
    let code = parsed["__type"]
        .as_str()
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"));
    let message = parsed
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string();
    (status, code, message)
}

/// One request per POSITION this service carries a value naming ONE Config rule at, outside
/// the remediation surface: the three operations whose `ConfigRuleName` member targets the
/// rule-name shape directly (`smithy_query(query="operation",
/// operation="DeleteConfigRule,GetCustomRulePolicy,PutExternalEvaluation")`) and the rule-name
/// member of the aggregate-compliance FILTER (`smithy_query(query="shape",
/// shape="ConfigRuleComplianceFilters")`, whose `ConfigRuleName` targets the same shape).
///
/// Each row carries the position as the refusal spells it, so one table states both which
/// operations the rule holds for and where in each request the value sat.
fn positions_naming_a_rule(name: &str) -> Vec<(&'static str, Value, &'static str)> {
    vec![
        (
            "DeleteConfigRule",
            json!({ "ConfigRuleName": name }),
            "configRuleName",
        ),
        (
            "GetCustomRulePolicy",
            json!({ "ConfigRuleName": name }),
            "configRuleName",
        ),
        (
            "PutExternalEvaluation",
            json!({
                "ConfigRuleName": name,
                "ExternalEvaluation": {
                    "ComplianceResourceType": ACCOUNT,
                    "ComplianceResourceId": emulator_server::emulator_account_id(),
                    "ComplianceType": "COMPLIANT",
                    "OrderingTimestamp": 1_767_225_600,
                },
            }),
            "configRuleName",
        ),
        (
            "DescribeAggregateComplianceByConfigRules",
            json!({
                "ConfigurationAggregatorName": AGGREGATOR,
                "Filters": { "ConfigRuleName": name },
            }),
            "filters.configRuleName",
        ),
    ]
}

/// The refusal AWS words for `value` at `position` against the character rule.
fn character_clause(value: &str, position: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{position}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {CHARACTER_SET}"
    )
}

#[tokio::test]
async fn a_name_outside_the_character_set_is_a_malformed_request() {
    let emulator = Emulator::new();
    // The aggregator the filter rows name, so the filter's own refusal cannot be the
    // aggregator's absence.
    put_whole_account_aggregator(&emulator).await;

    // Rows differ along HOW the value leaves the set: whitespace alone (one space, several,
    // a tab), an interior space, leading padding, trailing padding, padding on both sides, a
    // dot, a colon, a slash, the ARN of a rule sent where its name belongs, and a non-ASCII
    // letter. Every one of them is non-empty, so the member's modelled length admits it and
    // the character rule is the only requirement it breaks.
    for value in [
        " ",
        "   ",
        "\t",
        "my rule",
        " rule",
        "rule ",
        "  rule  ",
        "norule.dotted",
        "rule:one",
        "rule/one",
        "arn:aws:config:us-west-2:000000000000:config-rule/config-rule-abc123",
        "règle",
    ] {
        for (operation, body, position) in positions_naming_a_rule(value) {
            let case = format!("{operation} carrying {value:?} at {position:?}");
            let (status, code, message) = refusal(&emulator, operation, &body).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "ValidationException", character_clause(value, position).as_str()),
                "case {case:?}: expected the request-validation refusal advertising \
                 {CHARACTER_SET:?}, got {status} {code} with {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_the_character_set_admits_reaches_the_lookup() {
    let emulator = Emulator::new();
    put_whole_account_aggregator(&emulator).await;

    // Rows differ along WHAT the admitted value is written with: lower case, upper case, a
    // digit, the underscore, the hyphen, one character of each kind, and the longest value
    // the member's own `@length` maximum admits (128).
    let longest = "x".repeat(128);
    for value in [
        "rule",
        "RULE1",
        "s3-bucket-versioning-enabled",
        "rule_with_underscores",
        "0",
        "-",
        "_",
        "a-b_c-1",
        longest.as_str(),
    ] {
        for (operation, body, position) in positions_naming_a_rule(value) {
            let case = format!("{operation} carrying {value:?}");
            let (status, parsed) = emulator.call(operation, &body).await;
            let message = parsed
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                !message.contains("regular expression pattern"),
                "case {case:?}: a value the character rule admits earns no character clause, \
                 got {status} with {message:?}"
            );
            // The answer is the operation's own resolution of the name: this account holds
            // no rule under it, which the three reads and writes of one rule report as the
            // rule that is not there, and the FILTER as a page carrying no entry.
            match position {
                "filters.configRuleName" => {
                    assert_eq!(
                        (status, parsed["AggregateComplianceByConfigRules"].clone()),
                        (200, json!([])),
                        "case {case:?}: expected the filter to select no rule, got {status} \
                         with {parsed}"
                    );
                }
                _ => {
                    let expected = format!(
                        "The ConfigRule '{value}' provided in the request is invalid. Please \
                         check the configRule name."
                    );
                    let code = parsed["__type"].as_str().unwrap_or("<no __type>");
                    let code = code.rsplit('#').next().unwrap_or(code);
                    assert_eq!(
                        (status, code, message.as_str()),
                        (400, "NoSuchConfigRuleException", expected.as_str()),
                        "case {case:?}: expected the rule to be reported absent, got {status} \
                         {code} with {message:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_name_is_stated_against_every_requirement_it_broke() {
    let emulator = Emulator::new();
    put_whole_account_aggregator(&emulator).await;

    // An EMPTY value breaks the member's modelled length minimum as well as the character
    // rule, so the envelope counts two errors and states them in the order the member
    // declares them. The rows differ along the position the empty value was carried at: the
    // rule-name member of the filter, and the member a read names one rule by.
    let positions: [(&str, Value, &str); 3] = [
        (
            "DescribeAggregateComplianceByConfigRules",
            json!({
                "ConfigurationAggregatorName": AGGREGATOR,
                "Filters": { "ConfigRuleName": "" },
            }),
            "filters.configRuleName",
        ),
        (
            "GetCustomRulePolicy",
            json!({ "ConfigRuleName": "" }),
            "configRuleName",
        ),
        (
            "DeleteConfigRule",
            json!({ "ConfigRuleName": "" }),
            "configRuleName",
        ),
    ];
    for (operation, body, position) in positions {
        let case = format!("{operation} carrying an empty name at {position:?}");
        let expected = format!(
            "2 validation errors detected: Value '' at '{position}' failed to satisfy \
             constraint: Member must have length greater than or equal to 1; Value '' at \
             '{position}' failed to satisfy constraint: Member must satisfy regular \
             expression pattern: {CHARACTER_SET}"
        );
        let (status, code, message) = refusal(&emulator, operation, &body).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected both clauses in one envelope, got {status} {code} with \
             {message:?}"
        );
    }

    // A value PAST the published length maximum is stated for its length: the bound is a
    // measure of the value the character rule is then read over.
    let past_the_bound = "y".repeat(129);
    let (status, code, message) = refusal(
        &emulator,
        "DeleteConfigRule",
        &json!({ "ConfigRuleName": past_the_bound }),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case \"a name one past the published maximum\": expected the refusal, got {status} \
         {code} with {message:?}"
    );
    assert!(
        message.contains("Member must have length less than or equal to 128"),
        "case \"a name one past the published maximum\": expected the length clause, got \
         {message:?}"
    );
}

#[tokio::test]
async fn the_remediation_surface_states_the_shapes_own_pattern() {
    let emulator = Emulator::new();

    // The contrast that makes the character rule a property of the OPERATION: the remediation
    // surface advertises the shape's own non-blank pattern for a value carrying no
    // non-whitespace character at all. Rows differ along which remediation operation refuses
    // and along the whitespace the value is written with.
    let keys = json!([{ "ResourceType": "AWS::S3::Bucket", "ResourceId": "config-bucket" }]);
    let positions: [(&str, Value); 4] = [
        (
            "DescribeRemediationExecutionStatus",
            json!({ "ConfigRuleName": " " }),
        ),
        (
            "DescribeRemediationExceptions",
            json!({ "ConfigRuleName": "   " }),
        ),
        (
            "PutRemediationExceptions",
            json!({ "ConfigRuleName": " ", "ResourceKeys": keys }),
        ),
        (
            "DeleteRemediationExceptions",
            json!({ "ConfigRuleName": "\t", "ResourceKeys": keys }),
        ),
    ];
    for (operation, body) in positions {
        let value = body["ConfigRuleName"].as_str().unwrap_or_default().to_string();
        let case = format!("{operation} carrying {value:?}");
        let expected = format!(
            "1 validation error detected: Value '{value}' at 'configRuleName' failed to \
             satisfy constraint: Member must satisfy regular expression pattern: \
             {NON_BLANK_EXPRESSION}"
        );
        let (status, code, message) = refusal(&emulator, operation, &body).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected the non-blank expression, got {status} {code} with \
             {message:?}"
        );
    }
}
