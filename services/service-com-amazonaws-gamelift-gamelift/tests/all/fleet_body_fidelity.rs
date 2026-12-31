// SPDX-License-Identifier: CC0-1.0

//! The members a fleet body carries, and the FORM each is reported in:
//!
//! * `FleetAttributes$TerminationTime` is reported for every fleet, at the Unix epoch
//!   until the fleet is terminated;
//! * `AnywhereConfiguration$Cost` reports the decimal NUMBER the request's digits spell,
//!   not the spelling they arrived in;
//! * `FleetAttributes$ServerLaunchPath` / `$ServerLaunchParameters` report the fleet's
//!   server launch settings whichever of the two spellings the request configured them
//!   with — the deprecated members, or the runtime configuration.
//!
//! The harness (`GameLift`, `anywhere_fleet`, `ec2_fleet`, `wait_for_due_transitions`) is
//! the one `hosting_loop` already drives the production dispatch path with.

use serde_json::{json, Value};

use super::hosting_loop::{anywhere_fleet, ec2_fleet, wait_for_due_transitions, GameLift};

/// The custom location every Anywhere fleet in this suite is deployed to, which
/// `CreateFleet` requires for that compute type.
const CUSTOM_LOCATION: &str = "custom-body-members";

/// The `FleetAttributes` `DescribeFleetAttributes` reports for one fleet.
pub(crate) async fn describe_fleet(gamelift: &GameLift, fleet_id: &str) -> Value {
    let described = gamelift
        .ok("DescribeFleetAttributes", json!({"FleetIds": [fleet_id]}))
        .await;
    described["FleetAttributes"][0].clone()
}

/// `FleetAttributes$TerminationTime` is "a time stamp indicating when this data object
/// was terminated", and the member is reported for EVERY fleet: a fleet that has not been
/// terminated stands at the Unix epoch, and `DeleteFleet` moves it to the instant the
/// fleet was terminated at.
///
/// The rows differ in compute type and so in whether the deletion has instances to shut
/// down — the Anywhere fleet leaves state as soon as the call returns, the managed fleet
/// passes through `DELETING` first, which is where its termination time can be read.
#[tokio::test]
async fn every_fleet_reports_a_termination_time() {
    struct Case {
        label: &'static str,
        request: Value,
        /// Whether the deletion still has instances to shut down, so the fleet is
        /// reported as `DELETING` — and read back — before it leaves state.
        passes_through_deleting: bool,
    }

    let cases = [
        Case {
            label: "Anywhere fleet",
            request: anywhere_fleet("termination-anywhere", &[CUSTOM_LOCATION]),
            passes_through_deleting: false,
        },
        Case {
            label: "managed EC2 fleet",
            request: ec2_fleet("termination-ec2"),
            passes_through_deleting: true,
        },
    ];

    for case in cases {
        let label = case.label;
        let gamelift = GameLift::new();
        let created = gamelift.ok("CreateFleet", case.request.clone()).await;
        let attributes = created["FleetAttributes"].clone();
        let fleet_id = attributes["FleetId"]
            .as_str()
            .expect("CreateFleet must report a FleetId")
            .to_string();
        assert_eq!(
            attributes["TerminationTime"].as_f64(),
            Some(0.0),
            "case {label:?}: a fleet that has not been terminated reports the epoch as its \
             TerminationTime, got {}",
            attributes["TerminationTime"]
        );

        // The describe path serves the same record.
        wait_for_due_transitions();
        let described = describe_fleet(&gamelift, &fleet_id).await;
        assert_eq!(
            described["TerminationTime"].as_f64(),
            Some(0.0),
            "case {label:?}: every read of a live fleet reports the epoch as its \
             TerminationTime, got {}",
            described["TerminationTime"]
        );

        gamelift
            .ok("DeleteFleet", json!({"FleetId": &fleet_id}))
            .await;
        if case.passes_through_deleting {
            let deleting = describe_fleet(&gamelift, &fleet_id).await;
            let terminated_at = deleting["TerminationTime"].as_f64().unwrap_or_default();
            assert!(
                terminated_at > 0.0,
                "case {label:?}: a terminated fleet reports the instant it was terminated \
                 at, got {deleting}"
            );
            assert!(
                terminated_at >= deleting["CreationTime"].as_f64().unwrap_or_default(),
                "case {label:?}: a fleet is terminated no earlier than it was created, got \
                 {deleting}"
            );
        }
    }
}

/// `AnywhereConfiguration$Cost` is "the cost to run your fleet per hour", a decimal
/// carried as a string (`NonNegativeLimitedLengthDouble`, len 1..11, pattern
/// `^\d{1,5}(?:\.\d{1,5})?$` — `smithy_query shape=AnywhereConfiguration`) that the
/// service "uses to balance usage in queues": what it keeps is the VALUE, so two
/// spellings of one cost read back as the one canonical rendering, and every projection
/// of the fleet reports that one.
///
/// The rows span the spellings the modelled pattern allows: zeros that change no digit's
/// place (trailing, leading, both), a value already canonical, a whole number, the
/// smallest and the largest value the pattern's digit counts admit, and zero itself.
#[tokio::test]
async fn an_anywhere_fleet_reports_the_cost_value_not_its_spelling() {
    // (supplied, reported)
    let cases = [
        ("0.1", "0.1"),
        ("0.10", "0.1"),
        ("0.100", "0.1"),
        ("1", "1"),
        ("1.0", "1"),
        ("01.50", "1.5"),
        ("0", "0"),
        ("0.00000", "0"),
        ("00000.00001", "0.00001"),
        ("99999.99999", "99999.99999"),
    ];

    let gamelift = GameLift::new();
    for (index, (supplied, reported)) in cases.iter().enumerate() {
        let label = format!("Cost {supplied:?}");
        let mut request = anywhere_fleet(&format!("cost-fleet-{index}"), &[CUSTOM_LOCATION]);
        request["AnywhereConfiguration"] = json!({"Cost": supplied});
        let created = gamelift.ok("CreateFleet", request).await;
        let attributes = created["FleetAttributes"].clone();
        let fleet_id = attributes["FleetId"]
            .as_str()
            .expect("CreateFleet must report a FleetId")
            .to_string();
        assert_eq!(
            attributes["AnywhereConfiguration"],
            json!({"Cost": reported}),
            "case {label:?}: CreateFleet must report the cost as {reported:?}, got {}",
            attributes["AnywhereConfiguration"]
        );

        let described = describe_fleet(&gamelift, &fleet_id).await;
        assert_eq!(
            described["AnywhereConfiguration"],
            json!({"Cost": reported}),
            "case {label:?}: DescribeFleetAttributes must report the cost as {reported:?}, got {}",
            described["AnywhereConfiguration"]
        );

        // `UpdateFleetAttributes` writes the same setting, and records it the same way.
        gamelift
            .ok(
                "UpdateFleetAttributes",
                json!({
                    "FleetId": &fleet_id,
                    "AnywhereConfiguration": {"Cost": supplied},
                }),
            )
            .await;
        let updated = describe_fleet(&gamelift, &fleet_id).await;
        assert_eq!(
            updated["AnywhereConfiguration"],
            json!({"Cost": reported}),
            "case {label:?}: an updated cost must read back as {reported:?}, got {}",
            updated["AnywhereConfiguration"]
        );
    }
}

/// A fleet's server launch path and parameters are ONE setting with two spellings —
/// `CreateFleetInput$ServerLaunchPath` says "Specify a server launch path using the
/// `RuntimeConfiguration` parameter. Requests that use this parameter instead continue to
/// be valid" — so `FleetAttributes` reports them whichever spelling configured the fleet,
/// and the deprecated members win where a request carried both.
///
/// The rows differ along which spelling the request used, how many server processes the
/// runtime configuration defines, and whether a process carries parameters at all.
#[tokio::test]
async fn a_fleet_reports_the_launch_settings_either_spelling_configured() {
    struct Case {
        label: &'static str,
        /// What the row adds to the create request.
        configuration: Value,
        path: Value,
        parameters: Value,
    }

    let cases = [
        Case {
            label: "the deprecated members alone",
            configuration: json!({
                "ServerLaunchPath": "/local/game/server",
                "ServerLaunchParameters": "-port 7777",
            }),
            path: json!("/local/game/server"),
            parameters: json!("-port 7777"),
        },
        Case {
            label: "the runtime configuration alone",
            configuration: json!({
                "RuntimeConfiguration": {
                    "ServerProcesses": [
                        {
                            "LaunchPath": "/local/game/runtime-server",
                            "Parameters": "-port 8888",
                            "ConcurrentExecutions": 1,
                        }
                    ]
                }
            }),
            path: json!("/local/game/runtime-server"),
            parameters: json!("-port 8888"),
        },
        Case {
            label: "a runtime configuration whose first process carries no parameters",
            configuration: json!({
                "RuntimeConfiguration": {
                    "ServerProcesses": [
                        {"LaunchPath": "/local/game/bare", "ConcurrentExecutions": 2}
                    ]
                }
            }),
            path: json!("/local/game/bare"),
            parameters: Value::Null,
        },
        Case {
            label: "several server processes: the first defines the setting",
            configuration: json!({
                "RuntimeConfiguration": {
                    "ServerProcesses": [
                        {
                            "LaunchPath": "/local/game/first",
                            "Parameters": "-port 1026",
                            "ConcurrentExecutions": 1,
                        },
                        {
                            "LaunchPath": "/local/game/second",
                            "Parameters": "-port 1027",
                            "ConcurrentExecutions": 1,
                        },
                    ]
                }
            }),
            path: json!("/local/game/first"),
            parameters: json!("-port 1026"),
        },
        Case {
            label: "both spellings: the deprecated members name the setting directly",
            configuration: json!({
                "ServerLaunchPath": "/local/game/named",
                "ServerLaunchParameters": "-port 2048",
                "RuntimeConfiguration": {
                    "ServerProcesses": [
                        {
                            "LaunchPath": "/local/game/ignored",
                            "Parameters": "-port 4096",
                            "ConcurrentExecutions": 1,
                        }
                    ]
                }
            }),
            path: json!("/local/game/named"),
            parameters: json!("-port 2048"),
        },
        Case {
            label: "neither spelling: the fleet has no launch settings to report",
            configuration: json!({}),
            path: Value::Null,
            parameters: Value::Null,
        },
    ];

    let gamelift = GameLift::new();
    for (index, case) in cases.iter().enumerate() {
        let label = case.label;
        // A runtime configuration states the processes a MANAGED fleet's instances run, so
        // every row here creates a managed fleet.
        let mut request = ec2_fleet(&format!("launch-fleet-{index}"));
        for (member, value) in case
            .configuration
            .as_object()
            .expect("each row configures the fleet with an object")
        {
            request[member] = value.clone();
        }
        let created = gamelift.ok("CreateFleet", request).await;
        let attributes = created["FleetAttributes"].clone();
        let fleet_id = attributes["FleetId"]
            .as_str()
            .expect("CreateFleet must report a FleetId")
            .to_string();

        for (body, source) in [
            (attributes.clone(), "CreateFleet"),
            (
                describe_fleet(&gamelift, &fleet_id).await,
                "DescribeFleetAttributes",
            ),
        ] {
            assert_eq!(
                body["ServerLaunchPath"], case.path,
                "case {label:?}: {source} must report ServerLaunchPath {}, got {}",
                case.path, body["ServerLaunchPath"]
            );
            assert_eq!(
                body["ServerLaunchParameters"], case.parameters,
                "case {label:?}: {source} must report ServerLaunchParameters {}, got {}",
                case.parameters, body["ServerLaunchParameters"]
            );
        }
    }
}
