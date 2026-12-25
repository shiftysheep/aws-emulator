// SPDX-License-Identifier: CC0-1.0

//! The `ec2DeploymentOptions` a deployment group carries and a deployment RUNS
//! UNDER, driven over the wire.
//!
//! RULE under test, in two halves:
//!
//! * a deployment's `ec2DeploymentOptions` are the ones its request states, else
//!   the ones its deployment group is configured with — `CreateDeployment` and the
//!   group both take the member
//!   (`smithy_query(query="shape",shape="EC2DeploymentOptions")`), and a read of the
//!   deployment reports the options it will actually run under
//!   (`DeploymentInfo$ec2DeploymentOptions`), so a deployment that states none is
//!   not a deployment that suspends nothing;
//! * the processes that member names are suspended on the deployment group's own
//!   Auto Scaling groups, so no call may leave a group asking to suspend processes
//!   it has no Auto Scaling group to suspend them on — judged on what the group
//!   would carry AFTER the call, whichever of the two members the call changes.
//!
//! The Auto Scaling groups belong to Amazon EC2 Auto Scaling, so each is created
//! through that service's own front door; nothing reaches into its store.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, Emulator};

/// The service role every deployment group here is created with; no IAM store is
/// mounted beside these cases, so CodeDeploy only stores it.
const ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// `InvalidAutoScalingGroupProcessToSuspendException`'s sentence for a group that
/// would be left asking to suspend processes with no Auto Scaling group to suspend
/// them on, as this service words it
/// (`codedeploy::state::auto_scaling_processes::NO_AUTO_SCALING_GROUP`).
const NO_AUTO_SCALING_GROUP: &str =
    "autoScalingGroupProcessesToSuspend applies only to instances in an Auto Scaling group, and \
     the deployment group has no Auto Scaling groups. Add an Auto Scaling group to the deployment \
     group or remove autoScalingGroupProcessesToSuspend, and then try again.";

/// The revision every deployment below deploys: an AppSpec the request CARRIES.
fn inline_revision() -> Value {
    json!({
        "revisionType": "AppSpecContent",
        "appSpecContent": {"content": "version: 0.0\nos: linux\n"},
    })
}

/// Create the application `application` with one deployment group naming the Auto
/// Scaling group `asg` and carrying `options`, answering the group's name.
async fn given_group(
    emulator: &Emulator,
    application: &str,
    asg: &str,
    options: Option<Value>,
) -> String {
    emulator.given_auto_scaling_group(asg).await;
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": application, "computePlatform": "Server"}),
        )
        .await;
    let group = format!("{application}-dg");
    let mut request = json!({
        "applicationName": application,
        "deploymentGroupName": group,
        "serviceRoleArn": ROLE,
        "autoScalingGroups": [asg],
    });
    if let Some(options) = options {
        request["ec2DeploymentOptions"] = options;
    }
    emulator.ok("CreateDeploymentGroup", request).await;
    group
}

/// The `deploymentInfo` of the deployment `deployment`.
async fn deployment_info(emulator: &Emulator, deployment: &str) -> Value {
    emulator
        .ok("GetDeployment", json!({"deploymentId": deployment}))
        .await["deploymentInfo"]
        .clone()
}

/// The `deploymentGroupInfo` of `group`.
async fn group_info(emulator: &Emulator, application: &str, group: &str) -> Value {
    emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deploymentGroupInfo"]
        .clone()
}

/// RULE: a deployment runs under the `ec2DeploymentOptions` its request states, and
/// under its deployment group's where it states none — and a read of it reports
/// those options.
///
/// Rows differ along what the rule generalises over: which side states the options,
/// how many processes the list names and which of them (the model's own values,
/// `smithy_query(query="shape",shape="AutoScalingGroupProcess")`: AZRebalance |
/// InstanceRefresh | ScheduledActions | Terminate), a request that overrides the
/// group's list with an EMPTY one, and both sides stating nothing at all.
#[tokio::test]
async fn a_deployment_runs_under_its_own_ec2_deployment_options_else_its_group_s() {
    let emulator = Emulator::new();
    /// One row: the case, the options the GROUP carries, the options the REQUEST
    /// states, and the `autoScalingGroupProcessesToSuspend` the deployment must
    /// report (`None` for a deployment that reports no options at all).
    type Row<'a> = (&'a str, Option<Value>, Option<Value>, Option<Value>);
    let cases: Vec<Row> = vec![
        (
            "a group naming one process, a request naming no options",
            Some(json!({"autoScalingGroupProcessesToSuspend": ["Terminate"]})),
            None,
            Some(json!(["Terminate"])),
        ),
        (
            "a group naming every process, a request naming no options",
            Some(json!({"autoScalingGroupProcessesToSuspend": [
                "AZRebalance", "InstanceRefresh", "ScheduledActions", "Terminate",
            ]})),
            None,
            Some(json!([
                "AZRebalance",
                "InstanceRefresh",
                "ScheduledActions",
                "Terminate"
            ])),
        ),
        (
            "a request naming processes of its own over a group that names others",
            Some(json!({"autoScalingGroupProcessesToSuspend": ["Terminate"]})),
            Some(json!({"autoScalingGroupProcessesToSuspend": ["ScheduledActions"]})),
            Some(json!(["ScheduledActions"])),
        ),
        (
            "a request naming an empty list over a group that names one process",
            Some(json!({"autoScalingGroupProcessesToSuspend": ["Terminate"]})),
            Some(json!({"autoScalingGroupProcessesToSuspend": []})),
            Some(json!([])),
        ),
        (
            "a request naming processes over a group that names no options",
            None,
            Some(json!({"autoScalingGroupProcessesToSuspend": ["InstanceRefresh"]})),
            Some(json!(["InstanceRefresh"])),
        ),
        (
            "neither side naming any option",
            None,
            None,
            None,
        ),
    ];

    for (index, (case, group_options, request_options, expected)) in cases.iter().enumerate() {
        let application = format!("ec2-options-{index:02}");
        let asg = format!("ec2-options-asg-{index:02}");
        let group = given_group(&emulator, &application, &asg, group_options.clone()).await;
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "revision": inline_revision(),
        });
        if let Some(options) = request_options {
            request["ec2DeploymentOptions"] = options.clone();
        }
        let deployment = emulator.ok("CreateDeployment", request).await["deploymentId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateDeployment answers a deployment id"))
            .to_string();

        let info = deployment_info(&emulator, &deployment).await;
        match expected {
            Some(processes) => assert_eq!(
                info["ec2DeploymentOptions"]["autoScalingGroupProcessesToSuspend"],
                *processes,
                "case {case:?}: expected the deployment to report the processes it suspends, got \
                 {:?}",
                info["ec2DeploymentOptions"]
            ),
            None => assert!(
                info["ec2DeploymentOptions"].is_null(),
                "case {case:?}: expected a deployment neither side gave options to report none, \
                 got {:?}",
                info["ec2DeploymentOptions"]
            ),
        }
    }
}

/// RULE: no call may leave a deployment group asking to suspend Auto Scaling
/// processes while it has no Auto Scaling group to suspend them on — so an update
/// that takes the Auto Scaling groups away from a group whose processes STAY set is
/// refused, with nothing of it applied.
///
/// Rows differ along which member the update changes: the Auto Scaling groups alone
/// (the stored processes decide it), the processes alone, both at once, and the two
/// calls that leave the group asking for nothing — one clearing the processes
/// beside the groups, one on a group that asked for none to begin with.
#[tokio::test]
async fn an_update_may_not_leave_a_group_suspending_processes_with_no_group_to_suspend_on() {
    let emulator = Emulator::new();
    /// One row: the case, the options the group is created with, the members the
    /// update states, and whether it is refused.
    type Row<'a> = (&'a str, Option<Value>, Value, bool);
    let cases: Vec<Row> = vec![
        (
            "an update removing the Auto Scaling groups while the processes stay set",
            Some(json!({"autoScalingGroupProcessesToSuspend": ["Terminate"]})),
            json!({"autoScalingGroups": []}),
            true,
        ),
        (
            "an update naming processes while removing the Auto Scaling groups",
            None,
            json!({
                "autoScalingGroups": [],
                "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": ["AZRebalance"]},
            }),
            true,
        ),
        (
            "an update replacing the processes while removing the Auto Scaling groups",
            Some(json!({"autoScalingGroupProcessesToSuspend": ["Terminate"]})),
            json!({
                "autoScalingGroups": [],
                "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": ["ScheduledActions"]},
            }),
            true,
        ),
        (
            "an update clearing the processes beside the Auto Scaling groups",
            Some(json!({"autoScalingGroupProcessesToSuspend": ["Terminate"]})),
            json!({
                "autoScalingGroups": [],
                "ec2DeploymentOptions": {"autoScalingGroupProcessesToSuspend": []},
            }),
            false,
        ),
        (
            "an update removing the Auto Scaling groups of a group that suspends nothing",
            None,
            json!({"autoScalingGroups": []}),
            false,
        ),
    ];

    for (index, (case, group_options, patch, is_refused)) in cases.iter().enumerate() {
        let application = format!("ec2-options-update-{index:02}");
        let asg = format!("ec2-options-update-asg-{index:02}");
        let group = given_group(&emulator, &application, &asg, group_options.clone()).await;
        let mut request = json!({
            "applicationName": application,
            "currentDeploymentGroupName": group,
        });
        for (member, value) in patch.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let (status, body) = emulator.call("UpdateDeploymentGroup", request).await;
        let stored = group_info(&emulator, &application, &group).await;

        if *is_refused {
            assert_eq!(
                (status, error_code(&body).as_str(), body["message"].as_str()),
                (
                    400,
                    "InvalidAutoScalingGroupProcessToSuspendException",
                    Some(NO_AUTO_SCALING_GROUP)
                ),
                "case {case:?}: expected the update to be refused, got {status} with {body:?}"
            );
            // Nothing of the refused update was applied: the group keeps both the
            // Auto Scaling group it had and the processes it asked to suspend.
            assert_eq!(
                (
                    stored["autoScalingGroups"][0]["name"].as_str(),
                    &stored["ec2DeploymentOptions"]["autoScalingGroupProcessesToSuspend"],
                ),
                (
                    Some(asg.as_str()),
                    group_options
                        .as_ref()
                        .map_or(&Value::Null, |options| {
                            &options["autoScalingGroupProcessesToSuspend"]
                        })
                ),
                "case {case:?}: expected the refused update to change nothing, got {stored:?}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the update to be served, got {status} with {body:?}"
        );
        assert_eq!(
            stored["autoScalingGroups"],
            json!([]),
            "case {case:?}: expected the group to hold no Auto Scaling group, got {stored:?}"
        );
        assert!(
            stored["ec2DeploymentOptions"]["autoScalingGroupProcessesToSuspend"]
                .as_array()
                .is_none_or(Vec::is_empty),
            "case {case:?}: expected the group to ask for no suspension, got {:?}",
            stored["ec2DeploymentOptions"]
        );
    }
}
