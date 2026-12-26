// SPDX-License-Identifier: CC0-1.0

//! Which Capacity Reservations a Resource Groups static membership really admits, across the
//! two services such a membership spans.
//!
//! RULE: a resource group reports a resource as grouped only where the service that OWNS that
//! resource holds it, so a `GroupResources` request naming a Capacity Reservation ARN is
//! resolved against Amazon EC2 — which owns reservations — before any membership is recorded.
//! An ARN that service holds a reservation under is grouped and read back from the group's own
//! membership listing; an ARN it holds none under is reported per resource rather than
//! refusing the whole call: HTTP 200, the ARN left out of `Succeeded`, and one `Failed` entry
//! carrying that ARN, the `ErrorCode` `ResourceGroupsValidationException` and the message
//! `Capacity Reservation ARN '<the requested ARN>' is not valid`.
//!
//! This suite lives beside the router because the group is Resource Groups' resource and the
//! reservation is Amazon EC2's: every reservation below is minted through EC2's own
//! `CreateCapacityReservation` and every group through Resource Groups' own `CreateGroup`, on
//! the SAME engine the assembled emulator mounts both on, so what the grouping resolves is the
//! record EC2 persisted rather than a copy.
//!
//! The rows differ along what the rule generalises over: a reservation the account holds and a
//! second one of another instance type, an id of the form Amazon EC2 issues that the account
//! holds nothing under, the same held reservation addressed in another Region and under another
//! account, and an id outside the form Amazon EC2 issues — plus one request that mixes a held
//! reservation with ARNs of each refused kind, which is answered rather than refused.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, query};

/// The Region every request below is signed for, and so the Region the reservations and the
/// groups live in.
const REGION: &str = "us-west-2";

/// The Availability Zone every reservation below is taken in — the Region's first.
const ZONE: &str = "us-west-2a";

/// The EC2 API version an ec2Query request names beside its action, from that service's model.
const EC2_API_VERSION: &str = "2016-11-15";

/// The member of the modelled `CapacityReservationInstancePlatform` catalog a Linux
/// reservation names (`smithy_query(query="shape",shape="CapacityReservationInstancePlatform")`).
const LINUX: &str = "Linux/UNIX";

/// The URIs the model binds the Resource Groups operations this suite drives to
/// (`smithy_query(query="operation",operation="CreateGroup,GroupResources,ListGroupResources")`).
const CREATE_GROUP: &str = "/groups";
const GROUP_RESOURCES: &str = "/group-resources";
const LIST: &str = "/list-group-resources";

/// The service configuration type that makes a group a pool of Capacity Reservations, one of
/// the group types `GroupResources` serves
/// (`smithy_query(query="doc",shape="GroupResources")`).
const POOL_CONFIGURATION: &str = "AWS::EC2::CapacityReservationPool";

/// The `FailedResource$ErrorCode` reported for an ARN that addresses a resource class but names
/// no resource of it. Fixed text for that class.
const VALIDATION_CODE: &str = "ResourceGroupsValidationException";

/// The whole emulator over one engine, exactly as the binary assembles it, so which service
/// claims each call is decided by the production mount.
fn router() -> MultiServiceRouter {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(engine);
    // Signature verification is the front door's concern: the `Authorization` header below is
    // what routes a request and tells a handler its Region.
    router.set_request_authentication(false);
    router
}

/// One Resource Groups call over its restJson1 wire, as its status and parsed body.
async fn resource_groups(router: &MultiServiceRouter, path: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", format!("resource-groups.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            crate::query_wire::authorization("resource-groups", REGION),
        )
        .header("content-type", "application/json")
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Resource Groups call that must answer the modelled 200.
async fn resource_groups_ok(
    router: &MultiServiceRouter,
    case: &str,
    path: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = resource_groups(router, path, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from POST {path}, got {status} with {parsed}"
    );
    parsed
}

/// One Capacity Reservation taken through Amazon EC2's own `CreateCapacityReservation`,
/// answering the ARN that service minted for it — so every ARN this suite groups as a held
/// reservation is one the owning service really holds.
async fn reservation(router: &MultiServiceRouter, case: &str, instance_type: &str) -> String {
    let (status, body) = query(
        router,
        "ec2",
        REGION,
        EC2_API_VERSION,
        "CreateCapacityReservation",
        &[
            ("InstanceType", instance_type),
            ("InstancePlatform", LINUX),
            ("InstanceCount", "1"),
            ("AvailabilityZone", ZONE),
            ("EndDateType", "unlimited"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCapacityReservation must answer 200, got {status} with {body}"
    );
    element(&body, "capacityReservationArn")
}

/// A Capacity Reservation pool group of `name`, created through Resource Groups' own
/// `CreateGroup`, answering the ARN that service minted for it.
async fn pool_group(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = resource_groups_ok(
        router,
        case,
        CREATE_GROUP,
        &json!({ "Name": name, "Configuration": [{ "Type": POOL_CONFIGURATION }] }),
    )
    .await;
    created["Group"]["GroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create must report the group's ARN"))
        .to_string()
}

/// The `Succeeded` ARNs of one answer, in the order it carries them.
fn succeeded(case: &str, answered: &Value) -> Vec<String> {
    answered["Succeeded"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Succeeded list, got {answered}"))
        .iter()
        .map(|arn| {
            arn.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an ARN, got {arn}"))
                .to_string()
        })
        .collect()
}

/// The `Failed` reports of one answer as `(ResourceArn, ErrorCode, ErrorMessage)`, in the order
/// it carries them.
fn failed(case: &str, answered: &Value) -> Vec<(String, String, String)> {
    answered["Failed"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Failed list, got {answered}"))
        .iter()
        .map(|report| {
            let field = |name: &str| {
                report[name]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a {name} on every Failed entry, got {report}")
                    })
                    .to_string()
            };
            (field("ResourceArn"), field("ErrorCode"), field("ErrorMessage"))
        })
        .collect()
}

/// The one `Failed` report expected for an ARN the account holds no reservation under.
fn not_valid(resource_arn: &str) -> (String, String, String) {
    (
        resource_arn.to_string(),
        VALIDATION_CODE.to_string(),
        format!("Capacity Reservation ARN '{resource_arn}' is not valid"),
    )
}

/// The ARNs the group `group` holds, as its own membership listing reports them, in ARN order.
async fn members(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let listed = resource_groups_ok(router, case, LIST, &json!({ "Group": group })).await;
    let mut held: Vec<String> = listed["Resources"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Resources list, got {listed}"))
        .iter()
        .filter_map(|item| item["Identifier"]["ResourceArn"].as_str())
        .map(str::to_string)
        .collect();
    held.sort();
    held
}

/// One row: what the ARN names, and whether the account holds a reservation under it.
struct Row {
    case: &'static str,
    resource_arn: String,
    held: bool,
}

/// The rule, row by row: a pool group records a membership for a Capacity Reservation ARN only
/// where Amazon EC2 holds the reservation it addresses, and reports every other ARN per
/// resource under the validation code and wording of that class.
#[tokio::test]
async fn a_pool_groups_membership_is_the_reservations_the_account_holds() {
    let router = router();
    let setup = "setup";
    let held = reservation(&router, setup, "m5.large").await;
    let other_held = reservation(&router, setup, "m5.xlarge").await;

    // Each refused ARN is derived from an ARN the account really holds, so a row differs from
    // the held one in exactly the part the rule turns on and nothing else.
    let unknown_id = held.replace(
        held.rsplit('/').next().expect("the ARN carries an id"),
        "cr-0eeeeeeeeeeeeeeee",
    );
    let other_region = held.replace(REGION, "us-east-1");
    let other_account = held.replace(engine::emulator_account_id(), "111111111111");
    let malformed_id = held.replace(
        held.rsplit('/').next().expect("the ARN carries an id"),
        "cr-notahexidatall",
    );

    let rows = [
        Row {
            case: "a reservation the account holds",
            resource_arn: held.clone(),
            held: true,
        },
        Row {
            case: "a second reservation of another instance type",
            resource_arn: other_held.clone(),
            held: true,
        },
        Row {
            case: "an id of the issued form the account holds nothing under",
            resource_arn: unknown_id.clone(),
            held: false,
        },
        Row {
            case: "the held reservation addressed in another Region",
            resource_arn: other_region.clone(),
            held: false,
        },
        Row {
            case: "the held reservation addressed under another account",
            resource_arn: other_account.clone(),
            held: false,
        },
        Row {
            case: "an id outside the form Amazon EC2 issues",
            resource_arn: malformed_id.clone(),
            held: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // One group per row, so no row's outcome depends on another's membership.
        let group = pool_group(&router, case, &format!("reservation-pool-{index}")).await;
        let answered = resource_groups_ok(
            &router,
            case,
            GROUP_RESOURCES,
            &json!({ "Group": group, "ResourceArns": [row.resource_arn] }),
        )
        .await;
        let expected_succeeded = if row.held {
            vec![row.resource_arn.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(
            succeeded(case, &answered),
            expected_succeeded,
            "case {case:?}: expected Succeeded to be {expected_succeeded:?}, got {answered}",
        );
        let expected_failed = if row.held {
            Vec::new()
        } else {
            vec![not_valid(&row.resource_arn)]
        };
        assert_eq!(
            failed(case, &answered),
            expected_failed,
            "case {case:?}: expected Failed to be {expected_failed:?}, got {answered}",
        );
        // The round trip: what the group HOLDS is read back through its own listing, so a
        // reported grouping is backed by the membership it left and a reported failure by none.
        let held_now = members(&router, case, &group).await;
        assert_eq!(
            held_now, expected_succeeded,
            "case {case:?}: expected the group to hold {expected_succeeded:?}, got {held_now:?}",
        );
    }
}

/// One request carrying a held reservation beside an ARN of each refused kind is ANSWERED: the
/// held one is grouped and each other is reported, in the order the request named them.
#[tokio::test]
async fn one_request_groups_what_is_held_and_reports_the_rest() {
    let router = router();
    let case = "a request mixing a held reservation with unheld ARNs";
    let held = reservation(&router, case, "c5.large").await;
    let id = held.rsplit('/').next().expect("the ARN carries an id").to_string();
    let unknown_id = held.replace(&id, "cr-0eeeeeeeeeeeeeeee");
    let other_account = held.replace(engine::emulator_account_id(), "111111111111");
    let group = pool_group(&router, case, "mixed-reservation-pool").await;

    let answered = resource_groups_ok(
        &router,
        case,
        GROUP_RESOURCES,
        &json!({
            "Group": group,
            "ResourceArns": [unknown_id, held, other_account, unknown_id]
        }),
    )
    .await;
    assert_eq!(
        succeeded(case, &answered),
        vec![held.clone()],
        "case {case:?}: expected only the held reservation in Succeeded, got {answered}",
    );
    assert_eq!(
        failed(case, &answered),
        vec![not_valid(&unknown_id), not_valid(&other_account)],
        "case {case:?}: expected one report per unheld ARN, in request order and once each, \
         got {answered}",
    );
    let held_now = members(&router, case, &group).await;
    assert_eq!(
        held_now,
        vec![held],
        "case {case:?}: expected the group to hold only the reservation the account holds, \
         got {held_now:?}",
    );
}
