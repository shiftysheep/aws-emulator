// SPDX-License-Identifier: CC0-1.0

//! The CONDITION CONTEXT a call made for a build carries: which project the build belongs to.
//!
//! RULE under test: **CodeBuild makes the calls of a build as the project's service role and
//! states the project that build belongs to in the request's condition context, under
//! `codebuild:projectArn`. So a grant on that role written over the key — as the policy
//! variable `${codebuild:projectArn}` inside a `Resource`, or compared in a `Condition` —
//! resolves to the ARN of the project whose build is making the call: the build of a project
//! uploading under its OWN project ARN is allowed and its object lands there, while the build
//! of a sibling project writing under that same prefix is withheld, nothing of its upload is
//! written, and its `UPLOAD_ARTIFACTS` phase carries the object store's refusal.**
//!
//! Three services have to agree for that to hold — IAM holds the role's documents and decides
//! them, Amazon S3 holds the bucket and the objects, CloudWatch Logs holds the stream a build's
//! output is delivered to — so this suite mounts them beside CodeBuild on ONE engine, as the
//! assembled emulator does, and reads what arrived through Amazon S3's own listing rather than
//! out of the build record.
//!
//! What this adds over `artifact_upload_authorization.rs`, which owns WHICH documents decide an
//! artifact write: there the grants name their resources outright, so nothing about the build
//! itself is read; here one and the same document decides two projects' builds differently,
//! which is only possible if the project travels with the call.
//!
//! The rows span what the rule generalises over: how the grant names the project (the policy
//! variable, the project's ARN written out, a `Condition` over the key), which project's build
//! makes the call, and whose prefix that build writes under.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::artifact_upload_authorization::{create_bucket, emulator, keys_held};
use super::build_log_delivery::{codebuild, project_body, put_role_policy, role_stating, LOG_ACTIONS};
use super::project_build_lifecycle::{LOOK_AGAIN_AFTER, SETTLE_DEADLINE};

/// The spelling a row's statement names this suite's bucket by, replaced with the row's own
/// bucket: each row gets a bucket of its own, so one row's objects say nothing about another's.
const BUCKET: &str = "BUCKET";

/// The spelling a row's statement names the FIRST project's ARN by, replaced with that
/// project's real ARN once it has been created.
const FIRST_PROJECT_ARN: &str = "FIRST_PROJECT_ARN";

/// The policy variable a grant scoped to the project the role is granted FOR is written with,
/// which is what this rule is about.
const PROJECT_ARN_VARIABLE: &str = "${codebuild:projectArn}";

/// The condition key that variable stands for, compared in a `Condition` by the rows that test
/// the other way of writing the same scope.
const PROJECT_ARN_KEY: &str = "codebuild:projectArn";

/// The file every build writes and declares as its one artifact.
const PRODUCED_FILE: &str = "built.txt";

/// What that file holds, so the object at the destination can be told from an empty one.
const PRODUCED_CONTENTS: &str = "produced";

/// The `name` every destination carries — "the name of the output artifact object".
const OUTPUT_NAME: &str = "out";

/// The IAM action an artifact object's upload performs, as the refusal names it.
const PUT_OBJECT: &str = "s3:PutObject";

/// The role every build of this suite runs as: ONE role for both projects, so the only thing
/// that can decide their builds differently is the project each build belongs to.
const ROLE_NAME: &str = "codebuild-project-arn-grant";

/// The buildspec every build runs: one command writing one file, and an `artifacts` section
/// declaring exactly that file.
fn buildspec() -> String {
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - echo {PRODUCED_CONTENTS} > \
         {PRODUCED_FILE}\nartifacts:\n  files:\n    - {PRODUCED_FILE}\n"
    )
}

/// Create the project `name` running as `role_arn`, bound for `bucket`, and answer the ARN
/// CodeBuild holds it under.
async fn create_project(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    bucket: &str,
) -> String {
    let created = codebuild(
        router,
        case,
        "CreateProject",
        &project_body(
            name,
            role_arn,
            &buildspec(),
            json!({"artifacts": {"type": "S3", "location": bucket, "name": OUTPUT_NAME}}),
        ),
    )
    .await;
    created["project"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the project reports its ARN, got {created}"))
        .to_string()
}

/// Start a build of `project` whose output goes under `path` of `bucket`, and look again until
/// the transition the clock owes it has fallen due.
async fn settled_build_under(
    router: &MultiServiceRouter,
    case: &str,
    project: &str,
    bucket: &str,
    path: &str,
) -> Value {
    let started = codebuild(
        router,
        case,
        "StartBuild",
        &json!({
            "projectName": project,
            "artifactsOverride": {
                "type": "S3",
                "location": bucket,
                "path": path,
                "name": OUTPUT_NAME,
                "packaging": "NONE",
                "namespaceType": "NONE",
            },
        }),
    )
    .await;
    let id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the start must report a build id, got {started}"))
        .to_string();
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = codebuild(router, case, "BatchGetBuilds", &json!({"ids": [id.clone()]})).await;
        let build = read["builds"][0].clone();
        if build["buildComplete"] == json!(true) {
            return build;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the build {id} must settle, last read {build}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// One row: the document in force, which project builds, and whose prefix it writes under.
struct Row {
    /// The case, named in every assertion.
    case: &'static str,
    /// The statement the role carries beside the log-delivery grant every build needs, with
    /// [`BUCKET`] and [`FIRST_PROJECT_ARN`] standing for the row's own values.
    grant: Value,
    /// Whether the build is of the FIRST project (the one the literal grants name) rather than
    /// of its sibling.
    builds_the_first_project: bool,
    /// Whether the destination's `path` is the BUILDING project's own ARN rather than the
    /// first project's.
    writes_under_its_own_arn: bool,
    /// Whether the upload must be performed.
    uploads: bool,
}

/// The grant forms, as the statements a role carries.
fn rows() -> Vec<Row> {
    let variable_resource = format!("arn:aws:s3:::{BUCKET}/{PROJECT_ARN_VARIABLE}/*");
    let literal_resource = format!("arn:aws:s3:::{BUCKET}/{FIRST_PROJECT_ARN}/*");
    let variable_grant = || {
        json!({"Effect": "Allow", "Action": PUT_OBJECT, "Resource": variable_resource.clone()})
    };
    let literal_grant = || {
        json!({"Effect": "Allow", "Action": PUT_OBJECT, "Resource": literal_resource.clone()})
    };
    let condition_grant = || {
        json!({
            "Effect": "Allow",
            "Action": PUT_OBJECT,
            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
            "Condition": {"StringEquals": {PROJECT_ARN_KEY: FIRST_PROJECT_ARN}},
        })
    };
    vec![
        Row {
            case: "the policy variable, and the build writes under its own project ARN",
            grant: variable_grant(),
            builds_the_first_project: true,
            writes_under_its_own_arn: true,
            uploads: true,
        },
        Row {
            // The same document, the other project: the variable stands for the project whose
            // build is calling, so this build is allowed under ITS own ARN too.
            case: "the policy variable, and the sibling writes under its own project ARN",
            grant: variable_grant(),
            builds_the_first_project: false,
            writes_under_its_own_arn: true,
            uploads: true,
        },
        Row {
            // And it does not cover another project's prefix, which is the whole point of
            // scoping a grant to the project it is granted for.
            case: "the policy variable, and the sibling writes under the first project's ARN",
            grant: variable_grant(),
            builds_the_first_project: false,
            writes_under_its_own_arn: false,
            uploads: false,
        },
        Row {
            case: "the first project's ARN written out, and that project builds",
            grant: literal_grant(),
            builds_the_first_project: true,
            writes_under_its_own_arn: true,
            uploads: true,
        },
        Row {
            case: "the first project's ARN written out, and the sibling builds",
            grant: literal_grant(),
            builds_the_first_project: false,
            writes_under_its_own_arn: true,
            uploads: false,
        },
        Row {
            case: "a Condition over the key naming the first project, and that project builds",
            grant: condition_grant(),
            builds_the_first_project: true,
            writes_under_its_own_arn: true,
            uploads: true,
        },
        Row {
            case: "a Condition over the key naming the first project, and the sibling builds",
            grant: condition_grant(),
            builds_the_first_project: false,
            writes_under_its_own_arn: true,
            uploads: false,
        },
    ]
}

/// `document` with the row's bucket and first-project ARN substituted for the placeholders.
fn resolved(document: &Value, bucket: &str, first_project_arn: &str) -> Value {
    let text = document
        .to_string()
        .replace(BUCKET, bucket)
        .replace(FIRST_PROJECT_ARN, first_project_arn);
    serde_json::from_str(&text).expect("the substituted statement is still a document")
}

/// RULE: a grant on a build's service role written over `codebuild:projectArn` resolves to the
/// project whose build is making the call, so the same document lets each project's build
/// upload under its own project ARN and withholds a write under another project's.
#[tokio::test]
async fn a_project_arn_grant_resolves_to_the_building_project() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let bucket = format!("codebuild-project-arn-grant-{index}");
        create_bucket(case, &router, &bucket).await;
        // The role carries nothing but the log-delivery grant to begin with, so the project
        // creates cannot depend on the row's own statement.
        let role = if index == 0 {
            role_stating(
                &router,
                ROLE_NAME,
                json!([{"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"}]),
            )
            .await
        } else {
            format!("arn:aws:iam::{}:role/{ROLE_NAME}", engine::EMULATOR_ACCOUNT_ID)
        };

        let first = format!("project-arn-grant-first-{index}");
        let sibling = format!("project-arn-grant-sibling-{index}");
        let first_arn = create_project(&router, case, &first, &role, &bucket).await;
        let sibling_arn = create_project(&router, case, &sibling, &role, &bucket).await;

        // The row's own document, in force on the one role both projects run as.
        put_role_policy(
            &router,
            ROLE_NAME,
            json!([
                {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
                resolved(&row.grant, &bucket, &first_arn),
            ]),
        )
        .await;

        let (project, own_arn) = if row.builds_the_first_project {
            (first.as_str(), first_arn.as_str())
        } else {
            (sibling.as_str(), sibling_arn.as_str())
        };
        let path = if row.writes_under_its_own_arn {
            own_arn
        } else {
            first_arn.as_str()
        };
        let key = format!("{path}/{OUTPUT_NAME}/{PRODUCED_FILE}");
        let build = settled_build_under(&router, case, project, &bucket, path).await;

        let expected_status = if row.uploads { "SUCCEEDED" } else { "FAILED" };
        assert_eq!(
            build["buildStatus"],
            json!(expected_status),
            "case {case:?}: expected the build to end {expected_status}, got {build}"
        );
        let phase = build["phases"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|phase| phase["phaseType"] == json!("UPLOAD_ARTIFACTS"))
            .unwrap_or_else(|| panic!("case {case:?}: an UPLOAD_ARTIFACTS phase, got {build}"));
        assert_eq!(
            phase["phaseStatus"],
            json!(expected_status),
            "case {case:?}: expected the upload phase to be {expected_status}, got {phase}"
        );

        let held = keys_held(case, &router, &bucket).await;
        if row.uploads {
            assert_eq!(
                held,
                vec![key.clone()],
                "case {case:?}: expected the artifact at {key}, got {held:?} with {build}"
            );
        } else {
            assert!(
                held.is_empty(),
                "case {case:?}: a withheld upload writes nothing, got {held:?} with {build}"
            );
            let message = phase["contexts"][0]["message"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            for named in [
                "AccessDenied: ".to_string(),
                "status code: 403".to_string(),
                format!(
                    "is not authorized to perform: {PUT_OBJECT} on resource: \
                     arn:aws:s3:::{bucket}/{key}"
                ),
                format!("because no identity-based policy allows the {PUT_OBJECT} action"),
            ] {
                assert!(
                    message.contains(&named),
                    "case {case:?}: expected {named:?} in the phase context, got {message:?}"
                );
            }
        }
    }
}
