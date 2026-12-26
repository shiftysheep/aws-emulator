// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHOSE resources a resource share may hold.
//!
//! The rule the rows below pin: a resource share carries the resources of the account
//! that owns the share, so every operation that takes `resourceArns` as resources to
//! SHARE refuses an entry whose ARN names another owner — another customer account, or
//! Amazon Web Services itself for a resource it publishes — with HTTP 400
//! `OperationNotPermittedException`, worded as AWS words it, and stores nothing for the
//! call.
//!
//! The rows therefore vary along what the rule generalises over:
//!
//! * WHOSE account the resource's ARN names: another customer account, Amazon Web
//!   Services, and the calling account itself (which is accepted, so the refusal is
//!   about ownership rather than about the resource type);
//! * WHICH service and resource type the ARN names, and whether it names a Region;
//! * WHERE the unowned entry sits in the list, and whether the list also names an owned
//!   resource;
//! * WHICH operation takes the member: the create that opens a share with resources and
//!   the mutation that adds resources to one.

use serde_json::{json, Value};

// Every suite in this crate calls the service the one way: through `tests/all/harness.rs`.
use super::harness::*;

/// The sentence AWS refuses a resource of another account with. The ARN the request
/// named fills the one variable part; everything else is fixed text.
fn unowned_message(arn: &str) -> String {
    format!(
        "You cannot share resources that are owned by other AWS accounts. Resource {arn} is not \
         owned by your account. Remove the resource and try again."
    )
}

/// One row: a resource ARN, and whose it is.
struct OwnershipCase {
    case: &'static str,
    arn: String,
    /// True when the account field of the ARN is the calling account's, so the
    /// resource is one this account may share.
    owned: bool,
}

/// Every ownership form the rule is asserted over. Each ARN names a resource type the
/// catalog publishes, so the only thing that decides the outcome is the account field.
fn ownership_cases() -> Vec<OwnershipCase> {
    vec![
        OwnershipCase {
            case: "a subnet of this account",
            arn: LOCAL_RESOURCE.to_string(),
            owned: true,
        },
        OwnershipCase {
            case: "a subnet of another customer account",
            arn: FOREIGN_RESOURCE.to_string(),
            owned: false,
        },
        OwnershipCase {
            case: "a prefix list of this account",
            arn: format!("arn:aws:ec2:{REGION}:{ACCOUNT}:prefix-list/pl-0a1b2c3d4e5f60718"),
            owned: true,
        },
        OwnershipCase {
            // An AWS-managed prefix list: the account field of its ARN is `aws`, the
            // partition's own owner, not a customer account at all.
            case: "a prefix list Amazon Web Services publishes",
            arn: format!("arn:aws:ec2:{REGION}:aws:prefix-list/pl-63a5400a"),
            owned: false,
        },
        OwnershipCase {
            case: "a table of another account, under another service",
            arn: "arn:aws:glue:us-west-2:444455556666:table/analytics/events".to_string(),
            owned: false,
        },
        OwnershipCase {
            case: "an IPAM pool of another account, whose ARN names no Region",
            arn: "arn:aws:ec2::111122223333:ipam-pool/ipam-pool-0a1b2c3d4e5f60718".to_string(),
            owned: false,
        },
        OwnershipCase {
            case: "an IPAM pool of this account, whose ARN names no Region",
            arn: format!("arn:aws:ec2::{ACCOUNT}:ipam-pool/ipam-pool-1b2c3d4e5f6071829"),
            owned: true,
        },
    ]
}

/// Assert `body` is the ownership refusal for `arn`: 400,
/// `OperationNotPermittedException`, and the sentence AWS words it with.
fn assert_unowned(case: &str, arn: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 for {arn:?}, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(body),
        "OperationNotPermittedException",
        "case {case:?}: expected the ownership refusal for {arn:?}, got {body:?}"
    );
    assert_eq!(
        error_message(body),
        unowned_message(arn),
        "case {case:?}: expected the ownership message for {arn:?}, got {:?}",
        error_message(body)
    );
}

/// The resources a share holds, sorted, read back through the association read.
async fn held_resources(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    share_arn: &str,
) -> Vec<String> {
    let (status, body) = get_associations(
        router,
        &json!({ "associationType": "RESOURCE", "resourceShareArns": [share_arn] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from the association read, got {status} with {body:?}"
    );
    let mut entities: Vec<String> = associations_of(case, &body)
        .iter()
        .map(|association| {
            association
                .get("associatedEntity")
                .and_then(Value::as_str)
                .unwrap_or("<none>")
                .to_string()
        })
        .collect();
    entities.sort();
    entities
}

#[tokio::test]
async fn a_share_takes_only_resources_this_account_owns() {
    let router = emulator();
    // A live share of a resource this account owns, so the add path has somewhere to
    // add to.
    let created = create_ok(
        &router,
        "a live share",
        &json!({ "name": "ownership", "resourceArns": [LOCAL_RESOURCE] }),
    )
    .await;
    let share_arn = arn_of("a live share", &created);

    for (index, row) in ownership_cases().into_iter().enumerate() {
        let OwnershipCase { case, arn, owned } = row;

        // The create that opens a share with resources.
        let (status, body) = create(
            &router,
            &json!({ "name": format!("ownership-{index}"), "resourceArns": [arn.clone()] }),
        )
        .await;
        if owned {
            assert_eq!(
                status, 200,
                "case {case:?}: a resource of this account must be shareable, got {status} with \
                 {body:?}"
            );
        } else {
            assert_unowned(&format!("create with {case}"), &arn, status, &body);
        }

        // The mutation that adds resources to an existing share.
        let (status, body) = associate(
            &router,
            &json!({ "resourceShareArn": share_arn, "resourceArns": [arn.clone()] }),
        )
        .await;
        if owned {
            assert_eq!(
                status, 200,
                "case {case:?}: a resource of this account must be associable, got {status} with \
                 {body:?}"
            );
        } else {
            assert_unowned(&format!("associate {case}"), &arn, status, &body);
        }
    }

    // The share holds exactly the resources of this account that were named, and none
    // of the refused ones.
    let mut expected: Vec<String> = ownership_cases()
        .into_iter()
        .filter(|row| row.owned)
        .map(|row| row.arn)
        .collect();
    expected.sort();
    assert_eq!(
        held_resources(&router, "after the refusals", &share_arn).await,
        expected,
        "case \"after the refusals\": the share must hold only the resources this account owns"
    );
}

#[tokio::test]
async fn one_unowned_entry_refuses_the_whole_call_wherever_it_sits() {
    let router = emulator();
    let created = create_ok(
        &router,
        "a live share",
        &json!({ "name": "ownership-positions", "resourceArns": [LOCAL_RESOURCE] }),
    )
    .await;
    let share_arn = arn_of("a live share", &created);

    // The entry's position in the list does not change the answer, and the refusal
    // names the unowned entry rather than the owned one beside it.
    for (case, arns) in [
        (
            "the unowned entry after an owned one",
            vec![LOCAL_RESOURCE_TWO.to_string(), FOREIGN_RESOURCE.to_string()],
        ),
        (
            "the unowned entry before an owned one",
            vec![FOREIGN_RESOURCE.to_string(), LOCAL_RESOURCE_TWO.to_string()],
        ),
        (
            "the same unowned entry named twice",
            vec![FOREIGN_RESOURCE.to_string(), FOREIGN_RESOURCE.to_string()],
        ),
    ] {
        let (status, body) = associate(
            &router,
            &json!({ "resourceShareArn": share_arn, "resourceArns": arns.clone() }),
        )
        .await;
        assert_unowned(case, FOREIGN_RESOURCE, status, &body);

        let (status, body) = create(
            &router,
            &json!({ "name": format!("share-of-{case}"), "resourceArns": arns }),
        )
        .await;
        assert_unowned(&format!("create with {case}"), FOREIGN_RESOURCE, status, &body);
    }

    // A refused call stored nothing — not even the owned entry it also named, and no
    // share for the refused create.
    assert_eq!(
        held_resources(&router, "after the mixed calls", &share_arn).await,
        vec![LOCAL_RESOURCE.to_string()],
        "case \"after the mixed calls\": only the resource the share was created with may be held"
    );
    let (status, listed) = get_shares(&router, &json!({ "resourceOwner": "SELF" })).await;
    assert_eq!(
        (status, shares_of("after the mixed calls", &listed).len()),
        (200, 1),
        "case \"after the mixed calls\": a refused create must leave no share, got {listed:?}"
    );
}

#[tokio::test]
async fn the_refused_resource_is_absent_from_the_share_inventory() {
    let router = emulator();
    let created = create_ok(
        &router,
        "a live share",
        &json!({ "name": "ownership-inventory", "resourceArns": [LOCAL_RESOURCE] }),
    )
    .await;
    let share_arn = arn_of("a live share", &created);

    let unowned = format!("arn:aws:ec2:{REGION}:aws:prefix-list/pl-63a5400a");
    let (status, body) = associate(
        &router,
        &json!({ "resourceShareArn": share_arn, "resourceArns": [unowned.clone()] }),
    )
    .await;
    assert_unowned("the inventory read", &unowned, status, &body);

    // The inventory read of the share reports what it shares, and the refused resource
    // is not part of it.
    let (status, body) = call(
        &router,
        "POST",
        "/listresources",
        Some(&json!({ "resourceOwner": "SELF", "resourceShareArns": [share_arn] })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the inventory read\": expected 200, got {status} with {body:?}"
    );
    let reported: Vec<String> = body
        .get("resources")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case \"the inventory read\": no resources member in {body:?}"))
        .iter()
        .map(|resource| {
            resource
                .get("arn")
                .and_then(Value::as_str)
                .unwrap_or("<none>")
                .to_string()
        })
        .collect();
    assert_eq!(
        reported,
        vec![LOCAL_RESOURCE.to_string()],
        "case \"the inventory read\": the share must report only the resource it holds"
    );
}
