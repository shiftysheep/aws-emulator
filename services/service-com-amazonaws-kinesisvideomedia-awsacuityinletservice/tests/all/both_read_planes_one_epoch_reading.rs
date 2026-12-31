// SPDX-License-Identifier: CC0-1.0

//! The ONE epoch-millisecond reading both read planes of a stream make of one ingested
//! fragment's instants.
//!
//! The rule under test: an ingest records ONE fragment on both read planes of a stream
//! (the live media log `GetMedia` streams and the archive `ListFragments` reports), and
//! both planes state that fragment's capture and receive instants as milliseconds since
//! the Unix epoch — one conversion of a `SystemTime` to that unit, so the two planes
//! cannot report different instants for the one fragment they both hold.
//!
//! The rows span what the reading generalises over: how much media the stream holds (one
//! fragment, two, three), where in a second each instant falls (a whole second, a
//! sub-second part a decimal fraction of a second cannot hold exactly, the first second of
//! the log), whether a fragment's two instants differ or coincide, and how far the
//! instants sit from the base instant (the same second, seconds later, a day later).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader as archived_media;
use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;

use crate::control_plane_stream_reads::{error_code, json, status, Harness, REGION};
use crate::get_media::split_payload;

/// The epoch instant every stamp in this suite is laid out from, on a whole second.
const BASE_MILLIS: u64 = 1_761_000_000_000;

/// The framing tags the live plane states a chunk's instants in (`GetMediaOutput$Payload`).
const FRAGMENT_NUMBER_TAG: &str = "AWS_KINESISVIDEO_FRAGMENT_NUMBER";
const PRODUCER_TIMESTAMP_TAG: &str = "AWS_KINESISVIDEO_PRODUCER_TIMESTAMP";
const SERVER_TIMESTAMP_TAG: &str = "AWS_KINESISVIDEO_SERVER_TIMESTAMP";

/// How long each ingested fragment is said to run, in milliseconds.
const FRAGMENT_DURATION_MILLIS: u64 = 1_000;

fn at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// The media bytes the fragment numbered `number` holds: distinct per fragment, so a
/// payload that served the wrong chunk cannot pass.
fn chunk_bytes(number: usize) -> Vec<u8> {
    format!("one-epoch-reading-fragment-{number:05}-media").into_bytes()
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
/// `producer_millis` and received at `server_millis`, and answer the fragment number the
/// ingest minted for it.
fn ingest(
    harness: &Harness,
    case: &str,
    stream: &str,
    number: usize,
    producer_millis: u64,
    server_millis: u64,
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
                producer_timestamp: at(producer_millis),
                server_timestamp: at(server_millis),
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

/// The instants the LIVE plane reports, per fragment number: `(capture, receive)` in epoch
/// milliseconds, read off the framing of every chunk an `EARLIEST` session delivered.
async fn live_plane_millis(
    harness: &Harness,
    case: &str,
    addressing: &serde_json::Value,
    held: usize,
) -> BTreeMap<String, (i64, i64)> {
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
    let media: Vec<Vec<u8>> = (1..=held).map(chunk_bytes).collect();
    let slices: Vec<&[u8]> = media.iter().map(Vec::as_slice).collect();
    split_payload(case, response.body(), &slices)
        .iter()
        .map(|chunk| {
            (
                chunk.tag(FRAGMENT_NUMBER_TAG),
                (
                    chunk.tag(PRODUCER_TIMESTAMP_TAG).parse().unwrap_or_default(),
                    chunk.tag(SERVER_TIMESTAMP_TAG).parse().unwrap_or_default(),
                ),
            )
        })
        .collect()
}

/// The epoch-millisecond reading the archive plane stated in `member` of `fragment`.
///
/// A restJson1 timestamp is carried as epoch SECONDS with a fractional part, and a decimal
/// fraction of a second is not a binary fraction, so the millisecond the plane stated is
/// the nearest one to the number on the wire.
fn archive_member_millis(case: &str, fragment: &serde_json::Value, member: &str) -> i64 {
    let seconds = fragment
        .get(member)
        .and_then(serde_json::Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: no {member} in {fragment:?}"));
    (seconds * 1000.0).round() as i64
}

/// The instants the ARCHIVE plane reports, per fragment number: `(capture, receive)` in
/// epoch milliseconds, read off one `ListFragments` page over a window wide enough to hold
/// every fragment this suite ingests.
async fn archive_plane_millis(
    harness: &Harness,
    case: &str,
    addressing: &serde_json::Value,
) -> BTreeMap<String, (i64, i64)> {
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
            (
                fragment
                    .get("FragmentNumber")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                (
                    archive_member_millis(case, fragment, "ProducerTimestamp"),
                    archive_member_millis(case, fragment, "ServerTimestamp"),
                ),
            )
        })
        .collect()
}

/// One row of the table: a stream's fragments stated as the `(capture, receive)` offsets in
/// milliseconds after [`BASE_MILLIS`], in receive order.
struct Row {
    case: &'static str,
    stamps: &'static [(u64, u64)],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one fragment, stamped inside the first second of the log",
            stamps: &[(123, 456)],
        },
        Row {
            case: "whole-second stamps, receive half a second behind capture",
            stamps: &[(0, 500), (2_000, 2_500), (4_000, 4_500)],
        },
        Row {
            case: "sub-second stamps a decimal fraction of a second cannot hold exactly",
            stamps: &[(1, 7), (1_001, 1_250), (2_750, 2_999)],
        },
        Row {
            case: "a fragment whose capture and receive instants coincide",
            stamps: &[(1_000, 1_000), (3_333, 3_333)],
        },
        Row {
            case: "stamps a day past the base instant",
            stamps: &[(86_400_000, 86_400_001), (86_400_750, 86_401_000)],
        },
    ]
}

/// RULE: one ingested fragment is reported by both of a stream's read planes with the same
/// epoch-millisecond reading of its capture and receive instants — the instants the ingest
/// recorded.
#[tokio::test]
async fn both_read_planes_state_one_epoch_millisecond_reading_of_a_fragment() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let harness = harness_with_the_archive_plane();
        let name = format!("one-epoch-reading-{index}");
        let arn = harness.create_stream(&name).await;
        // The archive serves a stream only while the control-plane registry holds it
        // active, so the read waits for that status the way a client does.
        harness.wait_until_active(&name).await;
        let addressing = serde_json::json!({ "StreamName": name });

        for (held, (capture, receive)) in row.stamps.iter().enumerate() {
            ingest(
                &harness,
                case,
                &name,
                held + 1,
                BASE_MILLIS + capture,
                BASE_MILLIS + receive,
            );
        }

        let live = live_plane_millis(&harness, case, &addressing, row.stamps.len()).await;
        let archived = archive_plane_millis(&harness, case, &addressing).await;

        // Both planes hold exactly the ingested fragments.
        let expected_numbers: Vec<String> = (1..=row.stamps.len() as u64)
            .map(|position| media::state::fragment_number_text(&arn, position))
            .collect();
        for (plane, reported) in [("the live plane", &live), ("the archive plane", &archived)] {
            let numbers: Vec<String> = reported.keys().cloned().collect();
            assert_eq!(
                numbers, expected_numbers,
                "case {case:?}: {plane} must report every ingested fragment \
                 {expected_numbers:?}, got {numbers:?}"
            );
        }

        // And both state the SAME reading of each fragment's two instants: the instants the
        // ingest recorded, in epoch milliseconds.
        for (held, (capture, receive)) in row.stamps.iter().enumerate() {
            let number = media::state::fragment_number_text(&arn, held as u64 + 1);
            let expected = (
                i64::try_from(BASE_MILLIS + capture).expect("an instant inside the epoch range"),
                i64::try_from(BASE_MILLIS + receive).expect("an instant inside the epoch range"),
            );
            let live_reading = live.get(&number).copied().unwrap_or_default();
            let archive_reading = archived.get(&number).copied().unwrap_or_default();
            assert_eq!(
                live_reading, expected,
                "case {case:?}: fragment {number} must be framed with its capture and receive \
                 instants in epoch milliseconds {expected:?}, got {live_reading:?}"
            );
            assert_eq!(
                archive_reading, live_reading,
                "case {case:?}: fragment {number} is one fragment, so the archive plane must \
                 state the live plane's reading {live_reading:?}, got {archive_reading:?}"
            );
        }
    }
}
