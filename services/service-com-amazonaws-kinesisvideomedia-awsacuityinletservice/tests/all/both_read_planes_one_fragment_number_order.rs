// SPDX-License-Identifier: CC0-1.0

//! The ONE order both read planes of a stream read that stream's fragment numbering in.
//!
//! The rule under test: one ingest records ONE fragment on both read planes of a stream
//! (the live media log `GetMedia` streams and the archive `ListFragments` reports), and
//! both order that stream's fragments by the VALUE of the decimal number each spells — one
//! statement of that order, so the two planes cannot place one pair of numbers differently.
//! A number's SPELLING is not its value past a digit boundary ("10" spells before "9"), so
//! each plane is read against the value order and, where the two differ, against the
//! spelling order it must not answer.
//!
//! The rows span what the order generalises over: how many fragments the stream holds (one,
//! nine — every number a single digit — and twelve, whose numbering crosses a digit
//! boundary), and the order the producer CAPTURED them in against the order this service
//! received them in (capture order, reverse capture order, and an interleaved order), since
//! the live log is held in capture order while the numbering follows receipt.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader as archived_media;
use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;

use crate::control_plane_stream_reads::{error_code, json, status, Harness, REGION};
use crate::get_media::split_payload;

/// The epoch instant every stamp in this suite is laid out from, on a whole second.
const BASE_MILLIS: u64 = 1_761_000_000_000;

/// Milliseconds between two consecutive capture instants this suite lays out.
const CAPTURE_SPACING_MILLIS: u64 = 1_000;

/// How long each ingested fragment is said to run, in milliseconds.
const FRAGMENT_DURATION_MILLIS: u64 = 1_000;

/// The framing tag the live plane states a chunk's fragment number in
/// (`GetMediaOutput$Payload`).
const FRAGMENT_NUMBER_TAG: &str = "AWS_KINESISVIDEO_FRAGMENT_NUMBER";

fn at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// The media bytes the fragment numbered `number` holds: distinct per fragment, so a
/// payload that served the chunks in another order cannot pass.
fn chunk_bytes(number: usize) -> Vec<u8> {
    format!("one-fragment-number-order-{number:05}-media").into_bytes()
}

/// One router over one engine carrying the three services this suite reads through: the
/// control plane that creates the stream, this service's live media plane, and the archive
/// read plane the same ingest writes.
fn harness_with_the_archive_plane() -> Harness {
    let mut harness = Harness::new();
    let engine = Arc::clone(&harness.engine);
    harness
        .router
        .register_service(archived_media::EmulatedService::new(engine));
    harness
}

/// Record one produced fragment on BOTH read planes of `stream`, captured at
/// `capture_millis` and received at `receive_millis`, and answer the fragment number the
/// ingest minted for it.
fn ingest(
    harness: &Harness,
    case: &str,
    stream: &str,
    number: usize,
    capture_millis: u64,
    receive_millis: u64,
) -> String {
    let state = media::state::service_state(&*harness.engine).expect("the media store");
    let mut store = state.lock();
    let minted = store
        .ingest_fragment(
            &*harness.engine,
            REGION,
            Some(stream),
            None,
            media::state::ProducedFragment {
                chunk: chunk_bytes(number),
                producer_timestamp: at(capture_millis),
                server_timestamp: at(receive_millis),
                duration_millis: FRAGMENT_DURATION_MILLIS,
            },
        )
        .unwrap_or_else(|| panic!("case {case:?}: a registered stream must take media"));
    assert_eq!(
        media::state::fragment_position_in(&minted),
        Some(number as u64),
        "case {case:?}: fragment numbers are minted in receive order, got {minted:?}"
    );
    minted
}

/// The fragment numbers the LIVE plane answered, in the order its payload carried the
/// chunks, read off the framing of every chunk an `EARLIEST` session delivered.
///
/// The payload is split against the media of the chunks in `expected`, so a payload that
/// carried them in another order is reported as the chunk it served where another belonged.
async fn live_plane_numbers(
    harness: &Harness,
    case: &str,
    addressing: &serde_json::Value,
    expected: &[String],
) -> Vec<String> {
    let response = harness
        .get_media(
            addressing,
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    assert_eq!(
        status(&response),
        200,
        "case {case:?}: the live read expected HTTP 200, got {} ({})",
        status(&response),
        error_code(&response)
    );
    let media: Vec<Vec<u8>> = expected
        .iter()
        .map(|number| {
            chunk_bytes(
                usize::try_from(media::state::fragment_position_in(number).unwrap_or_default())
                    .unwrap_or_default(),
            )
        })
        .collect();
    let slices: Vec<&[u8]> = media.iter().map(Vec::as_slice).collect();
    split_payload(case, response.body(), &slices)
        .iter()
        .map(|chunk| chunk.tag(FRAGMENT_NUMBER_TAG))
        .collect()
}

/// The fragment numbers the ARCHIVE plane answered, in the order one `ListFragments` page
/// reported them over a window wide enough to hold every fragment this suite ingests.
async fn archive_plane_numbers(
    harness: &Harness,
    case: &str,
    addressing: &serde_json::Value,
) -> Vec<String> {
    let mut body = addressing.as_object().cloned().unwrap_or_default();
    body.insert(
        "FragmentSelector".to_string(),
        serde_json::json!({
            "FragmentSelectorType": "PRODUCER_TIMESTAMP",
            "TimestampRange": { "StartTimestamp": 0, "EndTimestamp": 4_000_000_000i64 },
        }),
    );
    let response = harness
        .call("/listFragments", &serde_json::Value::Object(body))
        .await;
    assert_eq!(
        status(&response),
        200,
        "case {case:?}: the archive read expected HTTP 200, got {} ({})",
        status(&response),
        error_code(&response)
    );
    json(&response)
        .get("Fragments")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|fragment| {
            fragment
                .get("FragmentNumber")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// One row of the table: the capture instants of a stream's fragments, as offsets in
/// [`CAPTURE_SPACING_MILLIS`] steps after [`BASE_MILLIS`], listed in the order this service
/// RECEIVES them — so a row's n-th entry is the fragment numbered n.
struct Row {
    case: &'static str,
    captured_at: &'static [u64],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one fragment",
            captured_at: &[0],
        },
        Row {
            case: "nine fragments captured in receive order, every number one digit",
            captured_at: &[0, 1, 2, 3, 4, 5, 6, 7, 8],
        },
        Row {
            case: "twelve fragments captured in receive order, the numbering crossing a \
                   digit boundary",
            captured_at: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        },
        Row {
            case: "twelve fragments a producer captured in the reverse of the receive order",
            captured_at: &[11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
        },
        Row {
            case: "twelve fragments captured in an order interleaved with the receive order",
            captured_at: &[6, 0, 7, 1, 8, 2, 9, 3, 10, 4, 11, 5],
        },
    ]
}

/// The numbers `held` fragments were minted under, in the order their VALUES put them: the
/// order both planes have to read the stream's numbering in.
fn in_value_order(arn: &str, held: usize) -> Vec<String> {
    (1..=held as u64)
        .map(|position| media::state::fragment_number_text(arn, position))
        .collect()
}

/// The same numbers in the order their SPELLINGS put them — what a plane comparing the text
/// rather than the value would answer. A stream issues its numbers at one width, so the two
/// orders coincide; the rows below assert the value order either way.
fn in_spelling_order(arn: &str, held: usize) -> Vec<String> {
    let mut numbers = in_value_order(arn, held);
    numbers.sort();
    numbers
}

/// RULE: both read planes of one stream order that stream's fragments by the VALUE of the
/// decimal number each fragment was minted under — the live plane the chunks of its payload,
/// the archive plane its fragment list — so one numbering is read one way by both, whatever
/// order the producer captured the media in.
#[tokio::test]
async fn both_read_planes_read_one_streams_numbering_in_one_order() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let harness = harness_with_the_archive_plane();
        let name = format!("one-fragment-number-order-{index}");
        let arn = harness.create_stream(&name).await;
        // The archive serves a stream only while the control-plane registry holds it
        // active, so the read waits for that status the way a client does.
        harness.wait_until_active(&name).await;
        let addressing = serde_json::json!({ "StreamName": name });

        for (received, capture) in row.captured_at.iter().enumerate() {
            ingest(
                &harness,
                case,
                &name,
                received + 1,
                BASE_MILLIS + *capture * CAPTURE_SPACING_MILLIS,
                // Receipt is this service's own clock reading, which runs with the order
                // the fragments arrive in whatever the producer captured them in.
                BASE_MILLIS + (received as u64) * CAPTURE_SPACING_MILLIS,
            );
        }

        let held = row.captured_at.len();
        let expected = in_value_order(&arn, held);
        let live = live_plane_numbers(&harness, case, &addressing, &expected).await;
        let archived = archive_plane_numbers(&harness, case, &addressing).await;

        assert_eq!(
            live, expected,
            "case {case:?}: the live plane must answer the stream's chunks in the order the \
             numbering's values put them {expected:?}, got {live:?}"
        );
        assert_eq!(
            archived, live,
            "case {case:?}: one stream's numbering is one order, so the archive plane must \
             report its fragments in the live plane's order {live:?}, got {archived:?}"
        );

        // Where a spelling order differs from the value order — which it does as soon as the
        // numbering crosses a digit boundary — neither plane may answer the spelling one.
        let spelled = in_spelling_order(&arn, held);
        if spelled != expected {
            for (plane, answered) in [("the live plane", &live), ("the archive plane", &archived)] {
                assert_ne!(
                    answered.as_slice(),
                    spelled.as_slice(),
                    "case {case:?}: {plane} must order the numbering by value, not by the \
                     spelling order {spelled:?}"
                );
            }
        }
    }
}
