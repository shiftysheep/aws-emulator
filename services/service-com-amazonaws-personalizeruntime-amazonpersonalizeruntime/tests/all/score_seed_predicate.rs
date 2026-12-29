// SPDX-License-Identifier: CC0-1.0

//! WHICH personalization input seeds a reported prediction score, asked of the registry
//! by every inference operation.
//!
//! The personalization part of the prediction seed (`crate::state::scoring::Seed`) is the
//! ONE input the RESOLVED resource uses out of the request's `userId` and `itemId` — a
//! fact about the recipe type behind that resource, stated once in the registry
//! (`crate::state::RequiredInput::personalization`) beside the sibling questions each
//! handler already asks of the same required input ("was that input supplied?",
//! `missing_input`; "whose interactions do we read?", `personalizing_user`). So the score
//! an operation reports is seeded by whatever that ONE predicate answers with, and no
//! handler re-derives which input its recipe type personalizes by — which is what keeps
//! the three inference operations from drifting apart when a recipe type's required input
//! changes.
//!
//! This suite drives that shared path end to end through every operation that seeds a
//! score — `GetRecommendations`, which already asked the predicate, and
//! `GetPersonalizedRanking` and `GetActionRecommendations`, which used to hand the raw
//! `userId` member to the seed. The EXPECTATION side is composed through the predicate
//! itself rather than from the request's member, so a handler that seeded the raw member
//! instead would stop matching the registry the moment `RecipeType::required_input`
//! stopped mapping its recipe type to the user input.
//!
//! Each row is also checked against the seed the OTHER, unused request input would have
//! produced, so the comparison is not satisfied by a score the personalization part never
//! reached.
//!
//! The rows span what the rule generalises over: which operation serves the request,
//! which required input the resolved resource's recipe type names (the user input, and
//! the item input of a related-items resource, which the same predicate answers for),
//! whether the request also carries the input its resource does NOT use, the form the
//! member takes (a plain id, one differing from it only in case — which names another
//! subject — and a long one), and whether a `context` is sent.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Value};

use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, scoring, Campaign, RecipeType,
};

use crate::support::{
    actions, items, scores_by_id, Emulator, ACTION_RECOMMENDATIONS, PERSONALIZE_RANKING,
    RECOMMENDATIONS,
};

/// The `USER_PERSONALIZATION` campaign the `GetRecommendations` rows read.
const CAMPAIGN_USER: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/seed-input-user";
/// The `RELATED_ITEMS` campaign whose recipe type names the ITEM input, so the same
/// predicate answers a request's `itemId` for it.
const CAMPAIGN_RELATED: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/seed-input-related";
/// The `PERSONALIZED_RANKING` campaign the `GetPersonalizedRanking` rows re-rank over.
const CAMPAIGN_RANKING: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/seed-input-ranking";
/// The `PERSONALIZED_ACTIONS` campaign the `GetActionRecommendations` rows read.
const CAMPAIGN_ACTIONS: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/seed-input-actions";

/// How many entries the seeded Items catalogs hold. Small on purpose: the subject is
/// which input seeds the score, not catalog size.
const CATALOG_SIZE: usize = 8;
/// How many entries the seeded Actions catalog holds.
const ACTION_CATALOG_SIZE: usize = 6;

/// The user the baseline rows personalize for.
const USER: &str = "user-7";
/// The same characters in another case, which identifies ANOTHER user.
const USER_UPPER: &str = "USER-7";
/// A longer user id, to vary the form the member takes.
const USER_LONG: &str = "user-7-seed-input-predicate-subject";

/// The item a related-items row is the anchor of.
const ANCHOR: &str = "item-2";
/// A second anchor item.
const ANCHOR_OTHER: &str = "item-5";

/// Two responses may not report an entry's certainty differently at all, so scores are
/// compared exactly up to double-rounding noise.
const TOLERANCE: f64 = 1e-12;

/// One row: a request, the resource it resolves, the recipe type that resource deploys
/// (the registry's subject when it answers which input seeds the score), the request's
/// two personalization inputs as sent, and the WHOLE candidate set the resource scores.
struct Row {
    case: &'static str,
    route: &'static str,
    body: Value,
    scope: &'static str,
    recipe_type: RecipeType,
    /// The request's `userId`, empty when the request sends none.
    user_id: &'static str,
    /// The request's `itemId`, empty when the operation models none or sends none.
    item_id: &'static str,
    candidates: Vec<(String, f64)>,
}

/// The response member a route reports its scored entries in, and the member each entry
/// carries its id in.
fn list_member(route: &str) -> (&'static str, &'static str) {
    match route {
        RECOMMENDATIONS => ("itemList", "itemId"),
        PERSONALIZE_RANKING => ("personalizedRanking", "itemId"),
        ACTION_RECOMMENDATIONS => ("actionList", "actionId"),
        other => panic!("case {other}: not one of this service's routes"),
    }
}

/// The `context` part of a row's seed: the map the request sent, or `None` for
/// `GetActionRecommendations`, whose model carries no `context` member at all.
fn context_part(row: &Row) -> Option<HashMap<String, String>> {
    if row.route == ACTION_RECOMMENDATIONS {
        return None;
    }
    let sent = row
        .body
        .get("context")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Some(sent)
}

/// The personalization input the REGISTRY answers with for this row: the one input the
/// resolved resource's recipe type uses, out of the request's two.
fn through_the_predicate(row: &Row) -> &'static str {
    row.recipe_type
        .required_input()
        .personalization(row.user_id, row.item_id)
}

/// The request input the resolved resource does NOT use — the one a handler re-stating
/// its own recipe's input could have seeded the score with instead. Empty when the
/// request carries only the one the resource uses.
fn the_unused_input(row: &Row) -> &'static str {
    let used = through_the_predicate(row);
    if used == row.user_id {
        row.item_id
    } else {
        row.user_id
    }
}

/// The share of the certainty the shared seed composition gives each candidate of a row
/// when its personalization part is `personalization`.
fn shares(row: &Row, personalization: &str) -> BTreeMap<String, f64> {
    let context = context_part(row);
    let seed = match context.as_ref() {
        Some(context) => scoring::Seed::with_context(row.scope, personalization, Some(context)),
        None => scoring::Seed::without_context(row.scope, personalization),
    };
    let mut values: Vec<f64> = row
        .candidates
        .iter()
        .map(|(entry_id, base_score)| seed.relevance(*base_score, entry_id))
        .collect();
    scoring::normalize(&mut values);
    row.candidates
        .iter()
        .map(|(entry_id, _)| entry_id.clone())
        .zip(values)
        .collect()
}

/// The seeded Items catalog as `(entry id, stored popularity)`.
fn catalog() -> Vec<(String, f64)> {
    items(CATALOG_SIZE)
        .into_iter()
        .map(|item| (item.item_id, item.base_score))
        .collect()
}

/// The Items catalog minus one entry — the candidate set a related-items request has,
/// which never includes the anchor item itself.
fn catalog_without(anchor: &str) -> Vec<(String, f64)> {
    catalog()
        .into_iter()
        .filter(|(item_id, _)| item_id != anchor)
        .collect()
}

/// Every id of the seeded Items catalog, in catalog order.
fn catalog_ids() -> Vec<String> {
    catalog().into_iter().map(|(item_id, _)| item_id).collect()
}

/// The seeded Actions catalog as `(entry id, stored popularity)`.
fn action_catalog() -> Vec<(String, f64)> {
    actions(ACTION_CATALOG_SIZE)
        .into_iter()
        .map(|action| (action.action_id, action.base_score))
        .collect()
}

/// An emulator holding one campaign per recipe type these rows resolve.
///
/// Campaigns are minted by the Amazon Personalize control plane, so the fixture seeds
/// them through the seam `CreateCampaign` uses.
fn seeded() -> Emulator {
    let emulator = Emulator::new();
    let engine = &*emulator.engine;

    for (arn, name, recipe_type) in [
        (CAMPAIGN_USER, "seed-input-user", RecipeType::UserPersonalization),
        (CAMPAIGN_RELATED, "seed-input-related", RecipeType::RelatedItems),
        (CAMPAIGN_RANKING, "seed-input-ranking", RecipeType::PersonalizedRanking),
    ] {
        assert!(
            registry::register_campaign(
                engine,
                Campaign::new(arn, name, recipe_type, items(CATALOG_SIZE)),
            ),
            "case {arn}: the campaign seam must register the campaign"
        );
    }
    assert!(
        registry::register_campaign(
            engine,
            Campaign::new_actions(
                CAMPAIGN_ACTIONS,
                "seed-input-actions",
                actions(ACTION_CATALOG_SIZE)
            ),
        ),
        "the campaign seam must register the Actions campaign"
    );

    emulator
}

/// The table: every inference operation seeds its scores with the input the ONE registry
/// predicate names for the resource it resolved.
#[tokio::test]
async fn every_inference_operation_seeds_its_scores_with_the_input_the_registry_names() {
    let emulator = seeded();
    let every_id = catalog_ids();

    let rows: Vec<Row> = vec![
        Row {
            case: "GetRecommendations, the user input",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": USER,
                "numResults": CATALOG_SIZE,
            }),
            scope: CAMPAIGN_USER,
            recipe_type: RecipeType::UserPersonalization,
            user_id: USER,
            item_id: "",
            candidates: catalog(),
        },
        Row {
            case: "GetRecommendations, the item input of a related-items campaign",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_RELATED,
                "itemId": ANCHOR,
                "numResults": CATALOG_SIZE,
            }),
            scope: CAMPAIGN_RELATED,
            recipe_type: RecipeType::RelatedItems,
            user_id: "",
            item_id: ANCHOR,
            candidates: catalog_without(ANCHOR),
        },
        Row {
            case: "GetRecommendations, a related-items request carrying the unused user input too",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_RELATED,
                "itemId": ANCHOR_OTHER,
                "userId": USER,
                "numResults": CATALOG_SIZE,
                "context": {"DEVICE": "TV"},
            }),
            scope: CAMPAIGN_RELATED,
            recipe_type: RecipeType::RelatedItems,
            user_id: USER,
            item_id: ANCHOR_OTHER,
            candidates: catalog_without(ANCHOR_OTHER),
        },
        Row {
            case: "GetPersonalizedRanking, the user input",
            route: PERSONALIZE_RANKING,
            body: json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": USER,
                "inputList": every_id,
            }),
            scope: CAMPAIGN_RANKING,
            recipe_type: RecipeType::PersonalizedRanking,
            user_id: USER,
            item_id: "",
            candidates: catalog(),
        },
        Row {
            case: "GetPersonalizedRanking, the same characters in another case",
            route: PERSONALIZE_RANKING,
            body: json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": USER_UPPER,
                "inputList": every_id,
            }),
            scope: CAMPAIGN_RANKING,
            recipe_type: RecipeType::PersonalizedRanking,
            user_id: USER_UPPER,
            item_id: "",
            candidates: catalog(),
        },
        Row {
            case: "GetPersonalizedRanking, a long user id and a two-key context",
            route: PERSONALIZE_RANKING,
            body: json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": USER_LONG,
                "inputList": every_id,
                "context": {"DEVICE": "Mobile", "WEATHER": "Rain"},
            }),
            scope: CAMPAIGN_RANKING,
            recipe_type: RecipeType::PersonalizedRanking,
            user_id: USER_LONG,
            item_id: "",
            candidates: catalog(),
        },
        Row {
            case: "GetActionRecommendations, the user input",
            route: ACTION_RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_ACTIONS,
                "userId": USER,
                "numResults": ACTION_CATALOG_SIZE,
            }),
            scope: CAMPAIGN_ACTIONS,
            recipe_type: RecipeType::PersonalizedActions,
            user_id: USER,
            item_id: "",
            candidates: action_catalog(),
        },
        Row {
            case: "GetActionRecommendations, the same characters in another case",
            route: ACTION_RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_ACTIONS,
                "userId": USER_UPPER,
                "numResults": ACTION_CATALOG_SIZE,
            }),
            scope: CAMPAIGN_ACTIONS,
            recipe_type: RecipeType::PersonalizedActions,
            user_id: USER_UPPER,
            item_id: "",
            candidates: action_catalog(),
        },
        Row {
            case: "GetActionRecommendations, a long user id",
            route: ACTION_RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_ACTIONS,
                "userId": USER_LONG,
                "numResults": ACTION_CATALOG_SIZE,
            }),
            scope: CAMPAIGN_ACTIONS,
            recipe_type: RecipeType::PersonalizedActions,
            user_id: USER_LONG,
            item_id: "",
            candidates: action_catalog(),
        },
    ];

    for row in &rows {
        let case = row.case;
        let (member, id_member) = list_member(row.route);
        let expected = shares(row, through_the_predicate(row));
        let response = emulator.ok(row.route, row.body.clone()).await;
        let reported = scores_by_id(&response, member, id_member);

        assert!(
            !reported.is_empty(),
            "case {case}: expected scored entries, got {response}"
        );
        for (entry_id, score) in &reported {
            let want = expected.get(entry_id).unwrap_or_else(|| {
                panic!("case {case}: {entry_id} is not one of the scored candidates {expected:?}")
            });
            assert!(
                (score - want).abs() < TOLERANCE,
                "case {case}: the input the registry predicate names seeds {entry_id} with \
                 {want}, got {score} in {response}"
            );
        }

        // Not vacuous: the personalization part really reached these numbers, so the
        // request input the resolved resource does NOT use would have produced others.
        let unused = the_unused_input(row);
        if unused != through_the_predicate(row) {
            let otherwise = shares(row, unused);
            let differs = reported
                .iter()
                .any(|(entry_id, score)| match otherwise.get(entry_id) {
                    Some(other) => (score - other).abs() > TOLERANCE,
                    None => true,
                });
            assert!(
                differs,
                "case {case}: seeding with {unused:?} instead of the predicate's answer \
                 {:?} must report other numbers, got {reported:?} and {otherwise:?}",
                through_the_predicate(row)
            );
        }
    }
}
