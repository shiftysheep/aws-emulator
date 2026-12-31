// SPDX-License-Identifier: CC0-1.0

//! The VALUES a cluster write is judged by, before it resolves anything the request names.
//!
//! The rules under test, each over a SET of inputs rather than one recorded request:
//!
//! * `IpDiscovery` must be compatible with `NetworkType`: a cluster reachable in one address
//!   family only answers discovery in that family, a `dual_stack` one in either, an absent
//!   `NetworkType` is the documented `ipv4` default, and an absent `IpDiscovery` asks for no
//!   discovery in particular and so contradicts nothing;
//! * `SnsTopicArn` is held to the FORM an Amazon SNS topic ARN takes, and to nothing else;
//! * `MaintenanceWindow` is a range of two `ddd:hh24:mi` points and `SnapshotWindow` a range of
//!   two `hh24:mi` points, and the two spans must not share a minute;
//! * `SnapshotRetentionLimit` lies between the published bounds, each bound and one past it
//!   being a row below;
//! * a parameter group carries one family's settings and a family covers one engine, so a
//!   group of the other engine's family is not applicable to the cluster's engine;
//! * a member the create leaves out takes the value the service gives it — in-transit
//!   encryption on, the engine's default release, and that release's `default.<family>`
//!   parameter group — and every answer about the cluster reports it.
//!
//! EVERY row is sent with an `ACLName` no ACL of the store uses, because WHERE these rules are
//! applied is half of each one: a value the service cannot serve is refused whether or not the
//! resources the request points at exist, so a refused row answers its own refusal rather than
//! the ACL's, and a row the rules admit reaches the ACL lookup and answers that.
//!
//! The harness is the parent suite's ([`super`]): one `MultiServiceRouter` with this service
//! mounted on one shared engine, driven over `awsJson1_1` exactly as a client drives it.

use serde_json::{json, Value};

use super::{call, error_code, error_message, ok, poll_cluster_status, router};

/// A node type MemoryDB publishes, so every row below differs only in the member it tests.
const NODE_TYPE: &str = "db.t4g.small";

/// An `ACLName` no ACL of this store uses. Well-formed (`^[a-zA-Z][a-zA-Z0-9\-]*$`), so it is
/// resolved rather than refused as a malformed name — and resolved to nothing.
const ABSENT_ACL: &str = "no-acl-of-this-store";

/// What a request that got PAST every value rule is answered with: the ACL it names is not in
/// the store, which is the last reference this operation resolves.
fn past_the_value_rules() -> (&'static str, String) {
    ("ACLNotFoundFault", format!("ACL {ABSENT_ACL} not found"))
}

/// The error code the service answers a value it cannot serve with, and the one it answers a
/// combination of two values it cannot serve with.
const INVALID_VALUE: &str = "InvalidParameterValueException";
const INVALID_COMBINATION: &str = "InvalidParameterCombinationException";

/// The sentences the window rules state. Fixed text, with the service's own examples in it.
const MAINTENANCE_FORMAT: &str = "Invalid maintenance window format. Should be specified as a \
                                  range ddd:hh24:mi-ddd:hh24:mi (24H Clock UTC). Example: \
                                  Sun:23:15-Mon:03:15";
const BACKUP_FORMAT: &str = "Invalid backup window format. Should be specified as a range \
                             hh24:mi-hh24:mi (24H Clock UTC). Example: 03:15-08:15";
const OVERLAP: &str = "The snapshot window and maintenance window must not overlap.";

/// The sentence the invalid notification target states.
const BAD_TOPIC: &str = "The provided customer sns topic arn is invalid";

/// The published bounds of `SnapshotRetentionLimit`, each exercised AT the bound and one past
/// it, and the sentence a value outside them is refused with.
const MIN_RETENTION: i64 = 0;
const MAX_RETENTION: i64 = 35;

fn retention_message(limit: i64) -> String {
    format!(
        "Invalid snapshot retention limit: {limit}. Retention limit must be between \
         {MIN_RETENTION} and {MAX_RETENTION}."
    )
}

/// The sentence a parameter group of the other engine's family is refused with: the service
/// names each engine in its own `durable_<engine>` spelling.
fn family_engine_message(group_engine: &str, requested_engine: &str) -> String {
    format!(
        "durable_{group_engine} parameter group is not applicable to engine \
         durable_{requested_engine}"
    )
}

/// One `CreateCluster` request: the members it carries beside the name, the node type and the
/// absent ACL, and what the service must answer.
struct Row {
    case: &'static str,
    members: Value,
    /// The error code and sentence the request must be refused with, or `None` when the value
    /// rules admit it and it reaches the ACL lookup.
    refusal: Option<(&'static str, String)>,
}

/// Every row the rules are read over, built here so each sentence is derived from the
/// published bound or form rather than copied from one recorded run.
fn rows() -> Vec<Row> {
    let refused = |code: &'static str, message: String| Some((code, message));
    vec![
        // IpDiscovery against NetworkType, over every pairing the two enums allow
        // (`NetworkType`: ipv4 | ipv6 | dual_stack, `IpDiscovery`: ipv4 | ipv6) plus the
        // pairings where one member or both are absent and the documented default applies.
        Row {
            case: "ipv4 addressing asked to publish IPv6 discovery",
            members: json!({ "NetworkType": "ipv4", "IpDiscovery": "ipv6" }),
            refusal: refused(
                INVALID_VALUE,
                "ipv4 network type does not support ipv6 ip discovery".to_string(),
            ),
        },
        Row {
            case: "ipv6 addressing asked to publish IPv4 discovery",
            members: json!({ "NetworkType": "ipv6", "IpDiscovery": "ipv4" }),
            refusal: refused(
                INVALID_VALUE,
                "ipv6 network type does not support ipv4 ip discovery".to_string(),
            ),
        },
        Row {
            case: "IPv6 discovery with no network type, which defaults to ipv4",
            members: json!({ "IpDiscovery": "ipv6" }),
            refusal: refused(
                INVALID_VALUE,
                "ipv4 network type does not support ipv6 ip discovery".to_string(),
            ),
        },
        Row {
            case: "ipv4 addressing with IPv4 discovery",
            members: json!({ "NetworkType": "ipv4", "IpDiscovery": "ipv4" }),
            refusal: None,
        },
        Row {
            case: "ipv6 addressing with IPv6 discovery",
            members: json!({ "NetworkType": "ipv6", "IpDiscovery": "ipv6" }),
            refusal: None,
        },
        Row {
            case: "dual-stack addressing with IPv6 discovery",
            members: json!({ "NetworkType": "dual_stack", "IpDiscovery": "ipv6" }),
            refusal: None,
        },
        Row {
            case: "dual-stack addressing with IPv4 discovery",
            members: json!({ "NetworkType": "dual_stack", "IpDiscovery": "ipv4" }),
            refusal: None,
        },
        Row {
            case: "ipv6 addressing with no discovery member, which asks for no discovery",
            members: json!({ "NetworkType": "ipv6" }),
            refusal: None,
        },
        // SnsTopicArn, over the ways a value can fail to be an SNS topic ARN and the ARNs of
        // that service that are not this one's to resolve.
        Row {
            case: "a notification target that is not an ARN at all",
            members: json!({ "SnsTopicArn": "not-an-arn" }),
            refusal: refused(INVALID_VALUE, BAD_TOPIC.to_string()),
        },
        Row {
            case: "an ARN of another service",
            members: json!({ "SnsTopicArn": "arn:aws:sqs:us-west-2:123456789012:alerts" }),
            refusal: refused(INVALID_VALUE, BAD_TOPIC.to_string()),
        },
        Row {
            case: "an SNS ARN with no topic name",
            members: json!({ "SnsTopicArn": "arn:aws:sns:us-west-2:123456789012:" }),
            refusal: refused(INVALID_VALUE, BAD_TOPIC.to_string()),
        },
        Row {
            case: "an SNS ARN with no region",
            members: json!({ "SnsTopicArn": "arn:aws:sns::123456789012:alerts" }),
            refusal: refused(INVALID_VALUE, BAD_TOPIC.to_string()),
        },
        Row {
            case: "an SNS ARN with a path instead of a topic name",
            members: json!({ "SnsTopicArn": "arn:aws:sns:us-west-2:123456789012:alerts/sub" }),
            refusal: refused(INVALID_VALUE, BAD_TOPIC.to_string()),
        },
        Row {
            case: "a well-formed SNS topic ARN",
            members: json!({ "SnsTopicArn": "arn:aws:sns:us-west-2:123456789012:alerts" }),
            refusal: None,
        },
        Row {
            case: "a well-formed SNS topic ARN in another partition",
            members: json!({
                "SnsTopicArn": "arn:aws-us-gov:sns:us-gov-west-1:123456789012:alerts",
            }),
            refusal: None,
        },
        // The window FORMS: a value that is not a range of the documented points at all, one
        // whose fields are not two digits on a 24-hour clock, and one whose day names no day.
        Row {
            case: "a maintenance window written for a human",
            members: json!({ "MaintenanceWindow": "sunday-early" }),
            refusal: refused(INVALID_VALUE, MAINTENANCE_FORMAT.to_string()),
        },
        Row {
            case: "a maintenance window with a one-digit hour",
            members: json!({ "MaintenanceWindow": "sun:5:00-sun:6:00" }),
            refusal: refused(INVALID_VALUE, MAINTENANCE_FORMAT.to_string()),
        },
        Row {
            case: "a maintenance window past the 24-hour clock",
            members: json!({ "MaintenanceWindow": "sun:25:00-sun:26:00" }),
            refusal: refused(INVALID_VALUE, MAINTENANCE_FORMAT.to_string()),
        },
        Row {
            case: "a maintenance window naming no day of the week",
            members: json!({ "MaintenanceWindow": "xyz:05:00-xyz:06:00" }),
            refusal: refused(INVALID_VALUE, MAINTENANCE_FORMAT.to_string()),
        },
        Row {
            case: "a maintenance window with only one endpoint",
            members: json!({ "MaintenanceWindow": "sun:05:00" }),
            refusal: refused(INVALID_VALUE, MAINTENANCE_FORMAT.to_string()),
        },
        Row {
            case: "a snapshot window written for a human",
            members: json!({ "SnapshotWindow": "eight-to-nine" }),
            refusal: refused(INVALID_VALUE, BACKUP_FORMAT.to_string()),
        },
        Row {
            case: "a snapshot window with only one endpoint",
            members: json!({ "SnapshotWindow": "08:00" }),
            refusal: refused(INVALID_VALUE, BACKUP_FORMAT.to_string()),
        },
        Row {
            case: "a snapshot window past the minute",
            members: json!({ "SnapshotWindow": "08:00-09:60" }),
            refusal: refused(INVALID_VALUE, BACKUP_FORMAT.to_string()),
        },
        Row {
            case: "a snapshot window carrying a day, which only the weekly one takes",
            members: json!({ "SnapshotWindow": "sun:08:00-sun:09:00" }),
            refusal: refused(INVALID_VALUE, BACKUP_FORMAT.to_string()),
        },
        // The two windows TOGETHER: the same minutes, minutes that partly overlap, and a
        // weekly window that wraps midnight onto a daily one — against pairs that leave each
        // other room, including two that only touch at an endpoint.
        Row {
            case: "a snapshot window over the very minutes of the maintenance window",
            members: json!({
                "MaintenanceWindow": "sun:05:00-sun:06:00",
                "SnapshotWindow": "05:00-06:00",
            }),
            refusal: refused(INVALID_VALUE, OVERLAP.to_string()),
        },
        Row {
            case: "windows that overlap by half an hour",
            members: json!({
                "MaintenanceWindow": "sun:05:00-sun:06:00",
                "SnapshotWindow": "05:30-06:30",
            }),
            refusal: refused(INVALID_VALUE, OVERLAP.to_string()),
        },
        Row {
            case: "a maintenance window that wraps midnight onto the snapshot window",
            members: json!({
                "MaintenanceWindow": "sat:23:00-sun:01:00",
                "SnapshotWindow": "00:30-01:30",
            }),
            refusal: refused(INVALID_VALUE, OVERLAP.to_string()),
        },
        Row {
            case: "a snapshot window that wraps midnight onto the maintenance window",
            members: json!({
                "MaintenanceWindow": "sat:23:00-sun:01:00",
                "SnapshotWindow": "23:30-00:30",
            }),
            refusal: refused(INVALID_VALUE, OVERLAP.to_string()),
        },
        Row {
            case: "windows in different parts of the day",
            members: json!({
                "MaintenanceWindow": "sun:05:00-sun:06:00",
                "SnapshotWindow": "08:00-09:00",
            }),
            refusal: None,
        },
        Row {
            case: "windows that touch at one endpoint",
            members: json!({
                "MaintenanceWindow": "sun:05:00-sun:06:00",
                "SnapshotWindow": "06:00-07:00",
            }),
            refusal: None,
        },
        // SnapshotRetentionLimit at each published bound, one past each, and far outside.
        Row {
            case: "one day past the longest retention",
            members: json!({ "SnapshotRetentionLimit": MAX_RETENTION + 1 }),
            refusal: refused(INVALID_VALUE, retention_message(MAX_RETENTION + 1)),
        },
        Row {
            case: "a retention far past the longest",
            members: json!({ "SnapshotRetentionLimit": 365 }),
            refusal: refused(INVALID_VALUE, retention_message(365)),
        },
        Row {
            case: "one day under the shortest retention",
            members: json!({ "SnapshotRetentionLimit": MIN_RETENTION - 1 }),
            refusal: refused(INVALID_VALUE, retention_message(MIN_RETENTION - 1)),
        },
        Row {
            case: "exactly the longest retention",
            members: json!({ "SnapshotRetentionLimit": MAX_RETENTION }),
            refusal: None,
        },
        Row {
            case: "exactly the shortest retention, which turns automatic snapshots off",
            members: json!({ "SnapshotRetentionLimit": MIN_RETENTION }),
            refusal: None,
        },
        Row {
            case: "a retention inside the bounds",
            members: json!({ "SnapshotRetentionLimit": 7 }),
            refusal: None,
        },
        // A parameter group's family against the engine the cluster would run. The groups are
        // the ones MemoryDB provides in every account, so each one's family is the service's
        // own rather than a value this test made up.
        Row {
            case: "a redis-family group on a valkey cluster",
            members: json!({ "Engine": "valkey", "ParameterGroupName": "default.memorydb-redis7" }),
            refusal: refused(INVALID_COMBINATION, family_engine_message("redis", "valkey")),
        },
        Row {
            case: "a valkey-family group on a redis cluster",
            members: json!({ "Engine": "redis", "ParameterGroupName": "default.memorydb-valkey7" }),
            refusal: refused(INVALID_COMBINATION, family_engine_message("valkey", "redis")),
        },
        Row {
            case: "a redis-family group of an older line on a valkey cluster",
            members: json!({ "Engine": "valkey", "ParameterGroupName": "default.memorydb-redis6" }),
            refusal: refused(INVALID_COMBINATION, family_engine_message("redis", "valkey")),
        },
        Row {
            case: "the search-preview variant of a redis family on a valkey cluster",
            members: json!({
                "Engine": "valkey",
                "ParameterGroupName": "default.memorydb-redis7.search.preview",
            }),
            refusal: refused(INVALID_COMBINATION, family_engine_message("redis", "valkey")),
        },
        Row {
            case: "a redis-family group on a redis cluster",
            members: json!({ "Engine": "redis", "ParameterGroupName": "default.memorydb-redis7" }),
            refusal: None,
        },
        Row {
            case: "a redis-family group of an older line on a redis cluster",
            members: json!({ "Engine": "redis", "ParameterGroupName": "default.memorydb-redis6" }),
            refusal: None,
        },
        Row {
            case: "the search-preview variant of a redis family on a redis cluster",
            members: json!({
                "Engine": "redis",
                "ParameterGroupName": "default.memorydb-redis7.search.preview",
            }),
            refusal: None,
        },
        Row {
            case: "a valkey-family group on a valkey cluster",
            members: json!({
                "Engine": "valkey",
                "ParameterGroupName": "default.memorydb-valkey7",
            }),
            refusal: None,
        },
        Row {
            case: "the search baseline of a valkey family on a valkey cluster",
            members: json!({
                "Engine": "valkey",
                "ParameterGroupName": "default.memorydb-valkey7.search",
            }),
            refusal: None,
        },
        Row {
            case: "a redis-family group with no engine named, which names none to compare",
            members: json!({ "ParameterGroupName": "default.memorydb-redis7" }),
            refusal: None,
        },
    ]
}

/// RULE: every value rule above is applied BEFORE the request's references are resolved, so a
/// value the service cannot serve is refused with its own error and sentence even though the
/// ACL the request names is in no store — and nothing is persisted; a value the rules admit
/// reaches that ACL lookup instead.
#[tokio::test]
async fn a_create_is_judged_by_its_values_before_it_resolves_what_it_names() {
    let router = router();
    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let name = format!("valued-{index}");
        let mut request = row.members.clone();
        request["ClusterName"] = json!(&name);
        request["NodeType"] = json!(NODE_TYPE);
        request["ACLName"] = json!(ABSENT_ACL);
        let (status, body) = call(&router, "CreateCluster", &request).await;

        let (code, message) = row.refusal.clone().unwrap_or_else(past_the_value_rules);
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, code),
            "case {case:?}: expected {code}, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body, case),
            message,
            "case {case:?}: expected the sentence this rule states, got {body}"
        );

        // Nothing was persisted: every row names an ACL no store holds, so no row may leave a
        // cluster behind whichever rule answered it.
        let (status, described) =
            call(&router, "DescribeClusters", &json!({ "ClusterName": &name })).await;
        assert_eq!(
            (status, error_code(&described).as_str()),
            (400, "ClusterNotFoundFault"),
            "case {case:?}: a refused create must persist no cluster, got {status} with \
             {described}"
        );
    }
}

/// RULE: a member a create leaves out takes the value the service gives it, and the create
/// reports it: in-transit encryption is on unless the request turns it off
/// (`CreateCluster$TLSEnabled` — "If you don't specify a value, the default is true"), a
/// cluster runs the DEFAULT release of its engine (the one
/// `DescribeEngineVersions$DefaultOnly` reports) and the `default.<family>` parameter group
/// of that release's family — never an absent member — and a later describe answers the
/// same.
///
/// The rows differ in which of the three members the request supplies and which it leaves
/// to the service.
#[tokio::test]
async fn a_create_reports_the_defaults_it_was_not_given() {
    let router = router();

    // The default release of each engine, read from the catalog itself rather than pinned
    // here: `DefaultOnly` names exactly one version per engine.
    let engines: &[&str] = &["redis", "valkey"];
    let mut defaults: Vec<(String, String, String)> = Vec::new();
    for engine in engines {
        let case = format!("the default version of {engine}");
        let body = ok(
            &router,
            "DescribeEngineVersions",
            &json!({ "Engine": engine, "DefaultOnly": true }),
            &case,
        )
        .await;
        let reported = body["EngineVersions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: an engine has exactly one default version, got {body}"
        );
        let version = reported[0]["EngineVersion"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let family = reported[0]["ParameterGroupFamily"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        defaults.push((
            (*engine).to_string(),
            version,
            format!("default.{}", family.replace('_', "-")),
        ));
    }

    // (case, the members the create supplies beside the required ones, the engine the
    // cluster must report)
    let mut rows: Vec<(String, Value, String)> = vec![(
        "neither TLSEnabled nor Engine nor EngineVersion".to_string(),
        json!({}),
        // A create that names no engine runs the newest line the catalog publishes, which
        // is the last engine the catalog reports.
        defaults
            .last()
            .map(|(engine, _, _)| engine.clone())
            .unwrap_or_default(),
    )];
    for (engine, _, _) in &defaults {
        rows.push((
            format!("{engine} named, with no version and no group"),
            json!({ "Engine": engine }),
            engine.clone(),
        ));
        rows.push((
            format!("{engine} named with TLS turned on explicitly"),
            json!({ "Engine": engine, "TLSEnabled": true }),
            engine.clone(),
        ));
    }

    for (index, (case, members, engine)) in rows.iter().enumerate() {
        let name = format!("defaulted-{index}");
        let mut request = json!({
            "ClusterName": name,
            "NodeType": NODE_TYPE,
            "ACLName": "open-access",
        });
        for (member, value) in members.as_object().cloned().unwrap_or_default() {
            request[member] = value;
        }
        let created = ok(&router, "CreateCluster", &request, case).await;
        let (_, version, group) = defaults
            .iter()
            .find(|(candidate, _, _)| candidate == engine)
            .unwrap_or_else(|| panic!("case {case:?}: {engine} must be in the catalog"));
        let expected = json!({
            "Engine": engine,
            "EngineVersion": version,
            "ParameterGroupName": group,
            "TLSEnabled": true,
        });
        for (member, want) in expected.as_object().cloned().unwrap_or_default() {
            assert_eq!(
                created["Cluster"][&member], want,
                "case {case:?}: expected {member} {want}, got {created}"
            );
            let described = ok(
                &router,
                "DescribeClusters",
                &json!({ "ClusterName": name }),
                case,
            )
            .await;
            assert_eq!(
                described["Clusters"][0][&member], want,
                "case {case:?}: the describe must report the same {member}, got {described}"
            );
        }
        // The group the cluster reports is a group this service really holds: the read of
        // it answers for the family the cluster's release belongs to.
        let group_body = ok(
            &router,
            "DescribeParameterGroups",
            &json!({ "ParameterGroupName": group }),
            case,
        )
        .await;
        assert_eq!(
            group_body["ParameterGroups"][0]["Name"],
            json!(group),
            "case {case:?}: the reported group must be one the service holds, got \
             {group_body}"
        );
    }
}

/// RULE: the same rules govern `UpdateCluster`, and a refused update leaves the cluster with
/// the values it already had — including the pairs whose other half the cluster carries.
#[tokio::test]
async fn an_update_is_judged_by_the_same_values_and_changes_nothing_when_refused() {
    let router = router();
    let case = "a cluster created with a window, a retention and dual-stack addressing";
    let held = json!({
        "ClusterName": "valued-update",
        "NodeType": NODE_TYPE,
        "ACLName": "open-access",
        "TLSEnabled": false,
        "MaintenanceWindow": "sun:05:00-sun:06:00",
        "SnapshotWindow": "08:00-09:00",
        "SnapshotRetentionLimit": 7,
        "NetworkType": "ipv4",
        "Engine": "redis",
        "ParameterGroupName": "default.memorydb-redis7",
    });
    let created = ok(&router, "CreateCluster", &held, case).await;
    assert_eq!(
        created["Cluster"]["NetworkType"],
        json!("ipv4"),
        "case {case:?}: the create must report the addressing it stored, got {created}"
    );
    poll_cluster_status(&router, "valued-update", "available", case).await;

    // (case, the members the update carries, the code and sentence it must be refused with)
    let rows: Vec<(&str, Value, &str, String)> = vec![
        (
            "IPv6 discovery on a cluster reachable only in IPv4",
            json!({ "IpDiscovery": "ipv6" }),
            INVALID_VALUE,
            "ipv4 network type does not support ipv6 ip discovery".to_string(),
        ),
        (
            "a snapshot window onto the maintenance window the cluster already has",
            json!({ "SnapshotWindow": "05:30-06:30" }),
            INVALID_VALUE,
            OVERLAP.to_string(),
        ),
        (
            "a maintenance window onto the snapshot window the cluster already has",
            json!({ "MaintenanceWindow": "tue:08:30-tue:09:30" }),
            INVALID_VALUE,
            OVERLAP.to_string(),
        ),
        (
            "a maintenance window written for a human",
            json!({ "MaintenanceWindow": "sunday-early" }),
            INVALID_VALUE,
            MAINTENANCE_FORMAT.to_string(),
        ),
        (
            "a snapshot window written for a human",
            json!({ "SnapshotWindow": "eight-to-nine" }),
            INVALID_VALUE,
            BACKUP_FORMAT.to_string(),
        ),
        (
            "a notification target that is not an ARN",
            json!({ "SnsTopicArn": "not-an-arn" }),
            INVALID_VALUE,
            BAD_TOPIC.to_string(),
        ),
        (
            "a retention past the longest",
            json!({ "SnapshotRetentionLimit": MAX_RETENTION + 1 }),
            INVALID_VALUE,
            retention_message(MAX_RETENTION + 1),
        ),
        (
            "an engine the cluster's parameter group has no settings for",
            json!({ "Engine": "valkey", "EngineVersion": "7.2" }),
            INVALID_COMBINATION,
            family_engine_message("redis", "valkey"),
        ),
        (
            "a parameter group of the other engine's family",
            json!({ "ParameterGroupName": "default.memorydb-valkey7" }),
            INVALID_COMBINATION,
            family_engine_message("valkey", "redis"),
        ),
    ];

    for (case, members, code, message) in &rows {
        let mut request = members.clone();
        request["ClusterName"] = json!("valued-update");
        let (status, body) = call(&router, "UpdateCluster", &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, *code),
            "case {case:?}: expected {code}, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body, case),
            *message,
            "case {case:?}: expected the sentence this rule states, got {body}"
        );
        let described = ok(
            &router,
            "DescribeClusters",
            &json!({ "ClusterName": "valued-update" }),
            case,
        )
        .await;
        let cluster = &described["Clusters"][0];
        for member in [
            "MaintenanceWindow",
            "SnapshotWindow",
            "SnapshotRetentionLimit",
            "NetworkType",
            "IpDiscovery",
            "SnsTopicArn",
            "Engine",
            "ParameterGroupName",
        ] {
            assert_eq!(
                cluster[member], created["Cluster"][member],
                "case {case:?}: a refused update must leave {member} as the create left it, \
                 got {described}"
            );
        }
    }

    // And the values the rules DO admit are applied and read back: the pair the cluster ends
    // up with is the one every reader reports.
    let case = "an update onto a window pair that leaves the other room";
    let updated = ok(
        &router,
        "UpdateCluster",
        &json!({
            "ClusterName": "valued-update",
            "MaintenanceWindow": "tue:01:00-tue:02:00",
            "SnapshotWindow": "03:00-04:00",
            "SnapshotRetentionLimit": MAX_RETENTION,
            "SnsTopicArn": "arn:aws:sns:us-west-2:123456789012:alerts",
        }),
        case,
    )
    .await;
    let described = ok(
        &router,
        "DescribeClusters",
        &json!({ "ClusterName": "valued-update" }),
        case,
    )
    .await;
    for (member, expected) in [
        ("MaintenanceWindow", json!("tue:01:00-tue:02:00")),
        ("SnapshotWindow", json!("03:00-04:00")),
        ("SnapshotRetentionLimit", json!(MAX_RETENTION)),
        ("SnsTopicArn", json!("arn:aws:sns:us-west-2:123456789012:alerts")),
    ] {
        assert_eq!(
            updated["Cluster"][member], expected,
            "case {case:?}: the update must report {member} as it set it, got {updated}"
        );
        assert_eq!(
            described["Clusters"][0][member], expected,
            "case {case:?}: a describe must answer {member} from the state the update left, \
             got {described}"
        );
    }
}

/// RULE: the values these rules admit are PERSISTED and read back — a create that passes them
/// stores exactly what it was given, so the rules refuse without narrowing what a cluster may
/// carry.
#[tokio::test]
async fn the_values_the_rules_admit_are_stored_and_read_back() {
    let router = router();
    // (case, the members the create carries beyond the fixed ones)
    let rows: Vec<(&str, Value)> = vec![
        (
            "dual-stack addressing discovered over IPv6, kept 35 days",
            json!({
                "NetworkType": "dual_stack",
                "IpDiscovery": "ipv6",
                "SnapshotRetentionLimit": MAX_RETENTION,
                "MaintenanceWindow": "sat:23:00-sun:01:00",
                "SnapshotWindow": "02:00-03:00",
                "SnsTopicArn": "arn:aws:sns:us-west-2:123456789012:alerts",
            }),
        ),
        (
            "IPv6 addressing discovered over IPv6, with automatic snapshots off",
            json!({
                "NetworkType": "ipv6",
                "IpDiscovery": "ipv6",
                "SnapshotRetentionLimit": MIN_RETENTION,
                "MaintenanceWindow": "wed:22:30-thu:01:00",
                "SnapshotWindow": "06:00-07:00",
            }),
        ),
        (
            "IPv4 addressing with a valkey engine and its own family's group",
            json!({
                "NetworkType": "ipv4",
                "Engine": "valkey",
                "ParameterGroupName": "default.memorydb-valkey7",
                "SnapshotRetentionLimit": 1,
                "MaintenanceWindow": "sun:05:00-sun:06:00",
                "SnapshotWindow": "08:00-09:00",
            }),
        ),
    ];

    for (index, (case, members)) in rows.iter().enumerate() {
        let name = format!("stored-values-{index}");
        let mut request = members.clone();
        request["ClusterName"] = json!(&name);
        request["NodeType"] = json!(NODE_TYPE);
        request["ACLName"] = json!("open-access");
        request["TLSEnabled"] = json!(false);
        let created = ok(&router, "CreateCluster", &request, case).await;
        let described = ok(
            &router,
            "DescribeClusters",
            &json!({ "ClusterName": &name }),
            case,
        )
        .await;
        for (member, value) in members.as_object().expect("the row's members are an object") {
            assert_eq!(
                &created["Cluster"][member], value,
                "case {case:?}: the create must report the {member} it was given, got {created}"
            );
            assert_eq!(
                &described["Clusters"][0][member], value,
                "case {case:?}: a describe must answer {member} from the state the create \
                 left, got {described}"
            );
        }
    }
}
