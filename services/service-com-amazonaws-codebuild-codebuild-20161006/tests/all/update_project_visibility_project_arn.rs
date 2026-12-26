// SPDX-License-Identifier: CC0-1.0

//! Cover for how `UpdateProjectVisibility` reads the value on `projectArn`, driven over the
//! wire the router serves: `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on
//! awsJson1_1.
//!
//! The rule under test: **`UpdateProjectVisibility$projectArn` targets `NonEmptyString`, whose
//! only constraint is `@length(min: 1)`
//! (`smithy_query(query="operation",operation="UpdateProjectVisibility")`), so the model puts no
//! FORM on the value: once the ARN's own fields and the project NAME the value carries clear
//! this service's rules for them, the operation RESOLVES the value against its project store,
//! and a value that identifies no project this account holds in the Region the call is signed
//! for — a bare name as much as an ARN of another scope, service or resource kind — is the
//! missing resource the operation models (400 `ResourceNotFoundException`, `Project does not
//! exist.`) rather than malformed input.**
//!
//! The two tables span the classes on either side of that line, and meet at the floor the model
//! gives a project's name: one value below it (refused as input, since no project could have
//! been created under such a name) and one at it (resolved, and absent). The resolved table
//! then varies what else can make a value identify nothing — the held project's name instead of
//! its ARN, a name never created, a name longer than a project's may be, and the held project's
//! own ARN moved to another Region, account or partition — while the refused table varies the
//! ARN field and the name clauses that are still input errors. The controls close it: the
//! project's own ARN is served and read back, and no refused call leaves anything behind.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;

use super::project_build_lifecycle::{
    call, create_project, emulator, error_type, expected_arn, stored_project, REGION,
};

/// The project the tables are addressed around, created once per router.
const HELD_PROJECT: &str = "visibility-resolution";

/// An account that is not the one this emulator serves.
const ANOTHER_ACCOUNT: &str = "210987654321";

/// A project ARN naming `name` in `partition`, `region` and `account`.
fn project_arn_in(partition: &str, region: &str, account: &str, name: &str) -> String {
    format!("arn:{partition}:codebuild:{region}:{account}:project/{name}")
}

/// The `message` an error body carries.
fn message(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

/// Values that clear every rule this service states for the value's fields and the project name
/// it carries, and still identify no project this account holds.
fn unresolvable_values() -> Vec<(&'static str, String)> {
    vec![
        (
            // The member takes the project's ARN, so the project's NAME identifies nothing —
            // the row the recorded divergence this suite was written for sent.
            "the held project's NAME rather than its ARN",
            HELD_PROJECT.to_string(),
        ),
        ("a name no project is held under", "never-made".to_string()),
        (
            // AT the floor the model gives `ProjectName` (`@length(min: 2)`), where the row
            // one character below it is an input error instead.
            "a name at the project-name floor",
            "ab".to_string(),
        ),
        (
            "longer than a project name may be",
            "p".repeat(300),
        ),
        (
            "the held project's ARN in another Region",
            project_arn_in("aws", "eu-west-3", engine::EMULATOR_ACCOUNT_ID, HELD_PROJECT),
        ),
        (
            "the held project's ARN in another account",
            project_arn_in("aws", REGION, ANOTHER_ACCOUNT, HELD_PROJECT),
        ),
        (
            "the held project's ARN in another partition",
            project_arn_in(
                "aws-us-gov",
                "us-gov-west-1",
                engine::EMULATOR_ACCOUNT_ID,
                HELD_PROJECT,
            ),
        ),
        (
            "a project ARN of a name never created",
            expected_arn("project/never-made"),
        ),
    ]
}

/// Values the service still refuses as input, with the sentence of the rule each one broke.
fn refused_values() -> Vec<(&'static str, String, String)> {
    vec![
        (
            // Below `ProjectName`'s `@length(min: 2)`: no project of this account could ever
            // have been created under such a name, so there is nothing to resolve.
            "one character below the project-name floor",
            "a".to_string(),
            state::project_name_too_short_message(),
        ),
        (
            "the empty value, which the model's own bound refuses",
            String::new(),
            state::EMPTY_PROJECT_NAME_MESSAGE.to_string(),
        ),
        (
            // No resource name at all behind `project/`, so the value is no project ARN of
            // this service and the NAME it is, separators and all.
            "a project ARN carrying no resource name",
            expected_arn("project/"),
            state::INVALID_PROJECT_NAME_MESSAGE.to_string(),
        ),
        (
            "a value carrying a space",
            "not a name".to_string(),
            state::INVALID_PROJECT_NAME_MESSAGE.to_string(),
        ),
        (
            "a value beginning with a dash",
            "-leading".to_string(),
            state::INVALID_PROJECT_NAME_MESSAGE.to_string(),
        ),
        (
            // An ARN of something else names a project through no ARN, so it is the NAME it
            // is, separators and all — which no project name may carry.
            "an ARN of another CodeBuild resource kind",
            expected_arn(&format!("report-group/{HELD_PROJECT}")),
            state::INVALID_PROJECT_NAME_MESSAGE.to_string(),
        ),
        (
            "an ARN of another service",
            format!(
                "arn:aws:codepipeline:{REGION}:{}:{HELD_PROJECT}",
                engine::EMULATOR_ACCOUNT_ID
            ),
            state::INVALID_PROJECT_NAME_MESSAGE.to_string(),
        ),
        (
            "an ARN missing the account field",
            format!("arn:aws:codebuild:{REGION}:project/{HELD_PROJECT}"),
            state::INVALID_PROJECT_NAME_MESSAGE.to_string(),
        ),
        (
            "a project ARN whose region field names no Region",
            project_arn_in("aws", "region", engine::EMULATOR_ACCOUNT_ID, HELD_PROJECT),
            state::invalid_arn_region_message("region"),
        ),
    ]
}

/// The project the tables address, left private by every refused call.
async fn assert_nothing_persisted(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
) {
    let project = stored_project(router, HELD_PROJECT).await;
    assert_eq!(
        project["projectVisibility"],
        json!("PRIVATE"),
        "case {case:?}: a refused call must persist nothing, got {project}"
    );
    assert!(
        project["publicProjectAlias"].is_null(),
        "case {case:?}: a refused call must persist no alias, got {project}"
    );
}

#[tokio::test]
async fn a_value_identifying_no_project_is_answered_as_a_missing_resource() {
    let router = emulator();
    create_project(&router, HELD_PROJECT, json!({})).await;

    for (case, value) in unresolvable_values() {
        let (status, body) = call(
            &router,
            "UpdateProjectVisibility",
            json!({"projectArn": value, "projectVisibility": "PUBLIC_READ"}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?} ({value:?}): expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_type(&body),
            "ResourceNotFoundException",
            "case {case:?} ({value:?}): a value that identifies no project is a missing \
             resource, got {body}"
        );
        assert_eq!(
            message(&body),
            state::PROJECT_VISIBILITY_PROJECT_NOT_FOUND_MESSAGE,
            "case {case:?} ({value:?}): expected the operation's fixed absent sentence, got {:?}",
            message(&body)
        );
        assert!(
            !message(&body).contains("arn:") && !message(&body).contains(HELD_PROJECT),
            "case {case:?}: the sentence names neither the project nor an ARN, got {:?}",
            message(&body)
        );
        assert_nothing_persisted(&router, case).await;
    }
}

#[tokio::test]
async fn a_value_no_project_could_be_named_by_is_still_refused_as_input() {
    let router = emulator();
    create_project(&router, HELD_PROJECT, json!({})).await;

    for (case, value, expected) in refused_values() {
        let (status, body) = call(
            &router,
            "UpdateProjectVisibility",
            json!({"projectArn": value, "projectVisibility": "PUBLIC_READ"}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?} ({value:?}): expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_type(&body),
            "InvalidInputException",
            "case {case:?} ({value:?}): a value no project could be named by is an input \
             error, got {body}"
        );
        assert_eq!(
            message(&body),
            expected,
            "case {case:?} ({value:?}): expected the sentence of the rule the value broke, got \
             {:?}",
            message(&body)
        );
        assert_nothing_persisted(&router, case).await;
    }
}

#[tokio::test]
async fn the_projects_own_arn_is_resolved_and_the_change_is_read_back() {
    let router = emulator();
    create_project(&router, HELD_PROJECT, json!({})).await;
    let arn = expected_arn(&format!("project/{HELD_PROJECT}"));

    let (status, body) = call(
        &router,
        "UpdateProjectVisibility",
        json!({"projectArn": arn, "projectVisibility": "PUBLIC_READ"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the project's own ARN must resolve, got {status} with {body}"
    );
    assert_eq!(
        body["projectVisibility"],
        json!("PUBLIC_READ"),
        "the served call must report the visibility it set, got {body}"
    );

    let project = stored_project(&router, HELD_PROJECT).await;
    assert_eq!(
        project["projectVisibility"],
        json!("PUBLIC_READ"),
        "the stored project must report the visibility the call set, got {project}"
    );
}
