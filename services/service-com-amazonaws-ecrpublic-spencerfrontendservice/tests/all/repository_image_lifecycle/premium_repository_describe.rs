// SPDX-License-Identifier: CC0-1.0

//! `DescribePremiumRepositories`: reporting the PREMIUM repositories of this public registry.
//!
//! The rules under test, each stated by the model (`smithy_query(query="operation",
//! operation="DescribePremiumRepositories")` and `smithy_query(query="shape",
//! shape="PremiumRepository")`):
//!
//! 1. The reader reports what the registry HOLDS in the premium tier, in the order those
//!    repositories were created: "if this parameter isn't specified, all premium repositories
//!    in the registry are described" (`repositoryNames`) and "repositories in the `DRAFT`,
//!    `AVAILABLE`, and `HIDDEN` states are returned", so no gallery state is filtered out and
//!    each record carries the state the repository is in NOW. A repository of the FREE tier is
//!    never one of them: a repository is addressed by name and tier, and the free tier has its
//!    own reader.
//! 2. `repositoryNames` is a VECTOR of names rather than a filter, so the answer is one record
//!    per element in the order the request named them, a repeated name answered once per
//!    element. A name this registry holds only in the free tier, a name it never held, and a
//!    name looked for in a registry this service does not serve each answer
//!    `RepositoryNotFoundException` — "check the spelling of the specified repository and
//!    ensure that you're performing operations on the correct registry".
//! 3. `maxResults` bounds a page and the returned `nextToken` resumes after it, so a walk of
//!    any page size reports every premium repository exactly once, in one order, and the last
//!    page carries no token.
//! 4. A `nextToken` resumes THE LISTING THAT MINTED IT: a cursor this listing never issued —
//!    malformed, or a well-formed page token minted by another listing of this service — is
//!    refused `InvalidParameterException` with this service's clause for a token it did not
//!    issue, in both directions between the two repository listings. "If you specify
//!    repository names, you can't use maxResults or nextToken", so either beside
//!    `repositoryNames` is refused as well.
//! 5. The read is a report: nothing it answers changes what a later caller sees, and a refused
//!    read changes nothing either.
//!
//! The rows span what the rules generalise over: the `repositoryName` forms the modelled
//! pattern admits, how many Marketplace products a repository is sold under, every gallery
//! state a premium repository can be in, the page sizes from one to past the catalogue's size,
//! where a named element sits in the request and whether it repeats, and the forms a token
//! this listing never minted takes.
//!
//! Every call goes through the front door a client uses. One thing is written into the state
//! struct directly: the registry's premium STANDING, which no operation of this API confers
//! (`CreatePremiumRepository` refuses a registry without it), exactly as the sibling create
//! suite sets it up.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{self as ecr_state};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_message;
use crate::repository_image_lifecycle::{ok, refused, registry_alias, text, REGISTRY_ID};

/// The tier this reader reports, and the tier it never reaches — both values the model
/// declares.
const PREMIUM: &str = ecr_state::PREMIUM_REPOSITORY_TYPE;

/// The gallery states a premium repository can be in, which this reader returns all of.
const DRAFT: &str = ecr_state::REPOSITORY_STATE_DRAFT;

/// See [`DRAFT`].
const AVAILABLE: &str = ecr_state::REPOSITORY_STATE_AVAILABLE;

/// See [`DRAFT`].
const HIDDEN: &str = ecr_state::REPOSITORY_STATE_HIDDEN;

/// A 12-digit account id that is not this registry's, which `RegistryId`'s modelled
/// `^[0-9]{12}$` admits as well-formed input.
const OTHER_REGISTRY: &str = "210987654321";

/// The repository this registry holds in the FREE tier, created over the wire: the name a
/// premium read must not reach.
const FREE_REPOSITORY: &str = "vendor/free-tool";

/// A name this registry holds in neither tier.
const UNHELD_REPOSITORY: &str = "vendor/no-such-tool";

/// The clause this service states for a `nextToken` it never issued, written out here rather
/// than asked of the code under test. The member is the service's own parameter name for the
/// token and the constraint is the verdict on the token supplied.
fn invalid_token_message() -> String {
    format!(
        "Invalid parameter at '{member}' failed to satisfy constraint: '{requirement}'",
        member = "NextToken",
        requirement = "Invalid next token provided",
    )
}

/// What a caller that paged AND named the repositories it wants is told, for the pagination
/// parameter `offending`.
fn pagination_beside_names_message(offending: &str) -> String {
    format!(
        "Invalid parameter at '{offending}' failed to satisfy constraint: 'Cannot provide \
         {offending} if providing RepositoryNames'"
    )
}

/// What a name no premium repository of `registry` answers to is told: the name asked for and
/// the registry it was looked for in.
fn not_found_in(registry: &str, repository: &str) -> String {
    format!(
        "The repository with name '{repository}' does not exist in the registry with id \
         '{registry}'"
    )
}

/// The ARN a premium repository of this registry carries, written out here as the model
/// documents it (`PremiumRepository$repositoryArn`: "the ARN has the format
/// `arn:aws:ecr-public::012345678910:premium-repository/repository-name`") rather than asked
/// of the code under test — ECR Public is partition-wide, so the region segment is empty.
fn premium_arn(repository: &str) -> String {
    format!("arn:aws:ecr-public::{REGISTRY_ID}:premium-repository/{repository}")
}

/// One premium repository to seed: the name a create asks for, the Marketplace products it
/// lists, and the gallery state the registry is then moved to.
struct Seed {
    /// What this row is, named in every assertion it drives.
    case: &'static str,
    /// The `repositoryName` the create asks for.
    name: &'static str,
    /// The `marketplaceProducts` the create lists.
    products: &'static [&'static str],
    /// The states the repository is moved through after the create, each a move
    /// `SetRepositoryState` admits — "a repository can move from `DRAFT` to `AVAILABLE`, and
    /// between `AVAILABLE` and `HIDDEN`" — or empty to leave it in the state a premium
    /// repository is created in.
    moves: &'static [&'static str],
}

/// The premium catalogue these cases read: names spanning the forms `RepositoryName`'s
/// modelled pattern admits (the shortest the length allows, a namespaced name, one carrying
/// every separator, one ending in a digit), product lists from one entry to the ceiling of
/// `MarketplaceProductIdList`, and every gallery state a premium repository can be in.
const SEEDS: &[Seed] = &[
    Seed {
        case: "the shortest name the model admits, one product, left in the created state",
        name: "ab",
        products: &["prod-1"],
        moves: &[],
    },
    Seed {
        case: "a namespaced name, three products, made available",
        name: "vendor/paid-tool",
        products: &["prod-a", "prod_b", "PROD-C"],
        moves: &[AVAILABLE],
    },
    Seed {
        case: "a name carrying every separator, five products, hidden again",
        name: "team.a_b__c--d/app",
        products: &["p1", "p2", "p3", "p4", "p5"],
        moves: &[AVAILABLE, HIDDEN],
    },
    Seed {
        case: "a name ending in a digit, two products, left in the created state",
        name: "vendor/paid2",
        products: &["Prod-1", "prod-1"],
        moves: &[],
    },
];

/// The state the registry holds a seeded repository in once every move has been made: the
/// last state it was moved to, or the state it was created in when it was moved nowhere.
fn seeded_state(seed: &Seed) -> &'static str {
    seed.moves.last().copied().unwrap_or(DRAFT)
}

/// A router with just this service mounted on a fresh engine, whose registry HOLDS the
/// standing premium repositories rest on.
///
/// The standing is conferred outside this API — no operation of this service grants it — so a
/// registry that holds it is written into the store, exactly as the sibling create suite does
/// it.
fn registry() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let state = ecr_state::service_state(&*engine).expect("the ecr-public store is reachable");
    state.lock().premium_vendor_standing = true;
    let mut router = MultiServiceRouter::new();
    // The signature is not what these cases are about; the credential scope the shared
    // helpers sign with still routes the request to `ecr-public`.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Seed the catalogue [`SEEDS`] describes, with one FREE repository created between two
/// premium ones so the free tier is held beside them, and answer the premium names in the
/// order they were created.
async fn seeded_registry(router: &MultiServiceRouter) -> Vec<String> {
    let mut created = Vec::new();
    for (position, seed) in SEEDS.iter().enumerate() {
        if position == 1 {
            ok(
                router,
                "CreateRepository",
                json!({"repositoryName": FREE_REPOSITORY}),
                "the free repository beside the premium ones",
            )
            .await;
        }
        ok(
            router,
            "CreatePremiumRepository",
            json!({"repositoryName": seed.name, "marketplaceProducts": seed.products}),
            seed.case,
        )
        .await;
        for state in seed.moves {
            ok(
                router,
                "SetRepositoryState",
                json!({
                    "repositoryName": seed.name,
                    "repositoryType": PREMIUM,
                    "state": state,
                }),
                seed.case,
            )
            .await;
        }
        created.push(seed.name.to_string());
    }
    created
}

/// The records one `DescribePremiumRepositories` call reports, as the array the response
/// carries.
async fn described(router: &MultiServiceRouter, body: Value, case: &str) -> Vec<Value> {
    let answered = ok(router, "DescribePremiumRepositories", body, case).await;
    answered["repositories"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a repositories array, got {answered}"))
        .clone()
}

/// The `repositoryName` of every record one call reports, in the order it reported them.
async fn described_names(router: &MultiServiceRouter, body: Value, case: &str) -> Vec<String> {
    described(router, body, case)
        .await
        .iter()
        .map(|record| {
            record["repositoryName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a name in {record}"))
                .to_string()
        })
        .collect()
}

/// Walk the whole listing `page_size` records at a time, answering the names in the order the
/// pages reported them.
///
/// The walk is bounded by a count far above the pages this catalogue can take, so a listing
/// that never ends fails the case instead of running forever.
async fn walk(router: &MultiServiceRouter, page_size: i64, case: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for _page in 0..64 {
        let mut body = json!({"maxResults": page_size});
        if let Some(token) = token.as_deref() {
            body["nextToken"] = json!(token);
        }
        let answered = ok(router, "DescribePremiumRepositories", body, case).await;
        let page = answered["repositories"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected an array, got {answered}"))
            .clone();
        assert!(
            page.len() <= page_size as usize,
            "case {case:?}: expected at most {page_size} records in a page, got {}",
            page.len()
        );
        for record in &page {
            names.push(
                record["repositoryName"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a name in {record}"))
                    .to_string(),
            );
        }
        match answered["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return names,
        }
    }
    panic!("case {case:?}: the paged walk never reached a page without a continuation token")
}

/// Rule 1: the reader reports what this registry holds in the premium tier, in creation order,
/// each record carrying the whole `PremiumRepository` shape the create minted and the state the
/// repository is in now — and never a repository of the free tier.
#[tokio::test]
async fn every_premium_repository_the_registry_holds_is_reported_in_creation_order() {
    let router = registry();
    let created = seeded_registry(&router).await;
    let alias = registry_alias();

    let case = "the whole premium catalogue";
    let records = described(&router, json!({}), case).await;
    let reported: Vec<String> = records
        .iter()
        .map(|record| text(record, &["repositoryName"], case))
        .collect();
    assert_eq!(
        reported, created,
        "case {case:?}: expected the premium repositories in the order they were created, \
         got {reported:?}"
    );

    for (record, seed) in records.iter().zip(SEEDS) {
        let case = seed.case;
        assert_eq!(
            record["repositoryArn"].as_str(),
            Some(premium_arn(seed.name).as_str()),
            "case {case:?}: expected the premium tier's own ARN, got {record}"
        );
        assert_eq!(
            record["registryId"].as_str(),
            Some(REGISTRY_ID),
            "case {case:?}: expected the registry this service serves, got {record}"
        );
        assert_eq!(
            record["state"].as_str(),
            Some(seeded_state(seed)),
            "case {case:?}: expected the state this registry holds the repository in, \
             got {record}"
        );
        assert_eq!(
            record["marketplaceProducts"],
            json!(seed.products),
            "case {case:?}: expected the products the create listed, in order, got {record}"
        );
        assert!(
            record["associatedRepositories"].is_null(),
            "case {case:?}: expected a repository in no association to report none, got {record}"
        );
        let uri = text(record, &["repositoryUri"], case);
        assert!(
            uri.ends_with(&format!("/{alias}/{name}", name = seed.name)),
            "case {case:?}: expected a URI under this registry's alias, got {uri:?}"
        );
        assert!(
            record["createdAt"].is_number(),
            "case {case:?}: expected a createdAt instant, got {record}"
        );
    }

    // The free tier is held beside the premium one and is reported by its own reader alone.
    let premium_names: BTreeSet<String> = reported.iter().cloned().collect();
    assert!(
        !premium_names.contains(FREE_REPOSITORY),
        "case {case:?}: expected no free repository among the premium records, got {reported:?}"
    );
    let free = ok(
        &router,
        "DescribeRepositories",
        json!({"repositoryNames": [FREE_REPOSITORY]}),
        case,
    )
    .await;
    assert_eq!(
        free["repositories"][0]["repositoryName"].as_str(),
        Some(FREE_REPOSITORY),
        "case {case:?}: expected the free repository to be held all the same, got {free}"
    );
}

/// Rule 1, read against the create that minted each record: a later reader answers from the
/// stored record rather than from the create's own response, so both agree member by member.
#[tokio::test]
async fn a_premium_create_is_reported_back_by_the_premium_reader() {
    let router = registry();
    for seed in SEEDS {
        let case = seed.case;
        let created = ok(
            &router,
            "CreatePremiumRepository",
            json!({"repositoryName": seed.name, "marketplaceProducts": seed.products}),
            case,
        )
        .await;
        let minted = created["premiumRepository"].clone();
        let records = described(
            &router,
            json!({"repositoryNames": [seed.name]}),
            case,
        )
        .await;
        assert_eq!(
            records.len(),
            1,
            "case {case:?}: expected exactly the repository that was named, got {records:?}"
        );
        assert_eq!(
            records[0], minted,
            "case {case:?}: expected the reader to answer the record the create minted, \
             got {record}",
            record = records[0]
        );
    }
}

/// Rule 2: a request naming repositories answers one record per element, in request order and
/// once per element, and a name no premium repository of the registry answers to is refused.
#[tokio::test]
async fn naming_repositories_answers_one_record_per_element_in_request_order() {
    let router = registry();
    seeded_registry(&router).await;
    let first = SEEDS[0].name;
    let last = SEEDS[SEEDS.len() - 1].name;

    let rows: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
        ("one name", vec![first], vec![first]),
        (
            "two names in an order the catalogue does not hold them in",
            vec![last, first],
            vec![last, first],
        ),
        (
            "a name repeated, answered once per element",
            vec![first, last, first],
            vec![first, last, first],
        ),
        (
            "every name the catalogue holds",
            SEEDS.iter().map(|seed| seed.name).collect(),
            SEEDS.iter().map(|seed| seed.name).collect(),
        ),
    ];
    for (case, named, expected) in rows {
        let reported = described_names(
            &router,
            json!({"repositoryNames": named}),
            case,
        )
        .await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected one record per element in request order, got {reported:?}"
        );
    }

    // A name this registry holds no PREMIUM repository under is not found, whichever way it
    // misses, and the clause names the registry the look-up was made in.
    let misses: Vec<(&str, Value, String)> = vec![
        (
            "a name held in the free tier alone",
            json!({"repositoryNames": [FREE_REPOSITORY]}),
            not_found_in(REGISTRY_ID, FREE_REPOSITORY),
        ),
        (
            "a name this registry never held",
            json!({"repositoryNames": [UNHELD_REPOSITORY]}),
            not_found_in(REGISTRY_ID, UNHELD_REPOSITORY),
        ),
        (
            "a held name looked for in a registry this service does not serve",
            json!({"repositoryNames": [first], "registryId": OTHER_REGISTRY}),
            not_found_in(OTHER_REGISTRY, first),
        ),
        (
            "the first missing name of several, reported in request order",
            json!({"repositoryNames": [first, UNHELD_REPOSITORY, FREE_REPOSITORY]}),
            not_found_in(REGISTRY_ID, UNHELD_REPOSITORY),
        ),
    ];
    for (case, body, expected) in misses {
        let refusal = refused(
            &router,
            "DescribePremiumRepositories",
            body,
            "RepositoryNotFoundException",
            case,
        )
        .await;
        let actual = error_message(&refusal);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // And a registry this service DOES serve, named by its account id, is the registry whose
    // premium repositories are described.
    let case = "the registry named by its own account id";
    let reported = described_names(&router, json!({"registryId": REGISTRY_ID}), case).await;
    assert_eq!(
        reported,
        SEEDS.iter().map(|seed| seed.name.to_string()).collect::<Vec<String>>(),
        "case {case:?}: expected the catalogue of this registry, got {reported:?}"
    );
}

/// Rule 3: `maxResults` bounds a page and the token resumes after it, so a walk of any page
/// size reports every premium repository exactly once in one order.
#[tokio::test]
async fn a_paged_walk_reports_every_premium_repository_exactly_once() {
    let router = registry();
    let created = seeded_registry(&router).await;

    // Page sizes spanning one record a page, a size the catalogue divides by, one it does not,
    // exactly its size, one past it, and the ceiling the model admits.
    for page_size in [1_i64, 2, 3, created.len() as i64, created.len() as i64 + 1, 1000] {
        let case = format!("a walk {page_size} records at a time");
        let walked = walk(&router, page_size, &case).await;
        assert_eq!(
            walked, created,
            "case {case:?}: expected every premium repository exactly once, in creation \
             order, got {walked:?}"
        );
    }

    // A page that ends the listing carries no continuation token, and one that does not ends
    // on a token that resumes AFTER it rather than restarting.
    let case = "the first page of two records";
    let first = ok(
        &router,
        "DescribePremiumRepositories",
        json!({"maxResults": 2}),
        case,
    )
    .await;
    let token = first["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a continuation token, got {first}"))
        .to_string();
    let resumed = described_names(
        &router,
        json!({"maxResults": 2, "nextToken": token}),
        case,
    )
    .await;
    assert_eq!(
        resumed,
        created[2..].to_vec(),
        "case {case:?}: expected the page after the first two records, got {resumed:?}"
    );
}

/// Rule 4: a cursor this listing never minted is refused with this service's token clause —
/// including a well-formed page token the OTHER repository listing minted, in both directions —
/// and a page size or a cursor beside `repositoryNames` is refused as well.
#[tokio::test]
async fn a_token_this_listing_never_minted_is_refused() {
    let router = registry();
    let created = seeded_registry(&router).await;
    let expected = invalid_token_message();

    // Every form a token this listing never issued can take: not hex at all, odd-length hex,
    // hex that decodes to bytes that are not text, a cursor from some other service, one
    // carrying punctuation, one far longer than any this service mints, and well-formed text
    // naming a key no page of this listing could have ended on.
    let never_issued: Vec<(&str, String)> = vec![
        ("not hex at all", "not-hex".to_string()),
        ("odd-length hex", "abc".to_string()),
        ("hex that decodes to bytes that are not text", "ff".to_string()),
        (
            "a base64 cursor from some other service",
            "bmV2ZXItaXNzdWVkLWN1cnNvcg==".to_string(),
        ),
        ("a token carrying whitespace and punctuation", "page 2 of 5?".to_string()),
        ("a token far longer than any this service mints", "zq".repeat(512)),
        (
            "a well-formed token naming a key of no listing at all",
            hex::encode("not-a-page-of-this-listing"),
        ),
        (
            "a well-formed token naming a repository by name",
            hex::encode(created[0].as_str()),
        ),
    ];
    for (form, token) in never_issued {
        let case = format!("DescribePremiumRepositories, {form}");
        let refusal = refused(
            &router,
            "DescribePremiumRepositories",
            json!({"nextToken": token}),
            "InvalidParameterException",
            &case,
        )
        .await;
        let actual = error_message(&refusal);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(created[0].as_str()),
            "case {case:?}: the clause must state nothing of this registry, got {actual:?}"
        );
    }

    // The two repository listings of this service mint cursors in their OWN key spaces: each
    // refuses the other's token rather than serving it as a silent page.
    let case = "a page token minted by the free-tier repository listing";
    let free_page = ok(
        &router,
        "DescribeRepositories",
        json!({"maxResults": 1}),
        case,
    )
    .await;
    let free_token = free_page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a token, got {free_page}"))
        .to_string();
    let refusal = refused(
        &router,
        "DescribePremiumRepositories",
        json!({"nextToken": free_token}),
        "InvalidParameterException",
        case,
    )
    .await;
    let actual = error_message(&refusal);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );

    let case = "a page token minted by the premium repository listing";
    let premium_page = ok(
        &router,
        "DescribePremiumRepositories",
        json!({"maxResults": 1}),
        case,
    )
    .await;
    let premium_token = premium_page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a token, got {premium_page}"))
        .to_string();
    let refusal = refused(
        &router,
        "DescribeRepositories",
        json!({"nextToken": premium_token}),
        "InvalidParameterException",
        case,
    )
    .await;
    let actual = error_message(&refusal);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );

    // A request that names the repositories it wants is not a scan to page through.
    let beside: Vec<(&str, Value, String)> = vec![
        (
            "a page size beside the names",
            json!({"repositoryNames": [created[0]], "maxResults": 2}),
            pagination_beside_names_message("MaxResults"),
        ),
        (
            "a cursor beside the names",
            json!({"repositoryNames": [created[0]], "nextToken": hex::encode("anything")}),
            pagination_beside_names_message("NextToken"),
        ),
    ];
    for (case, body, expected) in beside {
        let refusal = refused(
            &router,
            "DescribePremiumRepositories",
            body,
            "InvalidParameterException",
            case,
        )
        .await;
        let actual = error_message(&refusal);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// Rule 5: reading the premium catalogue — and being refused a read of it — changes nothing a
/// later caller sees.
#[tokio::test]
async fn reading_the_premium_catalogue_changes_nothing() {
    let router = registry();
    let created = seeded_registry(&router).await;

    let case = "the catalogue before the reads";
    let before = described(&router, json!({}), case).await;

    // Every shape of read this suite drives, including the refused ones.
    walk(&router, 1, "a walk of the whole catalogue").await;
    described(&router, json!({"repositoryNames": [created[0]]}), case).await;
    refused(
        &router,
        "DescribePremiumRepositories",
        json!({"nextToken": "not-hex"}),
        "InvalidParameterException",
        case,
    )
    .await;
    refused(
        &router,
        "DescribePremiumRepositories",
        json!({"repositoryNames": [UNHELD_REPOSITORY]}),
        "RepositoryNotFoundException",
        case,
    )
    .await;

    let case = "the catalogue after the reads";
    let after = described(&router, json!({}), case).await;
    assert_eq!(
        after, before,
        "case {case:?}: expected the reads to change no record, got {after:?}"
    );

    // And a fresh walk still starts at the first record rather than where an earlier one
    // stopped.
    let case = "the first page after the reads";
    let first = described_names(&router, json!({"maxResults": 1}), case).await;
    assert_eq!(
        first,
        vec![created[0].clone()],
        "case {case:?}: expected the walk to restart at the first record, got {first:?}"
    );
}
