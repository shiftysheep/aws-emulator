// SPDX-License-Identifier: CC0-1.0

//! WHICH models cross-region inference CARRIES: the membership of the `SYSTEM_DEFINED`
//! catalogue, read end to end over the same `MultiServiceRouter` the emulator boots.
//!
//! # The rule under test
//!
//! **A cross-region inference profile is published over a model the capability's own
//! supported-models table carries, and over no other model.** Answering with a turn of text
//! is what makes a model routABLE — a model that answers with an image, an embedding vector
//! or a spoken turn is invoked in a region that holds it — but it is not what turns the
//! routing on for it: the models the capability's table does not list carry no profile in any
//! geography, however much text they answer with (`crate::state`'s
//! `MODELS_CROSS_REGION_INFERENCE_DOES_NOT_CARRY`). A profile that named one of them would
//! have an id that resolves to nothing on AWS, so a client that routed a model by it would
//! bind to a profile that does not exist.
//!
//! The consequences asserted here are the two a client sees: the listing of each geography
//! carries no such profile, and `GetInferenceProfile` resolves none — while the models the
//! table DOES carry still have theirs, in every geography that holds two of their regions, so
//! the rule narrows the catalogue rather than emptying it.
//!
//! # What the tables below generalise over
//!
//! The rows cover every model the capability's table omits — four providers, a model offered
//! on demand under its own id and one offered no longer — read in each of the three
//! geographies the catalogue publishes (of three different sizes) and in a region belonging to
//! none. The models pinned as CARRIED span a provider AWS publishes itself and three others,
//! a model offered through a cross-region profile alone, a model offered no longer, and
//! profiles published on each of the three classes of publication day; none of them is the
//! profile the issue cited.

use std::collections::BTreeSet;

use serde_json::Value;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, Emulator, Reply, REGION};

/// `InferenceProfileType` — the published half of the catalogue
/// (`smithy_query(query="shape",shape="InferenceProfileType")`).
const SYSTEM_DEFINED: &str = "SYSTEM_DEFINED";

/// `(case, region)` rows: one region of each geography the catalogue publishes, and a region
/// belonging to none.
const REGIONS: &[(&str, &str)] = &[
    ("a region of the us geography", REGION),
    ("a region of the eu geography", "eu-west-1"),
    ("a region of the apac geography", "ap-southeast-1"),
    ("a region of no geography", "sa-east-1"),
];

/// Models the published catalogue DOES carry a cross-region profile over, as `(case, the
/// region to read it in, modelId)`.
///
/// Each is a model the issue did not cite, and the rows span what the rule generalises over:
/// a model AWS publishes itself, models published by three other providers, a model reached
/// through a cross-region profile ALONE, a model this service offers no longer, each of the
/// three geographies, and models published before and after the capability's own first day.
const CARRIED_MODELS: &[(&str, &str, &str)] = &[
    ("a model AWS publishes itself", REGION, "amazon.nova-micro-v1:0"),
    (
        "that same model in the eu geography",
        "eu-west-1",
        "amazon.nova-micro-v1:0",
    ),
    (
        "a model offered through a cross-region profile alone, in the apac geography",
        "ap-southeast-1",
        "meta.llama4-scout-17b-instruct-v1:0",
    ),
    (
        "a model this service offers no longer",
        REGION,
        "meta.llama3-2-3b-instruct-v1:0",
    ),
    (
        "a model published after the capability",
        REGION,
        "qwen.qwen3-32b-v1:0",
    ),
    (
        "a model of a provider the issue did not cite, in the eu geography",
        "eu-west-1",
        "writer.palmyra-x5-v1:0",
    ),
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

async fn get_published(emu: &Emulator, region: &str, identifier: &str) -> Reply {
    emu.call_in_region(
        region,
        "GET",
        &format!("/inference-profiles/{}", label(identifier)),
        None,
    )
    .await
}

fn listed_ids(case: &str, listing: &Reply) -> BTreeSet<String> {
    assert_eq!(
        listing.status, 200,
        "case {case:?}: ListInferenceProfiles must answer 200, got {} {:?}",
        listing.status, listing.body
    );
    listing
        .get("inferenceProfileSummaries")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|row| {
            row.get("inferenceProfileId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The id a profile over `model_id` would carry in `region`, or `None` for a region of no
/// geography — the crate's own composition, so the suite and the catalogue cannot drift on
/// how a published profile is named.
fn profile_id_in(region: &str, model_id: &str) -> Option<String> {
    bedrock::state::cross_region_profile_id(region, model_id)
}

#[tokio::test]
async fn no_profile_is_published_over_a_model_the_capability_does_not_carry() {
    let emu = emulator();

    for (region_case, region) in REGIONS {
        let listed = listed_ids(region_case, &list_published(&emu, region).await);
        for model_id in bedrock::state::MODELS_CROSS_REGION_INFERENCE_DOES_NOT_CARRY {
            let case = format!("{region_case} / {model_id}");
            let Some(profile_id) = profile_id_in(region, model_id) else {
                // A region of no geography publishes no profile at all, which the catalogue
                // suite asserts; there is no id to look for here.
                continue;
            };
            assert!(
                !listed.contains(&profile_id),
                "case {case:?}: cross-region inference does not carry {model_id:?}, so the \
                 listing must not carry {profile_id:?}, and it carries {listed:?}"
            );
            // And the id resolves to nothing, rather than to a profile nothing published.
            let read = get_published(&emu, region, &profile_id).await;
            assert_eq!(
                read.status, 404,
                "case {case:?}: {profile_id:?} names no published profile, so the read must \
                 answer 404, got {} {:?}",
                read.status, read.body
            );
        }
    }
}

#[tokio::test]
async fn the_models_the_capability_carries_keep_their_published_profiles() {
    let emu = emulator();

    for (case, region, model_id) in CARRIED_MODELS {
        let listed = listed_ids(case, &list_published(&emu, region).await);
        let profile_id = profile_id_in(region, model_id).unwrap_or_else(|| {
            panic!("case {case:?}: {region:?} belongs to a geography this catalogue publishes")
        });
        assert!(
            listed.contains(&profile_id),
            "case {case:?}: cross-region inference carries {model_id:?}, so the listing of \
             {region} must carry {profile_id:?}, and it carries {listed:?}"
        );
        let read = get_published(&emu, region, &profile_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetInferenceProfile must resolve {profile_id:?}, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.text("type"),
            SYSTEM_DEFINED,
            "case {case:?}: the profile Amazon Bedrock publishes is {SYSTEM_DEFINED}, got {:?}",
            read.body
        );
    }
}

#[test]
fn every_model_the_capability_omits_is_one_the_catalogue_publishes_and_can_invoke() {
    // `inferenceTypesSupported` for a model offered ONLY through a cross-region profile:
    // such a model is invoked by naming the profile, so omitting its profile would leave
    // nothing able to invoke it, and no row of the table may name one.
    const INFERENCE_PROFILE_ONLY: &str = "INFERENCE_PROFILE";

    for model_id in bedrock::state::MODELS_CROSS_REGION_INFERENCE_DOES_NOT_CARRY {
        let model = bedrock::state::FOUNDATION_MODELS
            .iter()
            .chain(bedrock::state::PAST_END_OF_LIFE_MODELS.iter())
            .find(|model| model.model_id == *model_id);
        let Some(model) = model else {
            panic!(
                "case {model_id:?}: the table names a model no published catalogue carries, so \
                 it says nothing about any profile"
            );
        };
        assert_eq!(
            model.output_modalities,
            ["TEXT"],
            "case {model_id:?}: the table is about the models that ANSWER WITH TEXT and carry \
             no profile all the same; a model answering otherwise carries none by the modality \
             rule, got {:?}",
            model.output_modalities
        );
        assert!(
            model.inference_types_supported != [INFERENCE_PROFILE_ONLY],
            "case {model_id:?}: a model offered through a cross-region profile alone is \
             invoked by naming that profile, so the table must not omit it, got {:?}",
            model.inference_types_supported
        );
    }
}
