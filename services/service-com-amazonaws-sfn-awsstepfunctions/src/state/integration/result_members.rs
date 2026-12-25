// SPDX-License-Identifier: CC0-1.0

//! WHICH levels of an integration's ANSWER carry the invoked model's own members, and so
//! are re-spelled into the convention a `Task` state reads its result in.
//!
//! The result of a service integration is the invoked operation's response document, read
//! in the integration's own convention whatever the invoked model spells its members in
//! ([`task_result`]). Below the top level a response usually carries a caller's DATA beside
//! the operation's members — the attributes of an item, the output document of a child
//! execution — and data is never re-spelled, which is why the general rule re-spells the
//! top level and the nested STRUCTURES the wire marks as the model's own.
//!
//! An operation whose OUTPUT shape nests only structures, lists and scalars carries no such
//! data: every member name in its answer is a member of that model, at every level, so the
//! whole of it is that operation's to spell — including the members of the structures a
//! LIST carries, which the general rule leaves alone. Whether an output is shaped that way
//! is a fact of the INVOKED model, which this crate cannot read, so it is stated per
//! integration here ([`RESULT_MEMBERS_THROUGHOUT`]) from that model's own shape closure —
//! the answering twin of the request's own [`MEMBERS_THROUGHOUT`] — beside the members of
//! such an answer whose value IS a map of the caller's own keys, whose keys are data and are
//! reported as the invoked service answered them.

use super::*;

/// The integrations whose calls answer the invoked model's own members at EVERY level,
/// each with the members of those answers whose VALUE is a MAP keyed by the caller's own
/// keys ([`MEMBERS_THROUGHOUT`] states the same two facts of a REQUEST).
///
/// Amazon ECS's task calls are one: `RunTask` answers the `tasks` it placed beside the
/// `failures` of the placements it could not make, `DescribeTasks` answers the same `tasks`,
/// and every shape in those outputs' closures is a structure, a list or a scalar — the
/// attachments' details, the containers, the overrides and the tags are each a list of
/// two-member structures, and there is no map keyed by a caller's own keys anywhere in them
/// (`smithy_query(query="closure",operation="RunTask,DescribeTasks",model_path="services/
/// service-com-amazonaws-ecs-amazonec2containerservicev20141113/smithy-model/
/// com-amazonaws-ecs-amazonec2containerservicev20141113.json")`). So a task over that
/// integration reports `Tasks[0].TaskArn` and `Tasks[0].Containers[0].ExitCode`, which is
/// what a `ResultSelector`, a `ResultPath` or a later state's path addresses, rather than
/// the wire's own spelling below the first level.
///
/// AWS Batch's job calls are the second: `SubmitJob` answers the job it accepted and
/// `DescribeJobs` the `JobDetail` of each job asked about, whose closure nests the attempts,
/// the container, the node and EKS details, the retry strategy and the timeout — every one
/// of them a structure, a list, an enum or a scalar — beside the same members that are maps
/// of the caller's own keys as the submission's (`smithy_query(query="closure",
/// operation="SubmitJob,DescribeJobs",model_path="services/
/// service-com-amazonaws-batch-awsbatchv20160810/smithy-model/
/// com-amazonaws-batch-awsbatchv20160810.json")`): the job's `parameters` and `tags`, and a
/// pod's `labels` and `annotations` and a container's resource `limits` and `requests`. So a
/// `.sync` task over it reports `Status`, `Container.ExitCode` and
/// `Attempts[0].Container.ExitCode`, while the keys of those maps are reported as the job
/// carries them.
///
/// AWS CodeBuild's build starts are the third: `StartBuild` answers the `Build` it started and
/// `StartBuildBatch` the `BuildBatch`, whose closures nest the phases, the source, the
/// artifacts, the cache, the environment, the logs, the network interface, the exported
/// environment variables and the build groups — every one of them a structure, a list, an enum
/// or a scalar, with no map keyed by a caller's own keys anywhere in them
/// (`smithy_query(query="closure",operation="StartBuild,StartBuildBatch",
/// model_path="services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/
/// com-amazonaws-codebuild-codebuild-20161006.json")`). So a task over either reports
/// `Build.Id`, `Build.BuildStatus` and `Build.Environment.EnvironmentVariables[0].Name`, which
/// is what a `ResultSelector`, a `ResultPath` or a later state's path addresses.
///
/// One entry per INTEGRATION rather than per operation, because the calls a run-a-job
/// pattern makes for itself — the one that REPORTS the job and the one that STOPS it —
/// answer the same model's shapes as the call that started it, and a task's result and the
/// cause of its failure are read in one convention.
const RESULT_MEMBERS_THROUGHOUT: &[(&str, &[&str])] = &[
    (ECS_RUN_TASK_INTEGRATION, &[]),
    (
        batch::SUBMIT_JOB_INTEGRATION,
        &[
            "parameters",
            "tags",
            "labels",
            "annotations",
            "limits",
            "requests",
        ],
    ),
    (codebuild::CODEBUILD_START_BUILD_INTEGRATION, &[]),
    (codebuild::CODEBUILD_START_BUILD_BATCH_INTEGRATION, &[]),
];

/// The members of `integration`'s answers whose value is a map keyed by the caller's own
/// keys, for an integration that answers the invoked model's own members at every level
/// ([`RESULT_MEMBERS_THROUGHOUT`]); `None` for every other integration, whose answer is read
/// the general way.
#[must_use]
pub fn result_members_throughout(integration: &str) -> Option<&'static [&'static str]> {
    RESULT_MEMBERS_THROUGHOUT
        .iter()
        .find(|(named, _)| *named == integration)
        .map(|(_, keyed_by_the_caller)| *keyed_by_the_caller)
}

/// The document a `Task` state REPORTS for an answer of the integration `integration`:
/// [`task_result`] for the integrations whose answers carry a caller's data below the top
/// level, and every level of it re-spelled for the ones whose answers are the operation's
/// own members throughout.
///
/// `None` names no integration at all — a call no `Resource` of the optimized family named
/// — which is read the general way.
#[must_use]
pub fn task_result_of(integration: Option<&str>, answer: &Value) -> Value {
    match integration.and_then(result_members_throughout) {
        Some(keyed_by_the_caller) => respelled_throughout("", answer, keyed_by_the_caller),
        None => task_result(answer),
    }
}

/// `answer` with every member name in it, at every level, under the spelling a service
/// integration's result is written in (PascalCase).
///
/// The elements of a list are re-spelled one by one, because a list of structures carries
/// one of the model's shapes per element; a scalar is carried as it stands, a VALUE being
/// the account's own and nothing here reading it. The wire's TYPE DISCRIMINATOR is the
/// protocol's tag rather than a member of the response, so it is no part of the result at
/// any level, exactly as [`task_result`] has it.
///
/// `keyed_by_the_caller` names the members whose value is a MAP of the caller's own keys,
/// and `member` is the one this value sits under: such a value is reported exactly as the
/// invoked service answered it, keys and all, those keys being data rather than members of
/// any shape.
fn respelled_throughout(member: &str, answer: &Value, keyed_by_the_caller: &[&str]) -> Value {
    if keyed_by_the_caller.contains(&member) {
        return answer.clone();
    }
    match answer {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(member, _)| member.as_str() != TYPE_DISCRIMINATOR)
                .map(|(member, value)| {
                    (
                        MemberCase::Pascal.spell(member),
                        respelled_throughout(member, value, keyed_by_the_caller),
                    )
                })
                .collect(),
        ),
        Value::Array(elements) => Value::Array(
            elements
                .iter()
                .map(|element| respelled_throughout(member, element, keyed_by_the_caller))
                .collect(),
        ),
        scalar => scalar.clone(),
    }
}
