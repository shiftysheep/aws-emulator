// SPDX-License-Identifier: CC0-1.0

//! What the CONFIGURATION a managed-rule-group statement carries has to satisfy: which
//! groups cannot be run without one, and what the settings of the one each group
//! declares have to say.
//!
//! `ManagedRuleGroupStatement$ManagedRuleGroupConfigs` is "additional information
//! that's used by a managed rule group. Many managed rule groups don't require this.
//! The rule groups used for intelligent threat mitigation require additional
//! configuration"
//! (`smithy_query(query="shape",shape="ManagedRuleGroupStatement")`), and each such
//! group names its own member of a `ManagedRuleGroupConfig`. So the member is optional
//! in the model and required by the GROUP the statement runs, which is a judgement no
//! member constraint can make — it is made here, over one statement, beside the other
//! judgements one statement earns from its own settings
//! ([`statement_settings_refusal`]).
//!
//! Every refusal here is the modelled `WAFInvalidParameterException` (client, HTTP
//! 400) carrying [`FIELD_MANAGED_RULE_GROUP_CONFIG`] as its `Field` — the
//! `ParameterExceptionField` value naming the setting at fault — with `Parameter`
//! either the statement's own shape name, where the configuration is absent
//! altogether and there is no value to echo, or the statement as the request wrote it
//! ([`rendered_managed_rule_group_statement`]), where one of its settings is the
//! problem.

use super::*;
use crate::ops::types::{ClientSideAction, ManagedRuleGroupConfig, ManagedRuleGroupStatement};

/// The `ParameterExceptionField` value naming a managed rule group's own configuration
/// (`MANAGED_RULE_GROUP_CONFIG`, as
/// `smithy_query(query="shape",shape="ParameterExceptionField")` spells it). See
/// [`FIELD_RESOURCE_ARN`].
pub const FIELD_MANAGED_RULE_GROUP_CONFIG: &str = "MANAGED_RULE_GROUP_CONFIG";

/// The shape name a refusal about a managed-rule-group statement carries in
/// `Parameter` where there is no value of the statement to echo: the statement at
/// fault, as the model names it.
pub const PARAMETER_MANAGED_RULE_GROUP_STATEMENT: &str = "ManagedRuleGroupStatement";

/// The `ErrorReason` WAF carries when a parameter leaves out a member the GROUP it
/// names cannot be run without, as the recorded WAF responses word it: the token for
/// the condition, not a sentence about it.
///
/// WAF words some reasons as a sentence and some as the token for the condition (see
/// [`EXACTLY_ONE_CONDITION_REQUIRED_REASON`], the other token of this service); this
/// class is one of the token ones. The `Field` member names the setting that is
/// missing and `Parameter` the parameter that left it out, so the reason says only
/// what was required.
pub const REQUIRED_FIELD_MISSING_CONDITION_REASON: &str = "REQUIRED_FIELD_MISSING";

/// The managed rule group a `ManagedRuleGroupConfig` member configures, as the pair of
/// the group's `Name` and whether one entry of the list names that member.
struct GroupConfiguration {
    /// The `ManagedRuleGroupStatement$Name` of the group.
    group: &'static str,
    /// `true` when this entry carries the configuration member that group declares.
    configured: fn(&ManagedRuleGroupConfig) -> bool,
}

/// The managed rule groups a statement cannot RUN without naming their own
/// `ManagedRuleGroupConfig` member, and the member each one requires.
///
/// Each of these groups' configuration objects carries the criteria the group inspects
/// BY, with nothing for WAF to fall back on: the account creation fraud prevention
/// group's is "the registration and sign-up pages of your application and the
/// locations in the account creation request payload" (every member of
/// `AWSManagedRulesACFPRuleSet` that names one is `@required`), and the anti-DDoS
/// group's is "the specification to use to indicate whether a request can handle a
/// silent browser challenge" (`AWSManagedRulesAntiDDoSRuleSet$ClientSideActionConfig`
/// is `@required`). A statement that runs one of them and names no such entry asks for
/// an inspection WAF has no criteria for, so the save is refused rather than stored
/// and the pricing refused rather than quoted.
///
/// One row per group whose configuration is required, so a group whose own recorded
/// behaviour requires one belongs here beside them.
///
/// The other groups whose configuration object this model declares — the account takeover
/// prevention, Bot Control and AI security rule sets — are NOT rows: no recorded WAF
/// response refuses a statement that runs one of them without its entry, and this emulator
/// serves such a statement rather than inventing a refusal for it. This table is the one
/// place a group joins the rule once a recorded response shows WAF making it.
const GROUPS_REQUIRING_CONFIGURATION: &[GroupConfiguration] = &[
    GroupConfiguration {
        group: "AWSManagedRulesACFPRuleSet",
        configured: |config| config.aws_managed_rules_acfp_rule_set.is_some(),
    },
    GroupConfiguration {
        group: "AWSManagedRulesAntiDDoSRuleSet",
        configured: |config| config.aws_managed_rules_anti_d_do_s_rule_set.is_some(),
    },
];

/// The `UsageOfAction` under which the anti-DDoS group's two challenge rules are
/// evaluated (`smithy_query(query="shape",shape="UsageOfAction")` declares `ENABLED`
/// and `DISABLED`).
pub const USAGE_OF_ACTION_ENABLED: &str = "ENABLED";

/// The most `ClientSideAction$ExemptUriRegularExpressions` entries a client-side action
/// may carry while its usage is enabled: "if required, you can provide between 1 and 5
/// regex objects in the array of settings"
/// (`smithy_query(query="doc",shape="ClientSideAction",member="ExemptUriRegularExpressions")`).
pub const MAX_EXEMPT_URI_REGULAR_EXPRESSIONS: usize = 5;

/// The `ErrorReason` WAF carries when a client-side action whose usage is ENABLED names
/// no exempt URI expression at all: the rule the request broke, as WAF states it.
///
/// Entirely fixed text — the setting at fault is in `Field` and the statement the
/// request wrote is in `Parameter`, so the reason states the requirement alone. It is
/// the requirement the member documents: "this setting is required if `UsageOfAction`
/// is set to `ENABLED`".
pub const EXEMPT_URI_REGEX_REQUIRED_REASON: &str =
    "AWSManagedRulesAntiDDoSRuleSet managed rule group config must have at least one \
     RegularExpression in ExemptUriRegularExpressions if UsageOfAction for Challenge is \
     ENABLED";

/// The `ErrorReason` WAF carries when such an action names more of them than the member
/// admits ([`MAX_EXEMPT_URI_REGULAR_EXPRESSIONS`]): the same rule's ceiling, worded the
/// same way and equally fixed.
pub const EXEMPT_URI_REGEX_CEILING_REASON: &str =
    "AWSManagedRulesAntiDDoSRuleSet managed rule group config must have less than or equal \
     to five RegularExpressions in ExemptUriRegularExpressions if UsageOfAction for \
     Challenge is ENABLED";

/// A `ClientSideAction` as a refusal echoes one, member by member in the order the
/// model declares them.
fn rendered_client_side_action(action: &ClientSideAction) -> String {
    let exempt = action.exempt_uri_regular_expressions.as_deref().map(|list| {
        rendered_list(
            &list
                .iter()
                .map(|expression| {
                    rendered_structure(
                        "Regex",
                        &[("RegexString", expression.regex_string.clone())],
                    )
                })
                .collect::<Vec<String>>(),
        )
    });
    rendered_structure(
        "ClientSideAction",
        &[
            ("UsageOfAction", Some(action.usage_of_action.clone())),
            ("Sensitivity", action.sensitivity.clone()),
            ("ExemptUriRegularExpressions", exempt),
        ],
    )
}

/// One `ManagedRuleGroupConfig` as a refusal echoes one, member by member in the order
/// the model declares them.
///
/// The configuration of a group whose settings this service judges is expanded through
/// its own members; one it does not judge is named by the shape it is, because the
/// refusals here are never about it and a configuration object nests arbitrarily deep.
fn rendered_managed_rule_group_config(config: &ManagedRuleGroupConfig) -> String {
    let anti_ddos = config
        .aws_managed_rules_anti_d_do_s_rule_set
        .as_ref()
        .map(|anti_ddos| {
            let challenge =
                rendered_client_side_action(&anti_ddos.client_side_action_config.challenge);
            rendered_structure(
                "AWSManagedRulesAntiDDoSRuleSet",
                &[
                    (
                        "ClientSideActionConfig",
                        Some(rendered_structure(
                            "ClientSideActionConfig",
                            &[("Challenge", Some(challenge))],
                        )),
                    ),
                    ("SensitivityToBlock", anti_ddos.sensitivity_to_block.clone()),
                ],
            )
        });
    rendered_structure(
        "ManagedRuleGroupConfig",
        &[
            ("LoginPath", config.login_path.clone()),
            ("PayloadType", config.payload_type.clone()),
            (
                "UsernameField",
                config
                    .username_field
                    .as_ref()
                    .map(|_| "UsernameField".to_string()),
            ),
            (
                "PasswordField",
                config
                    .password_field
                    .as_ref()
                    .map(|_| "PasswordField".to_string()),
            ),
            (
                "AWSManagedRulesBotControlRuleSet",
                config
                    .aws_managed_rules_bot_control_rule_set
                    .as_ref()
                    .map(|_| "AWSManagedRulesBotControlRuleSet".to_string()),
            ),
            (
                "AWSManagedRulesATPRuleSet",
                config
                    .aws_managed_rules_atp_rule_set
                    .as_ref()
                    .map(|_| "AWSManagedRulesATPRuleSet".to_string()),
            ),
            (
                "AWSManagedRulesACFPRuleSet",
                config
                    .aws_managed_rules_acfp_rule_set
                    .as_ref()
                    .map(|_| "AWSManagedRulesACFPRuleSet".to_string()),
            ),
            ("AWSManagedRulesAntiDDoSRuleSet", anti_ddos),
            (
                "AWSManagedRulesAISecurityRuleSet",
                config
                    .aws_managed_rules_ai_security_rule_set
                    .as_ref()
                    .map(|_| "AWSManagedRulesAISecurityRuleSet".to_string()),
            ),
        ],
    )
}

/// The `ManagedRuleGroupStatement` the request wrote, as a refusal about one of its
/// settings echoes it: the shape name and every member the model declares, in the
/// model's order, with a member the request left out rendered as
/// [`ABSENT_VALUE_RENDERING`] ([`rendered_structure`]).
///
/// Every value in it comes from the request and nothing from the store. A member whose
/// value is a nested rule-statement TREE — the statement's own scope-down, and the
/// actions an override puts in the place of a group rule's own — is named by the shape
/// it is rather than expanded: that tree nests to the depth
/// [`MAX_STATEMENT_NESTING_DEPTH`] allows and no refusal of this module is about it, so
/// expanding it would size a response by the request.
pub fn rendered_managed_rule_group_statement(statement: &ManagedRuleGroupStatement) -> String {
    let excluded = statement.excluded_rules.as_deref().map(|rules| {
        rendered_list(
            &rules
                .iter()
                .map(|rule| {
                    rendered_structure("ExcludedRule", &[("Name", Some(rule.name.clone()))])
                })
                .collect::<Vec<String>>(),
        )
    });
    let configs = statement.managed_rule_group_configs.as_deref().map(|list| {
        rendered_list(
            &list
                .iter()
                .map(rendered_managed_rule_group_config)
                .collect::<Vec<String>>(),
        )
    });
    let overrides = statement.rule_action_overrides.as_deref().map(|list| {
        rendered_list(
            &list
                .iter()
                .map(|carried| {
                    rendered_structure(
                        "RuleActionOverride",
                        &[
                            ("Name", Some(carried.name.clone())),
                            ("ActionToUse", Some("RuleAction".to_string())),
                        ],
                    )
                })
                .collect::<Vec<String>>(),
        )
    });
    rendered_structure(
        PARAMETER_MANAGED_RULE_GROUP_STATEMENT,
        &[
            ("VendorName", Some(statement.vendor_name.clone())),
            ("Name", Some(statement.name.clone())),
            ("Version", statement.version.clone()),
            ("ExcludedRules", excluded),
            (
                "ScopeDownStatement",
                statement
                    .scope_down_statement
                    .as_ref()
                    .map(|_| "Statement".to_string()),
            ),
            ("ManagedRuleGroupConfigs", configs),
            ("RuleActionOverrides", overrides),
        ],
    )
}

/// The refusal a managed-rule-group statement earns from the CONFIGURATION it carries,
/// or `None` when the group it runs is configured the way that group requires.
///
/// Two judgements, in this order:
///
/// * the group the statement RUNS has to be named by a configuration entry of its own
///   where it declares one ([`GROUPS_REQUIRING_CONFIGURATION`]). There is no value to
///   echo for a configuration that is absent, so `Parameter` is the statement's own
///   shape name and `Reason` the token for the condition
///   ([`REQUIRED_FIELD_MISSING_CONDITION_REASON`]).
/// * a `ClientSideAction` whose `UsageOfAction` is `ENABLED` has to carry between one
///   and [`MAX_EXEMPT_URI_REGULAR_EXPRESSIONS`] exempt URI expressions — "this setting
///   is required if `UsageOfAction` is set to `ENABLED`. If required, you can provide
///   between 1 and 5 regex objects in the array of settings"
///   (`ClientSideAction$ExemptUriRegularExpressions`) — because with usage enabled
///   those expressions are what tells WAF which requests cannot take a silent challenge.
///   With usage `DISABLED` "none of the other `ClientSideAction` settings have any
///   effect" (`UsageOfAction`'s own doc), so neither bound is judged. `Parameter` is the
///   statement as the request wrote it, which is where the setting at fault is.
///
/// A vendor other than the one that publishes these groups names a group of its own
/// whose configuration this service knows nothing about, so the requirement is read
/// under that vendor alone ([`AWS_MANAGED_RULE_GROUP_VENDOR`]); the anti-DDoS settings
/// are judged wherever they are written, because the configuration member itself is the
/// model's.
pub fn managed_rule_group_configuration_refusal(
    statement: &ManagedRuleGroupStatement,
) -> Option<WAFInvalidParameterException> {
    let configs = statement
        .managed_rule_group_configs
        .as_deref()
        .unwrap_or_default();
    if statement.vendor_name == AWS_MANAGED_RULE_GROUP_VENDOR
        && GROUPS_REQUIRING_CONFIGURATION
            .iter()
            .filter(|required| required.group == statement.name)
            .any(|required| !configs.iter().any(|config| (required.configured)(config)))
    {
        return Some(invalid_parameter_exception(
            FIELD_MANAGED_RULE_GROUP_CONFIG,
            PARAMETER_MANAGED_RULE_GROUP_STATEMENT,
            REQUIRED_FIELD_MISSING_CONDITION_REASON,
        ));
    }
    let reason = configs
        .iter()
        .filter_map(|config| config.aws_managed_rules_anti_d_do_s_rule_set.as_ref())
        .map(|anti_ddos| &anti_ddos.client_side_action_config.challenge)
        .filter(|challenge| challenge.usage_of_action == USAGE_OF_ACTION_ENABLED)
        .find_map(|challenge| {
            let exempt = challenge
                .exempt_uri_regular_expressions
                .as_deref()
                .unwrap_or_default();
            if exempt.is_empty() {
                return Some(EXEMPT_URI_REGEX_REQUIRED_REASON);
            }
            (exempt.len() > MAX_EXEMPT_URI_REGULAR_EXPRESSIONS)
                .then_some(EXEMPT_URI_REGEX_CEILING_REASON)
        })?;
    // The echo is quoted under the one ceiling every refusal of this service quotes a
    // caller-supplied value under, because neither the configuration list nor the exempt
    // expressions carry a modelled `@length`: no message is sized by the request.
    let echoed = ::service_common::validation::quoted_echo(
        &rendered_managed_rule_group_statement(statement),
    )
    .into_owned();
    Some(invalid_parameter_exception(
        FIELD_MANAGED_RULE_GROUP_CONFIG,
        &echoed,
        reason,
    ))
}
