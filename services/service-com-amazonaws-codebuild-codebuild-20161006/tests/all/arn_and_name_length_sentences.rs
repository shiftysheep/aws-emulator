// SPDX-License-Identifier: CC0-1.0

//! Cover for the input refusals CodeBuild words ITSELF at the members that carry a resource's
//! ARN, a service role or a resource's own NAME — and for the few where recorded behaviour
//! states the shared Smithy constraint report instead — driven over the wire the router serves:
//! `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! The rule under test, in one sentence: a member whose value the SERVICE decides is refused
//! with the sentence that member's own rule states, wherever that member appears and whichever
//! layer sees the value — the constraint walk for the empty value the model's own bound
//! catches, the handler for every other — while a member the service does NOT word itself keeps
//! the shared constraint report, rendered as AWS renders it. The status (400) and the class
//! (`InvalidInputException`) are the same either way; only the words differ, and the words are
//! what a client keys on.
//!
//! The members each table spans:
//!
//! * the ARN of the ONE report a reporting read is pointed at (`reportArn`), which an empty
//!   value is no more of a one than any other value that is no report ARN;
//! * the ARN of the IAM role CodeBuild runs or reads as, under both names the model gives it
//!   (`serviceRole`, `resourceAccessRole`);
//! * a report group's own NAME, on both sides of the length window the model pins on it and
//!   through the ARN a later request addresses the group by;
//! * the ARN of the ONE project whose visibility is being changed (`projectArn`), whose rule
//!   stops at the ARN's fields and the project name it carries — a value that clears those is
//!   RESOLVED instead, which `crate::update_project_visibility_project_arn` spans.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    call, create_project, create_project_body, emulator, error_type, expected_arn, stored_project,
    REGION,
};
use super::report_group_lifecycle::create_report_group_body;

/// Call `operation` with `body`, assert it was refused with 400 `InvalidInputException`, and
/// hand back the sentence it stated.
async fn refusal(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> String {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {status} with {answer}"
    );
    assert_eq!(
        error_type(&answer),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException from {operation}, got {answer}"
    );
    answer["message"].as_str().unwrap_or_default().to_string()
}

/// An export destination a report group can be created with, for the rows that only need the
/// create to reach its NAME check.
fn no_export() -> Value {
    json!({"exportConfigType": "NO_EXPORT"})
}

/// RULE: a value where ONE report's ARN belongs has to be a report ARN of this service, so a
/// value that is not one — the empty value as much as any other — is refused with CodeBuild's
/// own sentence for that member, on every operation that is pointed at a report.
///
/// The rows span both operations the model gives that member to
/// (`smithy_query(query="operation",operation="DescribeCodeCoverages,DescribeTestCases")`:
/// `reportArn` targets `NonEmptyString`), both layers that see the value (the constraint walk
/// for the empty one, the handler for the rest) and the forms a value takes that is no report
/// ARN: a bare name, the report GROUP's ARN, a build ARN of this service and an ARN of another
/// service.
#[tokio::test]
async fn a_value_that_is_no_report_arn_states_codebuilds_own_sentence() {
    let router = emulator();

    let not_a_report: [(&str, String); 5] = [
        ("the empty value", String::new()),
        ("a bare report name", "suite-report".to_string()),
        (
            "the report group's own ARN",
            expected_arn("report-group/suite"),
        ),
        (
            "a build ARN of this service",
            expected_arn("build/suite:3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11"),
        ),
        (
            "an ARN of another service",
            format!("arn:aws:codepipeline:{REGION}:000000000000:report/suite:1"),
        ),
    ];

    for (why, value) in &not_a_report {
        for operation in ["DescribeCodeCoverages", "DescribeTestCases"] {
            let case = format!("{operation} with {why}");
            let stated = refusal(
                &router,
                &case,
                operation,
                json!({"reportArn": value.clone()}),
            )
            .await;
            assert_eq!(
                stated,
                state::INVALID_REPORT_ARN_MESSAGE,
                "case {case:?}: expected CodeBuild's invalid-report-ARN sentence, got {stated:?}"
            );
            for leaked in ["constraint", "reportArn", "length"] {
                assert!(
                    !stated.contains(leaked),
                    "case {case:?}: the sentence must not name {leaked:?}, got {stated:?}"
                );
            }
        }
    }
}

/// RULE: a member that carries the ARN of the IAM role CodeBuild acts as is judged by the one
/// service-role rule of this service, whichever name the model gives that member: an empty
/// value names no role, and every other value that is no IAM role ARN names one CodeBuild
/// cannot assume.
///
/// The rows span both names the model gives such a member (`CreateProject$serviceRole` and
/// `UpdateProjectVisibility$resourceAccessRole`, each targeting `NonEmptyString`), both layers
/// that see the value, and the forms a value takes that is no role ARN: a bare role name,
/// another IAM resource type and an ARN of another service.
#[tokio::test]
async fn a_service_role_is_judged_by_one_rule_under_either_member_name() {
    let router = emulator();
    create_project(&router, "role-probe", json!({})).await;
    let project_arn = expected_arn("project/role-probe");

    // (case, the value, the sentence it is refused with)
    let roles: [(&str, String, &str); 4] = [
        (
            "the empty value",
            String::new(),
            state::EMPTY_SERVICE_ROLE_MESSAGE,
        ),
        (
            "a bare role name",
            "codebuild-role".to_string(),
            state::UNASSUMABLE_SERVICE_ROLE_MESSAGE,
        ),
        (
            "another IAM resource type",
            "arn:aws:iam::000000000000:user/someone".to_string(),
            state::UNASSUMABLE_SERVICE_ROLE_MESSAGE,
        ),
        (
            "an ARN of another service",
            expected_arn("project/role-probe"),
            state::UNASSUMABLE_SERVICE_ROLE_MESSAGE,
        ),
    ];

    for (why, value, expected) in &roles {
        // The role a project is STORED with, and the role a public project's logs and
        // artifacts are read under: one value, one sentence, two member names.
        let created = refusal(
            &router,
            &format!("CreateProject with {why} as its serviceRole"),
            "CreateProject",
            create_project_body(
                &format!("role-{}", value.len()),
                json!({"serviceRole": value}),
            ),
        )
        .await;
        assert_eq!(
            created, *expected,
            "case {why:?}: CreateProject must state the service-role sentence, got {created:?}"
        );

        let published = refusal(
            &router,
            &format!("UpdateProjectVisibility with {why} as its resourceAccessRole"),
            "UpdateProjectVisibility",
            json!({
                "projectArn": project_arn,
                "projectVisibility": "PUBLIC_READ",
                "resourceAccessRole": value,
            }),
        )
        .await;
        assert_eq!(
            published, *expected,
            "case {why:?}: UpdateProjectVisibility must state the same sentence, got \
             {published:?}"
        );
    }

    // A role ARN is admitted, and the refusals above left the project private.
    let (status, body) = call(
        &router,
        "UpdateProjectVisibility",
        json!({
            "projectArn": project_arn,
            "projectVisibility": "PUBLIC_READ",
            "resourceAccessRole": "arn:aws:iam::000000000000:role/service-role/codebuild",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a role ARN must be admitted, got {status} with {body}"
    );
}

/// RULE: a report group's NAME has to lie inside the length window the model pins on it
/// (`ReportGroupName`, `@length(min: 2, max: 128)`), and a name outside it is refused with
/// CodeBuild's own sentence naming the resource, the side of the window and that bound —
/// wherever the name arrives, as the name a create states or inside the ARN a later request
/// addresses the group by.
///
/// The rows span both sides of the window: each published bound (accepted), one character
/// inside it, one character past it and far past it.
#[tokio::test]
async fn a_report_group_name_outside_its_window_states_codebuilds_own_sentence() {
    let router = emulator();

    /// The bounds the model pins on a report group's name
    /// (`smithy_query(query="shape",shape="ReportGroupName")`), spelled here only to drive the
    /// rows — the service reads them off the model.
    const WINDOW: (usize, usize) = (2, 128);
    let (shortest, longest) = WINDOW;
    let too_short = format!("Report group name length cannot be less than {shortest} characters");
    let too_long = format!("Report group name length cannot be greater than {longest} characters");

    // (case, the name, the sentence it is refused with)
    let refused: [(&str, String, &str); 4] = [
        ("the empty name", String::new(), too_short.as_str()),
        (
            "one character below the floor",
            "n".repeat(shortest - 1),
            too_short.as_str(),
        ),
        (
            "one character past the ceiling",
            "n".repeat(longest + 1),
            too_long.as_str(),
        ),
        (
            "far past the ceiling",
            "n".repeat(longest * 4),
            too_long.as_str(),
        ),
    ];

    for (why, name, expected) in &refused {
        let case = format!("CreateReportGroup with {why}");
        let stated = refusal(
            &router,
            &case,
            "CreateReportGroup",
            create_report_group_body(name, "TEST", no_export(), None),
        )
        .await;
        assert_eq!(
            stated, *expected,
            "case {case:?}: expected CodeBuild's name-length sentence, got {stated:?}"
        );
        for leaked in ["constraint", "satisfy"] {
            assert!(
                !stated.contains(leaked),
                "case {case:?}: the sentence must not name {leaked:?}, got {stated:?}"
            );
        }

        // The same name reached through the ARN a request addresses the group by: one name,
        // one sentence, whichever member carried it.
        let case = format!("BatchGetReportGroups with {why} inside the ARN");
        let stated = refusal(
            &router,
            &case,
            "BatchGetReportGroups",
            json!({"reportGroupArns": [expected_arn(&format!("report-group/{name}"))]}),
        )
        .await;
        if name.is_empty() {
            // An ARN carrying no resource name at all is no report group ARN, which is the
            // neighbouring rule rather than this one.
            assert_eq!(
                stated,
                state::INVALID_REPORT_GROUP_ARN_MESSAGE,
                "case {case:?}: expected the invalid-ARN sentence, got {stated:?}"
            );
            continue;
        }
        assert_eq!(
            stated, *expected,
            "case {case:?}: expected the same name-length sentence, got {stated:?}"
        );
    }

    // Each published bound is accepted, which is what makes the window the model's rather than
    // this emulator's.
    for name in [
        "n".repeat(shortest),
        "n".repeat(longest),
        "n".repeat(longest / 2),
    ] {
        let (status, body) = call(
            &router,
            "CreateReportGroup",
            create_report_group_body(&name, "TEST", no_export(), None),
        )
        .await;
        assert_eq!(
            status,
            200,
            "a name of {} characters is inside the window: expected 200, got {status} with {body}",
            name.chars().count()
        );
    }
}

/// RULE: the value that addresses ONE project by its ARN is judged, before anything is looked
/// up, by the same rules every other value naming a project is — this service's rule for an
/// ARN's region field and its one project-name rule — so a value no project could be NAMED by
/// is refused with the sentence of the rule it broke, while the project the ARN really names is
/// served. A value that clears those rules and still names no project is the OTHER class, the
/// missing resource `crate::update_project_visibility_project_arn` covers.
///
/// The rows span the forms such a value takes: the empty one, a name below the floor the model
/// gives a project's name, a name carrying a character a project's name may not, an ARN of
/// another CodeBuild resource kind, and an ARN whose region field is no Region.
#[tokio::test]
async fn a_value_no_project_could_be_named_by_states_the_rule_it_broke() {
    let router = emulator();
    create_project(&router, "visibility-probe", json!({})).await;

    // (case, the value, the sentence it is refused with)
    let refused: [(&str, String, String); 5] = [
        (
            "the empty value",
            String::new(),
            state::EMPTY_PROJECT_NAME_MESSAGE.to_string(),
        ),
        (
            "a project name below the model's floor",
            "a".to_string(),
            state::project_name_too_short_message(),
        ),
        (
            "a value carrying a character a project name may not",
            "not a name".to_string(),
            state::INVALID_PROJECT_NAME_MESSAGE.to_string(),
        ),
        (
            // An ARN of something else names a project through no ARN, so it is the NAME it
            // is, separators and all — which no project name may carry
            // (`crate::state::project_name_violation` states that reading).
            "an ARN of another CodeBuild resource kind",
            expected_arn("report-group/visibility-probe"),
            state::INVALID_PROJECT_NAME_MESSAGE.to_string(),
        ),
        (
            "an ARN whose region field is no Region",
            format!(
                "arn:aws:codebuild:region:{}:project/visibility-probe",
                engine::EMULATOR_ACCOUNT_ID
            ),
            state::invalid_arn_region_message("region"),
        ),
    ];

    for (why, value, expected) in &refused {
        let case = format!("UpdateProjectVisibility with {why}");
        let stated = refusal(
            &router,
            &case,
            "UpdateProjectVisibility",
            json!({"projectArn": value, "projectVisibility": "PUBLIC_READ"}),
        )
        .await;
        assert_eq!(
            stated, *expected,
            "case {case:?}: expected the sentence of the rule the value broke, got {stated:?}"
        );
    }

    // The project's own ARN is served, so the refusals above are about the value and not about
    // the operation.
    let (status, body) = call(
        &router,
        "UpdateProjectVisibility",
        json!({
            "projectArn": expected_arn("project/visibility-probe"),
            "projectVisibility": "PUBLIC_READ",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the project's own ARN must be served, got {status} with {body}"
    );
    assert_eq!(
        body["projectVisibility"],
        json!("PUBLIC_READ"),
        "the served call must report the visibility it set, got {body}"
    );

    // And the change is what a later read reports.
    let read = stored_project(&router, "visibility-probe").await;
    assert_eq!(
        read["projectVisibility"],
        json!("PUBLIC_READ"),
        "the stored project must report the visibility the call set, got {read}"
    );
}
