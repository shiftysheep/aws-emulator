// SPDX-License-Identifier: CC0-1.0

//! The BRAND a published cross-region inference profile names its model by, read end to end
//! over the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **A published profile names its model by the brand its publisher sells the model under,
//! with the provider's name stated ONCE**: the geography's label, then the provider's name
//! followed by the model's name — and nothing but the model's name where the model's own
//! published name already OPENS with its provider's name, because that name is already the
//! brand. The `description` names the model by that same brand, so a reader of the sentence
//! and a reader of the name learn one name for one model.
//!
//! Why it is one rule and not a list: the brand is what a client labels a profile by and
//! looks the model up under, so a brand carrying its provider's name twice names a model no
//! catalogue publishes.
//!
//! # What this suite generalises over
//!
//! The invariant below is asserted over EVERY published profile of every geography the
//! catalogue publishes — one per provider line it carries, which spans providers whose model
//! names open with the provider's name and providers whose names do not, models AWS publishes
//! itself, models offered on demand and through a profile alone, and models offered no longer
//! — rather than over the two profiles the issue cited. The exact name and description of
//! individual profiles the recording pins are asserted in
//! `tests/all/published_profile_names_and_instants.rs`; this suite states the property that
//! holds of all of them, and `GetInferenceProfile` is asked for the same profile so a listing
//! and a read cannot disagree about the brand.

use serde_json::Value;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, profile_model_id, Emulator, Reply, REGION};

/// `InferenceProfileType`'s value for a profile Amazon Bedrock defines
/// (`smithy_query(query="shape",shape="InferenceProfileType")`).
const SYSTEM_DEFINED: &str = "SYSTEM_DEFINED";

/// `(case, region)` rows: one region of each geography the catalogue publishes, and a second
/// region of one of them.
const REGIONS: &[(&str, &str)] = &[
    ("a region of the us geography", REGION),
    ("another region of the us geography", "us-east-1"),
    ("a region of the eu geography", "eu-west-1"),
    ("a region of the apac geography", "ap-southeast-2"),
];

async fn list_published(emu: &Emulator, region: &str) -> Reply {
    // `typeEquals` is bound to the `type` query parameter
    // (`smithy_query(query="operation",operation="ListInferenceProfiles")`).
    emu.call_in_region(
        region,
        "GET",
        &format!("/inference-profiles?type={SYSTEM_DEFINED}"),
        None,
    )
    .await
}

fn text(row: &Value, member: &str) -> String {
    row.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn summaries(case: &str, listing: &Reply) -> Vec<Value> {
    assert_eq!(
        listing.status, 200,
        "case {case:?}: ListInferenceProfiles must answer 200, got {} {:?}",
        listing.status, listing.body
    );
    listing
        .get("inferenceProfileSummaries")
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: inferenceProfileSummaries must be a present array, got {:?}",
                listing.body
            )
        })
}

/// Whether `name` opens with `provider` as its leading WORD — the reading the rule turns on,
/// spelled out here so the expectation does not come from the code under test.
fn opens_with(name: &str, provider: &str) -> bool {
    name.strip_prefix(provider).is_some_and(|rest| {
        rest.chars()
            .next()
            .is_none_or(|next| !next.is_ascii_alphanumeric())
    })
}

/// The provider and published name of each catalogued model, read off the published
/// catalogues rather than off the profile under test: the models this service offers, and the
/// ones it offers no longer whose profiles AWS goes on publishing.
fn published_row(model_id: &str) -> Option<(&'static str, &'static str)> {
    bedrock::state::FOUNDATION_MODELS
        .iter()
        .chain(bedrock::state::PAST_END_OF_LIFE_MODELS.iter())
        .find(|model| model.model_id == model_id)
        .map(|model| (model.provider_name, model.model_name))
}

/// The provider AWS publishes its OWN models under, whose brand carries no provider name at
/// all.
const AWS_PROVIDER: &str = "Amazon";

/// RULE: no published brand states its provider's name twice — over every profile of every
/// geography, and over both the listing and the read.
#[tokio::test]
async fn no_published_brand_states_its_providers_name_twice() {
    let emu = emulator();
    // How many profiles were checked whose model's own published name opens with its
    // provider's name: the class the rule turns on, so a run that found none would say
    // nothing.
    let mut already_branded = 0_usize;

    for (region_case, region) in REGIONS {
        let listing = list_published(&emu, region).await;
        let rows = summaries(region_case, &listing);
        assert!(
            !rows.is_empty(),
            "case {region_case:?}: this geography publishes cross-region profiles, got none"
        );
        for summary in rows {
            let profile_id = text(&summary, "inferenceProfileId");
            let case = format!("{region_case} / {profile_id}");
            let model_id = profile_model_id(&text(&summary, "inferenceProfileArn"));
            let Some((provider, model_name)) = published_row(&model_id) else {
                panic!("case {case:?}: the published catalogues must carry {model_id:?}");
            };
            // The brand is the published name without the geography's own label.
            let name = text(&summary, "inferenceProfileName");
            let geography = profile_id
                .split_once('.')
                .map(|(prefix, _)| prefix.to_uppercase())
                .unwrap_or_default();
            let brand = name
                .strip_prefix(&format!("{geography} "))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the published name opens with the geography's label \
                         {geography:?}, got {name:?}"
                    )
                })
                .to_string();

            // The provider's name is stated at most once at the head of the brand: what
            // follows it is the model's name, which does not open with it again.
            let doubled = brand
                .strip_prefix(provider)
                .is_some_and(|rest| opens_with(rest.trim_start(), provider));
            assert!(
                !doubled,
                "case {case:?}: the brand states {provider:?} once, got {brand:?}"
            );
            if provider != AWS_PROVIDER && opens_with(model_name, provider) {
                already_branded += 1;
                assert!(
                    brand.starts_with(model_name),
                    "case {case:?}: a model whose own name {model_name:?} carries its \
                     provider's name is branded by that name, got {brand:?}"
                );
            }

            // And the description names the model by that same brand.
            let description = text(&summary, "description");
            assert!(
                description.starts_with(&format!("Routes requests to {brand} in ")),
                "case {case:?}: the description names the model by the brand {brand:?}, got \
                 {description:?}"
            );

            // The read of that same profile reports the same brand, so no caller sees two.
            let read = emu
                .call_in_region(
                    region,
                    "GET",
                    &format!("/inference-profiles/{}", label(&profile_id)),
                    None,
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: GetInferenceProfile must resolve the published profile, got \
                 {} {:?}",
                read.status, read.body
            );
            assert_eq!(
                (read.text("inferenceProfileName"), read.text("description")),
                (name.clone(), description.clone()),
                "case {case:?}: the read and the listing must report one brand"
            );
        }
    }

    assert!(
        already_branded > 0,
        "case \"the catalogue\": some published model's own name opens with its provider's \
         name, or this suite says nothing about the rule it is here for"
    );
}
