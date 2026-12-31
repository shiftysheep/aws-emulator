// SPDX-License-Identifier: CC0-1.0

//! The members a `CreateFleet` for an ANYWHERE fleet may NOT carry, over the wire.
//!
//! THE RULE UNDER TEST: the model's own `CreateFleet` documentation splits the operation's
//! parameters by compute type — a managed EC2 fleet is created from "either `BuildId` or
//! `ScriptId`", `EC2InboundPermissions`, `EC2InstanceType`, `FleetType` and a
//! `RuntimeConfiguration`, and it is a managed fleet's INSTANCES whose game sessions the
//! new-session protection policy and the resource-creation limit policy govern, while an
//! Anywhere fleet is created from `ComputeType`, `Locations` and `Name`. So a create that asks
//! for an Anywhere fleet and states a member that configures managed hosting is refused with
//! HTTP 400 and the modelled `InvalidRequestException`, naming the member it may not carry: a
//! member whose value travels as text must be blank, one that carries a structure or a list
//! must be null. The refused create stores no fleet, and every one of those members still
//! configures a MANAGED fleet, so the refusal is about the compute type and not about the
//! member.
//!
//! The harness (`GameLift`, `error_code`, `error_message`) is the one `hosting_loop.rs` defines
//! and drives the production dispatch path with.

use serde_json::{json, Value};

use crate::hosting_loop::{error_code, error_message, GameLift};

/// The custom location every Anywhere create below deploys to: an Anywhere fleet is created
/// from "`Locations` specifying a custom location".
const CUSTOM_LOCATION: &str = "custom-anywhere-site";

/// One member of the MANAGED kind: how a request states it, and the refusal an Anywhere create
/// stating it must answer.
struct Row {
    member: &'static str,
    stated: Value,
    expected_message: &'static str,
}

/// The members an Anywhere create may not carry. The rows differ along what the rule
/// generalises over: WHICH managed-only member the create states — the build or script deployed
/// to the instances, the instance type and the capacity purchasing those instances are bought
/// with, the inbound ports opened on them, the processes they run, and the two policies that
/// govern the game sessions they host — and the KIND of value it carries, which is what decides
/// whether the refusal says the field must be blank or must be null.
fn rows() -> Vec<Row> {
    vec![
        Row {
            member: "BuildId",
            stated: json!("build-managed-only"),
            expected_message: "The field 'BuildId' must be blank.",
        },
        Row {
            member: "ScriptId",
            stated: json!("script-managed-only"),
            expected_message: "The field 'ScriptId' must be blank.",
        },
        Row {
            member: "EC2InstanceType",
            stated: json!("c5.large"),
            expected_message: "The field 'EC2InstanceType' must be blank.",
        },
        Row {
            member: "FleetType",
            stated: json!("SPOT"),
            expected_message: "The field 'FleetType' must be blank.",
        },
        Row {
            member: "NewGameSessionProtectionPolicy",
            stated: json!("FullProtection"),
            expected_message: "The field 'NewGameSessionProtectionPolicy' must be blank.",
        },
        Row {
            member: "EC2InboundPermissions",
            stated: json!([{
                "FromPort": 7777,
                "ToPort": 7780,
                "IpRange": "0.0.0.0/0",
                "Protocol": "UDP",
            }]),
            expected_message: "The field 'EC2InboundPermissions' must be null.",
        },
        Row {
            member: "RuntimeConfiguration",
            stated: json!({
                "ServerProcesses": [{
                    "LaunchPath": "/local/game/server",
                    "ConcurrentExecutions": 2,
                }],
            }),
            expected_message: "The field 'RuntimeConfiguration' must be null.",
        },
        Row {
            member: "ResourceCreationLimitPolicy",
            stated: json!({"NewGameSessionsPerCreator": 4, "PolicyPeriodInMinutes": 20}),
            expected_message: "The field 'ResourceCreationLimitPolicy' must be null.",
        },
    ]
}

/// The `FleetId`s `DescribeFleetAttributes` reports for the whole collection.
async fn stored_fleet_ids(gamelift: &GameLift) -> Vec<String> {
    let described = gamelift.ok("DescribeFleetAttributes", json!({})).await;
    described["FleetAttributes"]
        .as_array()
        .map(|fleets| {
            fleets
                .iter()
                .map(|fleet| {
                    fleet["FleetId"]
                        .as_str()
                        .unwrap_or_else(|| panic!("a reported fleet names itself, got {fleet}"))
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_else(|| panic!("DescribeFleetAttributes must report a collection, got {described}"))
}

/// An Anywhere create stating a member that configures MANAGED hosting is refused, naming that
/// member, and leaves no fleet behind.
#[tokio::test]
async fn an_anywhere_create_refuses_each_managed_only_member() {
    let gamelift = GameLift::new();
    gamelift
        .ok("CreateLocation", json!({"LocationName": CUSTOM_LOCATION}))
        .await;

    for row in rows() {
        let member = row.member;
        let mut request = json!({
            "Name": format!("anywhere-with-{member}"),
            "ComputeType": "ANYWHERE",
            "Locations": [{"Location": CUSTOM_LOCATION}],
        });
        request[member] = row.stated.clone();
        let (status, answered) = gamelift.call("CreateFleet", &request).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "InvalidRequestException"),
            "case {member:?}: an Anywhere create stating a managed-only member must be refused, \
             got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            row.expected_message,
            "case {member:?}: the refusal must name the member it may not carry, got {answered}"
        );
        assert!(
            stored_fleet_ids(&gamelift).await.is_empty(),
            "case {member:?}: the refused create must store no fleet, got {:?}",
            stored_fleet_ids(&gamelift).await
        );
    }
}

/// An Anywhere create that states only an Anywhere fleet's own properties is served, and the
/// fleet it stores is read back by `DescribeFleetAttributes`.
#[tokio::test]
async fn an_anywhere_create_without_a_managed_only_member_is_served() {
    let gamelift = GameLift::new();
    gamelift
        .ok("CreateLocation", json!({"LocationName": CUSTOM_LOCATION}))
        .await;

    let created = gamelift
        .ok(
            "CreateFleet",
            json!({
                "Name": "anywhere-own-properties",
                "Description": "player-owned compute",
                "ComputeType": "ANYWHERE",
                "Locations": [{"Location": CUSTOM_LOCATION}],
                "AnywhereConfiguration": {"Cost": "0.2"},
                "CertificateConfiguration": {"CertificateType": "GENERATED"},
                "MetricGroups": ["anywhere-metrics"],
                "PlayerGatewayMode": "DISABLED",
                "Tags": [{"Key": "owner", "Value": "liveops"}],
            }),
        )
        .await;
    let fleet_id = created["FleetAttributes"]["FleetId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateFleet must report a FleetId, got {created}"))
        .to_string();
    let described = gamelift
        .ok("DescribeFleetAttributes", json!({"FleetIds": [&fleet_id]}))
        .await;
    assert_eq!(
        described["FleetAttributes"][0], created["FleetAttributes"],
        "the created Anywhere fleet must read back as the create reported it, got {described}"
    );
    assert_eq!(
        stored_fleet_ids(&gamelift).await,
        vec![fleet_id],
        "the served create must store exactly the one fleet"
    );
}

/// Every member an Anywhere create may not carry still configures a MANAGED fleet: a create with
/// `ComputeType` `EC2` states them and is served, and the stored fleet reports them.
#[tokio::test]
async fn the_same_members_configure_a_managed_fleet() {
    let gamelift = GameLift::new();

    // The build-deployed managed fleet: every managed-only member of the rows above that a
    // build-deployed fleet can carry at once.
    let created = gamelift
        .ok(
            "CreateFleet",
            json!({
                "Name": "managed-with-every-member",
                "ComputeType": "EC2",
                "BuildId": "build-managed-only",
                "EC2InstanceType": "c5.large",
                "FleetType": "SPOT",
                "NewGameSessionProtectionPolicy": "FullProtection",
                "EC2InboundPermissions": [{
                    "FromPort": 7777,
                    "ToPort": 7780,
                    "IpRange": "0.0.0.0/0",
                    "Protocol": "UDP",
                }],
                "RuntimeConfiguration": {
                    "ServerProcesses": [{
                        "LaunchPath": "/local/game/server",
                        "ConcurrentExecutions": 2,
                    }],
                },
                "ResourceCreationLimitPolicy": {
                    "NewGameSessionsPerCreator": 4,
                    "PolicyPeriodInMinutes": 20,
                },
            }),
        )
        .await;
    let attributes = created["FleetAttributes"].clone();
    for (member, expected) in [
        ("FleetType", json!("SPOT")),
        ("NewGameSessionProtectionPolicy", json!("FullProtection")),
        (
            "ResourceCreationLimitPolicy",
            json!({"NewGameSessionsPerCreator": 4, "PolicyPeriodInMinutes": 20}),
        ),
    ] {
        assert_eq!(
            attributes[member], expected,
            "case {member:?}: a managed fleet must report the member the create stated, got \
             {attributes}"
        );
    }

    // The script-deployed managed fleet, which is where `ScriptId` belongs: a build-deployed
    // create cannot state it beside `BuildId`.
    let scripted = gamelift
        .ok(
            "CreateFleet",
            json!({
                "Name": "managed-from-a-script",
                "ComputeType": "EC2",
                "ScriptId": "script-managed-only",
                "EC2InstanceType": "c5.large",
            }),
        )
        .await;
    assert_eq!(
        scripted["FleetAttributes"]["ScriptId"],
        json!("script-managed-only"),
        "a managed fleet created from a script must report it, got {scripted}"
    );
}
