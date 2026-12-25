// SPDX-License-Identifier: CC0-1.0

//! The deployment TARGETS a deployment group's Auto Scaling groups resolve, driven
//! over the wire with Amazon EC2 Auto Scaling mounted beside CodeDeploy on one
//! engine.
//!
//! RULE under test: `autoScalingGroups` is "a list of associated Amazon EC2 Auto
//! Scaling groups"
//! (`smithy_query(query="doc",shape="CreateDeploymentGroupInput",member="autoScalingGroups")`),
//! so a deployment of a group that names them resolves the instances those groups
//! are holding IN SERVICE as its deployment targets — whatever its deployment style
//! and however many groups it names — and deploys to them. `NO_INSTANCES` belongs
//! ONLY to a deployment whose selectors identify no instance at all, which for this
//! selector is a group holding none.
//!
//! The Auto Scaling groups, their capacity and their members all belong to Amazon
//! EC2 Auto Scaling, so every one of them is created and read through that
//! service's own front door; nothing reaches into its store.
//!
//! Nothing here waits a fixed time: each step LOOKS AGAIN until the condition
//! holds, and nothing asserts how long anything took.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{terminal_deployment, Emulator};

/// The service role every deployment group here is created with; no IAM store is
/// mounted beside these cases, so CodeDeploy only stores it.
const ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The revision every deployment below deploys: an AppSpec the request CARRIES, so
/// the deployment reads what it installs out of the call rather than fetching an
/// object (`smithy_query(query="shape",shape="AppSpecContent")`).
fn inline_revision() -> Value {
    json!({
        "revisionType": "AppSpecContent",
        "appSpecContent": {"content": "version: 0.0\nos: linux\n"},
    })
}

/// The text of every `<name>` element of an `awsQuery` XML answer, in document
/// order: Auto Scaling reports a group's members as a list, so a case reading them
/// back reads all of them.
fn xml_fields(document: &str, name: &str) -> Vec<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let mut values: Vec<String> = Vec::new();
    let mut rest = document;
    while let Some(start) = rest.find(&open) {
        let from = start + open.len();
        let Some(end) = rest[from..].find(&close) else {
            break;
        };
        values.push(rest[from..from + end].to_string());
        rest = &rest[from + end + close.len()..];
    }
    values
}

/// Create the Auto Scaling group `name` through that service's own API and bring it
/// to `capacity` instances, answering the ids it then holds IN SERVICE.
///
/// The group is created through the shared harness (which seeds the launch template
/// Amazon EC2 holds for it) and then grown through `UpdateAutoScalingGroup`, so the
/// instances are the very ones that service launched.
async fn given_group_of(emulator: &Emulator, case: &str, name: &str, capacity: usize) -> Vec<String> {
    emulator.given_auto_scaling_group(name).await;
    let size = capacity.to_string();
    let (status, body) = emulator
        .auto_scaling_query(
            "UpdateAutoScalingGroup",
            &[
                ("AutoScalingGroupName", name),
                ("MinSize", "0"),
                ("MaxSize", &size),
                ("DesiredCapacity", &size),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateAutoScalingGroup for {name} must succeed, got {status} with {body}"
    );
    in_service_members(emulator, case, name).await
}

/// The members the Auto Scaling group `name` reports IN SERVICE, as its own
/// `DescribeAutoScalingGroups` answers them, sorted so a case can state the fleet it
/// expects as a set.
async fn in_service_members(emulator: &Emulator, case: &str, name: &str) -> Vec<String> {
    let (status, body) = emulator
        .auto_scaling_query(
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", name)],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups for {name} must succeed, got {status} with {body}"
    );
    let mut members: Vec<String> = xml_fields(&body, "InstanceId");
    members.sort();
    members
}

/// Create the application `application` with one deployment group naming
/// `auto_scaling_groups`, with `extras` written over the request.
async fn given_deployment_group(
    emulator: &Emulator,
    application: &str,
    auto_scaling_groups: &[&str],
    extras: Value,
) -> String {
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
        "autoScalingGroups": auto_scaling_groups,
    });
    for (member, value) in extras.as_object().cloned().unwrap_or_default() {
        request[member] = value;
    }
    emulator.ok("CreateDeploymentGroup", request).await;
    group
}

/// The target ids `deployment` reports, sorted.
async fn reported_targets(emulator: &Emulator, deployment: &str) -> Vec<String> {
    let mut ids: Vec<String> = emulator
        .ok(
            "ListDeploymentTargets",
            json!({"deploymentId": deployment}),
        )
        .await["targetIds"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect();
    ids.sort();
    ids
}

/// RULE: a deployment of a group that names Auto Scaling groups deploys to the
/// instances those groups hold in service, reported as its instance targets, and
/// reaches `Succeeded` with no error information.
///
/// Rows differ along what the rule generalises over: how many Auto Scaling groups
/// the deployment group names, how many instances each holds, whether a name is
/// repeated (one hook, one fleet, one target per instance), and the deployment
/// STYLE — an in-place group beside a blue/green one that copies its Auto Scaling
/// group, whose original environment is the very fleet those groups hold.
#[tokio::test]
async fn a_deployment_deploys_to_the_instances_its_auto_scaling_groups_hold() {
    let emulator = Emulator::new();
    /// One row: the case, how many instances each named group holds, how many times
    /// each is named in the request, and the members the group carries beside them.
    type Row<'a> = (&'a str, &'a [usize], usize, Value);
    let cases: Vec<Row> = vec![
        ("one group holding one instance", &[1], 1, json!({})),
        ("one group holding two instances", &[2], 1, json!({})),
        ("two groups holding one instance each", &[1, 1], 1, json!({})),
        ("one group named twice", &[1], 2, json!({})),
        (
            "a blue/green group that copies its Auto Scaling group",
            &[2],
            1,
            json!({
                "deploymentStyle": {
                    "deploymentType": "BLUE_GREEN",
                    "deploymentOption": "WITH_TRAFFIC_CONTROL",
                },
                "loadBalancerInfo": {"elbInfoList": [{"name": "lb-asg-targets"}]},
                "blueGreenDeploymentConfiguration": {
                    "deploymentReadyOption": {"actionOnTimeout": "CONTINUE_DEPLOYMENT"},
                    "greenFleetProvisioningOption": {"action": "COPY_AUTO_SCALING_GROUP"},
                    "terminateBlueInstancesOnDeploymentSuccess": {"action": "KEEP_ALIVE"},
                },
            }),
        ),
    ];

    for (index, (case, fleets, named_times, extras)) in cases.iter().enumerate() {
        let application = format!("asg-targets-{index:02}");
        let mut expected: Vec<String> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for (position, instances) in fleets.iter().enumerate() {
            let name = format!("asg-targets-{index:02}-{position}");
            expected.extend(given_group_of(&emulator, case, &name, *instances).await);
            for _ in 0..*named_times {
                names.push(name.clone());
            }
        }
        expected.sort();
        assert_eq!(
            expected.len(),
            fleets.iter().sum::<usize>(),
            "case {case:?}: expected the Auto Scaling groups to hold their capacity in service, \
             got {expected:?}"
        );

        let named: Vec<&str> = names.iter().map(String::as_str).collect();
        let group =
            given_deployment_group(&emulator, &application, &named, extras.clone()).await;
        let deployment = emulator
            .ok(
                "CreateDeployment",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "revision": inline_revision(),
                }),
            )
            .await["deploymentId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateDeployment answers a deployment id"))
            .to_string();

        let info = terminal_deployment(&emulator, &deployment, case).await;
        assert_eq!(
            (info["status"].as_str(), &info["errorInformation"]),
            (Some("Succeeded"), &Value::Null),
            "case {case:?}: expected the deployment over the fleet its Auto Scaling groups hold \
             to succeed, got {info:?}"
        );

        let reported = reported_targets(&emulator, &deployment).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the deployment to target the instances its Auto Scaling \
             groups hold, got {reported:?}"
        );
    }
}

/// RULE, where it does NOT hold: a deployment group whose Auto Scaling groups hold
/// no instance identifies nothing to deploy to, which is the one outcome
/// `NO_INSTANCES` belongs to.
#[tokio::test]
async fn a_group_whose_auto_scaling_groups_hold_nothing_finds_no_instance() {
    let emulator = Emulator::new();
    let case = "an Auto Scaling group holding no instance";
    let application = "asg-targets-empty";
    emulator.given_auto_scaling_group("asg-targets-empty-0").await;
    let group =
        given_deployment_group(&emulator, application, &["asg-targets-empty-0"], json!({})).await;
    assert!(
        in_service_members(&emulator, case, "asg-targets-empty-0")
            .await
            .is_empty(),
        "case {case:?}: expected the Auto Scaling group to hold no instance"
    );
    let deployment = emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": inline_revision(),
            }),
        )
        .await["deploymentId"]
        .as_str()
        .expect("CreateDeployment answers a deployment id")
        .to_string();
    let info = terminal_deployment(&emulator, &deployment, case).await;
    assert_eq!(
        (
            info["status"].as_str(),
            info["errorInformation"]["code"].as_str()
        ),
        (Some("Failed"), Some("NO_INSTANCES")),
        "case {case:?}: expected a deployment that identified no instance to fail with \
         NO_INSTANCES, got {info:?}"
    );
}
