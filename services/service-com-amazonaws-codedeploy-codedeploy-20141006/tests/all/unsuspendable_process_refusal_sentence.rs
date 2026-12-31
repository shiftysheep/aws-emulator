// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a request that asks CodeDeploy to suspend an Amazon EC2 Auto Scaling
//! process it does not suspend during a deployment is refused with, driven over the
//! wire through every operation that takes the member.
//!
//! RULE under test: `ec2DeploymentOptions.autoScalingGroupProcessesToSuspend` takes
//! only the processes `AutoScalingGroupProcess` carries
//! (`smithy_query(query="shape",shape="AutoScalingGroupProcess")`: AZRebalance,
//! InstanceRefresh, ScheduledActions, Terminate), and an entry that is a process
//! Amazon EC2 Auto Scaling HAS but a deployment may not suspend earns
//! `InvalidAutoScalingGroupProcessToSuspendException` (HTTP 400) whose sentence
//! names that entry, states the suspendable processes and then ENDS with the
//! remediation that goes with it — the caller has to take the entry out of the list
//! and try again. The sentence is the same whichever operation carried the member,
//! wherever in the list the entry sits and however long the list is, and a list of
//! suspendable processes is served instead of refused. An entry past the maximum
//! length the model puts on one
//! (`smithy_query(query="shape",shape="AutoScalingGroupProcessesToSuspendList")`,
//! member @length min 1 max 255) is refused for that LENGTH instead, with the
//! sentence stating the bound rather than quoting a name too long to quote.
//!
//! The Auto Scaling group the deployment group holds belongs to Amazon EC2 Auto
//! Scaling, so it is created through that service's own front door.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    deployment_on_free_group, refused_sentence, terminal_deployment, Emulator,
};

/// The service role the deployment groups here are created with; no IAM store is
/// mounted beside these cases, so CodeDeploy only stores it.
const ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The modelled error every refusal below carries.
const REFUSAL: &str = "InvalidAutoScalingGroupProcessToSuspendException";

/// The suspendable processes the refusal states: the model's
/// `AutoScalingGroupProcess` value set
/// (`smithy_query(query="shape",shape="AutoScalingGroupProcess")`), as the sentence
/// renders it.
const VALID: &str = "Valid values are: AZRebalance, InstanceRefresh, ScheduledActions, Terminate.";

/// The revision the served deployment below deploys: an AppSpec the request
/// CARRIES, so no other store has to hold one.
fn inline_revision() -> Value {
    json!({
        "revisionType": "AppSpecContent",
        "appSpecContent": {"content": "version: 0.0\nos: linux\n"},
    })
}

/// RULE: the refusal for a process a deployment may not suspend ends with the
/// remediation sentence, at every operation that takes the member.
///
/// Rows differ along WHICH process Amazon EC2 Auto Scaling process the request names
/// (its `SuspendProcesses` action's `ScalingProcesses`: Launch, AddToLoadBalancer,
/// AlarmNotification, HealthCheck, ReplaceUnhealthy are the ones outside CodeDeploy's
/// four), along where in the list it sits (alone, after a suspendable one, before
/// one, last of a list at the modelled maximum of four entries) and along the length
/// of the list (`AutoScalingGroupProcessesToSuspendList`, @length 0..4).
#[tokio::test]
async fn a_process_a_deployment_may_not_suspend_is_refused_with_the_remediation() {
    let emulator = Emulator::new();
    let application = "asg-process-remediation";
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;
    let asg = "asg-process-remediation-web";
    emulator.given_auto_scaling_group(asg).await;
    let group = "asg-process-remediation-dg";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": ROLE,
                "autoScalingGroups": [asg],
            }),
        )
        .await;

    // (case, the processes the request names, the entry the sentence names)
    let cases: &[(&str, &[&str], &str)] = &[
        ("a launch process alone", &["Launch"], "Launch"),
        (
            "a health check process after a suspendable one",
            &["Terminate", "HealthCheck"],
            "HealthCheck",
        ),
        (
            "an unhealthy replacement process before a suspendable one",
            &["ReplaceUnhealthy", "InstanceRefresh"],
            "ReplaceUnhealthy",
        ),
        (
            "a load balancer registration process alone",
            &["AddToLoadBalancer"],
            "AddToLoadBalancer",
        ),
        (
            "an alarm notification process last of the four the list may hold",
            &[
                "Terminate",
                "AZRebalance",
                "ScheduledActions",
                "AlarmNotification",
            ],
            "AlarmNotification",
        ),
    ];

    for (index, (case, processes, named)) in cases.iter().enumerate() {
        let options = json!({"autoScalingGroupProcessesToSuspend": processes});
        let expected = format!(
            "These Auto Scaling processes cannot be suspended during a deployment: '{named}'. \
             {VALID} Remove them, and then try again."
        );
        for (operation, request) in [
            (
                "CreateDeployment",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "revision": inline_revision(),
                    "ec2DeploymentOptions": options.clone(),
                }),
            ),
            (
                "CreateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": format!("{group}-{index}"),
                    "serviceRoleArn": ROLE,
                    "autoScalingGroups": [asg],
                    "ec2DeploymentOptions": options.clone(),
                }),
            ),
            (
                "UpdateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "currentDeploymentGroupName": group,
                    "ec2DeploymentOptions": options.clone(),
                }),
            ),
        ] {
            let answered = refused_sentence(&emulator, case, operation, request, REFUSAL).await;
            assert_eq!(
                answered, expected,
                "case {case:?} at {operation}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}

/// RULE, at the OTHER readings of an entry outside the four: a name that is no Auto
/// Scaling process at all — which is what a suspendable name in the wrong case is,
/// the names being case sensitive — is told that; a name past the maximum length the
/// model puts on an entry is refused for that length, whatever it spells; and an
/// entry that IS suspendable is not refused at all: the deployment is served and
/// reads back carrying the processes it asked for.
///
/// Rows differ along what the name is (a suspendable one mis-cased, one upper-cased,
/// a name no Auto Scaling group has) and along its LENGTH against the member's
/// modelled maximum.
#[tokio::test]
async fn a_name_that_is_no_process_is_told_so_and_a_suspendable_list_is_served() {
    let emulator = Emulator::new();
    let application = "asg-process-contrast";
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;
    let asg = "asg-process-contrast-web";
    emulator.given_auto_scaling_group(asg).await;
    let group = "asg-process-contrast-dg";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": ROLE,
                "autoScalingGroups": [asg],
            }),
        )
        .await;

    for (case, name) in [
        ("a suspendable name in the wrong case", "terminate".to_string()),
        ("a suspendable name upper-cased", "TERMINATE".to_string()),
        ("a name no Auto Scaling group has", "Reboot".to_string()),
    ] {
        let expected = format!(
            "Invalid Auto Scaling process names to suspend: '{name}'. Process names are case \
             sensitive. {VALID}"
        );
        let answered = refused_sentence(
            &emulator,
            case,
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": inline_revision(),
                "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": [name]},
            }),
            REFUSAL,
        )
        .await;
        assert_eq!(
            answered, expected,
            "case {case:?} at CreateDeployment: expected {expected:?}, got {answered:?}"
        );
    }

    // A name past the maximum the model puts on an entry of the list (255
    // characters) is refused for its LENGTH, whatever process it starts with.
    for (case, name) in [
        (
            "a name one character past the maximum",
            "T".repeat(256),
        ),
        (
            "a suspendable name padded past the maximum",
            format!("Terminate{}", "q".repeat(300)),
        ),
    ] {
        let expected = "Each process name in autoScalingGroupProcessesToSuspend can be at most 255 \
                        characters long. Valid values are: AZRebalance, InstanceRefresh, \
                        ScheduledActions, Terminate.";
        let answered = refused_sentence(
            &emulator,
            case,
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": inline_revision(),
                "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": [name]},
            }),
            REFUSAL,
        )
        .await;
        assert_eq!(
            answered, expected,
            "case {case:?} at CreateDeployment: expected {expected:?}, got {answered:?}"
        );
    }

    // Every suspendable process in one call is no refusal at all: the deployment is
    // created and reads back carrying them.
    let suspendable = json!(["AZRebalance", "InstanceRefresh", "ScheduledActions", "Terminate"]);
    let created = deployment_on_free_group(
        &emulator,
        json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "revision": inline_revision(),
            "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": suspendable.clone()},
        }),
    )
    .await;
    let case = "every suspendable process at once";
    let deployment = created["deploymentId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a deploymentId, got {created:?}"))
        .to_string();
    let info = terminal_deployment(&emulator, &deployment, case).await;
    assert_eq!(
        info["ec2DeploymentOptions"]["autoScalingGroupProcessesToSuspend"], suspendable,
        "case {case:?}: expected the deployment to carry the processes it asked for, got {info:?}"
    );
}
