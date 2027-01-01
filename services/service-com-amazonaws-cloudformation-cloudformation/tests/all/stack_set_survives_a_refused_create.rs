// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED `CreateStackSet` does to the StackSets the store already holds, end to end
//! over the awsQuery wire.
//!
//! The rule every case here holds the service to: **a `CreateStackSet` that is refused writes
//! nothing — whatever the refusal is about, every check runs before the store is mutated — so
//! a StackSet this administrator account and Region already holds is left exactly as its own
//! create wrote it, and `DescribeStackSet` keeps answering HTTP 200 with the whole modelled
//! StackSet; only a `StackSetName` that resolves to no StackSet at all is answered
//! `StackSetNotFoundException` (HTTP 404).**
//!
//! The rows span the class that rule generalises over rather than one recorded request: a
//! refusal the modelled `@length` bounds of a member decide (below the minimum and above the
//! maximum), refusals this service's own input checks decide before any store is read (a value
//! no IAM role could be named by, a name outside the documented name rule, both template
//! sources at once, neither template source, a tag key in the reserved namespace), a refusal
//! decided while the store IS being read (a `StackId` naming no stack), and the refusal of a
//! name already in use, which is decided off the very record the refusal must not disturb. Two
//! StackSets are held throughout — created with role ARNs of different lengths and different
//! templates — so a refusal naming one cannot pass by quietly evicting the other, and every
//! row is checked against BOTH.
//!
//! Every call goes through the real request path (form-encoded body in, XML envelope out), so
//! what is asserted is what a client sees.

use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, member, router, xml_blocks, xml_text, REGION};
use crate::stack_lifecycle::ACCOUNT_ID;

/// The templates the two held StackSets are created from: different bodies, so a read that
/// confused one record for the other could not pass.
const TEMPLATE_A: &str =
    r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic","Properties":{"DisplayName":"held-a"}}}}"#;
const TEMPLATE_B: &str = r#"{"Description":"held-b","Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#;

/// The documented default execution role of a self-managed StackSet, spelled out here rather
/// than read from the crate: the role name is the requirement.
const DEFAULT_EXECUTION_ROLE_NAME: &str = "AWSCloudFormationStackSetExecutionRole";

/// A StackSet `CreateStackSet` accepted, and what the read of it must keep reporting.
struct Held {
    case: &'static str,
    stack_set_name: &'static str,
    template: &'static str,
    administration_role_arn: String,
}

/// A role ARN of `name_length` characters in the emulator's own account — the member is
/// `RoleARN`, `@length(20..2048)`, and an IAM role name is `@length(1..64)`, so the two held
/// StackSets differ in ARN length without either leaving those bounds.
fn role_arn(name_length: usize) -> String {
    format!(
        "arn:aws:iam::{ACCOUNT_ID}:role/{}",
        "R".repeat(name_length)
    )
}

fn held() -> Vec<Held> {
    vec![
        Held {
            case: "a StackSet created with a short administration role ARN",
            stack_set_name: "refused-create-holds-a",
            template: TEMPLATE_A,
            administration_role_arn: role_arn(1),
        },
        Held {
            case: "a StackSet created with a long administration role ARN",
            stack_set_name: "refused-create-holds-b",
            template: TEMPLATE_B,
            administration_role_arn: role_arn(64),
        },
    ]
}

/// One refused `CreateStackSet`: the members it sends, and the answer it must get.
struct Refusal {
    case: &'static str,
    members: Vec<(String, String)>,
    status: u16,
    code: &'static str,
}

/// The `CreateStackSet` members of a request that names `stack_set_name` and submits the one
/// template, plus whatever the row adds.
fn create_members(stack_set_name: &str, extra: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut members = vec![
        member("StackSetName", stack_set_name),
        member("TemplateBody", TEMPLATE_A),
    ];
    members.extend(extra);
    members
}

/// Every refusal the suite sends, each naming the FIRST held StackSet's name wherever the row
/// leaves the name free to choose, so the refusal is decided with that record in reach.
fn refusals(stack_set_name: &str) -> Vec<Refusal> {
    // `CreateStackSetInput$AdministrationRoleARN` targets `RoleARN`, `@length(min 20, max
    // 2048)` (`smithy_query(query="operation", operation="CreateStackSet")`): one value one
    // character short of the minimum and one a character past the maximum.
    let below_minimum = "a".repeat(19);
    let above_maximum = format!("arn:aws:iam::{ACCOUNT_ID}:role/{}", "R".repeat(2049));
    vec![
        Refusal {
            case: "an administration role ARN one character below the modelled minimum",
            members: create_members(
                stack_set_name,
                vec![member("AdministrationRoleARN", &below_minimum)],
            ),
            status: 400,
            code: "ValidationError",
        },
        Refusal {
            case: "an administration role ARN one character past the modelled maximum",
            members: create_members(
                stack_set_name,
                vec![member("AdministrationRoleARN", &above_maximum)],
            ),
            status: 400,
            code: "ValidationError",
        },
        Refusal {
            case: "an administration role ARN no IAM role could be named by",
            members: create_members(
                stack_set_name,
                vec![member(
                    "AdministrationRoleARN",
                    &format!("arn:aws:iam::{ACCOUNT_ID}:user/not-a-role"),
                )],
            ),
            status: 400,
            code: "ValidationError",
        },
        Refusal {
            case: "a StackSet name outside the documented name rule",
            members: create_members("9-not-a-stack-set-name", vec![]),
            status: 400,
            code: "ValidationError",
        },
        Refusal {
            case: "both template sources at once",
            members: create_members(
                stack_set_name,
                vec![member(
                    "TemplateURL",
                    "https://s3.amazonaws.com/templates/one.json",
                )],
            ),
            status: 400,
            code: "ValidationError",
        },
        Refusal {
            case: "neither a template nor a stack to import",
            members: vec![member("StackSetName", stack_set_name)],
            status: 400,
            code: "ValidationError",
        },
        Refusal {
            case: "a tag key in the reserved namespace",
            members: create_members(
                stack_set_name,
                vec![
                    member("Tags.member.1.Key", "aws:cloudformation:stack-name"),
                    member("Tags.member.1.Value", "forged"),
                ],
            ),
            status: 400,
            code: "ValidationError",
        },
        Refusal {
            case: "a StackId naming no stack, refused while the store is read",
            members: vec![
                member("StackSetName", stack_set_name),
                member(
                    "StackId",
                    &format!(
                        "arn:aws:cloudformation:{REGION}:{ACCOUNT_ID}:stack/absent/\
                         00000000-0000-0000-0000-000000000000"
                    ),
                ),
            ],
            status: 400,
            code: "ValidationError",
        },
        Refusal {
            case: "a name this Region already holds a StackSet for",
            members: create_members(stack_set_name, vec![]),
            // `NameAlreadyExistsException`: errorKind client, httpError 409
            // (`smithy_query(query="operation", operation="CreateStackSet")`).
            status: 409,
            code: "NameAlreadyExistsException",
        },
    ]
}

/// The `<StackSet>` element `DescribeStackSet` answers for `stack_set_name`, which is the whole
/// read model of that record — everything but the per-run `RequestId` of the envelope.
async fn described_stack_set(
    router: &MultiServiceRouter,
    case: &str,
    stack_set_name: &str,
) -> String {
    let (status, body) = call(
        router,
        "DescribeStackSet",
        &[member("StackSetName", stack_set_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeStackSet to answer HTTP 200 for {stack_set_name}, \
         got {status} {body}"
    );
    let blocks = xml_blocks(&body, "StackSet");
    assert_eq!(
        blocks.len(),
        1,
        "case {case:?}: expected one StackSet element for {stack_set_name}, got {body}"
    );
    blocks.into_iter().next().expect("one StackSet element")
}

/// Hold one described StackSet to every member the read of a freshly created, self-managed
/// StackSet reports.
fn assert_read_model(case: &str, held: &Held, described: &str) {
    let stack_set_id = xml_text(described, "StackSetId")
        .unwrap_or_else(|| panic!("case {case:?}: expected a StackSetId, got {described}"));
    assert!(
        stack_set_id.starts_with(&format!("{}:", held.stack_set_name)),
        "case {case:?}: expected the StackSetId to name the StackSet, got {stack_set_id:?}"
    );
    for (tag, expected) in [
        ("StackSetName", held.stack_set_name.to_string()),
        ("Status", "ACTIVE".to_string()),
        ("PermissionModel", "SELF_MANAGED".to_string()),
        (
            "AdministrationRoleARN",
            held.administration_role_arn.clone(),
        ),
        (
            "ExecutionRoleName",
            DEFAULT_EXECUTION_ROLE_NAME.to_string(),
        ),
        ("TemplateBody", held.template.to_string()),
        (
            "StackSetARN",
            format!("arn:aws:cloudformation:{REGION}:{ACCOUNT_ID}:stackset/{stack_set_id}"),
        ),
    ] {
        let reported = xml_text(described, tag);
        assert_eq!(
            reported.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {tag} {expected:?}, got {reported:?} in {described}"
        );
    }
    // "When false (default), StackSets performs one operation at a time in request order."
    let managed_execution = xml_blocks(described, "ManagedExecution");
    assert_eq!(
        managed_execution.len(),
        1,
        "case {case:?}: expected a ManagedExecution element, got {described}"
    );
    assert_eq!(
        xml_text(&managed_execution[0], "Active").as_deref(),
        Some("false"),
        "case {case:?}: expected an inactive ManagedExecution, got {described}"
    );
    // The lists a StackSet always HAS are reported, empty for one carrying no entry.
    for tag in [
        "Regions",
        "Capabilities",
        "Parameters",
        "OrganizationalUnitIds",
    ] {
        assert_eq!(
            xml_blocks(described, tag),
            vec![String::new()],
            "case {case:?}: expected an empty {tag}, got {described}"
        );
    }
    // "This value will be NULL for any StackSet that drift detection hasn't yet been performed
    // on": no detection has covered this StackSet, and it holds no instance to count.
    let drift = xml_blocks(described, "StackSetDriftDetectionDetails");
    assert_eq!(
        drift.len(),
        1,
        "case {case:?}: expected StackSetDriftDetectionDetails, got {described}"
    );
    assert_eq!(
        xml_text(&drift[0], "DriftStatus").as_deref(),
        Some("NOT_CHECKED"),
        "case {case:?}: expected an unchecked drift status, got {described}"
    );
    for tag in [
        "TotalStackInstancesCount",
        "DriftedStackInstancesCount",
        "InSyncStackInstancesCount",
        "FailedStackInstancesCount",
        "InProgressStackInstancesCount",
    ] {
        assert_eq!(
            xml_text(&drift[0], tag).as_deref(),
            Some("0"),
            "case {case:?}: expected {tag} to be 0, got {described}"
        );
    }
}

#[tokio::test]
async fn a_refused_create_stack_set_leaves_every_held_stack_set_readable_in_full() {
    let router = router();
    let rows = held();

    // The two StackSets the refusals below must not disturb, each read back in full right
    // after its own create.
    let mut baseline: Vec<String> = Vec::new();
    for row in &rows {
        let (status, body) = call(
            &router,
            "CreateStackSet",
            &[
                member("StackSetName", row.stack_set_name),
                member("TemplateBody", row.template),
                member("AdministrationRoleARN", &row.administration_role_arn),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected CreateStackSet to succeed, got {status} {body}",
            row.case
        );
        let described = described_stack_set(&router, row.case, row.stack_set_name).await;
        assert_read_model(row.case, row, &described);
        baseline.push(described);
    }

    // Every refusal, each followed by a read of BOTH held StackSets: the read model must be
    // the one the create wrote, element for element.
    for refusal in refusals(rows[0].stack_set_name) {
        let (status, body) = call(&router, "CreateStackSet", &refusal.members).await;
        assert_eq!(
            status, refusal.status,
            "case {:?}: expected HTTP {}, got {status} {body}",
            refusal.case, refusal.status
        );
        let code = xml_text(&body, "Code");
        assert_eq!(
            code.as_deref(),
            Some(refusal.code),
            "case {:?}: expected <Code>{}</Code>, got {code:?} in {body}",
            refusal.case,
            refusal.code
        );
        for (row, before) in rows.iter().zip(&baseline) {
            let described = described_stack_set(&router, refusal.case, row.stack_set_name).await;
            assert_read_model(refusal.case, row, &described);
            assert_eq!(
                &described, before,
                "case {:?}: expected {} to be unchanged by the refusal",
                refusal.case, row.stack_set_name
            );
        }
    }
}

#[tokio::test]
async fn only_a_name_that_names_no_stack_set_is_answered_not_found() {
    let router = router();
    let (status, body) = call(
        &router,
        "CreateStackSet",
        &[
            member("StackSetName", "refused-create-not-found"),
            member("TemplateBody", TEMPLATE_A),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected CreateStackSet to succeed, got {status} {body}"
    );

    // Names that resolve to no StackSet of this account and Region: one never created, one
    // that merely extends a name that was, and the id of the StackSet that exists with a digit
    // changed — each answered the modelled 404 with the sentence built from what was named.
    let created_id = {
        let described =
            described_stack_set(&router, "the StackSet that exists", "refused-create-not-found")
                .await;
        xml_text(&described, "StackSetId").expect("a StackSetId")
    };
    let absent = [
        ("a name never created", "no-such-stack-set".to_string()),
        (
            "a name extending one that exists",
            "refused-create-not-found-2".to_string(),
        ),
        (
            "an id of the right shape naming nothing",
            created_id.replace(':', ":0"),
        ),
    ];
    for (case, name) in absent {
        let (status, body) = call(
            &router,
            "DescribeStackSet",
            &[member("StackSetName", &name)],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 for {name:?}, got {status} {body}"
        );
        assert_eq!(
            xml_text(&body, "Code").as_deref(),
            Some("StackSetNotFoundException"),
            "case {case:?}: expected StackSetNotFoundException, got {body}"
        );
        assert_eq!(
            xml_text(&body, "Message").as_deref(),
            Some(format!("StackSet {name} not found").as_str()),
            "case {case:?}: expected the not-found sentence naming {name:?}, got {body}"
        );
        assert!(
            xml_blocks(&body, "DescribeStackSetResult").is_empty(),
            "case {case:?}: expected no result element on a refusal, got {body}"
        );
    }

    // The StackSet that does exist is still answered in full, so the 404s above were about the
    // names they carried.
    let described = described_stack_set(
        &router,
        "the StackSet that exists",
        "refused-create-not-found",
    )
    .await;
    assert_eq!(
        xml_text(&described, "Status").as_deref(),
        Some("ACTIVE"),
        "expected the created StackSet to still be ACTIVE, got {described}"
    );
}
