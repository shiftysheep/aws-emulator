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
//!    `ResourceNotFoundException` (HTTP 404) naming it.
//!
//! The rows differ along what the rules generalise over: the form of the name (one
//! character, hyphens, underscores, and the longest `NetworkConnectorName` allows), how
//! many subnets and security groups the create states (one, several, and the most each list
//! allows), and whether the create carries tags at all.
//!
//! Sources for the values written by hand here:
//!
//! * `smithy_query(query="operation",operation="CreateNetworkConnector,GetNetworkConnector",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")`
//!   — the `POST /network-connectors` and `GET /network-connectors/{NetworkConnectorName}`
//!   routes, their members and their modelled errors.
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
    (0..count).map(|index| format!("subnet-{index:08}")).collect()
}

/// `count` security group ids, each inside `SecurityGroupId`'s `^sg-[a-z0-9]+$` and its
/// `@length(min: 11, max: 20)`.
fn security_group_ids(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("sg-{index:08}")).collect()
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
        assert!(
            body["UpdatedAt"].is_null(),
            "case {case:?}: nothing has changed the connector, so it reports no update \
             instant, got {body:?}"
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
