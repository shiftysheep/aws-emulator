// SPDX-License-Identifier: CC0-1.0

//! Which of a STACK's resource types a stack-based group holds, and which stack
//! statuses hold a membership at all.
//!
//! The rules under test: a `CLOUDFORMATION_STACK_1_0` group is resolved over the
//! resource types Resource Groups supports for a stack-based group, which
//! `AWS::AllSupported` expands to there — so a resource the stack installed of a
//! type outside them is a member of no group, even though CloudFormation reports it
//! for that stack, while the stack's other resources are members as before; and a
//! stack the account holds that rests in a status holding nothing resolves no
//! resource and reports exactly one inactive-stack query error instead of an empty
//! membership.
//!
//! This drives the one resolution both membership-reporting operations run
//! (`crate::state::run_resource_query`, which `ListGroupResources` and
//! `SearchResources` share) over stacks assembled here, so each row states exactly
//! what the stack holds. The sibling router suite
//! `resource_groups_stack_query_derives_membership` asserts the same rule end to end
//! over the restJson1 wire with a stack CloudFormation really deployed.
//!
//! The rows differ along what the rule generalises over: the resource type and the
//! service that owns it, whether a stack-based group holds that type, a type this
//! emulator has no judgement for, how the query states its type limit (the
//! wildcard, no element at all, one supported type, the unsupported type on its own
//! and beside a supported one), and the status the stack rests in — each of the
//! three that hold nothing and three that hold their resources, addressed by the
//! stack's id and by its name.

use serde_json::{json, Value};

use service_com_amazonaws_resourcegroups_ardi::state::stacks::StackResource;
use service_com_amazonaws_resourcegroups_ardi::state::{
    run_resource_query, stack_inactive_message, ResourceQueryRecord, StackRecord,
    STACK_INACTIVE_QUERY_ERROR,
};
use service_com_amazonaws_resourcegroups_ardi::ComAmazonawsResourcegroupsArdiState;

/// The region the fixture stack and its resources live in.
const REGION: &str = "us-east-1";

/// The modelled `QueryType` whose query names a CloudFormation stack
/// (`smithy_query(query="shape",shape="QueryType")`).
const STACK_QUERY: &str = "CLOUDFORMATION_STACK_1_0";

/// The `ResourceTypeFilters` value that names no limit of its own: it makes a query
/// "match resources of any resource type that also match the query"
/// (`smithy_query(query="doc",shape="ResourceQuery",member="Query")`).
const ALL_SUPPORTED: &str = "AWS::AllSupported";

/// The stack the queries below are resolved over: the name it was created under and
/// its own id.
const STACK_NAME: &str = "rg-type-stack";
const STACK_ID: &str = "arn:aws:cloudformation:us-east-1:000000000000:stack/rg-type-stack/0";

/// A type a stack-based group does NOT hold: the recorded behaviour of a stack-based
/// group over a stack holding an Amazon EventBridge Scheduler schedule group is that
/// the group lists everything else and never the schedule group, while a tag query
/// still selects a tagged one.
const SCHEDULE_GROUP_TYPE: &str = "AWS::Scheduler::ScheduleGroup";

/// One resource the fixture stack installed: the ARN its owning service minted, the
/// CloudFormation-style type the stack records for it, and whether a stack-based
/// group holds it.
///
/// The type names are from the AWS CloudFormation resource and property types
/// reference, the vocabulary `ResourceIdentifier$ResourceType` is documented in
/// (`smithy_query(query="shape",shape="ResourceIdentifier")`: "such as
/// `AWS::EC2::Instance`").
struct Held {
    resource_arn: &'static str,
    resource_type: &'static str,
    /// Whether a stack-based group reports it.
    grouped: bool,
}

/// Everything the fixture stack holds: resources of four services whose types a
/// stack-based group holds, the schedule group it does not, and a type this emulator
/// has no judgement for at all, which is reported rather than dropped.
const HELD: [Held; 6] = [
    Held {
        resource_arn: "arn:aws:sqs:us-east-1:000000000000:rg-type-queue",
        resource_type: "AWS::SQS::Queue",
        grouped: true,
    },
    Held {
        resource_arn: "arn:aws:sns:us-east-1:000000000000:rg-type-topic",
        resource_type: "AWS::SNS::Topic",
        grouped: true,
    },
    Held {
        resource_arn: "arn:aws:s3:::rg-type-bucket",
        resource_type: "AWS::S3::Bucket",
        grouped: true,
    },
    Held {
        resource_arn: "arn:aws:states:us-east-1:000000000000:stateMachine:rg-type-machine",
        resource_type: "AWS::StepFunctions::StateMachine",
        grouped: true,
    },
    Held {
        resource_arn: "arn:aws:scheduler:us-east-1:000000000000:schedule-group/rg-type-schedules",
        resource_type: SCHEDULE_GROUP_TYPE,
        grouped: false,
    },
    Held {
        // A type this emulator's own table does not name: nothing shows a
        // stack-based group not to hold it, so the stack's resource of it is
        // reported.
        resource_arn: "arn:aws:ssm:us-east-1:000000000000:parameter/rg-type-parameter",
        resource_type: "AWS::SSM::Parameter",
        grouped: true,
    },
];

/// The account's stacks as a stack query addresses them: the one fixture stack,
/// holding [`HELD`] in the ARN order the view keeps them in, under `status`.
fn stacks_in_status(status: &str) -> Vec<StackRecord> {
    let mut resources: Vec<StackResource> = HELD
        .iter()
        .map(|held| StackResource {
            resource_arn: held.resource_arn.to_string(),
            resource_type: held.resource_type.to_string(),
        })
        .collect();
    resources.sort_by(|left, right| left.resource_arn.cmp(&right.resource_arn));
    vec![StackRecord {
        stack_id: STACK_ID.to_string(),
        stack_name: STACK_NAME.to_string(),
        status: status.to_string(),
        resources,
    }]
}

/// The account's stacks with the fixture stack deployed, which is what every
/// membership row below is resolved over.
fn stacks() -> Vec<StackRecord> {
    stacks_in_status(ACTIVE_STATUS)
}

/// A `StackStatus` of a stack that HOLDS what it installed, which is what the
/// membership rows are resolved over (CloudFormation's own terminal status for a
/// completed create).
const ACTIVE_STATUS: &str = "CREATE_COMPLETE";

/// One member of a resolved membership, as these tests read it: the ARN the stack
/// reports and the `ResourceType` reported beside it.
type Member = (String, Option<String>);

/// One reported `QueryError`: its `ErrorCode` and `Message`.
type ReportedError = (String, String);

/// One row of the query table: its label, the `Query` document it sends, and the
/// membership that document must resolve to.
type Case = (&'static str, Value, Vec<Member>);

/// The membership the stack query `document` resolves to, as `(ARN, ResourceType)`
/// pairs in ARN order, beside the `(ErrorCode, Message)` pairs resolving it reported.
fn resolved(case: &str, document: &Value) -> (Vec<Member>, Vec<ReportedError>) {
    resolved_over(case, document, &stacks())
}

/// [`resolved`], over the stacks the account holds in `stacks`.
fn resolved_over(
    case: &str,
    document: &Value,
    stacks: &[StackRecord],
) -> (Vec<Member>, Vec<ReportedError>) {
    // The store a listing resolves over: no group of its own is needed, since a
    // stack query's membership is the STACK's resources.
    let store = ComAmazonawsResourcegroupsArdiState::default();
    let query = ResourceQueryRecord {
        query_type: STACK_QUERY.to_string(),
        query: document.to_string(),
    };
    let (members, errors) = run_resource_query(&store, REGION, &query, &[], stacks)
        .unwrap_or_else(|refusal| panic!("case {case:?}: expected the query to resolve: {refusal}"));
    let mut reported: Vec<Member> = members
        .iter()
        .map(|member| (member.resource_arn.clone(), member.resource_type.clone()))
        .collect();
    reported.sort();
    let errors = errors
        .into_iter()
        .map(|error| {
            (
                error.error_code.unwrap_or_default(),
                error.message.unwrap_or_default(),
            )
        })
        .collect();
    (reported, errors)
}

/// The `(ARN, ResourceType)` pairs of the held resources whose type `admits`
/// accepts, in ARN order.
fn members(admits: impl Fn(&Held) -> bool) -> Vec<Member> {
    let mut expected: Vec<Member> = HELD
        .iter()
        .filter(|held| held.grouped && admits(held))
        .map(|held| {
            (
                held.resource_arn.to_string(),
                Some(held.resource_type.to_string()),
            )
        })
        .collect();
    expected.sort();
    expected
}

/// A stack-based group lists the stack's resources of the types it holds and none of
/// the type it does not, whichever way the query states its limit.
#[test]
fn a_stack_based_group_holds_only_the_resource_types_it_supports() {
    // (label, the Query document, the membership it must resolve to)
    let cases: Vec<Case> = vec![
        (
            "the wildcard",
            json!({ "ResourceTypeFilters": [ALL_SUPPORTED], "StackIdentifier": STACK_NAME }),
            members(|_| true),
        ),
        (
            "no type element at all",
            json!({ "StackIdentifier": STACK_NAME }),
            members(|_| true),
        ),
        (
            "the stack named by its id",
            json!({ "ResourceTypeFilters": [ALL_SUPPORTED], "StackIdentifier": STACK_ID }),
            members(|_| true),
        ),
        (
            "one type the group holds",
            json!({
                "ResourceTypeFilters": ["AWS::SQS::Queue"],
                "StackIdentifier": STACK_NAME
            }),
            members(|held| held.resource_type == "AWS::SQS::Queue"),
        ),
        (
            // The stack holds one of these and a stack-based group holds none, so
            // naming it selects nothing rather than that resource.
            "the one type the group does not hold",
            json!({
                "ResourceTypeFilters": [SCHEDULE_GROUP_TYPE],
                "StackIdentifier": STACK_NAME
            }),
            Vec::new(),
        ),
        (
            "that type named beside one the group holds",
            json!({
                "ResourceTypeFilters": [SCHEDULE_GROUP_TYPE, "AWS::SNS::Topic"],
                "StackIdentifier": STACK_NAME
            }),
            members(|held| held.resource_type == "AWS::SNS::Topic"),
        ),
    ];

    for (label, document, expected) in cases {
        let (reported, errors) = resolved(label, &document);
        assert_eq!(
            reported, expected,
            "case {label:?}: expected the membership {expected:?}, got {reported:?}",
        );
        assert!(
            errors.is_empty(),
            "case {label:?}: expected a stack the account holds to raise no query \
             error, got {errors:?}",
        );
        assert!(
            !reported
                .iter()
                .any(|(_, resource_type)| resource_type.as_deref() == Some(SCHEDULE_GROUP_TYPE)),
            "case {label:?}: expected no resource of {SCHEDULE_GROUP_TYPE} in a \
             membership, got {reported:?}",
        );
    }
}

/// The exclusion is about the TYPE and not about the stack: an identifier the account
/// holds no stack under still reports the modelled query error beside no resource,
/// and the fixture stack really holds the resource the rule leaves out.
#[test]
fn the_stack_itself_holds_every_resource_the_fixture_names() {
    let held: Vec<(String, String)> = stacks()[0]
        .resources
        .iter()
        .map(|resource| {
            (
                resource.resource_arn.clone(),
                resource.resource_type.clone(),
            )
        })
        .collect();
    assert!(
        held.iter()
            .any(|(_, resource_type)| resource_type == SCHEDULE_GROUP_TYPE),
        "expected the fixture stack to hold a {SCHEDULE_GROUP_TYPE}, got {held:?}",
    );

    let absent = "rg-type-nothing-holds";
    let (reported, errors) = resolved(
        "an identifier the account holds no stack under",
        &json!({ "ResourceTypeFilters": [ALL_SUPPORTED], "StackIdentifier": absent }),
    );
    assert!(
        reported.is_empty(),
        "case absent: expected no member for a stack the account holds none of, got \
         {reported:?}",
    );
    assert_eq!(
        errors,
        vec![(
            "CLOUDFORMATION_STACK_NOT_EXISTING".to_string(),
            format!("Stack with id {absent} does not exist"),
        )],
        "case absent: expected the modelled query error, got {errors:?}",
    );
}

/// One row of the stack-status table: the `StackStatus` the stack rests in, and
/// whether a query naming it resolves the stack's membership or reports it as
/// holding none.
struct StatusCase {
    status: &'static str,
    /// Whether the stack holds a membership in this status.
    holds: bool,
}

/// The statuses a stack a query names can rest in, spanning both sides of the rule:
/// the three a stack holds nothing in — the ones the refusal itself lists — and the
/// completed create, update and update rollback, which a stack does hold its
/// resources in.
///
/// The names are the model's own `StackStatus` values
/// (`smithy_query(query="shape",shape="StackStatus",
/// model_path="services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json")`).
const STATUS_CASES: [StatusCase; 6] = [
    StatusCase {
        status: "CREATE_COMPLETE",
        holds: true,
    },
    StatusCase {
        status: "UPDATE_COMPLETE",
        holds: true,
    },
    StatusCase {
        status: "UPDATE_ROLLBACK_COMPLETE",
        holds: true,
    },
    StatusCase {
        status: "DELETE_COMPLETE",
        holds: false,
    },
    StatusCase {
        status: "ROLLBACK_COMPLETE",
        holds: false,
    },
    StatusCase {
        status: "CREATE_FAILED",
        holds: false,
    },
];

/// A query naming a stack the account HOLDS but that rests in a status holding no
/// membership resolves no resource and reports exactly one inactive-stack query
/// error, while the same query over a stack in a status that holds its resources
/// resolves the membership and reports nothing.
#[test]
fn a_stack_resting_in_an_inactive_status_reports_one_query_error() {
    for case in STATUS_CASES {
        let status = case.status;
        // The stack addressed by its ID, which addresses it in every status.
        let (reported, errors) = resolved_over(
            status,
            &json!({ "ResourceTypeFilters": [ALL_SUPPORTED], "StackIdentifier": STACK_ID }),
            &stacks_in_status(status),
        );
        let expected_members = if case.holds { members(|_| true) } else { Vec::new() };
        let expected_errors: Vec<ReportedError> = if case.holds {
            Vec::new()
        } else {
            vec![(
                STACK_INACTIVE_QUERY_ERROR.to_string(),
                stack_inactive_message(),
            )]
        };
        assert_eq!(
            reported, expected_members,
            "case {status:?}: expected the membership {expected_members:?}, got {reported:?}",
        );
        assert_eq!(
            errors, expected_errors,
            "case {status:?}: expected the query errors {expected_errors:?}, got {errors:?}",
        );
    }
}

/// The message reported beside the inactive-stack code is the fixed sentence,
/// listing the three statuses the rule itself judges against.
#[test]
fn the_inactive_stack_message_lists_the_statuses_that_hold_nothing() {
    let message = stack_inactive_message();
    assert_eq!(
        message,
        "The specified CloudFormation stack cannot have the following statuses: \
         DELETE_COMPLETE, ROLLBACK_COMPLETE, CREATE_FAILED.",
        "expected the fixed inactive-stack sentence, got {message:?}",
    );
    for case in STATUS_CASES {
        assert_eq!(
            message.contains(case.status),
            !case.holds,
            "case {:?}: the sentence must name exactly the statuses that hold nothing, \
             got {message:?}",
            case.status,
        );
    }
}

/// A stack NAME addresses only a stack whose deletion has NOT completed, so a group
/// naming a deleted stack by name resolves no stack at all — the account holds none
/// under that name — while one naming a stack that rolled back or failed by name
/// resolves it and reports it as holding nothing.
#[test]
fn a_name_addresses_a_stack_in_every_status_but_a_completed_deletion() {
    for case in STATUS_CASES.iter().filter(|case| !case.holds) {
        let status = case.status;
        let (reported, errors) = resolved_over(
            status,
            &json!({ "ResourceTypeFilters": [ALL_SUPPORTED], "StackIdentifier": STACK_NAME }),
            &stacks_in_status(status),
        );
        let expected: Vec<ReportedError> = if status == "DELETE_COMPLETE" {
            vec![(
                "CLOUDFORMATION_STACK_NOT_EXISTING".to_string(),
                format!("Stack with id {STACK_NAME} does not exist"),
            )]
        } else {
            vec![(
                STACK_INACTIVE_QUERY_ERROR.to_string(),
                stack_inactive_message(),
            )]
        };
        assert!(
            reported.is_empty(),
            "case {status:?} by name: expected no member, got {reported:?}",
        );
        assert_eq!(
            errors, expected,
            "case {status:?} by name: expected the query errors {expected:?}, got {errors:?}",
        );
    }
}
