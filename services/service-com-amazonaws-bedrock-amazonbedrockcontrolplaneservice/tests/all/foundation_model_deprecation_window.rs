// SPDX-License-Identifier: CC0-1.0

//! The LEGACY PERIOD the published catalog reports for a deprecated foundation model, read
//! end to end through `ListFoundationModels` and `GetFoundationModel`.
//!
//! # The rule
//!
//! How far through its life a model is, is published per model. A model whose deprecation
//! AWS has announced reports `LEGACY` TOGETHER WITH the legacy period published for it —
//! `legacyTime` ("Time when the model enters legacy state. Models in legacy state can still
//! be used …"), `endOfLifeTime` ("Time when the model is no longer available for use") and,
//! only where that access is published for the model, the `publicExtendedAccessTime`
//! ("Public extended access portion of the legacy period") INSIDE that period
//! (`smithy_query(query="shape",shape="FoundationModelLifecycle")`) — while a model still in
//! life reports `ACTIVE` and none of the three, because an instant nothing publishes is not
//! one to invent. `FoundationModelLifecycleStatus` declares exactly those two values, so a
//! deprecated generation reported as available is the one other answer the member can carry.
//!
//! Two consequences the tables below also pin: the point of life is a fact of the MODEL
//! rather than of one of its ids, so every published id of a model — its base id and the
//! version-and-context-qualified id reserved capacity over it is bought under — reports the
//! same period; and entering legacy state changes the LIFECYCLE and nothing else, so a
//! deprecated row goes on publishing the brand, modalities, streaming support, offering and
//! features published for the model.
//!
//! The catalog's membership and its per-model values are recorded behaviour rather than
//! modelled (`FoundationModelSummary` declares modelArn/modelId/modelName/providerName/
//! inputModalities/outputModalities/responseStreamingSupported/customizationsSupported/
//! inferenceTypesSupported/modelLifecycle only), so the expectations here are stated as the
//! rule above rather than read back off the handler's own projection.
//!
//! # What the tables generalise over
//!
//! The deprecated rows differ along everything the rule spans: the provider (Anthropic,
//! DeepSeek, Meta, Mistral AI, Stability AI, TwelveLabs, Writer), what the model answers (a
//! written turn and an image), the offering its id is published under (on demand, reserved
//! capacity under a qualified id, and a cross-region inference profile) and whether extended
//! access is published for it. The available rows span a model AWS publishes itself, one whose
//! qualified id is sold with reserved capacity, a third-party model reached through a profile
//! and a freshly offered one.

use serde_json::Value;

use crate::support::{date_time_seconds, emulator, label, Emulator, Reply, REGION};

/// `FoundationModelLifecycleStatus` — the status of a deprecated model and of an available
/// one (`crate::ops::types::FOUNDATION_MODEL_LIFECYCLE_STATUS_VALUES`).
const LEGACY: &str = "LEGACY";
const ACTIVE: &str = "ACTIVE";

/// The instants a legacy period is reported through, beside the launch instant every offered
/// model reports.
const WINDOW_MEMBERS: &[&str] = &["legacyTime", "endOfLifeTime", "publicExtendedAccessTime"];

/// One deprecated row: the model, what makes it a case of its own, and whether the catalog
/// publishes public extended access over it.
struct Deprecated {
    model_id: &'static str,
    note: &'static str,
    extended_access: bool,
}

/// The deprecated models the published catalog offers, spanning the providers, the answers
/// and the offerings the rule holds across — not only the generation the report cited.
const DEPRECATED: &[Deprecated] = &[
    Deprecated {
        model_id: "anthropic.claude-opus-4-5-20251101-v1:0",
        note: "a model reached through a cross-region profile, with extended access",
        extended_access: true,
    },
    Deprecated {
        model_id: "anthropic.claude-sonnet-4-5-20250929-v1:0",
        note: "a second model of the same provider's next line down, with extended access",
        extended_access: true,
    },
    Deprecated {
        model_id: "deepseek.r1-v1:0",
        note: "a third-party model offered on demand, with no extended access",
        extended_access: false,
    },
    Deprecated {
        model_id: "meta.llama3-70b-instruct-v1:0",
        note: "a model of a generation offered on demand alone",
        extended_access: false,
    },
    Deprecated {
        model_id: "meta.llama3-3-70b-instruct-v1:0",
        note: "a model whose qualified id is sold with reserved capacity",
        extended_access: false,
    },
    Deprecated {
        model_id: "meta.llama3-3-70b-instruct-v1:0:128k",
        note: "that qualified id itself, which names the same published model",
        extended_access: false,
    },
    Deprecated {
        model_id: "meta.llama4-scout-17b-instruct-v1:0",
        note: "a later generation of the same provider, reached through a profile",
        extended_access: false,
    },
    Deprecated {
        model_id: "mistral.mixtral-8x7b-instruct-v0:1",
        note: "a model of another provider, written out member by member",
        extended_access: false,
    },
    Deprecated {
        model_id: "stability.stable-image-ultra-v1:1",
        note: "a model that answers with an IMAGE rather than a turn of a conversation",
        extended_access: false,
    },
    Deprecated {
        model_id: "twelvelabs.pegasus-1-2-v1:0",
        note: "a model that reads a clip and answers about it",
        extended_access: false,
    },
    Deprecated {
        model_id: "writer.palmyra-x4-v1:0",
        note: "a model of a line whose whole generation is deprecated",
        extended_access: false,
    },
    Deprecated {
        model_id: "cohere.command-text-v14",
        note: "a model deprecated in an announcement of its own, so it carries that window",
        extended_access: false,
    },
];

/// The available models the second table reads: a model AWS publishes itself, one whose
/// qualified id is sold with reserved capacity, a third-party model reached through a profile,
/// and a freshly offered one.
const AVAILABLE: &[(&str, &str)] = &[
    ("amazon.nova-pro-v1:0", "a model AWS publishes itself"),
    (
        "meta.llama3-1-70b-instruct-v1:0",
        "a model still in life whose qualified id is sold with reserved capacity",
    ),
    (
        "anthropic.claude-opus-4-6-v1",
        "the generation that succeeds a deprecated one",
    ),
    (
        "openai.gpt-6.2-astra",
        "a freshly offered model, which has entered no legacy state",
    ),
];

/// The published ids of ONE model: its base id and the qualified id the catalog publishes the
/// same model under, which must report the same point of life.
const QUALIFIED_IDS: &[(&str, &str)] = &[
    (
        "meta.llama3-1-70b-instruct-v1:0",
        "meta.llama3-1-70b-instruct-v1:0:128k",
    ),
    (
        "meta.llama3-1-8b-instruct-v1:0",
        "meta.llama3-1-8b-instruct-v1:0:128k",
    ),
    (
        "meta.llama3-3-70b-instruct-v1:0",
        "meta.llama3-3-70b-instruct-v1:0:128k",
    ),
    (
        "cohere.command-light-text-v14",
        "cohere.command-light-text-v14:7:4k",
    ),
];

async fn list(emu: &Emulator) -> Reply {
    emu.call_in_region(REGION, "GET", "/foundation-models", None)
        .await
}

async fn read(emu: &Emulator, model_id: &str) -> Reply {
    emu.call_in_region(
        REGION,
        "GET",
        &format!("/foundation-models/{}", label(model_id)),
        None,
    )
    .await
}

/// The summaries a listing reported, keyed by `modelId`.
fn summaries(case: &str, reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the listing must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("modelSummaries")
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: modelSummaries must be an array, got {:?}", reply.body))
}

/// The one summary of `model_id`, which the listing must carry for an offered model.
fn summary_of(case: &str, listed: &[Value], model_id: &str) -> Value {
    let found: Vec<&Value> = listed
        .iter()
        .filter(|row| row.get("modelId").and_then(Value::as_str) == Some(model_id))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: the catalog must offer {model_id:?} under exactly one summary, got \
         {} of {} rows",
        found.len(),
        listed.len()
    );
    found[0].clone()
}

/// The `modelLifecycle` block of a summary.
fn lifecycle(case: &str, summary: &Value) -> Value {
    summary
        .get("modelLifecycle")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: every offered model reports its lifecycle, got {summary:?}"))
}

/// One instant of a reported lifecycle, as the seconds its RFC 3339 text names.
fn instant(case: &str, lifecycle: &Value, member: &str) -> Option<f64> {
    lifecycle.get(member).map(|value| {
        let text = value.as_str().unwrap_or_else(|| {
            panic!("case {case:?}: {member} is a modelled date-time, so it must be RFC 3339 text, got {value}")
        });
        date_time_seconds(case, text)
    })
}

#[tokio::test]
async fn a_deprecated_model_reports_legacy_with_the_period_published_for_it() {
    let emu = emulator();
    let listed = summaries("the whole catalog", &list(&emu).await);
    for row in DEPRECATED {
        let case = format!("{} ({})", row.model_id, row.note);
        let summary = summary_of(&case, &listed, row.model_id);
        let reported = lifecycle(&case, &summary);

        assert_eq!(
            reported.get("status").and_then(Value::as_str),
            Some(LEGACY),
            "case {case:?}: a model whose deprecation is published reports {LEGACY}, got \
             {reported:?}"
        );
        let launched = instant(&case, &reported, "startOfLifeTime").unwrap_or_else(|| {
            panic!("case {case:?}: an offered model has launched, got {reported:?}")
        });
        let entered = instant(&case, &reported, "legacyTime").unwrap_or_else(|| {
            panic!("case {case:?}: a deprecated model reports when it entered legacy state, got {reported:?}")
        });
        let ends = instant(&case, &reported, "endOfLifeTime").unwrap_or_else(|| {
            panic!("case {case:?}: a deprecated model reports its end of life, got {reported:?}")
        });
        assert!(
            launched < entered && entered < ends,
            "case {case:?}: the period must run launch -> legacy -> end of life, got \
             {launched} {entered} {ends}"
        );

        let extended = instant(&case, &reported, "publicExtendedAccessTime");
        assert_eq!(
            extended.is_some(),
            row.extended_access,
            "case {case:?}: extended access is published for this model: {}, got {reported:?}",
            row.extended_access
        );
        if let Some(extended) = extended {
            assert!(
                entered < extended && extended < ends,
                "case {case:?}: extended access is a portion INSIDE the legacy period, got \
                 {entered} {extended} {ends}"
            );
        }

        // A read of the one model answers the same period the listing reported: a listing and
        // a read report the same published row.
        let detail = read(&emu, row.model_id).await;
        assert_eq!(
            detail.status, 200,
            "case {case:?}: a deprecated model is still offered, so a read must answer 200, \
             got {} {:?}",
            detail.status, detail.body
        );
        assert_eq!(
            detail
                .get("modelDetails")
                .get("modelLifecycle")
                .cloned()
                .unwrap_or(Value::Null),
            reported,
            "case {case:?}: the read must report the period the listing did, got {:?}",
            detail.body
        );
    }
}

#[tokio::test]
async fn deprecation_leaves_every_other_published_fact_of_the_row_alone() {
    let emu = emulator();
    let listed = summaries("the whole catalog", &list(&emu).await);
    for row in DEPRECATED {
        let case = format!("{} ({})", row.model_id, row.note);
        let summary = summary_of(&case, &listed, row.model_id);

        // What the model is and what it takes and answers are published whatever point of
        // life it has reached, so none of them is dropped or emptied by the deprecation.
        for member in ["modelArn", "modelId", "modelName", "providerName"] {
            let value = summary.get(member).and_then(Value::as_str).unwrap_or("");
            assert!(
                !value.is_empty(),
                "case {case:?}: a deprecated row still publishes {member}, got {summary:?}"
            );
        }
        for member in ["inputModalities", "outputModalities", "inferenceTypesSupported"] {
            let values = summary
                .get(member)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert!(
                !values.is_empty(),
                "case {case:?}: a deprecated row still publishes {member}, got {summary:?}"
            );
        }
        assert!(
            summary.get("responseStreamingSupported").is_some(),
            "case {case:?}: a deprecated row still answers whether the model streams, got \
             {summary:?}"
        );
        assert!(
            summary.get("featuresSupported").is_some(),
            "case {case:?}: a deprecated row still publishes the features of the model, got \
             {summary:?}"
        );

        // A deprecated model takes no new customization job, which is the one published fact
        // its move into legacy state does settle.
        let customizations = summary
            .get("customizationsSupported")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            customizations.is_empty(),
            "case {case:?}: a deprecated model takes no new customization job, got \
             {customizations:?}"
        );
    }
}

#[tokio::test]
async fn an_available_model_reports_no_instant_of_a_legacy_period() {
    let emu = emulator();
    let listed = summaries("the whole catalog", &list(&emu).await);
    for (model_id, note) in AVAILABLE {
        let case = format!("{model_id} ({note})");
        let summary = summary_of(&case, &listed, model_id);
        let reported = lifecycle(&case, &summary);
        assert_eq!(
            reported.get("status").and_then(Value::as_str),
            Some(ACTIVE),
            "case {case:?}: a model still in life reports {ACTIVE}, got {reported:?}"
        );
        assert!(
            instant(&case, &reported, "startOfLifeTime").is_some(),
            "case {case:?}: an offered model has launched, got {reported:?}"
        );
        for member in WINDOW_MEMBERS {
            assert!(
                reported.get(member).is_none(),
                "case {case:?}: a model that has entered no legacy state publishes no \
                 {member}, got {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_published_id_of_one_model_reports_the_same_point_of_life() {
    let emu = emulator();
    let listed = summaries("the whole catalog", &list(&emu).await);
    for (base, qualified) in QUALIFIED_IDS {
        let case = format!("{base} and {qualified}");
        let base_row = summary_of(&case, &listed, base);
        let qualified_row = summary_of(&case, &listed, qualified);
        assert_eq!(
            lifecycle(&case, &qualified_row),
            lifecycle(&case, &base_row),
            "case {case:?}: the two ids name one published model, so both report its point of \
             life"
        );
    }
}

/// One deprecated row whose published capabilities the last test reads: whether a prompt
/// prefix may be cached for the model, and whether batch inference is published for it in the
/// region it is offered in and from another region. Three rows whose published answers differ
/// — both scopes, the cross-region scope alone, and the in-region scope alone — so the rule is
/// read on values that are not all alike. Deprecation withdraws none of them: a row in legacy
/// state goes on reporting what the catalogue publishes for it.
const KEPT_CAPABILITIES: &[(&str, bool, bool, bool)] = &[
    ("anthropic.claude-opus-4-5-20251101-v1:0", true, false, true),
    ("deepseek.r1-v1:0", false, true, true),
    ("writer.palmyra-x4-v1:0", false, true, false),
];

#[tokio::test]
async fn a_deprecated_row_keeps_the_capability_values_its_features_publish() {
    let emu = emulator();
    let listed = summaries("the whole catalog", &list(&emu).await);
    for (model_id, caching, in_region, cross_region) in KEPT_CAPABILITIES {
        let case = format!("{model_id} (a deprecated row)");
        let summary = summary_of(&case, &listed, model_id);
        assert_eq!(
            summary
                .get("explicitPromptCaching")
                .and_then(|record| record.get("isSupported"))
                .and_then(Value::as_bool),
            Some(*caching),
            "case {case:?}: a prompt prefix may be cached for this model: {caching}, got \
             {summary:?}"
        );
        let batch = summary.get("batchSupported").cloned().unwrap_or(Value::Null);
        assert_eq!(
            (
                batch.get("baseModelSupported").and_then(Value::as_bool),
                batch.get("crossRegionSupported").and_then(Value::as_bool),
            ),
            (Some(*in_region), Some(*cross_region)),
            "case {case:?}: expected a job to run the model where it is offered: {in_region}, \
             and from another region: {cross_region}, got {batch:?}"
        );
    }
}
