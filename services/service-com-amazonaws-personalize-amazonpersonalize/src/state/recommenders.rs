// SPDX-License-Identifier: CC0-1.0

//! The RECOMMENDERS a Domain dataset group holds: what `CreateRecommender` persists, what
//! `DescribeRecommender` rebuilds a [`Recommender`] from, and which domain use case each
//! Domain recipe is deployed as on the inference plane.
//!
//! A recommender is the Domain dataset group counterpart of a campaign: "You create
//! recommenders for a Domain dataset group and specify the recommender's Amazon Resource
//! Name (ARN) when you make a GetRecommendations request" (`CreateRecommender` doc). So it
//! is deployed the way a campaign is — the create reads the group's own records, keeps the
//! catalog it fitted, and registers it with the inference registry the Amazon Personalize
//! Runtime handlers serve from — while its recipe is "a Domain dataset group use case"
//! rather than a recipe a solution trains with.
//!
//! `status` is NOT stored: the model documents the progression "CREATE PENDING > CREATE
//! IN_PROGRESS > ACTIVE", so it is a function of the clock and is derived from `active_at`
//! on every read ([`crate::state::creation_status`]), exactly as it is for every other
//! resource of this service.

use std::time::SystemTime;

use crate::ops::types::{Recommender, RecommenderConfig, Tag};
use crate::state::{creation_status, timestamp_of};

/// What `CreateRecommender` persists, and what `DescribeRecommender` reconstructs a
/// [`Recommender`] from.
///
/// The recommender the INFERENCE plane serves is the one `CreateRecommender` registered in
/// the Amazon Personalize Runtime registry; this record is the control plane's own view of
/// it, and both carry the same due instant, so what `DescribeRecommender` reports ACTIVE is
/// exactly what the runtime serves.
#[derive(Debug, Clone)]
pub struct RecommenderRecord {
    pub name: String,
    pub recommender_arn: String,
    pub dataset_group_arn: String,
    /// "The Amazon Resource Name (ARN) of the recipe (Domain dataset group use case) that
    /// the recommender was created for" (`smithy_query(query="shape",
    /// shape="Recommender")`).
    pub recipe_arn: String,
    /// The region the Domain dataset group's ARN is scoped to, so a recommender of a group
    /// is minted in the SAME region as its group whichever region the create is signed
    /// for.
    pub region: String,
    /// "The configuration details of the recommender" as it stands, which is the
    /// configuration the create supplied with the service's own default filled in
    /// ([`effective_config`]): a recommender always has a provisioned minimum, so every
    /// read reports one rather than leaving the caller unable to tell the default from
    /// unknown.
    pub recommender_config: RecommenderConfig,
    /// How many catalog entries this recommender's copy in the inference registry holds:
    /// what it costs the engine, measured against
    /// [`crate::state::pipeline::MAX_RETAINED_CATALOG_ENTRIES`].
    pub catalog_entries: usize,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The instant the clock owes this recommender its terminal status.
    pub active_at: SystemTime,
    pub tags: Vec<Tag>,
}

/// A recommender's ARN: `arn:aws:personalize:<region>:<account>:recommender/<name>`.
///
/// Derived from the name, the way every ARN this service mints is, so a recommender
/// deleted and created again under the same name is never handed two ARNs that are both
/// "current".
pub fn recommender_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn("personalize", region, &format!("recommender/{name}"))
}

/// The baseline recommendation request throughput a recommender is provisioned with when
/// the create asks for none: "The default minRecommendationRequestsPerSecond is 1"
/// (`CreateRecommender` doc).
pub const DEFAULT_MIN_RECOMMENDATION_REQUESTS_PER_SECOND: i32 = 1;

/// The configuration a recommender created with `requested` carries: what the request
/// asked for, with the service's own default minimum filled in where it asked for none.
///
/// Every other member is left exactly as the request wrote it — the service documents a
/// default for the provisioned minimum alone — so a read reports the configuration the
/// recommender actually runs under rather than a reworded copy of the request.
pub fn effective_config(requested: Option<&RecommenderConfig>) -> RecommenderConfig {
    let mut config = requested.cloned().unwrap_or_default();
    config.min_recommendation_requests_per_second = Some(
        config
            .min_recommendation_requests_per_second
            .unwrap_or(DEFAULT_MIN_RECOMMENDATION_REQUESTS_PER_SECOND),
    );
    config
}

/// Which domain USE CASE each Domain dataset group recipe is, as the inference plane names
/// it.
///
/// A recommender's recipe "is a Domain dataset group use case"
/// (`CreateRecommender$recipeArn`), and the inference plane keys the input a
/// `GetRecommendations` against a recommender requires on the use case's published name
/// (`RECOMMENDER_USE_CASES` in the Amazon Personalize Runtime crate's state), while the
/// control plane names the same use case by
/// the recipe ARN it is published under ([`crate::state::pipeline::RECIPES`]). This is the
/// correspondence between those two names, and nothing else: each ARN here is a domained
/// entry of that catalog, and each use case here is an entry of the runtime's — which the
/// suite below checks, so neither catalog can gain a domain use case the other does not
/// know.
pub const USE_CASE_OF_RECIPE: &[(&str, &str)] = &[
    // ECOMMERCE
    (
        "arn:aws:personalize:::recipe/aws-ecomm-popular-items-by-views",
        "Most viewed",
    ),
    (
        "arn:aws:personalize:::recipe/aws-ecomm-popular-items-by-purchases",
        "Best sellers",
    ),
    (
        "arn:aws:personalize:::recipe/aws-ecomm-frequently-bought-together",
        "Frequently bought together",
    ),
    (
        "arn:aws:personalize:::recipe/aws-ecomm-customers-who-viewed-x-also-viewed",
        "Customers who viewed X also viewed",
    ),
    (
        "arn:aws:personalize:::recipe/aws-ecomm-recommended-for-you",
        "Recommended for you",
    ),
    // VIDEO_ON_DEMAND
    (
        "arn:aws:personalize:::recipe/aws-vod-most-popular",
        "Most popular",
    ),
    (
        "arn:aws:personalize:::recipe/aws-vod-trending-now",
        "Trending now",
    ),
    (
        "arn:aws:personalize:::recipe/aws-vod-because-you-watched-x",
        "Because you watched X",
    ),
    (
        "arn:aws:personalize:::recipe/aws-vod-more-like-x",
        "More like X",
    ),
    (
        "arn:aws:personalize:::recipe/aws-vod-top-picks",
        "Top picks for you",
    ),
];

/// The domain use case `recipe_arn` is, or `None` when it is no Domain dataset group use
/// case at all — which is every recipe a CUSTOM solution trains with.
pub fn use_case_of_recipe(recipe_arn: &str) -> Option<&'static str> {
    USE_CASE_OF_RECIPE
        .iter()
        .find(|(arn, _)| *arn == recipe_arn)
        .map(|(_, use_case)| *use_case)
}

/// The `Recommender` `DescribeRecommender` returns for a stored record.
///
/// `failureReason` and `latestRecommenderUpdate` are the members a recommender has only
/// once something gave it one: the create above either refuses or completes, so no stored
/// recommender carries a failure, and "Provides a summary of the latest updates to the
/// recommender" is nothing until `UpdateRecommender` applies one. `modelMetrics` is the
/// evaluation of a trained model, and this emulator runs no evaluation, so it reports none
/// rather than numbers nothing measured.
pub fn recommender_of(record: &RecommenderRecord) -> Recommender {
    Recommender {
        recommender_arn: Some(record.recommender_arn.clone()),
        dataset_group_arn: Some(record.dataset_group_arn.clone()),
        name: Some(record.name.clone()),
        recipe_arn: Some(record.recipe_arn.clone()),
        recommender_config: Some(record.recommender_config.clone()),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        status: Some(creation_status(record.active_at).to_string()),
        failure_reason: None,
        latest_recommender_update: None,
        model_metrics: None,
    }
}

/// What a `CreateRecommender` naming a CUSTOM dataset group answers: "You create
/// recommenders for a Domain dataset group" (`CreateRecommender` doc), and a group created
/// without a domain is not one. The group ARN the request named is the sentence's one
/// variable part.
pub fn custom_dataset_group_message(dataset_group_arn: &str) -> String {
    format!(
        "Dataset group {dataset_group_arn} is a Custom dataset group. Recommenders can only be \
         created in a Domain dataset group."
    )
}

/// What a `CreateRecommender` naming a recipe that is no Domain dataset group use case
/// answers: "Only Domain dataset group use cases can be used to create a recommender"
/// (`CreateRecommender$recipeArn`). The recipe ARN the request named is the sentence's one
/// variable part.
pub fn not_a_use_case_message(recipe_arn: &str) -> String {
    format!(
        "Recipe {recipe_arn} is not a Domain dataset group use case. Only Domain dataset group \
         use cases can be used to create a recommender."
    )
}

/// What a `CreateRecommender` naming a use case of ANOTHER domain than its dataset group's
/// answers: a use case belongs to one domain, and "the domain you specify determines the
/// default schemas for datasets and the use cases available for recommenders"
/// (`CreateDatasetGroup$domain`), so a group's domain is what decides which use cases it
/// takes. The recipe ARN, the domain it is a use case of and the group's own domain are the
/// sentence's variable parts.
pub fn recipe_of_another_domain_message(
    recipe_arn: &str,
    recipe_domain: &str,
    group_domain: &str,
) -> String {
    format!(
        "Recipe {recipe_arn} is a {recipe_domain} use case and cannot be used in a dataset group \
         of domain {group_domain}."
    )
}

#[cfg(test)]
mod tests {
    use super::{effective_config, use_case_of_recipe, USE_CASE_OF_RECIPE};
    use crate::ops::types::RecommenderConfig;
    use crate::state::pipeline::RECIPES;
    use ::service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state as runtime;

    /// RULE: the Domain use cases the control plane publishes and the ones the inference
    /// plane serves are the SAME set, named two ways — so every domained recipe of the
    /// published catalog maps to a use case the runtime knows, and no recipe a custom
    /// solution trains with maps to one.
    #[test]
    fn every_domain_recipe_maps_to_a_use_case_both_planes_know() {
        for entry in RECIPES {
            let mapped = use_case_of_recipe(entry.arn);
            match entry.domain {
                Some(domain) => {
                    let Some(use_case) = mapped else {
                        panic!(
                            "case {:?}: a {domain} use case must map to the use case the \
                             inference plane serves it as, got nothing",
                            entry.arn
                        );
                    };
                    assert!(
                        runtime::use_case_required_input(use_case).is_some(),
                        "case {:?}: expected {use_case:?} to be a use case the inference plane \
                         knows, got none of {:?}",
                        entry.arn,
                        runtime::RECOMMENDER_USE_CASES
                    );
                }
                None => assert!(
                    mapped.is_none(),
                    "case {:?}: a recipe of no domain is no recommender use case, got \
                     {mapped:?}",
                    entry.arn
                ),
            }
        }
        // And the correspondence is onto: the runtime serves exactly these use cases.
        for (use_case, _) in runtime::RECOMMENDER_USE_CASES {
            assert!(
                USE_CASE_OF_RECIPE
                    .iter()
                    .any(|(_, mapped)| mapped == use_case),
                "case {use_case:?}: expected a published Domain recipe for every use case the \
                 inference plane serves, got none"
            );
        }
    }

    /// RULE: a recommender's reported configuration is the one it runs under — the
    /// requested values, with the documented default minimum where the request asked for
    /// none.
    #[test]
    fn the_stored_configuration_fills_in_the_default_minimum_only() {
        // The rows differ in whether a configuration was supplied at all, whether it names
        // the minimum, and what else it carries.
        let rows: Vec<(&str, Option<RecommenderConfig>, i32, Option<bool>)> = vec![
            ("no configuration at all", None, 1, None),
            (
                "a configuration naming no minimum",
                Some(RecommenderConfig {
                    enable_metadata_with_recommendations: Some(true),
                    ..RecommenderConfig::default()
                }),
                1,
                Some(true),
            ),
            (
                "a configuration naming the default minimum",
                Some(RecommenderConfig {
                    min_recommendation_requests_per_second: Some(1),
                    ..RecommenderConfig::default()
                }),
                1,
                None,
            ),
            (
                "a configuration naming a higher minimum",
                Some(RecommenderConfig {
                    min_recommendation_requests_per_second: Some(25),
                    enable_metadata_with_recommendations: Some(false),
                    ..RecommenderConfig::default()
                }),
                25,
                Some(false),
            ),
        ];

        for (case, requested, expected_minimum, expected_metadata) in rows {
            let stored = effective_config(requested.as_ref());
            assert_eq!(
                stored.min_recommendation_requests_per_second,
                Some(expected_minimum),
                "case {case:?}: expected the provisioned minimum {expected_minimum}, got {:?}",
                stored.min_recommendation_requests_per_second
            );
            assert_eq!(
                stored.enable_metadata_with_recommendations, expected_metadata,
                "case {case:?}: expected every other member exactly as requested, got {:?}",
                stored.enable_metadata_with_recommendations
            );
        }
    }
}
