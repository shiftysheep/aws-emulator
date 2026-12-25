// SPDX-License-Identifier: CC0-1.0

//! AWS CodeBuild's own wire facts, for the calls this emulator makes to it: the build a
//! `Task` state starts, the batch build it starts, the builds it deletes, and every other
//! operation of that API either integration family names.
//!
//! `arn:aws:states:::codebuild:<action>` names one of those calls through the OPTIMIZED
//! integration family and `arn:aws:states:::aws-sdk:codebuild:<action>` names the same call
//! through the AWS SDK one, as does Amazon EventBridge Scheduler's target for a build start —
//! its UNIVERSAL target, written the same way, and its TEMPLATED CodeBuild target, which names
//! the project and resolves the call here ([`super::aws_sdk_call`]). So this service's entry is
//! carried in [`super::APIS`], the table the optimized family is looked up in, and the AWS SDK
//! family reaches that same entry under its own token for the service
//! ([`super::sdk_or_optimized_api`]) — one statement of one service's wire facts, whichever
//! `Resource` names them.
//!
//! Its protocol is `awsJson1_1`, so every operation it models takes the same request shape
//! and the action of a `Resource` names the operation: there are no per-operation bindings to
//! state.
//!
//! The run-a-job (`.sync`) form of the build start has no [`super::RUN_A_JOB`] entry, so
//! `arn:aws:states:::codebuild:startBuild.sync` is still reported as a job nothing was started
//! for ([`super::read`]): that pattern reports the build under a member of its own, which the
//! report of a job in that catalogue is a path INTO the reporting call's answer rather than a
//! document built around it, so the job is left unreported rather than reported in a shape
//! this service does not answer.

use super::*;

/// This service's ARN namespace, its signing name and its endpoint prefix, which are the same
/// label.
pub(super) const CODEBUILD_NAMESPACE: &str = "codebuild";

/// The `<namespace>:<action>` an integration call on the build start is keyed by, which is the
/// key its [`super::TARGET_RESOURCES`] entry is carried under — the key the optimized family's
/// `codebuild:startBuild`, the AWS SDK family's `aws-sdk:codebuild:startBuild` and a schedule's
/// target naming the same call all resolve to ([`super::read`]).
pub(super) const CODEBUILD_START_BUILD_INTEGRATION: &str = "codebuild:startBuild";

/// The same key for the start of a BATCH build, which both families name the same way.
pub(super) const CODEBUILD_START_BUILD_BATCH_INTEGRATION: &str = "codebuild:startBuildBatch";

/// The member of the build start's request that names the project the call acts on, as that
/// model spells it — "the name of the CodeBuild build project to start running a build",
/// `StartBuildInput`'s one `@required` member, and the one `@required` member of
/// `StartBuildBatchInput` under the same name
/// (`smithy_query(query="operation",operation="StartBuild,StartBuildBatch",
/// model_path="services/
/// service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/
/// com-amazonaws-codebuild-codebuild-20161006.json")`).
pub(super) const CODEBUILD_PROJECT_NAME_MEMBER: &str = "projectName";

/// A build PROJECT, named by the `projectName` the build start takes.
///
/// The member is the project's name rather than its ARN, and that ARN writes the name under
/// the `project` resource type, which is the form AWS CodeBuild mints and reports
/// (`service-com-amazonaws-codebuild-codebuild-20161006`'s `state::project_arn`), so the
/// resource an access request over one is taken on is minted from it.
pub(super) const CODEBUILD_PROJECT: TargetNaming = TargetNaming::Named {
    service: CODEBUILD_NAMESPACE,
    prefix: "project/",
};

/// AWS CodeBuild, for the calls this crate makes to it: a `Task` state whose `Resource` names
/// one of its operations through either integration family, and an EventBridge Scheduler
/// target that names the build start.
///
/// `services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/
/// com-amazonaws-codebuild-codebuild-20161006.json`
/// (`smithy_query(query="service_info")`): awsJson1_1, sigv4Name `codebuild`, endpointPrefix
/// `codebuild`, arnNamespace `codebuild`, sdkId `CodeBuild`, service shape
/// `CodeBuild_20161006`.
pub(super) const CODEBUILD_API: Api = Api {
    namespace: CODEBUILD_NAMESPACE,
    action_prefix: None,
    signing_name: CODEBUILD_NAMESPACE,
    endpoint_prefix: CODEBUILD_NAMESPACE,
    wire: Wire::Json {
        target_prefix: "CodeBuild_20161006",
        version: "1.1",
    },
    sdk_id: "CodeBuild",
    error_prefix: "CodeBuild",
    // The AWS SDK names the service `CodeBuild`, which its own `CodeBuild` client carries.
    sdk_error_prefix: "CodeBuild",
    // The client class `AWSCodeBuildClient`, whose base exception is `AWSCodeBuildException`;
    // the model's service shape carries the API's date (`CodeBuild_20161006`), which the SDK's
    // own names do not.
    sdk_client: "AWSCodeBuild",
    sdk_exception: "AWSCodeBuildException",
    // `StartBuild` models only this service's own account-limit, input and not-found faults
    // and no access error at all (`smithy_query(query="operation",operation="StartBuild")` on
    // that model), so a call its caller may not make is answered by AWS's authorization layer
    // in the terms this service's own front door words it in: the AWS-common code, under a
    // Forbidden.
    access_denied_status: TARGET_FORBIDDEN_STATUS,
    access_denied_code: COMMON_ACCESS_DENIED_CODE,
    lowercases_refused_action: false,
    // `StartBuild`'s input: `projectName`, `environmentVariablesOverride`,
    // `buildspecOverride`. No member of it carries a `jsonName`, and none is spelled in a way
    // case-folding its first character does not produce, so no [`super::MODEL_MEMBERS`] entry
    // is needed.
    member_case: MemberCase::LowerCamel,
    query_compatible: false,
    models_errors: true,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region a row's call is made in, which an access request's resource ARN carries.
    const REGION: &str = "eu-west-2";

    /// RULE: the optimized family's `Resource` names this service by its ARN namespace and the
    /// AWS SDK family's by its SDK id lower-cased, and BOTH reach every operation of it —
    /// its protocol being an AWS JSON one, whose every operation takes the same request shape,
    /// so the action of a `Resource` names the operation and nothing is stated per action.
    #[test]
    fn either_family_names_every_operation_of_this_service() {
        assert_eq!(
            CODEBUILD_API.sdk_token(),
            CODEBUILD_NAMESPACE,
            "the family's token for this service is its SDK id lower-cased, got {:?}",
            CODEBUILD_API.sdk_token()
        );
        // (case, the action a `Resource` names, the operation it is a call on)
        let rows: [(&str, &str, &str); 5] = [
            ("the build start", "startBuild", "StartBuild"),
            ("the batch build start", "startBuildBatch", "StartBuildBatch"),
            ("the batched delete", "batchDeleteBuilds", "BatchDeleteBuilds"),
            ("the stop of one build", "stopBuild", "StopBuild"),
            // An action no code here names, which the same reading reaches.
            ("the batched read of builds", "batchGetBuilds", "BatchGetBuilds"),
        ];
        for (case, action, operation) in rows {
            for (family, resource) in [
                (Family::Optimized, format!("arn:aws:states:::codebuild:{action}")),
                (
                    Family::AwsSdk,
                    format!("arn:aws:states:::aws-sdk:codebuild:{action}"),
                ),
            ] {
                let call = read(&resource).unwrap_or_else(|unread| {
                    panic!("case {case:?} through {resource}: expected a call, got {unread:?}")
                });
                assert_eq!(
                    (call.api.namespace, call.operation.as_str(), call.family),
                    (CODEBUILD_NAMESPACE, operation, family),
                    "case {case:?} through {resource}: expected the {operation} of AWS \
                     CodeBuild named by {family:?}, got {:?}",
                    call.described()
                );
            }
        }
    }

    /// RULE: the access request a build start is subject to is the action that operation
    /// publishes over the project its `projectName` names — minted under the `project`
    /// resource type in the Region the call is made in for a request naming the project by
    /// NAME, and the ARN itself for one naming it that way.
    #[test]
    fn the_access_request_is_the_project_the_request_names() {
        let account = ::engine::emulator_account_id();
        // (case, the request, the resource the access request is over)
        let rows: [(&str, Value, Option<String>); 4] = [
            (
                "a project named by name, in the model's own spelling",
                ::serde_json::json!({ "projectName": "nightly" }),
                Some(format!(
                    "arn:aws:codebuild:{REGION}:{account}:project/nightly"
                )),
            ),
            (
                "the same member keyed as an AWS SDK request document keys it",
                ::serde_json::json!({ "ProjectName": "nightly" }),
                Some(format!(
                    "arn:aws:codebuild:{REGION}:{account}:project/nightly"
                )),
            ),
            (
                "a project named by its own ARN, of another Region and account",
                ::serde_json::json!({
                    "projectName": "arn:aws:codebuild:us-east-1:000000000000:project/other",
                }),
                Some("arn:aws:codebuild:us-east-1:000000000000:project/other".to_string()),
            ),
            (
                "a request naming no project at all",
                ::serde_json::json!({ "sourceVersion": "main" }),
                None,
            ),
        ];
        // Both starts act on the project their request names, and each publishes its
        // permission under its own operation name.
        for (action, operation) in [
            ("startBuild", "StartBuild"),
            ("startBuildBatch", "StartBuildBatch"),
        ] {
            for (case, request, expected) in &rows {
                // Both families name the same call on the same resource, so each row is
                // decided through both.
                for resource in [
                    format!("arn:aws:states:::codebuild:{action}"),
                    format!("arn:aws:states:::aws-sdk:codebuild:{action}"),
                ] {
                    let call = read(&resource).expect("the start names a call");
                    let asked = access_request(&call, request, REGION);
                    let expected = expected
                        .clone()
                        .map(|project| (format!("codebuild:{operation}"), project));
                    assert_eq!(
                        asked, expected,
                        "case {case:?} through {resource}: expected the access request \
                         {expected:?}, got {asked:?}"
                    );
                }
            }
        }
    }

    /// RULE: a build start's request document carries the invoked model's own members at EVERY
    /// level, because every shape in that operation's input closure is a structure, a list, an
    /// enum or a scalar — so the overrides a caller writes the way an AWS SDK request document
    /// keys them reach the members the model declares.
    #[test]
    fn the_build_starts_request_is_spelled_as_the_model_spells_it() {
        let call = read("arn:aws:states:::aws-sdk:codebuild:startBuild")
            .expect("the build start names a call");
        // (case, the request as written, the document the call carries)
        let rows: [(&str, Value, Value); 3] = [
            (
                "the request keyed as an AWS SDK request document keys it",
                ::serde_json::json!({
                    "ProjectName": "nightly",
                    "EnvironmentVariablesOverride": [
                        { "Name": "STAGE", "Value": "beta", "Type": "PLAINTEXT" }
                    ],
                }),
                ::serde_json::json!({
                    "projectName": "nightly",
                    "environmentVariablesOverride": [
                        { "name": "STAGE", "value": "beta", "type": "PLAINTEXT" }
                    ],
                }),
            ),
            (
                "the same request already written as the model spells it",
                ::serde_json::json!({
                    "projectName": "nightly",
                    "environmentVariablesOverride": [
                        { "name": "STAGE", "value": "beta" }
                    ],
                }),
                ::serde_json::json!({
                    "projectName": "nightly",
                    "environmentVariablesOverride": [
                        { "name": "STAGE", "value": "beta" }
                    ],
                }),
            ),
            (
                "an override nested two levels down",
                ::serde_json::json!({
                    "ProjectName": "nightly",
                    "ArtifactsOverride": { "Type": "NO_ARTIFACTS" },
                    "LogsConfigOverride": {
                        "CloudWatchLogs": { "Status": "ENABLED", "GroupName": "builds" }
                    },
                }),
                ::serde_json::json!({
                    "projectName": "nightly",
                    "artifactsOverride": { "type": "NO_ARTIFACTS" },
                    "logsConfigOverride": {
                        "cloudWatchLogs": { "status": "ENABLED", "groupName": "builds" }
                    },
                }),
            ),
        ];
        for (case, written, expected) in rows {
            let sent = wire_request(&call, &written);
            assert_eq!(
                sent, expected,
                "case {case:?}: expected the request {expected}, got {sent}"
            );
        }
    }
}
