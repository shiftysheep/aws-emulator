// SPDX-License-Identifier: CC0-1.0

//! The WORDING of the per-entry failure a batch association reports for a pair the store
//! already holds.
//!
//! RULE: a refusal sentence about a self-service-action association names the product with
//! the ordinary lower-case noun and the version with the lower-camel `provisioningArtifact`,
//! as the API words them, with only the three identifiers of the entry that was refused as
//! variable parts: "Service action <id> is already associated with product <id> and
//! provisioningArtifact <id>". The internal type names of those resources never reach the
//! wire, because this sentence is the only thing a caller can tell a skipped entry by.
//!
//! Rows vary what the rule generalises over: how many entries one call carries, which of
//! them are already stored, whether a fresh entry rides along with a duplicate one, and
//! which product of two the version hangs off — the ids themselves are whatever the service
//! minted, since they are the sentence's variable parts.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_product, emulator, first_provisioning_artifact_id};

/// `case` as an `IdempotencyToken`: the modelled pattern is `^[a-zA-Z0-9][a-zA-Z0-9_-]*$`.
fn token(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// One product and the version `CreateProduct` minted for it.
struct Version {
    product_id: String,
    provisioning_artifact_id: String,
}

/// Seed one product and answer it with its first version.
async fn seed_version(router: &MultiServiceRouter, name: &str) -> Version {
    let product_id = create_product(router, name, &token(name)).await;
    let provisioning_artifact_id = first_provisioning_artifact_id(router, &product_id).await;
    Version {
        product_id,
        provisioning_artifact_id,
    }
}

/// Create one self-service action and answer the id the service minted.
async fn seed_action(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "CreateServiceAction",
        &json!({
            "Name": name,
            "DefinitionType": "SSM_AUTOMATION",
            "Definition": {"Name": "AWS-RestartEC2Instance", "Version": "1"},
            "IdempotencyToken": token(name),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "seed CreateServiceAction({name:?}): expected 200, got {status} with {created}"
    );
    created["ServiceActionDetail"]["ServiceActionSummary"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seed CreateServiceAction({name:?}): no Id in {created}"))
        .to_string()
}

/// One `ServiceActionAssociation` entry.
fn entry(version: &Version, action_id: &str) -> Value {
    json!({
        "ServiceActionId": action_id,
        "ProductId": version.product_id,
        "ProvisioningArtifactId": version.provisioning_artifact_id,
    })
}

/// The triple a failed entry echoes, which is what addresses an association: it is keyed on
/// all three, since one action can be associated with versions of several products.
type Triple = (String, String, String);

/// The triple of one requested entry, in the same order [`batch_associate`] keys on.
fn triple_of(version: &Version, action_id: &str) -> Triple {
    (
        version.product_id.clone(),
        version.provisioning_artifact_id.clone(),
        action_id.to_string(),
    )
}

/// Send one `BatchAssociateServiceActionWithProvisioningArtifact` call and answer what it
/// reported per entry, keyed by the triple of the failed entry: (ErrorCode, ErrorMessage).
async fn batch_associate(
    router: &MultiServiceRouter,
    case: &str,
    entries: &[Value],
) -> BTreeMap<Triple, (String, String)> {
    let (status, body) = call(
        router,
        "BatchAssociateServiceActionWithProvisioningArtifact",
        &json!({"ServiceActionAssociations": entries}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a batch reports per-entry failures under 200, got {status} with {body}"
    );
    let failures = body["FailedServiceActionAssociations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no FailedServiceActionAssociations in {body}"));
    failures
        .iter()
        .map(|failure| {
            let field = |name: &str| {
                failure[name]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a failed entry carries no {name}: {body}")
                    })
                    .to_string()
            };
            let addressed: Triple = (
                field("ProductId"),
                field("ProvisioningArtifactId"),
                field("ServiceActionId"),
            );
            let code = failure["ErrorCode"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a failed entry has no code: {body}"))
                .to_string();
            let reason = failure["ErrorMessage"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a failed entry has no message: {body}"))
                .to_string();
            (addressed, (code, reason))
        })
        .collect()
}

/// The sentence the rule requires for one already-stored entry: fixed text, with the three
/// identifiers of THAT entry filled in.
fn expected_sentence(version: &Version, action_id: &str) -> String {
    format!(
        "Service action {action_id} is already associated with product {} and \
         provisioningArtifact {}",
        version.product_id, version.provisioning_artifact_id
    )
}

/// One (version, action) pair a case names: the association a requested entry addresses.
type Pair<'a> = (&'a Version, &'a str);

/// One case: its name, the entries the call carries, and the pairs it must report back as
/// already stored.
type Row<'a> = (&'a str, Vec<Pair<'a>>, Vec<Pair<'a>>);

/// RULE: every already-stored entry of a batch is reported as DUPLICATE_RESOURCE with the
/// API's wording of the triple, whatever else the same call carries.
#[tokio::test]
async fn a_duplicate_entry_is_reported_with_the_wire_wording_of_the_triple() {
    let router = emulator();
    let first = seed_version(&router, "dup-first").await;
    let second = seed_version(&router, "dup-second").await;
    let stored_one = seed_action(&router, "dup-stored-one").await;
    let stored_two = seed_action(&router, "dup-stored-two").await;
    let fresh = seed_action(&router, "dup-fresh").await;

    // Seed the associations the cases below repeat: two actions on the first product's
    // version and one of them on the second product's version too.
    let seeded = batch_associate(
        &router,
        "seed",
        &[
            entry(&first, &stored_one),
            entry(&first, &stored_two),
            entry(&second, &stored_one),
        ],
    )
    .await;
    assert!(
        seeded.is_empty(),
        "seed: the first association of each pair must be stored, got {seeded:?}"
    );

    // (case, the entries the call carries, the (version, action) pairs that must be reported
    // as duplicates)
    let rows: [Row<'_>; 5] = [
        (
            "one entry, already stored",
            vec![(&first, &stored_one)],
            vec![(&first, &stored_one)],
        ),
        (
            "one entry, on a version of the other product",
            vec![(&second, &stored_one)],
            vec![(&second, &stored_one)],
        ),
        (
            "two entries, both already stored",
            vec![(&first, &stored_one), (&first, &stored_two)],
            vec![(&first, &stored_one), (&first, &stored_two)],
        ),
        (
            "two entries, one already stored and one fresh",
            vec![(&first, &stored_one), (&first, &fresh)],
            vec![(&first, &stored_one)],
        ),
        (
            "three entries, the fresh one now stored too",
            vec![
                (&first, &stored_one),
                (&first, &fresh),
                (&second, &stored_one),
            ],
            vec![
                (&first, &stored_one),
                (&first, &fresh),
                (&second, &stored_one),
            ],
        ),
    ];

    for (case, requested, duplicates) in rows {
        let entries: Vec<Value> = requested
            .iter()
            .map(|(version, action)| entry(version, action))
            .collect();
        let reported = batch_associate(&router, case, &entries).await;
        assert_eq!(
            reported.len(),
            duplicates.len(),
            "case {case:?}: expected {} failed entries, got {reported:?}",
            duplicates.len()
        );
        for (version, action) in duplicates {
            let addressed = triple_of(version, action);
            let (code, sentence) = reported.get(&addressed).unwrap_or_else(|| {
                panic!("case {case:?}: no failed entry for {addressed:?}, got {reported:?}")
            });
            assert_eq!(
                code, "DUPLICATE_RESOURCE",
                "case {case:?}: expected DUPLICATE_RESOURCE for {action}, got {code:?}"
            );
            let expected = expected_sentence(version, action);
            assert_eq!(
                sentence, &expected,
                "case {case:?}: expected {expected:?}, got {sentence:?}"
            );
            assert!(
                !sentence.contains(" Product ") && !sentence.contains("ProvisioningArtifact"),
                "case {case:?}: the resources must not be named by the internal type names, got \
                 {sentence:?}"
            );
        }
    }
}
