// SPDX-License-Identifier: CC0-1.0

//! Which OFFERING a published foundation-model id is served under.
//!
//! The rule under test, asserted over a SET of catalogue rows rather than over one recorded
//! listing: **Amazon Bedrock publishes a model's throughput offerings under SEPARATE model
//! ids — a base id in "Amazon Bedrock base model IDs (on-demand throughput)", served on
//! demand or through a cross-region inference profile, and the version-and-context qualified
//! id of the same model in the provisioned-throughput table beside it — so a catalogue row
//! names exactly ONE inference type, the one its own id is published under, and
//! `featuresSupported.provisionedThroughput` is published for the qualified row alone.**
//!
//! What follows from it, and is asserted here:
//!
//! 1. no row of the published catalogue names two offerings, whatever the model answers with
//!    and whoever publishes it;
//! 2. the two ids of one model carry the same published facts and differ in the offering:
//!    the base row names on demand or the profile, the qualified row names reserved capacity;
//! 3. `byInferenceType` narrows the listing accordingly — the provisioned listing is the
//!    qualified ids and the on-demand listing carries none of them;
//! 4. a Provisioned Throughput is therefore bought over the QUALIFIED id, and a purchase that
//!    names the base id is refused as a model no reserved capacity is offered over.
//!
//! `inferenceTypesSupported` is modelled (`smithy_query(query="shape",
//! shape="FoundationModelSummary")` lists it) while `featuresSupported` is recorded behaviour
//! only, so the expectations below are the rule above, stated per row and checked against the
//! published catalogue.

use serde_json::{json, Value};

use bedrock::state::{FoundationModel, FOUNDATION_MODELS};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, Emulator, Reply, REGION};

/// The path `ListFoundationModels` is bound to, and the prefix `GetFoundationModel` reads one
/// model under (`smithy_query(query="operation",operation="ListFoundationModels")`).
const PATH: &str = "/foundation-models";

/// `InferenceType` — the offering of a base model id served on demand.
const ON_DEMAND: &str = "ON_DEMAND";
/// `InferenceType` — the offering of the qualified id reserved capacity is bought over.
const PROVISIONED: &str = "PROVISIONED";
/// What the catalogue publishes for a model invoked by naming a cross-region inference
/// profile rather than the model id: recorded behaviour, like the catalogue's other
/// unmodelled values.
const INFERENCE_PROFILE: &str = "INFERENCE_PROFILE";

/// One model published under TWO ids: the base id it is served under and the
/// version-and-context qualified id reserved capacity over it is bought under.
///
/// The rows span what the model answers with (an embedding vector, a multimodal embedding, a
/// turn of text), who publishes it (Amazon, Cohere, Meta), the point of its lifecycle
/// (available and deprecated), whether a customization job accepts it, and the shape of the
/// BASE id the on-demand offering is published under (a bare id and one that already carries
/// a version qualifier) — the attributes the rule generalises over. No row's base id is
/// published under a cross-region profile, because the catalogue publishes no profile-only
/// base id that also carries a qualified row: that offering is read by the
/// `batch_capable_model_discovery` suite's contrast rows and by
/// `foundation_model_deprecation_window` instead. `amazon.titan-embed-text-v2:0`, the id the
/// issue this rule was written for cites, is covered by the catalogue-wide assertion below
/// rather than by a row here.
struct Pair {
    /// The base id, in "base model IDs (on-demand throughput)".
    base: &'static str,
    /// The qualified id of the SAME model, in the provisioned-throughput table.
    qualified: &'static str,
    /// What this row contributes.
    note: &'static str,
    /// The offering the base id is published under.
    base_offering: &'static str,
}

const PAIRS: &[Pair] = &[
    Pair {
        base: "amazon.titan-embed-text-v1",
        qualified: "amazon.titan-embed-text-v1:2:8k",
        note: "an embedding model served on demand, whose qualified id adds a context length",
        base_offering: ON_DEMAND,
    },
    Pair {
        base: "amazon.titan-embed-image-v1",
        qualified: "amazon.titan-embed-image-v1:0",
        note: "a multimodal embedding model whose qualified id is the one a customization job \
               names as well",
        base_offering: ON_DEMAND,
    },
    Pair {
        base: "cohere.command-text-v14",
        qualified: "cohere.command-text-v14:7:4k",
        note: "a DEPRECATED text model of a third-party provider: reserved capacity outlives \
               the model's move into legacy state",
        base_offering: ON_DEMAND,
    },
    Pair {
        base: "cohere.embed-multilingual-v3",
        qualified: "cohere.embed-multilingual-v3:0:512",
        note: "a model published under more than one qualified id",
        base_offering: ON_DEMAND,
    },
    Pair {
        base: "meta.llama3-1-70b-instruct-v1:0",
        qualified: "meta.llama3-1-70b-instruct-v1:0:128k",
        note: "a text model whose base id already carries a version qualifier",
        base_offering: ON_DEMAND,
    },
    Pair {
        base: "meta.llama3-1-8b-instruct-v1:0",
        qualified: "meta.llama3-1-8b-instruct-v1:0:128k",
        note: "the next size down of the same generation, served on demand under its own base \
               id while its reserved capacity is bought over the qualified one",
        base_offering: ON_DEMAND,
    },
];

async fn list(emu: &Emulator, query: &str) -> Reply {
    let path = if query.is_empty() {
        PATH.to_string()
    } else {
        format!("{PATH}?{query}")
    };
    emu.call_in_region(REGION, "GET", &path, None).await
}

async fn read(emu: &Emulator, model_id: &str) -> Reply {
    emu.call_in_region(REGION, "GET", &format!("{PATH}/{}", label(model_id)), None)
        .await
}

/// Every summary a listing carries.
fn summaries(case: &str, reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: a listing must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("modelSummaries")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: modelSummaries must be a present array, got {:?}",
                reply.body
            )
        })
        .clone()
}

/// The summary `model_id` is reported under.
fn summary_of(case: &str, listed: &[Value], model_id: &str) -> Value {
    listed
        .iter()
        .find(|row| row.get("modelId").and_then(Value::as_str) == Some(model_id))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the listing must carry {model_id:?}"))
}

/// The inference types a summary reports.
fn offerings(case: &str, summary: &Value) -> Vec<String> {
    summary
        .get("inferenceTypesSupported")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: every summary reports inferenceTypesSupported, got {summary:?}")
        })
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: an inference type is a string"))
                .to_string()
        })
        .collect()
}

/// Whether the summary publishes reserved capacity as a FEATURE of the model id.
fn provisioned_feature(case: &str, summary: &Value) -> Option<bool> {
    summary
        .get("featuresSupported")
        .unwrap_or_else(|| panic!("case {case:?}: every summary reports featuresSupported"))
        .get("provisionedThroughput")
        .and_then(Value::as_bool)
}

/// The catalogue row `model_id` names.
fn row(case: &str, model_id: &str) -> &'static FoundationModel {
    FOUNDATION_MODELS
        .iter()
        .find(|model| model.model_id == model_id)
        .unwrap_or_else(|| panic!("case {case:?}: the catalogue must publish {model_id:?}"))
}

// ---------------------------------------------------------------------------------------
// 1. A row names the ONE offering its own id is published under.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn every_published_row_names_one_offering_and_publishes_the_feature_to_match() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu, "").await);
    assert!(
        listed.len() > 1,
        "case \"the whole catalogue\": the catalogue must publish more than one model for the \
         rule to bite, got {} rows",
        listed.len()
    );

    for summary in &listed {
        let model_id = summary
            .get("modelId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("every summary reports its modelId, got {summary:?}"));
        let published = offerings(model_id, summary);
        assert_eq!(
            published.len(),
            1,
            "case {model_id:?}: a row names the one offering its own id is published under, \
             expected 1 inference type, got {published:?}"
        );
        assert!(
            [ON_DEMAND, PROVISIONED, INFERENCE_PROFILE].contains(&published[0].as_str()),
            "case {model_id:?}: the one offering a row names is one of the offerings a model \
             id is published under, got {:?}",
            published[0]
        );
        // And the feature follows the offering rather than being published beside it.
        assert_eq!(
            provisioned_feature(model_id, summary),
            Some(published[0] == PROVISIONED),
            "case {model_id:?}: the row is offered under {published:?}, so expected \
             featuresSupported.provisionedThroughput {:?}, got {:?}",
            published[0] == PROVISIONED,
            provisioned_feature(model_id, summary)
        );
    }
}

// ---------------------------------------------------------------------------------------
// 2. The two ids of one model: same facts, different offering.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn the_qualified_id_of_a_model_carries_the_reserved_capacity_and_the_base_id_does_not() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu, "").await);

    for pair in PAIRS {
        let case = pair.qualified;
        let note = pair.note;
        let base = summary_of(case, &listed, pair.base);
        let qualified = summary_of(case, &listed, pair.qualified);

        assert_eq!(
            offerings(case, &base),
            vec![pair.base_offering.to_string()],
            "case {case:?} ({note}): expected the base id {:?} to be published under \
             {:?}, got {:?}",
            pair.base,
            pair.base_offering,
            offerings(case, &base)
        );
        assert_eq!(
            offerings(case, &qualified),
            vec![PROVISIONED.to_string()],
            "case {case:?} ({note}): expected the qualified id to publish the \
             reserved-capacity offering, got {:?}",
            offerings(case, &qualified)
        );

        // One published model: every other fact of it is the same under both ids.
        let base_row = row(case, pair.base);
        let qualified_row = row(case, pair.qualified);
        assert_eq!(
            (
                qualified_row.model_name,
                qualified_row.provider_name,
                qualified_row.model_family,
                qualified_row.input_modalities,
                qualified_row.output_modalities,
                qualified_row.lifecycle_status,
                qualified_row.start_of_life_time,
                qualified_row.legacy_window,
            ),
            (
                base_row.model_name,
                base_row.provider_name,
                base_row.model_family,
                base_row.input_modalities,
                base_row.output_modalities,
                base_row.lifecycle_status,
                base_row.start_of_life_time,
                base_row.legacy_window,
            ),
            "case {case:?} ({note}): the two ids name ONE published model, so expected the \
             qualified row to publish the base row's facts, got {qualified_row:?}"
        );

        // And a read of the qualified id answers what the listing carries for it.
        let reply = read(&emu, pair.qualified).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?} ({note}): a read of a published model must answer 200, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.get("modelDetails"),
            qualified,
            "case {case:?} ({note}): expected the read to report the listed projection \
             {qualified:?}, got {:?}",
            reply.get("modelDetails")
        );
    }
}

// ---------------------------------------------------------------------------------------
// 3. A filter narrows the listing to the ids published under the value it names.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn the_inference_type_filter_narrows_the_listing_to_the_ids_of_that_offering() {
    let emu = emulator();

    let provisioned: Vec<String> = summaries(
        "the provisioned listing",
        &list(&emu, "byInferenceType=PROVISIONED").await,
    )
    .iter()
    .filter_map(|row| row.get("modelId").and_then(Value::as_str))
    .map(str::to_string)
    .collect();
    let on_demand: Vec<String> = summaries(
        "the on-demand listing",
        &list(&emu, "byInferenceType=ON_DEMAND").await,
    )
    .iter()
    .filter_map(|row| row.get("modelId").and_then(Value::as_str))
    .map(str::to_string)
    .collect();

    for pair in PAIRS {
        let case = pair.qualified;
        assert!(
            provisioned.iter().any(|id| id == pair.qualified),
            "case {case:?}: the provisioned listing must carry the qualified id, got {} rows \
             without it",
            provisioned.len()
        );
        assert!(
            !provisioned.iter().any(|id| id == pair.base),
            "case {case:?}: the provisioned listing must not carry the base id {:?}, which is \
             published under {:?}",
            pair.base,
            pair.base_offering
        );
        assert!(
            !on_demand.iter().any(|id| id == pair.qualified),
            "case {case:?}: the on-demand listing must not carry the qualified id, which is \
             published under {PROVISIONED:?}"
        );
        assert_eq!(
            on_demand.iter().any(|id| id == pair.base),
            pair.base_offering == ON_DEMAND,
            "case {case:?}: the base id {:?} is published under {:?}, so the on-demand \
             listing carries it exactly while that is {ON_DEMAND:?}",
            pair.base,
            pair.base_offering
        );
    }
}

// ---------------------------------------------------------------------------------------
// 4. A Provisioned Throughput is bought over the qualified id and refused over the base id.
// ---------------------------------------------------------------------------------------

/// The sentence a purchase over a model id no reserved capacity is offered over is refused
/// with, written out here rather than read off the crate so this suite pins what a client
/// reads.
const NOT_SUPPORTED: &str = "The provided model is not supported for provisioned throughput.";

#[tokio::test]
async fn reserved_capacity_is_bought_over_the_qualified_id_and_refused_over_the_base_id() {
    let emu = emulator();

    for (index, pair) in PAIRS.iter().enumerate() {
        let case = pair.qualified;
        let note = pair.note;
        let bought = emu
            .call_in_region(
                REGION,
                "POST",
                "/provisioned-model-throughput",
                Some(json!({
                    "provisionedModelName": format!("pt-offering-{index}"),
                    "modelId": pair.qualified,
                    "modelUnits": 1,
                    "commitmentDuration": "OneMonth",
                })),
            )
            .await;
        assert_eq!(
            bought.status, 201,
            "case {case:?} ({note}): reserved capacity is bought over the qualified id, so the \
             purchase must answer 201, got {} {:?}",
            bought.status, bought.body
        );

        let refused = emu
            .call_in_region(
                REGION,
                "POST",
                "/provisioned-model-throughput",
                Some(json!({
                    "provisionedModelName": format!("pt-offering-base-{index}"),
                    "modelId": pair.base,
                    "modelUnits": 1,
                    "commitmentDuration": "OneMonth",
                })),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?} ({note}): no reserved capacity is offered over the base id {:?}, so \
             the purchase must be refused 400 ValidationException, got {} {:?}",
            pair.base,
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.text("message"),
            NOT_SUPPORTED,
            "case {case:?} ({note}): the refusal states the sentence of its class, got {:?}",
            refused.text("message")
        );
    }
}
