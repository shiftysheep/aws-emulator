// SPDX-License-Identifier: CC0-1.0

//! The conformance pack a recorded probe deploys, read back through
//! `DescribeConformancePackStatus` end to end over the wire.
//!
//! The rule pinned here is the one every status row follows: the row reports how far the
//! deployment the pack last had requested has got — its creation first, then the one a
//! second deployment of the same pack re-requests, which keeps reporting the pack's
//! creation states — and it carries a
//! `ConformancePackStatusReason` exactly where that deployment FAILED and a `StackArn`
//! exactly where a CloudFormation stack backs the pack. The template here is the shape a
//! recorded probe sends: ONE `AWS::Config::ConfigRule` declaring an Amazon Web Services
//! managed rule by its source identifier, with no input parameters and no delivery
//! location — a declaration this account can create, so the deployment is performed, the
//! row carries no reason, and the rules the template declared exist.
//!
//! Every case drives the emulator the way a client does: an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds, using the `Emulator`
//! harness `config_setup_and_rule_loop` defines, and every wait is for the CONDITION a
//! deployment settling is.

use serde_json::json;
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    conformance_pack_rule_name, CONFORMANCE_PACK_STATE_CREATE_COMPLETE,
    CONFORMANCE_PACK_TYPE_CUSTOM,
};

use crate::config_setup_and_rule_loop::Emulator;
use crate::conformance_pack_rule_names::rule_names;
use crate::conformance_pack_type_and_stack_identity::settled;

/// The resource type a conformance pack template declares a Config rule as, from
/// `PutConformancePack`'s own model doc ("You can use a YAML template with two resource
/// types: Config rule (`AWS::Config::ConfigRule`) and remediation action
/// (`AWS::Config::RemediationConfiguration`)").
const CONFIG_RULE_TYPE: &str = "AWS::Config::ConfigRule";

/// A template declaring one managed Config rule, as a probe writes one: the logical id,
/// the rule name and the managed rule's source identifier.
fn managed_rule_template(logical_id: &str, rule_name: &str, source_identifier: &str) -> String {
    format!(
        "Resources:\n  {logical_id}:\n    Type: {CONFIG_RULE_TYPE}\n    Properties:\n      \
         ConfigRuleName: {rule_name}\n      Source:\n        Owner: AWS\n        \
         SourceIdentifier: {source_identifier}\n"
    )
}

#[tokio::test]
async fn a_probes_managed_rule_pack_deploys_and_reports_the_deployment_it_is_running() {
    // The rows differ along the managed rule the template declares and the rule name it
    // gives it, which is what the deployment creates the rule under. The identifiers are
    // Config managed rules named by `Source$SourceIdentifier`.
    let rows: [(&str, &str, &str, &str); 3] = [
        (
            "an account-level password policy rule",
            "IAMPasswordPolicy",
            "probe-iam-pwd-rule",
            "IAM_PASSWORD_POLICY",
        ),
        (
            "a bucket-level rule under another logical id",
            "S3Versioning",
            "probe-s3-versioning-rule",
            "S3_BUCKET_VERSIONING_ENABLED",
        ),
        (
            "a rule whose declared name is the pack's own shape",
            "ProcessCheck",
            "probe-process-check-rule",
            "AWS_CONFIG_PROCESS_CHECK",
        ),
    ];

    for (case, logical_id, rule_name, source_identifier) in rows {
        let emulator = Emulator::new();
        let pack = "probe-pack";
        emulator
            .ok(
                "PutConformancePack",
                &json!({
                    "ConformancePackName": pack,
                    "TemplateBody": managed_rule_template(logical_id, rule_name, source_identifier),
                }),
            )
            .await;

        let created = settled(case, &emulator, pack).await;
        assert_eq!(
            created["ConformancePackState"].as_str(),
            Some(CONFORMANCE_PACK_STATE_CREATE_COMPLETE),
            "case {case:?}: a declaration the account can create deploys, got {created}"
        );
        assert!(
            created["ConformancePackStatusReason"].is_null(),
            "case {case:?}: a deployment that was performed carries no failure reason, got \
             {created}"
        );
        assert!(
            created["StackArn"].as_str().is_some(),
            "case {case:?}: a deployment that was performed created the stack, got {created}"
        );
        assert_eq!(
            created["Type"].as_str(),
            Some(CONFORMANCE_PACK_TYPE_CUSTOM),
            "case {case:?}: a pack deployed from a template is the account's own, got {created}"
        );
        let pack_id = created["ConformancePackId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the pack id, got {created}"))
            .to_string();
        // The deployment CREATED the rule the template declared: the pack's success is
        // backed by the account's own rules.
        let names = rule_names(case, &emulator).await;
        assert_eq!(
            names,
            vec![conformance_pack_rule_name(rule_name, &pack_id)],
            "case {case:?}: expected the declared rule to exist, got {names:?}"
        );

        // Deploying the same pack again redeploys it, which the row reports by keeping the
        // pack's creation states — the pack keeps its identity and its stack.
        emulator
            .ok(
                "PutConformancePack",
                &json!({
                    "ConformancePackName": pack,
                    "TemplateBody": managed_rule_template(logical_id, rule_name, source_identifier),
                }),
            )
            .await;
        let updated = settled(case, &emulator, pack).await;
        assert_eq!(
            updated["ConformancePackState"].as_str(),
            Some(CONFORMANCE_PACK_STATE_CREATE_COMPLETE),
            "case {case:?}: a redeployed pack keeps reporting its creation states, got {updated}"
        );
        assert_eq!(
            (
                updated["ConformancePackId"].as_str(),
                updated["StackArn"].as_str(),
            ),
            (
                created["ConformancePackId"].as_str(),
                created["StackArn"].as_str(),
            ),
            "case {case:?}: an update keeps the pack's identity and stack, got {updated}"
        );
    }
}
