// SPDX-License-Identifier: CC0-1.0

//! DISCOVERING a model to run a batch inference job on, out of the published catalog.
//!
//! # The rule under test
//!
//! **Which models the catalog offers, which OFFERING each published id is served under and how
//! far through its life each model is, are published per model: a generation Amazon Bedrock
//! serves under its own base id and has announced no deprecation for is published as a row
//! that names `ON_DEMAND` among `inferenceTypesSupported`, `TEXT` among `outputModalities`
//! where the model answers a written turn, and `ACTIVE` as `modelLifecycle.status` with none
//! of the legacy-period instants — so a client that discovers its model by narrowing the
//! catalog on an offering and a modality finds every row published under both, and the
//! `modelArn` it reads there names a model the job surface accepts.**
//!
//! The last test carries that `modelArn` through the lifecycle a batch client drives over it,
//! which pins a second rule of the stop: **a stop of a job a stop has ALREADY been accepted
//! for asks for the state the job is in or on its way to, so it is answered as the first stop
//! was and leaves the job exactly where that stop put it.**
//!
//! `ListFoundationModels` binds `byOutputModality` and `byInferenceType` to the query string
//! and answers `modelSummaries`
//! (`smithy_query(query="operation",operation="ListFoundationModels")`); the model fixes the
//! SHAPE of a summary only, so WHICH rows the catalog carries and what each publishes are
//! recorded behaviour, stated below as the rule rather than read back off the handler's own
//! projection.
//!
//! # What the tables generalise over
//!
//! The discoverable rows span the provider (Meta, Amazon, DeepSeek, MiniMax), the generation
//! (two sizes of one line, and single-model lines), the shape of the base id (a bare id, one
//! carrying a version qualifier, one carrying a dotted revision) and whether a second,
//! qualified id of the same model is published beside it. The contrast rows span each clause
//! of the conjunction a discovering client writes: a text model offered only through a
//! cross-region inference profile (no `ON_DEMAND`), a deprecated text model offered on demand
//! (`LEGACY`), an embedding model offered on demand (no `TEXT`), the qualified id of a
//! discoverable model (reserved capacity rather than on demand) and an id the service offers
//! no longer (no row at all).

use serde_json::Value;

use crate::model_invocation_job_execution::{
    emulator, given_bucket, given_input_object, llama_input, poll_until_status, read_job, record,
    submit, Emulator, BUCKET, REGION,
};
use crate::support::{label, Reply};

/// `ModelModality` — what a model a batch client prompts answers with
/// (`crate::ops::types::MODEL_MODALITY_VALUES`).
const TEXT: &str = "TEXT";
/// `InferenceType` — the offering of a base model id a client invokes by naming the id itself
/// (`crate::ops::types::INFERENCE_TYPE_VALUES`).
const ON_DEMAND: &str = "ON_DEMAND";
/// `FoundationModelLifecycleStatus` — the model is available
/// (`crate::ops::types::FOUNDATION_MODEL_LIFECYCLE_STATUS_VALUES`).
const ACTIVE: &str = "ACTIVE";
/// `FoundationModelLifecycleStatus` — the model is deprecated and still offered.
const LEGACY: &str = "LEGACY";

/// `ModelInvocationJobStatus` — the terminal status of a batch inference job a user stopped
/// (`smithy_query(query="shape",shape="ModelInvocationJobStatus")`).
const STOPPED: &str = "Stopped";

/// The instants only a deprecated row publishes.
const WINDOW_MEMBERS: &[&str] = &["legacyTime", "endOfLifeTime", "publicExtendedAccessTime"];

/// The narrowing a client picking a model for a batch inference job makes: the two clauses of
/// its conjunction, in the query string the operation binds them to.
const DISCOVERY_QUERY: &str = "byOutputModality=TEXT&byInferenceType=ON_DEMAND";

/// The models a client discovers through that narrowing: on-demand text models still in life.
///
/// The rows are not all of one line — two sizes of the Meta generation the report cited, a
/// model Amazon publishes itself, and two third-party lines the report did not cite — so the
/// rule is read on entries beyond the one it was written for.
const DISCOVERABLE: &[(&str, &str)] = &[
    (
        "meta.llama3-1-8b-instruct-v1:0",
        "a text model served under its own base id, with reserved capacity over it bought \
         under a second, qualified id",
    ),
    (
        "meta.llama3-1-70b-instruct-v1:0",
        "the larger size of the same generation, published the same way",
    ),
    (
        "amazon.nova-micro-v1:0",
        "a model the service's own provider publishes",
    ),
    (
        "deepseek.v3-v1:0",
        "a third-party model published under a bare version-qualified id",
    ),
    (
        "minimax.minimax-m2",
        "a third-party model published under a dotted revision of its line",
    ),
];

/// The rows that fail ONE clause of the discovery conjunction, and the clause each fails.
const CONTRASTS: &[(&str, &str)] = &[
    (
        "meta.llama4-scout-17b-instruct-v1:0",
        "a text model reached by naming a cross-region inference profile, so its row publishes \
         no on-demand offering",
    ),
    (
        "meta.llama3-1-8b-instruct-v1:0:128k",
        "the qualified id of a discoverable model, published under reserved capacity",
    ),
    (
        "amazon.titan-embed-text-v1",
        "an on-demand model that answers with an embedding rather than a written turn",
    ),
];

/// A deprecated model offered on demand for text: the narrowed listing carries it, because the
/// narrowing is on the offering and the modality, while a client selecting a model still in
/// life passes over it.
const DEPRECATED_ON_DEMAND_TEXT: &str = "meta.llama3-8b-instruct-v1:0";

/// An id this service recognises and offers no longer: no row is published for it, so it is in
/// no listing at all.
const OFFERED_NO_LONGER: &str = "amazon.titan-text-express-v1";

/// `GET /foundation-models`, optionally narrowed by `query`.
async fn list(emu: &Emulator, query: &str) -> Reply {
    let path = if query.is_empty() {
        "/foundation-models".to_string()
    } else {
        format!("/foundation-models?{query}")
    };
    emu.bedrock("GET", &path, None).await
}

/// `GET /foundation-models/{modelIdentifier}`.
async fn read(emu: &Emulator, model_id: &str) -> Reply {
    emu.bedrock(
        "GET",
        &format!("/foundation-models/{}", label(model_id)),
        None,
    )
    .await
}

/// `POST /model-invocation-job/{jobIdentifier}/stop`.
async fn stop_job(emu: &Emulator, job_arn: &str) -> Reply {
    emu.bedrock(
        "POST",
        &format!("/model-invocation-job/{}/stop", label(job_arn)),
        None,
    )
    .await
}

/// The summaries a listing reported.
fn summaries(case: &str, reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: a listing must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("modelSummaries")
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: modelSummaries must be a present array, got {:?}", reply.body)
        })
}

/// The one summary of `model_id`, or `None` when the listing carries no row for it.
fn summary_of(listed: &[Value], model_id: &str) -> Option<Value> {
    listed
        .iter()
        .find(|row| row.get("modelId").and_then(Value::as_str) == Some(model_id))
        .cloned()
}

/// The string list a summary reports under `member`.
fn strings(case: &str, summary: &Value, member: &str) -> Vec<String> {
    summary
        .get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: every summary reports {member}, got {summary:?}"))
        .iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect()
}

/// The `modelLifecycle` block of a summary.
fn lifecycle(case: &str, summary: &Value) -> Value {
    summary
        .get("modelLifecycle")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: every row reports its lifecycle, got {summary:?}"))
}

#[tokio::test]
async fn an_on_demand_text_model_still_in_life_is_discoverable_and_reads_back_the_same_row() {
    let emu = emulator();
    let narrowed = summaries("the narrowed listing", &list(&emu, DISCOVERY_QUERY).await);

    for (model_id, note) in DISCOVERABLE {
        let case = format!("{model_id} ({note})");
        let summary = summary_of(&narrowed, model_id).unwrap_or_else(|| {
            panic!(
                "case {case:?}: a model offered on demand for text must be in the narrowed \
                 listing, got {} rows without it",
                narrowed.len()
            )
        });

        assert!(
            strings(&case, &summary, "inferenceTypesSupported")
                .iter()
                .any(|value| value == ON_DEMAND),
            "case {case:?}: the row of an id served under itself names {ON_DEMAND:?}, got {:?}",
            strings(&case, &summary, "inferenceTypesSupported")
        );
        assert!(
            strings(&case, &summary, "outputModalities")
                .iter()
                .any(|value| value == TEXT),
            "case {case:?}: the row of a model that answers a written turn names {TEXT:?}, got \
             {:?}",
            strings(&case, &summary, "outputModalities")
        );

        let reported = lifecycle(&case, &summary);
        assert_eq!(
            reported.get("status").and_then(Value::as_str),
            Some(ACTIVE),
            "case {case:?}: a model no deprecation is announced for reports {ACTIVE}, got \
             {reported:?}"
        );
        assert!(
            reported.get("startOfLifeTime").is_some(),
            "case {case:?}: an offered model has launched, got {reported:?}"
        );
        for member in WINDOW_MEMBERS {
            assert!(
                reported.get(member).is_none(),
                "case {case:?}: a model that has entered no legacy state publishes no {member}, \
                 got {reported:?}"
            );
        }

        assert_eq!(
            summary.get("modelArn").and_then(Value::as_str),
            Some(format!("arn:aws:bedrock:{REGION}::foundation-model/{model_id}").as_str()),
            "case {case:?}: the row names the model's own foundation-model ARN, got {:?}",
            summary.get("modelArn")
        );

        // A read of the one model answers the row the listing carried for it.
        let detail = read(&emu, model_id).await;
        assert_eq!(
            detail.status, 200,
            "case {case:?}: a read of an offered model must answer 200, got {} {:?}",
            detail.status, detail.body
        );
        assert_eq!(
            detail.get("modelDetails"),
            summary,
            "case {case:?}: the read must report the row the listing did, got {:?}",
            detail.get("modelDetails")
        );
    }
}

#[tokio::test]
async fn the_narrowed_listing_is_exactly_the_rows_published_under_both_values() {
    let emu = emulator();
    let whole = summaries("the whole catalog", &list(&emu, "").await);
    let narrowed = summaries("the narrowed listing", &list(&emu, DISCOVERY_QUERY).await);

    let expected: Vec<String> = whole
        .iter()
        .filter(|row| {
            let case = "the whole catalog";
            strings(case, row, "inferenceTypesSupported")
                .iter()
                .any(|value| value == ON_DEMAND)
                && strings(case, row, "outputModalities")
                    .iter()
                    .any(|value| value == TEXT)
        })
        .filter_map(|row| row.get("modelId").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    let listed: Vec<String> = narrowed
        .iter()
        .filter_map(|row| row.get("modelId").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert!(
        expected.len() >= DISCOVERABLE.len(),
        "case \"the narrowed listing\": the catalog must publish at least the {} rows this \
         suite discovers under both values for the equality below to bite, got {} of {} rows",
        DISCOVERABLE.len(),
        expected.len(),
        whole.len()
    );
    assert_eq!(
        listed, expected,
        "case \"the narrowed listing\": the two clauses narrow the catalog to the rows \
         published under BOTH values, no more and no fewer"
    );

    for (model_id, note) in CONTRASTS {
        let case = format!("{model_id} ({note})");
        assert!(
            summary_of(&narrowed, model_id).is_none(),
            "case {case:?}: the row fails a clause of the narrowing, so the narrowed listing \
             must not carry it"
        );
        assert!(
            summary_of(&whole, model_id).is_some(),
            "case {case:?}: the catalog still offers the model, so the unnarrowed listing must \
             carry it"
        );
    }

    // A deprecated on-demand text model IS published under both values — the narrowing is on
    // the offering and the modality — and it is the status that tells a client it is not one
    // to start a new job on.
    let case = format!("{DEPRECATED_ON_DEMAND_TEXT} (a deprecated on-demand text model)");
    let deprecated = summary_of(&narrowed, DEPRECATED_ON_DEMAND_TEXT).unwrap_or_else(|| {
        panic!("case {case:?}: a deprecated model is still offered, so the narrowed listing \
                carries it")
    });
    assert_eq!(
        lifecycle(&case, &deprecated).get("status").and_then(Value::as_str),
        Some(LEGACY),
        "case {case:?}: a model whose deprecation is published reports {LEGACY}, got {:?}",
        lifecycle(&case, &deprecated)
    );

    let case = format!("{OFFERED_NO_LONGER} (an id the service offers no longer)");
    assert!(
        summary_of(&whole, OFFERED_NO_LONGER).is_none(),
        "case {case:?}: no row is published for a model offered no longer, so no listing \
         reports it"
    );
}

#[tokio::test]
async fn a_batch_job_over_a_discovered_model_is_accepted_and_its_stop_is_idempotent() {
    let emu = emulator();
    given_bucket(&emu).await;
    let narrowed = summaries("the narrowed listing", &list(&emu, DISCOVERY_QUERY).await);

    // The Meta generation the catalog publishes batch inference over, selected the way a
    // client does: out of the narrowed listing, by its reported status, and submitted by the
    // `modelArn` the row carried rather than by an id written out here.
    for (index, model_id) in [
        "meta.llama3-1-8b-instruct-v1:0",
        "meta.llama3-1-70b-instruct-v1:0",
    ]
    .into_iter()
    .enumerate()
    {
        let case = format!("{model_id} (a model discovered from the catalog)");
        let summary = summary_of(&narrowed, model_id)
            .unwrap_or_else(|| panic!("case {case:?}: the narrowed listing must carry the model"));
        assert_eq!(
            lifecycle(&case, &summary).get("status").and_then(Value::as_str),
            Some(ACTIVE),
            "case {case:?}: a client starting a job selects a model still in life, got {:?}",
            lifecycle(&case, &summary)
        );
        let model_arn = summary
            .get("modelArn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: every row reports its modelArn"))
            .to_string();

        let key = format!("input/discovered-{index}.jsonl");
        given_input_object(
            &emu,
            &key,
            &[record(Some("RECORD00001"), llama_input("a prompt"))],
        )
        .await;
        let job_arn = submit(
            &emu,
            &format!("batch-over-discovered-{index}"),
            &model_arn,
            "InvokeModel",
            &format!("s3://{BUCKET}/{key}"),
            &format!("s3://{BUCKET}/output"),
        )
        .await;

        // Read the submitted job back: the job surface accepted the very ARN the catalog
        // published for the discovered model.
        let read_back = read_job(&emu, &job_arn).await;
        assert_eq!(
            read_back.status, 200,
            "case {case:?}: the submitted job must be readable, got {} {:?}",
            read_back.status, read_back.body
        );
        assert_eq!(
            read_back.text("modelId"),
            model_arn,
            "case {case:?}: the job reports the model it was submitted over, got {:?}",
            read_back.get("modelId")
        );
        assert!(
            !read_back.text("status").is_empty(),
            "case {case:?}: the job reports a status, got {:?}",
            read_back.body
        );

        // And the lifecycle a discovering client drives: stop the job, let the clock carry the
        // stop to its end, then stop it twice more — a stop of a job a stop has already been
        // accepted for asks for the state the job is in, so each repetition is answered as the
        // first was and leaves the job where the accepted stop put it.
        let accepted = stop_job(&emu, &job_arn).await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: the stop of an unfinished job must be accepted, got {} {:?}",
            accepted.status, accepted.body
        );
        let stopped = poll_until_status(&emu, &case, &job_arn, STOPPED).await;
        for repetition in ["the second stop", "the third stop"] {
            let further = stop_job(&emu, &job_arn).await;
            assert_eq!(
                (further.status, further.error.as_deref()),
                (200, None),
                "case {case:?}: {repetition} of a job already {STOPPED} is answered as the \
                 first stop was, got {} {:?}",
                further.status,
                further.body
            );
            let after = read_job(&emu, &job_arn).await;
            assert_eq!(
                after.body, stopped.body,
                "case {case:?}: {repetition} must leave the stopped job exactly as it was"
            );
        }
    }
}
