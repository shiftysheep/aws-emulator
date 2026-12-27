// SPDX-License-Identifier: CC0-1.0

//! `SetRepositoryState`: the gallery STATE a premium repository of this registry carries,
//! and which moves between those states the registry admits.
//!
//! The rules under test, each stated by the model
//! (`smithy_query(query="doc", shape="SetRepositoryStateRequest", member="…")`):
//!
//! 1. The tier is the gate. "Currently, you can set the state only for a `PREMIUM`
//!    repository. `FREE` isn't supported, and the request fails with
//!    `InvalidParameterException`", so a request naming the free tier is refused whichever
//!    state it asked for and whether or not a repository of that name exists — and it
//!    changes nothing.
//! 2. The move is bounded. "A repository can move from `DRAFT` to `AVAILABLE`, and between
//!    `AVAILABLE` and `HIDDEN`. It can't return to `DRAFT`. Other changes fail with
//!    `InvalidParameterException`. If you specify the current state, the request succeeds
//!    and nothing changes" — so the table below drives every ordered pair of the three
//!    declared states, not only the pair a recording happened to carry.
//! 3. The repository is addressed by name AND tier in the registry the request names, so a
//!    premium name this registry does not hold — including one it holds only in the free
//!    tier, and one looked for in another registry — answers
//!    `RepositoryNotFoundException`.
//!
//! Every call goes through the front door a client uses, and each row of rule 2 reaches the
//! state it starts from over that same front door: whether a move is admitted is decided
//! against the state a PREVIOUS call persisted, so a handler that did not read the stored
//! state back cannot pass the table.
//!
//! Two things are read out of the state struct directly, both because the front door for
//! them is still an unimplemented scaffold that owns its own issue: the EXISTENCE of a
//! premium repository (`CreatePremiumRepository`), and the stored state after a refusal
//! (`DescribePremiumRepositories`, the operation that reports `PremiumRepository$state`).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::json;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::ops::types::{
    RepositoryCatalogData, REPOSITORY_STATE_VALUES, REPOSITORY_TYPE_VALUES,
};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{
    self as ecr_state, StoredRepository,
};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_message;
use crate::repository_image_lifecycle::{ok, refused, text, REGISTRY_ID};

/// The tier whose repositories carry a state, and the tier whose repositories do not — both
/// values the model declares ([`REPOSITORY_TYPE_VALUES`], cross-checked below).
const PREMIUM: &str = ecr_state::PREMIUM_REPOSITORY_TYPE;

/// See [`PREMIUM`].
const FREE: &str = ecr_state::DEFAULT_REPOSITORY_TYPE;

/// The three states a premium repository can be in ([`REPOSITORY_STATE_VALUES`],
/// cross-checked below).
const DRAFT: &str = ecr_state::REPOSITORY_STATE_DRAFT;

/// See [`DRAFT`].
const AVAILABLE: &str = ecr_state::REPOSITORY_STATE_AVAILABLE;

/// See [`DRAFT`].
const HIDDEN: &str = ecr_state::REPOSITORY_STATE_HIDDEN;

/// The premium repository of the registry these cases drive.
const PREMIUM_REPOSITORY: &str = "vendor/paid-tool";

/// The repository this registry holds in the free tier, created over the wire.
const FREE_REPOSITORY: &str = "vendor/free-tool";

/// A name this registry holds in neither tier.
const UNHELD_REPOSITORY: &str = "vendor/no-such-tool";

/// A 12-digit account id that is not this registry's, which `RegistryId`'s modelled
/// `^[0-9]{12}$` admits as well-formed input.
const OTHER_REGISTRY: &str = "210987654321";

/// What a request that asked to set the state in `tier` is told: this service's
/// `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'` template over
/// the member that names the tier, with the rejected tier interpolated from the request.
fn tier_refusal(tier: &str) -> String {
    format!(
        "Invalid parameter at 'repositoryType' failed to satisfy constraint: 'repositoryType \
         '{tier}' does not support setting repository state; only 'PREMIUM' does'"
    )
}

/// What a request that asked for a state the repository cannot move to is told.
fn unreachable_refusal(current: &str, requested: &str) -> String {
    format!(
        "Invalid parameter at 'state' failed to satisfy constraint: 'state '{requested}' \
         isn't reachable from state '{current}'. A repository can move from 'DRAFT' to \
         'AVAILABLE', and between 'AVAILABLE' and 'HIDDEN'.'"
    )
}

/// What a name no premium repository of `registry` answers to is told.
fn not_found_in(registry: &str, repository: &str) -> String {
    format!(
        "The repository with name '{repository}' does not exist in the registry with id \
         '{registry}'"
    )
}

/// A router with just this service mounted on a fresh engine, holding one premium and one
/// free repository, beside the engine the store is read back from.
///
/// The free one is created over the wire; the premium one is inserted directly, because the
/// operation that creates a premium repository is still a scaffold stub. It is inserted in
/// the state a premium repository is created in, which is where every walk below starts.
async fn registry() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let state = ecr_state::service_state(&*engine).expect("the ecr-public store is reachable");
    {
        let mut store = state.lock();
        store.repositories_created += 1;
        let created_sequence = store.repositories_created;
        let arn = store.repository_arn(PREMIUM_REPOSITORY);
        let registry_id = store.registry_id.clone();
        store.insert_repository(StoredRepository {
            name: PREMIUM_REPOSITORY.to_string(),
            arn,
            registry_id,
            repository_type: PREMIUM.to_string(),
            state: Some(DRAFT.to_string()),
            // Sold under one Marketplace product, as a premium repository is; which
            // products they are is nothing this suite reads.
            marketplace_products: vec!["prod-fixture".to_string()],
            created_at: SystemTime::now(),
            created_sequence,
            catalog_data: RepositoryCatalogData::default(),
            tags: BTreeMap::new(),
            policy_text: None,
            images: BTreeMap::new(),
            tag_index: BTreeMap::new(),
            layers: BTreeMap::new(),
            // In no association with a repository of the other tier: nothing in this
            // suite reads one.
            associated_repository: None,
            logo: None,
        });
    }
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

/// The state the registry really holds for the premium repository, read off the stored
/// record: the free tier's repository carries none, so a repository that has one is the
/// premium one.
fn held_state(engine: &Arc<engine::InMemoryEngine>, case: &str) -> Option<String> {
    let state = ecr_state::service_state(&**engine).expect("the ecr-public store is reachable");
    let store = state.lock();
    let repository = store
        .repository_in(PREMIUM_REPOSITORY, PREMIUM)
        .unwrap_or_else(|| panic!("case {case:?}: the premium repository is still held"));
    repository.state.clone()
}

/// Set `state` on the premium repository and assert it was admitted, answering the state the
/// response reports.
async fn moved_to(router: &MultiServiceRouter, state: &str, case: &str) -> String {
    let answered = ok(
        router,
        "SetRepositoryState",
        json!({
            "repositoryName": PREMIUM_REPOSITORY,
            "repositoryType": PREMIUM,
            "state": state,
        }),
        case,
    )
    .await;
    assert_eq!(
        text(&answered, &["repositoryName"], case),
        PREMIUM_REPOSITORY,
        "case {case:?}: expected the repository name the request named, got {answered}"
    );
    assert_eq!(
        text(&answered, &["repositoryType"], case),
        PREMIUM,
        "case {case:?}: expected the tier the request named, got {answered}"
    );
    assert_eq!(
        text(&answered, &["registryId"], case),
        REGISTRY_ID,
        "case {case:?}: expected this registry's id, got {answered}"
    );
    text(&answered, &["state"], case)
}

/// Walk the premium repository from the state it was created in to `target`, over the wire,
/// by the moves the registry admits.
async fn walk_to(router: &MultiServiceRouter, target: &str, case: &str) {
    let path: &[&str] = match target {
        DRAFT => &[],
        AVAILABLE => &[AVAILABLE],
        _ => &[AVAILABLE, HIDDEN],
    };
    for step in path {
        let reached = moved_to(router, step, case).await;
        assert_eq!(
            reached, *step,
            "case {case:?}: expected the walk to reach {step:?}, got {reached:?}"
        );
    }
}

/// Rule 1: the free tier carries no repository state, whichever state is asked for and
/// whether or not the name is held — and the refusal changes nothing.
#[tokio::test]
async fn the_free_tier_carries_no_repository_state() {
    // The tiers and the states under test are the model's own declared value lists, so the
    // table spans exactly what each member admits.
    assert!(
        REPOSITORY_TYPE_VALUES.contains(&PREMIUM) && REPOSITORY_TYPE_VALUES.contains(&FREE),
        "both tiers under test are declared RepositoryType values, got {REPOSITORY_TYPE_VALUES:?}"
    );
    assert_eq!(
        REPOSITORY_STATE_VALUES.len(),
        3,
        "the three states under test are every declared RepositoryState value, \
         got {REPOSITORY_STATE_VALUES:?}"
    );
    for requested in REPOSITORY_STATE_VALUES {
        for repository in [FREE_REPOSITORY, UNHELD_REPOSITORY, PREMIUM_REPOSITORY] {
            let (router, engine) = registry().await;
            let case = format!("state {requested} on the free tier of {repository}");
            let body = refused(
                &router,
                "SetRepositoryState",
                json!({
                    "repositoryName": repository,
                    "repositoryType": FREE,
                    "state": requested,
                }),
                "InvalidParameterException",
                &case,
            )
            .await;
            assert_eq!(
                error_message(&body),
                tier_refusal(FREE),
                "case {case:?}: expected the tier clause, got {body}"
            );
            let held = held_state(&engine, &case);
            assert_eq!(
                held.as_deref(),
                Some(DRAFT),
                "case {case:?}: expected the refused call to leave the premium repository \
                 in {DRAFT}, got {held:?}"
            );
        }
    }
}

/// Rule 2: every ordered pair of the declared states, each driven from a repository really
/// in the `from` state.
#[tokio::test]
async fn a_premium_repository_moves_only_along_the_declared_walk() {
    for from in REPOSITORY_STATE_VALUES {
        for to in REPOSITORY_STATE_VALUES {
            let case = format!("{from} -> {to}");
            // The walk the model states: out of DRAFT once, then between AVAILABLE and
            // HIDDEN either way, and the state a repository is already in is always
            // admitted.
            let admitted = from == to
                || matches!(
                    (*from, *to),
                    (DRAFT, AVAILABLE) | (AVAILABLE, HIDDEN) | (HIDDEN, AVAILABLE)
                );
            let (router, engine) = registry().await;
            walk_to(&router, from, &case).await;

            if admitted {
                let reported = moved_to(&router, to, &case).await;
                assert_eq!(
                    reported, *to,
                    "case {case:?}: expected the state after the update, got {reported:?}"
                );
            } else {
                let body = refused(
                    &router,
                    "SetRepositoryState",
                    json!({
                        "repositoryName": PREMIUM_REPOSITORY,
                        "repositoryType": PREMIUM,
                        "state": to,
                    }),
                    "InvalidParameterException",
                    &case,
                )
                .await;
                assert_eq!(
                    error_message(&body),
                    unreachable_refusal(from, to),
                    "case {case:?}: expected the transition clause, got {body}"
                );
            }

            // Either way, the state the registry now holds is what the call left: an
            // admitted move persisted its target, and a refused one changed nothing.
            let expected = if admitted { to } else { from };
            let held = held_state(&engine, &case);
            assert_eq!(
                held.as_deref(),
                Some(*expected),
                "case {case:?}: expected the registry to hold {expected:?} after the call, \
                 got {held:?}"
            );
        }
    }
}

/// Rule 3: a premium repository this registry does not hold answers the repository-level
/// miss, naming the registry the look-up was made in.
#[tokio::test]
async fn a_premium_name_this_registry_does_not_hold_is_not_found() {
    // Each row differs in HOW the name fails to name a premium repository of this
    // registry: never held, held only in the free tier, and held here but looked for in
    // another registry.
    let rows: [(&str, &str, Option<&str>, String); 3] = [
        (
            "a name this registry holds in neither tier",
            UNHELD_REPOSITORY,
            None,
            not_found_in(REGISTRY_ID, UNHELD_REPOSITORY),
        ),
        (
            "a name this registry holds only in the free tier",
            FREE_REPOSITORY,
            None,
            not_found_in(REGISTRY_ID, FREE_REPOSITORY),
        ),
        (
            "the premium repository looked for in another registry",
            PREMIUM_REPOSITORY,
            Some(OTHER_REGISTRY),
            not_found_in(OTHER_REGISTRY, PREMIUM_REPOSITORY),
        ),
    ];
    for (case, repository, registry_id, expected) in rows {
        let (router, engine) = registry().await;
        let mut request = json!({
            "repositoryName": repository,
            "repositoryType": PREMIUM,
            "state": AVAILABLE,
        });
        if let Some(registry_id) = registry_id {
            request["registryId"] = json!(registry_id);
        }
        let body = refused(
            &router,
            "SetRepositoryState",
            request,
            "RepositoryNotFoundException",
            case,
        )
        .await;
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the repository-level miss, got {body}"
        );
        // The repository this registry does hold is untouched by the miss.
        let held = held_state(&engine, case);
        assert_eq!(
            held.as_deref(),
            Some(DRAFT),
            "case {case:?}: expected the premium repository left in {DRAFT}, got {held:?}"
        );
    }
}
