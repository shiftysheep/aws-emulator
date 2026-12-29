// SPDX-License-Identifier: CC0-1.0

//! `CreatePremiumRepository`: putting a PREMIUM repository into this public registry.
//!
//! The rules under test, each stated by the model (`smithy_query(query="operation",
//! operation="CreatePremiumRepository")` and `smithy_query(query="shape",
//! shape="PremiumRepository")`):
//!
//! 1. The create INSERTS a repository of the premium tier into the registry this service
//!    serves and reports it: "the repository starts in the `DRAFT` state, and you make it
//!    available with `SetRepositoryState`", it carries "the list of Amazon Web Services
//!    Marketplace product IDs for the premium repository", and its ARN carries the premium
//!    tier's own resource type — "the ARN has the format
//!    `arn:aws:ecr-public::012345678910:premium-repository/repository-name`"
//!    (`PremiumRepository$repositoryArn`). Every later caller is answered from that record
//!    rather than from the create's own response, which is what the read-backs below check.
//! 2. The create rests on a STANDING of the registry: "your registry must be verified and
//!    have an approved custom registry alias; otherwise, the request fails with
//!    `ValidationException`" — the same standing `DescribeRegistries` reports as `verified`
//!    and `premiumStatus`, which an emulated registry starts WITHOUT. A registry that does
//!    not hold it creates nothing, and the refusal comes after the request's own parameters
//!    have been read, so a caller is told about a parameter it can correct before a standing
//!    it cannot.
//! 3. "You can't specify the same product ID more than once"
//!    (`CreatePremiumRepositoryRequest$marketplaceProducts`), and
//!    `MarketplaceProductIdList` declares no `@uniqueItems`, so the repeat is refused by the
//!    service: `InvalidParameterException` naming the member the list arrived on. A refused
//!    create leaves the registry holding nothing of that name.
//! 4. A name this registry already holds A PREMIUM REPOSITORY under is refused
//!    `RepositoryAlreadyExistsException` — "the specified repository already exists in the
//!    specified registry. Choose a different repository name, or use the existing repository"
//!    — and the record already held keeps the products the create that inserted it listed,
//!    while a name held in the FREE tier is no collision at all: "you can give a premium
//!    repository the same name as a free repository in the same registry"
//!    (`CreatePremiumRepositoryRequest$repositoryName`).
//!
//! The rows span what rule 1 generalises over: how many products a request lists (the
//! modelled floor of `MarketplaceProductIdList`, a count between, and its ceiling), the forms
//! a `MarketplaceProductId` takes (`^[A-Za-z0-9_-]+$` with `@length(1..255)`: hyphen,
//! underscore, both letter cases, and the longest the length admits), the forms
//! `RepositoryName`'s pattern admits, and a request with and without catalog data and tags.
//! Rule 3's rows span where the repeat sits in the list, how many entries repeat, and the
//! forms the repeated id takes (punctuation, both letter cases, the longest `@length`
//! admits) — the clause names the member and nothing of the ids either way; two ids
//! differing only in letter case are two products, which rule 1's table carries.
//!
//! Every call goes through the front door a client uses, and what the registry HOLDS is read
//! back through the premium operations beside this one (`SetRepositoryState`,
//! `DeletePremiumRepository`) and through `DescribeRegistries` for the standing. Two things
//! touch the state struct directly, and each because this API offers no call for it: the
//! registry's premium STANDING is conferred outside this API, so a registry that holds it is
//! set up by writing that one fact; and the Marketplace products of a stored record are read
//! off it, the operation that reports a premium repository
//! (`DescribePremiumRepositories`) being an unimplemented scaffold that owns its own issue.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{self as ecr_state};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_message;
use crate::repository_image_lifecycle::{ok, refused, registry_alias, ARN_PREFIX, REGISTRY_ID};

/// The tier this operation's repositories sit in, and the state a premium repository starts
/// in — both values the model declares.
const PREMIUM: &str = ecr_state::PREMIUM_REPOSITORY_TYPE;

/// See [`PREMIUM`].
const DRAFT: &str = ecr_state::REPOSITORY_STATE_DRAFT;

/// The clause a product list naming one product twice is refused with, written out here
/// rather than asked of the code under test, so a later edit to the wording fails this suite
/// instead of passing it. The member is the one the request spelled
/// (`CreatePremiumRepositoryRequest$marketplaceProducts`); everything after it is fixed text,
/// the rule the list did not satisfy together with the remediation stated with it, and no id
/// the request listed appears anywhere in it.
const DUPLICATE_PRODUCTS_MESSAGE: &str =
    "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'must not \
     contain duplicates. Remove the duplicate product IDs and retry.'";

/// What a create against a registry that does not hold the premium standing is refused with,
/// written out here rather than asked of the code under test. The requirement is the
/// operation's own, stated in words by the model: "your registry must be verified and have an
/// approved custom registry alias; otherwise, the request fails with `ValidationException`".
const UNVERIFIED_REGISTRY_MESSAGE: &str =
    "Your registry must be verified and have an approved custom registry alias.";

/// The ARN a premium repository of this registry carries, written out here as the model
/// documents it (`PremiumRepository$repositoryArn`) rather than asked of the code under test —
/// ECR Public is partition-wide, so the region segment is empty.
fn premium_arn(repository: &str) -> String {
    format!("arn:aws:ecr-public::{REGISTRY_ID}:premium-repository/{repository}")
}

/// What a caller that asked to create a name this registry already holds is told: the name
/// asked for and the registry already holding it.
fn already_exists(repository: &str) -> String {
    format!(
        "The repository with name '{repository}' already exists in the registry with id \
         '{REGISTRY_ID}'"
    )
}

/// A router with just this service mounted on a fresh engine, whose registry HOLDS the
/// standing premium repositories rest on, beside the engine the store is read back from.
///
/// The standing is conferred outside this API — no operation of this service grants it, which
/// is why the suite writes it into the store rather than calling something — so a registry
/// that holds it is the registry the create's own rules are observable on at all.
fn registry() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = bare_registry();
    let state = ecr_state::service_state(&*engine).expect("the ecr-public store is reachable");
    state.lock().premium_vendor_standing = true;
    (router, engine)
}

/// A router with just this service mounted on a fresh engine, exactly as the emulator serves
/// one: a registry WITHOUT the standing premium repositories rest on.
fn bare_registry() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not what these cases are about; the credential scope the shared
    // helpers sign with still routes the request to `ecr-public`.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// What this registry really HOLDS for a premium repository, read off the stored record.
struct HeldPremium {
    /// The gallery state the record is in.
    state: String,
    /// The Marketplace product ids the record carries, in stored order.
    products: Vec<String>,
    /// The resource tags the record carries, keyed by tag key.
    tags: BTreeMap<String, String>,
}

/// The record this registry holds for the PREMIUM repository `repository`, or `None` when it
/// holds no premium repository of that name — the tier is half of which repository a name
/// addresses here, so a record of the free tier answers `None`.
fn held_premium(engine: &Arc<engine::InMemoryEngine>, repository: &str) -> Option<HeldPremium> {
    let state = ecr_state::service_state(&**engine).expect("the ecr-public store is reachable");
    let store = state.lock();
    let held = store.repository_in(repository, PREMIUM)?;
    Some(HeldPremium {
        state: held.premium_state().to_string(),
        products: held.marketplace_products.clone(),
        tags: held.tags.clone(),
    })
}

/// The product ids of one row, as the request carries them.
fn products(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_string()).collect()
}

/// One row of the create table: the request a case makes.
struct CreateRow {
    /// What this row is, named in every assertion it drives.
    case: &'static str,
    /// The `repositoryName` the request asks for.
    name: &'static str,
    /// The `marketplaceProducts` the request lists.
    listed: Vec<String>,
    /// The catalog description the request supplies, or `None` for a request that supplies
    /// no catalog document at all.
    description: Option<&'static str>,
    /// The tag keys the request supplies, each with a value derived from its key.
    tag_keys: Vec<&'static str>,
}

/// Rule 1: a premium create inserts a premium repository this registry then serves, in the
/// state a premium repository starts in and carrying the products the request listed.
#[tokio::test]
async fn a_premium_create_holds_the_repository_the_registry_then_serves() {
    let (router, engine) = registry();
    let alias = registry_alias();
    let longest_product_id = "p".repeat(255);
    let rows = vec![
        CreateRow {
            case: "one product, the shortest name the model admits, nothing else",
            name: "ab",
            listed: products(&["prod-1"]),
            description: None,
            tag_keys: Vec::new(),
        },
        CreateRow {
            case: "three products, a namespaced name, catalog data and tags",
            name: "team/paid-app",
            listed: products(&["prod-a", "prod_b", "PROD-C"]),
            description: Some("paid tooling sold through the Marketplace"),
            tag_keys: vec!["owner", "tier"],
        },
        CreateRow {
            case: "five products, the ceiling of the list, a name carrying every separator",
            name: "team.a_b__c--d/app",
            listed: products(&["p1", "p2", "p3", "p4", "p5"]),
            description: None,
            tag_keys: Vec::new(),
        },
        CreateRow {
            case: "two ids differing only in letter case, which are two products",
            name: "vendor/paid2",
            listed: products(&["Prod-1", "prod-1"]),
            description: None,
            tag_keys: Vec::new(),
        },
        CreateRow {
            case: "a product id of the longest form the modelled length admits",
            name: "vendor/longest-product-id",
            listed: vec![longest_product_id.clone()],
            description: None,
            tag_keys: Vec::new(),
        },
    ];

    for CreateRow {
        case,
        name,
        listed,
        description,
        tag_keys,
    } in rows
    {
        let mut request = json!({"repositoryName": name, "marketplaceProducts": listed});
        if let Some(description) = description {
            request["catalogData"] = json!({"description": description});
        }
        if !tag_keys.is_empty() {
            request["tags"] = json!(tag_keys
                .iter()
                .map(|key| json!({"Key": key, "Value": format!("{key}-value")}))
                .collect::<Vec<Value>>());
        }
        let created = ok(&router, "CreatePremiumRepository", request, case).await;
        let reported = &created["premiumRepository"];

        assert_eq!(
            reported["repositoryName"].as_str(),
            Some(name),
            "case {case:?}: expected the repository that was created, got {created}"
        );
        assert_eq!(
            reported["registryId"].as_str(),
            Some(REGISTRY_ID),
            "case {case:?}: expected the registry this service serves, got {created}"
        );
        assert_eq!(
            reported["repositoryArn"].as_str(),
            Some(premium_arn(name).as_str()),
            "case {case:?}: expected the premium tier's own ARN, got {created}"
        );
        assert_eq!(
            reported["state"].as_str(),
            Some(DRAFT),
            "case {case:?}: expected a premium repository to start in {DRAFT}, got {created}"
        );
        assert_eq!(
            reported["marketplaceProducts"],
            json!(listed),
            "case {case:?}: expected the products the request listed, in order, got {created}"
        );
        assert!(
            reported["associatedRepositories"].is_null(),
            "case {case:?}: expected a new repository to report no association, got {created}"
        );
        let uri = reported["repositoryUri"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a repositoryUri in {created}"))
            .to_string();
        assert!(
            uri.ends_with(&format!("/{alias}/{name}")),
            "case {case:?}: expected a URI under this registry's alias, got {uri:?}"
        );
        let created_at = reported["createdAt"].clone();
        assert!(
            created_at.is_number(),
            "case {case:?}: expected a createdAt instant, got {created}"
        );
        assert_eq!(
            created["catalogData"]["description"].as_str(),
            description,
            "case {case:?}: expected the catalog document the request supplied, got {created}"
        );

        // What the REGISTRY holds, rather than what the create echoed: the record is in the
        // premium tier, in the state a premium repository starts in, carrying the products
        // and the tags the request supplied.
        let held = held_premium(&engine, name)
            .unwrap_or_else(|| panic!("case {case:?}: this registry holds no {name:?}"));
        assert_eq!(
            held.state, DRAFT,
            "case {case:?}: expected the stored record in {DRAFT}, got {:?}",
            held.state
        );
        assert_eq!(
            held.products, listed,
            "case {case:?}: expected the stored products to be the ones listed, got {:?}",
            held.products
        );
        assert_eq!(
            held.tags.len(),
            tag_keys.len(),
            "case {case:?}: expected the tags the request supplied, got {:?}",
            held.tags
        );

        // The premium operations beside this one answer from that record: the state write
        // admits the state the repository is already in, and reports the tier it found it in.
        let state_read = ok(
            &router,
            "SetRepositoryState",
            json!({"repositoryName": name, "repositoryType": PREMIUM, "state": DRAFT}),
            case,
        )
        .await;
        assert_eq!(
            (
                state_read["repositoryName"].as_str(),
                state_read["repositoryType"].as_str(),
                state_read["state"].as_str(),
            ),
            (Some(name), Some(PREMIUM), Some(DRAFT)),
            "case {case:?}: expected the premium repository that was created, got {state_read}"
        );

        // And the delete reports the labels the create minted for it, read off the record
        // rather than recomputed, before taking the repository out of the registry.
        let deleted = ok(
            &router,
            "DeletePremiumRepository",
            json!({"repositoryName": name}),
            case,
        )
        .await;
        assert_eq!(
            (
                deleted["premiumRepository"]["repositoryArn"].as_str(),
                deleted["premiumRepository"]["repositoryUri"].as_str(),
                deleted["premiumRepository"]["createdAt"].clone(),
            ),
            (
                Some(premium_arn(name).as_str()),
                Some(uri.as_str()),
                created_at,
            ),
            "case {case:?}: expected the record the create inserted, got {deleted}"
        );
        assert!(
            held_premium(&engine, name).is_none(),
            "case {case:?}: expected the deleted repository to be gone from the registry"
        );
    }
}

/// Rule 3: a product list naming one product more than once is refused, and the refused
/// create leaves the registry holding nothing of that name.
///
/// Driven on a registry WITHOUT the premium standing, which is the registry this emulator
/// serves: the request's own parameters are read first, so the clause a caller can act on is
/// what comes back rather than the standing refusal of rule 2.
#[tokio::test]
async fn a_product_list_naming_one_product_twice_is_refused_and_creates_nothing() {
    let (router, engine) = bare_registry();
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "the same id twice",
            "vendor/dup-two",
            products(&["prod-1", "prod-1"]),
        ),
        (
            "five ids with one of them repeated",
            "vendor/dup-five",
            products(&["p1", "p2", "p3", "p4", "p2"]),
        ),
        (
            "a repeat in adjacent positions",
            "vendor/dup-adjacent",
            products(&["p1", "p2", "p2"]),
        ),
        (
            "every entry naming the same product",
            "vendor/dup-all",
            products(&["p1", "p1", "p1", "p1", "p1"]),
        ),
        // The id forms `MarketplaceProductId` admits (`^[A-Za-z0-9_-]+$`,
        // `@length(1..255)`): the repeated id is quoted back nowhere, whatever it looks
        // like, so the clause is the same for an id carrying punctuation, mixed case, or
        // the longest the length admits.
        (
            "a repeated id carrying both punctuation characters and both letter cases",
            "vendor/dup-punctuated",
            products(&["Prod_ID-9", "other", "Prod_ID-9"]),
        ),
        (
            "a repeated id of the longest length the member admits",
            "vendor/dup-longest",
            products(&[&"a".repeat(255), &"a".repeat(255)]),
        ),
    ];

    for (case, name, listed) in rows {
        let body = refused(
            &router,
            "CreatePremiumRepository",
            json!({"repositoryName": name, "marketplaceProducts": listed}),
            "InvalidParameterException",
            case,
        )
        .await;
        let message = error_message(&body);
        assert_eq!(
            message, DUPLICATE_PRODUCTS_MESSAGE,
            "case {case:?}: expected {DUPLICATE_PRODUCTS_MESSAGE:?}, got {message:?}"
        );
        assert!(
            held_premium(&engine, name).is_none(),
            "case {case:?}: expected a refused create to hold nothing of {name:?}"
        );
        // And this registry answers for that name the way it answers for one it never held.
        refused(
            &router,
            "DeletePremiumRepository",
            json!({"repositoryName": name}),
            "RepositoryNotFoundException",
            case,
        )
        .await;
    }
}

/// Rule 4: a create of a name this registry already holds a premium repository under is
/// refused, and the record already held keeps the products it was created with — while the
/// same name held in the FREE tier is no collision at all.
#[tokio::test]
async fn a_second_create_of_a_held_premium_name_is_refused_and_changes_nothing() {
    let case = "a premium repository created twice under one name";
    let name = "vendor/paid-tool";
    let (router, engine) = registry();
    ok(
        &router,
        "CreatePremiumRepository",
        json!({"repositoryName": name, "marketplaceProducts": ["prod-first"]}),
        case,
    )
    .await;

    let body = refused(
        &router,
        "CreatePremiumRepository",
        json!({"repositoryName": name, "marketplaceProducts": ["prod-second", "prod-third"]}),
        "RepositoryAlreadyExistsException",
        case,
    )
    .await;
    let message = error_message(&body);
    assert_eq!(
        message,
        already_exists(name),
        "case {case:?}: expected {:?}, got {message:?}",
        already_exists(name)
    );

    let held = held_premium(&engine, name)
        .unwrap_or_else(|| panic!("case {case:?}: this registry holds no {name:?}"));
    assert_eq!(
        held.products,
        vec!["prod-first".to_string()],
        "case {case:?}: expected the refused create to have changed nothing, got {:?}",
        held.products
    );
}

/// Rule 4, the other half: a name this registry holds in the FREE tier is no collision — "you
/// can give a premium repository the same name as a free repository in the same registry" —
/// and the two repositories are held side by side, each addressed by its own tier.
#[tokio::test]
async fn a_premium_create_of_a_name_the_free_tier_holds_is_served() {
    let case = "one name held in both tiers of one registry";
    let name = "vendor/shared-name";
    let (router, engine) = registry();

    let free = ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": name}),
        case,
    )
    .await;
    assert_eq!(
        free["repository"]["repositoryArn"].as_str(),
        Some(format!("{ARN_PREFIX}{name}").as_str()),
        "case {case:?}: expected the free tier's own ARN, got {free}"
    );

    let premium = ok(
        &router,
        "CreatePremiumRepository",
        json!({"repositoryName": name, "marketplaceProducts": ["prod-shared"]}),
        case,
    )
    .await;
    assert_eq!(
        premium["premiumRepository"]["repositoryArn"].as_str(),
        Some(premium_arn(name).as_str()),
        "case {case:?}: expected the premium tier's own ARN, got {premium}"
    );

    // BOTH are held, each under its own tier: the premium one carries the products and the
    // draft state, and the free one is still the repository a tier-less read answers with.
    let held = held_premium(&engine, name)
        .unwrap_or_else(|| panic!("case {case:?}: this registry holds no premium {name:?}"));
    assert_eq!(
        (held.state.as_str(), held.products.as_slice()),
        (DRAFT, ["prod-shared".to_string()].as_slice()),
        "case {case:?}: expected the premium record the create inserted, got {held:?}",
        held = (held.state.clone(), held.products.clone())
    );
    let described = ok(
        &router,
        "DescribeRepositories",
        json!({"repositoryNames": [name]}),
        case,
    )
    .await;
    assert_eq!(
        described["repositories"][0]["repositoryArn"].as_str(),
        Some(format!("{ARN_PREFIX}{name}").as_str()),
        "case {case:?}: expected the free repository of that name to be untouched, got \
         {described}"
    );

    // And the premium delete takes the premium one alone, leaving the free one where it was.
    ok(
        &router,
        "DeletePremiumRepository",
        json!({"repositoryName": name}),
        case,
    )
    .await;
    assert!(
        held_premium(&engine, name).is_none(),
        "case {case:?}: expected the premium repository to be gone"
    );
    let described = ok(
        &router,
        "DescribeRepositories",
        json!({"repositoryNames": [name]}),
        case,
    )
    .await;
    assert_eq!(
        described["repositories"][0]["repositoryArn"].as_str(),
        Some(format!("{ARN_PREFIX}{name}").as_str()),
        "case {case:?}: expected the free repository to outlive the premium one, got {described}"
    );
}

/// Rule 2: the create rests on the registry's own standing, and this emulator's registry
/// starts without it — so a request every other rule admits is refused `ValidationException`,
/// nothing is created, and the standing the refusal rests on is the very one
/// `DescribeRegistries` reports.
#[tokio::test]
async fn a_premium_create_against_a_registry_without_the_standing_is_refused() {
    let case = "a registry that is no verified vendor with an approved custom alias";
    let name = "vendor/unverified-create";
    let (router, engine) = bare_registry();

    // What this registry says about itself: not a verified vendor, and not enabled for
    // premium repositories — the two members the standing decides.
    let registries = ok(&router, "DescribeRegistries", json!({}), case).await;
    assert_eq!(
        (
            registries["registries"][0]["verified"].as_bool(),
            registries["registries"][0]["premiumStatus"].as_str(),
        ),
        (Some(false), Some("DISABLED")),
        "case {case:?}: expected a registry without the premium standing, got {registries}"
    );

    // And a create every other rule admits is refused for that standing, with nothing held.
    let body = refused(
        &router,
        "CreatePremiumRepository",
        json!({"repositoryName": name, "marketplaceProducts": ["prod-1", "prod-2"]}),
        "ValidationException",
        case,
    )
    .await;
    let message = error_message(&body);
    assert_eq!(
        message, UNVERIFIED_REGISTRY_MESSAGE,
        "case {case:?}: expected {UNVERIFIED_REGISTRY_MESSAGE:?}, got {message:?}"
    );
    assert!(
        held_premium(&engine, name).is_none(),
        "case {case:?}: expected a refused create to hold nothing of {name:?}"
    );
    refused(
        &router,
        "DeletePremiumRepository",
        json!({"repositoryName": name}),
        "RepositoryNotFoundException",
        case,
    )
    .await;

    // The same request against a registry that DOES hold the standing is served, and that
    // registry reports the standing it was served on.
    let standing_case = "a registry holding the premium standing";
    let (router, _engine) = registry();
    let registries = ok(&router, "DescribeRegistries", json!({}), standing_case).await;
    assert_eq!(
        (
            registries["registries"][0]["verified"].as_bool(),
            registries["registries"][0]["premiumStatus"].as_str(),
        ),
        (Some(true), Some("ENABLED")),
        "case {standing_case:?}: expected the standing to be reported, got {registries}"
    );
    ok(
        &router,
        "CreatePremiumRepository",
        json!({"repositoryName": name, "marketplaceProducts": ["prod-1", "prod-2"]}),
        standing_case,
    )
    .await;
}
