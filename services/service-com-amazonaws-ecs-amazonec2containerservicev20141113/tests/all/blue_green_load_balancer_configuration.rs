// SPDX-License-Identifier: CC0-1.0

//! What a `loadBalancers` entry has to state for Amazon ECS to shift traffic between two
//! target groups, how many such entries one service may hold, and the shares of traffic a
//! deployment STRATEGY may be asked to shift.
//!
//! The rules under test, each over its whole class rather than over one request:
//!
//! > 1. A `loadBalancers` entry's `advancedConfiguration` configures a blue/green traffic
//! >    shift, so the group it shifts traffic TO has to be one the request does not otherwise
//! >    name, and the IAM role Amazon ECS performs the shift under has to be stated: a
//! >    configuration repeating a group is refused `400 ClientException` "Duplicate
//! >    alternateTargetGroupArn found: <arn>", one stating no role `400 ClientException`
//! >    "roleArn is required but was blank for <targetGroupArn>", and neither stores
//! >    anything.
//! > 2. A request naming more load-balancer configurations than one ECS service may hold is
//! >    refused in the words Amazon ECS states THAT limit in, naming the limit, its subject
//! >    and the number of configurations the request carried.
//! > 3. A traffic-shifting percentage is held INCLUSIVELY to the range its own member
//! >    publishes, so the value at either end is accepted and reads back, and a value outside
//! >    it is refused `400 InvalidParameterException` with nothing created.
//!
//! Grounded in the model: `AdvancedConfiguration` is "The advanced settings for a load
//! balancer used in blue/green deployments. Specify the alternate target group, listener
//! rules, and IAM role required for traffic shifting during blue/green deployments", whose
//! `roleArn` is "the IAM role that grants Amazon ECS permission to call the Elastic Load
//! Balancing APIs for you" (`smithy_query(query="shape",shape="AdvancedConfiguration")`);
//! `CanaryConfiguration$canaryPercent` publishes "Valid values are multiples of 0.1 from 0.1
//! to 100.0" and `LinearConfiguration$stepPercent` "multiples of 0.1 from 3.0 to 100.0"
//! (`smithy_query(query="shape",shape="CanaryConfiguration,LinearConfiguration")`); the
//! strategies are that model's `DeploymentStrategy` enum (`ROLLING`, `BLUE_GREEN`, `LINEAR`,
//! `CANARY`). None of those members is `@required`, so every rule here is the service's, not
//! the shape's.
//!
//! The target groups are not values a request may invent — they live in the Elastic Load
//! Balancing v2 store — so this suite reuses the sibling harness that creates them through
//! that service's own API on the SAME engine.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, refusal};
use crate::load_balancer_target_groups::{
    create_body, create_target_group, emulator, register_definition, service_exists,
};

/// The role a blue/green configuration shifts its traffic under.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/ecsInfrastructureRole";

/// The production listener rule a blue/green configuration routes production traffic by.
const PRODUCTION_RULE: &str =
    "arn:aws:elasticloadbalancing:us-west-2:000000000000:listener-rule/app/bg/1/2/3";

/// One row of the role table: the case, the deployment strategy, the role the configuration
/// states, and the refusal the create must earn — `None` where it is served.
type RoleRow = (
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<String>,
);

/// One row of the duplicate table: the case, the `loadBalancers` list, and the refusal the
/// create must earn.
type DuplicateRow = (&'static str, Value, Option<String>);

/// One row of the percentage table: the case, the deployment configuration, the member a read
/// reports the share under, the member inside it that carries the share, the share a read must
/// report, and the refusal the create must earn.
type PercentRow = (
    &'static str,
    Value,
    &'static str,
    &'static str,
    f64,
    Option<&'static str>,
);

/// One `loadBalancers` entry naming `primary`, with the blue/green settings `alternate` and
/// `role` state — each `None` leaving that member out of the configuration entirely.
fn entry(primary: &str, alternate: Option<&str>, role: Option<&str>) -> Value {
    let mut advanced = json!({ "productionListenerRule": PRODUCTION_RULE });
    if let Some(alternate) = alternate {
        advanced["alternateTargetGroupArn"] = json!(alternate);
    }
    if let Some(role) = role {
        advanced["roleArn"] = json!(role);
    }
    json!([{
        "targetGroupArn": primary,
        "containerName": "web",
        "containerPort": 80,
        "advancedConfiguration": advanced,
    }])
}

/// `create_body` with the deployment configuration `configuration` added.
fn with_configuration(mut body: Value, configuration: Value) -> Value {
    body["deploymentConfiguration"] = configuration;
    body
}

/// The `loadBalancers` the named service holds, read back through `DescribeServices`.
async fn stored_entries(
    router: &MultiServiceRouter,
    cluster: &str,
    service_name: &str,
    case: &str,
) -> Vec<Value> {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [service_name] }),
        case,
    )
    .await;
    let services = list(&body, "services", case);
    assert_eq!(
        services.len(),
        1,
        "case {case:?}: expected exactly one described service, got {body}"
    );
    list(&services[0], "loadBalancers", case)
}

/// The deployment configuration the named service holds, read back through
/// `DescribeServices`.
async fn stored_configuration(
    router: &MultiServiceRouter,
    cluster: &str,
    service_name: &str,
    case: &str,
) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [service_name] }),
        case,
    )
    .await;
    let services = list(&body, "services", case);
    assert_eq!(
        services.len(),
        1,
        "case {case:?}: expected exactly one described service, got {body}"
    );
    services[0]["deploymentConfiguration"].clone()
}

/// RULE 1, the role: a blue/green configuration states the role Amazon ECS shifts the
/// traffic under, whichever strategy the deployment runs — and a configuration stating none
/// creates nothing.
///
/// The rows span what the rule generalises over: every deployment strategy that shifts
/// traffic between two groups (`BLUE_GREEN` and `LINEAR` — the strategies of the model's
/// `DeploymentStrategy` enum other than the rolling update and the canary), and, for each,
/// the role stated, left out and left blank.
#[tokio::test]
async fn a_blue_green_configuration_states_the_role_it_shifts_traffic_under() {
    let router = emulator();
    let cluster = "bg-role";
    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": cluster }),
        "the cluster every row creates its service in",
    )
    .await;
    let blue = create_target_group(&router, "bg-role-blue", "ip", "the production group").await;
    let green = create_target_group(&router, "bg-role-green", "ip", "the alternate group").await;
    let definition = register_definition(&router, "bg-role-family", "awsvpc", "the revision").await;

    // Each row: the case, the strategy, the role the configuration states, and the refusal
    // the create must earn — `None` for a create that is served.
    let rows: &[RoleRow] = &[
        ("a blue/green service stating its role", "BLUE_GREEN", Some(ROLE_ARN), None),
        ("a linear service stating its role", "LINEAR", Some(ROLE_ARN), None),
        (
            "a blue/green service stating no role",
            "BLUE_GREEN",
            None,
            Some(format!("roleArn is required but was blank for {blue}")),
        ),
        (
            "a linear service stating no role",
            "LINEAR",
            None,
            Some(format!("roleArn is required but was blank for {blue}")),
        ),
        (
            "a blue/green service whose role is blank",
            "BLUE_GREEN",
            Some("   "),
            Some(format!("roleArn is required but was blank for {blue}")),
        ),
    ];

    for (index, (case, strategy, role, expected)) in rows.iter().enumerate() {
        let name = format!("bg-role-svc-{index}");
        let request = with_configuration(
            create_body(
                cluster,
                &name,
                &definition,
                "awsvpc",
                entry(&blue, Some(&green), *role),
            ),
            json!({ "strategy": strategy, "bakeTimeInMinutes": 1 }),
        );
        match expected {
            None => {
                ok(&router, "CreateService", request, case).await;
                // The round trip: the configuration the create stored is the one a read of
                // the service reports.
                let stored = stored_entries(&router, cluster, &name, case).await;
                let advanced = &stored[0]["advancedConfiguration"];
                assert_eq!(
                    advanced["roleArn"].as_str(),
                    Some(ROLE_ARN),
                    "case {case:?}: expected the stored role {ROLE_ARN}, got {advanced}"
                );
                assert_eq!(
                    advanced["alternateTargetGroupArn"].as_str(),
                    Some(green.as_str()),
                    "case {case:?}: expected the stored alternate group {green}, got {advanced}"
                );
            }
            Some(message) => {
                let (code, stated) = refusal(&router, "CreateService", request, case).await;
                assert_eq!(
                    code, "ClientException",
                    "case {case:?}: expected the modelled ClientException, got {code} with \
                     {stated:?}"
                );
                assert_eq!(
                    stated, *message,
                    "case {case:?}: expected {message:?}, got {stated:?}"
                );
                assert!(
                    !service_exists(&router, cluster, &name, case).await,
                    "case {case:?}: the refused create must store no service"
                );
            }
        }
    }
}

/// RULE 1, the alternate group: the group a shift moves traffic TO is one the request does
/// not otherwise name, wherever in the request that other mention is.
///
/// The rows span the three places a repeat can appear — the entry's own primary group,
/// another entry's primary group, and another entry's alternate — against the configuration
/// naming two distinct groups, which is served.
#[tokio::test]
async fn an_alternate_target_group_is_not_a_group_the_request_already_names() {
    let router = emulator();
    let cluster = "bg-dup";
    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": cluster }),
        "the cluster every row creates its service in",
    )
    .await;
    let blue = create_target_group(&router, "bg-dup-blue", "ip", "the production group").await;
    let green = create_target_group(&router, "bg-dup-green", "ip", "the alternate group").await;
    let third = create_target_group(&router, "bg-dup-third", "ip", "a second production group")
        .await;
    let definition = register_definition(&router, "bg-dup-family", "awsvpc", "the revision").await;

    let second_entry = |primary: &str, alternate: Option<&str>| -> Value {
        let mut entries = entry(&blue, Some(&green), Some(ROLE_ARN));
        let mut extra = entry(primary, alternate, Some(ROLE_ARN));
        entries
            .as_array_mut()
            .expect("the first entry is a list")
            .push(extra.as_array_mut().expect("the second entry is a list")[0].take());
        entries
    };

    let rows: &[DuplicateRow] = &[
        (
            "a configuration naming two distinct groups",
            entry(&blue, Some(&green), Some(ROLE_ARN)),
            None,
        ),
        (
            "a configuration whose alternate group is its own primary",
            entry(&blue, Some(&blue), Some(ROLE_ARN)),
            Some(format!("Duplicate alternateTargetGroupArn found: {blue}")),
        ),
        (
            "a configuration whose alternate group is another entry's primary",
            second_entry(&green, None),
            Some(format!("Duplicate alternateTargetGroupArn found: {green}")),
        ),
        (
            "two configurations sharing one alternate group",
            second_entry(&third, Some(&green)),
            Some(format!("Duplicate alternateTargetGroupArn found: {green}")),
        ),
    ];

    for (index, (case, load_balancers, expected)) in rows.iter().enumerate() {
        let name = format!("bg-dup-svc-{index}");
        let request = with_configuration(
            create_body(cluster, &name, &definition, "awsvpc", load_balancers.clone()),
            json!({ "strategy": "BLUE_GREEN", "bakeTimeInMinutes": 1 }),
        );
        match expected {
            None => {
                ok(&router, "CreateService", request, case).await;
                let stored = stored_entries(&router, cluster, &name, case).await;
                assert_eq!(
                    stored[0]["advancedConfiguration"]["alternateTargetGroupArn"].as_str(),
                    Some(green.as_str()),
                    "case {case:?}: expected the stored alternate group {green}, got {stored:?}"
                );
            }
            Some(message) => {
                let (code, stated) = refusal(&router, "CreateService", request, case).await;
                assert_eq!(
                    code, "ClientException",
                    "case {case:?}: expected the modelled ClientException, got {code} with \
                     {stated:?}"
                );
                assert_eq!(
                    stated, *message,
                    "case {case:?}: expected {message:?}, got {stated:?}"
                );
                assert!(
                    !service_exists(&router, cluster, &name, case).await,
                    "case {case:?}: the refused create must store no service"
                );
            }
        }
    }
}

/// RULE 2: the refusal for more load-balancer configurations than one service may hold
/// names the limit, its subject and the count the request carried.
///
/// The rows are the submitted COUNT the message reports — one past the limit and several
/// past it — since that is the variable part of the sentence; the limit itself is the
/// service's published one.
#[tokio::test]
async fn too_many_load_balancer_configurations_are_refused_in_ecss_own_words() {
    let router = emulator();
    let cluster = "bg-count";
    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": cluster }),
        "the cluster every row creates its service in",
    )
    .await;
    let group = create_target_group(&router, "bg-count-tg", "ip", "the group every entry names")
        .await;
    let definition =
        register_definition(&router, "bg-count-family", "awsvpc", "the revision").await;
    let limit =
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::MAX_LOAD_BALANCERS;

    for extra in [1usize, 3] {
        let count = limit + extra;
        let case = format!("a create naming {count} load-balancer configurations");
        let entries = Value::Array(
            (0..count)
                .map(|_| {
                    json!({
                        "targetGroupArn": group.clone(),
                        "containerName": "web",
                        "containerPort": 80,
                    })
                })
                .collect(),
        );
        let name = format!("bg-count-svc-{count}");
        let (code, message) = refusal(
            &router,
            "CreateService",
            create_body(cluster, &name, &definition, "awsvpc", entries.clone()),
            &case,
        )
        .await;
        let expected = format!(
            "Maximum {limit} load balancer configurations allowed per ECS service.  Currently \
             {count} load balancer configurations in request."
        );
        assert_eq!(
            code, "ClientException",
            "case {case:?}: expected the modelled ClientException, got {code} with {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !service_exists(&router, cluster, &name, &case).await,
            "case {case:?}: the refused create must store no service"
        );
    }
}

/// RULE 3: a traffic-shifting percentage is held inclusively to the range its member
/// publishes, so the value at each end is created and reads back, and the value one
/// resolution step outside it creates nothing.
///
/// The rows walk both members, each end of each range, the value just past each end and one
/// well inside — the bounds taken from the two members' own docs, quoted in this suite's
/// header.
#[tokio::test]
async fn a_traffic_shifting_percentage_is_held_to_its_published_range() {
    let router = emulator();
    let cluster = "bg-percent";
    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": cluster }),
        "the cluster every row creates its service in",
    )
    .await;
    let definition =
        register_definition(&router, "bg-percent-family", "bridge", "the revision").await;

    // Each row: the case, the deployment configuration, the member a read reports the share
    // under, the member inside it that carries the share, the share it must report, and the
    // refusal the create must earn.
    let rows: &[PercentRow] = &[
        (
            "a canary at the ceiling",
            json!({ "strategy": "CANARY", "canaryConfiguration": { "canaryPercent": 100.0 } }),
            "canaryConfiguration",
            "canaryPercent",
            100.0,
            None,
        ),
        (
            "a canary at the floor",
            json!({ "strategy": "CANARY", "canaryConfiguration": { "canaryPercent": 0.1 } }),
            "canaryConfiguration",
            "canaryPercent",
            0.1,
            None,
        ),
        (
            "a canary well inside the range",
            json!({ "strategy": "CANARY", "canaryConfiguration": { "canaryPercent": 5.0 } }),
            "canaryConfiguration",
            "canaryPercent",
            5.0,
            None,
        ),
        (
            "a canary one resolution step past the ceiling",
            json!({ "strategy": "CANARY", "canaryConfiguration": { "canaryPercent": 100.1 } }),
            "canaryConfiguration",
            "canaryPercent",
            0.0,
            Some("Canary percent must be between 0.1 and 100.0 inclusive"),
        ),
        (
            "a canary under the floor",
            json!({ "strategy": "CANARY", "canaryConfiguration": { "canaryPercent": 0.0 } }),
            "canaryConfiguration",
            "canaryPercent",
            0.0,
            Some("Canary percent must be between 0.1 and 100.0 inclusive"),
        ),
        (
            "a linear step at the floor",
            json!({ "strategy": "LINEAR", "linearConfiguration": { "stepPercent": 3.0 } }),
            "linearConfiguration",
            "stepPercent",
            3.0,
            None,
        ),
        (
            "a linear step at the ceiling",
            json!({ "strategy": "LINEAR", "linearConfiguration": { "stepPercent": 100.0 } }),
            "linearConfiguration",
            "stepPercent",
            100.0,
            None,
        ),
        (
            "a linear step one resolution step under the floor",
            json!({ "strategy": "LINEAR", "linearConfiguration": { "stepPercent": 2.9 } }),
            "linearConfiguration",
            "stepPercent",
            0.0,
            Some("Step percent must be between 3.0 and 100.0 inclusive"),
        ),
        (
            "a linear step past the ceiling",
            json!({ "strategy": "LINEAR", "linearConfiguration": { "stepPercent": 100.1 } }),
            "linearConfiguration",
            "stepPercent",
            0.0,
            Some("Step percent must be between 3.0 and 100.0 inclusive"),
        ),
    ];

    for (index, (case, configuration, member, share_member, share, expected)) in
        rows.iter().enumerate()
    {
        let name = format!("bg-percent-svc-{index}");
        let request = with_configuration(
            create_body(cluster, &name, &definition, "bridge", json!([])),
            configuration.clone(),
        );
        match expected {
            None => {
                ok(&router, "CreateService", request, case).await;
                let stored = stored_configuration(&router, cluster, &name, case).await;
                let reported = stored[member][share_member].as_f64();
                assert_eq!(
                    reported,
                    Some(*share),
                    "case {case:?}: expected the stored share {share}, got {stored}"
                );
            }
            Some(message) => {
                let (code, stated) = refusal(&router, "CreateService", request, case).await;
                assert_eq!(
                    code, "InvalidParameterException",
                    "case {case:?}: expected the modelled InvalidParameterException, got {code} \
                     with {stated:?}"
                );
                assert_eq!(
                    stated, *message,
                    "case {case:?}: expected {message:?}, got {stated:?}"
                );
                assert!(
                    !service_exists(&router, cluster, &name, case).await,
                    "case {case:?}: the refused create must store no service"
                );
            }
        }
    }
}

/// RULE 1, the configuration itself: a deployment strategy that SHIFTS traffic needs those
/// blue/green settings to be there at all, so a `loadBalancers` entry carrying no
/// `advancedConfiguration` is refused under such a strategy and creates nothing — while the
/// rolling update, which replaces the service's tasks behind the one group each entry names,
/// needs none of it.
///
/// The rows span what the rule generalises over: each strategy of the model's
/// `DeploymentStrategy` enum (the three that shift traffic and the rolling one that does
/// not), against an entry that carries the configuration and one that carries none.
#[tokio::test]
async fn a_traffic_shifting_strategy_needs_the_blue_green_settings_to_be_stated() {
    let router = emulator();
    let cluster = "bg-missing";
    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": cluster }),
        "the cluster every row creates its service in",
    )
    .await;
    let blue = create_target_group(&router, "bg-missing-blue", "ip", "the production group").await;
    let green =
        create_target_group(&router, "bg-missing-green", "ip", "the alternate group").await;
    let definition =
        register_definition(&router, "bg-missing-family", "awsvpc", "the revision").await;

    // Each row: the case, the deployment configuration, whether the entry carries the
    // blue/green settings, and the words the refusal names the strategy with — empty for a
    // row the create is served for.
    let rows: &[(&str, Value, bool, &str)] = &[
        (
            "a blue/green service whose entry carries no advanced configuration",
            json!({ "strategy": "BLUE_GREEN", "bakeTimeInMinutes": 1 }),
            false,
            "blue/green",
        ),
        (
            "a linear service whose entry carries no advanced configuration",
            json!({ "strategy": "LINEAR", "linearConfiguration": { "stepPercent": 25.0 } }),
            false,
            "linear",
        ),
        (
            "a canary service whose entry carries no advanced configuration",
            json!({ "strategy": "CANARY", "canaryConfiguration": { "canaryPercent": 10.0 } }),
            false,
            "canary",
        ),
        (
            "a rolling service whose entry carries no advanced configuration",
            json!({ "strategy": "ROLLING" }),
            false,
            "",
        ),
        (
            "a linear service whose entry carries it",
            json!({ "strategy": "LINEAR", "linearConfiguration": { "stepPercent": 25.0 } }),
            true,
            "",
        ),
    ];

    for (index, (case, configuration, carries, wording)) in rows.iter().enumerate() {
        let refused = !wording.is_empty();
        let name = format!("bg-missing-svc-{index}");
        // An entry carrying NOTHING of the blue/green settings, against one that carries
        // them in full.
        let entries = if *carries {
            entry(&blue, Some(&green), Some(ROLE_ARN))
        } else {
            json!([{ "targetGroupArn": blue, "containerName": "web", "containerPort": 80 }])
        };
        let request = with_configuration(
            create_body(cluster, &name, &definition, "awsvpc", entries),
            configuration.clone(),
        );
        if refused {
            let (code, stated) = refusal(&router, "CreateService", request, case).await;
            assert_eq!(
                code, "ClientException",
                "case {case:?}: expected the modelled ClientException, got {code} with \
                 {stated:?}"
            );
            let expected = format!(
                "advancedConfiguration field is required for all loadBalancers when using \
                 the {wording} deployment strategy"
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                !service_exists(&router, cluster, &name, case).await,
                "case {case:?}: the refused create must store no service"
            );
        } else {
            ok(&router, "CreateService", request, case).await;
            assert!(
                service_exists(&router, cluster, &name, case).await,
                "case {case:?}: the served create must store its service"
            );
        }
    }
}
