// SPDX-License-Identifier: CC0-1.0

//! The ONE sentence EC2 reports a Dedicated Host id it cannot resolve with, wherever that
//! report reaches the caller — driven over the wire the service speaks (`ec2Query`).
//!
//! RULE under test: a Dedicated Host id this account holds no live host for is reported with
//! the fixed sentence `The specified Dedicated host IDs [<ids>] are not valid.`, the ids
//! quoted inside its brackets, whether the report is the refusal of the WHOLE request (which
//! lists every id of the request that resolved to nothing) or ONE `UnsuccessfulItem` of a
//! batch (which is about the single id it carries in `resourceId`). WHICH ids the brackets
//! list is the only thing that differs between the two.
//!
//! The rows span what the rule generalises over: HOW the id fails to name a live host (a
//! value outside the printed id form in each way it can be outside it, a value in either
//! printed form the account was never handed, and a host this run allocated and gave back),
//! HOW MANY ids a request names, and WHICH operation reports it — the read of hosts
//! (`DescribeHosts`, which refuses the whole request), and the two batches that judge each id
//! on its own (`ReleaseHosts` and `ModifyHosts`).

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, indexed, unescaped};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The instance family the hosts this suite allocates are of.
const FAMILY: &str = "m5";

/// The code a whole-request refusal of an unresolvable Dedicated Host id carries.
const REFUSAL_CODE: &str = "InvalidHostID.Malformed";

/// The same code as the CLASS of an `UnsuccessfulItem`'s embedded fault: the caller's.
const ITEM_CODE: &str = "Client.InvalidHostID.Malformed";

/// The sentence EC2 reports unresolvable Dedicated Host ids with, written out here rather than
/// read off the service so the WORDING is what every row below is held to.
fn not_valid_sentence(host_ids: &[&str]) -> String {
    let quoted: Vec<String> = host_ids.iter().map(|id| format!("'{id}'")).collect();
    format!(
        "The specified Dedicated host IDs [{ids}] are not valid.",
        ids = quoted.join(", ")
    )
}

/// An emulator holding `quantity` Dedicated Hosts of [`FAMILY`], with their ids.
async fn seeded(quantity: usize) -> (MultiServiceRouter, Vec<String>) {
    let (router, _engine) = super::ec2_query::emulator();
    let params = vec![
        ("AvailabilityZone".to_string(), zone()),
        ("InstanceFamily".to_string(), FAMILY.to_string()),
        ("Quantity".to_string(), quantity.to_string()),
    ];
    let (status, body) = call(&router, REGION, "AllocateHosts", &params).await;
    assert_eq!(
        status, 200,
        "seeding: AllocateHosts must succeed, got {status} with body {body}"
    );
    let ids = element(&body, "hostIdSet")
        .map(|set| elements(&set, "item"))
        .unwrap_or_default();
    assert_eq!(
        ids.len(),
        quantity,
        "seeding: expected {quantity} allocated id(s), got {ids:?} in {body}"
    );
    (router, ids)
}

/// The first Availability Zone of the signed Region, as the service publishes it.
fn zone() -> String {
    ec2::state::availability_zones_in_region(REGION)[0]
        .zone_name
        .clone()
}

/// The `(resourceId, code, message)` of every `Unsuccessful` item of a batch answer, in the
/// order reported.
fn unsuccessful(body: &str) -> Vec<(String, String, String)> {
    let Some(set) = element(body, "unsuccessful") else {
        return Vec::new();
    };
    let resources = elements(&set, "resourceId");
    let codes = elements(&set, "code");
    let messages = elements(&set, "message");
    assert!(
        resources.len() == codes.len() && codes.len() == messages.len(),
        "every unsuccessful item must carry a resourceId, a code and a message, got {set}"
    );
    resources
        .into_iter()
        .zip(codes)
        .zip(messages)
        .map(|((resource, code), message)| (resource, code, unescaped(&message)))
        .collect()
}

/// Every way an id fails to name a live Dedicated Host of this account, as
/// `(case, the id)` — the ids that need no host of this run to exist.
fn unresolvable_ids() -> Vec<(&'static str, &'static str)> {
    vec![
        ("free text", "not-a-host-id"),
        ("the prefix alone", "h-"),
        ("a non-hexadecimal suffix", "h-zzzzzzzz"),
        ("a digit short of the short form", "h-0123456"),
        ("a digit short of the long form", "h-0123456789abcdef"),
        ("a digit past the long form", "h-0123456789abcdef01"),
        ("an uppercase suffix", "h-0123456789ABCDEF0"),
        ("another resource's id", "i-0123456789abcdef0"),
        ("the long form, never issued", "h-0fedcba987654321f"),
        ("the short form, never issued", "h-0fedcba9"),
        ("the all-zero placeholder", "h-00000000000000000"),
    ]
}

/// RULE: the READ of hosts refuses a request naming an id it cannot resolve with that one
/// sentence, listing every unresolved id the request carried — and no id it could resolve.
#[tokio::test]
async fn the_read_of_hosts_refuses_with_the_one_sentence() {
    let (router, held) = seeded(2).await;

    for (case, unresolvable) in unresolvable_ids() {
        let (status, body) = call(
            &router,
            REGION,
            "DescribeHosts",
            &indexed("HostId", &[unresolvable]),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            REFUSAL_CODE,
            "case {case:?}: expected {REFUSAL_CODE}, got {body}"
        );
        let message = unescaped(&element(&body, "Message").unwrap_or_default());
        assert_eq!(
            message,
            not_valid_sentence(&[unresolvable]),
            "case {case:?}: expected the one sentence, got {message:?}"
        );
    }

    // Several ids at once, beside ids the account really holds: the brackets list exactly the
    // unresolved ones, in the order the request named them.
    let named = [
        held[0].as_str(),
        "h-0fedcba9",
        held[1].as_str(),
        "not-a-host-id",
    ];
    let (status, body) = call(&router, REGION, "DescribeHosts", &indexed("HostId", &named)).await;
    assert_eq!(
        status, 400,
        "several ids: expected HTTP 400, got {status} with body {body}"
    );
    let message = unescaped(&element(&body, "Message").unwrap_or_default());
    assert_eq!(
        message,
        not_valid_sentence(&["h-0fedcba9", "not-a-host-id"]),
        "several ids: expected only the unresolved ids listed, got {message:?}"
    );
}

/// RULE: each BATCH over host ids reports an id it cannot resolve as one `UnsuccessfulItem`
/// carrying that same sentence over the ONE id the item is about, while the host named beside
/// it is served.
///
/// Both batches are driven, so the wording is the operation-independent fact it is.
#[tokio::test]
async fn each_batch_reports_the_one_sentence_over_the_id_of_its_item() {
    // (the batch, the members it needs beside the host ids)
    let batches: [(&str, Vec<(String, String)>); 2] = [
        ("ReleaseHosts", Vec::new()),
        (
            "ModifyHosts",
            vec![("AutoPlacement".to_string(), "on".to_string())],
        ),
    ];

    for (action, extra) in batches {
        for (case, unresolvable) in unresolvable_ids() {
            // A fresh store per row: `ReleaseHosts` gives the held host back, so the row must
            // not inherit the previous row's release.
            let (router, held) = seeded(1).await;
            let mut params = indexed("HostId", &[held[0].as_str(), unresolvable]);
            params.extend(extra.clone());
            let (status, body) = call(&router, REGION, action, &params).await;
            assert_eq!(
                status, 200,
                "case {action} {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            assert_eq!(
                unsuccessful(&body),
                vec![(
                    unresolvable.to_string(),
                    ITEM_CODE.to_string(),
                    not_valid_sentence(&[unresolvable]),
                )],
                "case {action} {case:?}: expected the one sentence over the item's id, \
                 got {body}"
            );
            let served = element(&body, "successful")
                .map(|set| elements(&set, "item"))
                .unwrap_or_default();
            assert_eq!(
                served,
                vec![held[0].clone()],
                "case {action} {case:?}: expected the held host served, got {body}"
            );
        }
    }
}

/// The same rule for an id this account really HELD and gave back: a released host is as
/// unresolvable as one that never existed, and is reported with the same sentence.
#[tokio::test]
async fn a_released_host_is_reported_with_the_same_sentence() {
    let (router, held) = seeded(2).await;
    let (released, still_held) = (held[0].clone(), held[1].clone());

    let (status, body) = call(
        &router,
        REGION,
        "ReleaseHosts",
        &indexed("HostId", &[released.as_str()]),
    )
    .await;
    assert_eq!(
        status, 200,
        "the preparing release must succeed, got {status} with body {body}"
    );

    let (status, body) = call(
        &router,
        REGION,
        "ModifyHosts",
        &[
            indexed("HostId", &[still_held.as_str(), released.as_str()]),
            vec![("AutoPlacement".to_string(), "on".to_string())],
        ]
        .concat(),
    )
    .await;
    assert_eq!(
        status, 200,
        "a released host: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        unsuccessful(&body),
        vec![(
            released.clone(),
            ITEM_CODE.to_string(),
            not_valid_sentence(&[released.as_str()]),
        )],
        "a released host: expected the one sentence over its id, got {body}"
    );
}
