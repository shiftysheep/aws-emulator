// SPDX-License-Identifier: CC0-1.0

//! WHEN the work a resource operation request owes is carried out, for a type the OWNING
//! service answers for through an API of its own.
//!
//! The rule every case here holds the service to: **a resource operation request whose work is
//! a call on the service that OWNS the type has that call made by the request that ACCEPTS it**
//! — so the owning service holds the resource, carries the change to it, or is removing it
//! from the moment Cloud Control API answers, and that service's OWN reads report so without a
//! further Cloud Control call ever being made.
//!
//! That is the whole point of the rule, so every assertion below is made through the OWNING
//! service's own API and NOTHING of Cloud Control's stands between the accepting call and the
//! read: a read taken after another Cloud Control call could not tell work the accepting call
//! started from work that later call drove. A client that provisions a resource here and then
//! watches it where it lives — a stack's events and resource statuses in CloudFormation, a
//! function's configuration in AWS Lambda — is what the rule is for.
//!
//! The rows span what the rule generalises over: which service owns the type, and so which API
//! carries the work out; which operation the request carries; and whether that service
//! completes the operation by itself or holds it open in its own lifecycle, which a stack
//! gated on a signal nothing sends does.
//!
//! `cloudformation_stack_provisioning` holds the rule about WHAT such a request reports while
//! that service's lifecycle runs; this suite holds the rule about WHEN that service is called.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::emulator::{
    element, progress, text, Emulator, SETTLED_INTERVAL, STATUS_IN_PROGRESS, STATUS_PENDING,
};

/// How long a wait for the OWNING service's own lifecycle runs before the case fails.
///
/// Every wait here is for a change another SERVICE applies, each step a further request of
/// this emulator, so the budget is far above anything that flow takes — including on a host
/// running the whole workspace's tests at once. No case waits for a span: each re-reads until
/// the condition it is after holds or this deadline passes.
const OWNING_BUDGET: Duration = Duration::from_secs(180);

/// The service that OWNS the type a row drives, and therefore the API its resource operations
/// are carried out by and read through.
#[derive(Clone, Copy, Debug)]
enum Owner {
    /// `AWS::CloudFormation::Stack`, whose create runs CloudFormation's own deployment.
    CloudFormation,
    /// `AWS::Lambda::Function`, whose create deploys a package in AWS Lambda.
    Lambda,
}

impl Owner {
    /// One emulator with this owning service mounted beside Cloud Control API.
    fn emulator(self) -> Emulator {
        match self {
            Self::CloudFormation => Emulator::with_cloudformation(),
            Self::Lambda => Emulator::with_lambda(),
        }
    }

    /// The registry type whose resources this service owns.
    fn type_name(self) -> &'static str {
        match self {
            Self::CloudFormation => "AWS::CloudFormation::Stack",
            Self::Lambda => "AWS::Lambda::Function",
        }
    }
}

/// The role a function created here runs as: AWS Lambda serves a create naming a role no IAM
/// record is held for, so nothing has to be seeded for these cases.
const ROLE: &str = "arn:aws:iam::000000000000:role/a-function-role";

/// A template whose only resource is a gate waiting for as many signals as `signals`, under the
/// logical id `logical_id` — a stack CloudFormation holds at `CREATE_IN_PROGRESS` while it
/// waits, which no case here ever signals.
fn gated_template(logical_id: &str, signals: usize) -> String {
    json!({
        "Resources": {
            logical_id: {
                "Type": "AWS::CloudFormation::WaitCondition",
                "CreationPolicy": {
                    "ResourceSignal": { "Count": signals, "Timeout": "PT10M" }
                },
            }
        }
    })
    .to_string()
}

/// A template whose only resource is a handle, which waits for nothing: CloudFormation carries
/// such a create through to its terminal status on its own.
fn ungated_template(logical_id: &str) -> String {
    json!({
        "Resources": {
            logical_id: { "Type": "AWS::CloudFormation::WaitConditionHandle" }
        }
    })
    .to_string()
}

/// One row of the create table.
struct CreateCase {
    case: &'static str,
    owner: Owner,
    /// The name the owning service's own read addresses the resource by.
    name: &'static str,
    /// The desired state the create carries.
    desired: Value,
    /// One logical id the stack is already holding at when the create is accepted — the
    /// resource CloudFormation's own per-resource read must answer for. `None` where the
    /// deployment has nothing to hold at, whose resources that service installs on its own
    /// schedule rather than at the instant the create is asked of it.
    logical_id: Option<&'static str>,
}

fn create_cases() -> Vec<CreateCase> {
    vec![
        CreateCase {
            case: "a stack whose template holds its create open at a gate",
            owner: Owner::CloudFormation,
            name: "cc-started-gated",
            desired: json!({
                "StackName": "cc-started-gated",
                "TemplateBody": gated_template("Gate", 1),
            }),
            logical_id: Some("Gate"),
        },
        CreateCase {
            case: "a stack whose template waits for nothing",
            owner: Owner::CloudFormation,
            name: "cc-started-plain",
            desired: json!({
                "StackName": "cc-started-plain",
                "TemplateBody": ungated_template("Handle"),
            }),
            logical_id: None,
        },
        CreateCase {
            case: "a function AWS Lambda deploys a package for",
            owner: Owner::Lambda,
            name: "cc-started-fn",
            desired: json!({
                "FunctionName": "cc-started-fn",
                "Role": ROLE,
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Timeout": 15,
                "Code": { "ZipFile": "def handler(event, context):\n    return {'v': 1}\n" },
            }),
            logical_id: None,
        },
    ]
}

/// The accepting call of a `CreateResource` is what asks the owning service to create the
/// resource, so that service's OWN read reports it with no further Cloud Control call made.
#[tokio::test]
async fn a_create_is_asked_of_the_owning_service_by_the_call_that_accepts_it() {
    for row in create_cases() {
        let case = row.case;
        let emulator = row.owner.emulator();
        let accepted = emulator
            .create_ok(row.owner.type_name(), &row.desired, None)
            .await;
        let started = text(&accepted, "OperationStatus");
        assert!(
            started == STATUS_IN_PROGRESS || started == STATUS_PENDING,
            "case {case:?}: expected the create to be answered in a non-terminal status, got \
             {accepted:?}"
        );

        // From here on, nothing of Cloud Control's is called: what answers is the owning
        // service's own API.
        match row.owner {
            Owner::CloudFormation => {
                let (status, described) = emulator
                    .cfn("DescribeStacks", &[("StackName", row.name)])
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected CloudFormation to hold the stack the accepted \
                     create started, got {status} with body {described:?}"
                );
                assert_eq!(
                    element(&described, "StackName"),
                    row.name,
                    "case {case:?}: expected the stack CloudFormation reports to be the one the \
                     desired state named, got {described}"
                );
                // ...and so is its own read of one resource the stack holds, for a row whose
                // template declares one the stack is already waiting at.
                if let Some(logical) = row.logical_id {
                    let (status, resource) = emulator
                        .cfn(
                            "DescribeStackResource",
                            &[("StackName", row.name), ("LogicalResourceId", logical)],
                        )
                        .await;
                    assert_eq!(
                        status, 200,
                        "case {case:?}: expected CloudFormation's own read of {logical:?} to be \
                         served from the stack it holds, got {status} with body {resource:?}"
                    );
                    assert_eq!(
                        element(&resource, "LogicalResourceId"),
                        logical,
                        "case {case:?}: expected the resource read to name the logical id asked \
                         for, got {resource}"
                    );
                }
            }
            Owner::Lambda => {
                let (status, held) = emulator
                    .lambda(
                        "GET",
                        &format!("/2015-03-31/functions/{}", row.name),
                        None,
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected AWS Lambda to hold the function the accepted \
                     create started, got {status} with body {held:?}"
                );
                assert_eq!(
                    text(&held["Configuration"], "FunctionName"),
                    row.name,
                    "case {case:?}: expected the function AWS Lambda reports to be the one the \
                     desired state named, got {held:?}"
                );
            }
        }
    }
}

/// The `StackStatus` CloudFormation's own read reports for the stack `name_or_id` names, read
/// again until it begins with `prefix` — a wait for that service's OWN lifecycle, never for a
/// span, and driven by no Cloud Control call.
async fn awaited_stack_status(
    case: &str,
    emulator: &Emulator,
    name_or_id: &str,
    prefix: &str,
) -> String {
    let started = Instant::now();
    loop {
        let (status, described) = emulator
            .cfn("DescribeStacks", &[("StackName", name_or_id)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CloudFormation to report the stack, got {status} with body \
             {described:?}"
        );
        let reported = element(&described, "StackStatus");
        if reported.starts_with(prefix) {
            return reported;
        }
        assert!(
            started.elapsed() < OWNING_BUDGET,
            "case {case:?}: expected CloudFormation's own lifecycle to reach {prefix:?} within \
             {OWNING_BUDGET:?}, it still reports {reported:?}"
        );
        tokio::time::sleep(SETTLED_INTERVAL).await;
    }
}

/// An update and a delete are asked of the owning service by their own accepting call too: the
/// patch is applied and the removal begun where the resource lives, with no Cloud Control call
/// between the accepted request and the owning service's own read of it.
#[tokio::test]
async fn an_update_and_a_delete_are_asked_of_the_owning_service_by_their_accepting_call() {
    let case = "a stack CloudFormation holds";
    let emulator = Emulator::with_cloudformation();
    let name = "cc-started-lifecycle";
    let identifier = emulator
        .provision(
            Owner::CloudFormation.type_name(),
            &json!({
                "StackName": name,
                "TemplateBody": ungated_template("Handle"),
            }),
        )
        .await;

    // The patch: CloudFormation's own update runs from the moment the request is accepted, so
    // its own read reports the stack in that operation's lifecycle.
    let (status, body) = emulator
        .update(
            Owner::CloudFormation.type_name(),
            &identifier,
            &json!([{
                "op": "add",
                "path": "/Tags",
                "value": [{ "Key": "owner", "Value": "cloud-control" }],
            }]),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to be accepted, got {status} with body {body:?}"
    );
    awaited_stack_status(case, &emulator, &identifier, "UPDATE_").await;
    // The request that patch started is settled before the next operation, because a resource
    // is acted on by one request at a time.
    emulator
        .settled(&text(&progress(&body), "RequestToken"))
        .await;

    // ...and so does its delete.
    let (status, body) = emulator
        .delete(Owner::CloudFormation.type_name(), &identifier)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the delete to be accepted, got {status} with body {body:?}"
    );
    awaited_stack_status(case, &emulator, &identifier, "DELETE_").await;
}

/// The same rule for the other owning service, whose own read reports the configuration a
/// patch left behind and no function at all once a delete has been accepted.
#[tokio::test]
async fn a_patch_and_a_removal_reach_aws_lambda_when_their_own_call_is_accepted() {
    let case = "a function AWS Lambda holds";
    let emulator = Emulator::with_lambda();
    let name = "cc-started-lifecycle-fn";
    let identifier = emulator
        .provision(
            Owner::Lambda.type_name(),
            &json!({
                "FunctionName": name,
                "Role": ROLE,
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Timeout": 15,
                "Code": { "ZipFile": "def handler(event, context):\n    return {'v': 1}\n" },
            }),
        )
        .await;

    let (status, body) = emulator
        .update(
            Owner::Lambda.type_name(),
            &identifier,
            &json!([{ "op": "replace", "path": "/Timeout", "value": 25 }]),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to be accepted, got {status} with body {body:?}"
    );
    // AWS Lambda's own read is what says the patch was applied, and it is asked WITHOUT any
    // Cloud Control call between it and the accepted request.
    let started = Instant::now();
    loop {
        let held = emulator
            .lambda_ok("GET", &format!("/2015-03-31/functions/{identifier}"), None)
            .await;
        let carried = held["Configuration"]["Timeout"].as_i64();
        if carried == Some(25) {
            break;
        }
        assert!(
            started.elapsed() < OWNING_BUDGET,
            "case {case:?}: expected AWS Lambda to carry the patched timeout within \
             {OWNING_BUDGET:?}, it still reports {carried:?}"
        );
        tokio::time::sleep(SETTLED_INTERVAL).await;
    }
    emulator
        .settled(&text(&progress(&body), "RequestToken"))
        .await;

    let (status, body) = emulator.delete(Owner::Lambda.type_name(), &identifier).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the delete to be accepted, got {status} with body {body:?}"
    );
    let started = Instant::now();
    loop {
        let (status, held) = emulator
            .lambda("GET", &format!("/2015-03-31/functions/{identifier}"), None)
            .await;
        if status == 404 {
            break;
        }
        assert!(
            started.elapsed() < OWNING_BUDGET,
            "case {case:?}: expected AWS Lambda to have removed the function within \
             {OWNING_BUDGET:?}, it still answers {status} with body {held:?}"
        );
        tokio::time::sleep(SETTLED_INTERVAL).await;
    }
}
