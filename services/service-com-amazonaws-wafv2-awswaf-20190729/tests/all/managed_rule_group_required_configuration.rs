// SPDX-License-Identifier: CC0-1.0

//! What a `ManagedRuleGroupStatement` has to say about the GROUP it runs, end to end over
//! the wire.
//!
//! The rules this suite pins, each over a TABLE spanning its class rather than over the
//! one request that exposed it:
//!
//! 1. "Many managed rule groups don't require this. The rule groups used for intelligent
//!    threat mitigation require additional configuration"
//!    (`smithy_query(query="shape",shape="ManagedRuleGroupStatement")`, member
//!    `ManagedRuleGroupConfigs`): a statement that runs a group whose own configuration
//!    object states the criteria the group inspects BY — with nothing for WAF to fall
//!    back on — and carries no entry for that group is refused with
//!    `WAFInvalidParameterException` (HTTP 400) naming the configuration as the `Field`,
//!    the statement's own shape name as the `Parameter` (there is no value to echo for a
//!    configuration that is absent) and the token for the condition as the `Reason`. The
//!    same statement WITH its entry is accepted, and a group that runs without one is
//!    accepted without it.
//! 2. `ClientSideAction$ExemptUriRegularExpressions` is "required if `UsageOfAction` is
//!    set to `ENABLED`. If required, you can provide between 1 and 5 regex objects in the
//!    array of settings"
//!    (`smithy_query(query="doc",shape="ClientSideAction",member="ExemptUriRegularExpressions")`),
//!    so with usage enabled a configuration naming none, and one naming more than five, is
//!    refused with the rule it broke as the `Reason` and the statement the request wrote as
//!    the `Parameter`. With usage `DISABLED` "none of the other `ClientSideAction` settings
//!    have any effect" (`UsageOfAction`'s own doc), so neither bound is judged there.
//!
//! The operations are the three that take a rule list carrying a
//! `ManagedRuleGroupStatement` — `CreateWebACL` and `UpdateWebACL`, which save one, and
//! `CheckCapacity`, which prices one; a rule group cannot carry such a statement at all
//! (`crate::managed_products` pins that), so its save operations cannot reach the setting.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::ops::types::USAGE_OF_ACTION_VALUES;
use service_com_amazonaws_wafv2_awswaf_20190729::state::MANAGED_RULE_GROUP_CATALOGUE;

use crate::managed_rule_groups::required_group_configs;
use crate::web_acl_lifecycle::{visibility, Waf};

/// The namespace these calls are made in: a scope is only the namespace a call is made in
/// and these judgements are about one statement's own settings.
const SCOPE: &str = "REGIONAL";

/// The vendor that publishes the catalogue this service answers for
/// (`ManagedRuleGroupStatement$VendorName`).
const VENDOR: &str = "AWS";

/// The error code every refusal below carries.
const INVALID_PARAMETER: &str = "WAFInvalidParameterException";

/// The `ParameterExceptionField` value naming a managed rule group's own configuration
/// (`smithy_query(query="shape",shape="ParameterExceptionField")` lists
/// `MANAGED_RULE_GROUP_CONFIG` among its values). Written out here rather than imported,
/// so the table does not restate the code under test.
const FIELD_MANAGED_RULE_GROUP_CONFIG: &str = "MANAGED_RULE_GROUP_CONFIG";

/// The `Parameter` a refusal carries where the configuration is absent altogether: the
/// statement at fault, as the model names it.
const PARAMETER_STATEMENT: &str = "ManagedRuleGroupStatement";

/// The `ErrorReason` WAF carries when a parameter leaves out a member the group it names
/// cannot be run without: the token for the condition.
const REQUIRED_FIELD_MISSING: &str = "REQUIRED_FIELD_MISSING";

/// The `ErrorReason` for a client-side action with usage enabled and no exempt URI
/// expression at all.
const AT_LEAST_ONE_REGEX: &str = "AWSManagedRulesAntiDDoSRuleSet managed rule group config \
     must have at least one RegularExpression in ExemptUriRegularExpressions if \
     UsageOfAction for Challenge is ENABLED";

/// The `ErrorReason` for one with more of them than the member admits. See
/// [`AT_LEAST_ONE_REGEX`].
const AT_MOST_FIVE_REGEXES: &str = "AWSManagedRulesAntiDDoSRuleSet managed rule group config \
     must have less than or equal to five RegularExpressions in ExemptUriRegularExpressions \
     if UsageOfAction for Challenge is ENABLED";

/// The anti-DDoS group, whose client-side action rule 2 is about.
const ANTI_DDOS: &str = "AWSManagedRulesAntiDDoSRuleSet";

/// The account-creation-fraud-prevention group, the other one whose configuration its
/// statement cannot leave out.
const ACFP: &str = "AWSManagedRulesACFPRuleSet";

/// The error body's message member, whichever casing the shape models.
fn error_message(body: &Value) -> &str {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// A rule that RUNS a rule group: such a rule carries `OverrideAction` rather than
/// `Action` — "you can only use this for rule statements that reference a rule group, like
/// `RuleGroupReferenceStatement` and `ManagedRuleGroupStatement`" (`OverrideAction`'s own
/// doc) — and a `ManagedRuleGroupStatement` is well placed only as a rule's own top-level
/// statement in a web ACL (its own doc), so this is the one placement it has.
fn group_rule(statement: Value) -> Value {
    json!([{
        "Name": "managed",
        "Priority": 0,
        "Statement": statement,
        "OverrideAction": { "None": {} },
        "VisibilityConfig": visibility("managed"),
    }])
}

/// A `ManagedRuleGroupStatement` naming `group`, carrying `configs` where the row supplies
/// them.
fn statement(group: &str, configs: Option<Value>) -> Value {
    let mut statement = json!({
        "ManagedRuleGroupStatement": { "VendorName": VENDOR, "Name": group }
    });
    if let Some(configs) = configs {
        statement["ManagedRuleGroupStatement"]["ManagedRuleGroupConfigs"] = configs;
    }
    statement
}

/// Drive `rules` through each of the three operations that take a rule list carrying such
/// a statement, and answer each operation's parsed body with its status.
///
/// `UpdateWebACL` is driven against a web ACL this call creates with no rules at all, so
/// the only difference between the create row and the update row is which operation made
/// the judgement.
async fn through_every_operation(
    waf: &Waf,
    name: &str,
    rules: &Value,
) -> Vec<(&'static str, (u16, Value))> {
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": format!("{name}-host"),
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "Rules": [],
            }),
        )
        .await;
    let id = created["Summary"]["Id"].as_str().expect("Summary.Id");
    let lock = created["Summary"]["LockToken"]
        .as_str()
        .expect("Summary.LockToken");

    let mut answered = Vec::new();
    answered.push((
        "CheckCapacity",
        waf.call(
            "CheckCapacity",
            json!({ "Scope": SCOPE, "Rules": rules.clone() }),
        )
        .await,
    ));
    answered.push((
        "CreateWebACL",
        waf.call(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "Rules": rules.clone(),
            }),
        )
        .await,
    ));
    answered.push((
        "UpdateWebACL",
        waf.call(
            "UpdateWebACL",
            json!({
                "Name": format!("{name}-host"),
                "Scope": SCOPE,
                "Id": id,
                "LockToken": lock,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "Rules": rules.clone(),
            }),
        )
        .await,
    ));
    answered
}

/// Rule 1: the groups whose configuration their statement cannot leave out are refused
/// without it, by every operation that takes such a statement — and the groups that run
/// without one are accepted without one.
///
/// The table is the WHOLE published catalogue
/// (`service_…::state::MANAGED_RULE_GROUP_CATALOGUE`), one row per group, so the rule is
/// stated over which groups require a configuration rather than over the two the recorded
/// requests named.
#[tokio::test]
async fn a_group_that_requires_its_own_configuration_is_refused_without_one() {
    for (index, group) in MANAGED_RULE_GROUP_CATALOGUE.iter().enumerate() {
        let waf = Waf::new();
        let required = required_group_configs(group.vendor_name, group.name);
        let name = format!("required-config-{index}");
        let rules = group_rule(statement(group.name, None));
        for (operation, (status, body)) in through_every_operation(&waf, &name, &rules).await {
            let case = format!("{operation} running {} with no configuration", group.name);
            if required.is_none() {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a group that runs without a configuration must be \
                     accepted without one, got status {status} and body {body}"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?}: expected the configuration refusal, got status {status} and \
                 body {body}"
            );
            assert_eq!(
                (
                    body["__type"].as_str().unwrap_or_default().rsplit('#').next(),
                    body["Field"].as_str(),
                    body["Parameter"].as_str(),
                    body["Reason"].as_str(),
                ),
                (
                    Some(INVALID_PARAMETER),
                    Some(FIELD_MANAGED_RULE_GROUP_CONFIG),
                    Some(PARAMETER_STATEMENT),
                    Some(REQUIRED_FIELD_MISSING),
                ),
                "case {case:?}: the refusal must name the configuration, the statement and \
                 the condition, got {body}"
            );
            assert_eq!(
                error_message(&body),
                format!(
                    "Error reason: {REQUIRED_FIELD_MISSING}, field: \
                     {FIELD_MANAGED_RULE_GROUP_CONFIG}, parameter: {PARAMETER_STATEMENT}"
                ),
                "case {case:?}: the message must read the way WAF composes it, got {body}"
            );
        }

        // The contrast row: the SAME statement carrying the entry that group requires is
        // accepted by every one of the three, so the difference is the configuration alone.
        let Some(required) = required else { continue };
        let waf = Waf::new();
        let name = format!("with-config-{index}");
        let rules = group_rule(statement(group.name, Some(required)));
        for (operation, (status, body)) in through_every_operation(&waf, &name, &rules).await {
            assert_eq!(
                status, 200,
                "case {operation:?} running {} with its configuration: expected the call to \
                 be served, got status {status} and body {body}",
                group.name
            );
        }
    }
}

/// One `Regex` entry, as the member carries them.
fn regexes(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "RegexString": format!("^/exempt/{index}") }))
            .collect(),
    )
}

/// The anti-DDoS configuration whose challenge is configured with `usage` and `count`
/// exempt URI expressions — `None` for a configuration that names the member not at all.
fn anti_ddos_configs(usage: &str, count: Option<usize>) -> Value {
    let mut challenge = json!({ "UsageOfAction": usage });
    if let Some(count) = count {
        challenge["ExemptUriRegularExpressions"] = regexes(count);
    }
    json!([{
        "AWSManagedRulesAntiDDoSRuleSet": {
            "ClientSideActionConfig": { "Challenge": challenge }
        }
    }])
}

/// The statement the refusal echoes, rendered member by member the way WAF renders a
/// structure in a message: the shape name, every member the model declares in the model's
/// order, lowerCamel names and `null` for the members the request left out.
///
/// Written out here rather than imported, so this suite pins the rendering and not merely
/// its reuse.
fn rendered_statement(usage: &str, count: Option<usize>) -> String {
    let exempt = match count {
        None => "null".to_string(),
        Some(count) => format!(
            "[{}]",
            (0..count)
                .map(|index| format!("Regex(regexString=^/exempt/{index})"))
                .collect::<Vec<String>>()
                .join(", ")
        ),
    };
    format!(
        "ManagedRuleGroupStatement(vendorName={VENDOR}, name={ANTI_DDOS}, version=null, \
         excludedRules=null, scopeDownStatement=null, \
         managedRuleGroupConfigs=[ManagedRuleGroupConfig(loginPath=null, payloadType=null, \
         usernameField=null, passwordField=null, aWSManagedRulesBotControlRuleSet=null, \
         aWSManagedRulesATPRuleSet=null, aWSManagedRulesACFPRuleSet=null, \
         aWSManagedRulesAntiDDoSRuleSet=AWSManagedRulesAntiDDoSRuleSet(\
         clientSideActionConfig=ClientSideActionConfig(challenge=ClientSideAction(\
         usageOfAction={usage}, sensitivity=null, exemptUriRegularExpressions={exempt})), \
         sensitivityToBlock=null), aWSManagedRulesAISecurityRuleSet=null)], \
         ruleActionOverrides=null)"
    )
}

/// Rule 2: with the challenge ENABLED the exempt URI expressions are required and capped
/// at five; with it DISABLED neither bound is judged.
///
/// The rows differ along the COUNT of expressions — none at all, the member present and
/// empty, one, five, six and ten — crossed with every value `UsageOfAction` declares
/// (`smithy_query(query="shape",shape="UsageOfAction")`), so the rule turns on the pair
/// and not on one count or one usage.
#[tokio::test]
async fn the_anti_ddos_client_side_action_is_judged_against_its_usage() {
    // (the case, the expressions the configuration carries, the reason an ENABLED usage
    // earns for that count — `None` where the count is one it accepts)
    let counts: &[(&str, Option<usize>, Option<&str>)] = &[
        ("no expressions at all", None, Some(AT_LEAST_ONE_REGEX)),
        (
            "the member present and empty",
            Some(0),
            Some(AT_LEAST_ONE_REGEX),
        ),
        ("one expression", Some(1), None),
        ("five expressions, the published ceiling", Some(5), None),
        ("a sixth expression", Some(6), Some(AT_MOST_FIVE_REGEXES)),
        ("ten expressions", Some(10), Some(AT_MOST_FIVE_REGEXES)),
    ];

    let mut index = 0;
    for usage in USAGE_OF_ACTION_VALUES {
        for (case, count, enabled_reason) in counts {
            let waf = Waf::new();
            let name = format!("anti-ddos-{index}");
            index += 1;
            let rules = group_rule(statement(
                ANTI_DDOS,
                Some(anti_ddos_configs(usage, *count)),
            ));
            // The bounds are read only where the usage puts the two challenge rules in
            // force: with usage disabled "none of the other ClientSideAction settings have
            // any effect".
            let expected = if *usage == "ENABLED" {
                *enabled_reason
            } else {
                None
            };
            for (operation, (status, body)) in through_every_operation(&waf, &name, &rules).await {
                let case = format!("{operation} with {usage} and {case}");
                let Some(reason) = expected else {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: expected the call to be served, got status {status} \
                         and body {body}"
                    );
                    continue;
                };
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the client-side-action refusal, got status \
                     {status} and body {body}"
                );
                assert_eq!(
                    (
                        body["__type"].as_str().unwrap_or_default().rsplit('#').next(),
                        body["Field"].as_str(),
                        body["Reason"].as_str(),
                    ),
                    (
                        Some(INVALID_PARAMETER),
                        Some(FIELD_MANAGED_RULE_GROUP_CONFIG),
                        Some(reason),
                    ),
                    "case {case:?}: the refusal must name the configuration and the rule it \
                     broke, got {body}"
                );
                let rendering = rendered_statement(usage, *count);
                assert_eq!(
                    body["Parameter"].as_str(),
                    Some(rendering.as_str()),
                    "case {case:?}: the refusal must echo the statement the request wrote, \
                     got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    format!(
                        "Error reason: {reason}, field: {FIELD_MANAGED_RULE_GROUP_CONFIG}, \
                         parameter: {rendering}"
                    ),
                    "case {case:?}: the message must read the way WAF composes it, got {body}"
                );
            }
        }
    }
}

/// A refused save leaves nothing behind: no web ACL is listed under the name the refused
/// create asked for, and the host web ACL a refused update addressed keeps its own rules
/// and its own lock token.
#[tokio::test]
async fn a_refused_configuration_stores_nothing() {
    let waf = Waf::new();
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": "config-host",
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility("config-host"),
                "Rules": [],
            }),
        )
        .await;
    let id = created["Summary"]["Id"].as_str().expect("Summary.Id").to_string();
    let lock = created["Summary"]["LockToken"]
        .as_str()
        .expect("Summary.LockToken")
        .to_string();

    for (case, group, configs) in [
        ("the ACFP group with no configuration", ACFP, None),
        (
            "the anti-DDoS group with challenges enabled and no exempt expression",
            ANTI_DDOS,
            Some(anti_ddos_configs("ENABLED", None)),
        ),
    ] {
        let rules = group_rule(statement(group, configs));
        waf.refused(
            "CreateWebACL",
            json!({
                "Name": "refused-acl",
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility("refused-acl"),
                "Rules": rules.clone(),
            }),
            INVALID_PARAMETER,
            case,
        )
        .await;
        let listed = waf.ok("ListWebACLs", json!({ "Scope": SCOPE })).await;
        assert!(
            !listed.to_string().contains("refused-acl"),
            "case {case:?}: a refused create must leave no web ACL behind, got {listed}"
        );

        let body = waf
            .refused(
                "UpdateWebACL",
                json!({
                    "Name": "config-host",
                    "Scope": SCOPE,
                    "Id": &id,
                    "LockToken": &lock,
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": visibility("config-host"),
                    "Rules": rules,
                }),
                INVALID_PARAMETER,
                case,
            )
            .await;
        assert!(
            body["NextLockToken"].is_null(),
            "case {case:?}: a refusal must carry no NextLockToken, got {body}"
        );
        let got = waf
            .ok(
                "GetWebACL",
                json!({ "Name": "config-host", "Scope": SCOPE, "Id": &id }),
            )
            .await;
        assert_eq!(
            got["WebACL"]["Rules"],
            json!([]),
            "case {case:?}: a refused update must leave the stored rules as they were, got \
             {got}"
        );
        assert_eq!(
            got["LockToken"].as_str(),
            Some(lock.as_str()),
            "case {case:?}: a refused update must not rotate the token, got {got}"
        );
    }
}
