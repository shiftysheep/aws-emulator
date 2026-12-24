// SPDX-License-Identifier: CC0-1.0

//! What Amazon Bedrock publishes ABOUT a foundation model, beside what the model can do:
//! the `description` page of a summary and the LEGACY WINDOW of its lifecycle.
//!
//! The rule under test, asserted over a SET of rows rather than over one recorded listing:
//! **every member a `FoundationModelSummary` carries is published catalogue data of THAT
//! model, so a member Amazon Bedrock publishes for a model is reported for it — the
//! description page of its catalogue entry (its prose, the context window it is published
//! with, the day it was released and a canonical invocation of it) and every instant of the
//! legacy window of a deprecated model, the instant it stops being offered to new callers
//! among them — and a member nothing publishes for the model is dropped rather than
//! invented.**
//!
//! Where each member comes from:
//!
//! 1. The `description` page as a whole is published per MODEL, for the models whose
//!    catalogue entry documents them in prose: a model with such an entry reports the page and
//!    a model without one reports no `description` at all.
//! 2. `description.shortDescription`, `.fullDescription` and `.modelAttributes` are that
//!    entry's own prose, so two models of ONE provider and ONE line differ on them.
//! 3. `description.maxContextWindow` is published for a model a context is PROMPTED into, so
//!    an image-editing service reports none.
//! 4. `description.releaseDate` is the model's own launch instant, so it equals the
//!    `modelLifecycle.startOfLifeTime` of the same summary, and `description.invokeExample` is
//!    the `InvokeModel` request that names THAT row's id.
//! 5. `modelLifecycle.legacyTime`, `.publicExtendedAccessTime` and `.endOfLifeTime` are the
//!    legacy window of a DEPRECATED model: a model still in life reports none of them, and
//!    the instants a deprecated model does report fall in that order after its launch.
//!
//! `description` is not in the on-disk `FoundationModelSummary`
//! (`smithy_query(query="shape",shape="FoundationModelSummary")` lists modelArn/modelId/
//! modelName/providerName/inputModalities/outputModalities/responseStreamingSupported/
//! customizationsSupported/inferenceTypesSupported/modelLifecycle), so it is RECORDED
//! behaviour; `FoundationModelLifecycle`'s four instants are modelled, each
//! `@timestampFormat("date-time")`.

use serde_json::Value;

use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::support::{
    date_time_seconds, emulator, expected_invoke_example, label, Emulator, Reply, REGION,
};

use bedrock::state::FOUNDATION_MODELS;

/// The path `ListFoundationModels` is bound to, and the prefix `GetFoundationModel` reads one
/// model under (`smithy_query(query="operation",operation="ListFoundationModels")`).
const PATH: &str = "/foundation-models";

/// One row: a model whose catalogue entry carries a description page, and the context window
/// that page states for it.
///
/// The rows differ along what the rule generalises over — the provider, the kind of model
/// (conversational, embedding, image editing), the size of the published context window and
/// whether a context window is published for the model at all.
struct Published {
    model_id: &'static str,
    /// What the row stands for.
    note: &'static str,
    /// `description.maxContextWindow`, in the rounded form the entry states it in, or `None`
    /// for a model no context is prompted into.
    max_context_window: Option<&'static str>,
    /// A fragment of the entry's own prose that no other entry carries, stated here so the
    /// published text is pinned by this table rather than by the catalogue it is read from.
    prose_fragment: &'static str,
    /// A fragment of the entry's attribute line, pinned for the same reason.
    attribute_fragment: &'static str,
}

/// Source for every row: the model's own entry under "Supported foundation models in Amazon
/// Bedrock" in the Amazon Bedrock User Guide, which is what the catalogue's published
/// description pages carry.
const PUBLISHED: &[Published] = &[
    Published {
        model_id: "amazon.nova-2-lite-v1:0",
        note: "a multimodal conversational model, published with a 300K context",
        max_context_window: Some("300K"),
        prose_fragment: "Nova 2 Lite",
        attribute_fragment: "video understanding",
    },
    Published {
        model_id: "cohere.embed-v4:0",
        note: "an embedding model, which answers no turn of a conversation",
        max_context_window: Some("128K"),
        prose_fragment: "Embed 4",
        attribute_fragment: "Multimodal embeddings",
    },
    Published {
        model_id: "deepseek.v3-v1:0",
        note: "a mixture-of-experts model of a third provider",
        max_context_window: Some("128K"),
        prose_fragment: "DeepSeek-V3",
        attribute_fragment: "Mixture of experts",
    },
    Published {
        model_id: "stability.stable-image-inpaint-v1:0",
        note: "an image-editing service, which no context is prompted into",
        max_context_window: None,
        prose_fragment: "Inpaint",
        attribute_fragment: "inpainting",
    },
    Published {
        model_id: "stability.stable-outpaint-v1:0",
        note: "a second image-editing service of the same line and the same family",
        max_context_window: None,
        prose_fragment: "Outpaint",
        attribute_fragment: "outpainting",
    },
    Published {
        model_id: "anthropic.claude-opus-4-1-20250805-v1:0",
        note: "a DEPRECATED model, whose entry is published for as long as it is offered",
        max_context_window: Some("200K"),
        prose_fragment: "Claude Opus 4.1",
        attribute_fragment: "extended thinking",
    },
];

/// Two models of ONE provider, ONE family and one set of modalities, features and inference
/// types: their entries publish different prose, which is what makes the description a
/// per-MODEL fact rather than a per-family or per-provider one.
const SIBLINGS: (&str, &str) = (
    "stability.stable-conservative-upscale-v1:0",
    "stability.stable-creative-upscale-v1:0",
);

/// The three prose members every published description page carries.
const PROSE_MEMBERS: &[&str] = &["shortDescription", "fullDescription", "modelAttributes"];

async fn list(emu: &Emulator) -> Reply {
    emu.call_in_region(REGION, "GET", PATH, None).await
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

/// The `description` page of `summary`, which a model whose entry publishes one must carry.
fn description(case: &str, summary: &Value) -> Value {
    summary.get("description").cloned().unwrap_or_else(|| {
        panic!("case {case:?}: this model's entry publishes a description page, got {summary:?}")
    })
}

/// The string `member` of `value`, or `None` when the member is absent.
fn text(value: &Value, member: &str) -> Option<String> {
    value
        .get(member)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

#[tokio::test]
async fn a_description_page_is_reported_for_the_models_published_with_one() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);

    // The catalogue must answer the rule BOTH ways, or a listing that reported a page for
    // every row — or for none — would pass under it.
    let pages = FOUNDATION_MODELS
        .iter()
        .filter(|model| bedrock::state::published_description(model.model_id).is_some())
        .count();
    assert!(
        pages > 0 && pages < FOUNDATION_MODELS.len(),
        "case \"the whole catalogue\": the rule needs a row published with a description page \
         and a row published without one, got {pages} of {} rows",
        FOUNDATION_MODELS.len()
    );

    for model in FOUNDATION_MODELS {
        let case = model.model_id;
        let summary = summary_of(case, &listed, case);
        let Some(page) = bedrock::state::published_description(case) else {
            assert_eq!(
                summary.get("description"),
                None,
                "case {case:?}: no description page is published for this model, so the \
                 summary must carry none, got {summary:?}"
            );
            continue;
        };
        let block = description(case, &summary);

        // The page's own prose, and its context window where a context is prompted into the
        // model.
        assert_eq!(
            (
                text(&block, "shortDescription"),
                text(&block, "fullDescription"),
                text(&block, "modelAttributes"),
                text(&block, "maxContextWindow"),
            ),
            (
                Some(page.short_description.to_string()),
                Some(page.full_description.to_string()),
                Some(page.model_attributes.to_string()),
                page.max_context_window.map(ToString::to_string),
            ),
            "case {case:?}: the description must be the model's published page, got {block:?}"
        );

        // The release date is the model's launch instant, so it is the instant the lifecycle
        // of the SAME summary reports.
        let release = text(&block, "releaseDate").unwrap_or_else(|| {
            panic!("case {case:?}: a published page states the day the model was released, got {block:?}")
        });
        let lifecycle = summary
            .get("modelLifecycle")
            .unwrap_or_else(|| panic!("case {case:?}: every offered model reports its lifecycle"));
        let launched = text(lifecycle, "startOfLifeTime").unwrap_or_else(|| {
            panic!("case {case:?}: every offered model reports its launch instant, got {lifecycle:?}")
        });
        assert_eq!(
            date_time_seconds(case, &release),
            date_time_seconds(case, &launched),
            "case {case:?}: the release date is the model's launch instant, expected \
             {launched:?}, got {release:?}"
        );

        // The example invokes THIS model, so it names this row's id and no other.
        assert_eq!(
            text(&block, "invokeExample"),
            Some(expected_invoke_example(case)),
            "case {case:?}: the example must invoke the model's own id, got {block:?}"
        );

        // Nothing publishes a use policy per model, so no page carries one.
        assert_eq!(
            block.get("policy"),
            None,
            "case {case:?}: a member nothing publishes is dropped, got {block:?}"
        );
    }
}

#[tokio::test]
async fn a_published_page_states_the_models_own_context_window_and_prose() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);

    for case in PUBLISHED {
        let name = case.model_id;
        let note = case.note;
        let block = description(name, &summary_of(name, &listed, name));
        assert_eq!(
            text(&block, "maxContextWindow").as_deref(),
            case.max_context_window,
            "case {name:?} ({note}): expected the published context window {:?}, got {block:?}",
            case.max_context_window
        );
        for member in PROSE_MEMBERS {
            let prose = text(&block, member).unwrap_or_else(|| {
                panic!("case {name:?} ({note}): description.{member} must be published, got {block:?}")
            });
            assert!(
                prose.len() > 20 && prose.contains(' '),
                "case {name:?} ({note}): description.{member} must be the entry's prose, got \
                 {prose:?}"
            );
        }

        // The prose is THIS entry's: each fragment is stated by the table above, so a page
        // carrying another model's text — or a page assembled out of the row's other
        // attributes — fails here rather than being accepted as prose.
        for (member, fragment) in [
            ("shortDescription", case.prose_fragment),
            ("fullDescription", case.prose_fragment),
            ("modelAttributes", case.attribute_fragment),
        ] {
            let prose = text(&block, member).unwrap_or_default();
            assert!(
                prose.contains(fragment),
                "case {name:?} ({note}): description.{member} must be the entry published for \
                 this model, so it names {fragment:?}, got {prose:?}"
            );
        }
    }

    // Two models that agree on their provider, their family, their modalities, their features
    // and their offering publish two entries, so their prose differs.
    let (first, second) = SIBLINGS;
    let one = description(first, &summary_of(first, &listed, first));
    let other = description(second, &summary_of(second, &listed, second));
    for member in PROSE_MEMBERS {
        assert_ne!(
            text(&one, member),
            text(&other, member),
            "case {first:?} vs {second:?}: the description is published per MODEL, so \
             description.{member} must differ, got {:?} and {:?}",
            text(&one, member),
            text(&other, member)
        );
    }
}

#[tokio::test]
async fn a_deprecated_model_reports_its_whole_legacy_window_in_order() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);

    // The catalogue must answer the rule BOTH ways here too: a deprecated row, a row still in
    // life, and a deprecated row granted extended access.
    let deprecated = FOUNDATION_MODELS
        .iter()
        .filter(|model| model.legacy_window.is_some())
        .count();
    let extended = FOUNDATION_MODELS
        .iter()
        .filter_map(|model| model.legacy_window)
        .filter(|window| window.public_extended_access_at.is_some())
        .count();
    assert!(
        deprecated > 0 && deprecated < FOUNDATION_MODELS.len() && extended > 0,
        "case \"the whole catalogue\": the rule needs a deprecated row, a row still in life \
         and a row granted extended access, got {deprecated} deprecated of {} rows, \
         {extended} with extended access",
        FOUNDATION_MODELS.len()
    );

    for model in FOUNDATION_MODELS {
        let case = model.model_id;
        let summary = summary_of(case, &listed, case);
        let lifecycle = summary
            .get("modelLifecycle")
            .unwrap_or_else(|| panic!("case {case:?}: every offered model reports its lifecycle"));
        let launched = date_time_seconds(
            case,
            &text(lifecycle, "startOfLifeTime").unwrap_or_else(|| {
                panic!("case {case:?}: every offered model reports its launch instant")
            }),
        );

        let Some(window) = model.legacy_window else {
            // A model still in life has entered no legacy state and is scheduled for no end of
            // life, so it reports neither — nor an instant inside a window it has no end of.
            assert_eq!(
                lifecycle.get("status").and_then(Value::as_str),
                Some("ACTIVE"),
                "case {case:?}: a row with no legacy window is available, got {lifecycle:?}"
            );
            for member in ["legacyTime", "endOfLifeTime", "publicExtendedAccessTime"] {
                assert_eq!(
                    lifecycle.get(member),
                    None,
                    "case {case:?}: a model still in life publishes no {member}, got \
                     {lifecycle:?}"
                );
            }
            continue;
        };

        assert_eq!(
            lifecycle.get("status").and_then(Value::as_str),
            Some("LEGACY"),
            "case {case:?}: a model with a legacy window is deprecated, got {lifecycle:?}"
        );
        let instant =
            |member: &str| text(lifecycle, member).map(|value| date_time_seconds(case, &value));
        let entered = instant("legacyTime").unwrap_or_else(|| {
            panic!("case {case:?}: a deprecated model reports when it entered legacy state, got {lifecycle:?}")
        });
        let end_of_life = instant("endOfLifeTime").unwrap_or_else(|| {
            panic!("case {case:?}: a deprecated model reports its end of life, got {lifecycle:?}")
        });
        assert_eq!(
            entered,
            date_time_seconds(case, window.entered_at),
            "case {case:?}: expected the published legacy instant {:?}, got {lifecycle:?}",
            window.entered_at
        );
        assert!(
            launched < entered && entered < end_of_life,
            "case {case:?}: a model launches, then enters legacy state, then reaches its end \
             of life, got {lifecycle:?}"
        );

        // The extended-access instant is published for the deprecated models AWS grants it
        // for and for no other, and it falls INSIDE the window.
        match window.public_extended_access_at {
            Some(published) => {
                let reported = instant("publicExtendedAccessTime").unwrap_or_else(|| {
                    panic!("case {case:?}: this model is granted extended access, so the window must report it, got {lifecycle:?}")
                });
                assert_eq!(
                    reported,
                    date_time_seconds(case, published),
                    "case {case:?}: expected the published extended-access instant \
                     {published:?}, got {lifecycle:?}"
                );
                assert!(
                    entered <= reported && reported < end_of_life,
                    "case {case:?}: extended access begins inside the legacy window, got \
                     {lifecycle:?}"
                );
            }
            None => assert_eq!(
                lifecycle.get("publicExtendedAccessTime"),
                None,
                "case {case:?}: a model granted no extended access publishes no instant for \
                 it, got {lifecycle:?}"
            ),
        }
    }
}

#[tokio::test]
async fn the_listing_and_the_read_report_one_published_description() {
    let emu = emulator();
    let listed = summaries("the whole catalogue", &list(&emu).await);

    // A listing and a read answer out of the SAME published entry, so what one of them
    // publishes about a model is what the other publishes.
    for case in PUBLISHED {
        let name = case.model_id;
        let listing = summary_of(name, &listed, name);
        let reply = read(&emu, name).await;
        assert_eq!(
            reply.status,
            200,
            "case {name:?} ({}): a published model must read back 200, got {} {:?}",
            case.note,
            reply.status,
            reply.body
        );
        let details = reply.get("modelDetails");
        for member in ["description", "modelLifecycle"] {
            assert_eq!(
                details.get(member),
                listing.get(member),
                "case {name:?} ({}): the read and the listing report one entry, so {member} \
                 must agree, got {:?} and {:?}",
                case.note,
                details.get(member),
                listing.get(member)
            );
        }
    }
}
