// SPDX-License-Identifier: CC0-1.0

//! The media type a lineage event's own document is served under.
//!
//! RULE: a response whose whole body is a modelled blob `@httpPayload` is announced
//! `application/json` — the media type of the document the blob carries — rather than the
//! `application/octet-stream` Smithy's blob default implies, whatever the document itself
//! holds. `GetLineageEvent` is the one operation of this service whose output binds such a
//! payload (`smithy_query(query="operation", operation="GetLineageEvent")`: output member
//! `event` targets `LineageEvent`, a blob, `@httpPayload`), and nothing else about the
//! response changes: the bytes are the posted document exactly, the header-bound members are
//! still reported, and a REFUSAL of the same read keeps the JSON error envelope this service
//! words every failure in, naming its error shape in `x-amzn-errortype`.
//!
//! The rows of the table below differ along what the rule generalises over: the document the
//! payload carries — its members, its size, which run state it reports and what alphabet its
//! text is in — none of which the announced media type depends on.
//!
//! Every assertion is made on the HTTP answer alone, through the harness every suite in this
//! crate drives the service with.

use crate::harness::Emulator;
use crate::lineage_events::{dataset, event_path, post_event, run_event, with_datasets};
use serde_json::json;

/// The media type a document this service serves as a whole response body is announced under.
const DOCUMENT_MEDIA_TYPE: &str = "application/json";

/// The media type Smithy's blob default implies, which is what a payload must NOT be
/// announced under.
const BLOB_DEFAULT_MEDIA_TYPE: &str = "application/octet-stream";

/// The one sentence this service answers for a lineage event it cannot find — fixed text:
/// nothing the caller sent appears in it.
const EVENT_NOT_FOUND: &str =
    "The given Lineage Event doesn't exist. Try creating Lineage Event before accessing it.";

/// An event identifier of the published form (`LineageEventIdentifier`, `^[a-z0-9]{14}$`)
/// that no post of this suite records, so a read of it is a miss rather than a refusal of the
/// identifier itself.
const UNRECORDED_EVENT: &str = "0000000000zzzz";

/// One document the rule is asserted over: the case it stands for and the bytes posted.
fn documents() -> Vec<(&'static str, Vec<u8>)> {
    let run = run_event(
        Some("COMPLETE"),
        "6f1d2e3f-4051-4a6b-8c7d-9e0f1a2b3c4d",
        json!({ "namespace": "etl", "name": "nightly-copy" }),
        "2026-09-10T11:12:13Z",
    );
    vec![
        (
            "a run event naming the datasets it read and wrote",
            serde_json::to_vec(&with_datasets(
                run.clone(),
                vec![dataset("raw", "orders")],
                vec![dataset("curated", "orders")],
            ))
            .expect("a JSON payload serializes"),
        ),
        (
            "a run event naming no datasets at all",
            serde_json::to_vec(&run).expect("a JSON payload serializes"),
        ),
        (
            "a document whose text is not ASCII",
            serde_json::to_vec(&with_datasets(
                run.clone(),
                vec![dataset("raw", "bestellungen-übersicht")],
                vec![dataset("curated", "注文")],
            ))
            .expect("a JSON payload serializes"),
        ),
        (
            "a document carrying many datasets, so the payload is long",
            serde_json::to_vec(&with_datasets(
                run.clone(),
                (0..40)
                    .map(|index| dataset("raw", &format!("part-{index:03}")))
                    .collect(),
                (0..40)
                    .map(|index| dataset("curated", &format!("part-{index:03}")))
                    .collect(),
            ))
            .expect("a JSON payload serializes"),
        ),
        (
            "a document carrying members beyond the ones the service reads",
            serde_json::to_vec(&{
                let mut event = with_datasets(
                    run.clone(),
                    vec![dataset("raw", "orders")],
                    vec![dataset("curated", "orders")],
                );
                if let Some(object) = event.as_object_mut() {
                    object.insert(
                        "run".to_string(),
                        json!({
                            "runId": "7a2e3f40-5162-4b7c-9d8e-0f1a2b3c4d5e",
                            "facets": { "nominalTime": { "nominalStartTime": "2026-09-10T11:00:00Z" } },
                        }),
                    );
                }
                event
            })
            .expect("a JSON payload serializes"),
        ),
        (
            "a run event in another run state",
            serde_json::to_vec(&run_event(
                Some("START"),
                "8b3f4051-6273-4c8d-8e9f-1a2b3c4d5e6f",
                json!({ "namespace": "etl", "name": "nightly-copy" }),
                "2026-09-10T11:00:13Z",
            ))
            .expect("a JSON payload serializes"),
        ),
    ]
}

#[tokio::test]
async fn a_payload_response_is_announced_as_the_document_it_carries() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage event payload media type").await;

    for (case, bytes) in documents() {
        let posted = post_event(&dz, &domain, &bytes, None).await;
        assert_eq!(
            posted.status, 200,
            "case {case:?}: posting the document must be served, got {} {:?}",
            posted.status, posted.body
        );
        let id = posted.s("id");

        let read = dz.call("GET", &event_path(&domain, &id), None).await;
        assert_eq!(
            (read.status, read.error_code.as_str()),
            (200, ""),
            "case {case:?}: the recorded event must be readable, got {} {:?}",
            read.status,
            read.body
        );
        assert_eq!(
            read.h("content-type"),
            DOCUMENT_MEDIA_TYPE,
            "case {case:?}: expected the payload announced as the document it carries, got \
             {:?}",
            read.headers
        );
        assert_ne!(
            read.h("content-type"),
            BLOB_DEFAULT_MEDIA_TYPE,
            "case {case:?}: the payload must not be announced as an opaque download"
        );
        // Only the announced media type is this service's own: the bytes and the
        // header-bound members of the answer are untouched.
        assert_eq!(
            read.raw, bytes,
            "case {case:?}: the event must be served back exactly as posted, got {:?}",
            String::from_utf8_lossy(&read.raw)
        );
        assert_eq!(
            (read.h("id"), read.h("domain-id")),
            (id.clone(), domain.clone()),
            "case {case:?}: the read must report the event and the domain it is in, got {:?}",
            read.headers
        );
    }
}

#[tokio::test]
async fn a_refused_read_keeps_the_services_own_error_envelope() {
    let dz = Emulator::new();
    let domain = dz
        .available_domain("lineage event payload media type refusal")
        .await;

    // The same read, refused: the answer is the JSON document this service words every
    // failure in, named in `x-amzn-errortype` — the layer that announces a PAYLOAD leaves it
    // exactly as its renderer wrote it.
    let missed = dz
        .call("GET", &event_path(&domain, UNRECORDED_EVENT), None)
        .await;
    assert_eq!(
        (missed.status, missed.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "an event no post recorded must be a miss, got {} {:?}",
        missed.status,
        missed.body
    );
    assert_eq!(
        missed.s("message"),
        EVENT_NOT_FOUND,
        "the refusal must carry the service's own sentence, got {:?}",
        missed.body
    );
    assert_eq!(
        missed.h("content-type"),
        DOCUMENT_MEDIA_TYPE,
        "the refusal must carry this service's JSON error envelope, got {:?}",
        missed.headers
    );
    assert!(
        missed.body.get("__type").is_none(),
        "a restJson1 failure names its shape in the header, so its body carries no \
         discriminator, got {:?}",
        missed.body
    );
    assert_eq!(
        missed.body.as_object().map(|body| body
            .keys()
            .cloned()
            .collect::<Vec<String>>()),
        Some(vec!["message".to_string()]),
        "the refusal body must carry the error shape's own members alone, got {:?}",
        missed.body
    );
}
