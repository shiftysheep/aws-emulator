// SPDX-License-Identifier: CC0-1.0

//! The account's discovery configuration end to end over HTTP:
//! `PutDiscoveryConfiguration` -> `GetDiscoveryConfiguration`, driven through the same
//! router the emulator serves with.
//!
//! The rules under test:
//!
//! 1. The discovery configuration is a SINGLETON of the account and region
//!    (`smithy_query(query="doc", shape="GetDiscoveryConfiguration")`) that exists only
//!    between the put that creates it and the delete that removes it: a read reports
//!    exactly what the last put persisted, and while the account holds none the read and
//!    the delete are both refused with the modelled `ResourceNotFoundException` (404).
//! 2. Each collection member of a put REPLACES the stored one and each omitted member is
//!    dropped ("omitting it removes all sources, which stops discovery for this
//!    configuration", and "omitting it disables all of them, as with the other fields"),
//!    while `arn` and `createdAt` stay with the singleton across every later put.
//! 3. `tags` are added or updated rather than replaced, the way every other tagging path
//!    of this service applies them, and a configuration carrying none reports an EMPTY
//!    `tags` map rather than dropping the member.
//!
//! Every table spans the class rather than the one request a recording carried: the rows
//! differ in how many sources are configured, in which source values they name, in how
//! many resources are excluded (including the published maximum and one past it) and in
//! whether a feature is enabled.

use serde_json::{json, Value};

use crate::product_harness::{Answer, Emulator, ACCOUNT_ID, REGION};

/// The `ResourceNotFoundException` message for an account whose discovery configuration
/// was never written: fixed text, with no id to name because the resource is a singleton.
const NO_CONFIGURATION: &str = "No discovery configuration exists for account.";

/// The values `DiscoverySource` admits, from
/// `smithy_query(query="shape", shape="DiscoverySource")`.
const DISCOVERY_SOURCES: [&str; 3] = ["API_GATEWAY", "ELB", "CLOUDFRONT"];

/// The one value `DiscoveryFeature` admits, from
/// `smithy_query(query="shape", shape="DiscoveryFeature")`.
const AI_DISCOVERY: &str = "AI_DISCOVERY";

/// `ResourceArnList`'s published maximum, from
/// `smithy_query(query="shape", shape="ResourceArnList")`: `@length(min: 0, max: 50)`.
const MAX_EXCLUDED_RESOURCES: usize = 50;

/// `GetDiscoveryConfiguration`.
async fn get_discovery_configuration(emulator: &Emulator) -> Answer {
    emulator
        .call("GET", "/discovery-configuration", &Value::Null)
        .await
}

/// `PutDiscoveryConfiguration` with the request body `request`.
async fn put_discovery_configuration(emulator: &Emulator, request: &Value) -> Answer {
    emulator.call("PUT", "/discovery-configuration", request).await
}

/// `DeleteDiscoveryConfiguration`.
async fn delete_discovery_configuration(emulator: &Emulator) -> Answer {
    emulator
        .call("DELETE", "/discovery-configuration", &Value::Null)
        .await
}

/// `count` distinct `ResourceArn`s to leave out of discovery. Any ARN the shape's pattern
/// admits serves: the rows differ in HOW MANY are excluded, not in which.
fn excluded_resources(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("arn:aws:apigateway:{REGION}::/restapis/excluded{index:04}"))
        .collect()
}

/// Whether `arn` satisfies `DiscoveryConfigurationArn`:
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]*:[0-9]{12}:discoveryconfiguration$`
/// (`smithy_query(query="shape", shape="DiscoveryConfigurationArn")`), carrying the region
/// the request was signed for.
fn is_well_formed_configuration_arn(arn: &str) -> bool {
    arn == format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:discoveryconfiguration")
}

/// The string members of a list the response carries, or an empty list when the member is
/// absent — so a case that expects nothing configured can tell `[]` from a missing member.
fn string_list(value: &Value, member: &str) -> Option<Vec<String>> {
    let member = &value[member];
    if member.is_null() {
        return None;
    }
    Some(
        member
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| entry.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// One row of the tagging table: the put to make and the tag set the configuration must
/// carry afterwards.
struct TagRow {
    case: &'static str,
    request: Value,
    tags: Vec<(&'static str, &'static str)>,
}

/// One row of the replacement table: the put to make and the configuration the service
/// must hold afterwards.
struct Row {
    case: &'static str,
    request: Value,
    discovery_sources: Vec<String>,
    excluded_resources: Vec<String>,
    features: Vec<String>,
    status: &'static str,
}

/// The rows, applied in order to ONE emulator: each put replaces the configuration the
/// previous row left, so the table proves replacement as well as read-after-write.
fn replacement_rows() -> Vec<Row> {
    let [api_gateway, elb, cloudfront] = DISCOVERY_SOURCES;
    vec![
        Row {
            case: "one source, nothing else configured",
            request: json!({"discoverySources": [api_gateway]}),
            discovery_sources: vec![api_gateway.to_string()],
            excluded_resources: Vec::new(),
            features: Vec::new(),
            status: "ENABLED",
        },
        Row {
            case: "every source the model admits, a feature and two exclusions",
            request: json!({
                "discoverySources": DISCOVERY_SOURCES,
                "features": [AI_DISCOVERY],
                "excludedResources": excluded_resources(2),
            }),
            discovery_sources: DISCOVERY_SOURCES.iter().map(|s| s.to_string()).collect(),
            excluded_resources: excluded_resources(2),
            features: vec![AI_DISCOVERY.to_string()],
            status: "ENABLED",
        },
        Row {
            case: "a single other source, with the feature and the exclusions dropped",
            request: json!({"discoverySources": [elb]}),
            discovery_sources: vec![elb.to_string()],
            excluded_resources: Vec::new(),
            features: Vec::new(),
            status: "ENABLED",
        },
        Row {
            case: "the exclusion list at its published maximum",
            request: json!({
                "discoverySources": [cloudfront],
                "excludedResources": excluded_resources(MAX_EXCLUDED_RESOURCES),
            }),
            discovery_sources: vec![cloudfront.to_string()],
            excluded_resources: excluded_resources(MAX_EXCLUDED_RESOURCES),
            features: Vec::new(),
            status: "ENABLED",
        },
        Row {
            case: "no sources at all: every source removed, so discovery is stopped",
            request: json!({}),
            discovery_sources: Vec::new(),
            excluded_resources: Vec::new(),
            features: Vec::new(),
            status: "DISABLED",
        },
    ]
}

/// Assert the `discoveryConfiguration` an answer carries is the one `row` describes.
fn assert_configuration(case: &str, what: &str, configuration: &Value, row: &Row) {
    let arn = configuration["arn"].as_str().unwrap_or_default();
    assert!(
        is_well_formed_configuration_arn(arn),
        "case {case:?}: {what} reported an arn outside DiscoveryConfigurationArn's \
         pattern: {arn:?}"
    );
    assert_eq!(
        configuration["status"].as_str().unwrap_or_default(),
        row.status,
        "case {case:?}: {what} reported status {:?}, expected {:?}",
        configuration["status"],
        row.status
    );
    assert_eq!(
        string_list(configuration, "discoverySources"),
        Some(row.discovery_sources.clone()),
        "case {case:?}: {what} reported discoverySources {:?}, expected {:?}",
        configuration["discoverySources"],
        row.discovery_sources
    );
    assert_eq!(
        string_list(configuration, "excludedResources"),
        Some(row.excluded_resources.clone()),
        "case {case:?}: {what} reported {} excludedResources, expected {}",
        string_list(configuration, "excludedResources")
            .unwrap_or_default()
            .len(),
        row.excluded_resources.len()
    );
    assert_eq!(
        string_list(configuration, "features"),
        Some(row.features.clone()),
        "case {case:?}: {what} reported features {:?}, expected {:?}",
        configuration["features"],
        row.features
    );
}

/// A read of the configuration is refused while the account holds none — before any put
/// has created one and again after a delete has removed it — and that refusal is a report
/// of the store rather than a constant: the same read answers the configuration in
/// between.
#[tokio::test]
async fn read_is_refused_while_the_account_holds_no_configuration() {
    let emulator = Emulator::new();

    // Read twice: a read persists nothing, so the second read finds exactly what the
    // first one did.
    for attempt in ["the default-state read", "the same read repeated"] {
        let answer = get_discovery_configuration(&emulator).await;
        assert_eq!(
            answer.status, 404,
            "case {attempt:?}: expected 404, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {attempt:?}: expected ResourceNotFoundException, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            NO_CONFIGURATION,
            "case {attempt:?}: expected the missing-configuration sentence, got {:?}",
            answer.message()
        );
    }

    let written = put_discovery_configuration(
        &emulator,
        &json!({"discoverySources": [DISCOVERY_SOURCES[1]]}),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case \"the put that creates it\": expected 200, got {} with {:?}",
        written.status, written.body
    );

    let answer = get_discovery_configuration(&emulator).await;
    assert_eq!(
        answer.status, 200,
        "case \"the read after the create\": expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["discoveryConfiguration"], written.body["discoveryConfiguration"],
        "case \"the read after the create\": the read reported {:?}, the put reported {:?}",
        answer.body["discoveryConfiguration"], written.body["discoveryConfiguration"]
    );

    // Removing the configuration puts the account back where it started, so the same two
    // refusals are reachable from a state a caller created rather than only from the
    // default one.
    let removed = delete_discovery_configuration(&emulator).await;
    assert_eq!(
        removed.status, 200,
        "case \"the delete of the configuration\": expected 200, got {} with {:?}",
        removed.status, removed.body
    );
    for (case, answer) in [
        (
            "the read after the delete",
            get_discovery_configuration(&emulator).await,
        ),
        (
            "the delete repeated with nothing to delete",
            delete_discovery_configuration(&emulator).await,
        ),
    ] {
        assert_eq!(
            answer.status, 404,
            "case {case:?}: expected 404, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            NO_CONFIGURATION,
            "case {case:?}: expected the missing-configuration sentence, got {:?}",
            answer.message()
        );
    }
}

/// A read reports exactly what the last put persisted: every collection member the put
/// carried, nothing it omitted, and the status its sources imply — while the singleton's
/// `arn` and `createdAt` stay put across every one of them.
#[tokio::test]
async fn read_reports_the_configuration_the_last_put_persisted() {
    let emulator = Emulator::new();
    let mut first_created_at: Option<f64> = None;
    let mut first_arn: Option<String> = None;

    for row in replacement_rows() {
        let case = row.case;
        let written = put_discovery_configuration(&emulator, &row.request).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: PutDiscoveryConfiguration expected 200, got {} with {:?}",
            written.status, written.body
        );
        assert_configuration(
            case,
            "the put",
            &written.body["discoveryConfiguration"],
            &row,
        );

        let read = get_discovery_configuration(&emulator).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetDiscoveryConfiguration expected 200, got {} with {:?}",
            read.status, read.body
        );
        assert_configuration(case, "the read", &read.body["discoveryConfiguration"], &row);
        assert_eq!(
            read.body["discoveryConfiguration"], written.body["discoveryConfiguration"],
            "case {case:?}: the read reported {:?}, the put reported {:?}",
            read.body["discoveryConfiguration"], written.body["discoveryConfiguration"]
        );
        assert_eq!(
            read.body["tags"],
            serde_json::json!({}),
            "case {case:?}: a configuration carrying no tags must report an empty tags \
             map, got {:?}",
            read.body["tags"]
        );

        // The put updates the one resource rather than replacing it, so its identity and
        // its creation instant are the ones the FIRST put established.
        let configuration = &read.body["discoveryConfiguration"];
        let arn = configuration["arn"].as_str().unwrap_or_default().to_string();
        let created_at = configuration["createdAt"].as_f64().unwrap_or_default();
        let updated_at = configuration["updatedAt"].as_f64().unwrap_or_default();
        assert_eq!(
            *first_arn.get_or_insert_with(|| arn.clone()),
            arn,
            "case {case:?}: the singleton's arn changed to {arn:?}"
        );
        assert_eq!(
            *first_created_at.get_or_insert(created_at),
            created_at,
            "case {case:?}: createdAt moved to {created_at}"
        );
        assert!(
            updated_at >= created_at,
            "case {case:?}: updatedAt {updated_at} is before createdAt {created_at}"
        );
    }
}

/// A put carrying more exclusions than `ResourceArnList` admits is refused, and the
/// configuration the account already had is left exactly as it was.
#[tokio::test]
async fn an_exclusion_list_past_its_published_maximum_is_refused() {
    let emulator = Emulator::new();
    let accepted = json!({
        "discoverySources": [DISCOVERY_SOURCES[0]],
        "excludedResources": excluded_resources(MAX_EXCLUDED_RESOURCES),
    });
    let established = put_discovery_configuration(&emulator, &accepted).await;
    assert_eq!(
        established.status, 200,
        "case \"the exclusion list at its maximum\": expected 200, got {} with {:?}",
        established.status, established.body
    );

    let refused = put_discovery_configuration(
        &emulator,
        &json!({
            "discoverySources": [DISCOVERY_SOURCES[0]],
            "excludedResources": excluded_resources(MAX_EXCLUDED_RESOURCES + 1),
        }),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "case \"one exclusion past the maximum\": expected 400, got {} with {:?}",
        refused.status, refused.body
    );

    let read = get_discovery_configuration(&emulator).await;
    assert_eq!(
        read.body["discoveryConfiguration"], established.body["discoveryConfiguration"],
        "case \"one exclusion past the maximum\": the refused put changed the stored \
         configuration to {:?}",
        read.body["discoveryConfiguration"]
    );
}

/// `tags` are added or updated by a put and reported by the read: a key the request names
/// takes its value, and one it does not name keeps the value the configuration carried.
#[tokio::test]
async fn tags_are_added_and_updated_by_a_put_and_reported_by_the_read() {
    let emulator = Emulator::new();
    let cases = vec![
        TagRow {
            case: "the first put carries one tag",
            request: json!({"discoverySources": [DISCOVERY_SOURCES[0]], "tags": {"team": "apis"}}),
            tags: vec![("team", "apis")],
        },
        TagRow {
            case: "a later put adds another, leaving the first in place",
            request: json!({"discoverySources": [DISCOVERY_SOURCES[0]], "tags": {"stage": "beta"}}),
            tags: vec![("stage", "beta"), ("team", "apis")],
        },
        TagRow {
            case: "a put naming a key it already carries updates that key only",
            request: json!({
                "discoverySources": [DISCOVERY_SOURCES[0]],
                "tags": {"team": "platform"},
            }),
            tags: vec![("stage", "beta"), ("team", "platform")],
        },
        TagRow {
            case: "a put carrying no tags at all keeps every tag",
            request: json!({"discoverySources": [DISCOVERY_SOURCES[0]]}),
            tags: vec![("stage", "beta"), ("team", "platform")],
        },
    ];

    for TagRow {
        case,
        request,
        tags: expected,
    } in cases
    {
        let written = put_discovery_configuration(&emulator, &request).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: expected 200, got {} with {:?}",
            written.status, written.body
        );
        let read = get_discovery_configuration(&emulator).await;
        for (key, value) in &expected {
            assert_eq!(
                read.body["tags"][key].as_str(),
                Some(*value),
                "case {case:?}: tag {key:?} reads {:?}, expected {value:?}",
                read.body["tags"][key]
            );
        }
        let reported = read.body["tags"].as_object().map(|tags| tags.len());
        assert_eq!(
            reported,
            Some(expected.len()),
            "case {case:?}: the read reported {reported:?} tags, expected {}: {:?}",
            expected.len(),
            read.body["tags"]
        );
        assert_eq!(
            written.body["tags"], read.body["tags"],
            "case {case:?}: the put reported {:?} and the read {:?}",
            written.body["tags"], read.body["tags"]
        );
    }
}
