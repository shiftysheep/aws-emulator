// SPDX-License-Identifier: CC0-1.0

//! What a client that CHANGES a domain's configuration and then reads it back observes,
//! driven over the real wire path: a `restJson1` request through the multi-service router
//! into the mounted service, so what is asserted is what that client sees.
//!
//! ONE rule, over every configuration change of a domain whose cluster is up:
//!
//! > the window a domain rests `Processing` in is the work the service has OUTSTANDING for
//! > the change that started it. A change it has to PROVISION for — one that gives the domain
//! > nodes it did not have, or the storage, network or endpoint they are reached on, which is
//! > the change `DryRunResults$DeploymentType` reports as needing a blue/green deployment —
//! > rests in `Modifying` for that window and is reported applying its properties while it is
//! > open. A change it provisions NOTHING for — a setting of the cluster already running: the
//! > log types the domain publishes, the policy that admits its callers, the hour its
//! > snapshot is taken at, an advanced option — has no window at all: the call that accepts
//! > it answers with the change accepted, and every read taken afterwards reports
//! > `DomainStatus$Processing` false with the setting IN FORCE, which is what that member
//! > states ("False if the configuration is active").
//!
//! The rows span what the rule generalises over: which option container the change names and
//! what kind of value it carries (a `LogType`-keyed map, a policy string, a structure, a
//! free-form map, the cluster's own shape, its storage, its endpoint configuration), and
//! which side of the rule that container falls on — so the table holds both halves rather
//! than one of them. Each row acts on a domain of its own, created and settled first,
//! because a change of a domain that still has work in flight is refused.
//!
//! Nothing here sleeps for a window: the settle a provisioning row waits for is the CONDITION
//! polled until it holds ([`super::domain_lifecycle::poll_until`]), so no assertion depends on
//! how fast the host runs.
//!
//! The harness, the baseline create body, the log-group setup and the poll helpers come from
//! [`super::domain_lifecycle`]; this suite adds no second copy of any of them.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::service::domain_configuration::CONFIG_CHANGE_PENDING;
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CONFIG_CHANGE_APPLYING_CHANGES, CONFIG_CHANGE_COMPLETED, OPTION_STATE_ACTIVE,
    OPTION_STATE_PROCESSING, PROCESSING_STATUS_ACTIVE, PROCESSING_STATUS_MODIFYING,
};

use super::domain_lifecycle::{
    create_baseline, log_group_arn, poll_until, settled_domain, string_member, Emulator,
};

/// The log group the log-publishing row names: created and granted delivery before any
/// option enables it, because an enabled option naming a group this service may not write to
/// is refused.
const LOG_GROUP: &str = "/aws/opensearch/domains/change-window";

/// `LogType`'s `INDEX_SLOW_LOGS`, the log type the log-publishing row turns on
/// (`smithy_query(query="shape",shape="com.amazonaws.opensearch#LogType")`).
const LOG_TYPE: &str = "INDEX_SLOW_LOGS";

/// One change a client makes: what a failure reports it by, the domain it acts on, the
/// `DomainConfig` container it names, the `UpdateDomainConfig` body it sends, the member of
/// that container the change moves (`None` where the container IS the value) and the value it
/// has to be in force at afterwards — and whether the service has anything to PROVISION for
/// it, which is the side of the rule the row is on.
struct Row {
    case: &'static str,
    domain: &'static str,
    option: &'static str,
    update: Value,
    member: Option<&'static str>,
    in_force: Value,
    provisions: bool,
}

/// The rows: the option container the change names and whether applying it provisions
/// anything, which is what the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "turning a log type's publishing on",
            domain: "window-log-publishing",
            option: "LogPublishingOptions",
            update: json!({
                "LogPublishingOptions": {
                    LOG_TYPE: {
                        "Enabled": true,
                        "CloudWatchLogsLogGroupArn": log_group_arn(LOG_GROUP),
                    },
                },
            }),
            member: Some(LOG_TYPE),
            in_force: json!({
                "Enabled": true,
                "CloudWatchLogsLogGroupArn": log_group_arn(LOG_GROUP),
            }),
            provisions: false,
        },
        Row {
            case: "replacing the policy that admits callers",
            domain: "window-access-policies",
            option: "AccessPolicies",
            update: json!({ "AccessPolicies": "{\"Version\":\"2012-10-17\"}" }),
            member: None,
            in_force: json!("{\"Version\":\"2012-10-17\"}"),
            provisions: false,
        },
        Row {
            case: "moving the automated snapshot hour",
            domain: "window-snapshot-hour",
            option: "SnapshotOptions",
            update: json!({ "SnapshotOptions": { "AutomatedSnapshotStartHour": 5 } }),
            member: Some("AutomatedSnapshotStartHour"),
            in_force: json!(5),
            provisions: false,
        },
        Row {
            case: "setting an advanced option",
            domain: "window-advanced-option",
            option: "AdvancedOptions",
            update: json!({
                "AdvancedOptions": { "rest.action.multi.allow_explicit_index": "false" },
            }),
            member: Some("rest.action.multi.allow_explicit_index"),
            in_force: json!("false"),
            provisions: false,
        },
        Row {
            case: "scaling the data nodes out",
            domain: "window-cluster-scale-out",
            option: "ClusterConfig",
            update: json!({
                "ClusterConfig": {
                    "InstanceType": "t3.small.search",
                    "InstanceCount": 2,
                    "DedicatedMasterEnabled": false,
                    "ZoneAwarenessEnabled": false,
                },
            }),
            member: Some("InstanceCount"),
            in_force: json!(2),
            provisions: true,
        },
        Row {
            case: "growing the volume the data is held on",
            domain: "window-volume-growth",
            option: "EBSOptions",
            update: json!({
                "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 20 },
            }),
            member: Some("VolumeSize"),
            in_force: json!(20),
            provisions: true,
        },
        Row {
            case: "requiring HTTPS at the domain's endpoint",
            domain: "window-endpoint-options",
            option: "DomainEndpointOptions",
            update: json!({ "DomainEndpointOptions": { "EnforceHTTPS": true } }),
            member: Some("EnforceHTTPS"),
            in_force: json!(true),
            provisions: true,
        },
    ]
}

/// The container `option` as `DescribeDomainConfig` reports it stored, with the option's own
/// `OptionStatus` state beside it.
async fn stored(emulator: &Emulator, row: &Row) -> (Value, String) {
    let answer = emulator.describe_config(row.domain).await;
    assert_eq!(
        answer.status, 200,
        "case {}: expected 200 from DescribeDomainConfig, got {} with {:?}",
        row.case, answer.status, answer.body
    );
    let container = answer.body["DomainConfig"][row.option].clone();
    let state = string_member(&container["Status"], "State", row.case);
    (container["Options"].clone(), state)
}

/// The value `row` moves, as the container `reported` carries it.
fn moved_value(reported: &Value, row: &Row) -> Value {
    match row.member {
        Some(member) => reported[member].clone(),
        None => reported.clone(),
    }
}

/// What a read of the domain reports about the work on it: the processing flag, the
/// processing status, the status of the change in flight and the value `row` moved.
async fn reported(emulator: &Emulator, row: &Row) -> (Option<bool>, String, String, Value) {
    let answer = emulator.describe(row.domain).await;
    assert_eq!(
        answer.status, 200,
        "case {}: expected 200 from DescribeDomain, got {} with {:?}",
        row.case, answer.status, answer.body
    );
    let status = &answer.body["DomainStatus"];
    (
        status["Processing"].as_bool(),
        string_member(status, "DomainProcessingStatus", row.case),
        string_member(&status["ChangeProgressDetails"], "ConfigChangeStatus", row.case),
        moved_value(&status[row.option], row),
    )
}

/// RULE: a change the service provisions nothing for is in force for the read a client takes
/// straight after the call that accepted it, while one it has nodes to provision for rests in
/// `Modifying` until the window that provisioning is owed has passed — and either way the
/// value the change carried is what the domain reports once it is in force.
#[tokio::test]
async fn a_change_rests_only_while_the_service_has_something_to_provision_for_it() {
    let emulator = Emulator::with_log_groups();
    emulator.created_log_group(LOG_GROUP).await;

    let table = rows();
    // Every domain is minted first, so the one settle below covers them all: a change of a
    // domain that still has work in flight is refused.
    for row in &table {
        create_baseline(&emulator, row.domain).await;
    }
    for row in &table {
        settled_domain(&emulator, row.domain).await;
    }

    for row in &table {
        let case = row.case;
        let accepted = emulator.update_config(row.domain, row.update.clone()).await;
        assert_eq!(
            accepted.status, 200,
            "case {case}: expected 200 from UpdateDomainConfig, got {} with {:?}",
            accepted.status, accepted.body
        );
        // The call that ACCEPTS a change answers with it accepted and not yet taken up,
        // whichever side of the rule the change is on — which is where a client that acts on
        // nothing else observes that its change was recorded at all.
        assert_eq!(
            accepted.body["DomainConfig"]["ChangeProgressDetails"]["ConfigChangeStatus"].as_str(),
            Some(CONFIG_CHANGE_PENDING),
            "case {case}: expected the accepting call to answer the change it recorded, got {:?}",
            accepted.body["DomainConfig"]["ChangeProgressDetails"]
        );

        // The read a client takes straight after it.
        let (processing, processing_status, change_status, value) = reported(&emulator, row).await;
        let (_, option_state) = stored(&emulator, row).await;
        if row.provisions {
            assert_eq!(
                (
                    processing,
                    processing_status.as_str(),
                    change_status.as_str(),
                    option_state.as_str(),
                ),
                (
                    Some(true),
                    PROCESSING_STATUS_MODIFYING,
                    CONFIG_CHANGE_APPLYING_CHANGES,
                    OPTION_STATE_PROCESSING,
                ),
                "case {case}: a change the service has nodes to provision for is reported in \
                 flight on the call after it, got processing={processing:?} \
                 status={processing_status:?} change={change_status:?} option={option_state:?}"
            );
            // ... and the clock, not the reader, closes that window: the CONDITION is looked
            // for again until it holds.
            poll_until(case, || async {
                emulator.describe(row.domain).await.body["DomainStatus"]["Processing"].as_bool()
                    == Some(false)
            })
            .await;
        } else {
            assert_eq!(
                (
                    processing,
                    processing_status.as_str(),
                    change_status.as_str(),
                    option_state.as_str(),
                ),
                (
                    Some(false),
                    PROCESSING_STATUS_ACTIVE,
                    CONFIG_CHANGE_COMPLETED,
                    OPTION_STATE_ACTIVE,
                ),
                "case {case}: a change the service provisions nothing for is in force on the \
                 call after it, got processing={processing:?} status={processing_status:?} \
                 change={change_status:?} option={option_state:?}"
            );
            assert_eq!(
                value, row.in_force,
                "case {case}: expected the setting in force on that same read, got {value:?}"
            );
        }

        // Either way the value the change carried is what both readers of the domain report
        // once it is in force, and a read does not move it.
        let (settled_processing, _, settled_change, settled_value) =
            reported(&emulator, row).await;
        let (stored_container, settled_state) = stored(&emulator, row).await;
        assert_eq!(
            (
                settled_processing,
                settled_change.as_str(),
                settled_state.as_str(),
            ),
            (Some(false), CONFIG_CHANGE_COMPLETED, OPTION_STATE_ACTIVE),
            "case {case}: expected the domain idle with the change landed, got \
             processing={settled_processing:?} change={settled_change:?} \
             option={settled_state:?}"
        );
        assert_eq!(
            (
                settled_value,
                moved_value(&stored_container, row),
            ),
            (row.in_force.clone(), row.in_force.clone()),
            "case {case}: expected both readers to report the value the change carried"
        );
    }
}
