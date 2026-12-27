// SPDX-License-Identifier: CC0-1.0

//! The action a FAILED CREATE takes, whatever it was that failed the create and whenever the
//! failure landed.
//!
//! RULE: **`OnFailure` "determines what action will be taken if stack creation fails", and the
//! action the request named is the one the create gets — `DO_NOTHING` leaves the stack resting
//! in `CREATE_FAILED` with everything it had already made, `DELETE` takes the stack itself away
//! (`DELETE_COMPLETE`, after which only its stack id reaches it), and `ROLLBACK`, the documented
//! default, removes what the create made and leaves the stack reporting `ROLLBACK_COMPLETE`.
//! WHEN the failure lands decides nothing: a create fails inside the call that started it, and it
//! fails long after that call answered — a wait for an owning service runs out, a success signal
//! never arrives, a resource withheld behind another one is refused — and a client that asked for
//! one action and polls for what that action owes must not be handed another because of which of
//! those happened.**
//!
//! Why it matters: a client that deploys with `OnFailure=DELETE` polls for the stack to be GONE.
//! A failed create that rolls back instead leaves it polling a `ROLLBACK_COMPLETE` stack that
//! will never reach the status it is waiting for, and leaves behind a stack whose name the next
//! deploy then cannot use.
//!
//! The rows differ along what the rule generalises over: the action the create asked for, and
//! WHAT failed the create — a failure CloudFormation itself reaches inside the create call, with
//! what the walk had made standing; one the CLOCK reaches after that call has answered, because a
//! declared wait condition's `Timeout` ran out with nothing signalling it; and one an OWNING
//! SERVICE answers after that call has answered, because the resource it refused was withheld
//! behind another the stack was still waiting to come up.
//!
//! Each row reads the stack back by its STACK ID, which reaches a stack whatever became of it
//! ("Deleted stacks: You must specify the unique stack ID", `DescribeStacksInput$StackName`),
//! asks whether the NAME still resolves, and reads the resource the create had made back through
//! the service that OWNS it (AWS Systems Manager) — so what a row asserts is what a client sees.

use serde_json::json;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{create_stack, member, router, settled_stack_status, xml_text, REGION};
use crate::stack_lifecycle::describe_stack;
use crate::update_rollback_recovery::{parameter, parameter_value, GATE_TIMEOUT};

/// What failed the create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failed {
    /// Inside the CREATE CALL: the template's output reads an attribute the type it names does
    /// not publish, which CloudFormation refuses once the walk has run — so the failure is the
    /// create call's own, with the resource the walk made standing.
    InTheCall,
    /// After the call ANSWERED: the template declares a wait condition nothing signals, so the
    /// create is failed by the clock alone once its `Timeout` runs out.
    ByTheClock,
    /// After the call ANSWERED, by the service that OWNS a resource: the declaration the walk
    /// could not send yet — it depends on a resource that was still coming up — is sent once
    /// that resource is ready, and Amazon RDS refuses it. The stack is then unwinding a DB
    /// instance that really is there, whose removal that service does not carry out at once.
    ByItsOwningService,
}

/// The master credential the declared DB instance is created with — a test value, and the only
/// place in this suite one appears.
const MASTER_USER: &str = "estateadmin";
const MASTER_PASSWORD: &str = "estate-Secret-99";

/// One row: what the create asked for on failure, what failed it, and what a client then finds.
struct Row {
    case: &'static str,
    stack: &'static str,
    parameter: &'static str,
    failed: Failed,
    /// The request members that say what the create wants done when it fails.
    on_failure: &'static [(&'static str, &'static str)],
    /// The `StackStatus` the create settles on, read by the stack's own id.
    settles_on: &'static str,
    /// Whether the stack is still reachable by its NAME afterwards: a stack whose deletion
    /// completed is not part of the live set.
    live_under_its_name: bool,
    /// Whether the service that owns the resource the create had made still holds it.
    keeps_the_resource: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the default action, failed inside the create call",
        stack: "failaction-default-call",
        parameter: "/failaction/default-call",
        failed: Failed::InTheCall,
        on_failure: &[],
        settles_on: status::ROLLBACK_COMPLETE,
        live_under_its_name: true,
        keeps_the_resource: false,
    },
    Row {
        case: "the default action, failed by the clock",
        stack: "failaction-default-clock",
        parameter: "/failaction/default-clock",
        failed: Failed::ByTheClock,
        on_failure: &[],
        settles_on: status::ROLLBACK_COMPLETE,
        live_under_its_name: true,
        keeps_the_resource: false,
    },
    Row {
        case: "OnFailure=DO_NOTHING, failed inside the create call",
        stack: "failaction-nothing-call",
        parameter: "/failaction/nothing-call",
        failed: Failed::InTheCall,
        on_failure: &[("OnFailure", "DO_NOTHING")],
        settles_on: status::CREATE_FAILED,
        live_under_its_name: true,
        keeps_the_resource: true,
    },
    Row {
        case: "OnFailure=DO_NOTHING, failed by the clock",
        stack: "failaction-nothing-clock",
        parameter: "/failaction/nothing-clock",
        failed: Failed::ByTheClock,
        on_failure: &[("OnFailure", "DO_NOTHING")],
        settles_on: status::CREATE_FAILED,
        live_under_its_name: true,
        keeps_the_resource: true,
    },
    Row {
        case: "OnFailure=DELETE, failed inside the create call",
        stack: "failaction-delete-call",
        parameter: "/failaction/delete-call",
        failed: Failed::InTheCall,
        on_failure: &[("OnFailure", "DELETE")],
        settles_on: status::DELETE_COMPLETE,
        live_under_its_name: false,
        keeps_the_resource: false,
    },
    Row {
        case: "OnFailure=DELETE, failed by the clock",
        stack: "failaction-delete-clock",
        parameter: "/failaction/delete-clock",
        failed: Failed::ByTheClock,
        on_failure: &[("OnFailure", "DELETE")],
        settles_on: status::DELETE_COMPLETE,
        live_under_its_name: false,
        keeps_the_resource: false,
    },
    Row {
        case: "the default action, failed by an owning service after the call",
        stack: "failaction-default-owner",
        parameter: "/failaction/default-owner",
        failed: Failed::ByItsOwningService,
        on_failure: &[],
        settles_on: status::ROLLBACK_COMPLETE,
        live_under_its_name: true,
        keeps_the_resource: false,
    },
    Row {
        case: "OnFailure=DO_NOTHING, failed by an owning service after the call",
        stack: "failaction-nothing-owner",
        parameter: "/failaction/nothing-owner",
        failed: Failed::ByItsOwningService,
        on_failure: &[("OnFailure", "DO_NOTHING")],
        settles_on: status::CREATE_FAILED,
        live_under_its_name: true,
        keeps_the_resource: true,
    },
    Row {
        case: "OnFailure=DELETE, failed by an owning service after the call",
        stack: "failaction-delete-owner",
        parameter: "/failaction/delete-owner",
        failed: Failed::ByItsOwningService,
        on_failure: &[("OnFailure", "DELETE")],
        settles_on: status::DELETE_COMPLETE,
        live_under_its_name: false,
        keeps_the_resource: false,
    },
];

/// The template a row deploys: a parameter of Parameter Store the create really makes, and
/// behind it the thing that fails the create.
fn template(row: &Row) -> String {
    let held = parameter(row.parameter, "made-by-the-create");
    match row.failed {
        // An output reading an attribute `AWS::SSM::Parameter` does not publish: the outputs
        // are evaluated once the walk has run, so the create fails inside its own call with the
        // parameter it made standing.
        Failed::InTheCall => json!({
            "Resources": {"Held": held},
            "Outputs": {"Unknown": {"Value": {"Fn::GetAtt": ["Held", "NoSuchAttribute"]}}},
        })
        .to_string(),
        // A wait condition nothing will ever signal: "CloudFormation doesn't proceed with a
        // stack creation or update until resources receive the required number of signals or
        // the timeout period is exceeded", so the create is failed after its call answered.
        Failed::ByTheClock => json!({
            "Resources": {
                "Held": held,
                "Gate": {"Type": "AWS::CloudFormation::WaitConditionHandle"},
                "Wait": {
                    "Type": "AWS::CloudFormation::WaitCondition",
                    "DependsOn": "Held",
                    "Properties": {
                        "Handle": {"Ref": "Gate"},
                        "Timeout": GATE_TIMEOUT,
                        "Count": "1",
                    },
                },
            },
        })
        .to_string(),
        // A resource whose declaration the walk cannot send yet, because it depends on a DB
        // instance that is still coming up — and which Amazon RDS then refuses, naming an engine
        // version it publishes none of. So the failure is an owning service's, answered after the
        // create call had been answered, with a DB instance of the stack's really there.
        Failed::ByItsOwningService => json!({
            "Resources": {
                "Held": held,
                "Database": instance(&format!("{}-db", row.stack), None),
                // The version is not one Amazon RDS offers, which is what it refuses the create
                // for; what the row is about is WHEN that refusal lands.
                "Behind": {
                    "Type": "AWS::RDS::DBInstance",
                    "DependsOn": "Database",
                    "Properties": instance_properties(
                        &format!("{}-behind", row.stack),
                        Some("9.9.9"),
                    ),
                },
            },
        })
        .to_string(),
    }
}

/// The `AWS::RDS::DBInstance` declaration a row deploys, under `identifier` and on
/// `engine_version` where it names one.
fn instance_properties(identifier: &str, engine_version: Option<&str>) -> serde_json::Value {
    let mut properties = json!({
        "DBInstanceIdentifier": identifier,
        "Engine": "postgres",
        "DBInstanceClass": "db.t3.micro",
        "AllocatedStorage": "20",
        "MasterUsername": MASTER_USER,
        "MasterUserPassword": MASTER_PASSWORD,
        "BackupRetentionPeriod": 0,
    });
    if let (Some(map), Some(version)) = (properties.as_object_mut(), engine_version) {
        map.insert("EngineVersion".to_string(), json!(version));
    }
    properties
}

/// [`instance_properties`] as a whole resource declaration.
fn instance(identifier: &str, engine_version: Option<&str>) -> serde_json::Value {
    json!({
        "Type": "AWS::RDS::DBInstance",
        "Properties": instance_properties(identifier, engine_version),
    })
}

/// Every row: the failed create takes the action its own request named, and takes it whether the
/// failure landed inside the create call or after it had answered.
#[tokio::test]
async fn a_failed_create_takes_the_action_its_request_asked_for() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let extra: Vec<(String, String)> = row
            .on_failure
            .iter()
            .map(|(key, value)| member(key, value))
            .collect();
        let (http_status, body) =
            create_stack(&router, row.stack, &template(row), &extra).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: CreateStack({}) must be accepted, got {http_status} {body}",
            row.stack
        );
        let stack_id = xml_text(&body, "StackId").unwrap_or_else(|| {
            panic!("case {case:?}: CreateStack answers the stack's own id, got {body}")
        });

        // By the stack ID, which reaches a stack whatever became of it — a row whose stack was
        // DELETED is reachable by nothing else — through the one waiter of this target.
        let settled = settled_stack_status(case, &router, REGION, &stack_id).await;
        assert_eq!(
            settled, row.settles_on,
            "case {case:?}: expected the failed create to settle on {:?}, got {settled:?}",
            row.settles_on
        );

        // Whether the stack is still part of the live set, which is the set a NAME reaches.
        let (by_name, named) = describe_stack(&router, row.stack).await;
        assert_eq!(
            by_name == 200,
            row.live_under_its_name,
            "case {case:?}: expected DescribeStacks({:?}) by NAME to be served: \
             {}, got {by_name} with {named}",
            row.stack,
            row.live_under_its_name
        );

        // ...and whether the service that owns the resource the create had made still holds it.
        let held = parameter_value(&router, row.parameter).await;
        assert_eq!(
            held.is_some(),
            row.keeps_the_resource,
            "case {case:?}: expected Parameter Store to hold {} = {}, got {held:?}",
            row.parameter,
            row.keeps_the_resource
        );
    }
}
