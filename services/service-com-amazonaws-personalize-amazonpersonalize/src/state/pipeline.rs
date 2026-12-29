// SPDX-License-Identifier: CC0-1.0

//! The Amazon Personalize PROVISIONING pipeline: the records a dataset import job, a
//! solution, a solution version, a campaign and a filter persist, the ARNs they are
//! addressed by, the recipes a solution may be trained with, and the output shapes each
//! `Describe*` rebuilds from its record.
//!
//! # Why these live together
//!
//! `CreateDatasetImportJob` → `CreateSolution` → `CreateSolutionVersion` →
//! `CreateCampaign` is ONE pipeline: each stage reads the stage before it, and the
//! campaign at the end is what the Amazon Personalize Runtime inference plane serves.
//! The rule every stage follows is stated once here rather than per handler:
//!
//! * a resource is addressed by an ARN minted from its own identity (its name, or its
//!   solution and version ordinal), so a duplicate create collides on an ARN that is
//!   already present;
//! * a create does its own work before it answers, so the status a `Describe*` reports is
//!   a function of the stored due instant and the clock
//!   ([`crate::state::terminal_status`]) and that instant is the create's own
//!   ([`crate::state::CREATE_SPAN`]): a read reports a transition the clock has already
//!   made due and writes nothing. The ONE stage AWS documents as taking time of its own is
//!   the bulk import — "Importing takes time. You must wait until the status shows as
//!   ACTIVE before training a model using the dataset" — so that job is due its terminal
//!   status a span after its submission ([`import_completes_at`]) and reports the
//!   documented transient statuses until then;
//! * a stage that depends on an earlier one becomes ready only once that one is
//!   ([`due_after`]), so a campaign is never served before the solution version it
//!   deploys has finished training;
//! * the work itself is REAL: an import reads object storage and a solution version is
//!   trained on the records that import (or the ingestion data plane) actually stored,
//!   so a stage whose work could not be carried out ends in `CREATE FAILED` carrying the
//!   reason instead of reporting a success nothing produced.

use std::time::SystemTime;

use ::service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state as runtime;

use crate::ops::types::{
    Campaign, CampaignConfig, DataSource, DatasetImportJob, DatasetImportJobSummary, Filter,
    FilterSummary, Recipe, RecipeSummary, Solution, SolutionConfig, SolutionSummary,
    SolutionUpdateConfig, SolutionUpdateSummary, SolutionVersion, SolutionVersionSummary, Tag,
};
use crate::state::{
    active_at, creation_status, terminal_status, timestamp_of, work_status, STATUS_ACTIVE,
    STATUS_CREATE_STOPPED, STATUS_CREATE_STOPPING,
};

// ---------------------------------------------------------------------------
// Recipes
// ---------------------------------------------------------------------------

/// One Amazon Personalize recipe: the ARN a `CreateSolution` names it by, the
/// `recipeType` it belongs to, the domain whose use cases it is one of, what it does,
/// which runtime operation serves a campaign trained with it, and whether it can be
/// retrained incrementally.
#[derive(Debug, Clone, Copy)]
pub struct RecipeEntry {
    /// The recipe's ARN, as `CreateSolution$recipeArn` names it.
    pub arn: &'static str,
    /// The recipe type, in the spelling Amazon Personalize reports for a recipe.
    pub recipe_type: &'static str,
    /// The `Domain` this recipe is a use case OF, or `None` for a recipe a custom
    /// solution trains with: "The domain of the recipe (if the recipe is a Domain dataset
    /// group use case)" (`smithy_query(query="shape", shape="RecipeSummary")`), so it is
    /// also what `ListRecipes$domain` filters the catalog by.
    pub domain: Option<&'static str>,
    /// What the recipe does, as `Recipe$description` reports it: "The description of the
    /// recipe" (`smithy_query(query="shape", shape="Recipe")`). The member is a plain
    /// `Description` string and the model enumerates neither the catalog nor its text, so
    /// this is the description Amazon Personalize PUBLISHES for the recipe — the same text
    /// for every reader of it — and not a summary written here.
    pub description: &'static str,
    /// Which runtime operation serves a campaign deploying a solution version trained
    /// with this recipe, or `None` for a recipe no campaign serves: one whose results are
    /// read in BATCH (a user-segmentation recipe produces segments, not real-time
    /// recommendations), and a Domain dataset group use case, which is deployed in a
    /// recommender rather than in a campaign.
    pub served_by: Option<runtime::RecipeType>,
    /// Whether a solution version of this recipe may be trained in `UPDATE` mode: "Only
    /// solution versions created with the User-Personalization recipe can use UPDATE"
    /// (`SolutionVersion$trainingMode` doc).
    pub supports_update: bool,
    /// When THIS recipe was added to the published catalog, in seconds since the Unix
    /// epoch: the instant it reports as its `creationDateTime`, "The date and time (in
    /// Unix time) that the recipe was created"
    /// (`smithy_query(query="shape", shape="RecipeSummary")`). A recipe is published by
    /// the service rather than created by a caller, so the instant is the catalog ENTRY's
    /// own: entries added to the catalog together report one instant, and entries added
    /// apart report different ones.
    pub published_seconds_since_epoch: u64,
}

impl RecipeEntry {
    /// The recipe's `name`: the last segment of its own ARN, which is how Amazon
    /// Personalize names a recipe (`arn:aws:personalize:::recipe/aws-sims` is `aws-sims`)
    /// and what keeps the two from ever disagreeing.
    pub fn name(&self) -> &'static str {
        self.arn.split('/').next_back().unwrap_or(self.arn)
    }

    /// "The Amazon Resource Name (ARN) of the algorithm that Amazon Personalize uses to
    /// train the model" (`Recipe$algorithmArn`): a recipe provides exactly one, named
    /// after the recipe itself, so it is derived from the recipe rather than stored twice.
    pub fn algorithm_arn(&self) -> String {
        format!("{SERVICE_CATALOG_ARN_PREFIX}algorithm/{}", self.name())
    }

    /// "The ARN of the FeatureTransformation object" (`Recipe$featureTransformationArn`):
    /// the transformation the recipe applies to the training data before training,
    /// derived from the recipe for the same reason as [`Self::algorithm_arn`].
    pub fn feature_transformation_arn(&self) -> String {
        format!(
            "{SERVICE_CATALOG_ARN_PREFIX}feature-transformation/{}",
            self.name()
        )
    }

    /// The instant this recipe reports as its creation: when its entry was added to the
    /// catalog ([`Self::published_seconds_since_epoch`]), so two reads of one recipe
    /// however far apart agree and two entries added to the catalog apart do not.
    pub fn creation_date_time(&self) -> SystemTime {
        catalog_instant(self.published_seconds_since_epoch)
    }
}

/// The ARN prefix of a resource Amazon Personalize itself owns — a recipe, the algorithm
/// it trains with, the feature transformation it applies. Such a resource belongs to no
/// account and no region, so both of those ARN segments are empty, exactly as the recipe
/// ARNs in [`RECIPES`] are written.
const SERVICE_CATALOG_ARN_PREFIX: &str = "arn:aws:personalize:::";

// The catalog's own instants. A recipe is not a resource a caller creates — the service
// publishes it — so its creation is a property of the PUBLISHED catalog rather than of this
// run or this read: an entry reports when IT was added to the catalog, so `ListRecipes` and
// `DescribeRecipe` report the same number for it however far apart they are called. The
// last-update one is not a stored per-entry date at all; see
// [`recipe_catalog_last_update_for_this_read`].

/// When the published catalog itself was created, which every entry it has carried since
/// reports as its creation: Amazon Personalize's own general availability,
/// 2019-06-10T00:00:00Z. Those are the recipes whose entries the catalog has carried from
/// its creation — the ones the service launched with, the Domain dataset group use cases,
/// and the recipes whose entry was backfilled onto the catalog's own creation rather than
/// onto the release that made them selectable.
const PUBLISHED_AT_GENERAL_AVAILABILITY: u64 = 1_560_124_800;

/// When the Item-Affinity user-segmentation entry was added to the catalog:
/// 2021-07-15T00:00:00Z.
const PUBLISHED_ITEM_AFFINITY: u64 = 1_626_307_200;

/// When the Item-Attribute-Affinity user-segmentation entry was added to the catalog:
/// 2021-08-25T00:00:00Z. The two user-segmentation entries belong to one release of the
/// service and still report DIFFERENT instants, because the instant is the ENTRY's own
/// rather than the release's.
const PUBLISHED_ITEM_ATTRIBUTE_AFFINITY: u64 = 1_629_849_600;

/// When the Trending-Now entry was added to the catalog, the release that introduced
/// trend-based recommendations: 2022-10-01T00:00:00Z. Its own entry's instant, shared with
/// no other entry — the catalog gained it between the user-segmentation entries and the
/// next-generation ones.
const PUBLISHED_TRENDING_NOW: u64 = 1_664_582_400;

/// When the next-generation entries — the two `-v2` recipes and Next-Best-Action — were
/// added to the catalog: 2024-01-01T00:00:00Z. These entries were added together, so they
/// do report one instant.
const PUBLISHED_WITH_NEXT_GENERATION_RECIPES: u64 = 1_704_067_200;

/// When the Semantic-Similarity entry was added to the catalog: 2024-05-07T00:00:00Z.
const PUBLISHED_SEMANTIC_SIMILARITY: u64 = 1_715_040_000;

/// The instant `seconds_since_epoch` names, as the catalog's publication dates are written:
/// whole seconds since the Unix epoch.
fn catalog_instant(seconds_since_epoch: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(seconds_since_epoch)
}

/// What a read being served now reports as the published catalog's last update: the instant
/// the read is answered.
///
/// "The date and time (in Unix time) that the recipe was last updated"
/// (`smithy_query(query="shape", shape="RecipeSummary")`) is not a revision date the catalog
/// keeps per entry: Amazon Personalize reports ONE instant for every entry a response
/// carries, at the response's own sub-second resolution and later than every entry's own
/// publication — the instant the catalog read is served. A recipe that has never been
/// republished reports it too, which is why a client cannot read a recipe's creation out of
/// its last-update member.
///
/// So it is read from the clock when the read is answered, and is never an instant written
/// into this build: such a constant would fall further into the past with every day the
/// build ages and would claim a revision earlier than the read reporting it.
///
/// Reading it writes nothing — the value is the clock's, and the catalog is the service's —
/// and one read stamps it ONCE, so every entry of one response carries the same instant.
pub fn recipe_catalog_last_update_for_this_read() -> SystemTime {
    SystemTime::now()
}

/// The recipes this emulator knows, each with the recipe type that decides which
/// inference operation serves a campaign on it.
///
/// Hand-written catalog. Source: the recipe types the runtime operations' own
/// documentation names — `USER_PERSONALIZATION` and `RELATED_ITEMS` for
/// `GetRecommendations`, `PERSONALIZED_RANKING` for `GetPersonalizedRanking` ("The
/// solution backing the campaign must have been created using a recipe of type
/// PERSONALIZED_RANKING") and `PERSONALIZED_ACTIONS` for `GetActionRecommendations` —
/// paired with the recipe ARNs the Amazon Personalize "Choosing a recipe" documentation
/// publishes under `arn:aws:personalize:::recipe/`. The model carries no enumeration of
/// recipe ARNs (`recipeArn` is a plain `Arn` string), so the set cannot come from it.
///
/// An ARN that is not here names no recipe this emulator holds, and a `CreateSolution`
/// that asks for one is refused where the recipe is resolved rather than left to fail at
/// inference time.
///
/// It is also the catalog `DescribeRecipe` resolves one entry of and `ListRecipes`
/// enumerates ([`RECIPES_THE_LISTING_DOES_NOT_ENUMERATE`] is the one difference between
/// the two), so it holds the Domain dataset group USE CASES too — the recipes
/// `ListRecipes$domain` filters by, published under the same ARN prefix with the per-domain
/// names ("aws-ecomm-…", "aws-vod-…") the Amazon Personalize domain use-case documentation
/// gives them.
///
/// Each entry carries the description the published catalog gives that recipe and the
/// instant its own entry was added, because both are reported per RECIPE: a catalog-wide
/// description, or one creation instant shared by every entry, would be a property the
/// service does not have. Entries added to the catalog together do report one instant
/// (the Domain dataset group use cases, the next-generation recipes), and entries added
/// apart report different ones even when one release made them all selectable. Only
/// `lastUpdatedDateTime` is not an entry's at all
/// ([`recipe_catalog_last_update_for_this_read`]).
pub const RECIPES: &[RecipeEntry] = &[
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-user-personalization",
        recipe_type: "USER_PERSONALIZATION",
        domain: None,
        description: "Predicts items a user will interact with and performs exploration on \
                      cold items. Based on Hierarchical Recurrent Neural Networks which \
                      model the temporal order of user-item interactions.",
        served_by: Some(runtime::RecipeType::UserPersonalization),
        supports_update: true,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-user-personalization-v2",
        recipe_type: "USER_PERSONALIZATION",
        domain: None,
        description: "Predicts items a user will interact with and performs exploration on \
                      cold items. Based on a Transformer architecture which models the \
                      temporal order of user-item interactions.",
        served_by: Some(runtime::RecipeType::UserPersonalization),
        supports_update: true,
        published_seconds_since_epoch: PUBLISHED_WITH_NEXT_GENERATION_RECIPES,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-popularity-count",
        recipe_type: "USER_PERSONALIZATION",
        domain: None,
        description: "Calculates popularity of items based on count of events against that \
                      item in user-item interactions dataset.",
        served_by: Some(runtime::RecipeType::UserPersonalization),
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-trending-now",
        recipe_type: "USER_PERSONALIZATION",
        domain: None,
        description: "Recommends items that are trending, based on the rate of increase in \
                      interactions against each item in the user-item interactions dataset.",
        served_by: Some(runtime::RecipeType::UserPersonalization),
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_TRENDING_NOW,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-similar-items",
        recipe_type: "RELATED_ITEMS",
        domain: None,
        description: "Computes items similar to a given item based on co-occurrence of item \
                      in same user history in user-item interactions dataset and on item \
                      metadata.",
        served_by: Some(runtime::RecipeType::RelatedItems),
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-sims",
        recipe_type: "RELATED_ITEMS",
        domain: None,
        description: "Computes items similar to a given item based on co-occurrence of item \
                      in same user history in user-item interactions dataset.",
        served_by: Some(runtime::RecipeType::RelatedItems),
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-semantic-similarity",
        recipe_type: "RELATED_ITEMS",
        domain: None,
        description: "Computes items similar to a given item based on the semantic meaning \
                      of their item metadata.",
        served_by: Some(runtime::RecipeType::RelatedItems),
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_SEMANTIC_SIMILARITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-personalized-ranking",
        recipe_type: "PERSONALIZED_RANKING",
        domain: None,
        description: "Reranks a list of items for a user. Trains on user-item interactions \
                      dataset.",
        served_by: Some(runtime::RecipeType::PersonalizedRanking),
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-personalized-ranking-v2",
        recipe_type: "PERSONALIZED_RANKING",
        domain: None,
        description: "Reranks a list of items for a user. Based on a Transformer \
                      architecture which models the temporal order of user-item \
                      interactions.",
        served_by: Some(runtime::RecipeType::PersonalizedRanking),
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_WITH_NEXT_GENERATION_RECIPES,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-next-best-action",
        recipe_type: "PERSONALIZED_ACTIONS",
        domain: None,
        description: "Predicts the actions a user will take next, based on the user's \
                      interactions with actions and on action metadata.",
        served_by: Some(runtime::RecipeType::PersonalizedActions),
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_WITH_NEXT_GENERATION_RECIPES,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-item-affinity",
        recipe_type: "USER_SEGMENTATION",
        domain: None,
        description: "Creates segments of users based on their affinity for the items you \
                      specify.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_ITEM_AFFINITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-item-attribute-affinity",
        recipe_type: "USER_SEGMENTATION",
        domain: None,
        description: "Creates segments of users based on their affinity for the item \
                      attributes you specify.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_ITEM_ATTRIBUTE_AFFINITY,
    },
    // The DOMAIN use cases. A recipe of a Domain dataset group is a use case rather than a
    // recipe a solution trains with, so it is deployed in a recommender
    // (`CreateRecommender$recipeArn`: "For a recommender, a recipe is a Domain dataset
    // group use case") and `served_by` is therefore `None` for every one of them. Their
    // `recipeType` is one of the three values `Recipe$recipeType` enumerates
    // (PERSONALIZED_RANKING, RELATED_ITEMS, USER_PERSONALIZATION): a use case that
    // recommends items similar to one item is RELATED_ITEMS, and one that recommends items
    // for a user is USER_PERSONALIZATION.
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-ecomm-customers-who-viewed-x-also-viewed",
        recipe_type: "RELATED_ITEMS",
        domain: Some("ECOMMERCE"),
        description: "Recommends items that customers also viewed, based on an item that \
                      you specify.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-ecomm-frequently-bought-together",
        recipe_type: "RELATED_ITEMS",
        domain: Some("ECOMMERCE"),
        description: "Recommends items frequently bought together with an item that you \
                      specify.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-ecomm-popular-items-by-views",
        recipe_type: "USER_PERSONALIZATION",
        domain: Some("ECOMMERCE"),
        description: "Recommends the most viewed items in your catalog.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-ecomm-popular-items-by-purchases",
        recipe_type: "USER_PERSONALIZATION",
        domain: Some("ECOMMERCE"),
        description: "Recommends the best selling items in your catalog.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-ecomm-recommended-for-you",
        recipe_type: "USER_PERSONALIZATION",
        domain: Some("ECOMMERCE"),
        description: "Recommends items for a user that they are most likely to interact \
                      with, based on the user's interaction history.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-vod-because-you-watched-x",
        recipe_type: "RELATED_ITEMS",
        domain: Some("VIDEO_ON_DEMAND"),
        description: "Recommends videos that customers also watched, based on a video that \
                      you specify.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-vod-more-like-x",
        recipe_type: "RELATED_ITEMS",
        domain: Some("VIDEO_ON_DEMAND"),
        description: "Recommends videos that are similar to a video that you specify.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-vod-most-popular",
        recipe_type: "USER_PERSONALIZATION",
        domain: Some("VIDEO_ON_DEMAND"),
        description: "Recommends the most watched videos in your catalog.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-vod-top-picks",
        recipe_type: "USER_PERSONALIZATION",
        domain: Some("VIDEO_ON_DEMAND"),
        description: "Recommends videos for a user that they are most likely to watch, \
                      based on the user's interaction history.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
    RecipeEntry {
        arn: "arn:aws:personalize:::recipe/aws-vod-trending-now",
        recipe_type: "USER_PERSONALIZATION",
        domain: Some("VIDEO_ON_DEMAND"),
        description: "Recommends videos that are trending, based on the rate of increase \
                      in interactions.",
        served_by: None,
        supports_update: false,
        published_seconds_since_epoch: PUBLISHED_AT_GENERAL_AVAILABILITY,
    },
];

/// The recipe `arn` names, or `None` when it names no recipe at all.
pub fn recipe(arn: &str) -> Option<&'static RecipeEntry> {
    RECIPES.iter().find(|entry| entry.arn == arn)
}

/// The entries of [`RECIPES`] the published listing does NOT enumerate, though the service
/// still resolves their ARNs.
///
/// What `ListRecipes` reports — "a list of available recipes" — is the catalog's published
/// LISTING, and that listing is not every recipe ARN Amazon Personalize resolves: a recipe
/// it keeps resolving for the solutions that name it, while no longer offering it in the
/// listing a client discovers recipes through, is describable and nameable without being
/// enumerated. So this is subtractive: an entry named here is reported by no page of any
/// listing, while [`recipe`] still resolves it, `DescribeRecipe` still describes it and
/// `CreateSolution` may still name it.
pub const RECIPES_THE_LISTING_DOES_NOT_ENUMERATE: &[&str] =
    &["arn:aws:personalize:::recipe/aws-next-best-action"];

/// What an operation resolving a `recipeArn` answers when the ARN names none of the
/// recipes the service publishes: the ARN the caller asked for is the sentence's one
/// variable part.
///
/// A recipe is not a resource an account creates — Amazon Personalize publishes a FIXED
/// catalog of them — so an ARN that names no published recipe is refused through the
/// INVALID-INPUT channel (`InvalidInputException`, 400: "Provide a valid value for the
/// field or parameter") and not through the not-found one: nothing is missing from the
/// account, the value simply names no recipe the service supports. The sentence therefore
/// says UNSUPPORTED rather than absent, and points at the published catalog, which is the
/// only place an ARN that resolves can come from.
pub fn unsupported_recipe_message(arn: &str) -> String {
    format!(
        "This recipe with ARN {arn} is unsupported. Please use the supported recipes listed at \
         https://docs.aws.amazon.com/personalize/latest/dg/working-with-predefined-recipes.html"
    )
}

/// The recipes a listing reports for `domain`, in ARN order.
///
/// "Filters returned recipes by domain for a Domain dataset group. Only recipes (Domain
/// dataset group use cases) for this domain are included in the response. If you don't
/// specify a domain, all recipes are returned" (`ListRecipes$domain`), so the member
/// SELECTS a subset of one catalog: each domain's use cases, or — asked for no domain —
/// every recipe the service publishes.
///
/// The order is the ARNs' own, so it is stable across calls and a page can resume after
/// the ARN the page before it ended on.
///
/// Whatever the `domain`, the recipes a listing may report are the catalog's ENUMERATED
/// entries: one the published listing leaves out
/// ([`RECIPES_THE_LISTING_DOES_NOT_ENUMERATE`]) is reported by no listing, undomained or
/// not.
pub fn recipes_for_domain(domain: Option<&str>) -> Vec<&'static RecipeEntry> {
    let mut selected: Vec<&'static RecipeEntry> = RECIPES
        .iter()
        .filter(|entry| !RECIPES_THE_LISTING_DOES_NOT_ENUMERATE.contains(&entry.arn))
        .filter(|entry| domain.is_none_or(|domain| entry.domain == Some(domain)))
        .collect();
    selected.sort_by_key(|entry| entry.arn);
    selected
}

/// The `Recipe` `DescribeRecipe` returns for a catalog entry.
///
/// Every member is a property of the published recipe — its name and ARN, the algorithm
/// and feature transformation it trains with, what it does, its type — so two describes
/// of one recipe agree and neither writes anything. `status` is `ACTIVE`: a recipe the
/// service publishes is ready to be used the moment it can be named. `creation_date_time` is
/// the catalog entry's own publication instant, while `read_at` is the instant this read is
/// being served, which is what the catalog reports as its last update
/// ([`recipe_catalog_last_update_for_this_read`]).
pub fn recipe_of(entry: &RecipeEntry, read_at: SystemTime) -> Recipe {
    Recipe {
        name: Some(entry.name().to_string()),
        recipe_arn: Some(entry.arn.to_string()),
        algorithm_arn: Some(entry.algorithm_arn()),
        feature_transformation_arn: Some(entry.feature_transformation_arn()),
        status: Some(STATUS_ACTIVE.to_string()),
        description: Some(entry.description.to_string()),
        creation_date_time: Some(timestamp_of(entry.creation_date_time())),
        recipe_type: Some(entry.recipe_type.to_string()),
        last_updated_date_time: Some(timestamp_of(read_at)),
    }
}

/// The `RecipeSummary` `ListRecipes` returns for a catalog entry.
///
/// A summary is the describe answer's shared members — "Provides a summary of the
/// properties of a recipe. For a complete listing, call the DescribeRecipe API" — plus the
/// `domain` a use case belongs to, and it is built from the SAME entry
/// [`recipe_of`] reads, so a listing and a describe of one recipe cannot disagree.
///
/// `read_at` is the instant the listing is being served, stamped once for the whole page so
/// every summary it carries reports the one instant
/// ([`recipe_catalog_last_update_for_this_read`]).
pub fn recipe_summary_of(entry: &RecipeEntry, read_at: SystemTime) -> RecipeSummary {
    RecipeSummary {
        name: Some(entry.name().to_string()),
        recipe_arn: Some(entry.arn.to_string()),
        status: Some(STATUS_ACTIVE.to_string()),
        creation_date_time: Some(timestamp_of(entry.creation_date_time())),
        last_updated_date_time: Some(timestamp_of(read_at)),
        // "The domain of the recipe (if the recipe is a Domain dataset group use case)":
        // absent for a recipe that is not one.
        domain: entry.domain.map(ToString::to_string),
    }
}

/// The recipe a `performAutoML` solution is trained with, or `None` when the search has
/// no candidate at all (a `recipeList` naming none of this emulator's
/// `USER_PERSONALIZATION` recipes).
///
/// "When true, Amazon Personalize performs a search for the best USER_PERSONALIZATION
/// recipe from the list specified in the solution configuration"
/// (`CreateSolution$performAutoML`), and what the search settled on is reported in
/// `Solution$autoMLResult`. This emulator runs no search: the recipe it reports is the
/// first `USER_PERSONALIZATION` entry of [`RECIPES`] the request admits, which is the
/// recipe Amazon Personalize publishes as the current User-Personalization one.
pub fn auto_ml_recipe(candidates: Option<&[String]>) -> Option<&'static RecipeEntry> {
    // "The AutoMLConfig object containing a list of recipes to search when AutoML is
    // performed" — a named candidate list narrows the search to the recipes it holds.
    // A Domain dataset group use case is not a recipe a solution trains with, so the
    // search is over the recipes that belong to no domain.
    RECIPES.iter().find(|entry| {
        entry.recipe_type == AUTO_ML_RECIPE_TYPE
            && entry.domain.is_none()
            && candidates.is_none_or(|candidates| {
                candidates.is_empty() || candidates.iter().any(|candidate| candidate == entry.arn)
            })
    })
}

/// The recipe type an AutoML search chooses from: "Amazon Personalize performs a search
/// for the best USER_PERSONALIZATION recipe" (`CreateSolution$performAutoML`).
pub const AUTO_ML_RECIPE_TYPE: &str = "USER_PERSONALIZATION";

// ---------------------------------------------------------------------------
// ARNs
// ---------------------------------------------------------------------------

/// A dataset import job's ARN:
/// `arn:aws:personalize:<region>:<account>:dataset-import-job/<jobName>`.
pub fn dataset_import_job_arn(region: &str, job_name: &str) -> String {
    ::emulator_server::emulator_arn(
        "personalize",
        region,
        &format!("dataset-import-job/{job_name}"),
    )
}

/// A solution's ARN: `arn:aws:personalize:<region>:<account>:solution/<name>`.
pub fn solution_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn("personalize", region, &format!("solution/{name}"))
}

/// A solution version's ARN:
/// `arn:aws:personalize:<region>:<account>:solution/<solution name>/<version id>`.
///
/// `version_id` is the version's identity INSIDE its solution: the `name` the create
/// supplied ("The name of the solution version", `CreateSolutionVersion$name`), or
/// [`version_id`] of the create's ordinal when it supplied none — a name the caller chose
/// is what it addresses the version by, so it is never replaced by a generated id.
pub fn solution_version_arn(region: &str, solution_name: &str, version_id: &str) -> String {
    ::emulator_server::emulator_arn(
        "personalize",
        region,
        &format!("solution/{solution_name}/{version_id}"),
    )
}

/// The `solution/` resource prefix a solution's and a solution version's ARN share.
const SOLUTION_RESOURCE_PREFIX: &str = ":solution/";

/// The ARN of the SOLUTION a solution version's ARN names: a version's ARN is its
/// solution's with the version id appended ([`solution_version_arn`]), so dropping the
/// version segment addresses the solution the version belongs to.
///
/// `None` when `arn` carries no version segment at all — an ARN that names a solution
/// itself, or one that addresses another kind of resource entirely — so a caller can tell
/// "this names a version of that solution" from "this names no version".
pub fn solution_arn_of_version(arn: &str) -> Option<&str> {
    let (prefix, identity) = arn.split_once(SOLUTION_RESOURCE_PREFIX)?;
    let (solution_name, _version) = identity.split_once('/')?;
    Some(&arn[..prefix.len() + SOLUTION_RESOURCE_PREFIX.len() + solution_name.len()])
}

/// Which resource a REFERENCE to a solution version that resolves to nothing names.
///
/// A resource built on a solution version (a campaign deploying it, a batch job reading
/// from it) is resolved through the solution the version belongs to, so an ARN whose
/// solution this store does not hold is reported as the missing SOLUTION — naming the kind
/// of resource whose lookup failed, which is what lets a caller tell a solution it never
/// created from a version id that solution never minted. Only an ARN whose solution IS
/// held resolves as a missing version, worded Arn-generically the way a read of the version
/// itself words it ([`crate::state::resource_not_found_message`]).
pub fn missing_solution_version(
    state: &crate::state::ComAmazonawsPersonalizeAmazonpersonalizeState,
    arn: &str,
) -> crate::state::MissingResource {
    let solution_arn = solution_arn_of_version(arn).unwrap_or(arn);
    if state.solutions.contains_key(solution_arn) {
        crate::state::MissingResource::SolutionVersion
    } else {
        crate::state::MissingResource::Solution
    }
}

/// The id of the `ordinal`-th solution version of one solution, for a create that named
/// none: eight hexadecimal digits, so it is unique per solution and reproducible rather
/// than per run.
pub fn version_id(ordinal: u32) -> String {
    format!("{ordinal:08x}")
}

/// A campaign's ARN: `arn:aws:personalize:<region>:<account>:campaign/<name>`.
pub fn campaign_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn("personalize", region, &format!("campaign/{name}"))
}

/// A filter's ARN: `arn:aws:personalize:<region>:<account>:filter/<name>`.
pub fn filter_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn("personalize", region, &format!("filter/{name}"))
}

// ---------------------------------------------------------------------------
// The clock, for a stage that waits on an earlier one
// ---------------------------------------------------------------------------

/// The instant a resource created now is due, when it cannot be ready before
/// `dependency` is.
///
/// A campaign deploys a solution version and a solution version is trained on a
/// solution's dataset group, so a stage created while the stage below it is still
/// pending takes its own span ([`crate::state::CREATE_SPAN`]) AFTER that one completes: a
/// composite resource reaches its terminal status only once what it depends on has. A
/// stage created once the stage below it is already complete — which is every stage of a
/// pipeline this emulator provisioned, since each create finishes its own work before it
/// answers — is due at its own create instant.
pub fn due_after(created_at: SystemTime, dependency: SystemTime) -> SystemTime {
    active_at(created_at.max(dependency))
}

/// The instant the clock owes a dataset import job SUBMITTED at `submitted_at`, into a
/// dataset due at `dataset_active_at`, its terminal status.
///
/// The import itself takes time (`crate::state::import::IMPORT_RUNS_FOR`), so the job is
/// due that span after the submission — and never before the dataset it imports into is
/// due ([`due_after`]).
pub fn import_completes_at(
    submitted_at: SystemTime,
    dataset_active_at: SystemTime,
) -> SystemTime {
    due_after(submitted_at, dataset_active_at) + crate::state::import::IMPORT_RUNS_FOR
}

/// The status a read reports for the dataset import job `record`, and the ONE derivation
/// of it: the documented transient statuses while the import is still outstanding, then
/// `ACTIVE`, or `CREATE FAILED` carrying the reason the run recorded
/// ([`crate::state::work_status`]).
pub fn import_job_status(record: &DatasetImportJobRecord) -> &'static str {
    work_status(
        record.creation_date_time,
        record.active_at,
        record.failure_reason.as_deref(),
    )
}

// ---------------------------------------------------------------------------
// Records
// ---------------------------------------------------------------------------

/// What `CreateDatasetImportJob` persists, and what `DescribeDatasetImportJob`
/// reconstructs a [`DatasetImportJob`] from.
#[derive(Debug, Clone)]
pub struct DatasetImportJobRecord {
    pub job_name: String,
    pub dataset_import_job_arn: String,
    pub dataset_arn: String,
    /// The `dataLocation` the job read, exactly as the caller supplied it.
    pub data_location: Option<String>,
    pub role_arn: Option<String>,
    pub import_mode: String,
    /// "Whether the job publishes metrics to Amazon S3 for a metric attribution"
    /// (`DatasetImportJob$publishAttributionMetricsToS3`): what the create asked for, or
    /// the feature's off default when it asked for nothing — so the job always reports
    /// whether it publishes, and never leaves the caller unable to tell off from unknown.
    pub publish_attribution_metrics_to_s3: bool,
    /// How many records the job actually imported into its dataset.
    pub imported_rows: usize,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The instant the clock owes this job its terminal status.
    pub active_at: SystemTime,
    /// Why the import could not be carried out, for a job that ends `CREATE FAILED`.
    pub failure_reason: Option<String>,
    pub tags: Vec<Tag>,
}

/// What `CreateSolution` persists, and what `DescribeSolution` reconstructs a
/// [`Solution`] from.
#[derive(Debug, Clone)]
pub struct SolutionRecord {
    pub name: String,
    pub solution_arn: String,
    pub dataset_group_arn: String,
    /// The region the dataset group's ARN is scoped to, so every resource of one
    /// pipeline is minted in the same region.
    pub region: String,
    pub perform_hpo: bool,
    pub perform_auto_ml: bool,
    pub perform_auto_training: Option<bool>,
    pub perform_incremental_update: Option<bool>,
    /// The recipe the solution trains with: the `recipeArn` the request named, or the
    /// one AutoML settled on ([`auto_ml_recipe`]).
    pub recipe_arn: String,
    /// Whether that recipe was chosen by AutoML, which is what makes it the
    /// `autoMLResult` a describe reports.
    pub auto_ml_result: bool,
    pub event_type: Option<String>,
    /// "Describes the configuration properties for the solution"
    /// (`Solution$solutionConfig`): the configuration the create supplied, or an empty one
    /// when it supplied none. A solution ALWAYS has a configuration object, so every read
    /// of it reports a traversable object rather than nothing.
    pub solution_config: SolutionConfig,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    pub active_at: SystemTime,
    /// How many solution versions have been created from this solution, which is what
    /// the next one's version id is minted from.
    pub versions_created: u32,
    /// The latest configuration update `UpdateSolution` applied to this solution, or
    /// `None` for a solution no update was ever asked for — "Provides a summary of the
    /// latest updates to the solution" (`smithy_query(query="shape", shape="Solution")`),
    /// so a solution nobody updated describes none.
    pub latest_update: Option<SolutionUpdateRecord>,
    pub tags: Vec<Tag>,
}

/// What `UpdateSolution` records about the configuration change it applied, and what
/// `DescribeSolution` reconstructs a [`SolutionUpdateSummary`] from.
///
/// `status` is NOT stored: the model documents the update's progression "CREATE PENDING >
/// CREATE IN_PROGRESS > ACTIVE -or- CREATE FAILED", so it is a function of the clock and
/// is derived from `active_at` on every read ([`creation_status`]).
#[derive(Debug, Clone)]
pub struct SolutionUpdateRecord {
    /// "The new configuration details of the solution" exactly as the update submitted
    /// them (`UpdateSolution$solutionUpdateConfig`), or an empty one for an update that
    /// submitted none.
    pub solution_update_config: SolutionUpdateConfig,
    /// "Whether the solution automatically creates solution versions", as the solution
    /// stands once this update is applied: the value the update asked for, or the one the
    /// solution already carried when the update asked for none.
    pub perform_auto_training: Option<bool>,
    /// Whether incremental training updates are performed, read the same way.
    pub perform_incremental_update: Option<bool>,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The instant the clock owes this update its terminal status.
    pub active_at: SystemTime,
}

/// What `CreateSolutionVersion` persists, and what `DescribeSolutionVersion`
/// reconstructs a [`SolutionVersion`] from.
///
/// The TRAINED model is [`Self::trained`]: the catalog the version was fitted to, read
/// out of the dataset group's own records when the version was created. A campaign
/// deploying this version recommends from exactly that catalog.
#[derive(Debug, Clone)]
pub struct SolutionVersionRecord {
    pub name: Option<String>,
    pub solution_version_arn: String,
    pub solution_arn: String,
    pub dataset_group_arn: String,
    pub recipe_arn: String,
    pub perform_hpo: bool,
    pub perform_auto_ml: bool,
    pub perform_incremental_update: Option<bool>,
    pub event_type: Option<String>,
    /// The configuration of the solution this version was trained from
    /// ([`SolutionRecord::solution_config`]), which is what
    /// `SolutionVersion$solutionConfig` reports.
    pub solution_config: SolutionConfig,
    pub training_mode: String,
    pub training_type: String,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    pub active_at: SystemTime,
    /// Why training could not be carried out, for a version that ends `CREATE FAILED`.
    pub failure_reason: Option<String>,
    /// The catalog this version was trained on.
    pub trained: crate::state::training::TrainedCatalog,
    /// The instant the clock owes this version its `CREATE STOPPED` status, for a version
    /// whose creation `StopSolutionVersionCreation` ended, or `None` for one nobody
    /// stopped: "You cannot resume creating a solution version once it has been stopped"
    /// (`StopSolutionVersionCreation` doc), so this is a terminal state and the status it
    /// decides takes precedence over the create's own outcome.
    pub stopped_at: Option<SystemTime>,
    pub tags: Vec<Tag>,
}

/// What `CreateCampaign` persists, and what `DescribeCampaign` reconstructs a
/// [`Campaign`] from.
///
/// The campaign the INFERENCE plane serves is the one `CreateCampaign` registered in the
/// Amazon Personalize Runtime registry; this record is the control plane's own view of
/// it, and both carry the same due instant, so what `DescribeCampaign` reports ACTIVE is
/// exactly what the runtime serves.
#[derive(Debug, Clone)]
pub struct CampaignRecord {
    pub name: String,
    pub campaign_arn: String,
    pub solution_version_arn: String,
    pub min_provisioned_tps: i32,
    pub campaign_config: Option<CampaignConfig>,
    /// How many catalog entries this campaign's copy in the inference registry holds:
    /// what it costs the engine, measured against [`MAX_RETAINED_CATALOG_ENTRIES`].
    pub catalog_entries: usize,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    pub active_at: SystemTime,
    pub tags: Vec<Tag>,
}

/// What `CreateFilter` persists, and what `DescribeFilter` reconstructs a [`Filter`]
/// from. The parsed expression itself lives in the runtime registry, which is what
/// applies it.
#[derive(Debug, Clone)]
pub struct FilterRecord {
    pub name: String,
    pub filter_arn: String,
    pub dataset_group_arn: String,
    pub filter_expression: String,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    pub active_at: SystemTime,
    pub tags: Vec<Tag>,
}

/// "The default import mode is FULL" (`CreateDatasetImportJob$importMode`).
pub const DEFAULT_IMPORT_MODE: &str = "FULL";
/// The import mode that "append[s] the new records to the existing data in your
/// dataset" (`CreateDatasetImportJob$importMode`).
pub const INCREMENTAL_IMPORT_MODE: &str = "INCREMENTAL";

/// The default `trainingMode`: "A FULL training considers all of the data in your
/// dataset group" (`SolutionVersion$trainingMode`).
pub const DEFAULT_TRAINING_MODE: &str = "FULL";
/// The `trainingMode` that "processes only the data that has changed since the latest
/// training" (`SolutionVersion$trainingMode`).
pub const UPDATE_TRAINING_MODE: &str = "UPDATE";

/// `TrainingType` for a version a caller asked for, as opposed to one auto training
/// created: "Whether the solution version was created automatically or manually"
/// (`SolutionVersion$trainingType`).
pub const MANUAL_TRAINING_TYPE: &str = "MANUAL";

/// "We recommend starting with 1 for minProvisionedTPS (the default)"
/// (`Campaign$minProvisionedTPS`).
pub const DEFAULT_MIN_PROVISIONED_TPS: i32 = 1;

/// The most catalog entries this store keeps resident across every trained solution
/// version, and (counted on its own) across every deployed campaign.
///
/// An EMULATOR bound on the PRODUCT the two per-resource ceilings would otherwise leave
/// open: a trained version keeps the catalog it was fitted to
/// ([`crate::state::training::MAX_CATALOG_ENTRIES`]) and a campaign deploying it keeps a
/// copy in the inference registry, so without this, `MAX_SOLUTION_VERSIONS` versions of
/// `MAX_CATALOG_ENTRIES` entries each would be resident at once. Checked BEFORE a
/// version is recorded and before a campaign is registered, so a create past it is
/// refused with the modelled `LimitExceededException` instead of allocating.
pub const MAX_RETAINED_CATALOG_ENTRIES: usize = 50_000;

// ---------------------------------------------------------------------------
// Output shapes, rebuilt from the records
// ---------------------------------------------------------------------------

/// The `DatasetImportJob` `DescribeDatasetImportJob` returns for a stored record.
pub fn dataset_import_job_of(record: &DatasetImportJobRecord) -> DatasetImportJob {
    let status = import_job_status(record);
    DatasetImportJob {
        job_name: Some(record.job_name.clone()),
        dataset_import_job_arn: Some(record.dataset_import_job_arn.clone()),
        dataset_arn: Some(record.dataset_arn.clone()),
        data_source: Some(DataSource {
            data_location: record.data_location.clone(),
        }),
        role_arn: record.role_arn.clone(),
        status: Some(status.to_string()),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        // "If a dataset import job fails, provides the reason why" — reported only once
        // the clock has made the failure due, so a job still in progress carries none.
        failure_reason: record
            .failure_reason
            .clone()
            .filter(|_| status == crate::state::STATUS_CREATE_FAILED),
        import_mode: Some(record.import_mode.clone()),
        publish_attribution_metrics_to_s3: Some(record.publish_attribution_metrics_to_s3),
    }
}

/// The `DatasetImportJobSummary` `ListDatasetImportJobs` returns for a stored record.
///
/// "Provides a summary of the properties of a dataset import job. For a complete listing,
/// call the DescribeDatasetImportJob API" (`smithy_query(query="shape",
/// shape="DatasetImportJobSummary")`), so each member it carries reports exactly what the
/// full [`dataset_import_job_of`] reports for the same record — the summary is a
/// projection of the job, never a second account of it.
pub fn dataset_import_job_summary_of(record: &DatasetImportJobRecord) -> DatasetImportJobSummary {
    let job = dataset_import_job_of(record);
    DatasetImportJobSummary {
        dataset_import_job_arn: job.dataset_import_job_arn,
        job_name: job.job_name,
        status: job.status,
        creation_date_time: job.creation_date_time,
        last_updated_date_time: job.last_updated_date_time,
        failure_reason: job.failure_reason,
        import_mode: job.import_mode,
    }
}

/// The `Solution` `DescribeSolution` returns for a stored record, with the latest of its
/// `versions` summarised the way `Solution$latestSolutionVersion` documents ("Describes
/// the latest version of the solution, including the status and the ARN").
pub fn solution_of(record: &SolutionRecord, versions: &[&SolutionVersionRecord]) -> Solution {
    // The LATEST version: the most recently created one, with the ARN settling a pair
    // created in the same instant so the answer is stable across reads.
    let latest: Option<&SolutionVersionRecord> = versions.iter().copied().max_by(|left, right| {
        (left.creation_date_time, &left.solution_version_arn)
            .cmp(&(right.creation_date_time, &right.solution_version_arn))
    });
    Solution {
        name: Some(record.name.clone()),
        solution_arn: Some(record.solution_arn.clone()),
        perform_hpo: record.perform_hpo,
        perform_auto_ml: record.perform_auto_ml,
        perform_auto_training: record.perform_auto_training,
        perform_incremental_update: record.perform_incremental_update,
        recipe_arn: Some(record.recipe_arn.clone()),
        dataset_group_arn: Some(record.dataset_group_arn.clone()),
        event_type: record.event_type.clone(),
        solution_config: Some(record.solution_config.clone()),
        // "When performAutoML is true, specifies the best recipe found" — so the member
        // is present only for a solution whose recipe AutoML chose.
        auto_ml_result: record.auto_ml_result.then(|| crate::ops::types::AutoMLResult {
            best_recipe_arn: Some(record.recipe_arn.clone()),
        }),
        status: Some(creation_status(record.active_at).to_string()),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        latest_solution_version: latest.map(solution_version_summary_of),
        // "Provides a summary of the latest updates to the solution": present only for a
        // solution an `UpdateSolution` really did change, so one nobody updated describes
        // none.
        latest_solution_update: record.latest_update.as_ref().map(solution_update_summary_of),
    }
}

/// The `SolutionSummary` a solution listing reports for a stored record.
///
/// "Provides a summary of the properties of a solution. For a complete listing, call the
/// DescribeSolution API" (`smithy_query(query="shape", shape="SolutionSummary")`), so every
/// member it carries reports exactly what the full [`solution_of`] reports for the same
/// record — the summary is a projection of the solution, never a second account of it.
pub fn solution_summary_of(record: &SolutionRecord) -> SolutionSummary {
    // The versions a solution holds decide only its `latestSolutionVersion`, which a
    // summary does not carry, so none need be read to project one.
    let solution = solution_of(record, &[]);
    SolutionSummary {
        name: solution.name,
        solution_arn: solution.solution_arn,
        status: solution.status,
        creation_date_time: solution.creation_date_time,
        last_updated_date_time: solution.last_updated_date_time,
        recipe_arn: solution.recipe_arn,
    }
}

/// The `SolutionUpdateSummary` a solution's `latestSolutionUpdate` carries for a recorded
/// configuration update.
pub fn solution_update_summary_of(record: &SolutionUpdateRecord) -> SolutionUpdateSummary {
    SolutionUpdateSummary {
        solution_update_config: Some(record.solution_update_config.clone()),
        status: Some(creation_status(record.active_at).to_string()),
        perform_auto_training: record.perform_auto_training,
        perform_incremental_update: record.perform_incremental_update,
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        // The update is carried out in full by the call that asks for it, so no update of
        // this emulator fails: the member that gives "the reason behind the failure" has
        // no reason to give.
        failure_reason: None,
    }
}

/// The `SolutionVersionSummary` a solution's `latestSolutionVersion` carries.
pub fn solution_version_summary_of(record: &SolutionVersionRecord) -> SolutionVersionSummary {
    let status = solution_version_status(record);
    SolutionVersionSummary {
        solution_version_arn: Some(record.solution_version_arn.clone()),
        status: Some(status.to_string()),
        training_mode: Some(record.training_mode.clone()),
        training_type: Some(record.training_type.clone()),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        failure_reason: record
            .failure_reason
            .clone()
            .filter(|_| status == crate::state::STATUS_CREATE_FAILED),
    }
}

/// The status a read of a solution version reports.
///
/// A creation that was STOPPED is the last transition the version made: "You cannot resume
/// creating a solution version once it has been stopped"
/// (`StopSolutionVersionCreation` doc), so once the stop is due the version reports
/// `CREATE STOPPED` and reports it for ever, and `CREATE STOPPING` while the stop the
/// clock owes is still outstanding ("CREATE_IN_PROGRESS > CREATE_STOPPING >
/// CREATE_STOPPED"). A version nobody stopped reports the status its own create's clock
/// and outcome decide.
///
/// A pure function of the stored instants and the clock: a read reports the transition the
/// clock has already made due and writes nothing.
pub fn solution_version_status(record: &SolutionVersionRecord) -> &'static str {
    match record.stopped_at {
        Some(stopped_at) if SystemTime::now() >= stopped_at => STATUS_CREATE_STOPPED,
        Some(_) => STATUS_CREATE_STOPPING,
        None => terminal_status(record.active_at, record.failure_reason.as_deref()),
    }
}

/// The `name` a read of a solution version reports: the version's identity INSIDE its
/// solution — its solution's own name and the version's segment, joined by `/` — which is
/// exactly the tail the version's ARN carries after the `solution/` resource prefix
/// ([`solution_version_arn`]).
pub fn solution_version_name(record: &SolutionVersionRecord) -> Option<String> {
    record
        .solution_version_arn
        .split_once(":solution/")
        .map(|(_, identity)| identity.to_string())
}

/// The `SolutionVersion` `DescribeSolutionVersion` returns for a stored record.
pub fn solution_version_of(record: &SolutionVersionRecord) -> SolutionVersion {
    let status = solution_version_status(record);
    SolutionVersion {
        name: solution_version_name(record),
        solution_version_arn: Some(record.solution_version_arn.clone()),
        solution_arn: Some(record.solution_arn.clone()),
        perform_hpo: record.perform_hpo,
        perform_auto_ml: record.perform_auto_ml,
        perform_incremental_update: record.perform_incremental_update,
        recipe_arn: Some(record.recipe_arn.clone()),
        event_type: record.event_type.clone(),
        dataset_group_arn: Some(record.dataset_group_arn.clone()),
        solution_config: Some(record.solution_config.clone()),
        // "The time used to train the model [...] visible only after Amazon Personalize
        // successfully trains a model": this emulator fits its model from the stored
        // records in the create itself, so there are no billed training hours to report
        // and the member stays absent rather than invented.
        training_hours: None,
        training_mode: Some(record.training_mode.clone()),
        // Reported only when hyperparameter optimization actually ran, which it does
        // not here, so no tuned values are invented.
        tuned_hpo_params: None,
        status: Some(status.to_string()),
        failure_reason: record
            .failure_reason
            .clone()
            .filter(|_| status == crate::state::STATUS_CREATE_FAILED),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        training_type: Some(record.training_type.clone()),
    }
}

/// The `Campaign` `DescribeCampaign` returns for a stored record.
pub fn campaign_of(record: &CampaignRecord) -> Campaign {
    Campaign {
        name: Some(record.name.clone()),
        campaign_arn: Some(record.campaign_arn.clone()),
        solution_version_arn: Some(record.solution_version_arn.clone()),
        min_provisioned_tps: Some(record.min_provisioned_tps),
        campaign_config: record.campaign_config.clone(),
        status: Some(creation_status(record.active_at).to_string()),
        // Nothing fails a campaign create asynchronously: a solution version that could
        // not be deployed is refused at the submission.
        failure_reason: None,
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        // "The latestCampaignUpdate field is only returned when the campaign has had at
        // least one UpdateCampaign call."
        latest_campaign_update: None,
    }
}

/// The `Filter` `DescribeFilter` returns for a stored record.
pub fn filter_of(record: &FilterRecord) -> Filter {
    Filter {
        name: Some(record.name.clone()),
        filter_arn: Some(record.filter_arn.clone()),
        creation_date_time: Some(timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(timestamp_of(record.last_updated_date_time)),
        dataset_group_arn: Some(record.dataset_group_arn.clone()),
        // An expression the runtime could not apply is refused by `CreateFilter`, so a
        // stored filter never failed.
        failure_reason: None,
        filter_expression: Some(record.filter_expression.clone()),
        status: Some(creation_status(record.active_at).to_string()),
    }
}

/// The `FilterSummary` `ListFilters` returns for a stored record.
///
/// "A short summary of a filter's attributes" (`smithy_query(query="shape",
/// shape="FilterSummary")`), so every member it carries reports exactly what the full
/// [`filter_of`] reports for the same record — the summary is a projection of the filter,
/// never a second account of it, and it carries no `filterExpression` because the shape
/// declares none.
pub fn filter_summary_of(record: &FilterRecord) -> FilterSummary {
    let filter = filter_of(record);
    FilterSummary {
        name: filter.name,
        filter_arn: filter.filter_arn,
        creation_date_time: filter.creation_date_time,
        last_updated_date_time: filter.last_updated_date_time,
        dataset_group_arn: filter.dataset_group_arn,
        failure_reason: filter.failure_reason,
        status: filter.status,
    }
}

// ---------------------------------------------------------------------------
// Refusal wording
// ---------------------------------------------------------------------------

/// What a create refused because the resource it needs has not finished its own create
/// answers: the ARN, the status it is in, and the status it has to reach.
///
/// One sentence for the whole service, so `CreateDatasetImportJob` and `CreateCampaign`
/// word the in-use class the same way `CreateDataset` words it for a dataset group.
pub fn not_active_yet_message(kind: &str, arn: &str, status: &str) -> String {
    format!("{kind} {arn} is in status {status}; wait until it is {STATUS_ACTIVE}.")
}

/// What a `CreateSolutionVersion` asking for a training mode its solution's recipe does
/// not support answers: the whole sentence is fixed, naming the recipes `UPDATE` training
/// IS available for rather than the solution or the recipe the request named — so a caller
/// reads which recipes to use rather than which one it already asked for.
pub const UPDATE_TRAINING_MODE_MESSAGE: &str = "Currently UPDATE is only supported for the \
     User-Personalization recipe and HRNN-Coldstart (legacy) recipe.";

/// What a create refused because a name is taken answers: the kind of resource and the
/// name the request asked for, in the service's own wording for the class — `Another
/// <kind> with name <name> already exists.`
pub fn already_exists_message(kind: &str, name: &str) -> String {
    format!("Another {kind} with name {name} already exists.")
}

/// What a create refused because this emulator holds as many of a kind as it keeps
/// answers. The bound is the EMULATOR's own ceiling (see [`crate::state::MAX_SCHEMAS`]).
pub fn limit_reached_message(kind: &str, capacity: usize) -> String {
    format!("This emulator holds at most {capacity} {kind}; delete one before creating another.")
}

/// What a create refused because the store already keeps as many catalog entries as it
/// retains answers: the bound, and the kind of resource that would have added to it.
pub fn catalog_limit_reached_message(kind: &str) -> String {
    format!(
        "This emulator keeps at most {MAX_RETAINED_CATALOG_ENTRIES} trained catalog entries \
         across every {kind}; delete one before creating another."
    )
}
