// SPDX-License-Identifier: CC0-1.0

//! What the published recipe catalog reports, and which of its entries a listing
//! enumerates.
//!
//! A recipe is the SERVICE's resource — no caller creates one — so every property a read
//! reports of one is a published catalog fact, identical for every caller and every
//! account. Two rules follow, and each is a table below:
//!
//!  * each entry reports the instant ITS OWN entry was added to the catalog as
//!    `creationDateTime`, "The date and time (in Unix time) that the recipe was created"
//!    (`smithy_query(query="shape", shape="RecipeSummary")`), so entries added together
//!    report one instant and entries added apart report different ones — never one instant
//!    stamped across entries the catalog gained years apart;
//!  * `lastUpdatedDateTime`, "The date and time (in Unix time) that the recipe was last
//!    updated", is no entry's own date: the service reports ONE instant for every entry a
//!    response carries, later than each entry's own publication and stamped where the read
//!    is served, so it is never an instant fixed when this build was made;
//!  * `ListRecipes` enumerates exactly the entries the published listing enumerates: an
//!    entry the listing leaves out is reported by no page of it, undomained or filtered,
//!    while the service still resolves its ARN — `DescribeRecipe` describes it and
//!    `CreateSolution` may name it — and an ARN that is no catalog entry at all resolves
//!    nowhere.
//!
//! A child module of the pipeline suite rather than a suite of its own because this crate
//! declares each suite by hand in `tests/all.rs`, a file a fix may not edit; the `#[path]`
//! in the parent is what points it into this directory.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use super::{
    catalog_without_the_read_s_own_instant, error_code, error_message, list_recipes_all,
    listed_recipe_arns, summary_named, unlisted_recipe_arns, unpublished_recipe_message, Pipeline,
    ACCOUNT, CLIENT_ERROR_STATUS, DOMAINS, REGION,
};

/// The instant the published catalog reports for an entry of each publication era, in
/// whole seconds since the Unix epoch.
///
/// Hand-written: the model enumerates neither the catalog nor its dates (`creationDateTime`
/// is a plain `Date`, source `smithy_query(query="shape", shape="RecipeSummary")`), so a
/// per-entry instant can only be the one the service publishes for that entry.
///
/// The rows span what the rule generalises over — entries of FIVE publication eras, among
/// them entries added weeks apart in one era and entries added together — and they include
/// recipes of every kind the catalog holds: a recipe the service launched with, a Domain
/// dataset group use case of each domain, the user-segmentation pair, the trend-based
/// entry, the next-generation pair and the newest entry.
const PUBLICATION_INSTANTS: &[(&str, u64)] = &[
    // The catalog's own creation, 2019-06-10T00:00:00Z: every entry it has carried since
    // then reports it, whichever release made that recipe selectable.
    ("aws-sims", 1_560_124_800),
    ("aws-popularity-count", 1_560_124_800),
    ("aws-personalized-ranking", 1_560_124_800),
    ("aws-user-personalization", 1_560_124_800),
    ("aws-similar-items", 1_560_124_800),
    ("aws-ecomm-recommended-for-you", 1_560_124_800),
    ("aws-vod-top-picks", 1_560_124_800),
    // The user-segmentation entries, added weeks APART: 2021-07-15 and 2021-08-25.
    ("aws-item-affinity", 1_626_307_200),
    ("aws-item-attribute-affinity", 1_629_849_600),
    // The trend-based entry, added on its own: 2022-10-01T00:00:00Z.
    ("aws-trending-now", 1_664_582_400),
    // The next-generation entries, added TOGETHER: 2024-01-01T00:00:00Z.
    ("aws-user-personalization-v2", 1_704_067_200),
    ("aws-personalized-ranking-v2", 1_704_067_200),
    // The newest entry: 2024-05-07T00:00:00Z.
    ("aws-semantic-similarity", 1_715_040_000),
];

/// ARNs that are well-formed Personalize recipe ARNs (the modelled `Arn` pattern is checked
/// before the handler runs) and name no catalog entry at all: a user-segmentation recipe
/// the catalog does not hold under that name, and a Domain use case under another name.
const ARNS_NAMING_NO_ENTRY: &[&str] = &[
    "arn:aws:personalize:::recipe/aws-user-segmentation",
    "arn:aws:personalize:::recipe/aws-vod-trending",
];

#[tokio::test]
async fn every_entry_reports_the_instant_its_own_entry_was_added_to_the_catalog() {
    let emulator = Pipeline::new();
    let listed = list_recipes_all(&emulator, None, None).await;

    for (name, published) in PUBLICATION_INSTANTS {
        let summary = summary_named(&listed, name);
        let actual = summary["creationDateTime"].as_f64();
        assert_eq!(
            actual,
            Some(*published as f64),
            "case {name:?}: expected the instant its catalog entry was added, {published}, got \
             {summary}"
        );

        // The describe of that recipe reports the same published instant: one catalog, so
        // a listing and a describe of one entry cannot disagree.
        let arn = format!("arn:aws:personalize:::recipe/{name}");
        let described = emulator
            .control_ok("DescribeRecipe", &json!({"recipeArn": arn}), name)
            .await;
        assert_eq!(
            described["recipe"]["creationDateTime"].as_f64(),
            Some(*published as f64),
            "case {name:?}: expected the describe to report the same published instant, got \
             {described}"
        );
    }

    // Entries added APART report different instants, so no blanket constant is stamped
    // across eras: the rows above hold three distinct instants beside the catalog's own
    // creation.
    let instants: std::collections::BTreeSet<u64> = PUBLICATION_INSTANTS
        .iter()
        .map(|(_, published)| *published)
        .collect();
    assert!(
        instants.len() >= 5,
        "expected the rows to span the catalog's publication eras, got {instants:?}"
    );
}

#[tokio::test]
async fn an_entry_the_published_listing_leaves_out_is_resolvable_but_never_listed() {
    let emulator = Pipeline::new();
    let unlisted = unlisted_recipe_arns();
    assert!(
        !unlisted.is_empty(),
        "expected the catalog to hold at least one entry the published listing leaves out"
    );

    for arn in unlisted {
        // No page of the undomained listing reports it, whatever the page size, and no
        // domain listing does either.
        for max_results in [None, Some(1), Some(2), Some(100)] {
            let reported = listed_recipe_arns(&list_recipes_all(&emulator, None, max_results).await);
            assert!(
                !reported.iter().any(|listed| listed == arn),
                "case {arn:?}: expected no page at maxResults {max_results:?} to report it, got \
                 {reported:?}"
            );
        }
        for domain in DOMAINS {
            let reported =
                listed_recipe_arns(&list_recipes_all(&emulator, Some(domain), None).await);
            assert!(
                !reported.iter().any(|listed| listed == arn),
                "case {arn:?}: expected the {domain} listing not to report it either, got \
                 {reported:?}"
            );
        }

        // It is still a recipe the service RESOLVES: a describe answers with it.
        let described = emulator
            .control_ok("DescribeRecipe", &json!({"recipeArn": arn}), arn)
            .await;
        assert_eq!(
            (
                described["recipe"]["recipeArn"].as_str(),
                described["recipe"]["status"].as_str(),
            ),
            (Some(*arn), Some("ACTIVE")),
            "case {arn:?}: expected a describe to resolve the entry, got {described}"
        );

        // And one a create may name: `CreateSolution` resolves its `recipeArn` before the
        // dataset group it trains on, so naming a group that was never created separates
        // the two refusals — the recipe resolves and the create is refused for the group.
        let group = format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/never-created");
        let (_, body) = emulator
            .control(
                "CreateSolution",
                &json!({
                    "name": "solution-of-an-unlisted-recipe",
                    "datasetGroupArn": group,
                    "recipeArn": arn,
                }),
            )
            .await;
        assert_eq!(
            (
                error_code(&body),
                error_message(&body) == unpublished_recipe_message(arn),
            ),
            ("ResourceNotFoundException".to_string(), false),
            "case {arn:?}: expected the create to get past the recipe and be refused for its \
             dataset group, got {body}"
        );
    }
}

#[tokio::test]
async fn an_arn_naming_no_catalog_entry_resolves_nowhere() {
    let emulator = Pipeline::new();

    for arn in ARNS_NAMING_NO_ENTRY {
        let (status, body) = emulator
            .control("DescribeRecipe", &json!({"recipeArn": arn}))
            .await;
        assert_eq!(
            (status, error_code(&body), error_message(&body)),
            (
                CLIENT_ERROR_STATUS,
                "InvalidInputException".to_string(),
                unpublished_recipe_message(arn),
            ),
            "case {arn:?}: expected the unsupported-recipe refusal, got {status} {body}"
        );

        let group = format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/never-created");
        let (status, body) = emulator
            .control(
                "CreateSolution",
                &json!({
                    "name": "solution-of-an-unknown-recipe",
                    "datasetGroupArn": group,
                    "recipeArn": arn,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body), error_message(&body)),
            (
                CLIENT_ERROR_STATUS,
                "InvalidInputException".to_string(),
                unpublished_recipe_message(arn),
            ),
            "case {arn:?}: expected a create naming it to be refused for the recipe, got {status} \
             {body}"
        );

        // It is reported by no listing either.
        let reported: Vec<String> =
            listed_recipe_arns(&list_recipes_all(&emulator, None, None).await);
        assert!(
            !reported.iter().any(|listed| listed == arn),
            "case {arn:?}: expected no listing to report an ARN the catalog holds no entry for, \
             got {reported:?}"
        );
    }
}

/// The listing and the entries it leaves out PARTITION the catalog: every entry is either
/// enumerated or left out, and nothing the listing reports is both.
#[tokio::test]
async fn the_listing_and_the_entries_it_leaves_out_partition_the_catalog() {
    let emulator = Pipeline::new();
    let reported: Vec<String> = listed_recipe_arns(&list_recipes_all(&emulator, None, None).await);

    let catalog: Vec<&str> =
        service_com_amazonaws_personalize_amazonpersonalize::state::pipeline::RECIPES
            .iter()
            .map(|entry| entry.arn)
            .collect();
    for arn in &catalog {
        let listed = reported.iter().any(|reported| reported == arn);
        let left_out = unlisted_recipe_arns().contains(arn);
        assert_eq!(
            listed, !left_out,
            "case {arn:?}: expected a catalog entry to be reported by the listing exactly when \
             the published listing does not leave it out, listed {listed}"
        );
    }
    for arn in &reported {
        assert!(
            catalog.iter().any(|entry| entry == arn),
            "case {arn:?}: expected every reported recipe to be a catalog entry, got {catalog:?}"
        );
    }
}

/// The per-entry publication instants are a property of the CATALOG, not of a read: a
/// second listing reports the same ones, and nothing about the first listing changed them.
/// Only the last-update member is the read's own instant, so it is left out of the
/// comparison and asserted by
/// [`every_read_reports_its_own_instant_as_the_catalog_s_last_update`].
#[tokio::test]
async fn reading_the_catalog_changes_none_of_its_instants() {
    let emulator = Pipeline::new();
    let first = list_recipes_all(&emulator, None, None).await;
    let again = list_recipes_all(&emulator, None, None).await;
    let first = catalog_without_the_read_s_own_instant(&first);
    let again = catalog_without_the_read_s_own_instant(&again);
    assert_eq!(
        again, first,
        "expected a second listing to report the catalog exactly as the first did"
    );
}

/// How far after the read a reported last-update instant may still fall: a margin for the
/// scheduling between the call and the clock reading taken after it, nothing more, so an
/// instant stamped AHEAD of the read — a constant dated into the future — fails the row too.
/// Nothing sleeps, so the margin is not a timing budget and the host's speed does not decide
/// the outcome.
const CATALOG_READ_WINDOW: Duration = Duration::from_secs(60);

/// How far BEFORE the read a reported instant may fall: the reported value is truncated to
/// the resolution a modelled timestamp carries, so it can land marginally behind the clock
/// reading taken before the call.
const CATALOG_READ_RESOLUTION_ALLOWANCE: Duration = Duration::from_secs(1);

/// `at` as the epoch-seconds number a modelled `Date` member is rendered as.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// `lastUpdatedDateTime` is no entry's own date: the service reports ONE instant for every
/// entry a response carries, later than each entry's own publication and stamped where the
/// read is served — so a read answered now reports now, never an instant written into the
/// build (which falls further into the past with every day the build ages).
///
/// The rows are RESPONSES, differing in what each carries and in which operation serves it:
/// the whole catalog in one page, a listing walked one entry per page, each domain's use
/// cases, and the single-entry read of entries from every publication era.
#[tokio::test]
async fn every_read_reports_its_own_instant_as_the_catalog_s_last_update() {
    let emulator = Pipeline::new();
    let read_from = epoch_seconds(SystemTime::now());

    // `uniform` says whether the row is ONE response: a listing walked a page at a time is
    // several, and each page stamps its own instant.
    let mut responses: Vec<(String, bool, Vec<Value>)> = vec![
        (
            "the undomained listing".to_string(),
            true,
            list_recipes_all(&emulator, None, None).await,
        ),
        (
            "a listing walked one entry per page".to_string(),
            false,
            list_recipes_all(&emulator, None, Some(1)).await,
        ),
    ];
    for domain in DOMAINS {
        responses.push((
            format!("the {domain} listing"),
            true,
            list_recipes_all(&emulator, Some(domain), None).await,
        ));
    }
    for (name, _) in PUBLICATION_INSTANTS {
        let arn = format!("arn:aws:personalize:::recipe/{name}");
        let described = emulator
            .control_ok("DescribeRecipe", &json!({"recipeArn": arn}), name)
            .await;
        responses.push((
            format!("a describe of {name}"),
            true,
            vec![described["recipe"].clone()],
        ));
    }

    let read_until = epoch_seconds(SystemTime::now() + CATALOG_READ_WINDOW);
    let earliest = read_from - CATALOG_READ_RESOLUTION_ALLOWANCE.as_secs_f64();
    for (case, uniform, entries) in &responses {
        assert!(
            !entries.is_empty(),
            "case {case:?}: expected it to report at least one entry"
        );

        let mut reported: Option<f64> = None;
        for entry in entries {
            let name = entry["name"].as_str().unwrap_or("<unnamed>").to_string();
            let date_of = |member: &str| -> f64 {
                entry[member].as_f64().unwrap_or_else(|| {
                    panic!(
                        "case {case:?} / {name:?}: expected {member} to be an epoch-seconds \
                         number, got {entry}"
                    )
                })
            };
            let updated = date_of("lastUpdatedDateTime");
            let created = date_of("creationDateTime");

            assert!(
                (earliest..=read_until).contains(&updated),
                "case {case:?} / {name:?}: expected the instant the read was served, between \
                 {earliest} and {read_until}, got {updated}"
            );
            assert!(
                updated > created,
                "case {case:?} / {name:?}: expected the last-update instant {updated} to be later \
                 than the instant the entry was published, {created}"
            );

            if *uniform {
                match reported {
                    None => reported = Some(updated),
                    Some(first) => assert_eq!(
                        updated, first,
                        "case {case:?} / {name:?}: expected one instant across the whole \
                         response, {first}, got {updated}"
                    ),
                }
            }
        }
    }
}
