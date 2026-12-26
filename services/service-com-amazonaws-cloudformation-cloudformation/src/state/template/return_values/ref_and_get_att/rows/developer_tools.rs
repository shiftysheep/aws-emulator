// SPDX-License-Identifier: CC0-1.0

//! The AWS CodeBuild and AWS CodePipeline rows of [`super`]'s table — the report group, the
//! project, the pipeline and the webhook on one — carried in a file of their own so that family's
//! rows live together and [`super`] stays inside the line bound this project holds a file to.
//!
//! Each of the four is a type `super::super::provisioning` creates in the service that OWNS it, so
//! what each publishes is the identity that service keys the resource by: the ARNs below are the
//! ones it mints, both sides building them from the one account id this emulator mints and the
//! resource's own name.

use super::*;

/// `Ref` returns the report group's ARN, and `Fn::GetAtt`: `Arn`, the same value. This is the
/// type `super::super::provisioning` creates in CodeBuild itself, which then answers with the
/// report group's own ARN — the same ARN this computes, since both are built from the one
/// account id this emulator mints and the group's name, which is what CodeBuild forms a report
/// group's ARN over (`report_group_arn` in its own state module). That ARN is the identifier
/// every CodeBuild call on a report group takes (`BatchGetReportGroups(reportGroupArns)`,
/// `PutResourcePolicy(resourceArn)`), which is why it is this resource's physical id.
pub(super) fn report_group_return_values(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let arn = ::emulator_server::emulator_arn(
        CODEBUILD_ARN_NAMESPACE,
        region,
        &format!("{CODEBUILD_REPORT_GROUP_ARN_PATH}{name}"),
    );
    attributes.insert("Arn".to_string(), arn.clone());
    (arn, attributes)
}

/// "Ref returns the project name"; `Fn::GetAtt`: `Arn`. The same position the report group above
/// is in: `super::super::provisioning` creates the project in CodeBuild, which answers with the
/// project's own ARN — the same ARN this computes, since both are built from the one account id
/// this emulator mints and the project's name, which is how CodeBuild keys a project
/// (`project_arn` in its own state module).
pub(super) fn project_return_values(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    attributes.insert(
        "Arn".to_string(),
        ::emulator_server::emulator_arn(CODEBUILD_ARN_NAMESPACE, region, &format!("project/{name}")),
    );
    (name.to_string(), attributes)
}

/// "Ref returns the pipeline name"; `Fn::GetAtt`: `Arn`, `Version`. This is the type
/// `super::super::provisioning` creates in CodePipeline itself, which keys a pipeline by that name
/// — so the ARN computed here is the one that service mints (`pipeline_arn` in its own state
/// module): the bare pipeline name as the ARN's resource path, under the one account id this
/// emulator mints. The VERSION is CodePipeline's to allocate, so what this gives the resource is
/// the version a created pipeline carries ([`CODEPIPELINE_FIRST_PIPELINE_VERSION`]) and the create
/// reports the version that service really answered.
pub(super) fn pipeline_return_values(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    attributes.insert(
        "Arn".to_string(),
        ::emulator_server::emulator_arn(CODEPIPELINE_ARN_NAMESPACE, region, name),
    );
    attributes.insert(
        "Version".to_string(),
        CODEPIPELINE_FIRST_PIPELINE_VERSION.to_string(),
    );
    (name.to_string(), attributes)
}

/// "Ref returns the webhook name"; `Fn::GetAtt`: `Url`. The URL is the one CodePipeline generates
/// for the webhook, carrying a token minted in that service's own store, so it stands in until
/// `PutWebhook` has reported it and `super::super::provisioning` re-points it at what that service
/// answered.
pub(super) fn webhook_return_values(
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    attributes.insert("Url".to_string(), service_assigned_document(name, "Url"));
    (name.to_string(), attributes)
}
