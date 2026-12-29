// SPDX-License-Identifier: CC0-1.0

//! Creating a network connector and reading it back, end to end over HTTP.
//!
//! Every case drives the real wire path — an `http::Request` through the router the sibling
//! suite `git_repository_file_read` assembles, whose harness this suite shares — so the
//! `restJson1` protocol, the boundary constraint validation and the handlers all run, and
//! asserts the response BODY.
//!
//! The rules under test:
//!
//! 1. a create persists the connector it reports: `GetNetworkConnector` reports the name,
//!    the subnets, the security groups and the role the request stated, in the order it
//!    stated them, under the ARN the create minted for that name, and the tags it carried
//!    are what the tagging surface reports for that ARN;
//! 2. the status every read reports is the transition the clock owes — `CREATING` while the
//!    connector is being put in place and `ACTIVE` from then on — and a read moves nothing:
//!    two reads at one instant agree;
//! 3. a name this account already holds a connector under is the modelled
//!    `ConflictException` (HTTP 409) naming it, and it leaves the connector that is there
//!    exactly as it was;
//! 4. a name this account holds no connector under is the modelled
//!    `ResourceNotFoundException` (HTTP 404) naming it;
//! 5. an update changes the members the request states and leaves the ones it does not,
//!    and the connector reports the instant it was changed from then on — a stated list is
//!    replaced WHOLESALE rather than merged with the one stored, the latest write is what
//!    every later read reports, and the change reaches no other connector this account
//!    holds;
//! 6. a delete takes the connector away: it reports `DELETING` while it is being taken
//!    away, and from then on this account holds none under that name — every read of the
//!    name, and of the ARN the create minted, is the modelled 404, and the name can be
//!    created again;
//! 7. every one of those refusals is worded as AWS words it: the resource class, the name
//!    the request carried, quoted, and the state it reports.
//!
//! The rows differ along what the rules generalise over: the form of the name (one
//! character, hyphens, underscores, and the longest `NetworkConnectorName` allows), how
//! many subnets and security groups the create states (one, several, and the most each list
//! allows), and whether the create carries tags at all.
//!
//! Sources for the values written by hand here:
//!
//! * `smithy_query(query="operation",operation="CreateNetworkConnector,GetNetworkConnector,UpdateNetworkConnector,DeleteNetworkConnector",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")`
//!   — the `POST /network-connectors`, `GET`, `PATCH` and `DELETE
//!   /network-connectors/{NetworkConnectorName}` routes, their members and their modelled
//!   errors.
//! * `smithy_query(query="shape",shape="NetworkConnectorStatus,NetworkConnectorArn,SubnetIdList,SecurityGroupIdList")`
//!   — the status value set, the ARN pattern and the two list bounds quoted below.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::git_repository_file_read::{percent_encoded, Emulator, Reply, REGION};

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The `NetworkConnectorStatus` values a connector of this emulator passes through. Written
/// out here rather than read from the crate so a change of what a write reports is caught
/// rather than followed.
const STATUS_CREATING: &str = "CREATING";
const STATUS_ACTIVE: &str = "ACTIVE";
const STATUS_UPDATING: &str = "UPDATING";
const STATUS_DELETING: &str = "DELETING";

/// The most entries `SubnetIdList` and `SecurityGroupIdList` hold
/// (`@length(min: 1, max: 16)` and `@length(min: 1, max: 5)`).
const MAX_SUBNETS: usize = 16;
const MAX_SECURITY_GROUPS: usize = 5;

/// The longest name `NetworkConnectorName` allows (`@length(min: 1, max: 64)`).
const MAX_NAME_LENGTH: usize = 64;

/// How long a case may wait for the transition the clock owes a created connector.
/// Generous against the span itself, so a loaded or slow host does not fail a case that is
/// only waiting for a condition to hold.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks at a condition.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The IAM role a network connector runs under, within `NetworkConnectorRoleArn`'s
/// `@length(min: 20, max: 2048)` and its `^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/…$`
/// pattern.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// `count` subnet ids, each inside `SubnetId`'s `^subnet-[a-z0-9]+$` and its
/// `@length(min: 15, max: 24)`.
fn subnet_ids(count: usize) -> Vec<String> {
    subnet_ids_from(0, count)
}

/// `count` subnet ids numbered from `first`, so a case can state a list DISJOINT from the
/// one a connector already holds.
fn subnet_ids_from(first: usize, count: usize) -> Vec<String> {
    (first..first + count)
        .map(|index| format!("subnet-{index:08}"))
        .collect()
}

/// `count` security group ids, each inside `SecurityGroupId`'s `^sg-[a-z0-9]+$` and its
/// `@length(min: 11, max: 20)`.
fn security_group_ids(count: usize) -> Vec<String> {
    security_group_ids_from(0, count)
}

/// `count` security group ids numbered from `first`, the second, disjoint set an update
/// swaps in.
fn security_group_ids_from(first: usize, count: usize) -> Vec<String> {
    (first..first + count)
        .map(|index| format!("sg-{index:08}"))
        .collect()
}

/// The ARN `CreateNetworkConnector` mints for `name`, as the model's own
/// `NetworkConnectorArn` pattern describes it.
fn connector_arn(name: &str) -> String {
    format!("arn:aws:amplifygen3:{REGION}:{ACCOUNT}:network-connector/{name}")
}

/// One `CreateNetworkConnector` call: `POST /network-connectors`.
async fn create_connector(emulator: &Emulator, request: &Value) -> Reply {
    emulator
        .send_with("POST", "/network-connectors", Some(request))
        .await
}

/// One `GetNetworkConnector` call: `GET /network-connectors/{NetworkConnectorName}`.
async fn get_connector(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .send("GET", &format!("/network-connectors/{name}"))
        .await
}

/// One `ListTagsForResource` call over the connector's own ARN: `GET /tags/{resourceArn}`.
async fn list_tags(emulator: &Emulator, resource_arn: &str) -> Reply {
    emulator
        .send("GET", &format!("/tags/{}", percent_encoded(resource_arn)))
        .await
}

/// One `UpdateNetworkConnector` call: `PATCH /network-connectors/{NetworkConnectorName}`.
async fn update_connector(emulator: &Emulator, name: &str, request: &Value) -> Reply {
    emulator
        .send_with("PATCH", &format!("/network-connectors/{name}"), Some(request))
        .await
}

/// One `DeleteNetworkConnector` call: `DELETE /network-connectors/{NetworkConnectorName}`.
async fn delete_connector(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .send("DELETE", &format!("/network-connectors/{name}"))
        .await
}

/// Read the connector until it reports `status`, or fail once the deadline has passed: the
/// transition the clock owes is waited for by LOOKING AGAIN, never by sleeping out the span.
async fn read_until_status(emulator: &Emulator, case: &str, name: &str, status: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reply = get_connector(emulator, name).await;
        let body = reply.ok(case).clone();
        if body["Status"].as_str() == Some(status) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the connector never reached {status}, last read {body:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Read the connector until this account no longer holds it, or fail once the deadline has
/// passed; hands back the refusal's `message`. The transition the clock owes a deleted
/// connector is waited for by LOOKING AGAIN, never by sleeping out the span.
async fn read_until_gone(emulator: &Emulator, case: &str, name: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reply = get_connector(emulator, name).await;
        if reply.status != 200 {
            return reply.refused(case, 404, "ResourceNotFoundException");
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the connector was still held after the delete, last read {:?}",
            reply.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One create a case makes.
struct ConnectorRow {
    case: &'static str,
    name: String,
    subnets: usize,
    groups: usize,
    /// The `Tags` the create carries, if any.
    tags: Option<Value>,
}

/// The creates every round-trip case below makes: the rows differ along the form of the
/// name, the size of each list, and whether the create carries tags.
fn rows() -> Vec<ConnectorRow> {
    vec![
        ConnectorRow {
            case: "a one-character name, one of each list",
            name: "a".to_string(),
            subnets: 1,
            groups: 1,
            tags: None,
        },
        ConnectorRow {
            case: "a hyphenated name with several of each list",
            name: "vpc-access-west".to_string(),
            subnets: 3,
            groups: 2,
            tags: Some(json!({"team": "web", "cost.center": "42"})),
        },
        ConnectorRow {
            case: "an underscored name at the list bounds",
            name: "vpc_access_2".to_string(),
            subnets: MAX_SUBNETS,
            groups: MAX_SECURITY_GROUPS,
            tags: Some(json!({"edition": ""})),
        },
        ConnectorRow {
            case: "the longest name the model allows",
            name: "n".repeat(MAX_NAME_LENGTH),
            subnets: 2,
            groups: 1,
            tags: Some(json!({"team": "web"})),
        },
    ]
}

/// The `CreateNetworkConnector` request `row` sends.
fn create_request(row: &ConnectorRow) -> Value {
    let mut request = json!({
        "NetworkConnectorName": row.name,
        "SubnetIds": subnet_ids(row.subnets),
        "SecurityGroupIds": security_group_ids(row.groups),
        "NetworkConnectorRoleArn": role_arn("connector"),
    });
    if let Some(tags) = &row.tags {
        request["Tags"] = tags.clone();
    }
    request
}

/// Rules 1 and 2: a create persists the connector it reports, a read reports what the
/// create stored under the ARN it minted, and the status it reports is the transition the
/// clock owes.
#[tokio::test]
async fn a_created_network_connector_is_what_the_read_reports() {
    let emulator = Emulator::new();
    let rows = rows();

    // Every create first, so the span each connector settles in runs alongside the others
    // rather than one after another.
    for row in &rows {
        let case = row.case;
        let reply = create_connector(&emulator, &create_request(row)).await;
        let body = reply.ok(case);
        assert_eq!(
            body["Status"].as_str(),
            Some(STATUS_CREATING),
            "case {case:?}: expected the create to report {STATUS_CREATING}, got {body:?}"
        );
    }

    for row in &rows {
        let case = row.case;
        let name = row.name.as_str();
        let expected_arn = connector_arn(name);

        // Read straight after the create: the connector is there, carries what the create
        // stated, and is still in the transition the create started.
        let reply = get_connector(&emulator, name).await;
        let body = reply.ok(case).clone();
        assert_eq!(
            body["NetworkConnectorName"].as_str(),
            Some(name),
            "case {case:?}: expected the name the create stated, got {body:?}"
        );
        assert_eq!(
            body["NetworkConnectorArn"].as_str(),
            Some(expected_arn.as_str()),
            "case {case:?}: expected the ARN {expected_arn:?}, got {body:?}"
        );
        assert_eq!(
            body["SubnetIds"],
            json!(subnet_ids(row.subnets)),
            "case {case:?}: expected the subnets the create stated, in order, got {body:?}"
        );
        assert_eq!(
            body["SecurityGroupIds"],
            json!(security_group_ids(row.groups)),
            "case {case:?}: expected the security groups the create stated, in order, got \
             {body:?}"
        );
        assert_eq!(
            body["NetworkConnectorRoleArn"].as_str(),
            Some(role_arn("connector").as_str()),
            "case {case:?}: expected the role the create stated, got {body:?}"
        );
        assert!(
            body["CreatedAt"].is_number(),
            "case {case:?}: expected the instant the connector was created, got {body:?}"
        );
        assert_eq!(
            body["UpdatedAt"], body["CreatedAt"],
            "case {case:?}: nothing has changed the connector, so the create is the last \
             write it reports, got {body:?}"
        );
        assert!(
            body["StatusReason"].is_null(),
            "case {case:?}: a connector in no failed status reports no reason, got {body:?}"
        );
        assert_eq!(
            body["Status"].as_str(),
            Some(STATUS_CREATING),
            "case {case:?}: expected {STATUS_CREATING} while the connector is being put in \
             place, got {body:?}"
        );

        // A read moves nothing: the next caller sees the same connector.
        let again = get_connector(&emulator, name).await;
        assert_eq!(
            again.ok(case),
            &body,
            "case {case:?}: two reads at one instant must agree, got {:?}",
            again.body
        );

        // The tags the create carried are what the tagging surface reports for the ARN the
        // create minted; a create that carried none reports the required member empty.
        let expected_tags = row
            .tags
            .clone()
            .unwrap_or_else(|| json!({}));
        let tags = list_tags(&emulator, &expected_arn).await;
        assert_eq!(
            tags.ok(case)["Tags"],
            expected_tags,
            "case {case:?}: expected the tags the create stored, got {:?}",
            tags.body
        );
    }

    // The transition the clock owes: every connector reports ACTIVE once the span putting
    // it in place has passed, and still reports everything the create stored.
    for row in &rows {
        let case = row.case;
        let body = read_until_status(&emulator, case, &row.name, STATUS_ACTIVE).await;
        assert_eq!(
            body["SubnetIds"],
            json!(subnet_ids(row.subnets)),
            "case {case:?}: a settled connector still reports what the create stored, got \
             {body:?}"
        );
    }
}

/// Rule 3: a second create for a name this account already holds a connector under is the
/// modelled 409, and the connector that is there is untouched.
#[tokio::test]
async fn a_name_already_in_use_is_refused() {
    let emulator = Emulator::new();
    let row = ConnectorRow {
        case: "the first create",
        name: "vpc-access".to_string(),
        subnets: 2,
        groups: 1,
        tags: Some(json!({"team": "web"})),
    };
    create_connector(&emulator, &create_request(&row))
        .await
        .ok(row.case);

    // Rows differ along how much the second create differs from the first: the same
    // request again, and one stating other subnets, groups and role.
    let repeats = [
        ("the same request again", create_request(&row)),
        (
            "a different request under the same name",
            json!({
                "NetworkConnectorName": row.name,
                "SubnetIds": subnet_ids(MAX_SUBNETS),
                "SecurityGroupIds": security_group_ids(MAX_SECURITY_GROUPS),
                "NetworkConnectorRoleArn": role_arn("other"),
            }),
        ),
    ];
    for (case, request) in &repeats {
        let reply = create_connector(&emulator, request).await;
        let message = reply.refused(case, 409, "ConflictException");
        assert!(
            message.contains(row.name.as_str()),
            "case {case:?}: expected the refusal to name {:?}, got {message:?}",
            row.name
        );

        // The connector that is there still carries what its own create stated.
        let body = get_connector(&emulator, &row.name).await.ok(case).clone();
        assert_eq!(
            body["SubnetIds"],
            json!(subnet_ids(row.subnets)),
            "case {case:?}: a refused create must leave the connector as it was, got {body:?}"
        );
        assert_eq!(
            body["NetworkConnectorRoleArn"].as_str(),
            Some(role_arn("connector").as_str()),
            "case {case:?}: a refused create must leave the connector as it was, got {body:?}"
        );
    }
}

/// Rule 4: a name this account holds no connector under is the modelled 404 naming it.
#[tokio::test]
async fn a_name_holding_no_connector_is_the_modelled_404() {
    let emulator = Emulator::new();
    create_connector(
        &emulator,
        &create_request(&ConnectorRow {
            case: "the connector that is there",
            name: "present".to_string(),
            subnets: 1,
            groups: 1,
            tags: None,
        }),
    )
    .await
    .ok("the connector that is there");

    // Rows differ along HOW the name resolves to nothing: never created, a name differing
    // only in case, and the longest name the model allows.
    let rows = [
        ("a name never created", "absent".to_string()),
        ("a name differing only in case", "PRESENT".to_string()),
        (
            "the longest name the model allows",
            "z".repeat(MAX_NAME_LENGTH),
        ),
    ];
    for (case, name) in &rows {
        let reply = get_connector(&emulator, name).await;
        let message = reply.refused(case, 404, "ResourceNotFoundException");
        assert!(
            message.contains(name.as_str()),
            "case {case:?}: expected the refusal to name {name:?}, got {message:?}"
        );
    }

    // The connector that IS there is unaffected by every refusal above.
    let reply = get_connector(&emulator, "present").await;
    assert_eq!(
        reply.ok("the connector that is there")["NetworkConnectorArn"].as_str(),
        Some(connector_arn("present").as_str()),
        "case the connector that is there: expected its own ARN, got {:?}",
        reply.body
    );
}

/// Create one plain connector named `name`: two subnets, one security group, no tags.
async fn create_named(emulator: &Emulator, case: &str, name: &str) {
    let request = json!({
        "NetworkConnectorName": name,
        "SubnetIds": subnet_ids(2),
        "SecurityGroupIds": security_group_ids(1),
        "NetworkConnectorRoleArn": role_arn("connector"),
    });
    create_connector(emulator, &request).await.ok(case);
}

/// Rule 5: an update changes the members the request states, leaves the ones it does not,
/// and the connector reports the instant it was changed from then on.
///
/// The rows differ along which of the three optional members the request states, which is
/// what the rule generalises over.
#[tokio::test]
async fn an_update_changes_only_the_members_it_states() {
    let emulator = Emulator::new();
    let other_subnets = subnet_ids(MAX_SUBNETS);
    let other_groups = security_group_ids(MAX_SECURITY_GROUPS);
    let other_role = role_arn("other");
    let rows = [
        ("an update stating nothing at all", json!({})),
        (
            "an update stating only the subnets",
            json!({ "SubnetIds": other_subnets }),
        ),
        (
            "an update stating only the security groups",
            json!({ "SecurityGroupIds": other_groups }),
        ),
        (
            "an update stating only the role",
            json!({ "NetworkConnectorRoleArn": other_role }),
        ),
        (
            "an update stating every member at once",
            json!({
                "SubnetIds": other_subnets,
                "SecurityGroupIds": other_groups,
                "NetworkConnectorRoleArn": other_role,
            }),
        ),
    ];

    for (index, (case, patch)) in rows.iter().enumerate() {
        let name = format!("connector-{index}");
        create_named(&emulator, case, &name).await;
        let created = get_connector(&emulator, &name).await.ok(case).clone();

        // What the connector carries afterwards: the member the patch states, or the one the
        // create stored where it states none.
        let expected_subnets = patch
            .get("SubnetIds")
            .cloned()
            .unwrap_or_else(|| created["SubnetIds"].clone());
        let expected_groups = patch
            .get("SecurityGroupIds")
            .cloned()
            .unwrap_or_else(|| created["SecurityGroupIds"].clone());
        let expected_role = patch
            .get("NetworkConnectorRoleArn")
            .cloned()
            .unwrap_or_else(|| created["NetworkConnectorRoleArn"].clone());

        let reply = update_connector(&emulator, &name, patch).await;
        assert_eq!(
            reply.ok(case)["Status"].as_str(),
            Some(STATUS_UPDATING),
            "case {case:?}: expected the update to report {STATUS_UPDATING}, got {:?}",
            reply.body
        );

        let body = get_connector(&emulator, &name).await.ok(case).clone();
        assert_eq!(
            body["SubnetIds"], expected_subnets,
            "case {case:?}: expected {expected_subnets:?}, got {body:?}"
        );
        assert_eq!(
            body["SecurityGroupIds"], expected_groups,
            "case {case:?}: expected {expected_groups:?}, got {body:?}"
        );
        assert_eq!(
            body["NetworkConnectorRoleArn"], expected_role,
            "case {case:?}: expected {expected_role:?}, got {body:?}"
        );
        assert_eq!(
            body["CreatedAt"], created["CreatedAt"],
            "case {case:?}: an update changes the one connector, so it keeps the instant it \
             was created at, got {body:?}"
        );
        assert_eq!(
            body["Status"].as_str(),
            Some(STATUS_UPDATING),
            "case {case:?}: expected {STATUS_UPDATING} while the change is being applied, got \
             {body:?}"
        );

        // The connector reports when it was last written, and an update never moves that
        // instant backwards.
        let updated_at = body["UpdatedAt"].as_f64();
        let created_at = body["CreatedAt"].as_f64();
        assert!(
            updated_at.is_some(),
            "case {case:?}: a connector reports the instant it was last written, got {body:?}"
        );
        assert!(
            updated_at >= created_at && updated_at >= created["UpdatedAt"].as_f64(),
            "case {case:?}: the instant of the last write cannot precede the one before it, \
             got {body:?} after {created:?}"
        );

        // Once the change has settled the connector is in place again, and still reports
        // when it was last changed.
        let settled = read_until_status(&emulator, case, &name, STATUS_ACTIVE).await;
        assert_eq!(
            settled["UpdatedAt"], body["UpdatedAt"],
            "case {case:?}: a settled connector still reports when it was changed, got \
             {settled:?}"
        );
        assert_eq!(
            settled["SubnetIds"], expected_subnets,
            "case {case:?}: a settled connector still reports what the update stated, got \
             {settled:?}"
        );
    }
}

/// Rule 6: a delete takes the connector away — it reports `DELETING` while it is being
/// taken away, and from then on this account holds none under that name: the name, and the
/// ARN the create minted, both resolve to nothing, and the name can be created again.
///
/// The rows differ along what the rule generalises over: the state the connector is in when
/// the delete reaches it, and whether it carries tags.
#[tokio::test]
async fn a_delete_takes_the_connector_away() {
    let emulator = Emulator::new();
    // Rows: the name, whether the case waits for the connector to be in place first, and
    // the tags its create carried.
    let rows: [(&str, &str, bool, Option<Value>); 3] = [
        (
            "a delete while the connector is still being put in place",
            "fresh",
            false,
            None,
        ),
        (
            "a delete of a connector that is in place",
            "settled",
            true,
            Some(json!({"team": "web"})),
        ),
        (
            "a delete of a connector at the list bounds",
            "at_bounds",
            false,
            Some(json!({"edition": "pro"})),
        ),
    ];

    for (case, name, wait_for_active, tags) in rows {
        let row = ConnectorRow {
            case,
            name: name.to_string(),
            subnets: MAX_SUBNETS,
            groups: MAX_SECURITY_GROUPS,
            tags: tags.clone(),
        };
        create_connector(&emulator, &create_request(&row)).await.ok(case);
        if wait_for_active {
            read_until_status(&emulator, case, name, STATUS_ACTIVE).await;
        }

        let reply = delete_connector(&emulator, name).await;
        assert_eq!(
            reply.ok(case)["Status"].as_str(),
            Some(STATUS_DELETING),
            "case {case:?}: expected the delete to report {STATUS_DELETING}, got {:?}",
            reply.body
        );

        // While it is being taken away the connector is still held, and says so.
        let body = get_connector(&emulator, name).await.ok(case).clone();
        assert_eq!(
            body["Status"].as_str(),
            Some(STATUS_DELETING),
            "case {case:?}: expected {STATUS_DELETING} while the connector is being taken \
             away, got {body:?}"
        );

        // `@idempotent`: a repeat of the delete is a retry of the one request, so it answers
        // the deletion already under way rather than refusing or restarting it.
        let repeat = delete_connector(&emulator, name).await;
        assert_eq!(
            repeat.ok(case)["Status"].as_str(),
            Some(STATUS_DELETING),
            "case {case:?}: expected a repeated delete to report {STATUS_DELETING}, got {:?}",
            repeat.body
        );

        // The transition the clock owes: the connector stops being held, and every read of
        // its name is the modelled 404 worded as AWS words it.
        let message = read_until_gone(&emulator, case, name).await;
        let expected = format!("Network connector '{name}' not found");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // The ARN the create minted resolves to nothing too: a deleted connector carries no
        // tags for the tagging surface to report.
        let tags_reply = list_tags(&emulator, &connector_arn(name)).await;
        tags_reply.refused(case, 404, "ResourceNotFoundException");

        // The name is free again: a create under it is accepted and reports a connector
        // being put in place, not the conflict of the one that was deleted.
        let again = create_connector(&emulator, &create_request(&row)).await;
        assert_eq!(
            again.ok(case)["Status"].as_str(),
            Some(STATUS_CREATING),
            "case {case:?}: expected the name to be free again, got {:?}",
            again.body
        );
    }
}

/// Rules 4 and 7: a write addressing a name this account holds no connector under is the
/// modelled 404 naming it, worded exactly as AWS words it; and a create for a name it does
/// hold one under is the modelled 409, worded the same way.
///
/// The rows differ along the form of the name and along which call reaches it, which is
/// what the rule generalises over.
#[tokio::test]
async fn a_refusal_is_worded_as_aws_words_it() {
    let emulator = Emulator::new();
    // Rows differ along the form of the name: one character, hyphens, underscores and the
    // longest `NetworkConnectorName` allows (`@length(min: 1, max: 64)`).
    let names = [
        "a".to_string(),
        "vpc-access-west".to_string(),
        "vpc_access_2".to_string(),
        "n".repeat(MAX_NAME_LENGTH),
    ];

    for name in &names {
        let case = format!("the name {name:?}");
        let case = case.as_str();
        let expected_not_found = format!("Network connector '{name}' not found");

        // Every call addressing a name nothing is held under reports it was not found.
        let reads = [
            ("a read", get_connector(&emulator, name).await),
            (
                "an update",
                update_connector(&emulator, name, &json!({ "SubnetIds": subnet_ids(1) })).await,
            ),
            ("a delete", delete_connector(&emulator, name).await),
        ];
        for (call, reply) in reads {
            let message = reply.refused(case, 404, "ResourceNotFoundException");
            assert_eq!(
                message, expected_not_found,
                "case {case:?} on {call}: expected {expected_not_found:?}, got {message:?}"
            );
        }

        // The same name, now held: a second create for it reports the conflict, worded the
        // same way.
        create_named(&emulator, case, name).await;
        let reply = create_connector(
            &emulator,
            &create_request(&ConnectorRow {
                case: "the second create",
                name: name.clone(),
                subnets: 1,
                groups: 1,
                tags: None,
            }),
        )
        .await;
        let message = reply.refused(case, 409, "ConflictException");
        let expected_conflict = format!("Network connector '{name}' already exists");
        assert_eq!(
            message, expected_conflict,
            "case {case:?}: expected {expected_conflict:?}, got {message:?}"
        );
    }
}

/// Rule 6, at the write that reaches a connector on its way out: a change to a connector a
/// delete is already taking away conflicts with the state it is in, and does not resurrect
/// it.
#[tokio::test]
async fn an_update_of_a_connector_being_deleted_is_refused() {
    let emulator = Emulator::new();
    let case = "an update of a connector being deleted";
    let name = "leaving";
    create_named(&emulator, case, name).await;
    delete_connector(&emulator, name).await.ok(case);

    let reply = update_connector(&emulator, name, &json!({ "SubnetIds": subnet_ids(1) })).await;
    let message = reply.refused(case, 409, "ConflictException");
    let expected = format!("Network connector '{name}' is being deleted");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );

    // The refused update left the deletion exactly where it was: the connector still goes
    // away.
    let message = read_until_gone(&emulator, case, name).await;
    let expected = format!("Network connector '{name}' not found");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// One replacement case: what the create stores, the change the update states, and what the
/// connector carries afterwards.
struct ReplacementRow {
    case: &'static str,
    stored_subnets: Vec<String>,
    stored_groups: Vec<String>,
    /// The `UpdateNetworkConnector` request body.
    patch: Value,
    expected_subnets: Vec<String>,
    expected_groups: Vec<String>,
}

/// The replacement cases: the rows differ along which list the update states and along how
/// the stated list relates to the stored one — as many ids swapped for others, shrunk to the
/// fewest the list holds, grown to the most it holds, the stored ids restated in another
/// order, and a list overlapping the stored one, which is where a merge would show.
fn replacement_rows() -> Vec<ReplacementRow> {
    let two_groups = security_group_ids(2);
    let two_other_groups = security_group_ids_from(20, 2);
    let most_groups = security_group_ids(MAX_SECURITY_GROUPS);
    let one_other_group = security_group_ids_from(30, 1);
    let three_subnets = subnet_ids(3);
    let reordered_subnets: Vec<String> = three_subnets.iter().rev().cloned().collect();
    let one_subnet = subnet_ids(1);
    let most_other_subnets = subnet_ids_from(40, MAX_SUBNETS);
    let overlapping_subnets = vec![three_subnets[1].clone(), subnet_ids_from(70, 1)[0].clone()];

    vec![
        ReplacementRow {
            case: "as many security groups swapped for others",
            stored_subnets: three_subnets.clone(),
            stored_groups: two_groups.clone(),
            patch: json!({ "SecurityGroupIds": two_other_groups.clone() }),
            expected_subnets: three_subnets.clone(),
            expected_groups: two_other_groups,
        },
        ReplacementRow {
            case: "the security groups shrunk to the fewest the list holds",
            stored_subnets: three_subnets.clone(),
            stored_groups: most_groups.clone(),
            patch: json!({ "SecurityGroupIds": one_other_group.clone() }),
            expected_subnets: three_subnets.clone(),
            expected_groups: one_other_group.clone(),
        },
        ReplacementRow {
            case: "the security groups grown to the most the list holds",
            stored_subnets: three_subnets.clone(),
            // The same single id the row above states, here as the one the create stores.
            stored_groups: one_other_group.clone(),
            patch: json!({ "SecurityGroupIds": most_groups.clone() }),
            expected_subnets: three_subnets.clone(),
            expected_groups: most_groups,
        },
        ReplacementRow {
            case: "the stored subnets restated in the opposite order",
            stored_subnets: three_subnets.clone(),
            stored_groups: two_groups.clone(),
            patch: json!({ "SubnetIds": reordered_subnets.clone() }),
            expected_subnets: reordered_subnets,
            expected_groups: two_groups.clone(),
        },
        ReplacementRow {
            case: "the subnets grown to the most the list holds",
            stored_subnets: one_subnet,
            stored_groups: two_groups.clone(),
            patch: json!({ "SubnetIds": most_other_subnets.clone() }),
            expected_subnets: most_other_subnets,
            expected_groups: two_groups.clone(),
        },
        ReplacementRow {
            case: "subnets overlapping the ones stored",
            stored_subnets: three_subnets,
            stored_groups: two_groups.clone(),
            patch: json!({ "SubnetIds": overlapping_subnets.clone() }),
            expected_subnets: overlapping_subnets,
            expected_groups: two_groups,
        },
    ]
}

/// Rule 5, at the shape of the change a stated list makes: a list the update states REPLACES
/// the stored one whole — the connector carries exactly the ids that request stated, in the
/// order it stated them, never a union or an intersection with what it held — and the list
/// the update leaves out is untouched.
#[tokio::test]
async fn an_update_replaces_a_stated_list_rather_than_merging_it() {
    let emulator = Emulator::new();
    for (index, row) in replacement_rows().iter().enumerate() {
        let case = row.case;
        let name = format!("replaced-{index}");
        let request = json!({
            "NetworkConnectorName": name,
            "SubnetIds": row.stored_subnets,
            "SecurityGroupIds": row.stored_groups,
            "NetworkConnectorRoleArn": role_arn("connector"),
        });
        create_connector(&emulator, &request).await.ok(case);

        let reply = update_connector(&emulator, &name, &row.patch).await;
        assert_eq!(
            reply.ok(case)["Status"].as_str(),
            Some(STATUS_UPDATING),
            "case {case:?}: expected the update to report {STATUS_UPDATING}, got {:?}",
            reply.body
        );

        let body = get_connector(&emulator, &name).await.ok(case).clone();
        assert_eq!(
            body["SubnetIds"],
            json!(row.expected_subnets),
            "case {case:?}: expected exactly {:?}, got {body:?}",
            row.expected_subnets
        );
        assert_eq!(
            body["SecurityGroupIds"],
            json!(row.expected_groups),
            "case {case:?}: expected exactly {:?}, got {body:?}",
            row.expected_groups
        );
        assert_eq!(
            body["NetworkConnectorArn"].as_str(),
            Some(connector_arn(&name).as_str()),
            "case {case:?}: an update changes no connector's identity, got {body:?}"
        );

        // The replacement is what the connector carries once the change has settled too, not
        // only while it is being applied.
        let settled = read_until_status(&emulator, case, &name, STATUS_ACTIVE).await;
        assert_eq!(
            settled["SubnetIds"],
            json!(row.expected_subnets),
            "case {case:?}: a settled connector still reports exactly {:?}, got {settled:?}",
            row.expected_subnets
        );
        assert_eq!(
            settled["SecurityGroupIds"],
            json!(row.expected_groups),
            "case {case:?}: a settled connector still reports exactly {:?}, got {settled:?}",
            row.expected_groups
        );
    }
}

/// Rule 5, over a SEQUENCE of updates: the latest write is what every later read reports, and
/// the instant the connector was last changed at never moves backwards.
///
/// The rows differ along which members each successive update states, which is what makes the
/// last write the one that decides every member.
#[tokio::test]
async fn the_latest_update_is_what_every_later_read_reports() {
    let emulator = Emulator::new();
    let case = "three updates in a row";
    let name = "changed-again";
    create_named(&emulator, case, name).await;
    let created = read_until_status(&emulator, case, name, STATUS_ACTIVE).await;
    let mut written_before = created["UpdatedAt"].as_f64();

    let patches = [
        json!({ "SubnetIds": subnet_ids_from(10, 4) }),
        json!({ "SecurityGroupIds": security_group_ids_from(50, MAX_SECURITY_GROUPS) }),
        json!({
            "SubnetIds": subnet_ids_from(60, 1),
            "SecurityGroupIds": security_group_ids_from(60, 1),
            "NetworkConnectorRoleArn": role_arn("the-latest-role"),
        }),
    ];

    for (step, patch) in patches.iter().enumerate() {
        let case = format!("{case}, update {step}");
        let case = case.as_str();
        let reply = update_connector(&emulator, name, patch).await;
        assert_eq!(
            reply.ok(case)["Status"].as_str(),
            Some(STATUS_UPDATING),
            "case {case:?}: expected the update to report {STATUS_UPDATING}, got {:?}",
            reply.body
        );

        // Once the change has settled, every member this update stated is what the read
        // reports, and the connector is in place again.
        let settled = read_until_status(&emulator, case, name, STATUS_ACTIVE).await;
        for (member, stated) in patch.as_object().expect("the patch is an object") {
            assert_eq!(
                settled[member], *stated,
                "case {case:?}: expected {member} to be {stated:?}, got {settled:?}"
            );
        }
        assert_eq!(
            settled["CreatedAt"], created["CreatedAt"],
            "case {case:?}: an update changes the one connector, so it keeps the instant it \
             was created at, got {settled:?}"
        );
        assert_eq!(
            settled["NetworkConnectorArn"], created["NetworkConnectorArn"],
            "case {case:?}: an update changes no connector's ARN, got {settled:?}"
        );

        let written_at = settled["UpdatedAt"].as_f64();
        assert!(
            written_at.is_some() && written_at >= written_before,
            "case {case:?}: the instant of the latest write cannot precede the one before it, \
             got {written_at:?} after {written_before:?}"
        );
        written_before = written_at;
    }

    // The members the earlier updates stated and the last one restated are the LAST ones
    // stated: nothing the connector reports comes from a superseded write.
    let body = get_connector(&emulator, name).await.ok(case).clone();
    assert_eq!(
        body["SubnetIds"],
        json!(subnet_ids_from(60, 1)),
        "case {case:?}: expected the subnets the last update stated, got {body:?}"
    );
    assert_eq!(
        body["SecurityGroupIds"],
        json!(security_group_ids_from(60, 1)),
        "case {case:?}: expected the security groups the last update stated, got {body:?}"
    );
    assert_eq!(
        body["NetworkConnectorRoleArn"].as_str(),
        Some(role_arn("the-latest-role").as_str()),
        "case {case:?}: expected the role the last update stated, got {body:?}"
    );
}

/// Rule 5, at its REACH: an update addresses ONE connector, so every other connector this
/// account holds is left exactly as it was, and the addressed connector keeps its name, its
/// ARN, the instant it was created at and the tags it carries.
#[tokio::test]
async fn an_update_touches_only_the_connector_it_addresses() {
    let emulator = Emulator::new();
    let case = "one of three connectors updated";
    let names = ["first", "second-is-updated", "third"];
    for name in names {
        let request = json!({
            "NetworkConnectorName": name,
            "SubnetIds": subnet_ids(2),
            "SecurityGroupIds": security_group_ids(1),
            "NetworkConnectorRoleArn": role_arn(name),
            "Tags": { "connector": name },
        });
        create_connector(&emulator, &request).await.ok(case);
    }

    // Compare two SETTLED states, so the comparison is between what the connectors carry
    // rather than against a transition the clock still owes.
    let mut before: Vec<Value> = Vec::new();
    for name in names {
        before.push(read_until_status(&emulator, case, name, STATUS_ACTIVE).await);
    }

    let updated_name = names[1];
    let patch = json!({ "SecurityGroupIds": security_group_ids_from(80, MAX_SECURITY_GROUPS) });
    update_connector(&emulator, updated_name, &patch)
        .await
        .ok(case);

    for (index, name) in names.iter().enumerate() {
        let tags = list_tags(&emulator, &connector_arn(name)).await;
        assert_eq!(
            tags.ok(case)["Tags"],
            json!({ "connector": name }),
            "case {case:?}: an update changes no connector's tags, got {:?} for {name:?}",
            tags.body
        );
        if name == &updated_name {
            continue;
        }
        let body = get_connector(&emulator, name).await.ok(case).clone();
        assert_eq!(
            body, before[index],
            "case {case:?}: expected {name:?} to be exactly what it was, got {body:?}"
        );
    }

    let settled = read_until_status(&emulator, case, updated_name, STATUS_ACTIVE).await;
    let was = &before[1];
    assert_eq!(
        settled["SecurityGroupIds"], patch["SecurityGroupIds"],
        "case {case:?}: expected the security groups the update stated, got {settled:?}"
    );
    for member in [
        "NetworkConnectorName",
        "NetworkConnectorArn",
        "CreatedAt",
        "SubnetIds",
        "NetworkConnectorRoleArn",
    ] {
        assert_eq!(
            settled[member], was[member],
            "case {case:?}: the update stated no {member}, so it is unchanged, got {settled:?} \
             after {was:?}"
        );
    }
}
