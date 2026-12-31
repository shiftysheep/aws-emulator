// SPDX-License-Identifier: CC0-1.0

//! What a READ of this service SERVES: the members its answer carries, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded request:
//!
//! * a read answers the members of its output shape whatever the store holds — a member it
//!   has no value for is SERVED with no value rather than dropped, so a read with nothing to
//!   report is never an empty body, and a read addressed to one resource names that resource
//!   back;
//! * the downlink-queue read reports the token of the page it served, EMPTY when no further
//!   page follows, and reports none at all when it served no entry — its own recorded wire,
//!   where the device listing instead leaves the paginated output token out on a terminal
//!   page (`tests/all/wireless_device_listing_page_token.rs`);
//! * an entry of a served downlink queue carries the priority the message waits at;
//! * a wireless device that belongs to a multicast group reports that membership — the
//!   group address a setup session would assign it and the status of the membership — and a
//!   device in no group reports neither.
//!
//! The wire harness and the seeds are the ones the sibling suites already have:
//! `tests/all/*.rs` are modules of ONE test target, so `router`, `call` and the resource
//! seeds are shared from there rather than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// What the service itself says a queued downlink waits at and what a fresh multicast
/// membership reports, so the suite asserts the values the implementation declares rather
/// than numbers copied by hand.
use service_com_amazonaws_iotwireless_iotwireless::state::{
    DOWNLINK_MESSAGE_PRIORITY, MULTICAST_DEVICE_STATUS_INITIAL, MULTICAST_GROUP_ADDRESS_UNASSIGNED,
};

// The ONE wire harness this crate's suites share, and the seeds the membership suite owns.
use super::destination_and_wireless_device_lifecycle::{call, router};
use super::multicast_group_device_association::{associate, seed_destination, seed_device, seed_group};

/// `LogLevel`'s modelled values — the model-generated constant, so the suite and the service
/// cannot drift apart.
const LOG_LEVELS: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::LOG_LEVEL_VALUES;

/// `SendDataToWirelessDevice` over the wire, for a frame of `payload`.
async fn send(router: &MultiServiceRouter, device_id: &str, payload: &str) -> String {
    let (status, answered) = call(
        router,
        Method::POST,
        &format!("/wireless-devices/{device_id}/data"),
        Some(json!({
            "TransmitMode": 1,
            "PayloadData": payload,
            "WirelessMetadata": { "LoRaWAN": { "FPort": 1 } },
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::ACCEPTED,
        "queueing a downlink: expected 202, got {status} {answered}"
    );
    answered["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("a send answers a MessageId, got {answered}"))
        .to_string()
}

/// `ListQueuedMessages` over the wire, with whatever query string the case needs.
async fn list_queue(
    router: &MultiServiceRouter,
    device_id: &str,
    query: &str,
) -> (StatusCode, Value) {
    call(
        router,
        Method::GET,
        &format!("/wireless-devices/{device_id}/data{query}"),
        None,
    )
    .await
}

/// `DeleteQueuedMessages` over the wire, for one `MessageId` or the whole queue (`"*"`).
async fn delete_queued(router: &MultiServiceRouter, device_id: &str, message_id: &str) {
    let (status, answered) = call(
        router,
        Method::DELETE,
        &format!("/wireless-devices/{device_id}/data?messageId={message_id}"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "deleting {message_id}: expected 204, got {status} {answered}"
    );
}

/// Seed a destination and a LoRaWAN device registered against it, and return the device's
/// `Id`.
async fn seed_lorawan_device(router: &MultiServiceRouter, destination: &str, dev_eui: &str) -> String {
    seed_destination(router, destination).await;
    seed_device(
        router,
        json!({
            "Type": "LoRaWAN",
            "DestinationName": destination,
            "LoRaWAN": { "DevEui": dev_eui },
        }),
    )
    .await
}

/// Seed one wireless gateway and return its `Id`.
async fn seed_gateway(router: &MultiServiceRouter, gateway_eui: &str) -> String {
    let (status, created) = call(
        router,
        Method::POST,
        "/wireless-gateways",
        Some(json!({ "LoRaWAN": { "GatewayEui": gateway_eui, "RfRegion": "US915" } })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding a gateway: expected 201, got {status} {created}"
    );
    created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding a gateway: no Id in {created}"))
        .to_string()
}

/// The entries one page served, and the token it reported — `None` when the answer carried
/// no token member at all, which is a different answer from an empty one.
fn served_page(case: &str, body: &Value, member: &str) -> (Vec<Value>, Option<String>) {
    let object = body
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a JSON object, got {body}"));
    let entries = match object.get(member) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(entries)) => entries.clone(),
        Some(other) => panic!("case {case:?}: expected a list or no value, got {other}"),
    };
    let token = match object.get("NextToken") {
        None | Some(Value::Null) => None,
        Some(Value::String(token)) => Some(token.clone()),
        Some(other) => panic!("case {case:?}: expected a token or no value, got {other}"),
    };
    (entries, token)
}

/// RULE: a served downlink queue reports every entry's priority and the token of the page it
/// served — empty on the last page. The rows differ along how many messages wait and the page
/// size the queue is read at.
#[tokio::test]
async fn a_served_queue_reports_each_entrys_priority_and_the_pages_token() {
    // (case, how many messages are queued, the page size the read asks for)
    let rows: &[(&str, usize, i64)] = &[
        ("one message, whole queue", 1, 0),
        ("three messages, whole queue", 3, 0),
        ("three messages, one per page", 3, 1),
        ("three messages, two per page", 3, 2),
        ("three messages, a page wider than the queue", 3, 10),
    ];

    for (case, queued, max_results) in rows {
        let router = router();
        let device = seed_lorawan_device(&router, "QueuePriorityDest", "1000000000000001").await;
        for index in 0..*queued {
            send(&router, &device, "QUFB").await;
            let _ = index;
        }

        let mut served = 0usize;
        let mut pages = 0usize;
        let mut token: Option<String> = None;
        loop {
            let mut query = format!("?maxResults={max_results}");
            if let Some(token) = &token {
                query.push_str(&format!("&nextToken={token}"));
            }
            let (status, body) = list_queue(&router, &device, &query).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "case {case:?}: expected 200, got {status} {body}"
            );
            let (entries, next) = served_page(case, &body, "DownlinkQueueMessagesList");
            assert!(
                !entries.is_empty(),
                "case {case:?}: a page of a non-empty queue must carry entries, got {body}"
            );
            for entry in &entries {
                assert_eq!(
                    entry["Priority"].as_i64(),
                    Some(i64::from(DOWNLINK_MESSAGE_PRIORITY)),
                    "case {case:?}: expected the queued priority on every entry, got {entry}"
                );
                assert!(
                    entry["MessageId"].as_str().is_some(),
                    "case {case:?}: expected a MessageId beside the priority, got {entry}"
                );
            }
            served += entries.len();
            pages += 1;
            let next = served_queue_token(case, &body, next);
            if next.is_empty() {
                break;
            }
            token = Some(next);
            assert!(
                pages < 16,
                "case {case:?}: pagination did not terminate after {pages} pages"
            );
        }
        assert_eq!(
            served, *queued,
            "case {case:?}: expected every queued message served exactly once, got {served}"
        );
    }
}

/// RULE: a device with nothing waiting for it is answered the members of the queue read's
/// output shape with no value at all — never an empty body. The rows differ along HOW the
/// queue came to be empty.
#[tokio::test]
async fn a_device_with_nothing_queued_is_served_its_members_with_no_value() {
    // (case, how many messages to queue first, whether the whole queue is cleared at once)
    let rows: &[(&str, usize, bool)] = &[
        ("nothing was ever sent", 0, false),
        ("the one queued message was deleted by id", 1, false),
        ("every queued message was deleted by id", 3, false),
        ("the whole queue was cleared at once", 3, true),
    ];

    for (case, queued, clear_all) in rows {
        let router = router();
        let device = seed_lorawan_device(&router, "EmptyQueueDest", "2000000000000002").await;
        let mut message_ids = Vec::new();
        for _ in 0..*queued {
            message_ids.push(send(&router, &device, "QUFB").await);
        }
        if *clear_all {
            delete_queued(&router, &device, "*").await;
        } else {
            for message_id in &message_ids {
                delete_queued(&router, &device, message_id).await;
            }
        }

        let (status, body) = list_queue(&router, &device, "").await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200, got {status} {body}"
        );
        let object = body
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: expected a JSON object, got {body}"));
        for member in ["DownlinkQueueMessagesList", "NextToken"] {
            assert_eq!(
                object.get(member),
                Some(&Value::Null),
                "case {case:?}: expected {member} served with no value, got {body}"
            );
        }
    }
}

/// RULE: the log-level read serves its `LogLevel` member whatever the store holds — with no
/// value while no override is in force, and the stored level once one is. The rows differ
/// along the kind of resource addressed and the level put on it.
#[tokio::test]
async fn a_log_level_read_serves_its_member_with_no_override_in_force() {
    let router = router();
    let device = seed_lorawan_device(&router, "LogLevelMemberDest", "3000000000000003").await;
    let gateway = seed_gateway(&router, "4000000000000004").await;

    // (case, the resource kind, the resource's identifier)
    let resources: &[(&str, &str, &str)] = &[
        ("a wireless device", "WirelessDevice", device.as_str()),
        ("a wireless gateway", "WirelessGateway", gateway.as_str()),
    ];

    for (case, resource_type, identifier) in resources {
        let uri = format!("/log-levels/{identifier}?resourceType={resource_type}");

        let (status, body) = call(&router, Method::GET, &uri, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 with no override, got {status} {body}"
        );
        assert_eq!(
            body.as_object().and_then(|object| object.get("LogLevel")),
            Some(&Value::Null),
            "case {case:?}: expected LogLevel served with no value, got {body}"
        );

        // Every modelled level, put and read back, then removed again: the member is served
        // on each of those three answers.
        for log_level in LOG_LEVELS {
            let (status, body) = call(
                &router,
                Method::PUT,
                &uri,
                Some(json!({ "LogLevel": log_level })),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::OK,
                "case {case:?} {log_level}: expected 200 from the put, got {status} {body}"
            );

            let (status, body) = call(&router, Method::GET, &uri, None).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "case {case:?} {log_level}: expected 200 from the read, got {status} {body}"
            );
            assert_eq!(
                body["LogLevel"].as_str(),
                Some(*log_level),
                "case {case:?}: expected the stored level {log_level:?} read back, got {body}"
            );

            let (status, body) = call(&router, Method::DELETE, &uri, None).await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?} {log_level}: expected 204 from the reset, got {status} {body}"
            );

            let (status, body) = call(&router, Method::GET, &uri, None).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "case {case:?} {log_level}: expected 200 after the reset, got {status} {body}"
            );
            assert_eq!(
                body.as_object().and_then(|object| object.get("LogLevel")),
                Some(&Value::Null),
                "case {case:?} {log_level}: expected LogLevel served with no value after the \
                 reset, got {body}"
            );
        }
    }
}

/// The token member the downlink-queue read serves on every page it answers, whose empty
/// value is that read's own way of saying nothing follows.
fn served_queue_token(case: &str, body: &Value, token: Option<String>) -> String {
    assert!(
        body.as_object()
            .is_some_and(|object| object.contains_key("NextToken")),
        "case {case:?}: expected the token member served, got {body}"
    );
    token.unwrap_or_else(|| panic!("case {case:?}: a served page must report a token, got {body}"))
}

/// RULE: a device that belongs to a multicast group reports that membership in the device
/// listing — the group address a setup session would assign it and the status of the
/// membership — and a device in no group reports neither. The rows differ along which group
/// a device belongs to, whether the listing is filtered by a group, and the page size.
#[tokio::test]
async fn a_member_device_reports_its_multicast_membership_in_the_listing() {
    let router = router();
    seed_destination(&router, "MulticastMemberDest").await;
    let group = seed_group(
        &router,
        json!({ "LoRaWAN": { "RfRegion": "US915", "DlClass": "ClassB" } }),
    )
    .await;
    let other_group = seed_group(
        &router,
        json!({ "LoRaWAN": { "RfRegion": "EU868", "DlClass": "ClassC" } }),
    )
    .await;

    let mut members = Vec::new();
    for dev_eui in ["5000000000000001", "5000000000000002"] {
        let device = seed_device(
            &router,
            json!({
                "Type": "LoRaWAN",
                "DestinationName": "MulticastMemberDest",
                "LoRaWAN": { "DevEui": dev_eui },
            }),
        )
        .await;
        let (status, answered) = associate(&router, &group, &device).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "joining {device} to {group}: expected 204, got {status} {answered}"
        );
        members.push(device);
    }
    let elsewhere = seed_device(
        &router,
        json!({
            "Type": "LoRaWAN",
            "DestinationName": "MulticastMemberDest",
            "LoRaWAN": { "DevEui": "5000000000000003" },
        }),
    )
    .await;
    let (status, answered) = associate(&router, &other_group, &elsewhere).await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "joining {elsewhere} to {other_group}: expected 204, got {status} {answered}"
    );
    let unjoined = seed_device(
        &router,
        json!({
            "Type": "Sidewalk",
            "DestinationName": "MulticastMemberDest",
        }),
    )
    .await;

    // (case, the listing's filters, the devices it must serve)
    let rows: Vec<(String, String, Vec<String>)> = vec![
        (
            "filtered by the group, whole list".to_string(),
            format!("?multicastGroupId={group}&maxResults=0"),
            members.clone(),
        ),
        (
            "filtered by the group, one per page".to_string(),
            format!("?multicastGroupId={group}&maxResults=1"),
            members.clone(),
        ),
        (
            "filtered by the other group".to_string(),
            format!("?multicastGroupId={other_group}&maxResults=0"),
            vec![elsewhere.clone()],
        ),
        (
            "unfiltered, every device".to_string(),
            "?maxResults=2".to_string(),
            {
                let mut all = members.clone();
                all.push(elsewhere.clone());
                all.push(unjoined.clone());
                all
            },
        ),
    ];

    for (case, filters, expected) in rows {
        let mut entries: Vec<Value> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let mut uri = format!("/wireless-devices{filters}");
            if let Some(token) = &token {
                uri.push_str(&format!("&nextToken={token}"));
            }
            let (status, body) = call(&router, Method::GET, &uri, None).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "case {case:?}: expected 200, got {status} {body}"
            );
            let (page, next) = served_page(&case, &body, "WirelessDeviceList");
            entries.extend(page);
            pages += 1;
            // The device listing serves the paginated output token only while a further page
            // exists, so the traversal ends on the page that carries no token member
            // (`tests/all/wireless_device_listing_page_token.rs` pins that rule on its own).
            let Some(next) = next.filter(|next| !next.is_empty()) else {
                break;
            };
            token = Some(next);
            assert!(
                pages < 16,
                "case {case:?}: pagination did not terminate after {pages} pages"
            );
        }

        let mut served: Vec<String> = entries
            .iter()
            .map(|entry| {
                entry["Id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: every entry carries an Id, got {entry}"))
                    .to_string()
            })
            .collect();
        served.sort();
        let mut wanted = expected.clone();
        wanted.sort();
        assert_eq!(
            served, wanted,
            "case {case:?}: expected exactly {wanted:?} served, got {served:?}"
        );

        for entry in &entries {
            let id = entry["Id"].as_str().unwrap_or_default();
            let joined = id != unjoined;
            if joined {
                assert_eq!(
                    entry["McGroupId"].as_i64(),
                    Some(i64::from(MULTICAST_GROUP_ADDRESS_UNASSIGNED)),
                    "case {case:?} device {id}: expected the unassigned group address, got {entry}"
                );
                assert_eq!(
                    entry["MulticastDeviceStatus"].as_str(),
                    Some(MULTICAST_DEVICE_STATUS_INITIAL),
                    "case {case:?} device {id}: expected the membership's initial status, \
                     got {entry}"
                );
            } else {
                for member in ["McGroupId", "MulticastDeviceStatus"] {
                    assert!(
                        entry.get(member).is_none_or(Value::is_null),
                        "case {case:?} device {id}: a device in no group reports no {member}, \
                         got {entry}"
                    );
                }
            }
        }
    }
}

/// RULE: a read addressed to one resource names that resource back even when it has nothing
/// else to report — the gateway-task read answers the gateway the request addressed whether
/// or not a task is outstanding. The rows differ along whether the gateway holds a task.
#[tokio::test]
async fn a_task_read_names_the_gateway_the_request_addressed() {
    let router = router();
    let idle = seed_gateway(&router, "6000000000000001").await;
    let busy = seed_gateway(&router, "6000000000000002").await;

    let (status, created) = call(
        &router,
        Method::POST,
        "/wireless-gateway-task-definitions",
        Some(json!({
            "AutoCreateTasks": true,
            "Update": {
                "UpdateDataSource": "s3://gateway-firmware/update.bin",
                "UpdateDataRole": "arn:aws:iam::000000000000:role/iotwireless-gateway-update",
                "LoRaWAN": { "UpdateSignature": "c2lnbmF0dXJl", "SigKeyCrc": 7 },
            },
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding a task definition: expected 201, got {status} {created}"
    );
    let definition = created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding a task definition: no Id in {created}"))
        .to_string();
    let (status, answered) = call(
        &router,
        Method::POST,
        &format!("/wireless-gateways/{busy}/tasks"),
        Some(json!({ "WirelessGatewayTaskDefinitionId": definition })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "starting a task: expected 201, got {status} {answered}"
    );

    // (case, the gateway addressed, whether it holds a task)
    let rows: &[(&str, &str, bool)] = &[
        ("a gateway with no task outstanding", idle.as_str(), false),
        ("a gateway running a task", busy.as_str(), true),
    ];

    for (case, gateway, holds_task) in rows {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/wireless-gateways/{gateway}/tasks"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200, got {status} {body}"
        );
        assert_eq!(
            body["WirelessGatewayId"].as_str(),
            Some(*gateway),
            "case {case:?}: expected the addressed gateway named back, got {body}"
        );
        let definition_reported = body["WirelessGatewayTaskDefinitionId"].as_str().is_some();
        assert_eq!(
            definition_reported, *holds_task,
            "case {case:?}: expected a task definition reported={holds_task}, got {body}"
        );
    }
}
