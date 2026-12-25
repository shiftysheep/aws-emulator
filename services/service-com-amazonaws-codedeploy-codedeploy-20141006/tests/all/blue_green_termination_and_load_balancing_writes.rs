// SPDX-License-Identifier: CC0-1.0

//! What a WRITE of a deployment group is judged on, driven over the wire through
//! the shared [`Emulator`] harness of `codedeploy_lifecycle`.
//!
//! RULE 1: a deployment group whose `deploymentStyle.deploymentType` is BLUE_GREEN
//! replaces its original environment with a new one, and such a deployment always
//! ends by either terminating the original instances or keeping them alive — so a
//! call that WRITES a `blueGreenDeploymentConfiguration` on such a group has to
//! state `terminateBlueInstancesOnDeploymentSuccess`. One that does not is refused
//! HTTP 400 `InvalidBlueGreenDeploymentConfigurationException` with the fixed
//! sentence [`TERMINATE_REQUIRED`], and nothing is stored for it. The whole
//! configuration is judged for itself BEFORE the load balancer the group's style
//! requires, so a request that states neither the termination behaviour nor a load
//! balancer is told about the configuration rather than about `loadBalancerInfo`.
//! A group running an in-place deployment acts on no such behaviour and keeps a
//! configuration that states none.
//!
//! RULE 2: the precondition that a group routing its traffic behind a load balancer
//! names one is judged on the load balancing the call WRITES. A create writes the
//! whole group, and an update writes the `loadBalancerInfo` it states — a member
//! the request names replaces the stored one whole — so an update that states one
//! naming no load balancer is refused and changes nothing, while an update that
//! states NONE writes no load balancing at all, leaves the group's where it was,
//! and is served even where it moves the group onto WITH_TRAFFIC_CONTROL.
//!
//! The rows differ along what the rules generalise over: the compute platform of
//! the application the group belongs to (`ComputePlatform`,
//! `smithy_query(query="shape",shape="ComputePlatform")`: Server | Lambda | ECS),
//! both members of the style (`DeploymentType`: IN_PLACE | BLUE_GREEN,
//! `DeploymentOption`: WITH_TRAFFIC_CONTROL | WITHOUT_TRAFFIC_CONTROL, and the
//! member a request leaves for the server-side default), which options the
//! blue/green configuration states
//! (`smithy_query(query="shape",shape="BlueGreenDeploymentConfiguration")`:
//! terminateBlueInstancesOnDeploymentSuccess, deploymentReadyOption,
//! greenFleetProvisioningOption, and no configuration at all), and which form the
//! load balancer is named in (`LoadBalancerInfo`'s lists, a specification whose
//! lists name nothing, and no specification at all).

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{error_code, Emulator};

/// The service role every deployment group here is written with.
const ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// The modelled error a blue/green configuration "provided in an invalid format"
/// earns (`smithy_query(query="shape",shape="InvalidBlueGreenDeploymentConfigurationException")`:
/// a client error, HTTP 400).
const INVALID_BLUE_GREEN: &str = "InvalidBlueGreenDeploymentConfigurationException";

/// The modelled error a load balancer specification that names none earns
/// (`smithy_query(query="shape",shape="InvalidLoadBalancerInfoException")`: a
/// client error, HTTP 400).
const INVALID_LOAD_BALANCER: &str = "InvalidLoadBalancerInfoException";

/// CodeDeploy's sentence for a blue/green group whose configuration says nothing
/// about what becomes of the original environment's instances: entirely fixed text,
/// with no name, id or value of the request in it.
const TERMINATE_REQUIRED: &str = "Terminate blue instances on deployment success behaviour \
                                  cannot be set to null for Blue Green deployments";

/// CodeDeploy's sentence for an EC2/on-premises group whose style routes traffic
/// behind a load balancer while its specification names none: fixed text around the
/// `deploymentOption` value the group states.
fn load_balancer_required(deployment_option: &str) -> String {
    format!(
        "The specification for load balancing in the deployment group is invalid. The \
         deploymentOption value is set to {deployment_option}, but no load balancer or target \
         group has been specified in loadBalancerInfo."
    )
}

/// CodeDeploy's sentence for an Amazon ECS group whose specification names no load
/// balancer: fixed text in full, naming the platform class and the member.
const ECS_LOAD_BALANCER_REQUIRED: &str =
    "For ECS deployment group, loadBalancerInfo must be specified";

/// A `deploymentStyle` naming the members the row states.
fn style(deployment_type: Option<&str>, deployment_option: Option<&str>) -> Value {
    let mut named = json!({});
    if let Some(deployment_type) = deployment_type {
        named["deploymentType"] = json!(deployment_type);
    }
    if let Some(deployment_option) = deployment_option {
        named["deploymentOption"] = json!(deployment_option);
    }
    named
}

/// When the replacement environment starts taking traffic.
fn ready_option() -> Value {
    json!({"actionOnTimeout": "CONTINUE_DEPLOYMENT", "waitTimeInMinutes": 0})
}

/// A configuration stating only when the replacement environment takes traffic.
fn ready_only() -> Value {
    json!({"deploymentReadyOption": ready_option()})
}

/// A configuration stating how the replacement environment is provisioned beside
/// that.
fn ready_and_provisioning() -> Value {
    json!({
        "deploymentReadyOption": ready_option(),
        "greenFleetProvisioningOption": {"action": "DISCOVER_EXISTING"},
    })
}

/// A configuration stating what becomes of the original environment as well.
fn complete_configuration() -> Value {
    json!({
        "deploymentReadyOption": ready_option(),
        "greenFleetProvisioningOption": {"action": "DISCOVER_EXISTING"},
        "terminateBlueInstancesOnDeploymentSuccess": {
            "action": "TERMINATE",
            "terminationWaitTimeInMinutes": 5,
        },
    })
}

/// A configuration whose one option beside the ready one is what becomes of the
/// original environment.
fn terminating_only() -> Value {
    json!({
        "deploymentReadyOption": ready_option(),
        "terminateBlueInstancesOnDeploymentSuccess": {
            "action": "KEEP_ALIVE",
            "terminationWaitTimeInMinutes": 0,
        },
    })
}

/// Assert that `stored` carries every member `expected` states, which is what a
/// write of a structure member leaves behind.
fn assert_carries(case: &str, stored: &Value, expected: &Value) {
    for (member, value) in expected.as_object().into_iter().flatten() {
        assert_eq!(
            &stored[member], value,
            "case {case:?}: expected the stored configuration to carry {member} as {value}, got \
             {stored:?}"
        );
    }
}

/// A `loadBalancerInfo` naming one Classic Load Balancer.
fn classic_load_balancer() -> Value {
    json!({"elbInfoList": [{"name": "lb-blue"}]})
}

/// A `loadBalancerInfo` naming the pair an Amazon ECS deployment moves its
/// production traffic between.
fn target_group_pair() -> Value {
    json!({"targetGroupPairInfoList": [{
        "targetGroups": [{"name": "tg-blue"}, {"name": "tg-green"}],
        "prodTrafficRoute": {"listenerArns": [
            "arn:aws:elasticloadbalancing:us-east-1:123456789012:listener/app/lb/0/1"
        ]},
    }]})
}

/// Create an application on `platform`.
async fn given_application(emulator: &Emulator, name: &str, platform: &str) {
    emulator
        .ok(
            "CreateApplication",
            json!({"applicationName": name, "computePlatform": platform}),
        )
        .await;
}

/// The `deploymentGroupInfo` `GetDeploymentGroup` reports for `group`.
async fn group_info(emulator: &Emulator, application: &str, group: &str) -> Value {
    emulator
        .ok(
            "GetDeploymentGroup",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await["deploymentGroupInfo"]
        .clone()
}

/// One row of the termination table: the case, the compute platform, the style the
/// create states (null for none), the `blueGreenDeploymentConfiguration` it carries
/// (null for none), the `loadBalancerInfo` it names (null for none), and the
/// sentence it is refused with — `None` where the group is created.
type TerminationRow = (
    &'static str,
    &'static str,
    Value,
    Value,
    Value,
    Option<&'static str>,
);

/// RULE 1 at the operation that CREATES a deployment group, and what the group's
/// own reader then answers.
#[tokio::test]
async fn a_blue_green_group_is_created_only_with_a_termination_behaviour() {
    let emulator = Emulator::new();
    let blue_green = || style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL"));
    let rows: Vec<TerminationRow> = vec![
        (
            "a blue/green group whose configuration states only the ready option",
            "Server",
            blue_green(),
            ready_only(),
            classic_load_balancer(),
            Some(TERMINATE_REQUIRED),
        ),
        (
            "a blue/green group whose configuration states the provisioning options",
            "Server",
            blue_green(),
            ready_and_provisioning(),
            classic_load_balancer(),
            Some(TERMINATE_REQUIRED),
        ),
        (
            // The configuration is judged for itself, ahead of the load balancer
            // the style requires: the caller is told which member of the
            // configuration is missing rather than about `loadBalancerInfo`.
            "a blue/green group naming neither the behaviour nor a load balancer",
            "Server",
            blue_green(),
            ready_and_provisioning(),
            Value::Null,
            Some(TERMINATE_REQUIRED),
        ),
        (
            "an ECS group whose configuration states only the ready option",
            "ECS",
            blue_green(),
            ready_only(),
            target_group_pair(),
            Some(TERMINATE_REQUIRED),
        ),
        (
            "a blue/green group stating the behaviour beside every other option",
            "Server",
            blue_green(),
            complete_configuration(),
            classic_load_balancer(),
            None,
        ),
        (
            "a blue/green group stating the behaviour alone",
            "Server",
            blue_green(),
            terminating_only(),
            classic_load_balancer(),
            None,
        ),
        (
            "an ECS group stating the behaviour beside every other option",
            "ECS",
            blue_green(),
            complete_configuration(),
            target_group_pair(),
            None,
        ),
        (
            // No configuration is written, so there is none to be incomplete.
            "a blue/green group carrying no configuration at all",
            "Server",
            blue_green(),
            Value::Null,
            classic_load_balancer(),
            None,
        ),
        (
            // An in-place deployment replaces no environment, so it ends in no
            // decision about the original instances — under either traffic option.
            "an in-place group whose configuration states only the ready option",
            "Server",
            style(Some("IN_PLACE"), Some("WITHOUT_TRAFFIC_CONTROL")),
            ready_only(),
            Value::Null,
            None,
        ),
        (
            "an in-place group routing traffic, stating the provisioning options",
            "Server",
            style(Some("IN_PLACE"), Some("WITH_TRAFFIC_CONTROL")),
            ready_and_provisioning(),
            classic_load_balancer(),
            None,
        ),
        (
            // The type nothing stated is the server-side default's in-place one.
            "a group stating only the traffic-controlled option",
            "Server",
            style(None, Some("WITH_TRAFFIC_CONTROL")),
            ready_and_provisioning(),
            classic_load_balancer(),
            None,
        ),
        (
            "a group stating no style at all",
            "Server",
            Value::Null,
            ready_and_provisioning(),
            Value::Null,
            None,
        ),
    ];

    for (index, (case, platform, named_style, configuration, load_balancer, refused)) in
        rows.iter().enumerate()
    {
        let application = format!("bg-termination-{index:02}");
        given_application(&emulator, &application, platform).await;
        let group = format!("{application}-dg");
        let mut request = json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "serviceRoleArn": ROLE,
        });
        if !named_style.is_null() {
            request["deploymentStyle"] = named_style.clone();
        }
        if !configuration.is_null() {
            request["blueGreenDeploymentConfiguration"] = configuration.clone();
        }
        if !load_balancer.is_null() {
            request["loadBalancerInfo"] = load_balancer.clone();
        }

        let (status, body) = emulator.call("CreateDeploymentGroup", request).await;
        match refused {
            Some(sentence) => {
                assert_eq!(
                    (status, error_code(&body).as_str(), body["message"].as_str()),
                    (400, INVALID_BLUE_GREEN, Some(*sentence)),
                    "case {case:?}: expected 400 {INVALID_BLUE_GREEN} with {sentence:?}, got \
                     {status} with {body:?}"
                );
                // Nothing was stored for the refused create.
                let (read_status, read_body) = emulator
                    .call(
                        "GetDeploymentGroup",
                        json!({"applicationName": application, "deploymentGroupName": group}),
                    )
                    .await;
                assert_eq!(
                    (read_status, error_code(&read_body).as_str()),
                    (400, "DeploymentGroupDoesNotExistException"),
                    "case {case:?}: expected the refused group to resolve to nothing, got \
                     {read_status} with {read_body:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the group to be created, got {status} with {body:?}"
                );
                let info = group_info(&emulator, &application, &group).await;
                if configuration.is_null() {
                    assert!(
                        info["blueGreenDeploymentConfiguration"].is_null(),
                        "case {case:?}: expected the group to carry no blue/green \
                         configuration, got {info:?}"
                    );
                } else {
                    assert_carries(
                        case,
                        &info["blueGreenDeploymentConfiguration"],
                        configuration,
                    );
                }
            }
        }
    }
}

/// RULE 1 at the other operation that WRITES a group's blue/green configuration: an
/// update that moves a group onto the blue/green type, or that replaces a blue/green
/// group's configuration, is judged the same way — and an update that writes no
/// configuration leaves the group's where it was.
#[tokio::test]
async fn an_update_writes_a_blue_green_configuration_only_with_the_behaviour() {
    let emulator = Emulator::new();
    let application = "bg-termination-update";
    given_application(&emulator, application, "Server").await;
    let group = format!("{application}-dg");
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": ROLE,
                "deploymentStyle": style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
                "loadBalancerInfo": classic_load_balancer(),
                "blueGreenDeploymentConfiguration": complete_configuration(),
            }),
        )
        .await;

    // (case, the members the update names besides the application and the group,
    // the sentence it is refused with — `None` where it is served)
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "a replacement configuration stating no termination behaviour",
            json!({"blueGreenDeploymentConfiguration": ready_and_provisioning()}),
            Some(TERMINATE_REQUIRED),
        ),
        (
            // The style the update would leave the group running is what the
            // behaviour belongs to, so stating the blue/green type with such a
            // configuration is refused just the same.
            "that configuration beside the blue/green type",
            json!({
                "deploymentStyle": style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
                "blueGreenDeploymentConfiguration": ready_only(),
            }),
            Some(TERMINATE_REQUIRED),
        ),
        (
            // An update that writes no configuration at all leaves the complete one
            // the group carries, so there is nothing to be incomplete.
            "an update naming no configuration",
            json!({"outdatedInstancesStrategy": "IGNORE"}),
            None,
        ),
        (
            "a replacement configuration stating the behaviour",
            json!({"blueGreenDeploymentConfiguration": terminating_only()}),
            None,
        ),
        (
            // Moved onto an in-place style, the group may carry a configuration
            // that says nothing about the original instances.
            "an in-place style beside a configuration without the behaviour",
            json!({
                "deploymentStyle": style(Some("IN_PLACE"), Some("WITHOUT_TRAFFIC_CONTROL")),
                "blueGreenDeploymentConfiguration": ready_only(),
            }),
            None,
        ),
    ];

    for (case, members, refused) in cases {
        let before = group_info(&emulator, application, &group).await;
        let mut request = json!({
            "applicationName": application,
            "currentDeploymentGroupName": group,
        });
        for (member, value) in members.as_object().into_iter().flatten() {
            request[member] = value.clone();
        }
        let (status, body) = emulator.call("UpdateDeploymentGroup", request).await;
        let after = group_info(&emulator, application, &group).await;
        match refused {
            Some(sentence) => {
                assert_eq!(
                    (status, error_code(&body).as_str(), body["message"].as_str()),
                    (400, INVALID_BLUE_GREEN, Some(sentence)),
                    "case {case:?}: expected 400 {INVALID_BLUE_GREEN} with {sentence:?}, got \
                     {status} with {body:?}"
                );
                assert_eq!(
                    after, before,
                    "case {case:?}: expected the refused update to change nothing, got {after:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the update to be served, got {status} with {body:?}"
                );
                let expected = members
                    .get("blueGreenDeploymentConfiguration")
                    .cloned()
                    .unwrap_or_else(|| before["blueGreenDeploymentConfiguration"].clone());
                assert_carries(case, &after["blueGreenDeploymentConfiguration"], &expected);
            }
        }
    }
}

/// One row of the update table: the case, the members the update names besides the
/// application and the group, and the sentence it is refused with — `None` where it
/// is served.
type UpdateRow = (&'static str, Value, Option<String>);

/// RULE 2 at the operation that UPDATES a deployment group, on the platform whose
/// traffic a load balancer is what moves: the update is judged on the load balancing
/// it WRITES, so one that states none is served even where it puts the group on the
/// traffic-controlled option, and the style it wrote reads back.
#[tokio::test]
async fn an_update_is_judged_on_the_load_balancing_it_writes() {
    let emulator = Emulator::new();
    let application = "lb-write-scope";
    given_application(&emulator, application, "Server").await;
    let group = format!("{application}-dg");
    // A group that routes no traffic behind a load balancer, and names none.
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": ROLE,
                "deploymentStyle": style(Some("IN_PLACE"), Some("WITHOUT_TRAFFIC_CONTROL")),
            }),
        )
        .await;

    let traffic_controlled = || style(Some("IN_PLACE"), Some("WITH_TRAFFIC_CONTROL"));
    let rows: Vec<UpdateRow> = vec![
        (
            // The recorded case: the style alone, with the group's load balancing
            // left exactly as it was.
            "the traffic-controlled option alone",
            json!({"deploymentStyle": traffic_controlled()}),
            None,
        ),
        (
            // The update DOES write a specification now, and one naming nothing at
            // all: the group would route its traffic through no load balancer.
            "a specification whose lists are present but empty",
            json!({"loadBalancerInfo": {
                "elbInfoList": [],
                "targetGroupInfoList": [],
                "targetGroupPairInfoList": [],
            }}),
            Some(load_balancer_required("WITH_TRAFFIC_CONTROL")),
        ),
        (
            "a specification naming nothing at all",
            json!({"loadBalancerInfo": {}}),
            Some(load_balancer_required("WITH_TRAFFIC_CONTROL")),
        ),
        (
            "a specification naming a Classic Load Balancer",
            json!({"loadBalancerInfo": classic_load_balancer()}),
            None,
        ),
        (
            "a specification naming a target group, beside the style",
            json!({
                "deploymentStyle": traffic_controlled(),
                "loadBalancerInfo": {"targetGroupInfoList": [{"name": "tg-blue"}]},
            }),
            None,
        ),
        (
            "an unrelated update of the group that carries one",
            json!({"outdatedInstancesStrategy": "IGNORE"}),
            None,
        ),
    ];

    for (case, members, refused) in rows {
        let before = group_info(&emulator, application, &group).await;
        let mut request = json!({
            "applicationName": application,
            "currentDeploymentGroupName": group,
        });
        for (member, value) in members.as_object().into_iter().flatten() {
            request[member] = value.clone();
        }
        let (status, body) = emulator.call("UpdateDeploymentGroup", request).await;
        let after = group_info(&emulator, application, &group).await;
        match refused {
            Some(sentence) => {
                assert_eq!(
                    (status, error_code(&body).as_str(), body["message"].as_str()),
                    (400, INVALID_LOAD_BALANCER, Some(sentence.as_str())),
                    "case {case:?}: expected 400 {INVALID_LOAD_BALANCER} with {sentence:?}, got \
                     {status} with {body:?}"
                );
                assert_eq!(
                    after, before,
                    "case {case:?}: expected the refused update to change nothing, got {after:?}"
                );
            }
            None => {
                assert_eq!(
                    (status, &body),
                    (200, &json!({})),
                    "case {case:?}: expected the update to be served with an empty body, got \
                     {status} with {body:?}"
                );
                // What the update wrote is what the group reads back with: the
                // style it stated, and the load balancing it stated — or the one it
                // left alone where it stated none.
                let expected_option = members["deploymentStyle"]["deploymentOption"]
                    .as_str()
                    .map_or_else(
                        || before["deploymentStyle"]["deploymentOption"].clone(),
                        |option| json!(option),
                    );
                let expected_load_balancer = members
                    .get("loadBalancerInfo")
                    .cloned()
                    .unwrap_or_else(|| before["loadBalancerInfo"].clone());
                assert_eq!(
                    (
                        after["deploymentStyle"]["deploymentOption"].clone(),
                        after["loadBalancerInfo"].clone(),
                    ),
                    (expected_option, expected_load_balancer),
                    "case {case:?}: expected the update to be read back, got {after:?}"
                );
            }
        }
    }
}

/// RULE 2 on the platform AWS words the refusal its own way for: an Amazon ECS
/// group's update is judged on the same scope, with that platform's sentence.
#[tokio::test]
async fn an_ecs_update_is_judged_on_the_load_balancing_it_writes() {
    let emulator = Emulator::new();
    let application = "lb-write-scope-ecs";
    given_application(&emulator, application, "ECS").await;
    let group = format!("{application}-dg");
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "serviceRoleArn": ROLE,
                "deploymentStyle": style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
                "loadBalancerInfo": target_group_pair(),
            }),
        )
        .await;

    // Writing a specification that names nothing is refused, in the platform's own
    // words, and the group keeps the pair it was created with.
    let case = "an ECS update clearing the specification it carries";
    let (status, body) = emulator
        .call(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "loadBalancerInfo": {},
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str(), body["message"].as_str()),
        (400, INVALID_LOAD_BALANCER, Some(ECS_LOAD_BALANCER_REQUIRED)),
        "case {case:?}: expected 400 {INVALID_LOAD_BALANCER} with \
         {ECS_LOAD_BALANCER_REQUIRED:?}, got {status} with {body:?}"
    );
    let info = group_info(&emulator, application, &group).await;
    assert_eq!(
        info["loadBalancerInfo"],
        target_group_pair(),
        "case {case:?}: expected the refused update to change nothing, got {info:?}"
    );

    // An update that writes no specification is served, and the pair stays.
    let case = "an ECS update naming no specification";
    let (status, body) = emulator
        .call(
            "UpdateDeploymentGroup",
            json!({
                "applicationName": application,
                "currentDeploymentGroupName": group,
                "deploymentStyle": style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL")),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to be served, got {status} with {body:?}"
    );
    let info = group_info(&emulator, application, &group).await;
    assert_eq!(
        info["loadBalancerInfo"],
        target_group_pair(),
        "case {case:?}: expected the group to keep the pair it carries, got {info:?}"
    );
}
