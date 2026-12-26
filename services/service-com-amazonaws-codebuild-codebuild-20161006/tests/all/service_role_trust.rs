// SPDX-License-Identifier: CC0-1.0

//! CodeBuild's service-role check, across the two services it spans.
//!
//! RULE: a build project RUNS AS the role the request hands CodeBuild
//! (`CreateProject$serviceRole` is "The ARN of the IAM role that enables CodeBuild to interact
//! with dependent Amazon Web Services services on behalf of the Amazon Web Services account",
//! and `StartBuild$serviceRoleOverride` replaces it for one build), so a role this account's IAM
//! does not hold, or one whose trust policy does not let `codebuild.amazonaws.com` assume it, is
//! refused with `InvalidInputException` (HTTP 400) — and nothing is created or started. The role
//! is resolved against the ACCOUNT's IAM records, so the role is created through the real
//! `CreateRole` on the same engine that serves CodeBuild: what the check reads is the document
//! IAM persisted and not a copy.
//!
//! The rows differ along the form of the trust policy (which service principal it names, whether
//! it names several, whether the grant is an `Allow`, whether an explicit `Deny` stands beside
//! it, which action it names and which kind of principal it names) and along whether the IAM
//! store holds the role at all.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state::UNASSUMABLE_SERVICE_ROLE_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use super::build_log_delivery::{emulator, iam, json_call, CODEBUILD_TARGET};

/// One awsJson1_1 call to CodeBuild, answered with the HTTP status and the JSON body — a call
/// that may FAIL, which is what every row below asserts on.
async fn codebuild(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    json_call(router, "codebuild", CODEBUILD_TARGET, operation, &body).await
}

/// A `CreateProject` request for `name` that runs as `service_role`.
fn create_project_body(name: &str, service_role: &str) -> Value {
    json!({
        "name": name,
        "source": {"type": "NO_SOURCE", "buildspec": "version: 0.2"},
        "artifacts": {"type": "NO_ARTIFACTS"},
        "environment": {
            "type": "LINUX_CONTAINER",
            "image": "aws/codebuild/standard:7.0",
            "computeType": "BUILD_GENERAL1_SMALL",
        },
        "serviceRole": service_role,
    })
}

/// A trust policy naming `principals` in one `Allow` statement.
fn trust_allowing(principals: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principals },
            "Action": "sts:AssumeRole"
        }]
    })
    .to_string()
}

/// Create a role in IAM carrying `document` and hand back its ARN — the ARN IAM holds a role of
/// this account's own under, which is what a request then hands CodeBuild.
async fn role_with_trust(router: &MultiServiceRouter, name: &str, document: &str) -> String {
    let (status, created) = iam(
        router,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", document)],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateRole {name:?}: expected the role to be persisted, got {status}: {created}"
    );
    format!("arn:aws:iam::{}:role/{name}", engine::EMULATOR_ACCOUNT_ID)
}

/// The sentence CodeBuild states when it cannot assume the service role a request hands it —
/// fixed text that quotes no role, so the assertion reads it from the service rather than
/// spelling it here.
fn expected_refusal() -> &'static str {
    UNASSUMABLE_SERVICE_ROLE_MESSAGE
}

/// One row: a trust policy, and whether a project that runs as a role carrying it is created.
struct Row {
    case: &'static str,
    document: String,
    accepted: bool,
}

#[tokio::test]
async fn create_project_refuses_a_role_whose_trust_policy_withholds_codebuild() {
    let router = emulator();

    let rows = [
        Row {
            case: "codebuild alone",
            document: trust_allowing(&["codebuild.amazonaws.com"]),
            accepted: true,
        },
        Row {
            case: "codebuild among several services",
            document: trust_allowing(&["ec2.amazonaws.com", "codebuild.amazonaws.com"]),
            accepted: true,
        },
        Row {
            case: "codebuild named as a single string rather than a list",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": "codebuild.amazonaws.com" },
                    "Action": "sts:AssumeRole"
                }]
            })
            .to_string(),
            accepted: true,
        },
        Row {
            case: "codebuild allowed through an sts wildcard",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": "codebuild.amazonaws.com" },
                    "Action": "sts:*"
                }]
            })
            .to_string(),
            accepted: true,
        },
        Row {
            case: "another service only",
            document: trust_allowing(&["ec2.amazonaws.com"]),
            accepted: false,
        },
        Row {
            case: "codebuild denied",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Deny",
                    "Principal": { "Service": "codebuild.amazonaws.com" },
                    "Action": "sts:AssumeRole"
                }]
            })
            .to_string(),
            accepted: false,
        },
        Row {
            // IAM's deny precedence: an explicit `Deny` wins over any `Allow`.
            case: "codebuild both allowed and denied",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Principal": { "Service": "codebuild.amazonaws.com" },
                        "Action": "sts:AssumeRole"
                    },
                    {
                        "Effect": "Deny",
                        "Principal": { "Service": "codebuild.amazonaws.com" },
                        "Action": "sts:AssumeRole"
                    }
                ]
            })
            .to_string(),
            accepted: false,
        },
        Row {
            // The statement names codebuild, but for an action that is not assuming the role, so
            // it grants nothing: a trust policy governs `sts:AssumeRole`. The other action is one
            // of STS's role-session ones, the only actions such a document may name.
            case: "codebuild allowed an action that is not assuming the role",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": "codebuild.amazonaws.com" },
                    "Action": "sts:TagSession"
                }]
            })
            .to_string(),
            accepted: false,
        },
        Row {
            case: "an account principal rather than a service one",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "AWS": "arn:aws:iam::000000000000:root" },
                    "Action": "sts:AssumeRole"
                }]
            })
            .to_string(),
            accepted: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let role_arn =
            role_with_trust(&router, &format!("codebuild-trust-{index}"), &row.document).await;
        let project = format!("trust-proj-{index}");

        let (status, created) =
            codebuild(&router, "CreateProject", create_project_body(&project, &role_arn)).await;

        if row.accepted {
            assert_eq!(
                status, 200,
                "case {:?}: a role that grants codebuild must be accepted, got {status}: {created}",
                row.case
            );
            assert_eq!(
                created["project"]["serviceRole"].as_str(),
                Some(role_arn.as_str()),
                "case {:?}: the project runs as the role it was created with, got {created}",
                row.case
            );
        } else {
            assert_eq!(
                status, 400,
                "case {:?}: a role that withholds the grant must be refused, \
                 got {status}: {created}",
                row.case
            );
            assert_eq!(
                created["__type"].as_str(),
                Some("InvalidInputException"),
                "case {:?}: expected InvalidInputException, got {created}",
                row.case
            );
            assert_eq!(
                created["message"].as_str(),
                Some(expected_refusal()),
                "case {:?}: expected CodeBuild's assume-role sentence, got {created}",
                row.case
            );
        }

        // What the account holds afterwards is read back through CodeBuild's own read: a refused
        // create persists NO project.
        let (status, read) =
            codebuild(&router, "BatchGetProjects", json!({"names": [&project]})).await;
        assert_eq!(
            status, 200,
            "case {:?}: BatchGetProjects: expected 200, got {status}: {read}",
            row.case
        );
        let held = read["projects"].as_array().map(Vec::len).unwrap_or_default();
        assert_eq!(
            held,
            usize::from(row.accepted),
            "case {:?}: expected {} project(s) to be held, got {read}",
            row.case,
            usize::from(row.accepted)
        );
    }
}

/// RULE: the sentence CodeBuild states for a service role it cannot assume is FIXED text — the
/// three numbered conditions AWS words it with, in that order, with no part of the request quoted
/// back — so it is the same sentence whatever made the role unassumable and wherever a role is
/// resolved, and a client that matches on it (or an operator reading a CI failure) gets AWS's own
/// remediation text rather than this emulator's prose. Every refusal also leaves nothing behind.
///
/// The rows cross every reason a role cannot be assumed — this account holds no such role, the
/// role trusts this service for an action that is not the assume, it trusts another service only,
/// and its own trust policy denies this service — with both operations that resolve one (the
/// project's own `serviceRole` and a build's `serviceRoleOverride`), and the sentences collected
/// over the whole cross-product have to be ONE.
#[tokio::test]
async fn the_unassumable_service_role_refusal_carries_awss_own_three_conditions() {
    /// The recorded sentence, word for word.
    const SENTENCE: &str = "CodeBuild is not authorized to perform: sts:AssumeRole on \
                            service role. Please verify that: 1) The provided service role \
                            exists, 2) The role name is case-sensitive and matches exactly, \
                            and 3) The role has the necessary trust policy configured.";

    assert_eq!(
        expected_refusal(),
        SENTENCE,
        "the service's own sentence must be the recorded one, got {:?}",
        expected_refusal()
    );

    let router = emulator();
    // The project a build's override is refused against, which runs as a role this service may
    // assume.
    let own_role = role_with_trust(
        &router,
        "codebuild-wording-project",
        &trust_allowing(&["codebuild.amazonaws.com"]),
    )
    .await;
    let (status, created) = codebuild(
        &router,
        "CreateProject",
        create_project_body("wording-proj", &own_role),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateProject: expected 200, got {status}: {created}"
    );

    let denied = role_with_trust(
        &router,
        "codebuild-wording-denied",
        &json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Deny",
                "Principal": { "Service": "codebuild.amazonaws.com" },
                "Action": "sts:AssumeRole"
            }]
        })
        .to_string(),
    )
    .await;
    let other_service = role_with_trust(
        &router,
        "codebuild-wording-other",
        &trust_allowing(&["ec2.amazonaws.com"]),
    )
    .await;
    // A role whose trust policy names this service for an action that is not the assume: a trust
    // policy governs `sts:AssumeRole`, so a statement about anything else grants nothing. That
    // other action is one of STS's role-session ones, the only actions such a document may name.
    let other_action = role_with_trust(
        &router,
        "codebuild-wording-action",
        &json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": "codebuild.amazonaws.com" },
                "Action": "sts:TagSession"
            }]
        })
        .to_string(),
    )
    .await;
    // (case, the role a request hands CodeBuild)
    let rows: [(&str, String); 4] = [
        (
            "a role this account's IAM holds nothing under",
            format!(
                "arn:aws:iam::{}:role/codebuild-wording-absent",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
        (
            "a role trusting this service for an action that is not the assume",
            other_action,
        ),
        ("a role trusted by another service only", other_service),
        ("a role whose trust policy denies this service", denied),
    ];

    let mut stated = std::collections::BTreeSet::new();
    for (index, (case, role_arn)) in rows.iter().enumerate() {
        let project = format!("wording-{index}");

        // The role the PROJECT would run as.
        let (status, refused) = codebuild(
            &router,
            "CreateProject",
            create_project_body(&project, role_arn),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: CreateProject must refuse the role, got {status}: {refused}"
        );
        assert_eq!(
            refused["__type"].as_str(),
            Some("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {refused}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(SENTENCE),
            "case {case:?}: CreateProject must state AWS's own three conditions, got {refused}"
        );
        stated.insert(refused["message"].as_str().unwrap_or_default().to_string());

        // The role one BUILD would run as: the same question, so the same sentence.
        let (status, refused) = codebuild(
            &router,
            "StartBuild",
            json!({"projectName": "wording-proj", "serviceRoleOverride": role_arn}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: StartBuild must refuse the override, got {status}: {refused}"
        );
        let sentence = refused["message"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            sentence, SENTENCE,
            "case {case:?}: StartBuild must state AWS's own three conditions, got {refused}"
        );
        assert!(
            !sentence.contains("arn:")
                && !sentence.contains(role_arn.as_str())
                && !sentence.contains(&project),
            "case {case:?}: the sentence quotes no part of the request, got {sentence:?}"
        );
        stated.insert(sentence);

        // A refused request wrote nothing: the project was never stored, and the project the
        // override was refused against started no build.
        let (status, read) =
            codebuild(&router, "BatchGetProjects", json!({"names": [&project]})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: BatchGetProjects: expected 200, got {status}: {read}"
        );
        assert_eq!(
            read["projects"].as_array().map(Vec::len).unwrap_or_default(),
            0,
            "case {case:?}: a refused create holds no project, got {read}"
        );
        let (status, listed) = codebuild(
            &router,
            "ListBuildsForProject",
            json!({"projectName": "wording-proj"}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListBuildsForProject: expected 200, got {status}: {listed}"
        );
        assert_eq!(
            listed["ids"].as_array().map(Vec::len).unwrap_or_default(),
            0,
            "case {case:?}: a refused override started no build, got {listed}"
        );
    }

    // One sentence for every reason and both operations: the refusal is fixed text, so the set of
    // sentences collected above holds exactly one member.
    assert_eq!(
        stated.len(),
        1,
        "the refusal must be one fixed sentence, got {stated:?}"
    );

    // The control: the role this account holds AND trusts this service is accepted, so every row
    // above was decided by the role and not by the operation.
    let (status, created) = codebuild(
        &router,
        "CreateProject",
        create_project_body("wording-accepted", &own_role),
    )
    .await;
    assert_eq!(
        status, 200,
        "a role codebuild may assume must be accepted, got {status} with {created}"
    );
    assert_eq!(
        created["project"]["serviceRole"].as_str(),
        Some(own_role.as_str()),
        "the project runs as the role it was created with, got {created}"
    );
}

#[tokio::test]
async fn start_build_refuses_a_service_role_override_it_cannot_assume() {
    let router = emulator();

    let project_role = role_with_trust(
        &router,
        "codebuild-project-role",
        &trust_allowing(&["codebuild.amazonaws.com"]),
    )
    .await;
    let (status, created) = codebuild(
        &router,
        "CreateProject",
        create_project_body("override-proj", &project_role),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateProject: expected 200, got {status}: {created}"
    );

    let other_service = role_with_trust(
        &router,
        "codebuild-other-service",
        &trust_allowing(&["ec2.amazonaws.com"]),
    )
    .await;
    let assumable = role_with_trust(
        &router,
        "codebuild-override-ok",
        &trust_allowing(&["codebuild.amazonaws.com"]),
    )
    .await;
    // (case, the role the start overrides with, whether the build starts)
    let rows: [(&str, String, bool); 4] = [
        ("a role codebuild may assume", assumable, true),
        ("a role trusted by another service", other_service, false),
        (
            "a role this account's IAM holds nothing under",
            "arn:aws:iam::000000000000:role/codebuild-never-created".to_string(),
            false,
        ),
        (
            "a role under a path that was never created",
            "arn:aws:iam::000000000000:role/service-role/codebuild-never-created".to_string(),
            false,
        ),
    ];

    let mut started = 0usize;
    for (case, role_arn, starts) in &rows {
        let (status, build) = codebuild(
            &router,
            "StartBuild",
            json!({"projectName": "override-proj", "serviceRoleOverride": role_arn}),
        )
        .await;

        if *starts {
            started += 1;
            assert_eq!(
                status, 200,
                "case {case:?}: a role codebuild may assume must start the build, \
                 got {status}: {build}"
            );
            assert_eq!(
                build["build"]["serviceRole"].as_str(),
                Some(role_arn.as_str()),
                "case {case:?}: the build runs as the override, got {build}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: an unassumable override must be refused, got {status}: {build}"
            );
            assert_eq!(
                build["__type"].as_str(),
                Some("InvalidInputException"),
                "case {case:?}: expected InvalidInputException, got {build}"
            );
            assert_eq!(
                build["message"].as_str(),
                Some(expected_refusal()),
                "case {case:?}: expected CodeBuild's assume-role sentence, got {build}"
            );
        }

        // Only the accepted starts left a build behind, read back through the project's own
        // listing.
        let (status, listed) = codebuild(
            &router,
            "ListBuildsForProject",
            json!({"projectName": "override-proj"}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListBuildsForProject: expected 200, got {status}: {listed}"
        );
        assert_eq!(
            listed["ids"].as_array().map(Vec::len).unwrap_or_default(),
            started,
            "case {case:?}: expected {started} build(s) for the project, got {listed}"
        );
    }

    // The project's OWN role still starts a build: the refusals above were about the override,
    // not about the project.
    let (status, build) = codebuild(
        &router,
        "StartBuild",
        json!({"projectName": "override-proj"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "a start with no override must go ahead, got {status}: {build}"
    );
    assert_eq!(
        build["build"]["serviceRole"].as_str(),
        Some(project_role.as_str()),
        "the build runs as the project's own role, got {build}"
    );
}
