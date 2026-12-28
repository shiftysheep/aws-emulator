// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH REGION a batch membership call weighs its items
//! against.
//!
//! The rule under test is one sentence: a resource set is a REGIONAL resource
//! holding the resources of its own Region, so which resources it can hold is
//! decided from the Region the SET belongs to — the Region its ARN names, which
//! its `ResourceSetStatus` and the refusal governing whether it may be edited at
//! all are derived from — and not from the Region the editing request was signed
//! for.
//!
//! What that forbids is a call deciding the two halves of one edit from two
//! Regions: the set of Region A may be edited (its own Region is in the
//! administrator's Region scope) while every item of Region A is refused
//! `NOT_VALID_REGION` and every item of the CALLER's Region B is written into the
//! membership of a set whose ARN and stored Region name A. So the rows below
//! drive the SAME stored set from several Regions in turn and require one
//! classification: the items of the set's Region are associated, the items of
//! every other Region — the caller's included — are refused, and an ARN carrying
//! no Region at all (a global service's) is associated whoever asks.
//!
//! The table ranges over the Region the set was created in (the harness's, the
//! emulator's default, and two more), over the Region the call is signed for
//! (each of those, so every row is driven from the set's own Region, from the
//! default Region and from two Regions that are neither), and over the Region the
//! item's ARN names (the set's, each of the others, and none at all). Both batch
//! membership operations are driven over each row, since they share the
//! classifier.
//!
//! Every test drives the service the way a client does — an awsJson1_1 `POST /`
//! through the router, reusing the request harness in
//! [`crate::policy_lifecycle`] — so the assertions are about the WIRE response,
//! and the membership each call wrote is read back through the modelled reader
//! (`ListResourceSetResources`).

use serde_json::json;
use service_com_amazonaws_fms_awsfms_20180101::state;

// The parent suite owns the resource-set seam these rows drive — the set creator
// and the `FailedItems` reading — so this suite reaches them through it rather
// than growing a second copy of either.
use super::{create_set_in, reported_failures};
use crate::administrator_gated_operations::associate_admin;
use crate::policy_lifecycle::{call_in, emulator_with_engine, ACCOUNT, REGION};
use crate::resource_set_membership_last_update_time::reported_membership;

/// The `FailedItemReason` an item of another Region than the resource set's is
/// reported with (a value of the model's `FailedItemReason`,
/// `smithy_query(query="shape",shape="FailedItemReason")`, mirrored in
/// `crate::ops::types::FAILED_ITEM_REASON_VALUES`, which the first test checks it
/// against).
const NOT_VALID_REGION: &str = "NOT_VALID_REGION";

/// The Regions a resource set or a request is placed in here.
///
/// [`REGION`] is the harness's `us-west-2`; `us-east-1` is also the Region an
/// unsigned request addresses (`state::DEFAULT_REGION`), so a row placed there
/// cannot pass by falling back to it. Every entry is a real Region name, which is
/// what `state::request_region` reads a credential scope as.
const REGIONS: &[&str] = &[REGION, "us-east-1", "eu-central-1", "ap-south-1"];

/// An EC2 instance ARN of this account in `region`, one per index: an ARN that
/// carries every field, so its Region field is the only thing a row varies.
fn instance_in(region: &str, index: usize) -> String {
    format!("arn:aws:ec2:{region}:{ACCOUNT}:instance/i-{index:017x}")
}

/// A CloudFront distribution ARN: a GLOBAL service's ARN, so it names NO Region
/// and there is no Region of it to disagree with any set's.
fn distribution(id: &str) -> String {
    format!("arn:aws:cloudfront::{ACCOUNT}:distribution/{id}")
}

/// The `Items` one call carries: one instance ARN per Region in [`REGIONS`],
/// beside one Region-less ARN.
fn items() -> Vec<String> {
    let mut items: Vec<String> = REGIONS
        .iter()
        .enumerate()
        .map(|(index, region)| instance_in(region, index))
        .collect();
    items.push(distribution("E1EXAMPLE1EXAM"));
    items
}

/// The `(URI, Reason)` pairs both operations must report for a set of
/// `set_region`, in the total order [`reported_failures`] returns: every item
/// whose ARN names another Region, whichever Region the call was signed for.
fn expected_failures(set_region: &str) -> Vec<(String, String)> {
    let mut expected: Vec<(String, String)> = REGIONS
        .iter()
        .enumerate()
        .filter(|(_, region)| **region != set_region)
        .map(|(index, region)| (instance_in(region, index), NOT_VALID_REGION.to_string()))
        .collect();
    expected.sort();
    expected
}

/// The membership a set of `set_region` holds once the batch is associated: the
/// instance of its OWN Region and the Region-less ARN, in the stored total order.
fn expected_membership(set_region: &str) -> Vec<String> {
    let index = REGIONS
        .iter()
        .position(|region| *region == set_region)
        .expect("the set's Region is one of the Regions the table ranges over");
    let mut expected = vec![instance_in(set_region, index), distribution("E1EXAMPLE1EXAM")];
    expected.sort();
    expected
}

/// RULE: a resource set holds the resources of ITS OWN Region, so the same stored
/// set admits and refuses exactly the same items whichever Region the call that
/// edits it was signed for — and an item of the caller's Region is refused like
/// any other foreign Region's when the set does not belong to it.
#[tokio::test]
async fn a_set_holds_the_resources_of_its_own_region_whichever_region_edits_it() {
    let reasons = service_com_amazonaws_fms_awsfms_20180101::ops::types::FAILED_ITEM_REASON_VALUES;
    assert!(
        reasons.contains(&NOT_VALID_REGION),
        "{NOT_VALID_REGION:?} is not in the model's FailedItemReason catalog {reasons:?}"
    );

    for set_region in REGIONS {
        let (router, _engine) = emulator_with_engine();
        associate_admin(&router).await;
        let case = format!("set-in-{set_region}");
        let (id, arn) = create_set_in(
            &router,
            &case,
            &[
                state::RESOURCE_TYPE_EC2_INSTANCE,
                state::RESOURCE_TYPE_CLOUDFRONT_DISTRIBUTION,
            ],
            set_region,
        )
        .await;
        // The set really belongs to that Region: its minted ARN names it.
        assert!(
            arn.contains(&format!(":{set_region}:")),
            "case {case:?}: the set's ARN must name the Region it was created in, got {arn:?}"
        );

        // The SAME stored set, edited from each Region in turn.
        for call_region in REGIONS {
            let case = format!("{case}-edited-from-{call_region}");
            let (status, associated) = call_in(
                &router,
                "BatchAssociateResource",
                &json!({ "ResourceSetIdentifier": id, "Items": items() }),
                call_region,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected BatchAssociateResource to answer 200, got {status} with \
                 {associated}"
            );
            assert_eq!(
                reported_failures(&associated),
                expected_failures(set_region),
                "case {case:?}: every item of a Region other than the set's {set_region} must be \
                 refused {NOT_VALID_REGION}, and no item of that Region may be, expected {:?}, \
                 got {associated}",
                expected_failures(set_region)
            );

            // The write landed, and it holds the resources of the SET's Region:
            // the modelled reader reports it.
            let held = reported_membership(&router, &case, &id).await;
            assert_eq!(
                held,
                expected_membership(set_region),
                "case {case:?}: expected the stored membership {:?}, got {held:?}",
                expected_membership(set_region)
            );

            // The disassociating half reads the same classifier, so it reports
            // the same reasons from the same Region and empties the membership
            // again — leaving the next Region's turn the same starting state.
            let (status, disassociated) = call_in(
                &router,
                "BatchDisassociateResource",
                &json!({ "ResourceSetIdentifier": id, "Items": items() }),
                call_region,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected BatchDisassociateResource to answer 200, got {status} \
                 with {disassociated}"
            );
            assert_eq!(
                reported_failures(&disassociated),
                expected_failures(set_region),
                "case {case:?}: both batch operations must classify an item against the set's \
                 Region alike, expected {:?}, got {disassociated}",
                expected_failures(set_region)
            );
            let left = reported_membership(&router, &case, &id).await;
            assert_eq!(
                left,
                Vec::<String>::new(),
                "case {case:?}: disassociating the whole batch must leave the set empty, got \
                 {left:?}"
            );
        }
    }
}
