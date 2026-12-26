// SPDX-License-Identifier: CC0-1.0

//! What a repository's own policy decides about a pull arriving on the Docker Registry v2
//! data plane, end to end over the wire.
//!
//! The RULE asserted over the table below: **a repository policy that explicitly DENIES the
//! pulling principal the manifest read a pull begins with (`ecr:BatchGetImage`) refuses that
//! pull on the registry endpoint, in the words AWS refuses a withheld grant with — so the
//! endpoint a `docker pull` talks to is no way around the policy the AWS API is held to —
//! while a policy that denies it nothing serves the pull.** A blob fetch is not that read:
//! it is the transfer the manifest read already authorised, which the recorded `docker pull`
//! of a repository whose policy denies that read still has served — so the rows below assert
//! it for the policies that say nothing about the layer download at all.
//!
//! The rows differ along what the rule generalises over: which principal the deny names (the
//! account, every principal), which action it covers (the manifest read itself, every action
//! of this service), what a statement that is not a deny of it decides (an allow, a deny of
//! another action, a deny naming another principal), and which method the pull uses.

use serde_json::json;

use crate::registry_v2_pull::{fetch, given_credential};
use crate::wire::{emulator, given_layer, ok, REGION, REGISTRY_ID};

/// The repository ARN the decision is taken on, spelled out here rather than imported so a
/// wrong resource in the decision fails this suite.
fn repository_arn(name: &str) -> String {
    format!("arn:aws:ecr:{REGION}:{REGISTRY_ID}:repository/{name}")
}

/// A repository policy with one statement: `effect` on `action` for `principal`. A
/// resource-based statement names WHO it is about, and leaving `Resource` out covers the
/// repository it is attached to.
fn policy(effect: &str, principal: &str, action: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "DecideThePull",
            "Effect": effect,
            "Principal": { "AWS": principal },
            "Action": action,
        }]
    })
    .to_string()
}

/// Create `repository`, push one image under `tag` and answer the digest of the blob that
/// image references — the blob a pull fetches once it holds the manifest.
async fn given_image(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    repository: &str,
    tag: &str,
) -> String {
    ok(
        router,
        case,
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    let config = format!("{repository}-config").into_bytes();
    let config_digest = given_layer(router, case, repository, &config).await;
    let manifest = json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "config": {
            "mediaType": "application/vnd.oci.image.config.v1+json",
            "digest": config_digest.clone(),
            "size": config.len(),
        },
        "layers": [],
    })
    .to_string();
    ok(
        router,
        case,
        "PutImage",
        &json!({
            "repositoryName": repository,
            "imageManifest": manifest,
            "imageTag": tag,
        }),
    )
    .await;
    config_digest
}

#[tokio::test]
async fn a_repository_policy_deny_refuses_the_registry_pull_it_denies() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let account = format!("arn:aws:iam::{REGISTRY_ID}:root");

    // (case, the policy document, whether the manifest read is refused, the read method,
    // whether the policy says anything about the LAYER DOWNLOAD a blob fetch is)
    let rows: Vec<(&str, Option<String>, bool, &str, bool)> = vec![
        ("no policy at all", None, false, "GET", false),
        (
            "a deny of the manifest read naming the account",
            Some(policy("Deny", &account, "ecr:BatchGetImage")),
            true,
            "GET",
            false,
        ),
        (
            "a deny of every action of this service, naming every principal",
            Some(policy("Deny", "*", "ecr:*")),
            true,
            "GET",
            true,
        ),
        (
            "a deny that reaches the HEAD a client probes a manifest with",
            Some(policy("Deny", "*", "ecr:BatchGetImage")),
            true,
            "HEAD",
            false,
        ),
        (
            "an allow of the manifest read",
            Some(policy("Allow", &account, "ecr:BatchGetImage")),
            false,
            "GET",
            false,
        ),
        (
            "a deny of another action, which says nothing about this read",
            Some(policy("Deny", &account, "ecr:PutImage")),
            false,
            "GET",
            false,
        ),
        (
            "a deny naming another account's principal",
            Some(policy("Deny", "arn:aws:iam::999999999999:root", "ecr:*")),
            false,
            "GET",
            false,
        ),
    ];

    for (index, (case, document, refused, method, covers_the_download)) in
        rows.iter().enumerate()
    {
        let repository = format!("pull-policy-{index}");
        let blob = given_image(&router, case, &repository, "v1").await;
        if let Some(document) = document {
            ok(
                &router,
                case,
                "SetRepositoryPolicy",
                // A policy that would lock the account out of setting another one is
                // refused unless the request says so — "use the force parameter to
                // override this exception" — and a deny of every action of this service is
                // exactly such a policy.
                &json!({
                    "repositoryName": repository,
                    "policyText": document,
                    "force": true,
                }),
            )
            .await;
        }

        let manifest = fetch(
            &router,
            method,
            &format!("/v2/{repository}/manifests/v1"),
            Some(&credential),
            None,
        )
        .await;
        if *refused {
            assert_eq!(
                manifest.status, 403,
                "case {case:?}: expected the denied pull to be refused, got {} with {:?}",
                manifest.status, manifest.body
            );
            assert_eq!(
                manifest.code(),
                "DENIED",
                "case {case:?}: expected the registry API's own code for a refused pull, got \
                 {:?}",
                manifest.body
            );
            // The refusal names the action that was withheld, the resource it was withheld
            // on and why — the sentence AWS refuses a withheld grant with.
            for named in [
                "ecr:BatchGetImage",
                &repository_arn(&repository),
                "with an explicit deny in a resource-based policy",
            ] {
                assert!(
                    manifest.body.contains(named),
                    "case {case:?}: expected the refusal to name {named:?}, got {:?}",
                    manifest.body
                );
            }
        } else {
            assert_eq!(
                manifest.status, 200,
                "case {case:?}: expected the pull to be served, got {} with {:?}",
                manifest.status, manifest.body
            );
        }

        // The blob is the transfer the manifest read already authorised: the recorded pull
        // of a repository whose policy denies that read still has its blob fetch served, so
        // it is asserted for the policies that say nothing about the layer download itself.
        if *covers_the_download {
            continue;
        }
        let fetched = fetch(
            &router,
            "GET",
            &format!("/v2/{repository}/blobs/{blob}"),
            Some(&credential),
            None,
        )
        .await;
        assert_eq!(
            fetched.status, 307,
            "case {case:?}: expected the blob fetch to be served, got {} with {:?}",
            fetched.status, fetched.body
        );
    }
}
