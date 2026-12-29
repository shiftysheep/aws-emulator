// SPDX-License-Identifier: CC0-1.0

//! The per-entry DETAIL of the rule-type catalog the service publishes, over the wire it
//! actually speaks: `awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.ListRuleTypes`.
//!
//! The rule under test: `ListRuleTypes` reports the published catalog as the catalog holds
//! it — every rule provider the service publishes, in the catalog's own order, each entry
//! carrying its OWN detail: the artifact counts that provider reads, the deep-link
//! templates it publishes (and an empty `settings` for a provider that publishes none), and
//! its own configuration parameter names, flags and description text. A published template
//! is reported as the catalog stores it: `{Console}`, `{Region}`, `{Config:<property>}` and
//! `{ExternalExecutionId}` are the template's own substitution references, and a catalog
//! read resolves none of them, because the reader of a catalog has no one rule to resolve
//! them against — so the same page comes back whichever Region the call is signed for and
//! whichever filter it carries.
//!
//! A parameter's description is held to the same law as the rest of an entry: it is the
//! CATALOG's own text for that one parameter — the explanation the provider documents, where
//! it documents one, and the field's label alone where the provider documents nothing beyond
//! the label — and never a string composed in this emulator by reading the parameter's name
//! as words ([`the_text_of_each_parameter_is_the_catalogs_own`]).
//!
//! Every row is written out HERE rather than read back from the crate, so the listing is
//! checked against an independent statement of the catalog rather than against itself, and
//! every assertion goes through the router, so nothing here can pass by reading a handler's
//! internals.

use serde_json::{json, Value};

use crate::pipeline_lifecycle::Emulator;

/// Which kind of text the catalog publishes for one parameter, where a read of the published
/// catalog establishes which.
///
/// `pub(crate)` with the table below: `rule_type_parameter_text` holds this suite to the
/// description law over these same rows rather than writing a second catalog table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PublishedText {
    /// The provider's own EXPLANATION of the field: what it accepts, or what the rule does
    /// with the value — text that says more than the parameter's name does.
    Explanation,
    /// The field's LABEL, which is all the provider documents for that parameter.
    Label,
    /// Not established here: no read of the published catalog available to this suite states
    /// the text for this parameter, so the row records what the service publishes today and
    /// the description law passes over it rather than holding the catalog to a string this
    /// repository composed.
    Unestablished,
}

/// One configuration property a published rule type reports: its name, whether the rule
/// requires it, the text a console displays beside the field and which kind of text that is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PublishedProperty {
    pub(crate) name: &'static str,
    required: bool,
    description: &'static str,
    pub(crate) text: PublishedText,
}

/// One entry of the published catalog, at the position the page reports it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PublishedRuleType {
    /// `RuleTypeId$provider`.
    pub(crate) provider: &'static str,
    /// `(minimumCount, maximumCount)` of `RuleType$inputArtifactDetails`.
    input_artifacts: (i64, i64),
    /// `RuleTypeSettings$entityUrlTemplate`, or `None` when the entry publishes none.
    entity_url_template: Option<&'static str>,
    /// `RuleTypeSettings$executionUrlTemplate`, or `None` when the entry publishes none.
    execution_url_template: Option<&'static str>,
    /// `RuleType$ruleConfigurationProperties`, in the order the entry reports them.
    pub(crate) properties: &'static [PublishedProperty],
}

/// Declare a configuration property the rule REQUIRES.
const fn required(
    name: &'static str,
    description: &'static str,
    text: PublishedText,
) -> PublishedProperty {
    PublishedProperty {
        name,
        required: true,
        description,
        text,
    }
}

/// Declare one the rule leaves optional.
const fn optional(
    name: &'static str,
    description: &'static str,
    text: PublishedText,
) -> PublishedProperty {
    PublishedProperty {
        required: false,
        ..required(name, description, text)
    }
}

/// The catalog, position by position: the rules that run another service's resource lead
/// it, and the ones the pipeline plane decides itself follow.
///
/// The rows differ along everything the rule generalises over: how many artifacts the rule
/// reads (none, up to five, at least one, up to ten), how many deep links it publishes (two
/// or none) and how many parameters it documents (none, two, three, eight) — so no row's
/// detail can be mistaken for the catalog's.
pub(crate) const PUBLISHED_CATALOG: [PublishedRuleType; 6] = [
    PublishedRuleType {
        provider: "LambdaInvoke",
        input_artifacts: (0, 5),
        entity_url_template: Some(
            "{Console}/lambda/home?region={Region}#/functions/{Config:FunctionName}",
        ),
        execution_url_template: Some(
            "{Console}/cloudwatch/home?region={Region}#logStream:group=%252Faws%252Flambda%252F{Config:FunctionName}",
        ),
        properties: &[
            required(
                "FunctionName",
                "The AWS Lambda function to invoke",
                PublishedText::Explanation,
            ),
            optional(
                "UserParameters",
                "Extra parameters for the AWS Lambda function",
                PublishedText::Explanation,
            ),
        ],
    },
    PublishedRuleType {
        provider: "CodeBuild",
        input_artifacts: (1, 5),
        entity_url_template: Some(
            "{Console}/codebuild/home?region={Region}#/projects/{Config:ProjectName}/view",
        ),
        execution_url_template: Some(
            "{Console}/codebuild/home?region={Region}#/builds/{ExternalExecutionId}/view/new",
        ),
        properties: &[
            required("ProjectName", "Project Name", PublishedText::Label),
            optional(
                "EnvironmentVariables",
                "Environment Variables",
                PublishedText::Label,
            ),
            optional(
                "EnvironmentExportedVariables",
                "Environment Exported Variables",
                PublishedText::Label,
            ),
            optional(
                "BuildspecOverride",
                "it can be either an inline buildspec definition, the path to an alternate \
                 buildspec file, or to an S3 bucket",
                PublishedText::Explanation,
            ),
            optional("PrimarySource", "Primary Source", PublishedText::Label),
            optional(
                "BatchEnabled",
                "Batch enabled boolean flag",
                PublishedText::Explanation,
            ),
            optional(
                "CombineArtifacts",
                "Combine artifacts boolean flag for batch build",
                PublishedText::Explanation,
            ),
            optional(
                "ServiceRoleArnOverride",
                "The ARN for the CodeBuild service role override",
                PublishedText::Explanation,
            ),
        ],
    },
    PublishedRuleType {
        provider: "CloudWatchAlarm",
        input_artifacts: (0, 0),
        entity_url_template: None,
        execution_url_template: None,
        properties: &[
            required("AlarmName", "Alarm Name", PublishedText::Unestablished),
            optional("WaitTime", "Wait Time", PublishedText::Unestablished),
            optional(
                "TreatMissingData",
                "Treat Missing Data",
                PublishedText::Unestablished,
            ),
        ],
    },
    PublishedRuleType {
        provider: "Commands",
        input_artifacts: (0, 10),
        entity_url_template: None,
        execution_url_template: None,
        properties: &[],
    },
    PublishedRuleType {
        provider: "DeploymentWindow",
        input_artifacts: (0, 0),
        entity_url_template: None,
        execution_url_template: None,
        properties: &[
            required("Cron", "Cron", PublishedText::Label),
            optional("TimeZone", "Time Zone", PublishedText::Label),
        ],
    },
    PublishedRuleType {
        provider: "VariableCheck",
        input_artifacts: (0, 0),
        entity_url_template: None,
        execution_url_template: None,
        properties: &[
            required("Variable", "Variable", PublishedText::Unestablished),
            required("Value", "Value", PublishedText::Unestablished),
            optional("Operator", "Operator", PublishedText::Unestablished),
        ],
    },
];

/// The substitution references a published template carries, which a CATALOG read resolves
/// none of: the console a deep link opens in, the Region that console is read in, and the
/// opening of a reference to one of the rule's own configuration values
/// (`CreateCustomActionTypeInput$configurationProperties` documents the `{Config:name}`
/// form).
const UNRESOLVED_REFERENCES: [&str; 3] = ["{Console}", "{Region}", "{Config:"];

/// `ListRuleTypes`'s page, called signed for `region` with `body`.
pub(crate) async fn page(emulator: &Emulator, region: &str, body: &Value) -> Vec<Value> {
    let (status, response) = emulator.call_in(region, "ListRuleTypes", body).await;
    assert_eq!(
        status, 200,
        "ListRuleTypes {body} in {region}: expected HTTP 200, got {status} with {response}"
    );
    response["ruleTypes"]
        .as_array()
        .unwrap_or_else(|| panic!("ruleTypes is a list, got {response}"))
        .clone()
}

/// The properties an entry reports, in the order it reports them — the member is reported
/// even by an entry whose rule documents no parameter, which reports it empty.
pub(crate) fn reported_properties(entry: &Value) -> Vec<Value> {
    entry["ruleConfigurationProperties"]
        .as_array()
        .unwrap_or_else(|| panic!("ruleConfigurationProperties is a list, got {entry}"))
        .clone()
}

#[tokio::test]
async fn every_published_rule_type_reports_its_own_catalog_detail() {
    let emulator = Emulator::new();
    let listed = page(&emulator, "us-east-1", &json!({})).await;

    assert_eq!(
        listed.len(),
        PUBLISHED_CATALOG.len(),
        "the page reports the published catalog and nothing else, got {listed:?}"
    );

    for (position, case) in PUBLISHED_CATALOG.iter().enumerate() {
        let entry = &listed[position];
        assert_eq!(
            entry["id"],
            json!({
                "category": "Rule",
                "owner": "AWS",
                "provider": case.provider,
                "version": "1",
            }),
            "case {case:?} at position {position}: unexpected rule type id, got {entry}"
        );

        // `RuleType$inputArtifactDetails` is a REQUIRED member: each provider reports the
        // artifact counts of its OWN rule, not one bound shared by the catalog.
        assert_eq!(
            entry["inputArtifactDetails"],
            json!({
                "minimumCount": case.input_artifacts.0,
                "maximumCount": case.input_artifacts.1,
            }),
            "case {case:?}: unexpected inputArtifactDetails, got {entry}"
        );

        // `settings` carries exactly the links this provider publishes — and is reported
        // by every entry, so a provider that publishes none reports an empty structure
        // rather than no member at all.
        let mut expected = serde_json::Map::new();
        if let Some(template) = case.entity_url_template {
            expected.insert("entityUrlTemplate".to_string(), json!(template));
        }
        if let Some(template) = case.execution_url_template {
            expected.insert("executionUrlTemplate".to_string(), json!(template));
        }
        assert_eq!(
            entry["settings"],
            Value::Object(expected),
            "case {case:?}: unexpected settings, got {entry}"
        );

        let properties = reported_properties(entry);
        assert_eq!(
            properties.len(),
            case.properties.len(),
            "case {case:?}: unexpected property count, got {entry}"
        );
        for (property, expected) in properties.iter().zip(case.properties) {
            assert_eq!(
                property,
                &json!({
                    "name": expected.name,
                    "required": expected.required,
                    // No parameter of a published rule is a key of the rule's
                    // configuration, a credential, or read by a job worker's poll.
                    "key": false,
                    "secret": false,
                    "queryable": false,
                    "description": expected.description,
                }),
                "case {case:?}: unexpected property {:?}, got {entry}",
                expected.name
            );
        }
    }
}

#[tokio::test]
async fn a_published_template_is_reported_as_the_catalog_stores_it() {
    let emulator = Emulator::new();

    // The rows differ in the partition and the geography of the Region the catalog is read
    // for, and in the filters the read carries: none of those changes a published template,
    // because the template is the catalog's text rather than a link into one rule.
    let reads: [(&str, &str, Value); 4] = [
        ("unfiltered", "us-east-1", json!({})),
        (
            "another Region of the same partition",
            "eu-west-1",
            json!({}),
        ),
        (
            "a Region of another partition",
            "cn-northwest-1",
            json!({"regionFilter": "cn-northwest-1"}),
        ),
        (
            "both filters",
            "ap-southeast-2",
            json!({"ruleOwnerFilter": "AWS", "regionFilter": "us-west-2"}),
        ),
    ];

    for (read, region, body) in reads {
        let listed = page(&emulator, region, &body).await;
        for (position, case) in PUBLISHED_CATALOG.iter().enumerate() {
            let entry = &listed[position];
            for (member, expected) in [
                ("entityUrlTemplate", case.entity_url_template),
                ("executionUrlTemplate", case.execution_url_template),
            ] {
                let reported = entry["settings"][member].as_str();
                assert_eq!(
                    reported, expected,
                    "case {case:?} read {read:?}: {member} is published as the catalog stores \
                     it, got {entry}"
                );
                // Each reference the stored text carries is still in the published text:
                // no console host, no Region label and no configuration value is written
                // in by the catalog read.
                for reference in UNRESOLVED_REFERENCES {
                    let expected_count = expected
                        .map(|template| template.matches(reference).count())
                        .unwrap_or_default();
                    let reported_count = reported
                        .map(|template| template.matches(reference).count())
                        .unwrap_or_default();
                    assert_eq!(
                        reported_count, expected_count,
                        "case {case:?} read {read:?}: {member} publishes {reference} \
                         unresolved, got {entry}"
                    );
                }
                assert!(
                    reported.is_none_or(|template| !template.contains(region)
                        && !template.contains("console.")),
                    "case {case:?} read {read:?}: a published template names no console host \
                     and no Region, got {entry}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_page_reports_the_catalog_in_its_published_order() {
    let emulator = Emulator::new();
    let expected: Vec<&str> = PUBLISHED_CATALOG
        .iter()
        .map(|case| case.provider)
        .collect();

    // The order is the catalog's own, so it is the same page for every caller: whichever
    // Region the call is signed for, and whichever of the two filters narrow it.
    for (case, region, body) in [
        ("unfiltered", "us-east-1", json!({})),
        ("the one owner", "eu-central-1", json!({"ruleOwnerFilter": "AWS"})),
        (
            "a Region filter naming another Region",
            "us-west-2",
            json!({"regionFilter": "ap-south-1"}),
        ),
    ] {
        let providers: Vec<String> = page(&emulator, region, &body)
            .await
            .iter()
            .map(|entry| {
                entry["id"]["provider"]
                    .as_str()
                    .unwrap_or_else(|| panic!("id.provider is a string, got {entry}"))
                    .to_string()
            })
            .collect();
        assert_eq!(
            providers, expected,
            "case {case:?}: unexpected published order"
        );
    }
}
