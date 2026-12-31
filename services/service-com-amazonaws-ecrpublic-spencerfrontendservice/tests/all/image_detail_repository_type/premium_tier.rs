// SPDX-License-Identifier: CC0-1.0

//! The PREMIUM leg of the tier a described image reports: what `DescribeImages` states for
//! an image of a repository `CreatePremiumRepository` made.
//!
//! The rule under test is the parent suite's, read on the other tier: every entry of a
//! `DescribeImages` page states the registry tier RECORDED ON THE REPOSITORY THAT HOLDS THE
//! IMAGE, so a repository the premium create made reports `PREMIUM` on every entry exactly
//! as one the ordinary create made reports `FREE`. Those are the two values the member's
//! enum declares (`smithy_query(query="shape", shape="RepositoryType")`), and one registry
//! serves both.
//!
//! A name this registry holds in BOTH tiers is two repositories — "you can give a premium
//! repository the same name as a free repository in the same registry"
//! (`smithy_query(query="doc", shape="CreatePremiumRepositoryRequest",
//! member="repositoryName")`) — so the same manifest pushed into each is reported with each
//! repository's own tier, which is what makes the member a fact about the repository rather
//! than about the image or about this registry as a whole.
//!
//! Every row below differs along what the rule generalises over: the form of the repository
//! name, how many images the repository holds, whether an image carries tags, whether it is
//! an image manifest or a manifest list, and which of the ways a caller can select entries
//! asked for them.
//!
//! Every call goes through the front door a client uses, through the parent suite's own
//! assertion and reader. The ONE thing reached into the state struct for is the standing a
//! premium create rests on — "your registry must be verified and have an approved custom
//! registry alias" — which no operation of this service confers.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::json;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::ops::types::REPOSITORY_TYPE_VALUES;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state as ecr_state;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use super::{
    assert_entry, describe, Case, Image, CONFIG_SIZE, TAGGED_IMAGE_MEMBERS, TAGGED_LIST_MEMBERS,
    UNTAGGED_IMAGE_MEMBERS,
};
use crate::harness::{given_manifest_blobs, given_manifest_blobs_in, image_manifest, manifest_list};
use crate::repository_image_lifecycle::{digest_of, ok};

/// The tier a repository `CreatePremiumRepository` made is recorded in.
const PREMIUM: &str = ecr_state::PREMIUM_REPOSITORY_TYPE;

/// The tier a repository `CreateRepository` made is recorded in, which is also the tier a
/// request that names none acts in.
const FREE: &str = ecr_state::DEFAULT_REPOSITORY_TYPE;

/// The Marketplace products the premium repositories of these cases are sold under: the
/// member is `@required` with a modelled length of 1..5, and nothing here reads the ids
/// back, so one id serves every row.
const PRODUCTS: &[&str] = &["prod-fixture"];

/// A router with just this service mounted on a fresh engine, whose registry HOLDS the
/// standing a premium create rests on.
///
/// The standing is conferred outside this API — no operation of this service grants it —
/// so writing it into the store is what makes a premium repository creatable at all; every
/// case below then goes over the wire.
fn registry() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let state = ecr_state::service_state(&*engine).expect("the ecr-public store is reachable");
    state.lock().premium_vendor_standing = true;
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what these cases are about; the credential scope the
    // shared helpers sign with still routes the request to `ecr-public`.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Create one premium repository.
async fn premium_repository(router: &MultiServiceRouter, name: &str, case: &str) {
    ok(
        router,
        "CreatePremiumRepository",
        json!({"repositoryName": name, "marketplaceProducts": PRODUCTS}),
        case,
    )
    .await;
}

/// Push `manifest` into the PREMIUM repository `repository_name` under each of `tags`
/// (once, untagged, when `tags` is empty), after putting every blob it names into that same
/// repository, and answer its digest.
///
/// A manifest is committed over the blobs ITS OWN repository holds, so the blobs go into
/// the premium repository the push names rather than into the free tier.
async fn push(
    router: &MultiServiceRouter,
    repository_name: &str,
    manifest: &str,
    tags: &[&str],
    case: &str,
) -> String {
    given_manifest_blobs_in(router, Some(PREMIUM), repository_name, manifest, case).await;
    if tags.is_empty() {
        ok(
            router,
            "PutImage",
            json!({
                "repositoryName": repository_name,
                "repositoryType": PREMIUM,
                "imageManifest": manifest,
            }),
            case,
        )
        .await;
    }
    for tag in tags {
        ok(
            router,
            "PutImage",
            json!({
                "repositoryName": repository_name,
                "repositoryType": PREMIUM,
                "imageManifest": manifest,
                "imageTag": tag,
            }),
            case,
        )
        .await;
    }
    digest_of(manifest)
}

/// The table: two repository-name forms, holding one to three images between them, with
/// tagged, multiply-tagged and untagged manifests and a manifest list over its children.
fn cases() -> Vec<Case> {
    let child_one = image_manifest("premium-tier-child-one", CONFIG_SIZE, &[11]);
    let child_two = image_manifest("premium-tier-child-two", CONFIG_SIZE, &[12, 13]);
    let children = [digest_of(&child_one), digest_of(&child_two)];
    let index = manifest_list(&[children[0].as_str(), children[1].as_str()]);

    vec![
        Case {
            case: "the shortest name the pattern admits, one tagged image",
            // `repositoryName` is modelled `@length(2..205)`.
            repository: "ab",
            images: vec![Image {
                case: "one layer, one tag",
                manifest: image_manifest("premium-tier-single", CONFIG_SIZE, &[209]),
                tags: &["tag-primary"],
                members: TAGGED_IMAGE_MEMBERS,
            }],
        },
        Case {
            case: "a namespaced name with every separator, a list beside its children",
            repository: "vendor.a_b__c--d/paid-app",
            images: vec![
                Image {
                    case: "the first child, two tags",
                    manifest: child_one,
                    tags: &["child-one", "also-child-one"],
                    members: TAGGED_IMAGE_MEMBERS,
                },
                Image {
                    case: "the second child, untagged",
                    manifest: child_two,
                    tags: &[],
                    members: UNTAGGED_IMAGE_MEMBERS,
                },
                Image {
                    case: "the list itself, which references no config blob",
                    manifest: index,
                    tags: &["index"],
                    members: TAGGED_LIST_MEMBERS,
                },
            ],
        },
    ]
}

#[tokio::test]
async fn every_described_image_of_a_premium_repository_reports_the_premium_tier() {
    let router = registry();

    for case in cases() {
        premium_repository(&router, case.repository, case.case).await;
        let mut digests = Vec::new();
        for image in &case.images {
            digests.push(
                push(
                    &router,
                    case.repository,
                    &image.manifest,
                    image.tags,
                    image.case,
                )
                .await,
            );
        }

        // 1. The whole repository: one entry per stored manifest, each stating the tier.
        let whole = format!("{}: the whole premium repository", case.case);
        let (details, next) = describe(
            &router,
            json!({"repositoryName": case.repository, "repositoryType": PREMIUM}),
            &whole,
        )
        .await;
        assert_eq!(
            details.len(),
            case.images.len(),
            "case {whole:?}: expected one entry per pushed manifest, got {details:?}"
        );
        assert!(
            next.is_none(),
            "case {whole:?}: expected a page holding every image to carry no token, got {next:?}"
        );
        for (image, digest) in case.images.iter().zip(&digests) {
            let entry = details
                .iter()
                .find(|entry| entry["imageDigest"].as_str() == Some(digest.as_str()))
                .unwrap_or_else(|| {
                    panic!("case {whole:?}: expected an entry for {digest}, got {details:?}")
                });
            assert_entry(
                entry,
                PREMIUM,
                case.repository,
                image.members,
                &format!("{whole}, {}", image.case),
            );
        }

        // 2. Selected by digest, every manifest named in one request.
        let by_digest = format!("{}: selected by digest", case.case);
        let (selected, _) = describe(
            &router,
            json!({
                "repositoryName": case.repository,
                "repositoryType": PREMIUM,
                "imageIds": digests
                    .iter()
                    .map(|digest| json!({"imageDigest": digest}))
                    .collect::<Vec<_>>(),
            }),
            &by_digest,
        )
        .await;
        assert_eq!(
            selected.len(),
            case.images.len(),
            "case {by_digest:?}: expected one entry per named digest, got {selected:?}"
        );
        for entry in &selected {
            let digest = entry["imageDigest"].as_str().unwrap_or_default().to_string();
            let position = digests
                .iter()
                .position(|pushed| *pushed == digest)
                .unwrap_or_else(|| {
                    panic!("case {by_digest:?}: unexpected digest {digest} in {selected:?}")
                });
            assert_entry(
                entry,
                PREMIUM,
                case.repository,
                case.images[position].members,
                &format!("{by_digest}, {}", case.images[position].case),
            );
        }

        // 3. Selected by tag: the tier is the repository's, so a tag-keyed selection
        //    reports the same value as a digest-keyed one.
        for image in &case.images {
            for tag in image.tags {
                let by_tag = format!("{}: selected by tag {tag:?}", case.case);
                let (tagged, _) = describe(
                    &router,
                    json!({
                        "repositoryName": case.repository,
                        "repositoryType": PREMIUM,
                        "imageIds": [{"imageTag": tag}],
                    }),
                    &by_tag,
                )
                .await;
                assert_eq!(
                    tagged.len(),
                    1,
                    "case {by_tag:?}: expected the one tagged image, got {tagged:?}"
                );
                assert_entry(&tagged[0], PREMIUM, case.repository, image.members, &by_tag);
            }
        }

        // 4. One entry per page: the member is on every page, not only the first.
        let paged = format!("{}: one entry per page", case.case);
        let mut token: Option<String> = None;
        let mut seen = 0usize;
        for _ in 0..=case.images.len() {
            let mut request = json!({
                "repositoryName": case.repository,
                "repositoryType": PREMIUM,
                "maxResults": 1,
            });
            if let Some(token) = &token {
                request["nextToken"] = json!(token);
            }
            let (page, next_token) = describe(&router, request, &paged).await;
            assert!(
                page.len() <= 1,
                "case {paged:?}: expected at most one entry per page, got {page:?}"
            );
            for entry in &page {
                let digest = entry["imageDigest"].as_str().unwrap_or_default().to_string();
                let position = digests
                    .iter()
                    .position(|pushed| *pushed == digest)
                    .unwrap_or_else(|| {
                        panic!("case {paged:?}: unexpected digest {digest} in {page:?}")
                    });
                assert_entry(
                    entry,
                    PREMIUM,
                    case.repository,
                    case.images[position].members,
                    &format!("{paged}, {}", case.images[position].case),
                );
                seen += 1;
            }
            token = next_token;
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen,
            case.images.len(),
            "case {paged:?}: expected every image to be paged through exactly once"
        );

        // 5. A read states the tier without changing it: the second read of the whole
        //    repository answers exactly what the first did.
        let again = format!("{whole}, read again");
        let (repeated, _) = describe(
            &router,
            json!({"repositoryName": case.repository, "repositoryType": PREMIUM}),
            &again,
        )
        .await;
        assert_eq!(
            repeated, details,
            "case {again:?}: expected two reads to report the same entries, got {repeated:?} \
             after {details:?}"
        );
    }
}

#[tokio::test]
async fn one_name_held_in_both_tiers_reports_each_repositorys_own_tier() {
    let router = registry();
    let case = "one name, a repository in each tier, the same manifest pushed into both";
    let name = "vendor/shared-name";
    ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": name}),
        case,
    )
    .await;
    premium_repository(&router, name, case).await;

    // The very same document in both tiers, so the only thing that can differ between the
    // two entries is the repository each is held in.
    let manifest = image_manifest("premium-tier-shared", CONFIG_SIZE, &[8]);
    given_manifest_blobs(&router, name, &manifest, case).await;
    ok(
        &router,
        "PutImage",
        json!({
            "repositoryName": name,
            "imageManifest": manifest,
            "imageTag": "shared",
        }),
        case,
    )
    .await;
    let digest = push(&router, name, &manifest, &["shared"], case).await;

    // Read as the free tier names it (explicitly and by naming no tier at all), and as the
    // premium tier names it: one repository each, reporting its own tier for one manifest.
    let mut reported: BTreeSet<&str> = BTreeSet::new();
    let reads = [
        (FREE, json!({"repositoryName": name})),
        (FREE, json!({"repositoryName": name, "repositoryType": FREE})),
        (
            PREMIUM,
            json!({"repositoryName": name, "repositoryType": PREMIUM}),
        ),
    ];
    for (tier, request) in reads {
        let row = format!("{case}: read in the {tier} tier");
        let (details, _) = describe(&router, request, &row).await;
        assert_eq!(
            details.len(),
            1,
            "case {row:?}: expected the one image this tier's repository holds, got {details:?}"
        );
        assert_entry(&details[0], tier, name, TAGGED_IMAGE_MEMBERS, &row);
        assert_eq!(
            details[0]["imageDigest"].as_str(),
            Some(digest.as_str()),
            "case {row:?}: expected the same manifest in both tiers, got {:?}",
            details[0]
        );
        reported.insert(tier);
    }

    // Both legs the model declares are served by this one registry.
    let modelled: BTreeSet<&str> = REPOSITORY_TYPE_VALUES.iter().copied().collect();
    assert_eq!(
        reported, modelled,
        "case {case:?}: expected every modelled tier to be reported by some repository, got \
         {reported:?} against {modelled:?}"
    );
}
