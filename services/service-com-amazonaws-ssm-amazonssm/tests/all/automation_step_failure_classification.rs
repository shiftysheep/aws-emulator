// SPDX-License-Identifier: CC0-1.0

//! How an Automation step's failure is CLASSIFIED, end to end: the `FailureDetails` a step
//! carries once the service call its action invoked was refused, and the ones it carries when
//! the property it asserted was not at a value it accepts.
//!
//! RULE under test: a step whose ONE service call did not hold failed where that call was being
//! made and what failed is the step's VERIFICATION of it — `FailureStage` `Invocation`,
//! `FailureType` `Verification`, from the catalogs
//! `smithy_query(query="shape",shape="FailureDetails")` documents — and its `Details` carry
//! exactly one key, `VerificationErrorMessage`, holding what the call came to. For a REFUSED
//! call that is the refusal as the SDK the action calls through renders it: the fixed text
//! `An error occurred (<ErrorCode>) when calling the <Api> operation: ` with the code and the
//! operation of the refused call, followed by the message the called service worded (empty
//! where it worded none). For a call that was answered it is the property mismatch. Nothing of
//! the call besides is reported: no service, no operation, no status and no exception message.
//! The step's own `FailureMessage` wraps that same cause, and the execution's is the failed
//! step's.
//!
//! The rows differ along what the rule generalises over: WHICH action invoked the call
//! (`aws:createTags`, `aws:executeAwsApi`, `aws:assertAwsResourceProperty`, `aws:runCommand`),
//! WHICH service refused it (Amazon EC2 and Systems Manager), and WHICH resource the refused
//! call named — beside the one row whose call was answered and whose own property is what did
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

/// The one `FailureDetails$Details` key a step whose call did not hold reports.
const DETAIL: &str = "VerificationErrorMessage";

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
    /// The refusal the detail must render, as `(ErrorCode, Api)` read off the refused call;
    /// `None` for the row whose call was answered, which refused nothing.
    refusal: Option<(&'static str, &'static str)>,
    /// What else the detail the failure reports must name — the value or the resource the
    /// cause is about.
    detail_names: Vec<&'static str>,
}

/// RULE: a step whose one service call did not hold — refused, or answered outside the values
/// the step accepts — is a `Verification` failure of the `Invocation` stage whose details carry
/// what that call came to and nothing else.
#[tokio::test]
async fn a_step_whose_call_did_not_hold_reports_the_cause_as_its_only_verification_detail() {
    let router = emulator();
    let (vpc_id, _group_id) = network(&router, "the classification table", "10.44.0.0/16").await;
    put(&router, HELD_PARAMETER, "held").await;

    let rows = vec![
        // The recorded class: a tagging step naming a resource the owning service holds none
        // of, refused by Amazon EC2.
        Row {
            case: "a createTags step naming a VPC that does not exist",
            action: "aws:createTags",
            inputs: json!({
                "ResourceIds": [ABSENT_VPC],
                "Tags": [{"Key": "Managed", "Value": "automation"}],
            }),
            refusal: Some(("InvalidVpcID.NotFound", "CreateTags")),
            detail_names: vec!["does not exist"],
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
            refusal: Some(("InvalidGroup.NotFound", "CreateTags")),
            detail_names: vec![ABSENT_GROUP],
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
            refusal: Some(("ParameterNotFound", "GetParameter")),
            detail_names: vec![],
        },
        // A step that reads ONE property, whose read is refused: the property was never read,
        // so what the detail carries is the refusal rather than a mismatch.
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
            refusal: Some(("ParameterNotFound", "GetParameter")),
            detail_names: vec![],
        },
        // A step that sends a command to a node this Region holds none of: Run Command refuses
        // the send.
        Row {
            case: "a runCommand step whose send is refused",
            action: "aws:runCommand",
            inputs: json!({
                "DocumentName": "AWS-RunShellScript",
                "InstanceIds": [ABSENT_NODE],
                "Parameters": {"commands": ["echo never-run"]},
            }),
            refusal: Some(("InvalidInstanceId", "SendCommand")),
            detail_names: vec![],
        },
        // The contrast: the call was ANSWERED and the value it reported is outside the ones the
        // step accepts, which is the step's own property not holding — the same classification,
        // with the mismatch as its one detail.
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
            refusal: None,
            detail_names: vec!["held", "wanted"],
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            action,
            inputs,
            refusal,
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
            (Some("Invocation"), Some("Verification")),
            "case {case:?}: expected the failure classified Invocation/Verification, got {failed}"
        );
        // The details carry the cause and NOTHING of the call besides it.
        let keys: Vec<String> = details["Details"]
            .as_object()
            .map(|members| members.keys().cloned().collect())
            .unwrap_or_default();
        assert_eq!(
            keys,
            vec![DETAIL.to_string()],
            "case {case:?}: expected {DETAIL} to be the one detail reported, got {failed}"
        );
        let detail = details["Details"][DETAIL][0]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // A REFUSED call renders as the SDK the action calls through renders it, with the code
        // and the operation of the call that was refused.
        if let Some((code, api)) = refusal {
            let rendered = format!("An error occurred ({code}) when calling the {api} operation: ");
            assert!(
                detail.starts_with(&rendered),
                "case {case:?}: expected the detail to render the refusal as {rendered:?}, got \
                 {detail:?}"
            );
        }
        for named in &detail_names {
            assert!(
                detail.contains(named),
                "case {case:?}: expected the detail to name {named:?}, got {detail:?}"
            );
        }
        // The step's own message wraps that cause, and the execution reports the failed step's.
        assert!(
            text(&failed, "FailureMessage").contains(&detail),
            "case {case:?}: expected the step's message to wrap what the call came to, got \
             {failed}"
        );
        assert_eq!(
            text(&execution, "FailureMessage"),
            text(&failed, "FailureMessage"),
            "case {case:?}: expected the execution to report the failed step's message, got \
             {execution}"
        );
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
