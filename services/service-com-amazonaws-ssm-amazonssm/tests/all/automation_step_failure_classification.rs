// SPDX-License-Identifier: CC0-1.0

//! How an Automation step's failure is CLASSIFIED, end to end: the `FailureDetails` a step
//! carries once the service call its action invoked was refused, and the ones it carries when
//! its own asserted condition did not hold.
//!
//! RULE under test: `FailureDetails$FailureType` names WHAT failed, not where the failure was
//! noticed — so a step whose underlying service call was REFUSED failed its own ACTION
//! (`FailureStage` `Invocation`, `FailureType` `Action`, from the catalogs
//! `smithy_query(query="shape",shape="FailureDetails")` documents), while `Verification` is
//! reserved for a step whose action RAN and whose asserted condition did not hold. A refused
//! call is recorded as the CALL it was — the service, the operation, the status its answer
//! carried and the refusal that service worded, the code and the message of it read off that
//! answer whichever protocol wrote it; a condition that did not hold records the mismatch
//! alone, there being no refused call to name.
//!
//! The rows differ along what the rule generalises over: WHICH action invoked the call
//! (`aws:createTags`, `aws:executeAwsApi`, `aws:assertAwsResourceProperty`, `aws:runCommand`),
//! WHICH service refused it (Amazon EC2 and Systems Manager), and WHICH resource the refused
//! call named — beside the one row whose call was answered and whose own condition is what did
//! not hold.
//!
//! Every call goes through the front door a client uses, on the router that mounts Systems
//! Manager, Amazon EC2 and IAM on one engine
//! (`automation_tagging_and_command_steps::emulator`), and the calls the steps make travel over
//! the emulator's own in-process callback back into that router — so a refusal a step reports
//! is the owning service's own. Nothing here sleeps for a transition: each case reads the
//! execution until it has come to rest.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_tagging_and_command_steps::{
    at_rest, create_runbook, ec2_tags, emulator, network, one_step, start, step, text,
};
use crate::parameter_store::{call_in_region, REGION};

/// The step every runbook below declares, as `one_step` names it.
const STEP: &str = "theStep";

/// The `FailureDetails$Details` key the text of what the call came to is reported under, and
/// the one a REFUSED call reports the called service's own exception message under.
const DETAIL: &str = "VerificationErrorMessage";
const MESSAGE: &str = "ExceptionMessage";

/// A VPC id of the documented form that names no VPC of this Region: 17 hexadecimal characters
/// after `vpc-`, which is the long form `Vpc$VpcId` carries.
const ABSENT_VPC: &str = "vpc-0a1b2c3d4e5f60718";

/// A security-group id of the same documented form that names no group of this Region.
const ABSENT_GROUP: &str = "sg-0a1b2c3d4e5f60719";

/// A managed-node id of the documented form that names no node of this Region.
const ABSENT_NODE: &str = "i-0a1b2c3d4e5f6071a";

/// The parameter one row stores, and the name no parameter of this Region is stored under.
const HELD_PARAMETER: &str = "/classification/held";
const ABSENT_PARAMETER: &str = "/classification/never-stored";

/// One row: the step the runbook declares and how its failure must be classified.
struct Row {
    case: &'static str,
    /// The action the step declares.
    action: &'static str,
    /// The inputs it declares.
    inputs: Value,
    /// The `FailureType` the step's `FailureDetails` must carry.
    failure_type: &'static str,
    /// The CALL the failure must name — the service, the operation and the status its answer
    /// carried — and `None` for the row whose call was answered, which refused nothing.
    refused_call: Option<(&'static str, &'static str, &'static str)>,
    /// What the detail the failure reports must name: the API the call was made to, and the
    /// code or value the refusal is about.
    detail_names: Vec<&'static str>,
}

/// RULE: a step whose service call was refused is an `Action` failure of the `Invocation`
/// stage, and only a step whose own asserted condition did not hold is a `Verification` one.
#[tokio::test]
async fn a_refused_step_call_is_an_action_failure_and_a_failed_assertion_a_verification_one() {
    let router = emulator();
    let (vpc_id, _group_id) = network(&router, "the classification table", "10.44.0.0/16").await;
    put(&router, HELD_PARAMETER, "held").await;

    let rows = vec![
        // The recorded class: a tagging step naming a resource the owning service holds none
        // of. The call never ran, so nothing of the step's own condition was verified.
        Row {
            case: "a createTags step naming a VPC that does not exist",
            action: "aws:createTags",
            inputs: json!({
                "ResourceIds": [ABSENT_VPC],
                "Tags": [{"Key": "Managed", "Value": "automation"}],
            }),
            failure_type: "Action",
            refused_call: Some(("ec2", "CreateTags", "400")),
            detail_names: vec!["InvalidVpcID.NotFound", "CreateTags", "does not exist"],
        },
        // The same class with another resource kind named, and with the type declared.
        Row {
            case: "a createTags step naming a security group that does not exist",
            action: "aws:createTags",
            inputs: json!({
                "ResourceType": "EC2",
                "ResourceIds": [ABSENT_GROUP],
                "Tags": [{"Key": "Managed", "Value": "automation"}],
            }),
            failure_type: "Action",
            refused_call: Some(("ec2", "CreateTags", "400")),
            detail_names: vec!["InvalidGroup.NotFound", "CreateTags"],
        },
        // A step that calls ONE API, refused by this service's own Parameter Store.
        Row {
            case: "an executeAwsApi step whose read is refused",
            action: "aws:executeAwsApi",
            inputs: json!({
                "Service": "ssm",
                "Api": "GetParameter",
                "Name": ABSENT_PARAMETER,
            }),
            failure_type: "Action",
            refused_call: Some(("ssm", "GetParameter", "400")),
            detail_names: vec!["ParameterNotFound", "GetParameter"],
        },
        // A step that reads ONE property, whose read is refused: the property was never read,
        // so what failed is the refused call and not the assertion.
        Row {
            case: "an assertAwsResourceProperty step whose read is refused",
            action: "aws:assertAwsResourceProperty",
            inputs: json!({
                "Service": "ssm",
                "Api": "GetParameter",
                "Name": ABSENT_PARAMETER,
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": ["held"],
            }),
            failure_type: "Action",
            refused_call: Some(("ssm", "GetParameter", "400")),
            detail_names: vec!["ParameterNotFound", "GetParameter"],
        },
        // A step that sends a command to a node this Region holds none of: Run Command refuses
        // the send, so the step's own action is what failed.
        Row {
            case: "a runCommand step whose send is refused",
            action: "aws:runCommand",
            inputs: json!({
                "DocumentName": "AWS-RunShellScript",
                "InstanceIds": [ABSENT_NODE],
                "Parameters": {"commands": ["echo never-run"]},
            }),
            failure_type: "Action",
            refused_call: Some(("ssm", "SendCommand", "400")),
            detail_names: vec!["SendCommand"],
        },
        // The contrast: the call was ANSWERED and the value it reported is outside the ones the
        // step accepts, which is the step's own condition not holding.
        Row {
            case: "an assertAwsResourceProperty step whose property is outside its desired values",
            action: "aws:assertAwsResourceProperty",
            inputs: json!({
                "Service": "ssm",
                "Api": "GetParameter",
                "Name": HELD_PARAMETER,
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": ["wanted"],
            }),
            failure_type: "Verification",
            refused_call: None,
            detail_names: vec!["held", "wanted"],
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            action,
            inputs,
            failure_type,
            refused_call,
            detail_names,
        } = row;
        let name = format!("Classified-{index}");
        let (status, created) = create_runbook(&router, &name, &one_step(action, inputs)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the runbook must be stored, got {status} with {created}"
        );
        let id = start(&router, case, &name).await;
        let execution = at_rest(&router, case, &id).await;
        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Failed",
            "case {case:?}: expected the execution to fail, got {execution}"
        );

        let failed = step(&execution, STEP);
        let details = failed["FailureDetails"].clone();
        assert_eq!(
            (
                details["FailureStage"].as_str(),
                details["FailureType"].as_str()
            ),
            (Some("Invocation"), Some(failure_type)),
            "case {case:?}: expected the failure classified Invocation/{failure_type}, got \
             {failed}"
        );
        let detail = details["Details"][DETAIL][0]
            .as_str()
            .unwrap_or_default()
            .to_string();
        for named in &detail_names {
            assert!(
                detail.contains(named),
                "case {case:?}: expected the detail to name {named:?}, got {detail:?}"
            );
        }
        assert!(
            text(&failed, "FailureMessage").contains(&detail),
            "case {case:?}: expected the step's message to wrap what the call came to, got \
             {failed}"
        );
        // The CALL the refusal was of, which only a refused call has to name.
        let named = ["ServiceName", "APIName", "StatusCode"].map(|member| {
            details["Details"][member][0]
                .as_str()
                .unwrap_or_default()
                .to_string()
        });
        match refused_call {
            Some((service, api, status)) => {
                assert_eq!(
                    named,
                    [service.to_string(), api.to_string(), status.to_string()],
                    "case {case:?}: expected the failure to name the call it made, got {failed}"
                );
                // ... and the message that service worded the refusal in, which what the step
                // came to wraps.
                let exception = details["Details"][MESSAGE][0]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    detail.ends_with(&format!(": {exception}")),
                    "case {case:?}: expected what the step came to to wrap the called service's \
                     own message {exception:?}, got {detail:?}"
                );
            }
            None => {
                assert_eq!(
                    named,
                    [String::new(), String::new(), String::new()],
                    "case {case:?}: a condition that did not hold refused no call, got {failed}"
                );
                assert_eq!(
                    details["Details"][MESSAGE],
                    Value::Null,
                    "case {case:?}: a condition that did not hold has no refusal to report, \
                     got {failed}"
                );
            }
        }
    }

    // And nothing was tagged by any of it: the resources the refused calls named hold no tag,
    // and neither does the VPC this Region really has.
    for (case, resource) in [
        ("the VPC the refused call named", ABSENT_VPC),
        ("the group the refused call named", ABSENT_GROUP),
        ("the VPC of this Region", vpc_id.as_str()),
    ] {
        let tags = ec2_tags(&router, case, resource).await;
        assert!(
            tags.is_empty(),
            "case {case:?}: expected {resource} to carry no tag, got {tags:?}"
        );
    }
}

/// Store `value` in `name`, asserting the write succeeded.
async fn put(router: &MultiServiceRouter, name: &str, value: &str) {
    let (status, stored) = call_in_region(
        router,
        REGION,
        "PutParameter",
        &json!({"Name": name, "Value": value, "Type": "String", "Overwrite": true}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the parameter {name} must be stored first, got {status} with {stored:?}"
    );
}
