// SPDX-License-Identifier: CC0-1.0

//! The RULE TYPES this service publishes — the catalog `ListRuleTypes` reports and the
//! set a stage condition's `RuleDeclaration` may name — with the per-provider detail a
//! `RuleType` carries for each one: the configuration properties a declaration of it
//! fills in, and how many input artifacts the rule reads.
//!
//! Split out of [`super`] so one file holds one concern (and so the module root stays
//! within the project's file-length limit); every name stays re-exported from
//! `crate::state`, which is where the handlers reach it.
//!
//! # Where the entries come from
//!
//! `RuleTypeId$provider` documents a rule's provider as one of "the rules listed in the
//! CodePipeline rule reference", the page it links to, which documents for each rule its
//! provider name and its configuration parameters together with which of them are
//! required and what each one is ([`BuiltInRuleType::configuration_properties`]). The
//! `Commands` rule is the one entry the MODEL itself attests beside that page:
//! `RuleDeclaration$commands` is "[t]he shell commands to run with your commands rule in
//! CodePipeline", and its shell commands are declared on the rule rather than in its
//! configuration, so that entry publishes no configuration property at all.
//!
//! # Which rows are the catalog's own words
//!
//! `RuleConfigurationProperty$description` is "[t]he description of the action configuration
//! property that is displayed to users", and what a row of this table publishes there is the
//! CATALOG's own text for that one parameter:
//!
//! * the explanation the parameter's own provider documents, where it documents one — what
//!   the field accepts or what the rule does with it (both parameters of `LambdaInvoke` and
//!   the four overrides of `CodeBuild` the provider explains are published that way);
//! * the field's LABEL alone, only where the provider documents nothing beyond the label
//!   (`ProjectName` as "Project Name", `TimeZone` as "Time Zone").
//!
//! Never a string composed HERE by reading the parameter's name as words: such a string is
//! this emulator's rendering of the field rather than the text the catalog publishes, and a
//! client that renders or validates a rule declaration from the catalog is then told nothing
//! about what the parameter accepts beyond its own name, which is the one thing it already
//! has.
//!
//! Two entries' text is NOT established: the alarm rule's and the variable check's parameters
//! stand here with their field labels, which a read of the published catalog shows is not what
//! it publishes for them. Those rows are left as they stand rather than filled with prose
//! written here, because prose written here would be the same defect in a longer form — a
//! string the catalog never published. They are to be corrected from a read of the published
//! catalog's own text for those six parameters.
//!
//! # What every entry of this catalog states
//!
//! `RuleOwner` declares the single value `AWS` and the service publishes no operation
//! that registers a rule type, so this table IS the set of rule types in existence: an
//! entry here is what `ListRuleTypes` reports and what a condition's rule may name
//! ([`published_rule_type`]). Three members are therefore the same on every entry:
//!
//! * `key` — `RuleConfigurationProperty$key` ("[w]hether the configuration property is a
//!   key") is false on every row, because no rule reference documents one of these
//!   parameters as a key of the rule's configuration;
//! * `secret` — none of these parameters is a credential the caller hands a provider,
//!   so no value of one is hidden from a read of the pipeline;
//! * `queryable` — `ActionConfigurationProperty$queryable`, the member this one mirrors,
//!   "is used with `PollForJobs`", and no rule is run by a job worker of the caller's
//!   account.
//!
//! `type` is reported by no entry: the rule reference documents what each parameter MEANS
//! rather than which `RuleConfigurationPropertyType` a console is to render it as, and a
//! type stated here would be this emulator's guess at the rendering rather than the
//! service's own.
//!
//! # The deep links an entry publishes, and why they are published AS STORED
//!
//! A rule whose verdict comes from another service's resource acts on a resource with a
//! console page, and `RuleTypeSettings` is where that page is published:
//! `entityUrlTemplate` is "[t]he URL returned to the CodePipeline console that provides a
//! deep link to the resources of the external system" and `executionUrlTemplate` the link
//! to that system's own view of the work the rule ran. Both are TEMPLATES: `{Config:<name>}`
//! names one of the rule's own configuration values (the reference
//! `CreateCustomActionTypeInput$configurationProperties` documents), `{Console}` the console
//! the link opens in and `{Region}` the Region that console is read in.
//!
//! The rule-type listing publishes those templates exactly as this table stores them — every
//! substitution point included — because `ListRuleTypes` reports a CATALOG rather than a link
//! into one rule: the reader of the catalog has no rule to resolve `{Config:<name>}` against,
//! and the service publishes the whole template for it to resolve rather than a half-resolved
//! string. An entry publishes the link its provider publishes, never one composed here: a
//! rule the service evaluates from its own state, and one whose reference page states no
//! console page for what it reads, carry no template at all.
//!
//! `settings` itself is reported by EVERY entry, carrying the links that entry publishes and
//! nothing else — so a rule that publishes none reports an empty structure rather than no
//! member at all. The published catalog is observed to report it that way, and it is what a
//! client reading `ruleTypes[i].settings.entityUrlTemplate` off every entry needs: an entry
//! with no link is an entry whose link members are absent, not one with no settings to read
//! ([`BuiltInRuleType::settings`]).

use crate::ops::types::{
    ActionTypeId, RuleConfigurationProperty, RuleType, RuleTypeId, RuleTypeSettings,
};

use super::*;

/// The `RuleCategory` every rule type carries, from the model's enum
/// (`crate::ops::types::RULE_CATEGORY_VALUES` -> the single value `Rule`).
pub const RULE_CATEGORY: &str = crate::ops::types::RULE_CATEGORY_VALUES[0];

/// The `RuleOwner` every published rule type carries, from the model's enum
/// (`crate::ops::types::RULE_OWNER_VALUES` -> the single value `AWS`): the service
/// provides every rule itself, so the catalog is closed.
pub const RULE_OWNER_AWS: &str = crate::ops::types::RULE_OWNER_VALUES[0];

/// The version every published rule type carries: `1`, the only version the rule
/// reference publishes for these rules.
pub const PUBLISHED_RULE_TYPE_VERSION: &str = "1";

/// One configuration property of a published rule: the members
/// `RuleConfigurationProperty` carries that the rule reference states.
///
/// `key`, `secret` and `queryable` are not here — they are the same for every entry of
/// this catalog; see this module's note on them.
#[derive(Debug, Clone, Copy)]
pub struct BuiltInRuleConfigurationProperty {
    /// `RuleConfigurationProperty$name`: the parameter's name, as a rule's
    /// `configuration` map keys it.
    pub name: &'static str,
    /// `RuleConfigurationProperty$description`: what this parameter is, as the rule's
    /// reference entry states it, for a console to display beside the field (see this
    /// module's note on where the text comes from).
    pub description: &'static str,
    /// Whether the rule reference documents the parameter as required — which is what
    /// makes a declaration omitting it one the rule could not be evaluated from.
    pub required: bool,
}

/// Declare one configuration property the rule reference documents as REQUIRED.
const fn required_property(
    name: &'static str,
    description: &'static str,
) -> BuiltInRuleConfigurationProperty {
    BuiltInRuleConfigurationProperty {
        name,
        description,
        required: true,
    }
}

/// Declare one configuration property the rule reference documents as optional.
const fn optional_property(
    name: &'static str,
    description: &'static str,
) -> BuiltInRuleConfigurationProperty {
    BuiltInRuleConfigurationProperty {
        required: false,
        ..required_property(name, description)
    }
}

/// One entry of the catalog of rule types this service publishes: the provider that
/// identifies it, plus everything else `RuleType` reports for it.
///
/// The other three `RuleTypeId` members are the same on every entry ([`RULE_CATEGORY`],
/// [`RULE_OWNER_AWS`], [`PUBLISHED_RULE_TYPE_VERSION`]), so an entry states only its
/// provider.
#[derive(Debug, Clone, Copy)]
pub struct BuiltInRuleType {
    /// The rule's provider, as the rule reference names it.
    pub provider: &'static str,
    /// `(minimumCount, maximumCount)` of the artifacts the rule READS
    /// (`RuleDeclaration$inputArtifacts`, "the input artifacts fields for the rule, such
    /// as specifying an input file for the rule").
    pub input_artifacts: (i32, i32),
    /// `RuleTypeSettings$entityUrlTemplate`: the deep link to the resource the rule reads,
    /// with `{Config:<property>}` naming the value the rule's own configuration gives that
    /// property and `{Console}` / `{Region}` the console the link opens in and the Region it
    /// is read in. Published as stored; see this module's note.
    pub entity_url_template: Option<&'static str>,
    /// `RuleTypeSettings$executionUrlTemplate`: the link to the external system's own view
    /// of the work one evaluation of this rule ran, written the same way.
    pub execution_url_template: Option<&'static str>,
    /// The rule's documented configuration parameters, in the order its reference entry
    /// lists them, bounded by `RuleConfigurationPropertyList`'s `@length(max: 10)`.
    pub configuration_properties: &'static [BuiltInRuleConfigurationProperty],
}

impl BuiltInRuleType {
    /// This entry's identity, as a `RuleTypeId` names it.
    pub fn id(&self) -> RuleTypeId {
        RuleTypeId {
            category: RULE_CATEGORY.to_string(),
            owner: Some(RULE_OWNER_AWS.to_string()),
            provider: self.provider.to_string(),
            version: Some(PUBLISHED_RULE_TYPE_VERSION.to_string()),
        }
    }

    /// Whether a caller in `region` can use this rule type.
    ///
    /// Every rule the service publishes it publishes everywhere, so `ListRuleTypes`'s
    /// `regionFilter` ("[t]he rule Region to filter on") takes none of them away —
    /// unlike an action type, which belongs to the Region its registration was made in
    /// ([`ActionTypeRecord::available_in`], the member this one answers for a rule).
    pub fn available_in(&self, _region: &str) -> bool {
        true
    }

    /// The deep links this entry publishes — an empty structure for a provider that
    /// publishes none, because every entry reports the member and an entry with no link is
    /// one whose link members are absent (see this module's note).
    ///
    /// `revisionUrlTemplate` and `thirdPartyConfigurationUrl` are filled by no entry: a rule
    /// consumes no revision of its own and every published rule is owned by `AWS`
    /// ([`RULE_OWNER_AWS`]), so there is no partner sign-up page to name.
    ///
    /// The templates are reported as this table stores them, substitution points and all
    /// (see this module's note on why).
    fn settings(&self) -> RuleTypeSettings {
        let published = |template: Option<&'static str>| template.map(str::to_string);
        RuleTypeSettings {
            third_party_configuration_url: None,
            entity_url_template: published(self.entity_url_template),
            execution_url_template: published(self.execution_url_template),
            revision_url_template: None,
        }
    }

    /// This rule type as `ListRuleTypes` reports it.
    ///
    /// `ruleConfigurationProperties` is reported even when the rule
    /// documents no parameter, because a client reads the parameters it must fill in off
    /// that list and an absent member is not a list it can read as "none" — the same
    /// reason the member is modelled `@length(min: 0)` rather than as one that may be
    /// missing.
    pub fn to_rule_type(&self) -> RuleType {
        RuleType {
            id: self.id(),
            settings: Some(self.settings()),
            rule_configuration_properties: Some(
                self.configuration_properties
                    .iter()
                    .map(|property| RuleConfigurationProperty {
                        name: property.name.to_string(),
                        required: property.required,
                        key: false,
                        secret: false,
                        queryable: false,
                        description: Some(property.description.to_string()),
                        r#type: None,
                    })
                    .collect(),
            ),
            input_artifact_details: ArtifactDetails {
                minimum_count: self.input_artifacts.0,
                maximum_count: self.input_artifacts.1,
            },
        }
    }
}

/// Declare one catalog entry that reads no artifact and publishes no deep link, so an
/// entry below states only what it has.
const fn entry(
    provider: &'static str,
    configuration_properties: &'static [BuiltInRuleConfigurationProperty],
) -> BuiltInRuleType {
    BuiltInRuleType {
        provider,
        input_artifacts: (0, 0),
        entity_url_template: None,
        execution_url_template: None,
        configuration_properties,
    }
}

/// The most input artifacts a rule that hands the stage's artifacts to ANOTHER service's
/// resource reads: the Lambda function it invokes and the build project it runs are both
/// published at five.
///
/// Their MINIMUM is each rule's own: a rule that runs a build over the stage's artifacts
/// needs one, while a rule that may be given artifacts and may not starts at none.
const MAX_RULE_INPUT_ARTIFACTS: i32 = 5;

/// The most input artifacts the rule that runs shell commands over them reads.
///
/// The published catalog reports this count for that one rule, and it is larger than the
/// `@range(min: 0, max: 5)` `ArtifactDetails$maximumCount` is modelled with: the bound is a
/// constraint on what a CALLER may submit, while the catalog reports what the service's own
/// rule takes, so the published count is reported as the catalog holds it rather than cut
/// down to the input bound.
const MAX_COMMANDS_INPUT_ARTIFACTS: i32 = 10;

/// The console page of ONE CodeBuild build project, as the RULE catalog publishes it: the
/// project named by the `{Config:ProjectName}` reference, in the console of the Region the
/// link is opened in.
const CODEBUILD_RULE_PROJECT_PAGE: &str =
    "{Console}/codebuild/home?region={Region}#/projects/{Config:ProjectName}/view";

/// The page of the ONE BUILD an evaluation of that rule ran, which is the external system's
/// own view of its work: the build is named by `{ExternalExecutionId}`, the reference that
/// stands for the external system's id for the run (the same reference the action catalog's
/// partner entries publish), so the page is the run's rather than the project's.
const CODEBUILD_RULE_BUILD_PAGE: &str =
    "{Console}/codebuild/home?region={Region}#/builds/{ExternalExecutionId}/view/new";

/// The rule types this service publishes — the ones no caller created, and (because
/// `RuleOwner` declares `AWS` alone and no operation registers a rule type) the only
/// ones there are — as `ListRuleTypes` ("[l]ists the rules for the condition") reports
/// them.
///
/// See this module's note for where every member of every entry comes from. The order is
/// the CATALOG's own, which a listing reports as this table holds it, and it is not one
/// derived from the ids: `ListRuleTypes` has no sort member and neither the model nor the
/// rule reference states a sequence, while the published catalog is observed to lead with
/// the two rules that run another service's resource — `LambdaInvoke`, then `CodeBuild` —
/// which no ordering of the providers produces. Those two therefore lead this table, and
/// the rules the pipeline plane decides itself follow in the order the rule reference lists
/// them, which is this file's own arrangement for the positions no page states.
pub const BUILT_IN_RULE_TYPES: [BuiltInRuleType; 6] = [
    BuiltInRuleType {
        // The Lambda rule hands the artifacts it is given to the function it invokes, so
        // it is one of the entries that READ artifacts. Its pages are the function's own
        // console page and that function's log group in CloudWatch Logs — the same two
        // pages the Lambda ACTION entries publish, named once
        // (`super::built_in_catalog::LAMBDA_FUNCTION_PAGE`) so the two catalogs cannot
        // drift apart on where one function and its logs live.
        input_artifacts: (0, MAX_RULE_INPUT_ARTIFACTS),
        entity_url_template: Some(super::built_in_catalog::LAMBDA_FUNCTION_PAGE),
        execution_url_template: Some(super::built_in_catalog::LAMBDA_FUNCTION_LOG_GROUP_PAGE),
        ..entry(
            "LambdaInvoke",
            &[
                required_property("FunctionName", "The AWS Lambda function to invoke"),
                optional_property(
                    "UserParameters",
                    "Extra parameters for the AWS Lambda function",
                ),
            ],
        )
    },
    BuiltInRuleType {
        // The CodeBuild rule runs a build project over the artifacts the stage carries, so
        // it is the one entry that REQUIRES an input artifact. Its pages are the build
        // project's own and the one build an evaluation of the rule ran
        // ([`CODEBUILD_RULE_PROJECT_PAGE`], [`CODEBUILD_RULE_BUILD_PAGE`]).
        //
        // Its parameters are the build project's own overrides, in the order the catalog
        // publishes them, each carrying the text the provider publishes for that field: the
        // sentence the provider documents for the four overrides whose accepted values it
        // explains (the buildspec, the two batch flags and the service-role override), and
        // the field's label for the four it documents nothing beyond the label for.
        input_artifacts: (1, MAX_RULE_INPUT_ARTIFACTS),
        entity_url_template: Some(CODEBUILD_RULE_PROJECT_PAGE),
        execution_url_template: Some(CODEBUILD_RULE_BUILD_PAGE),
        ..entry(
            "CodeBuild",
            &[
                required_property("ProjectName", "Project Name"),
                optional_property("EnvironmentVariables", "Environment Variables"),
                optional_property(
                    "EnvironmentExportedVariables",
                    "Environment Exported Variables",
                ),
                optional_property(
                    "BuildspecOverride",
                    "it can be either an inline buildspec definition, the path to an \
                     alternate buildspec file, or to an S3 bucket",
                ),
                optional_property("PrimarySource", "Primary Source"),
                optional_property("BatchEnabled", "Batch enabled boolean flag"),
                optional_property(
                    "CombineArtifacts",
                    "Combine artifacts boolean flag for batch build",
                ),
                optional_property(
                    "ServiceRoleArnOverride",
                    "The ARN for the CodeBuild service role override",
                ),
            ],
        )
    },
    entry(
        // The alarm rule reads the state of an alarm the pipeline plane polls itself. Neither
        // the model nor any read of the published catalog states a page for it, so the entry
        // publishes none: a page named here would be one composed by this table rather than
        // the link the provider publishes, which this module's note rules out. Its `settings`
        // is therefore empty, like every other rule that names no page.
        //
        // Its three parameters stand with their field labels, which this module's note
        // records as text the published catalog does not report for them: the catalog's own
        // text for them is not established here, and a sentence written here would not be it.
        "CloudWatchAlarm",
        &[
            required_property("AlarmName", "Alarm Name"),
            optional_property("WaitTime", "Wait Time"),
            optional_property("TreatMissingData", "Treat Missing Data"),
        ],
    ),
    BuiltInRuleType {
        // The commands rule runs shell commands against the artifact it is given, so it
        // is one of the entries that READ artifacts — the one the catalog publishes the
        // largest input-artifact count for ([`MAX_COMMANDS_INPUT_ARTIFACTS`]) — and the
        // commands themselves are declared on the rule (`RuleDeclaration$commands`) rather
        // than configured. The compute that runs them is the service's own, so there is no
        // resource of another system to deep-link to.
        input_artifacts: (0, MAX_COMMANDS_INPUT_ARTIFACTS),
        ..entry("Commands", &[])
    },
    entry(
        // The window is a cron expression the pipeline plane reads itself: no resource of
        // another system, so no deep link. The reference documents nothing beyond the field
        // for either parameter — the expression itself and the zone it is read in — so the
        // label is what this entry publishes (this module's note).
        "DeploymentWindow",
        &[
            required_property("Cron", "Cron"),
            optional_property("TimeZone", "Time Zone"),
        ],
    ),
    entry(
        // The provider the condition plane evaluates itself, with the three configuration
        // keys that plane reads (`super::rules`): what this table publishes a client must
        // fill in and what the evaluation looks up are named once, so they cannot drift.
        //
        // Its three parameters stand with their field labels for the same reason the alarm
        // rule's do: the catalog's own text for them is not established here (this module's
        // note).
        super::rules::PROVIDER_VARIABLE_CHECK,
        &[
            required_property(super::rules::CONFIG_VARIABLE, "Variable"),
            required_property(super::rules::CONFIG_VALUE, "Value"),
            // Not required: the rule reference publishes the operator as a parameter a
            // declaration may leave out (what `ListRuleTypes` reports as required for
            // this provider is `Value` and `Variable` alone), and a check that states
            // none is a comparison this service reaches no verdict for rather than a
            // declaration it refuses (`super::rules::evaluate_rule`).
            optional_property(super::rules::CONFIG_OPERATOR, "Operator"),
        ],
    ),
];

/// The catalog entry a `RuleTypeId` names, or `None` when the service publishes no rule
/// type with that identity.
///
/// `RuleTypeId$owner` and `$version` are OPTIONAL members, and the catalog publishes one
/// owner and one version, so an id that states neither still names the entry its
/// `category` and `provider` do — which is how a declaration that leaves them out is
/// resolved (`RuleTypeId$provider` is what the rule reference identifies a rule by).
pub fn published_rule_type(id: &RuleTypeId) -> Option<&'static BuiltInRuleType> {
    if id.category != RULE_CATEGORY
        || id.owner.as_deref().is_some_and(|owner| owner != RULE_OWNER_AWS)
        || id
            .version
            .as_deref()
            .is_some_and(|version| version != PUBLISHED_RULE_TYPE_VERSION)
    {
        return None;
    }
    BUILT_IN_RULE_TYPES
        .iter()
        .find(|entry| entry.provider == id.provider)
}

/// A declared rule type's identity as an `ActionTypeId`: the four members it names, with
/// the one owner and the one version the catalog publishes filling the optional ones.
///
/// A condition's rule declaration is an ACTION declaration in this API's own terms —
/// `RuleDeclaration$configuration` is "[t]he action configuration fields for the rule" and
/// `$timeoutInMinutes` "[t]he action timeout for the rule" — so the service judges one
/// through its action-declaration path, and every refusal of one is built from this
/// identity and worded for an action ([`action_type_identity`]).
///
/// `owner` and `version` are OPTIONAL members, and a declaration that leaves one out is
/// resolved against the one owner and the one version the catalog publishes
/// ([`published_rule_type`]), so the refusal states the identity as that resolution read
/// it rather than leaving a member blank.
fn as_action_type_id(id: &RuleTypeId) -> ActionTypeId {
    ActionTypeId {
        category: id.category.clone(),
        owner: id
            .owner
            .clone()
            .unwrap_or_else(|| RULE_OWNER_AWS.to_string()),
        provider: id.provider.clone(),
        version: id
            .version
            .clone()
            .unwrap_or_else(|| PUBLISHED_RULE_TYPE_VERSION.to_string()),
    }
}

/// The message a rule naming a rule type the service does not publish is refused with.
///
/// A rule type is published per Region, so the refusal states the identity the request
/// named, the declaration that named it and the Region it was not available in — the Region
/// the request was signed for. It is the ACTION sentence
/// ([`unknown_action_type_message`]), with the rule's name in the slot the action's name
/// fills: the service judges a condition's rule declaration as an action declaration, so
/// one sentence states both.
pub fn unknown_rule_type_message(id: &RuleTypeId, rule_name: &str, region: &str) -> String {
    unknown_action_type_message(&as_action_type_id(id), rule_name, region)
}

impl super::ComAmazonawsCodepipelineCodepipeline20150709State {
    /// Every rule type a caller in `region` can use, in the order the service PUBLISHES
    /// them ([`BUILT_IN_RULE_TYPES`], in the order that table declares).
    ///
    /// The catalog is read through the store, like the action-type catalog beside it
    /// ([`Self::action_type_catalog`]), so one read path answers what this account may
    /// use however the set is made up; a rule type is not account state, because no
    /// operation of this service registers one.
    pub fn rule_type_catalog(&self, region: &str) -> Vec<&'static BuiltInRuleType> {
        BUILT_IN_RULE_TYPES
            .iter()
            .filter(|entry| entry.available_in(region))
            .collect()
    }
}

/// The message a rule declaration that leaves out one of its rule type's REQUIRED
/// configuration properties is refused with.
///
/// Built from the request and the catalog: the declaration that left the parameter out and
/// the parameter it did not fill in. It is the ACTION sentence
/// ([`missing_action_configuration_message`]) — `RuleDeclaration$configuration` is "[t]he
/// action configuration fields for the rule", so what is missing is an action
/// configuration, stated once for both.
pub fn missing_rule_configuration_message(rule_name: &str, property: &str) -> String {
    missing_action_configuration_message(rule_name, property)
}

/// Refuse a declaration whose stage conditions declare a rule the service could not
/// evaluate: one naming a rule type it does not publish, or one whose configuration
/// leaves out a parameter that rule REQUIRES.
///
/// Two rules, both read from the catalog `ListRuleTypes` publishes
/// ([`BUILT_IN_RULE_TYPES`]):
///
/// * `RuleOwner` declares the single value `AWS` and no operation of this service
///   registers a rule type, so the published set is CLOSED: a `ruleTypeId` the catalog
///   does not carry names no rule type at all, and the condition could never be
///   evaluated ([`unknown_rule_type_message`]). That is the action-type law one level
///   across ([`super::validate_action_type`]), with no open-catalog owner to exempt.
/// * `RuleConfigurationProperty$required` is "[w]hether the configuration property is a
///   required value", so a rule type's required parameters are exactly the ones every
///   declaration of that rule fills in, and `ListRuleTypes` is where a client reads them
///   ([`missing_rule_configuration_message`]).
///
/// The three sites a stage declares conditions at (`StageDeclaration$beforeEntry`,
/// `$onSuccess`, `$onFailure`) are walked alike, because both laws are properties of the
/// RULE rather than of the site it gates. The declaration is judged in the Region the
/// request was signed for, as an action's action type is, because a type is published per
/// Region.
///
/// Both defects belong to the rule's own DECLARATION, which this API words as an action's
/// (`RuleDeclaration$configuration` is "[t]he action configuration fields for the rule",
/// `$timeoutInMinutes` "[t]he action timeout for the rule"), rather than to the structure
/// of the stage carrying it: so both are refused as `InvalidActionDeclarationException`,
/// "[t]he action declaration was specified in an invalid format"
/// ([`DeclarationProblem::Action`]).
///
/// The walk is bounded by the MODEL: a condition site carries at most one `Condition`
/// (`ConditionList`, `@length(min: 1, max: 1)`), a condition at most five rules
/// (`RuleDeclarationList`) and a rule type at most ten configuration properties
/// (`RuleConfigurationPropertyList`), so the work is linear in the declared stage count.
pub fn validate_rule_declarations(
    declaration: &PipelineDeclaration,
    region: &str,
) -> Result<(), DeclarationProblem> {
    for stage in &declaration.stages {
        let before_entry = stage
            .before_entry
            .as_ref()
            .map_or(&[][..], |site| site.conditions.as_slice());
        let on_success = stage
            .on_success
            .as_ref()
            .map_or(&[][..], |site| site.conditions.as_slice());
        let on_failure = stage
            .on_failure
            .as_ref()
            .and_then(|site| site.conditions.as_deref())
            .unwrap_or_default();
        for condition in [before_entry, on_success, on_failure].into_iter().flatten() {
            for rule in condition.rules.iter().flatten() {
                let Some(rule_type) = published_rule_type(&rule.rule_type_id) else {
                    return Err(DeclarationProblem::Action(unknown_rule_type_message(
                        &rule.rule_type_id,
                        &rule.name,
                        region,
                    )));
                };
                for property in rule_type
                    .configuration_properties
                    .iter()
                    .filter(|property| property.required)
                {
                    let declared = rule
                        .configuration
                        .as_ref()
                        .is_some_and(|configuration| configuration.contains_key(property.name));
                    if !declared {
                        return Err(DeclarationProblem::Action(
                            missing_rule_configuration_message(&rule.name, property.name),
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}
