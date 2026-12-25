// SPDX-License-Identifier: CC0-1.0

//! The REFUSAL a request earns for leaving a deployment group asking CodeDeploy to
//! suspend Auto Scaling processes with no Auto Scaling group to suspend them on,
//! driven over the wire with Amazon EC2 Auto Scaling mounted beside CodeDeploy.
//!
//! RULE under test: `ec2DeploymentOptions.autoScalingGroupProcessesToSuspend` acts on
//! the instances of the deployment group's own Auto Scaling groups
//! (`smithy_query(query="shape",shape="EC2DeploymentOptions")`), so every operation
//! that would leave a group naming processes while holding no Auto Scaling group is
//! refused with `InvalidAutoScalingGroupProcessToSuspendException` (HTTP 400)
//! carrying ONE fixed sentence, whichever operation it was sent to and whichever
//! processes it named — and the refused call writes nothing at all: the deployment
//! group keeps the Auto Scaling group it had and that group keeps the managed launch
//! hook CodeDeploy installed on it. A call that leaves the group asking for no
//! suspension is served, and the one that deregisters the group reports the hooks it
//! could not clean up.
//!
//! The Auto Scaling groups and their hooks belong to Amazon EC2 Auto Scaling, so each
//! is created and read through that service's own front door; nothing reaches into
//! its store.

use serde_json::{json, Value};

use crate::auto_scaling_managed_launch_hook::{hook_count, hooks_of};
use crate::codedeploy_lifecycle::{error_code, xml_field, Emulator};

/// The service role every deployment group here is created with; no IAM store is
/// mounted beside these cases, so CodeDeploy only stores it.
const ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The sentence CodeDeploy refuses such a request with. Entirely fixed text: it names
/// the member, what the member acts on and the two ways out of the combination, so no
/// process name, group name or application name stands in it.
const NO_AUTO_SCALING_GROUP: &str =
    "autoScalingGroupProcessesToSuspend applies only to instances in an Auto Scaling group, and \
     the deployment group has no Auto Scaling groups. Add an Auto Scaling group to the deployment \
     group or remove autoScalingGroupProcessesToSuspend, and then try again.";

/// The revision a deployment below deploys: an AppSpec the request CARRIES, so no
/// other store has to hold one.
fn inline_revision() -> Value {
    json!({
        "revisionType": "AppSpecContent",
        "appSpecContent": {"content": "version: 0.0\nos: linux\n"},
    })
}

/// Create the application `application`, answering nothing.
async fn given_application(emulator: &Emulator, application: &str) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;
}

/// The `deploymentGroupInfo` a read of `group` reports.
async fn group_info(emulator: &Emulator, application: &str, group: &str) -> Value {
    emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deploymentGroupInfo"]
        .clone()
}

/// Which operation a row sends, so each row states the call that carries the member
/// rather than a request built for one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sent {
    /// `CreateDeploymentGroup`, naming processes for a group it creates with no Auto
    /// Scaling group.
    CreateGroup,
    /// `UpdateDeploymentGroup`, naming the processes itself while it clears the Auto
    /// Scaling groups.
    UpdateNamingProcesses,
    /// `UpdateDeploymentGroup`, clearing the Auto Scaling groups while the processes
    /// the STORED group asked for stay set.
    UpdateKeepingProcesses,
    /// `CreateDeployment`, naming processes for a deployment group that holds none.
    CreateDeployment,
}

/// RULE: one sentence for the one combination, at every operation that reads the
/// member.
///
/// Rows differ along the OPERATION the request is sent to (the two that write a group
/// and the one that runs a deployment, and for an update along whether the request or
/// the stored group names the processes) and along the processes named — each value
/// `AutoScalingGroupProcess` carries
/// (`smithy_query(query="shape",shape="AutoScalingGroupProcess")`: AZRebalance,
/// InstanceRefresh, ScheduledActions, Terminate) and several at once.
#[tokio::test]
async fn one_sentence_refuses_processes_with_no_group_to_suspend_them_on() {
    let emulator = Emulator::new();

    // (case, the operation the row sends, the processes it names)
    let cases: &[(&str, Sent, &[&str])] = &[
        (
            "a created group naming one process",
            Sent::CreateGroup,
            &["Terminate"],
        ),
        (
            "a created group naming a process the recorded case did not",
            Sent::CreateGroup,
            &["InstanceRefresh"],
        ),
        (
            "a created group naming every process",
            Sent::CreateGroup,
            &["AZRebalance", "InstanceRefresh", "ScheduledActions", "Terminate"],
        ),
        (
            "an update naming processes while clearing the Auto Scaling groups",
            Sent::UpdateNamingProcesses,
            &["AZRebalance"],
        ),
        (
            "an update clearing the Auto Scaling groups while the processes stay set",
            Sent::UpdateKeepingProcesses,
            &["ScheduledActions"],
        ),
        (
            "a deployment naming processes for a group that holds none",
            Sent::CreateDeployment,
            &["Terminate"],
        ),
    ];

    for (index, (case, sent, processes)) in cases.iter().enumerate() {
        let application = format!("asg-processes-sentence-{index:02}");
        given_application(&emulator, &application).await;
        let group = format!("{application}-dg");
        let options = json!({"autoScalingGroupProcessesToSuspend": processes});

        // The group each row sends its call against, created with whatever the row's
        // operation needs it to hold.
        let mut create = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "serviceRoleArn": ROLE,
        });
        match sent {
            Sent::CreateGroup => {}
            Sent::UpdateNamingProcesses | Sent::UpdateKeepingProcesses => {
                let asg = format!("{application}-asg");
                emulator.given_auto_scaling_group(&asg).await;
                create["autoScalingGroups"] = json!([asg]);
                if *sent == Sent::UpdateKeepingProcesses {
                    create["ec2DeploymentOptions"] = options.clone();
                }
            }
            Sent::CreateDeployment => {}
        }
        let (operation, request) = match sent {
            Sent::CreateGroup => {
                create["ec2DeploymentOptions"] = options.clone();
                ("CreateDeploymentGroup", create)
            }
            Sent::UpdateNamingProcesses => {
                emulator.ok("CreateDeploymentGroup", create).await;
                (
                    "UpdateDeploymentGroup",
                    json!({
                        "applicationName": application,
                        "currentDeploymentGroupName": group,
                        "autoScalingGroups": [],
                        "ec2DeploymentOptions": options.clone(),
                    }),
                )
            }
            Sent::UpdateKeepingProcesses => {
                emulator.ok("CreateDeploymentGroup", create).await;
                (
                    "UpdateDeploymentGroup",
                    json!({
                        "applicationName": application,
                        "currentDeploymentGroupName": group,
                        "autoScalingGroups": [],
                    }),
                )
            }
            Sent::CreateDeployment => {
                emulator.ok("CreateDeploymentGroup", create).await;
                (
                    "CreateDeployment",
                    json!({
                        "applicationName": application,
                        "deploymentGroupName": group,
                        "revision": inline_revision(),
                        "ec2DeploymentOptions": options.clone(),
                    }),
                )
            }
        };

        let (status, body) = emulator.call(operation, request).await;
        assert_eq!(
            (status, error_code(&body).as_str(), body["message"].as_str()),
            (
                400,
                "InvalidAutoScalingGroupProcessToSuspendException",
                Some(NO_AUTO_SCALING_GROUP)
            ),
            "case {case:?} at {operation}: expected 400 \
             InvalidAutoScalingGroupProcessToSuspendException {NO_AUTO_SCALING_GROUP:?}, got \
             {status} with {body:?}"
        );
    }
}

/// RULE, at what the refused call LEAVES BEHIND: the verdict is reached before
/// anything is written, so the deployment group still holds its Auto Scaling group and
/// the processes it asked to suspend, and the Auto Scaling group still carries the very
/// managed launch hook CodeDeploy installed on it. The call that clears both members
/// together is served, deregisters the group — reporting the hooks it could not clean
/// up, of which there are none — and takes the hook off.
#[tokio::test]
async fn a_refused_update_leaves_the_group_and_its_managed_hook_as_they_were() {
    let emulator = Emulator::new();
    let application = "asg-processes-refusal-hook";
    given_application(&emulator, application).await;
    let asg = "asg-processes-refusal-hook-web";
    emulator.given_auto_scaling_group(asg).await;
    let group = "asg-processes-refusal-hook-dg";
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": ROLE,
                "autoScalingGroups": [asg],
                "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": ["Terminate"]},
            }),
        )
        .await;
    let installed = hooks_of(&emulator, asg).await;
    let hook = xml_field(&installed, "LifecycleHookName")
        .unwrap_or_else(|| panic!("setup: no LifecycleHookName in {installed}"));

    let (status, body) = emulator
        .call(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "autoScalingGroups": [],
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str(), body["message"].as_str()),
        (
            400,
            "InvalidAutoScalingGroupProcessToSuspendException",
            Some(NO_AUTO_SCALING_GROUP)
        ),
        "case \"an update emptying the groups while the processes stay set\": expected the \
         refusal, got {status} with {body:?}"
    );
    let stored = group_info(&emulator, application, group).await;
    assert_eq!(
        (
            stored["autoScalingGroups"][0]["name"].as_str(),
            stored["autoScalingGroups"][0]["hook"].as_str(),
            &stored["ec2DeploymentOptions"]["autoScalingGroupProcessesToSuspend"],
        ),
        (Some(asg), Some(hook.as_str()), &json!(["Terminate"])),
        "case \"a refused update\": expected the group to keep what it had, got {stored:?}"
    );
    let kept = hooks_of(&emulator, asg).await;
    assert_eq!(
        (hook_count(&kept), xml_field(&kept, "LifecycleHookName")),
        (1, Some(hook.clone())),
        "case \"a refused update\": expected the Auto Scaling group to keep its hook, got {kept}"
    );

    // Clearing both members in one call asks for no suspension at all, so it is
    // served: the group is deregistered and its hook comes off.
    let answered = emulator
        .ok(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "autoScalingGroups": [],
                "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": []},
            }),
        )
        .await;
    assert_eq!(
        answered["hooksNotCleanedUp"].as_array().map(Vec::len),
        Some(0),
        "case \"an update clearing both members\": expected every hook to be cleaned up, got \
         {answered:?}"
    );
    let after = group_info(&emulator, application, group).await;
    assert_eq!(
        after["autoScalingGroups"],
        json!([]),
        "case \"an update clearing both members\": expected no Auto Scaling group, got {after:?}"
    );
    let detached = hooks_of(&emulator, asg).await;
    assert_eq!(
        hook_count(&detached),
        0,
        "case \"an update clearing both members\": expected the hook to be gone, got {detached}"
    );
}
