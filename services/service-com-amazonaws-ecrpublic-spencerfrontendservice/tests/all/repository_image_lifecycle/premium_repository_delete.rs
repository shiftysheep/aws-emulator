// SPDX-License-Identifier: CC0-1.0

//! `DeletePremiumRepository`: taking a PREMIUM repository out of this public registry.
//!
//! The rules under test, each stated by the model (`smithy_query(query="operation",
//! operation="DeletePremiumRepository")` and `smithy_query(query="shape",
//! shape="PremiumRepository")`):
//!
//! 1. The repository is addressed by NAME AND TIER in the registry the request names. This
//!    operation deletes "a premium repository in a public registry", so a name this registry
//!    holds only in the free tier answers `RepositoryNotFoundException` exactly as a name it
//!    never held, and so does a name looked for in a registry this service does not serve —
//!    "if you do not specify a registry, the default public registry is assumed".
//! 2. "The repository must be empty before you can delete it", and this operation carries no
//!    `force` member — "`DeletePremiumRepository` doesn't support `force`"
//!    (`RepositoryNotEmptyException`) — so a premium repository that still holds images is
//!    refused `RepositoryNotEmptyException` and keeps its images.
//! 3. A deleted premium repository is reported with "only the `registryId`,
//!    `repositoryName`, `repositoryArn`, `repositoryUri`, and `createdAt` fields"
//!    (`DeletePremiumRepositoryResponse$premiumRepository`), its ARN carrying the premium
//!    tier's own resource type — "the ARN has the format
//!    `arn:aws:ecr-public::012345678910:premium-repository/repository-name`"
//!    (`PremiumRepository$repositoryArn`) — and the repository is gone afterwards, while
//!    every other repository of the registry is left alone.
//!
//! Every call goes through the front door a client uses. Two things are read out of the
//! state struct directly, both because the front door for them is still an unimplemented
//! scaffold that owns its own issue: the EXISTENCE of a premium repository
//! (`CreatePremiumRepository`), and whether one is still held after a call
//! (`DescribePremiumRepositories`, the operation that reports a premium repository).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::ops::types::{
    RepositoryCatalogData, REPOSITORY_TYPE_VALUES,
};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{
    self as ecr_state, AssociationEnd, StoredRepository,
};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_message;
use crate::repository_image_lifecycle::{
    digest_of, ok, published_parts, refused, registry_alias, text, REGISTRY_ID,
};

/// The tier whose repositories this operation deletes, and the tier it never reaches — both
/// values the model declares ([`REPOSITORY_TYPE_VALUES`], cross-checked below).
const PREMIUM: &str = ecr_state::PREMIUM_REPOSITORY_TYPE;

/// See [`PREMIUM`].
const FREE: &str = ecr_state::DEFAULT_REPOSITORY_TYPE;

/// The repository this registry holds in the free tier, created over the wire — the name a
/// premium request must not reach.
const FREE_REPOSITORY: &str = "vendor/free-tool";

/// A name this registry holds in neither tier.
const UNHELD_REPOSITORY: &str = "vendor/no-such-tool";

/// A 12-digit account id that is not this registry's, which `RegistryId`'s modelled
/// `^[0-9]{12}$` admits as well-formed input.
const OTHER_REGISTRY: &str = "210987654321";

/// Premium repository names spanning the forms `RepositoryName`'s modelled pattern admits —
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` with
/// `@length(2..205)` — rather than the one a recording happened to carry: the shortest name
/// the length admits, a namespaced one, one carrying every separator the pattern allows, and
/// a name ending in a digit.
const PREMIUM_REPOSITORIES: &[&str] = &[
    "ab",
    "vendor/paid-tool",
    "team.a_b__c--d/app",
    "vendor/paid2",
];

/// What a name no premium repository of `registry` answers to is told: the name asked for
/// and the registry it was looked for in.
fn not_found_in(registry: &str, repository: &str) -> String {
    format!(
        "The repository with name '{repository}' does not exist in the registry with id \
         '{registry}'"
    )
}

/// What a caller that asked to delete a repository still holding images is told.
fn not_empty(repository: &str) -> String {
    format!(
        "The repository with name '{repository}' in registry with id '{REGISTRY_ID}' cannot \
         be deleted because it still contains images"
    )
}

/// The ARN a premium repository of this registry carries, written out here as the model
/// documents it (`PremiumRepository$repositoryArn`: "the ARN has the format
/// `arn:aws:ecr-public::012345678910:premium-repository/repository-name`") rather than asked
/// of the code under test — ECR Public is partition-wide, so the region segment is empty.
fn premium_arn(repository: &str) -> String {
    format!("arn:aws:ecr-public::{REGISTRY_ID}:premium-repository/{repository}")
}

/// Insert a premium repository into the registry `engine` holds, in the state a premium
/// repository is created in.
///
/// Inserted directly because the operation that creates one is still a scaffold stub.
fn given_premium_repository(engine: &Arc<engine::InMemoryEngine>, name: &str) {
    let state = ecr_state::service_state(&**engine).expect("the ecr-public store is reachable");
    let mut store = state.lock();
    store.repositories_created += 1;
    let created_sequence = store.repositories_created;
    let arn = store.repository_arn(name);
    let registry_id = store.registry_id.clone();
    store.insert_repository(StoredRepository {
        name: name.to_string(),
        arn,
        registry_id,
        repository_type: PREMIUM.to_string(),
        state: Some(ecr_state::REPOSITORY_STATE_DRAFT.to_string()),
        // Sold under one Marketplace product, as a premium repository is; which products
        // they are is nothing this suite reads.
        marketplace_products: vec!["prod-fixture".to_string()],
        created_at: SystemTime::now(),
        created_sequence,
        catalog_data: RepositoryCatalogData::default(),
        tags: BTreeMap::new(),
        policy_text: None,
        images: BTreeMap::new(),
        tag_index: BTreeMap::new(),
        layers: BTreeMap::new(),
        associated_repository: None,
        logo: None,
    });
}

/// A router with just this service mounted on a fresh engine, holding `premium` in the
/// premium tier and one repository in the free tier, beside the engine the store is read
/// back from.
async fn registry(premium: &str) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    given_premium_repository(&engine, premium);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": FREE_REPOSITORY}),
        "the free repository beside the premium one",
    )
    .await;
    (router, engine)
}

/// Whether this registry still holds `repository` in `tier`, read off the stored record
/// because the operation that reports a premium repository is still a scaffold stub.
fn still_held(engine: &Arc<engine::InMemoryEngine>, repository: &str, tier: &str) -> bool {
    let state = ecr_state::service_state(&**engine).expect("the ecr-public store is reachable");
    let held = state.lock().repository_in(repository, tier).is_some();
    held
}

/// Push a manifest referencing no blob into `repository` in the premium tier, under `tag`
/// when one is given, and answer the digest it is stored under.
async fn push(
    router: &MultiServiceRouter,
    repository: &str,
    manifest: &str,
    tag: Option<&str>,
    case: &str,
) -> String {
    let mut body = json!({
        "repositoryName": repository,
        "repositoryType": PREMIUM,
        "imageManifest": manifest,
    });
    if let Some(tag) = tag {
        body["imageTag"] = json!(tag);
    }
    let pushed = ok(router, "PutImage", body, case).await;
    let digest = text(&pushed, &["image", "imageId", "imageDigest"], case);
    assert_eq!(
        digest,
        digest_of(manifest),
        "case {case:?}: expected the push to store the manifest under its own digest"
    );
    digest
}

/// An image manifest that references no blob at all, so it can be pushed into a repository
/// holding no layer. `name` is carried in an annotation, so two manifests built here are the
/// same document only when they are asked for identically.
fn image_manifest(name: &str) -> String {
    json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "annotations": {"name": name},
        "layers": [],
    })
    .to_string()
}

/// Rule 3: a premium repository this registry holds and that holds no image is deleted, and
/// the answer states the five members the model says a deleted premium repository carries.
#[tokio::test]
async fn a_premium_repository_this_registry_holds_is_deleted_and_reported() {
    // The tiers under test are the model's own declared value list, so the cases below span
    // exactly what a repository's tier can be.
    assert!(
        REPOSITORY_TYPE_VALUES.contains(&PREMIUM) && REPOSITORY_TYPE_VALUES.contains(&FREE),
        "both tiers under test are declared RepositoryType values, got {REPOSITORY_TYPE_VALUES:?}"
    );

    for (index, repository) in PREMIUM_REPOSITORIES.iter().enumerate() {
        // Half the rows name the registry and half name none: "if you do not specify a
        // registry, the default public registry is assumed", so both address this registry.
        let names_registry = index % 2 == 0;
        let case = format!("delete {repository:?} (registryId named: {names_registry})");
        let (router, engine) = registry(repository).await;
        let mut body = json!({"repositoryName": repository});
        if names_registry {
            body["registryId"] = json!(REGISTRY_ID);
        }

        let answered = ok(&router, "DeletePremiumRepository", body.clone(), &case).await;
        let reported = &answered["premiumRepository"];
        assert_eq!(
            text(reported, &["repositoryName"], &case),
            *repository,
            "case {case:?}: expected the repository the request named, got {answered}"
        );
        assert_eq!(
            text(reported, &["registryId"], &case),
            REGISTRY_ID,
            "case {case:?}: expected this registry's id, got {answered}"
        );
        assert_eq!(
            text(reported, &["repositoryArn"], &case),
            premium_arn(repository),
            "case {case:?}: expected the premium tier's own ARN resource type, got {answered}"
        );
        // The URI is one a client pulls from: the address this emulator publishes the
        // gallery at, this registry's alias, and the repository's name.
        let (_, path) = published_parts(&case, &text(reported, &["repositoryUri"], &case));
        assert_eq!(
            path,
            format!("{}/{repository}", registry_alias()),
            "case {case:?}: expected the alias-scoped path of the repository, got {answered}"
        );
        assert!(
            reported["createdAt"].as_f64().is_some(),
            "case {case:?}: expected the instant the repository was created, got {answered}"
        );
        // The three members a LIVE premium repository also carries describe nothing once it
        // is gone, so the delete states none of them.
        for absent in ["state", "marketplaceProducts", "associatedRepositories"] {
            assert_eq!(
                reported.get(absent),
                None,
                "case {case:?}: expected no {absent} on a deleted premium repository, got \
                 {answered}"
            );
        }

        // It is really gone: the registry no longer holds it, and asking again is answered
        // the miss a name this registry holds no premium repository under gets.
        assert!(
            !still_held(&engine, repository, PREMIUM),
            "case {case:?}: expected the premium repository to be gone from the registry"
        );
        let again = refused(
            &router,
            "DeletePremiumRepository",
            body,
            "RepositoryNotFoundException",
            &case,
        )
        .await;
        assert_eq!(
            error_message(&again),
            not_found_in(REGISTRY_ID, repository),
            "case {case:?}: expected the repository-level miss for a deleted repository"
        );
        // Every other repository of the registry is left alone.
        let described = ok(
            &router,
            "DescribeRepositories",
            json!({"repositoryNames": [FREE_REPOSITORY]}),
            &case,
        )
        .await;
        assert_eq!(
            described["repositories"][0]["repositoryName"].as_str(),
            Some(FREE_REPOSITORY),
            "case {case:?}: expected the free repository to survive, got {described}"
        );
    }
}

/// Rule 1: a name this registry holds no PREMIUM repository under is not found, whether it
/// is held in the free tier, held in neither tier, or looked for in another registry — and
/// nothing is deleted.
#[tokio::test]
async fn a_name_this_registry_holds_no_premium_repository_under_is_not_found() {
    let premium = PREMIUM_REPOSITORIES[1];
    let cases: &[(&str, Value, String)] = &[
        (
            "a name this registry holds only in the free tier",
            json!({"repositoryName": FREE_REPOSITORY}),
            not_found_in(REGISTRY_ID, FREE_REPOSITORY),
        ),
        (
            "a name this registry holds in neither tier",
            json!({"repositoryName": UNHELD_REPOSITORY}),
            not_found_in(REGISTRY_ID, UNHELD_REPOSITORY),
        ),
        (
            "the premium repository, looked for in another registry",
            json!({"repositoryName": premium, "registryId": OTHER_REGISTRY}),
            not_found_in(OTHER_REGISTRY, premium),
        ),
        (
            "a name held in neither tier, looked for in another registry",
            json!({"repositoryName": UNHELD_REPOSITORY, "registryId": OTHER_REGISTRY}),
            not_found_in(OTHER_REGISTRY, UNHELD_REPOSITORY),
        ),
    ];

    for (case, body, expected) in cases {
        let (router, engine) = registry(premium).await;
        let answered = refused(
            &router,
            "DeletePremiumRepository",
            body.clone(),
            "RepositoryNotFoundException",
            case,
        )
        .await;
        assert_eq!(
            error_message(&answered),
            *expected,
            "case {case:?}: expected the repository-level miss naming the registry looked in"
        );
        // A refused call deletes nothing: both repositories are still held.
        assert!(
            still_held(&engine, premium, PREMIUM),
            "case {case:?}: expected the premium repository to be untouched by the refusal"
        );
        assert!(
            still_held(&engine, FREE_REPOSITORY, FREE),
            "case {case:?}: expected the free repository to be untouched by the refusal"
        );
    }
}

/// Rule 2: a premium repository that still holds images is not deleted, however many images
/// it holds and whether or not they are tagged — and once they are removed, it is.
#[tokio::test]
async fn a_premium_repository_that_still_holds_images_is_not_deleted() {
    let repository = PREMIUM_REPOSITORIES[1];
    let cases: &[(&str, &[Option<&str>])] = &[
        ("one untagged image", &[None]),
        ("one tagged image", &[Some("v1")]),
        ("three images, two of them tagged", &[Some("v1"), None, Some("v2")]),
    ];

    for (case, tags) in cases {
        let (router, engine) = registry(repository).await;
        let mut digests: Vec<Value> = Vec::new();
        for (index, tag) in tags.iter().enumerate() {
            let manifest = image_manifest(&format!("{case}-{index}"));
            let digest = push(&router, repository, &manifest, *tag, case).await;
            digests.push(json!({"imageDigest": digest}));
        }

        let answered = refused(
            &router,
            "DeletePremiumRepository",
            json!({"repositoryName": repository}),
            "RepositoryNotEmptyException",
            case,
        )
        .await;
        assert_eq!(
            error_message(&answered),
            not_empty(repository),
            "case {case:?}: expected the refusal to name the repository and the registry"
        );
        assert!(
            still_held(&engine, repository, PREMIUM),
            "case {case:?}: expected the refused delete to leave the repository held"
        );
        // Its images are still there too: the refusal removed nothing.
        let described = ok(
            &router,
            "DescribeImages",
            json!({"repositoryName": repository, "repositoryType": PREMIUM}),
            case,
        )
        .await;
        assert_eq!(
            described["imageDetails"].as_array().map(Vec::len),
            Some(tags.len()),
            "case {case:?}: expected every pushed image to survive the refusal, got {described}"
        );

        // Emptied by the operation the model points a draft repository's owner at, the same
        // delete is served.
        ok(
            &router,
            "BatchDeleteImage",
            json!({
                "repositoryName": repository,
                "repositoryType": PREMIUM,
                "imageIds": digests,
            }),
            case,
        )
        .await;
        ok(
            &router,
            "DeletePremiumRepository",
            json!({"repositoryName": repository}),
            case,
        )
        .await;
        assert!(
            !still_held(&engine, repository, PREMIUM),
            "case {case:?}: expected the emptied premium repository to be deleted"
        );
    }
}

/// A premium repository that leaves the registry takes the association it was in with it, so
/// the free repository at the other end is not left naming a repository this registry no
/// longer holds.
#[tokio::test]
async fn a_deleted_premium_repository_leaves_its_partner_in_no_association() {
    let premium = PREMIUM_REPOSITORIES[1];
    let case = "the partner of a deleted premium repository";
    let (router, engine) = registry(premium).await;
    {
        let state =
            ecr_state::service_state(&*engine).expect("the ecr-public store is reachable");
        let mut store = state.lock();
        // Written directly for the reason the premium repository is inserted directly:
        // `AssociateRepositories` is still a scaffold stub.
        for (holder, end) in [
            ((premium, PREMIUM), (FREE_REPOSITORY, FREE)),
            ((FREE_REPOSITORY, FREE), (premium, PREMIUM)),
        ] {
            let repository = store
                .repository_in_mut(holder.0, holder.1)
                .unwrap_or_else(|| panic!("the registry holds {} in tier {}", holder.0, holder.1));
            repository.associated_repository = Some(AssociationEnd {
                name: end.0.to_string(),
                repository_type: end.1.to_string(),
            });
        }
    }

    ok(
        &router,
        "DeletePremiumRepository",
        json!({"repositoryName": premium}),
        case,
    )
    .await;

    let described = ok(
        &router,
        "DescribeRepositories",
        json!({"repositoryNames": [FREE_REPOSITORY]}),
        case,
    )
    .await;
    assert_eq!(
        described["repositories"][0].get("associatedRepositories"),
        None,
        "case {case:?}: expected the partner to report no association once the premium \
         repository is gone, got {described}"
    );
}
