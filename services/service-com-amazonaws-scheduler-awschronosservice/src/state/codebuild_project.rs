// SPDX-License-Identifier: CC0-1.0

//! The INVOCATION half of the templated AWS CodeBuild target: the `StartBuild` one
//! occurrence makes of the build project the target's ARN names.
//!
//! AWS CodeBuild `StartBuild` is one of the templated targets EventBridge Scheduler
//! publishes (the templated-target reference of this service's own user guide, which names
//! the target by `arn:<partition>:codebuild:<region>:<account>:project/<name>`), so a
//! schedule whose `Target$Arn` names a build PROJECT is invoked by starting a build of that
//! project — the same reading every other templated kind is invoked by
//! ([`super::invocation`]), where the ARN names the resource and the API is the one that
//! kind of resource is invoked by.
//!
//! What the schedule HANDS the target is the rest of that call: `Target$Input` is "the
//! text, or well-formed JSON, passed to the target", and the only thing a build start takes
//! beside the project is the SETTINGS this build overrides — "you can also start a build run
//! by overriding some of the build settings in the project. The overrides only apply for
//! that specific start build request" (`StartBuild`). So the payload is read as that
//! request's own members ([`START_BUILD_MEMBERS`]), and a schedule stating no `Input` of its
//! own overrides nothing and builds the project as it is stored.
//!
//! ## How the call is made
//!
//! Through the one statement of how an AWS API call is made in process
//! ([`integration::aws_sdk_call`]) rather than through a client of its own, because the call
//! is the SAME `codebuild:startBuild` a universal target names
//! (`arn:<partition>:scheduler:::aws-sdk:codebuild:startBuild`): one request document serves
//! the attempt and the dead-letter record of an attempt that failed
//! ([`start_build_request`]), so a schedule's CodeBuild invocation is one call written once,
//! whichever kind of target named it.
//!
//! The call goes nowhere outside this process and nowhere a caller chose: it is handed to the
//! emulator's own in-process callback, in the Region the target's own ARN names, and no field
//! of that ARN or of the payload is read as an address or dialled.
//!
//! ## What an answer means
//!
//! `StartBuild` answers "information about the build to be run" (`StartBuildOutput$build`),
//! so a call that NAMED the build it started delivered the occurrence and a call that named
//! none delivered nothing: that is a failed invocation ([`started`]), which the schedule's
//! retry policy and its dead-letter route then act on, rather than a success with no build
//! behind it.

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_sfn_awsstepfunctions::state::integration;

use crate::ops::types::Target;

use super::dead_letter::{
    failure_of_answer, failure_of_entry, unanswered, Attempt, UNREADABLE_FAILURE_CODE,
};

/// The ARN namespace of AWS CodeBuild, whose projects a schedule starts builds of
/// (`smithy_query(query="service_info")` of that service: `arnNamespace` `codebuild`).
pub(crate) const CODEBUILD_ARN_NAMESPACE: &str = "codebuild";

/// The resource type an AWS CodeBuild project's ARN names
/// (`arn:<partition>:codebuild:<region>:<account>:project/<name>`), which is the resource a
/// templated CodeBuild target addresses.
const PROJECT_RESOURCE_TYPE: &str = "project";

/// The IAM action this invocation performs: EventBridge Scheduler calls `StartBuild` for a
/// schedule whose target names a project, which is the permission its execution role has to
/// carry ("Actions defined by AWS CodeBuild", IAM Service Authorization Reference: the build
/// start publishes its permission under its own operation name).
pub(crate) const START_BUILD_ACTION: &str = "codebuild:StartBuild";

/// The SDK service id of AWS CodeBuild and the SDK's own name for the operation this
/// invocation makes, as the one statement of an in-process AWS call names a call
/// ([`integration::aws_sdk_call`]).
const CODEBUILD_SDK_SERVICE: &str = "codebuild";
/// See [`CODEBUILD_SDK_SERVICE`].
const START_BUILD_OPERATION: &str = "startBuild";

/// The member of the build start's request that names the project to build, as that model
/// spells it — "the name of the CodeBuild build project to start running a build",
/// `StartBuildInput`'s one `@required` member.
const PROJECT_NAME_MEMBER: &str = "projectName";

/// The member of the answer that names the build the call started.
const BUILD_MEMBER: &str = "build";
/// The member of that build that is its own id.
const BUILD_ID_MEMBER: &str = "id";

/// The lowest status that is not a success, which is where an answer carries a refusal
/// rather than the operation's own result.
const FIRST_ERROR_STATUS: u16 = 400;

/// Every member of `StartBuild`'s request BESIDE the project it names, in the model's own
/// spelling.
///
/// Read from that service's own model with
/// `smithy_query(query="operation",operation="StartBuild",model_path="services/
/// service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/
/// com-amazonaws-codebuild-codebuild-20161006.json")`: `StartBuildInput`'s members, less
/// `projectName`, which the TARGET's own ARN names rather than the payload.
///
/// The payload is a CALLER's text, so every member it names is carried as that model
/// declares it and a member the input shape does not declare is left out of the request
/// rather than sent to an operation that does not take it — the same reading the templated
/// ECS target gives its own payload ([`super::ecs_run_task`]). A required member of a nested
/// shape the document leaves out travels as it stands rather than being invented: what such
/// a document earns is AWS CodeBuild's own answer about it, which is what the invocation then
/// reports.
const START_BUILD_MEMBERS: [&str; 33] = [
    "artifactsOverride",
    "autoRetryLimitOverride",
    "buildStatusConfigOverride",
    "buildspecOverride",
    "cacheOverride",
    "certificateOverride",
    "computeTypeOverride",
    "debugSessionEnabled",
    "encryptionKeyOverride",
    "environmentTypeOverride",
    "environmentVariablesOverride",
    "fleetOverride",
    "gitCloneDepthOverride",
    "gitSubmodulesConfigOverride",
    "hostKernelOverride",
    "idempotencyToken",
    "imageOverride",
    "imagePullCredentialsTypeOverride",
    "insecureSslOverride",
    "logsConfigOverride",
    "privilegedModeOverride",
    "queuedTimeoutInMinutesOverride",
    "registryCredentialOverride",
    "reportBuildStatusOverride",
    "secondaryArtifactsOverride",
    "secondarySourcesOverride",
    "secondarySourcesVersionOverride",
    "serviceRoleOverride",
    "sourceAuthOverride",
    "sourceLocationOverride",
    "sourceTypeOverride",
    "sourceVersion",
    "timeoutInMinutesOverride",
];

/// Whether `parsed` names an AWS CodeBuild PROJECT, which is the resource a templated
/// CodeBuild target addresses.
///
/// A project's ARN names the project directly (`project/<name>`): an ARN of that service
/// naming another of its resources — a BUILD, a report group, a fleet — names no target this
/// module starts a build for, so a schedule pointed at one invokes nothing rather than being
/// built against a project read out of it.
pub(crate) fn names_project(parsed: &::service_common::arn::Arn<'_>) -> bool {
    if parsed.vendor != CODEBUILD_ARN_NAMESPACE
        || parsed.resource_type() != PROJECT_RESOURCE_TYPE
    {
        return false;
    }
    parsed
        .resource
        .strip_prefix(PROJECT_RESOURCE_TYPE)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|name| !name.is_empty() && !name.contains(['/', ':']))
}

/// The `StartBuild` request one occurrence of this target makes.
///
/// The ONE statement of that request: the attempt is made with it ([`start_build`]) and an
/// attempt that failed is dead-lettered as it ([`super::invocation`]), so the document a
/// client resubmits to replay the invocation is the request the invocation was made with.
///
/// The project is the one the TARGET's ARN names, which that member takes as readily as a
/// name — `StartBuildInput$projectName` targets a plain string, and every project-addressing
/// member of that model takes a project's name or its ARN — so a payload naming a project of
/// its own does not move the build onto another project. Every other member the payload
/// states is carried with the value it states, and a member it leaves out is left absent
/// rather than filled in here: the project's own stored settings are that operation's to
/// apply.
pub(crate) fn start_build_request(target: &Target, payload: &str) -> Value {
    let mut request = Map::new();
    request.insert(
        PROJECT_NAME_MEMBER.to_string(),
        Value::String(target.arn.clone()),
    );
    for (member, value) in stated_overrides(target, payload) {
        request.insert(member.to_string(), value);
    }
    Value::Object(request)
}

/// The members of the build start's request the schedule's payload states, or none at all
/// for a target carrying no `Input` of its own, or a payload that is no JSON object.
///
/// A target stating no `Input` is handed this service's own default event
/// ([`super::default_event`]) rather than a request, so a payload is read as the call's
/// members only where the schedule WROTE one — the same guard the templated ECS target
/// applies to its own overrides. Member names are matched without regard to case, because
/// an AWS SDK request document keys the same member with its first character upper-cased
/// (`ProjectName` beside `projectName`), and what is carried is the spelling the invoked
/// model declares.
fn stated_overrides(target: &Target, payload: &str) -> Vec<(&'static str, Value)> {
    if target
        .input
        .as_deref()
        .is_none_or(|input| input.trim().is_empty())
    {
        return Vec::new();
    }
    let Some(written) = ::serde_json::from_str::<Value>(payload)
        .ok()
        .and_then(|document| document.as_object().cloned())
    else {
        return Vec::new();
    };
    START_BUILD_MEMBERS
        .iter()
        .filter_map(|member| {
            let (_, value) = written
                .iter()
                .find(|(written, _)| written.eq_ignore_ascii_case(member))?;
            Some((*member, value.clone()))
        })
        .collect()
}

/// Start the build this target describes, and answer what the call came to.
///
/// `signing` is the session of the schedule's execution role the call is made as
/// ([`super::target_role_session`]): AWS CodeBuild resolves it as the caller, which is what it
/// authorizes the start against and what the build it starts reports as the entity that
/// started it. `None` leaves the call signed with this emulator's own credential.
pub(crate) async fn start_build(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    target: &Target,
    payload: &str,
    signing: Option<&super::RoleSession>,
) -> Attempt {
    let request = start_build_request(target, payload);
    let call = match integration::aws_sdk_call(CODEBUILD_SDK_SERVICE, START_BUILD_OPERATION) {
        Ok(call) => call,
        Err(why) => return Attempt::NotAttempted(why),
    };
    let answered =
        match integration::call_answered_as(callback, region, &call, &request, signing).await {
            Ok(answered) => answered,
            // The call was made and nothing came back: that establishes nothing about the
            // request, so it is reported as a failure another attempt could still come to
            // something else for.
            Err(why) => return Attempt::Failed(unanswered(&why)),
        };
    if ::service_common::in_process_refusal::is_transport_refusal(answered.payload()) {
        return Attempt::NotAttempted(
            "no service of this emulator served the build this CodeBuild target names".to_string(),
        );
    }
    if answered.status() >= FIRST_ERROR_STATUS {
        return Attempt::Failed(failure_of_answer(&answered));
    }
    started(answered.payload())
}

/// What an ACCEPTED answer means for the occurrence: a call that named the build it started
/// delivered the occurrence, and one that named none started nothing.
///
/// A started build is named by its own `id`, so an answer carrying none is a FAILED
/// invocation — reported under [`UNREADABLE_FAILURE_CODE`], the code this service reports a
/// failure it could not read the class of under — and is retried, dead-lettered and counted
/// like any other delivery the target did not accept, rather than a success with no build
/// behind it.
fn started(payload: &[u8]) -> Attempt {
    let named = ::serde_json::from_slice::<Value>(payload)
        .ok()
        .as_ref()
        .and_then(|answered| answered.get(BUILD_MEMBER))
        .and_then(|build| build.get(BUILD_ID_MEMBER))
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty());
    if named {
        return Attempt::Delivered;
    }
    Attempt::Failed(failure_of_entry(
        UNREADABLE_FAILURE_CODE,
        "AWS CodeBuild named no build for this start.",
        false,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A target whose ARN is `arn` and whose `Input` is `input`.
    fn target(arn: &str, input: Option<&str>) -> Target {
        Target {
            arn: arn.to_string(),
            role_arn: format!(
                "arn:aws:iam::{}:role/scheduled",
                ::engine::emulator_account_id()
            ),
            input: input.map(str::to_string),
            ..Target::default()
        }
    }

    /// RULE: only a project's own ARN names this target — an ARN of another of this
    /// service's resources, or of another service, names no build to start.
    #[test]
    fn only_a_projects_own_arn_names_this_target() {
        // (case, the Target.Arn, whether it names a project)
        let rows: [(&str, &str, bool); 7] = [
            (
                "a project of this account",
                "arn:aws:codebuild:eu-west-2:000000000000:project/nightly",
                true,
            ),
            (
                "a project whose name carries the characters a name may",
                "arn:aws:codebuild:us-east-1:000000000000:project/a-build_0",
                true,
            ),
            (
                "a BUILD of a project rather than the project",
                "arn:aws:codebuild:eu-west-2:000000000000:build/nightly:1b2c",
                false,
            ),
            (
                "a report group of the same service",
                "arn:aws:codebuild:eu-west-2:000000000000:report-group/nightly",
                false,
            ),
            (
                "the resource type with no name after it",
                "arn:aws:codebuild:eu-west-2:000000000000:project/",
                false,
            ),
            (
                "a project ARN of another service's namespace",
                "arn:aws:codepipeline:eu-west-2:000000000000:project/nightly",
                false,
            ),
            (
                "a queue, which another kind of target names",
                "arn:aws:sqs:eu-west-2:000000000000:a-queue",
                false,
            ),
        ];
        for (case, arn, expected) in rows {
            let parsed = ::service_common::arn::parse(arn)
                .unwrap_or_else(|| panic!("case {case:?}: {arn} is an ARN"));
            let named = names_project(&parsed);
            assert_eq!(
                named, expected,
                "case {case:?}: expected names_project={expected}, got {named}"
            );
        }
    }

    /// RULE: the request is the project the target's ARN names, with the members the
    /// schedule's payload states carried as the invoked model spells them — and nothing the
    /// input shape does not declare.
    #[test]
    fn the_request_is_the_project_and_the_overrides_the_payload_states() {
        let arn = "arn:aws:codebuild:eu-west-2:000000000000:project/nightly";
        // (case, the Target.Input, the payload the occurrence carries, the request made)
        let rows: [(&str, Option<&str>, &str, Value); 6] = [
            (
                "a payload stating one override, in the model's own spelling",
                Some(r#"{"environmentVariablesOverride":[{"name":"STAGE","value":"beta"}]}"#),
                r#"{"environmentVariablesOverride":[{"name":"STAGE","value":"beta"}]}"#,
                ::serde_json::json!({
                    "projectName": arn,
                    "environmentVariablesOverride": [{"name": "STAGE", "value": "beta"}],
                }),
            ),
            (
                "the same override keyed as an AWS SDK request document keys it",
                Some(r#"{"EnvironmentVariablesOverride":[{"Name":"STAGE","Value":"beta"}]}"#),
                r#"{"EnvironmentVariablesOverride":[{"Name":"STAGE","Value":"beta"}]}"#,
                ::serde_json::json!({
                    "projectName": arn,
                    "environmentVariablesOverride": [{"Name": "STAGE", "Value": "beta"}],
                }),
            ),
            (
                "several overrides of different kinds",
                Some(r#"{"sourceVersion":"main","timeoutInMinutesOverride":20}"#),
                r#"{"sourceVersion":"main","timeoutInMinutesOverride":20}"#,
                ::serde_json::json!({
                    "projectName": arn,
                    "sourceVersion": "main",
                    "timeoutInMinutesOverride": 20,
                }),
            ),
            (
                "a payload naming a project of its own, which the target's ARN decides",
                Some(r#"{"projectName":"another-project","buildspecOverride":"version: 0.2"}"#),
                r#"{"projectName":"another-project","buildspecOverride":"version: 0.2"}"#,
                ::serde_json::json!({
                    "projectName": arn,
                    "buildspecOverride": "version: 0.2",
                }),
            ),
            (
                "a payload naming a member the build start's input does not declare",
                Some(r#"{"notAMember":"x","imageOverride":"aws/codebuild/standard:7.0"}"#),
                r#"{"notAMember":"x","imageOverride":"aws/codebuild/standard:7.0"}"#,
                ::serde_json::json!({
                    "projectName": arn,
                    "imageOverride": "aws/codebuild/standard:7.0",
                }),
            ),
            (
                // A target stating no `Input` is handed the default event, which is no
                // request: the build runs the project as it is stored.
                "no Input at all, so the occurrence carries the default event",
                None,
                r#"{"version":"0","id":"ffffffff","detail-type":"Scheduled Event"}"#,
                ::serde_json::json!({ "projectName": arn }),
            ),
        ];
        for (case, input, payload, expected) in rows {
            let made = start_build_request(&target(arn, input), payload);
            assert_eq!(
                made, expected,
                "case {case:?}: expected the request {expected}, got {made}"
            );
        }
    }

    /// RULE: a build is delivered only where the answer NAMED the build it started.
    #[test]
    fn a_build_is_started_only_where_the_answer_names_it() {
        // (case, the answer's body, whether the occurrence was delivered)
        let rows: [(&str, &str, bool); 4] = [
            (
                "an answer naming the build it started",
                r#"{"build":{"id":"nightly:1b2c","arn":"arn:aws:codebuild:eu-west-2:000000000000:build/nightly:1b2c"}}"#,
                true,
            ),
            ("an answer carrying no build at all", r#"{}"#, false),
            (
                "an answer whose build carries no id",
                r#"{"build":{"buildStatus":"IN_PROGRESS"}}"#,
                false,
            ),
            ("an answer that is no document", "not a document", false),
        ];
        for (case, payload, expected) in rows {
            let delivered = matches!(started(payload.as_bytes()), Attempt::Delivered);
            assert_eq!(
                delivered, expected,
                "case {case:?}: expected delivered={expected}, got {delivered}"
            );
        }
    }
}
