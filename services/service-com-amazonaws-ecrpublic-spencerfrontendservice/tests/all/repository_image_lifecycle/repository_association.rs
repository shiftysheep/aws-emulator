// SPDX-License-Identifier: CC0-1.0

//! `DisassociateRepositories`: breaking the association between a FREE and a PREMIUM
//! repository of one public registry.
//!
//! The rules under test:
//!
//! 1. The pair spans the two tiers. "One repository must be `FREE` and the other must be
//!    `PREMIUM`" (`smithy_query(query="doc", shape="DisassociateRepositories")`), so a
//!    request naming ONE tier for both ends is refused as an invalid parameter, whichever
//!    of the declared tiers it names and whether or not the repositories exist.
//! 2. Both ends are repositories of the registry the request names, each addressed by name
//!    AND tier, and the SOURCE is resolved first: a request whose `repositoryName` names no
//!    repository of this registry is told about THAT name, even when the end it asked to
//!    disassociate is absent too.
//! 3. Only an association that is really held can be broken. Two repositories this registry
//!    holds that are not associated with each other answer `AssociationNotFoundException`,
//!    which is also what a second call for a pair that was already broken answers.
//! 4. Breaking an association clears it on BOTH ends and leaves everything else alone, so
//!    `DescribeRepositories` reports neither repository as associated afterwards — from
//!    either direction, since either end may be the source.
//!
//! Every call goes through the front door a client uses, and every association this suite
//! asserts on is read back over that same front door
//! (`DescribeRepositories$repositories[*].associatedRepositories`), so a handler that did
//! not write the registry cannot pass.
//!
//! One thing is set up in the state struct directly: the EXISTENCE of a premium repository
//! and the association itself, because both operations that would make them over the wire —
//! `CreatePremiumRepository` and `AssociateRepositories` — are still scaffold stubs that own
//! their own issues (`a premium repository is inserted the same way
//! `repository_image_lifecycle/repository_state.rs` inserts one).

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
use crate::repository_image_lifecycle::{ok, refused, text, REGISTRY_ID};

/// The two tiers a public registry hosts repositories in, both declared
/// `RepositoryType` values ([`REPOSITORY_TYPE_VALUES`], cross-checked below).
const FREE: &str = ecr_state::DEFAULT_REPOSITORY_TYPE;

/// See [`FREE`].
const PREMIUM: &str = ecr_state::PREMIUM_REPOSITORY_TYPE;

/// The free repository of the registry these cases drive, created over the wire.
const FREE_REPOSITORY: &str = "vendor/free-tool";

/// The premium repository the free one is associated with.
const PREMIUM_REPOSITORY: &str = "vendor/paid-tool";

/// A second premium repository, in no association at all.
const UNPAIRED_PREMIUM_REPOSITORY: &str = "vendor/other-paid-tool";

/// A second free repository, in no association at all.
const SECOND_FREE_REPOSITORY: &str = "vendor/other-free-tool";

/// A name this registry holds in neither tier.
const UNHELD_REPOSITORY: &str = "vendor/no-such-tool";

/// A second name this registry holds in neither tier, so a case can leave BOTH ends absent.
const OTHER_UNHELD_REPOSITORY: &str = "vendor/no-such-paid-tool";

/// A 12-digit account id that is not this registry's, which `RegistryId`'s modelled
/// `^[0-9]{12}$` admits as well-formed input.
const OTHER_REGISTRY: &str = "210987654321";

/// One end of an association as a request addresses it: a repository name and the tier it
/// is named in, which together address one repository of this registry.
type Addressed = (&'static str, &'static str);

/// One refusal case: what it is, the source end, the end to disassociate, the registry the
/// request named (if any) and the message the registry answers.
type MissRow = (
    &'static str,
    Addressed,
    Addressed,
    Option<&'static str>,
    String,
);

/// One case over a pair of ends: what it is, the source end and the end to disassociate.
type PairRow = (&'static str, Addressed, Addressed);

/// What a request that named one tier for both ends is told: this service's
/// `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'` template over
/// the member that names the other end's tier, with the tier the request named on both ends.
fn tier_refusal(tier: &str) -> String {
    format!(
        "Invalid parameter at 'associatedRepositoryType' failed to satisfy constraint: \
         'associatedRepositoryType '{tier}' must differ from repositoryType '{tier}'; one \
         repository must be 'FREE' and the other must be 'PREMIUM''"
    )
}

/// What a name no repository of `registry` answers to in the tier the request named is told.
fn not_found_in(registry: &str, repository: &str) -> String {
    format!(
        "The repository with name '{repository}' does not exist in the registry with id \
         '{registry}'"
    )
}

/// What a caller that asked to break an association neither repository holds is told.
fn not_associated(source: (&str, &str), associated: (&str, &str)) -> String {
    format!(
        "The repository with name '{}' and type '{}' isn't associated with the repository \
         with name '{}' and type '{}' in the registry with id '{REGISTRY_ID}'",
        source.0, source.1, associated.0, associated.1
    )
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

/// Associate two repositories of this registry with each other, writing the end BOTH
/// records carry.
///
/// Written directly for the reason [`given_premium_repository`] inserts directly:
/// `AssociateRepositories` is still a scaffold stub.
fn given_association(
    engine: &Arc<engine::InMemoryEngine>,
    one: (&str, &str),
    other: (&str, &str),
) {
    let state = ecr_state::service_state(&**engine).expect("the ecr-public store is reachable");
    let mut store = state.lock();
    for (holder, end) in [(one, other), (other, one)] {
        let repository = store
            .repository_in_mut(holder.0, holder.1)
            .unwrap_or_else(|| panic!("the registry holds {} in tier {}", holder.0, holder.1));
        repository.associated_repository = Some(AssociationEnd {
            name: end.0.to_string(),
            repository_type: end.1.to_string(),
        });
    }
}

/// A router with just this service mounted on a fresh engine, holding one free repository
/// associated with a premium one, beside a second premium repository in no association.
async fn registry() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    given_premium_repository(&engine, PREMIUM_REPOSITORY);
    given_premium_repository(&engine, UNPAIRED_PREMIUM_REPOSITORY);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    for repository in [FREE_REPOSITORY, SECOND_FREE_REPOSITORY] {
        ok(
            &router,
            "CreateRepository",
            json!({"repositoryName": repository}),
            "the free repositories of this registry",
        )
        .await;
    }
    given_association(
        &engine,
        (FREE_REPOSITORY, FREE),
        (PREMIUM_REPOSITORY, PREMIUM),
    );
    (router, engine)
}

/// The `associatedRepositories` this registry reports for `repository`, read back over the
/// front door that reports one.
async fn reported_association(
    router: &MultiServiceRouter,
    repository: &str,
    case: &str,
) -> Option<Vec<(String, String)>> {
    let answered = ok(
        router,
        "DescribeRepositories",
        json!({"repositoryNames": [repository]}),
        case,
    )
    .await;
    let described = &answered["repositories"][0];
    assert_eq!(
        described["repositoryName"].as_str(),
        Some(repository),
        "case {case:?}: expected the repository the request named, got {answered}"
    );
    let associated = described.get("associatedRepositories")?;
    let entries = associated.as_array().unwrap_or_else(|| {
        panic!("case {case:?}: expected associatedRepositories to be a list, got {answered}")
    });
    Some(
        entries
            .iter()
            .map(|entry| {
                (
                    entry["repositoryName"].as_str().unwrap_or_default().to_string(),
                    entry["repositoryType"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect(),
    )
}

/// Assert that the registry still reports the pair this suite set up, on BOTH ends.
async fn assert_pair_intact(router: &MultiServiceRouter, case: &str) {
    let free_end = reported_association(router, FREE_REPOSITORY, case).await;
    assert_eq!(
        free_end,
        Some(vec![(PREMIUM_REPOSITORY.to_string(), PREMIUM.to_string())]),
        "case {case:?}: expected the free repository still associated with the premium one, \
         got {free_end:?}"
    );
    let premium_end = reported_association(router, PREMIUM_REPOSITORY, case).await;
    assert_eq!(
        premium_end,
        Some(vec![(FREE_REPOSITORY.to_string(), FREE.to_string())]),
        "case {case:?}: expected the premium repository still associated with the free one, \
         got {premium_end:?}"
    );
}

/// One `DisassociateRepositories` request body, with `registryId` named only when the case
/// names one.
fn request(
    source: (&str, &str),
    associated: (&str, &str),
    registry_id: Option<&str>,
) -> Value {
    let mut body = json!({
        "repositoryName": source.0,
        "repositoryType": source.1,
        "associatedRepositoryName": associated.0,
        "associatedRepositoryType": associated.1,
    });
    if let Some(registry_id) = registry_id {
        body["registryId"] = json!(registry_id);
    }
    body
}

/// Rule 1: the two ends must name different tiers, whichever declared tier a request names
/// for both — and the refusal changes nothing.
#[tokio::test]
async fn both_ends_of_the_pair_must_name_different_tiers() {
    // The tiers under test are the model's own declared value list, so the table spans
    // exactly what the member admits.
    assert_eq!(
        REPOSITORY_TYPE_VALUES.len(),
        2,
        "the tiers under test are every declared RepositoryType value, \
         got {REPOSITORY_TYPE_VALUES:?}"
    );
    // Each row differs in the tier named twice and in whether the names exist, so the
    // refusal is the parameter's and not a repository-level miss in disguise.
    for tier in REPOSITORY_TYPE_VALUES {
        for (names, source, associated) in [
            (
                "a held pair",
                (FREE_REPOSITORY, *tier),
                (PREMIUM_REPOSITORY, *tier),
            ),
            (
                "names this registry does not hold",
                (UNHELD_REPOSITORY, *tier),
                (OTHER_UNHELD_REPOSITORY, *tier),
            ),
        ] {
            let case = format!("{tier} on both ends of {names}");
            let (router, _engine) = registry().await;
            let body = refused(
                &router,
                "DisassociateRepositories",
                request(source, associated, None),
                "InvalidParameterException",
                &case,
            )
            .await;
            assert_eq!(
                error_message(&body),
                tier_refusal(tier),
                "case {case:?}: expected the tier clause, got {body}"
            );
            assert_pair_intact(&router, &case).await;
        }
    }
}

/// Rule 2: an end this registry does not hold answers the repository-level miss, and the
/// source is the end resolved first.
#[tokio::test]
async fn an_end_this_registry_does_not_hold_is_not_found() {
    // Each row differs in HOW an end fails to name a repository of this registry: absent by
    // name, absent in the tier the request named it in, absent on both ends at once, and
    // held here but looked for in another registry.
    let rows: [MissRow; 6] = [
        (
            "an existing free source and an absent premium end",
            (FREE_REPOSITORY, FREE),
            (UNHELD_REPOSITORY, PREMIUM),
            None,
            not_found_in(REGISTRY_ID, UNHELD_REPOSITORY),
        ),
        (
            "an absent premium source and an existing free end",
            (UNHELD_REPOSITORY, PREMIUM),
            (FREE_REPOSITORY, FREE),
            None,
            not_found_in(REGISTRY_ID, UNHELD_REPOSITORY),
        ),
        (
            "both ends absent, which names the source",
            (UNHELD_REPOSITORY, FREE),
            (OTHER_UNHELD_REPOSITORY, PREMIUM),
            None,
            not_found_in(REGISTRY_ID, UNHELD_REPOSITORY),
        ),
        (
            "a source named in the tier this registry does not hold it in",
            (FREE_REPOSITORY, PREMIUM),
            (PREMIUM_REPOSITORY, FREE),
            None,
            not_found_in(REGISTRY_ID, FREE_REPOSITORY),
        ),
        (
            "an associated end named in the tier this registry does not hold it in",
            (PREMIUM_REPOSITORY, PREMIUM),
            (UNPAIRED_PREMIUM_REPOSITORY, FREE),
            None,
            not_found_in(REGISTRY_ID, UNPAIRED_PREMIUM_REPOSITORY),
        ),
        (
            "the held pair looked for in another registry",
            (FREE_REPOSITORY, FREE),
            (PREMIUM_REPOSITORY, PREMIUM),
            Some(OTHER_REGISTRY),
            not_found_in(OTHER_REGISTRY, FREE_REPOSITORY),
        ),
    ];
    for (case, source, associated, registry_id, expected) in rows {
        let (router, _engine) = registry().await;
        let body = refused(
            &router,
            "DisassociateRepositories",
            request(source, associated, registry_id),
            "RepositoryNotFoundException",
            case,
        )
        .await;
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the repository-level miss, got {body}"
        );
        // The association this registry does hold is untouched by the miss.
        assert_pair_intact(&router, case).await;
    }
}

/// Rule 3: two repositories that exist but are not associated with each other cannot be
/// disassociated.
#[tokio::test]
async fn repositories_that_are_not_associated_cannot_be_disassociated() {
    // Each row differs in WHY the pair is not an association: the free end is paired with
    // another premium repository, the premium end is in no association at all, and the pair
    // is named in the other direction.
    let rows: [PairRow; 3] = [
        (
            "a free repository paired with another premium repository",
            (FREE_REPOSITORY, FREE),
            (UNPAIRED_PREMIUM_REPOSITORY, PREMIUM),
        ),
        (
            "a premium repository in no association at all",
            (UNPAIRED_PREMIUM_REPOSITORY, PREMIUM),
            (FREE_REPOSITORY, FREE),
        ),
        (
            "a premium repository paired with another free repository",
            (SECOND_FREE_REPOSITORY, FREE),
            (PREMIUM_REPOSITORY, PREMIUM),
        ),
    ];
    for (case, source, associated) in rows {
        let (router, _engine) = registry().await;
        let body = refused(
            &router,
            "DisassociateRepositories",
            request(source, associated, None),
            "AssociationNotFoundException",
            case,
        )
        .await;
        assert_eq!(
            error_message(&body),
            not_associated(source, associated),
            "case {case:?}: expected the association-level miss, got {body}"
        );
        assert_pair_intact(&router, case).await;
    }
}

/// Rule 4: breaking the association clears it on both ends, from either direction, and a
/// second call for the pair is then refused.
#[tokio::test]
async fn disassociating_clears_the_pair_on_both_ends() {
    // The two directions one association can be named in: either end may be the source.
    let rows: [PairRow; 2] = [
        (
            "the free repository as the source",
            (FREE_REPOSITORY, FREE),
            (PREMIUM_REPOSITORY, PREMIUM),
        ),
        (
            "the premium repository as the source",
            (PREMIUM_REPOSITORY, PREMIUM),
            (FREE_REPOSITORY, FREE),
        ),
    ];
    for (case, source, associated) in rows {
        let (router, _engine) = registry().await;
        // The pair is really held before the call, as the registry itself reports it.
        assert_pair_intact(&router, case).await;

        let answered = ok(
            &router,
            "DisassociateRepositories",
            request(source, associated, None),
            case,
        )
        .await;
        // The response states the association that was removed, under this registry's id.
        for (member, expected) in [
            ("registryId", REGISTRY_ID),
            ("repositoryName", source.0),
            ("repositoryType", source.1),
            ("associatedRepositoryName", associated.0),
            ("associatedRepositoryType", associated.1),
        ] {
            let actual = text(&answered, &[member], case);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {member} {expected:?}, got {actual:?} in {answered}"
            );
        }

        // Both ends report no association afterwards, read back over the front door.
        for repository in [FREE_REPOSITORY, PREMIUM_REPOSITORY] {
            let reported = reported_association(&router, repository, case).await;
            assert_eq!(
                reported, None,
                "case {case:?}: expected {repository} to report no association, got {reported:?}"
            );
        }
        // The repository that was never in this pair keeps its own standing.
        let unpaired = reported_association(&router, UNPAIRED_PREMIUM_REPOSITORY, case).await;
        assert_eq!(
            unpaired, None,
            "case {case:?}: expected the unpaired premium repository untouched, got {unpaired:?}"
        );

        // The association is gone, so asking again is the association-level miss rather
        // than a second success.
        let body = refused(
            &router,
            "DisassociateRepositories",
            request(source, associated, None),
            "AssociationNotFoundException",
            case,
        )
        .await;
        assert_eq!(
            error_message(&body),
            not_associated(source, associated),
            "case {case:?}: expected the association-level miss on the second call, got {body}"
        );
    }
}
