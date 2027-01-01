// SPDX-License-Identifier: CC0-1.0

//! `ListEventConfigurations`, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with
//! a signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * a resource of the requested type is listed exactly when at least one of its event
//!   topics is `Enabled`, so one left unconfigured and one whose statuses are all
//!   `Disabled` are both absent — asserted over every topic each kind of resource
//!   publishes and both modelled `EventNotificationTopicStatus` values;
//! * a listed entry addresses the resource by the identifier kind of that resource KIND and
//!   reports the same configuration `GetResourceEventConfiguration` reports for it;
//! * a resource type whose records this account holds none of lists nothing;
//! * the page enumerates every listed resource exactly once, in one stable order, across
//!   any page size, and a `NextToken` this service did not mint is refused;
//! * a resource a delete removed is gone from the listing, and the rest of the listing is
//!   untouched;
//! * listing changes nothing a later caller sees.

use std::collections::BTreeSet;

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The status an event topic carries until an update enables it, and the one that enables
/// it — the constants the handlers use, so the suite and the service cannot drift apart.
use service_com_amazonaws_iotwireless_iotwireless::state::{
    EVENT_TOPIC_DISABLED, EVENT_TOPIC_ENABLED,
};

// The ONE wire harness this crate's suites share, and the event-configuration suite's
// seeds, topic catalogs and the two calls that write and read one resource's configuration.
use super::destination_and_wireless_device_lifecycle::{call, router};
use super::resource_event_configuration::{
    get_event_configuration, seed_destination, seed_device, seed_gateway,
    update_event_configuration, DEVICE_TOPICS, GATEWAY_TOPICS,
};

/// `EventNotificationResourceType`'s modelled values — the resource types this operation
/// filters on, from the model-generated constant.
const RESOURCE_TYPES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::EVENT_NOTIFICATION_RESOURCE_TYPE_VALUES;

/// `EventNotificationTopicStatus`'s modelled values, from the same generated source.
const TOPIC_STATUSES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::EVENT_NOTIFICATION_TOPIC_STATUS_VALUES;

/// `MaxResults`' published range on `ListEventConfigurations`.
/// Source: `smithy_query(query="operation", operation="ListEventConfigurations")`.
const MAX_RESULTS_MIN: i64 = 0;
const MAX_RESULTS_MAX: i64 = 250;

/// `GET /event-configurations?resourceType=…`, with any further query string appended.
async fn list_event_configurations(
    router: &MultiServiceRouter,
    resource_type: &str,
    extra_query: &str,
) -> (StatusCode, Value) {
    call(
        router,
        Method::GET,
        &format!("/event-configurations?resourceType={resource_type}{extra_query}"),
        None,
    )
    .await
}

/// The identifiers one listing answered, in the order it reported them.
fn listed_identifiers(answer: &Value) -> Vec<String> {
    answer["EventConfigurationsList"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    entry["Identifier"]
                        .as_str()
                        .expect("every entry carries an Identifier")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `UpdateResourceEventConfiguration` body that sets one topic, addressed by its
/// `"<Section>[.<Technology>].<Topic>"` path, to `status`.
fn patch_for(topic: &str, status: &str) -> Value {
    let mut body = json!(status);
    for segment in topic.split('.').rev() {
        body = json!({ segment: body });
    }
    body
}

/// Enable or disable one topic of a resource, panicking on anything but the modelled 204.
async fn set_topic(
    router: &MultiServiceRouter,
    identifier_type: &str,
    identifier: &str,
    topic: &str,
    status: &str,
) {
    let (code, body) = update_event_configuration(
        router,
        identifier_type,
        identifier,
        patch_for(topic, status),
    )
    .await;
    assert_eq!(
        code,
        StatusCode::NO_CONTENT,
        "setting {topic} to {status} on {identifier_type} {identifier}: expected 204, got \
         {code} with {body}"
    );
}

/// A resource is listed for its resource type exactly when one of its event topics is
/// ENABLED: every topic each kind publishes, set to each modelled status in turn, plus the
/// resource nobody has configured at all.
#[tokio::test]
async fn only_an_enabled_topic_puts_a_resource_in_the_listing() {
    // (case, the resource type the listing filters on, the topics that kind publishes)
    let kinds: [(&str, &str, &[&str]); 2] = [
        ("wireless device", "WirelessDevice", DEVICE_TOPICS),
        ("wireless gateway", "WirelessGateway", GATEWAY_TOPICS),
    ];

    for (kind, resource_type, topics) in kinds {
        // A resource nobody configured publishes no enabled topic, so it is absent.
        let unconfigured = router();
        seed_for(&unconfigured, resource_type, 0).await;
        let (code, answer) = list_event_configurations(&unconfigured, resource_type, "").await;
        assert_eq!(
            code,
            StatusCode::OK,
            "case {kind:?} unconfigured: expected 200, got {code} with {answer}"
        );
        assert_eq!(
            listed_identifiers(&answer),
            Vec::<String>::new(),
            "case {kind:?} unconfigured: expected an empty listing, got {answer}"
        );

        for (index, topic) in topics.iter().enumerate() {
            for status in TOPIC_STATUSES {
                let configured = router();
                let identifier = seed_for(&configured, resource_type, index).await;
                let identifier_type = match resource_type {
                    "WirelessDevice" => "WirelessDeviceId",
                    _ => "WirelessGatewayId",
                };
                set_topic(&configured, identifier_type, &identifier, topic, status).await;

                let (code, answer) =
                    list_event_configurations(&configured, resource_type, "").await;
                assert_eq!(
                    code,
                    StatusCode::OK,
                    "case {kind:?} {topic}={status}: expected 200, got {code} with {answer}"
                );
                let listed = listed_identifiers(&answer);
                let expected: Vec<String> = if *status == EVENT_TOPIC_ENABLED {
                    vec![identifier.clone()]
                } else {
                    Vec::new()
                };
                assert_eq!(
                    listed, expected,
                    "case {kind:?} {topic}={status}: expected {expected:?}, got {listed:?}"
                );
            }
        }
    }
}

/// Seed one resource of `resource_type` and return the identifier the listing reports for
/// it. `salt` keeps each case's EUI distinct, since a EUI identifies at most one resource.
async fn seed_for(router: &MultiServiceRouter, resource_type: &str, salt: usize) -> String {
    match resource_type {
        "WirelessDevice" => {
            let destination = seed_destination(router, "ListEventConfigDest").await;
            seed_device(
                router,
                &destination,
                "LoRaWAN",
                Some(&format!("10000000000000{salt:02x}")),
            )
            .await
        }
        _ => seed_gateway(router, &format!("20000000000000{salt:02x}")).await,
    }
}

/// A listed entry addresses the resource by the identifier kind of its resource KIND,
/// carries no partner type, and reports exactly the configuration
/// `GetResourceEventConfiguration` reports for that resource — for both kinds, and for a
/// resource-id topic as well as a technology topic.
#[tokio::test]
async fn a_listed_entry_projects_the_record_the_reader_returns() {
    let router = router();
    let destination = seed_destination(&router, "ProjectionDest").await;
    let device = seed_device(&router, &destination, "LoRaWAN", Some("3000000000000003")).await;
    let gateway = seed_gateway(&router, "4000000000000004").await;

    // (case, resource type, identifier kind, identifier, the topics to enable)
    let cases: Vec<(&str, &str, &str, String, Vec<&str>)> = vec![
        (
            "device, one resource-id topic and one technology topic",
            "WirelessDevice",
            "WirelessDeviceId",
            device.clone(),
            vec![
                "DeviceRegistrationState.WirelessDeviceIdEventTopic",
                "Join.LoRaWAN.DevEuiEventTopic",
            ],
        ),
        (
            "gateway, its technology topic only",
            "WirelessGateway",
            "WirelessGatewayId",
            gateway.clone(),
            vec!["ConnectionStatus.LoRaWAN.GatewayEuiEventTopic"],
        ),
    ];

    for (case, resource_type, identifier_type, identifier, topics) in cases {
        for topic in &topics {
            set_topic(
                &router,
                identifier_type,
                &identifier,
                topic,
                EVENT_TOPIC_ENABLED,
            )
            .await;
        }

        let (code, answer) = list_event_configurations(&router, resource_type, "").await;
        assert_eq!(
            code,
            StatusCode::OK,
            "case {case:?}: expected 200, got {code} with {answer}"
        );
        let entries = answer["EventConfigurationsList"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            entries.len(),
            1,
            "case {case:?}: expected exactly the configured resource, got {answer}"
        );
        let entry = &entries[0];
        assert_eq!(
            entry["Identifier"],
            json!(identifier),
            "case {case:?}: expected the resource's own identifier, got {entry}"
        );
        assert_eq!(
            entry["IdentifierType"],
            json!(identifier_type),
            "case {case:?}: expected the identifier kind of that resource kind, got {entry}"
        );
        assert_eq!(
            entry.get("PartnerType"),
            None,
            "case {case:?}: expected no PartnerType on a resource that is no partner \
             account, got {entry}"
        );

        let (code, reported) = get_event_configuration(&router, identifier_type, &identifier).await;
        assert_eq!(
            code,
            StatusCode::OK,
            "case {case:?}: expected 200 from the reader, got {code} with {reported}"
        );
        assert_eq!(
            entry["Events"], reported,
            "case {case:?}: expected the entry to report what the reader does ({reported}), \
             got {}",
            entry["Events"]
        );
    }
}

/// Every modelled resource type is accepted, and one whose records this account holds none
/// of — a Sidewalk partner account, which nothing associates — lists nothing even while
/// configured devices and gateways exist.
#[tokio::test]
async fn a_resource_type_with_no_stored_records_lists_nothing() {
    let router = router();
    let destination = seed_destination(&router, "CatalogDest").await;
    let device = seed_device(&router, &destination, "LoRaWAN", Some("5000000000000005")).await;
    let gateway = seed_gateway(&router, "6000000000000006").await;
    set_topic(
        &router,
        "WirelessDeviceId",
        &device,
        "Proximity.WirelessDeviceIdEventTopic",
        EVENT_TOPIC_ENABLED,
    )
    .await;
    set_topic(
        &router,
        "WirelessGatewayId",
        &gateway,
        "ConnectionStatus.WirelessGatewayIdEventTopic",
        EVENT_TOPIC_ENABLED,
    )
    .await;

    for resource_type in RESOURCE_TYPES {
        let (code, answer) = list_event_configurations(&router, resource_type, "").await;
        assert_eq!(
            code,
            StatusCode::OK,
            "case resourceType={resource_type}: expected 200, got {code} with {answer}"
        );
        let listed = listed_identifiers(&answer);
        let expected: Vec<String> = match *resource_type {
            "WirelessDevice" => vec![device.clone()],
            "WirelessGateway" => vec![gateway.clone()],
            // Nothing associates a partner account, so the account holds none.
            _ => Vec::new(),
        };
        assert_eq!(
            listed, expected,
            "case resourceType={resource_type}: expected {expected:?}, got {listed:?}"
        );
    }
}

/// Walk every page of one listing and return the identifiers in the order they were
/// served, plus how many pages it took.
async fn walk_pages(
    router: &MultiServiceRouter,
    resource_type: &str,
    max_results: Option<i64>,
) -> (Vec<String>, usize) {
    let mut identifiers = Vec::new();
    let mut pages = 0usize;
    let mut token: Option<String> = None;
    loop {
        let mut query = String::new();
        if let Some(max_results) = max_results {
            query.push_str(&format!("&maxResults={max_results}"));
        }
        if let Some(token) = &token {
            query.push_str(&format!("&nextToken={token}"));
        }
        let (code, answer) = list_event_configurations(router, resource_type, &query).await;
        assert_eq!(
            code,
            StatusCode::OK,
            "case maxResults={max_results:?} page {pages}: expected 200, got {code} with \
             {answer}"
        );
        pages += 1;
        identifiers.extend(listed_identifiers(&answer));
        token = answer["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            return (identifiers, pages);
        }
        assert!(
            pages < 64,
            "case maxResults={max_results:?}: the listing never ran out of pages, served \
             {identifiers:?}"
        );
    }
}

/// The listing enumerates every resource with an enabled topic exactly once, in one stable
/// order, at every page size — and never the resources whose topics are all disabled.
#[tokio::test]
async fn pagination_covers_every_listed_resource_exactly_once_at_every_page_size() {
    let router = router();
    let destination = seed_destination(&router, "PageDest").await;

    let mut enabled = BTreeSet::new();
    for index in 0..4u32 {
        let device = seed_device(
            &router,
            &destination,
            "LoRaWAN",
            Some(&format!("700000000000000{index}")),
        )
        .await;
        set_topic(
            &router,
            "WirelessDeviceId",
            &device,
            "Join.WirelessDeviceIdEventTopic",
            EVENT_TOPIC_ENABLED,
        )
        .await;
        enabled.insert(device);
    }
    // One device left explicitly disabled and one never configured: neither is listed at
    // any page size.
    let disabled = seed_device(&router, &destination, "LoRaWAN", Some("7000000000000008")).await;
    set_topic(
        &router,
        "WirelessDeviceId",
        &disabled,
        "Join.WirelessDeviceIdEventTopic",
        EVENT_TOPIC_DISABLED,
    )
    .await;
    seed_device(&router, &destination, "LoRaWAN", Some("7000000000000009")).await;

    let (whole, pages) = walk_pages(&router, "WirelessDevice", None).await;
    assert_eq!(
        pages, 1,
        "case maxResults omitted: expected the whole list in one page, took {pages}"
    );
    assert_eq!(
        whole.iter().cloned().collect::<BTreeSet<_>>(),
        enabled,
        "case maxResults omitted: expected exactly the resources with an enabled topic, got \
         {whole:?}"
    );

    for max_results in [MAX_RESULTS_MIN, 1, 2, 3, 4, 5, MAX_RESULTS_MAX] {
        let (served, pages) = walk_pages(&router, "WirelessDevice", Some(max_results)).await;
        assert_eq!(
            served, whole,
            "case maxResults={max_results}: expected the same records in the same order as \
             the unpaged listing ({whole:?}), got {served:?} over {pages} page(s)"
        );
    }
}

/// `MaxResults` outside its published range is refused, at each bound and one past it.
#[tokio::test]
async fn a_max_results_outside_the_published_range_is_refused() {
    let router = router();
    for (max_results, expected) in [
        (MAX_RESULTS_MIN, StatusCode::OK),
        (MAX_RESULTS_MAX, StatusCode::OK),
        (MAX_RESULTS_MIN - 1, StatusCode::BAD_REQUEST),
        (MAX_RESULTS_MAX + 1, StatusCode::BAD_REQUEST),
    ] {
        let (code, body) = list_event_configurations(
            &router,
            "WirelessDevice",
            &format!("&maxResults={max_results}"),
        )
        .await;
        assert_eq!(
            code, expected,
            "case maxResults={max_results}: expected {expected}, got {code} with {body}"
        );
    }
}

/// A `NextToken` this service did not issue is refused rather than silently restarting the
/// list.
#[tokio::test]
async fn a_next_token_this_service_did_not_issue_is_refused() {
    let router = router();
    for bad in [
        "not-a-token",
        "zz",
        "0",
        // Well-formed hex carrying no marker from this service.
        "6161",
        "7a7a7a",
    ] {
        let (code, body) =
            list_event_configurations(&router, "WirelessDevice", &format!("&nextToken={bad}")).await;
        assert_eq!(
            code,
            StatusCode::BAD_REQUEST,
            "case nextToken={bad:?}: expected 400, got {code} with {body}"
        );
    }
}

/// A resource a delete removed is gone from the listing, and the resources beside it are
/// untouched — for both kinds this listing serves.
#[tokio::test]
async fn a_deleted_resource_leaves_the_listing() {
    let router = router();
    let destination = seed_destination(&router, "DeleteDest").await;
    let device = seed_device(&router, &destination, "LoRaWAN", Some("8000000000000001")).await;
    let other_device =
        seed_device(&router, &destination, "LoRaWAN", Some("8000000000000002")).await;
    let gateway = seed_gateway(&router, "9000000000000001").await;
    let other_gateway = seed_gateway(&router, "9000000000000002").await;

    // (case, resource type, identifier kind, the topic to enable, the resource to delete,
    //  the resource that stays, the path its delete takes)
    let cases: Vec<(&str, &str, &str, &str, String, String, &str)> = vec![
        (
            "wireless device",
            "WirelessDevice",
            "WirelessDeviceId",
            "MessageDeliveryStatus.WirelessDeviceIdEventTopic",
            device.clone(),
            other_device.clone(),
            "wireless-devices",
        ),
        (
            "wireless gateway",
            "WirelessGateway",
            "WirelessGatewayId",
            "ConnectionStatus.WirelessGatewayIdEventTopic",
            gateway.clone(),
            other_gateway.clone(),
            "wireless-gateways",
        ),
    ];

    for (case, resource_type, identifier_type, topic, doomed, kept, path) in cases {
        for identifier in [&doomed, &kept] {
            set_topic(
                &router,
                identifier_type,
                identifier,
                topic,
                EVENT_TOPIC_ENABLED,
            )
            .await;
        }

        let (_, answer) = list_event_configurations(&router, resource_type, "").await;
        let listed: BTreeSet<String> = listed_identifiers(&answer).into_iter().collect();
        assert!(
            listed.contains(&doomed) && listed.contains(&kept),
            "case {case:?}: expected both configured resources listed, got {listed:?}"
        );

        let (code, body) = call(
            &router,
            Method::DELETE,
            &format!("/{path}/{doomed}"),
            None,
        )
        .await;
        assert_eq!(
            code,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 from the delete, got {code} with {body}"
        );

        let (code, answer) = list_event_configurations(&router, resource_type, "").await;
        assert_eq!(
            code,
            StatusCode::OK,
            "case {case:?}: expected 200 after the delete, got {code} with {answer}"
        );
        let listed = listed_identifiers(&answer);
        assert_eq!(
            listed,
            vec![kept.clone()],
            "case {case:?}: expected only the resource that stays, got {listed:?}"
        );
    }
}

/// Listing reports without changing anything: the same listing repeated answers the same
/// records, and the resource's own reader still reports what it did before.
#[tokio::test]
async fn listing_changes_nothing_a_later_caller_sees() {
    let router = router();
    let destination = seed_destination(&router, "RereadListDest").await;
    let device = seed_device(&router, &destination, "LoRaWAN", Some("a000000000000001")).await;
    set_topic(
        &router,
        "WirelessDeviceId",
        &device,
        "DeviceRegistrationState.Sidewalk.AmazonIdEventTopic",
        EVENT_TOPIC_ENABLED,
    )
    .await;

    let (_, before) = get_event_configuration(&router, "WirelessDeviceId", &device).await;
    let (_, first) = list_event_configurations(&router, "WirelessDevice", "").await;
    // Paged as well as whole, so neither path consumes the record it served.
    let (_, paged) = list_event_configurations(&router, "WirelessDevice", "&maxResults=1").await;
    let (_, second) = list_event_configurations(&router, "WirelessDevice", "").await;
    let (_, after) = get_event_configuration(&router, "WirelessDeviceId", &device).await;

    assert_eq!(
        first, second,
        "expected the repeated listing to answer {first}, got {second}"
    );
    assert_eq!(
        listed_identifiers(&paged),
        vec![device.clone()],
        "expected the first page to serve the one configured device, got {paged}"
    );
    assert_eq!(
        before, after,
        "expected the reader to still report {before} after the listings, got {after}"
    );
}
