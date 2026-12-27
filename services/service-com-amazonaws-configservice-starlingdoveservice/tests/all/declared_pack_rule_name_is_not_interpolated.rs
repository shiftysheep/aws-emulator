// SPDX-License-Identifier: CC0-1.0

//! What a conformance pack's deployment does with the rule name its TEMPLATE declares, and
//! what `DescribeConformancePackCompliance` then reports it under, end to end over the wire.
//!
//! The rule pinned here: **the deployment carries a declared `ConfigRuleName` into the rule
//! it creates CHARACTER FOR CHARACTER, resolving only CloudFormation's own intrinsics
//! (`Ref`, `Fn::Sub`) and no other brace-shaped token, and every read reports the rule under
//! that same name** — the declared text, followed by the pack's own id as the suffix that
//! tells one pack's rule from another's ([`conformance_pack_rule_name`]). So a template
//! whose declared name carries a `{{...}}` token reads back with those characters still in
//! it: the name is the key a client joins a pack's compliance back to the rule the template
//! deployed by, which a substitution of the deployment's own would break.
//!
//! The rows differ along WHAT the declared name is written with and HOW the value reaches
//! the deployment: a brace-shaped token at the end, in the middle and at the front of the
//! name, one whose text names a parameter the template itself declares, a `${...}` token
//! written in a plain scalar rather than inside an intrinsic — every one of them carried
//! verbatim — and, as the contrast, a name declared BY an intrinsic (`Fn::Sub`, `Ref`),
//! which is the one expansion a CloudFormation template asks for and which the deployment
//! therefore performs.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds, using the `Emulator` harness
//! `config_setup_and_rule_loop` defines and the settle poll
//! `conformance_pack_type_and_stack_identity` defines.

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    conformance_pack_rule_name, CONFORMANCE_PACK_STATE_CREATE_COMPLETE,
};

use crate::config_setup_and_rule_loop::Emulator;
use crate::conformance_pack_type_and_stack_identity::settled;

/// The resource type a conformance pack template declares a Config rule as, from
/// `PutConformancePack`'s own model doc.
const CONFIG_RULE_TYPE: &str = "AWS::Config::ConfigRule";

/// A Config managed rule identifier a declared rule's `Source` names.
const MANAGED_RULE: &str = "S3_BUCKET_VERSIONING_ENABLED";

/// A parameter the templates below declare, and the value its `Default` gives it — what an
/// intrinsic naming it resolves to.
const PARAMETER: &str = "RuleSuffix";
/// See [`PARAMETER`].
const PARAMETER_DEFAULT: &str = "from-the-template";

/// A conformance pack template declaring one Config rule whose `ConfigRuleName` is
/// `declared` — a string, or the intrinsic node a template may name the rule by.
///
/// Written as JSON, which is the subset of YAML 1.2 a CloudFormation template may be
/// written in, so a declared name carrying braces reaches the deployment as the exact text
/// this suite states rather than as whatever a plain YAML scalar would read it as.
fn template(declared: &Value) -> String {
    json!({
        "Parameters": { PARAMETER: { "Default": PARAMETER_DEFAULT } },
        "Resources": {
            "OnlyRule": {
                "Type": CONFIG_RULE_TYPE,
                "Properties": {
                    "ConfigRuleName": declared,
                    "Source": { "Owner": "AWS", "SourceIdentifier": MANAGED_RULE },
                },
            },
        },
    })
    .to_string()
}

/// The names of every Config rule this account holds.
async fn rule_names(case: &str, emulator: &Emulator) -> Vec<String> {
    let body = emulator.ok("DescribeConfigRules", &json!({})).await;
    body["ConfigRules"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected ConfigRules, got {body}"))
        .iter()
        .map(|rule| {
            rule["ConfigRuleName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a rule carries a name, got {rule}"))
                .to_string()
        })
        .collect()
}

/// The rule names `DescribeConformancePackCompliance` reports for the pack `pack`.
async fn compliance_rule_names(case: &str, emulator: &Emulator, pack: &str) -> Vec<String> {
    let body = emulator
        .ok(
            "DescribeConformancePackCompliance",
            &json!({ "ConformancePackName": pack }),
        )
        .await;
    assert_eq!(
        body["ConformancePackName"].as_str(),
        Some(pack),
        "case {case:?}: the report names the pack it is about, got {body}"
    );
    body["ConformancePackRuleComplianceList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected ConformancePackRuleComplianceList, got {body}")
        })
        .iter()
        .map(|entry| {
            entry["ConfigRuleName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: an entry names its rule, got {entry}"))
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_pack_deployed_rule_carries_the_declared_name_verbatim() {
    // (case, the `ConfigRuleName` the template declares, the text the deployment carries
    // into the rule's name).
    let cases: [(&str, Value, String); 7] = [
        (
            "a brace token at the end of the name",
            json!("probe-{{pack_id}}"),
            "probe-{{pack_id}}".to_string(),
        ),
        (
            "a brace token written with padding inside it",
            json!("probe-{{ pack_id }}"),
            "probe-{{ pack_id }}".to_string(),
        ),
        (
            "a brace token at the front of the name",
            json!("{{pack_id}}-probe"),
            "{{pack_id}}-probe".to_string(),
        ),
        (
            "a brace token in the middle of the name",
            json!("probe-{{pack_id}}-check"),
            "probe-{{pack_id}}-check".to_string(),
        ),
        (
            // A brace token naming a parameter the template DOES declare is still no
            // reference a CloudFormation template makes, so nothing resolves it either.
            "a brace token naming a parameter the template declares",
            json!(format!("probe-{{{{{PARAMETER}}}}}")),
            format!("probe-{{{{{PARAMETER}}}}}"),
        ),
        (
            // `${...}` is a reference only INSIDE `Fn::Sub`; in a plain scalar it is text.
            "a dollar-brace token outside any intrinsic",
            json!(format!("probe-${{{PARAMETER}}}")),
            format!("probe-${{{PARAMETER}}}"),
        ),
        (
            // The contrast: the one expansion the template asks for, which is performed.
            "the name declared by Fn::Sub over a template parameter",
            json!({ "Fn::Sub": format!("probe-${{{PARAMETER}}}") }),
            format!("probe-{PARAMETER_DEFAULT}"),
        ),
    ];

    let pack = "declared-name-pack";
    for (case, declared, carried) in cases {
        let emulator = Emulator::new();
        emulator
            .ok(
                "PutConformancePack",
                &json!({
                    "ConformancePackName": pack,
                    "TemplateBody": template(&declared),
                }),
            )
            .await;

        let detail = settled(case, &emulator, pack).await;
        assert_eq!(
            detail["ConformancePackState"].as_str(),
            Some(CONFORMANCE_PACK_STATE_CREATE_COMPLETE),
            "case {case:?}: expected the declared rule to be deployed, got {detail}"
        );
        let id = detail["ConformancePackId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the pack id, got {detail}"))
            .to_string();

        // The name Config gave the rule: the text the template declared, carried through as
        // it was written, beside the pack's own id.
        let expected = conformance_pack_rule_name(&carried, &id);
        assert!(
            expected.starts_with(carried.as_str()),
            "case {case:?}: expected the declared text {carried:?} to open the generated name, \
             got {expected:?}"
        );
        assert_eq!(
            rule_names(case, &emulator).await,
            vec![expected.clone()],
            "case {case:?}: expected the pack's one rule to be named {expected:?}"
        );

        // ... and the pack's compliance reports it under that very name, which is what joins
        // the report back to the rule the template deployed.
        assert_eq!(
            compliance_rule_names(case, &emulator, pack).await,
            vec![expected.clone()],
            "case {case:?}: expected the pack's compliance to report {expected:?}"
        );
    }
}

#[tokio::test]
async fn a_declared_name_is_the_text_a_redeploy_lands_on_again() {
    // The declared text is carried rather than interpreted, so deploying the SAME template
    // twice lands on the same rule — one rule, under the name the template declares — which
    // is what a name no per-deployment substitution touched means.
    let case = "a redeployed pack";
    let pack = "redeployed-name-pack";
    let declared = json!("probe-{{pack_id}}");
    let emulator = Emulator::new();
    let mut names = Vec::new();
    for _ in 0..2 {
        emulator
            .ok(
                "PutConformancePack",
                &json!({
                    "ConformancePackName": pack,
                    "TemplateBody": template(&declared),
                }),
            )
            .await;
        let detail = settled(case, &emulator, pack).await;
        let id = detail["ConformancePackId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the pack id, got {detail}"));
        names.push(conformance_pack_rule_name("probe-{{pack_id}}", id));
    }
    let [first, second] = names.as_slice() else {
        panic!("case {case:?}: expected a name per deployment, got {names:?}");
    };
    assert_eq!(
        first, second,
        "case {case:?}: a redeploy of one pack names its rule the same way"
    );
    assert_eq!(
        rule_names(case, &emulator).await,
        vec![first.clone()],
        "case {case:?}: expected the redeploy to land on the one rule named {first:?}"
    );
    assert_eq!(
        compliance_rule_names(case, &emulator, pack).await,
        vec![first.clone()],
        "case {case:?}: expected the pack's compliance to report {first:?}"
    );
}
