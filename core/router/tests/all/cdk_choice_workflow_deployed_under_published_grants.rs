// SPDX-License-Identifier: CC0-1.0

//! A deployment shaped like a toolkit's — a role carrying AWS-PUBLISHED managed grants beside
//! the state machine that runs as it — installs a workflow that then RUNS the way its own
//! declaration states.
//!
//! The rule under test: **a managed-policy ARN in AWS's own namespace
//! (`arn:aws:iam::aws:policy<path><name>`) names a policy published for every account rather
//! than created in one, so every entry of a stack-declared role's `ManagedPolicyArns` is
//! attached and the deployment reaches `CREATE_COMPLETE`; and a resource a deployment installs
//! is created in the service that OWNS it, so the state machine CloudFormation created runs the
//! definition the template declared — a `Choice` sends the execution to the state its rules
//! select, a `Fail` ends it `FAILED` carrying the `Error` and `Cause` that state declares, and a
//! `Succeed` ends it `SUCCEEDED` carrying the state's input as its output.** The first half is
//! what makes the second reachable at all: one `ManagedPolicyArns` entry a catalog cannot
//! resolve fails the role resource, rolls the deployment back and leaves nothing to execute.
//!
//! Three crates have to agree for that to hold — CloudFormation makes the attach per declared
//! ARN and the create per declared resource, IAM publishes the namespace and owns the role, Step
//! Functions interprets the definition and holds the run — so the suite mounts all three on ONE
//! engine the way `core/router/src/lib.rs` does.
//!
//! The rows differ along what the rule generalises over: how many published policies one
//! declaration names (one, two, three) and the path AWS files each under (the account root,
//! `/service-role/`); which branch of the deployed workflow the execution takes (a rule the
//! input matches, and the `Default` no rule matched); which terminal state that branch reaches
//! (a `Fail`, a `Succeed`); and which `Error` and `Cause` the reached `Fail` declares.
//!
//! What the neighbours pin and this one does not repeat:
//! [`crate::cdk_bootstrap_roles_carry_their_published_managed_grants`] reads the breadth of the
//! grants a bootstrap's roles carry but deploys no resource that RUNS;
//! [`crate::cloudformation_provisions_sfn_state_machines`] reads the created machine through the
//! control plane; [`crate::cloudformation_sfn_reference_starts_execution`] starts an execution
//! against the handle a stack published, over a one-state workflow whose outcome no branch
//! decides; and [`crate::cfn_deployed_sfn_least_privilege_task_denial`] judges a `Task`'s
//! integration call against an INLINE policy a template wrote. None of them runs a deployed
//! workflow whose outcome its own `Choice` and `Fail` states decide, under a role whose whole
//! grant is policies AWS publishes.
//!
//! The wire callers are the ones this test crate already owns — the awsQuery form caller and XML
//! readers of [`crate::query_wire`], and the Step Functions caller and execution reader of
//! [`crate::sfn_task_target_authorization`] — because `tests/all/main.rs` is one crate root; only
//! the templates and the rows are new here.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{opt_element, outputs_of, pairs_of, query};
use crate::sfn_task_target_authorization::{ran_with_input, sfn, string, REGION};

/// The awsQuery API versions the two control planes this suite calls carry.
const CLOUDFORMATION_VERSION: &str = "2010-05-15";
const IAM_VERSION: &str = "2010-05-08";

/// The `StackStatus` a deployment reaches once every resource it declares exists in its own
/// service.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The acknowledgement a template that NAMES the IAM role it declares has to carry: "if you have
/// IAM resources with custom names, you must specify CAPABILITY_NAMED_IAM"
/// (`CreateStack$Capabilities`).
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// How long a row gives a deployment to settle, and how often it looks again. The span a stack
/// owes is sub-second, so this is slack for a loaded host rather than a budget any row is
/// measured against: the STATUS appearing is what ends the wait, never the clock.
const PATIENCE: Duration = Duration::from_secs(60);
/// See [`PATIENCE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The two terminal statuses a row expects of its execution
/// (`smithy_query(query="shape",shape="ExecutionStatus")`).
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";

/// Managed policies AWS publishes, as the ARNs a declaration names them by.
///
/// SOURCE: the AWS Managed Policy Reference, which files each of these at the path its ARN
/// spells. The first is the read-only CloudFormation grant a deploying toolkit gives the role it
/// reads a stack's template and events back as; the others span a second account-root family and
/// the `/service-role/` path, so the rows differ in the path as well as in the count.
const CLOUDFORMATION_READ_ONLY: &str = "arn:aws:iam::aws:policy/AWSCloudFormationReadOnlyAccess";
const STEP_FUNCTIONS_READ_ONLY: &str = "arn:aws:iam::aws:policy/AWSStepFunctionsReadOnlyAccess";
const LAMBDA_BASIC_EXECUTION: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole";

/// The logical ids every template below declares its two resources under, and the keys it
/// publishes the created handles as.
const ROLE_LOGICAL_ID: &str = "DeploymentActionRole";
const MACHINE_LOGICAL_ID: &str = "Workflow";
const ROLE_OUTPUT: &str = "RoleArn";
const MACHINE_OUTPUT: &str = "MachineArn";

/// The `Error` and `Cause` each workflow's `Fail` state DECLARES, which is what the execution
/// that reaches it has to end carrying.
const REJECTED_ERROR: &str = "OrderRejected";
const REJECTED_CAUSE: &str = "the review rejected the order";
const UNHANDLED_ERROR: &str = "UnhandledOrderStatus";
const UNHANDLED_CAUSE: &str = "no rule matched the status the order carries";

/// The workflow a row's template declares: a `Choice` over the order's status with a `Fail` on
/// one side of it and a `Succeed` on the other.
///
/// The two variants put the terminal states on OPPOSITE sides of the branch, so a matched rule
/// and the `Default` each reach both kinds of terminal state across the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Workflow {
    /// A rule the input matches routes into the `Fail`; everything else falls through the
    /// `Default` to the `Succeed`.
    RejectWhatMatches,
    /// A rule the input matches routes into the `Succeed`; everything else falls through the
    /// `Default` to the `Fail`.
    FailWhatFallsThrough,
}

impl Workflow {
    /// The definition document the template states, as the stack declares it.
    fn definition(self) -> Value {
        match self {
            Self::RejectWhatMatches => json!({
                "StartAt": "Route",
                "States": {
                    "Route": {
                        "Type": "Choice",
                        "Choices": [{
                            "Variable": "$.status",
                            "StringEquals": "rejected",
                            "Next": "Reject",
                        }],
                        "Default": "Accept",
                    },
                    "Reject": {
                        "Type": "Fail",
                        "Error": REJECTED_ERROR,
                        "Cause": REJECTED_CAUSE,
                    },
                    "Accept": { "Type": "Succeed" },
                },
            }),
            Self::FailWhatFallsThrough => json!({
                "StartAt": "Route",
                "States": {
                    "Route": {
                        "Type": "Choice",
                        "Choices": [{
                            "Variable": "$.status",
                            "StringEquals": "accepted",
                            "Next": "Accept",
                        }],
                        "Default": "Unhandled",
                    },
                    "Accept": { "Type": "Succeed" },
                    "Unhandled": {
                        "Type": "Fail",
                        "Error": UNHANDLED_ERROR,
                        "Cause": UNHANDLED_CAUSE,
                    },
                },
            }),
        }
    }
}

/// One row: the deployment it makes, the published grant its role declares, the workflow its
/// machine declares, the input it runs that workflow over, and where the definition says that
/// run ends.
struct Row {
    case: &'static str,
    stack: &'static str,
    role_name: &'static str,
    machine_name: &'static str,
    managed_policies: &'static [&'static str],
    workflow: Workflow,
    /// The execution's input document, whose `status` is what the `Choice` reads.
    input: &'static str,
    /// The terminal `status` the run has to reach.
    status: &'static str,
    /// The `error` and `cause` it has to carry there — the ones the reached `Fail` declares, and
    /// neither for a run that reaches a `Succeed`.
    error: Option<&'static str>,
    cause: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "one published grant; a rule the input matches routes into the declared Fail",
        stack: "choice-rejects-the-order",
        role_name: "cdk-choice-reject-deploy-role",
        machine_name: "choice-rejects-the-order",
        managed_policies: &[CLOUDFORMATION_READ_ONLY],
        workflow: Workflow::RejectWhatMatches,
        input: r#"{"status":"rejected"}"#,
        status: FAILED,
        error: Some(REJECTED_ERROR),
        cause: Some(REJECTED_CAUSE),
    },
    Row {
        case: "two published grants; the Default routes into the Succeed",
        stack: "choice-accepts-the-order",
        role_name: "cdk-choice-accept-deploy-role",
        machine_name: "choice-accepts-the-order",
        managed_policies: &[CLOUDFORMATION_READ_ONLY, STEP_FUNCTIONS_READ_ONLY],
        workflow: Workflow::RejectWhatMatches,
        input: r#"{"status":"accepted"}"#,
        status: SUCCEEDED,
        error: None,
        cause: None,
    },
    Row {
        case: "three published grants, one of them under /service-role/; the Default routes \
               into the declared Fail",
        stack: "choice-has-no-rule-for-the-status",
        role_name: "cdk-choice-unhandled-deploy-role",
        machine_name: "choice-has-no-rule-for-the-status",
        managed_policies: &[
            CLOUDFORMATION_READ_ONLY,
            LAMBDA_BASIC_EXECUTION,
            STEP_FUNCTIONS_READ_ONLY,
        ],
        workflow: Workflow::FailWhatFallsThrough,
        input: r#"{"status":"pending-review"}"#,
        status: FAILED,
        error: Some(UNHANDLED_ERROR),
        cause: Some(UNHANDLED_CAUSE),
    },
    Row {
        case: "a published grant of another family; a rule the input matches routes into the \
               Succeed",
        stack: "choice-admits-the-order",
        role_name: "cdk-choice-admit-deploy-role",
        machine_name: "choice-admits-the-order",
        managed_policies: &[STEP_FUNCTIONS_READ_ONLY],
        workflow: Workflow::FailWhatFallsThrough,
        input: r#"{"status":"accepted"}"#,
        status: SUCCEEDED,
        error: None,
        cause: None,
    },
];

/// The three services this question spans, over ONE shared engine, exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callback CloudFormation makes signs its request either way (the
/// credential scope is what routes it).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sfn_awsstepfunctions::EmulatedService::new(
        engine,
    ));
    router
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(
        router,
        "cloudformation",
        REGION,
        CLOUDFORMATION_VERSION,
        action,
        members,
    )
    .await
}

/// The friendly name an AWS-published policy ARN spells: the segment after its path.
fn policy_name_of(arn: &str) -> &str {
    arn.rsplit('/')
        .next()
        .expect("a managed policy ARN carries a friendly name")
}

/// The template a row deploys: one `AWS::IAM::Role` whose whole grant is the published policies
/// the row names, and one `AWS::StepFunctions::StateMachine` running AS that role with the
/// row's workflow as its definition.
///
/// Both handles are published as outputs — the role's ARN through `Fn::GetAtt`, the machine's
/// through `Ref`, which "returns the ARN of the state machine" — so the row reads the created
/// resources through the stack rather than guessing what it named them.
fn template(row: &Row, definition: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_LOGICAL_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": row.role_name,
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "states.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "ManagedPolicyArns": row.managed_policies,
                },
            },
            MACHINE_LOGICAL_ID: {
                "Type": "AWS::StepFunctions::StateMachine",
                "Properties": {
                    "StateMachineName": row.machine_name,
                    "RoleArn": { "Fn::GetAtt": [ROLE_LOGICAL_ID, "Arn"] },
                    "DefinitionString": definition,
                },
            },
        },
        "Outputs": {
            ROLE_OUTPUT: { "Value": { "Fn::GetAtt": [ROLE_LOGICAL_ID, "Arn"] } },
            MACHINE_OUTPUT: { "Value": { "Ref": MACHINE_LOGICAL_ID } },
        },
    })
    .to_string()
}

/// Deploy `row` and answer the `Outputs` of the stack once it has settled, which it must do on
/// [`CREATE_COMPLETE`]: a deployment whose role resource failed would roll back instead, and the
/// events say which resource stopped it.
async fn deployed(
    router: &MultiServiceRouter,
    row: &Row,
    definition: &str,
) -> BTreeMap<String, String> {
    let case = row.case;
    let body = template(row, definition);
    let (status, created) = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", row.stack),
            ("TemplateBody", body.as_str()),
            ("Capabilities.member.1", NAMED_IAM),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {created}"
    );

    let began = Instant::now();
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", row.stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {described}"
        );
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") {
            let (_, events) =
                cloudformation(router, "DescribeStackEvents", &[("StackName", row.stack)]).await;
            assert_eq!(
                reached, CREATE_COMPLETE,
                "case {case:?}: expected the deployment to reach {CREATE_COMPLETE}, got \
                 {reached:?}; events {events}"
            );
            return outputs_of(&described);
        }
        assert!(
            began.elapsed() < PATIENCE,
            "case {case:?}: the deployment never settled: {described}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The value a stack published under `key`.
fn published(outputs: &BTreeMap<String, String>, key: &str, case: &str) -> String {
    outputs
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: expected the stack to publish {key}: {outputs:?}"))
        .clone()
}

/// The JSON document a member of an execution's report carries, or `None` when the report
/// carries no such member — which is what a run that produced no output answers.
fn document(report: &Value, member: &str, case: &str) -> Option<Value> {
    report.get(member).and_then(Value::as_str).map(|text| {
        serde_json::from_str(text)
            .unwrap_or_else(|error| panic!("case {case:?}: {member} is no JSON document: {error}"))
    })
}

/// RULE: every published policy a stack-declared role names is attached, so the deployment
/// completes — and the state machine that deployment installed then runs the definition the
/// template declared, branch by branch: the `Choice` selects the state its rules name for the
/// input, a `Fail` ends the run with the `Error` and `Cause` it declares, and a `Succeed` ends it
/// carrying its input.
#[tokio::test]
async fn a_deployed_choice_workflow_runs_as_its_declaration_states() {
    let router = build_router();
    for row in ROWS {
        let case = row.case;
        let declared = row.workflow.definition();
        let outputs = deployed(&router, row, &declared.to_string()).await;
        let role_arn = published(&outputs, ROLE_OUTPUT, case);
        let machine_arn = published(&outputs, MACHINE_OUTPUT, case);

        // IAM is the only side that can say what the deployed role carries, and what it must
        // carry is exactly the published ARNs the declaration named.
        let (status, listed) = query(
            &router,
            "iam",
            REGION,
            IAM_VERSION,
            "ListAttachedRolePolicies",
            &[("RoleName", row.role_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListAttachedRolePolicies, got {status} with \
             {listed}"
        );
        let expected: BTreeMap<String, String> = row
            .managed_policies
            .iter()
            .map(|arn| ((*arn).to_string(), policy_name_of(arn).to_string()))
            .collect();
        let reported = pairs_of(&listed, "PolicyArn", "PolicyName");
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the role to carry the published grants its declaration \
             named, got {reported:?}"
        );

        // Step Functions holds the machine the template declared, running as the role the same
        // deployment created.
        let described = sfn(
            &router,
            "DescribeStateMachine",
            &json!({ "stateMachineArn": machine_arn }),
        )
        .await;
        assert_eq!(
            string(&described, "roleArn"),
            role_arn,
            "case {case:?}: expected the machine to run as the deployed role, got {described}"
        );
        assert_eq!(
            document(&described, "definition", case),
            Some(declared.clone()),
            "case {case:?}: expected the declared definition, got {described}"
        );

        // And the run of that machine ends where its definition sends it.
        let (_, report) = ran_with_input(&router, &machine_arn, Some(row.input), case).await;
        assert_eq!(
            string(&report, "status"),
            row.status,
            "case {case:?}: expected the run to end {}, got {report}",
            row.status
        );
        assert_eq!(
            report.get("error").and_then(Value::as_str),
            row.error,
            "case {case:?}: expected error {:?}, got {report}",
            row.error
        );
        assert_eq!(
            report.get("cause").and_then(Value::as_str),
            row.cause,
            "case {case:?}: expected cause {:?}, got {report}",
            row.cause
        );
        let produced = document(&report, "output", case);
        // Computed from what the row STARTED the run with, never read back out of the answer
        // being checked: a `Succeed` ends the run carrying the state's input, which here is the
        // execution's own input document.
        let expected_output = (row.status == SUCCEEDED).then(|| {
            serde_json::from_str::<Value>(row.input).expect("the row's input is a JSON document")
        });
        assert_eq!(
            produced,
            expected_output,
            "case {case:?}: a run that reaches a Succeed carries the state's input as its \
             output and a failed one carries none, got {report}"
        );
    }
}
