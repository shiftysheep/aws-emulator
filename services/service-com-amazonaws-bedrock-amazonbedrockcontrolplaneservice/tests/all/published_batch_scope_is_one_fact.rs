// SPDX-License-Identifier: CC0-1.0

//! Whether a model invocation job may run a published model in a region scope is ONE
//! published fact, however many members of a summary report it.
//!
//! `ListFoundationModels` reports that fact twice for every model that answers a turn:
//! `batchSupported.baseModelSupported` / `.crossRegionSupported` answer whether a job
//! submitted where the model is offered, and from another region, may run it, and
//! `featuresSupported.batchInference.inRegion` / `.crossRegion` answer whether the
//! batch-inference feature is published for the model in that same scope. Two reports of one
//! published fact cannot disagree, so each pair is read out of the ONE published per-scope
//! list this crate holds — not out of a second copy carried on the catalog row — and this
//! suite asserts that over EVERY row of the catalog rather than over one recorded summary.
//!
//! The Converse figures beside them are per-model published values for the same reason: a
//! Claude model whose entry states no effort control of its own reports the size its LINE
//! generates when a request asks for none, which that line publishes as the model's own
//! ceiling, and the provider-field schema the line publishes is bounded by that same ceiling —
//! so a request that reads the ceiling and then spends it on reasoning is within what the
//! schema admits. A model of the generation published WITH an effort control states both
//! figures and the field set itself, so it departs from its line on all three at once.

use serde_json::Value;

use bedrock::state::FOUNDATION_MODELS;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{emulator, label, Emulator, Reply, REGION};

/// The path `ListFoundationModels` is bound to, and the prefix `GetFoundationModel` reads one
/// model under (`smithy_query(query="operation",operation="ListFoundationModels")`).
const PATH: &str = "/foundation-models";

async fn list(emu: &Emulator) -> Reply {
    emu.call_in_region(REGION, "GET", PATH, None).await
}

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

/// The boolean member `name` of `record`, or `None` when the record omits it.
fn flag(record: &Value, name: &str) -> Option<bool> {
    record.get(name).and_then(Value::as_bool)
}

#[tokio::test]
async fn the_two_reports_of_batch_support_agree_for_every_published_model() {
    let emu = emulator();
    let listed = summaries("every published model", &list(&emu).await);
    let mut disagreeing: Vec<String> = Vec::new();
    for summary in &listed {
        let model_id = summary
            .get("modelId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let Some(batch) = summary.get("batchSupported") else {
            continue;
        };
        let feature = summary
            .get("featuresSupported")
            .and_then(|features| features.get("batchInference"))
            .cloned()
            .unwrap_or(Value::Null);
        let in_region = (flag(batch, "baseModelSupported"), flag(&feature, "inRegion"));
        let cross_region = (
            flag(batch, "crossRegionSupported"),
            flag(&feature, "crossRegion"),
        );
        if in_region.0 != in_region.1 || cross_region.0 != cross_region.1 {
            disagreeing.push(format!(
                "{model_id}: in-region {in_region:?}, cross-region {cross_region:?}"
            ));
        }
    }
    assert!(
        disagreeing.is_empty(),
        "case {:?}: batchSupported and featuresSupported.batchInference report one published \
         fact per scope, so they must agree; they disagree (batchSupported, featuresSupported) \
         for {} of {} listed models: {disagreeing:?}",
        "every published model",
        disagreeing.len(),
        listed.len()
    );
}

/// The rows this suite pins the per-scope answer for, one per combination of the two scopes
/// the published lists carry, so the rule is read on a model each list admits, on a model
/// only one of them admits, and on a model neither admits.
const SCOPE_CASES: &[(&str, bool, bool)] = &[
    // A model both published lists carry.
    ("deepseek.v3-v1:0", true, false),
    // A model the cross-region list carries and the in-region list does not: a job may run it
    // from another region alone.
    ("anthropic.claude-haiku-4-5-20251001-v1:0", false, true),
    // A model the in-region list carries and the cross-region list does not.
    ("qwen.qwen3-235b-a22b-2507-v1:0", true, false),
    // A model neither list carries, where a freshly published row starts.
    ("anthropic.claude-opus-4-8", false, false),
];

#[tokio::test]
async fn each_scope_answers_out_of_its_own_published_list() {
    let emu = emulator();
    let listed = summaries("per-scope rows", &list(&emu).await);
    for (model_id, in_region, cross_region) in SCOPE_CASES {
        let summary = listed
            .iter()
            .find(|row| row.get("modelId").and_then(Value::as_str) == Some(*model_id))
            .unwrap_or_else(|| panic!("case {model_id:?}: the listing must carry the model"));
        let batch = summary
            .get("batchSupported")
            .unwrap_or_else(|| panic!("case {model_id:?}: expected a batchSupported record"));
        assert_eq!(
            (
                flag(batch, "baseModelSupported"),
                flag(batch, "crossRegionSupported")
            ),
            (Some(*in_region), Some(*cross_region)),
            "case {model_id:?}: expected batchSupported to report in-region {in_region} and \
             cross-region {cross_region}, got {batch:?}"
        );
        // The same answer through the read of that one model, so a listing and a read cannot
        // disagree about it.
        let reply = emu
            .call_in_region(REGION, "GET", &format!("{PATH}/{}", label(model_id)), None)
            .await;
        let details = reply.get("modelDetails");
        let read_batch = details
            .get("batchSupported")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            read_batch,
            summary.get("batchSupported").cloned().unwrap_or(Value::Null),
            "case {model_id:?}: expected the read to report the listed batchSupported, got {:?}",
            reply.body
        );
    }
}

/// The Claude rows this suite pins the published Converse figures for: the model the report
/// cites and three more of the same line, including one the report does not name, so the rule
/// is read on more than the recorded row.
///
/// Every row is of the generation whose entry states NO effort control, which is the generation
/// that reads both figures and the field set off its line.
const CONVERSE_CASES: &[(&str, i64)] = &[
    ("anthropic.claude-haiku-4-5-20251001-v1:0", 64_000),
    ("anthropic.claude-sonnet-4-5-20250929-v1:0", 64_000),
    ("anthropic.claude-opus-4-1-20250805-v1:0", 32_000),
    ("anthropic.claude-opus-4-5-20251101-v1:0", 64_000),
];

/// The rows of the generation published WITH an effort control: their entries state both
/// generation figures and the field set themselves, so the line's answers do not reach them.
///
/// More than the one row the report cites, and one line of each branded name the generation
/// carries, so the rule is read across the generation rather than on the recorded model alone.
/// What the entry publishes as its `modelFamily` is a SEPARATE published fact, asserted by
/// [`PUBLISHED_FAMILY_CASES`] below: two entries of one line that state the same effort control
/// can still publish different families.
const EFFORT_CASES: &[&str] = &[
    "anthropic.claude-opus-5-5",
    "anthropic.claude-opus-4-7",
    "anthropic.claude-opus-4-6-v1",
    "anthropic.claude-sonnet-5",
    "anthropic.claude-haiku-5-5",
    "anthropic.claude-fable-5-1",
];

/// The figures that generation publishes: a small default answer size under a far larger
/// ceiling, because the size of its answer is chosen by the effort a request asks for.
const EFFORT_MAX_TOKENS_DEFAULT: i64 = 4096;
const EFFORT_MAX_TOKENS_MAXIMUM: i64 = 128_000;

#[tokio::test]
async fn the_effort_generation_publishes_its_own_figures_and_field_set() {
    let emu = emulator();
    let listed = summaries("the effort generation", &list(&emu).await);
    for model_id in EFFORT_CASES {
        let summary = listed
            .iter()
            .find(|row| row.get("modelId").and_then(Value::as_str) == Some(*model_id))
            .unwrap_or_else(|| panic!("case {model_id:?}: the listing must carry the model"));
        let converse = summary
            .get("converse")
            .unwrap_or_else(|| panic!("case {model_id:?}: expected a converse record"));
        assert_eq!(
            converse.get("maxTokensMaximum").and_then(Value::as_i64),
            Some(EFFORT_MAX_TOKENS_MAXIMUM),
            "case {model_id:?}: expected converse.maxTokensMaximum \
             {EFFORT_MAX_TOKENS_MAXIMUM}, got {converse:?}"
        );
        assert_eq!(
            converse.get("maxTokensDefault").and_then(Value::as_i64),
            Some(EFFORT_MAX_TOKENS_DEFAULT),
            "case {model_id:?}: expected converse.maxTokensDefault \
             {EFFORT_MAX_TOKENS_DEFAULT}, got {converse:?}"
        );
        let schema = converse
            .get("additionalRequestFieldsSchema")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {model_id:?}: expected a published field schema, got {converse:?}")
            });
        let parsed: Value = serde_json::from_str(schema).unwrap_or_else(|error| {
            panic!("case {model_id:?}: expected a JSON schema, got {schema:?}: {error}")
        });
        assert_eq!(
            parsed
                .get("output_config")
                .and_then(|config| config.get("effort"))
                .and_then(|effort| effort.get("default"))
                .and_then(Value::as_str),
            Some("medium"),
            "case {model_id:?}: expected the entry to publish the effort an answer is produced \
             under, got {schema:?}"
        );
        assert!(
            parsed.get("reasoningConfig").is_none(),
            "case {model_id:?}: an entry that states an effort control does not also carry its \
             line's reasoning budget, got {schema:?}"
        );
    }
}

/// The `modelFamily` each Claude entry publishes, by `modelId`: the line name behind the
/// provider's brand up to and including the `4.6` entries, and the line name ALONE from the
/// entries published after them.
///
/// Spelled out here rather than read off the crate, so a re-derivation of the family from
/// something else — the model id, or what the entry's Converse record states — fails this suite
/// instead of following it. The rows deliberately straddle that change on BOTH sides of one
/// line, including two entries that publish the same effort control and still differ here
/// (`anthropic.claude-opus-4-6-v1` and `anthropic.claude-opus-4-7`), which is why the suite
/// above asserts nothing about the family.
const PUBLISHED_FAMILY_CASES: &[(&str, &str)] = &[
    ("anthropic.claude-haiku-4-5-20251001-v1:0", "Claude Haiku"),
    ("anthropic.claude-opus-4-1-20250805-v1:0", "Claude Opus"),
    ("anthropic.claude-opus-4-5-20251101-v1:0", "Claude Opus"),
    ("anthropic.claude-opus-4-6-v1", "Claude Opus"),
    ("anthropic.claude-sonnet-4-5-20250929-v1:0", "Claude Sonnet"),
    ("anthropic.claude-sonnet-4-6", "Claude Sonnet"),
    ("anthropic.claude-opus-4-7", "Opus"),
    ("anthropic.claude-opus-4-8", "Opus"),
    ("anthropic.claude-opus-5", "Opus"),
    ("anthropic.claude-opus-5-5", "Opus"),
    ("anthropic.claude-sonnet-5", "Sonnet"),
    ("anthropic.claude-sonnet-5-5", "Sonnet"),
    ("anthropic.claude-haiku-5-5", "Haiku"),
    ("anthropic.claude-fable-5", "Fable"),
    ("anthropic.claude-fable-5-1", "Fable"),
    ("anthropic.claude-fable-5-2", "Fable"),
];

#[tokio::test]
async fn each_entry_publishes_the_family_its_own_row_carries() {
    let emu = emulator();
    let listed = summaries("the published families", &list(&emu).await);
    for (model_id, family) in PUBLISHED_FAMILY_CASES {
        let summary = listed
            .iter()
            .find(|row| row.get("modelId").and_then(Value::as_str) == Some(*model_id))
            .unwrap_or_else(|| panic!("case {model_id:?}: the listing must carry the model"));
        assert_eq!(
            summary.get("modelFamily").and_then(Value::as_str),
            Some(*family),
            "case {model_id:?}: expected the published family {family:?}, got {summary:?}"
        );
        // The same answer through the read of that one model, so a listing and a read cannot
        // disagree about it.
        let reply = emu
            .call_in_region(REGION, "GET", &format!("{PATH}/{}", label(model_id)), None)
            .await;
        let details = reply.get("modelDetails");
        assert_eq!(
            details.get("modelFamily").and_then(Value::as_str),
            Some(*family),
            "case {model_id:?}: expected the read to report the listed family, got {:?}",
            reply.body
        );
    }
}

#[tokio::test]
async fn the_claude_line_publishes_its_ceiling_as_its_default_and_inside_its_field_schema() {
    let emu = emulator();
    let listed = summaries("the Claude line", &list(&emu).await);
    for (model_id, ceiling) in CONVERSE_CASES {
        let summary = listed
            .iter()
            .find(|row| row.get("modelId").and_then(Value::as_str) == Some(*model_id))
            .unwrap_or_else(|| panic!("case {model_id:?}: the listing must carry the model"));
        let converse = summary
            .get("converse")
            .unwrap_or_else(|| panic!("case {model_id:?}: expected a converse record"));
        assert_eq!(
            converse.get("maxTokensMaximum").and_then(Value::as_i64),
            Some(*ceiling),
            "case {model_id:?}: expected converse.maxTokensMaximum {ceiling}, got {converse:?}"
        );
        assert_eq!(
            converse.get("maxTokensDefault").and_then(Value::as_i64),
            Some(*ceiling),
            "case {model_id:?}: expected the line's default answer size to be its own ceiling \
             {ceiling}, got {converse:?}"
        );
        let schema = converse
            .get("additionalRequestFieldsSchema")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {model_id:?}: expected a published field schema, got {converse:?}")
            });
        let parsed: Value = serde_json::from_str(schema).unwrap_or_else(|error| {
            panic!("case {model_id:?}: expected a JSON schema, got {schema:?}: {error}")
        });
        assert_eq!(
            parsed
                .get("reasoningConfig")
                .and_then(|config| config.get("budgetTokens"))
                .and_then(|budget| budget.get("maximum"))
                .and_then(Value::as_i64),
            Some(ceiling - 1),
            "case {model_id:?}: expected the reasoning budget to stop one token under the \
             model's own ceiling {ceiling}, got {schema:?}"
        );
    }
}

#[tokio::test]
async fn every_published_row_reports_a_ceiling_it_can_be_asked_for() {
    let emu = emulator();
    let listed = summaries("every published ceiling", &list(&emu).await);
    for summary in &listed {
        let model_id = summary
            .get("modelId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some(converse) = summary.get("converse") else {
            continue;
        };
        let Some(ceiling) = converse.get("maxTokensMaximum").and_then(Value::as_i64) else {
            continue;
        };
        assert!(
            ceiling > 0,
            "case {model_id:?}: expected a positive generation ceiling, got {ceiling}"
        );
        if let Some(default) = converse.get("maxTokensDefault").and_then(Value::as_i64) {
            assert!(
                default <= ceiling,
                "case {model_id:?}: expected the default answer size {default} to be within the \
                 published ceiling {ceiling}"
            );
        }
    }
    assert!(
        FOUNDATION_MODELS
            .iter()
            .any(|model| model.provider_name == "Anthropic"),
        "case {:?}: the catalog must carry the line these rules were read on",
        "every published ceiling"
    );
}
