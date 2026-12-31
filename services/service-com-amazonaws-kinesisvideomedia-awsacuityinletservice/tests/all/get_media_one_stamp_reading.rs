// SPDX-License-Identifier: CC0-1.0

//! The ONE reading a media session makes of a fragment's two timestamps.
//!
//! The rule under test: a session reads a fragment's capture and receive instants in epoch
//! MILLISECONDS, one reading each, so the stamps a chunk's `AWS_KINESISVIDEO_*` framing
//! states are exactly the stamps a timestamp start selector resolves its cursor from — a
//! read at the instant a chunk reported starts the session with that chunk, and
//! `AWS_KINESISVIDEO_MILLIS_BEHIND_NOW` is the distance between two of those same readings.
//!
//! The rows span what the reading generalises over: how much media the log holds (one
//! chunk, two, three), where in a second each stamp falls (whole seconds, sub-second parts
//! a decimal fraction of a second cannot hold exactly, a stamp inside the first second of
//! the log), and whether a fragment's two instants differ or coincide — crossed with both
//! timestamp selectors and with every chunk of the log as the instant read back at.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;

use crate::control_plane_stream_reads::{error_code, status, Harness, REGION};
use crate::get_media::{issued_fragment_number, split_payload};

/// The epoch instant every stamp in this suite is laid out from, on a whole second.
const BASE_MILLIS: u64 = 1_761_000_000_000;

/// The framing tags this suite reads (`GetMediaOutput$Payload`).
const FRAGMENT_NUMBER_TAG: &str = "AWS_KINESISVIDEO_FRAGMENT_NUMBER";
const PRODUCER_TIMESTAMP_TAG: &str = "AWS_KINESISVIDEO_PRODUCER_TIMESTAMP";
const SERVER_TIMESTAMP_TAG: &str = "AWS_KINESISVIDEO_SERVER_TIMESTAMP";
const MILLIS_BEHIND_NOW_TAG: &str = "AWS_KINESISVIDEO_MILLIS_BEHIND_NOW";

fn at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// An epoch-millisecond instant as the epoch-seconds number restJson1 binds a timestamp
/// from — the wire form a client names an instant in, whose decimal fraction of a second is
/// not a binary fraction, so a handler reading it has to round it back to the millisecond
/// the client meant.
fn as_epoch_seconds(millis: u64) -> serde_json::Value {
    serde_json::json!(millis as f64 / 1000.0)
}

/// The media bytes the fragment numbered `number` holds: distinct per fragment, so a
/// payload that served the wrong chunk cannot pass.
fn chunk_bytes(number: usize) -> Vec<u8> {
    format!("stamp-reading-fragment-{number:05}-media").into_bytes()
}

/// Produce one fragment through this service's own state writer, captured at
/// `producer_millis` and received at `server_millis`, and answer the fragment number it
/// minted.
fn produce(
    harness: &Harness,
    case: &str,
    stream: &str,
    arn: &str,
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
                duration_millis: 1_000,
            },
        )
        .unwrap_or_else(|| panic!("case {case:?}: a registered stream must take media"));
    assert_eq!(
        minted,
        issued_fragment_number(arn, number as u64),
        "case {case:?}: fragment numbers are minted in receive order, got {minted:?}"
    );
    minted
}

/// One chunk's framing, as this suite reads it.
#[derive(Debug, Clone)]
struct Framing {
    number: String,
    producer_millis: u64,
    server_millis: u64,
    millis_behind_now: i64,
}

/// The framing of every chunk a payload delivered, given the fragment numbers the session
/// was expected to answer (whose media bytes identify the chunks).
fn delivered(case: &str, payload: &[u8], expected_numbers: &[usize]) -> Vec<Framing> {
    let media: Vec<Vec<u8>> = expected_numbers.iter().copied().map(chunk_bytes).collect();
    let slices: Vec<&[u8]> = media.iter().map(Vec::as_slice).collect();
    split_payload(case, payload, &slices)
        .iter()
        .map(|chunk| Framing {
            number: chunk.tag(FRAGMENT_NUMBER_TAG),
            producer_millis: chunk.tag(PRODUCER_TIMESTAMP_TAG).parse().unwrap_or_default(),
            server_millis: chunk.tag(SERVER_TIMESTAMP_TAG).parse().unwrap_or_default(),
            millis_behind_now: chunk.tag(MILLIS_BEHIND_NOW_TAG).parse().unwrap_or_default(),
        })
        .collect()
}

/// The fragment numbers a payload's framing reported, in the order it delivered them.
fn numbers_of(framings: &[Framing]) -> Vec<String> {
    framings
        .iter()
        .map(|framing| framing.number.clone())
        .collect()
}

/// One row of the table: a log stated as the `(capture, receive)` offsets in milliseconds
/// after [`BASE_MILLIS`] of each fragment, in receive order. Both offsets rise down the
/// list, so index order, capture order and receive order agree and a read at one
/// fragment's instant covers that fragment and the run of the log after it.
struct Row {
    case: &'static str,
    stamps: &'static [(u64, u64)],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one chunk, stamped inside the first second of the log",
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
    ]
}

/// RULE: a chunk's framing states the same millisecond reading of the fragment's capture
/// and receive instants that a `PRODUCER_TIMESTAMP` / `SERVER_TIMESTAMP` selector resolves
/// its cursor from, so a read at the instant a chunk reported starts the session with that
/// chunk, and every chunk's reported distance behind the latest chunk is the difference of
/// two of those readings.
#[tokio::test]
async fn one_reading_of_a_fragments_stamps_frames_the_chunk_and_resolves_the_cursor() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let harness = Harness::new();
        let name = format!("one-stamp-reading-{index}");
        let arn = harness.create_stream(&name).await;
        let addressing = serde_json::json!({ "StreamName": name });

        for (held, (capture, receive)) in row.stamps.iter().enumerate() {
            produce(
                &harness,
                case,
                &name,
                &arn,
                held + 1,
                BASE_MILLIS + capture,
                BASE_MILLIS + receive,
            );
        }
        let every_number: Vec<usize> = (1..=row.stamps.len()).collect();

        // What the session REPORTS: one framing per chunk, read back off the payload.
        let response = harness
            .get_media(
                &addressing,
                serde_json::json!({ "StartSelectorType": "EARLIEST" }),
            )
            .await;
        assert_eq!(
            status(&response),
            200,
            "case {case:?}: the EARLIEST read expected HTTP 200, got {} ({})",
            status(&response),
            error_code(&response)
        );
        let reported = delivered(case, response.body(), &every_number);
        assert_eq!(
            numbers_of(&reported),
            every_number
                .iter()
                .map(|number| issued_fragment_number(&arn, *number as u64))
                .collect::<Vec<String>>(),
            "case {case:?}: the EARLIEST read must deliver the whole log"
        );

        // The reading is epoch milliseconds, of the instants the fragments were stored
        // with.
        for (held, framing) in reported.iter().enumerate() {
            let (capture, receive) = row.stamps[held];
            assert_eq!(
                (framing.producer_millis, framing.server_millis),
                (BASE_MILLIS + capture, BASE_MILLIS + receive),
                "case {case:?}: fragment {} must state its capture and receive instants in \
                 epoch milliseconds, got ({}, {})",
                framing.number,
                framing.producer_millis,
                framing.server_millis
            );
        }

        // The distance behind the latest chunk is measured in that same reading.
        let newest_server = reported
            .iter()
            .map(|framing| framing.server_millis)
            .max()
            .unwrap_or_default();
        for framing in &reported {
            let expected =
                i64::try_from(newest_server.saturating_sub(framing.server_millis)).unwrap_or(0);
            assert_eq!(
                framing.millis_behind_now, expected,
                "case {case:?}: fragment {}, received at {}, sits {expected} ms behind the \
                 latest chunk (received at {newest_server}), got {}",
                framing.number, framing.server_millis, framing.millis_behind_now
            );
        }

        // And the cursor a selector resolves reads the SAME stamps: a read at the instant a
        // chunk reported starts the session with that chunk.
        for (held, framing) in reported.iter().enumerate() {
            for (selector_type, instant) in [
                ("PRODUCER_TIMESTAMP", framing.producer_millis),
                ("SERVER_TIMESTAMP", framing.server_millis),
            ] {
                let case = format!("{case}, {selector_type} at fragment {}", framing.number);
                let expected_numbers: Vec<usize> = (held + 1..=row.stamps.len()).collect();
                let response = harness
                    .get_media(
                        &addressing,
                        serde_json::json!({
                            "StartSelectorType": selector_type,
                            "StartTimestamp": as_epoch_seconds(instant),
                        }),
                    )
                    .await;
                assert_eq!(
                    status(&response),
                    200,
                    "case {case:?}: expected HTTP 200, got {} ({})",
                    status(&response),
                    error_code(&response)
                );
                let got = numbers_of(&delivered(&case, response.body(), &expected_numbers));
                let want: Vec<String> = expected_numbers
                    .iter()
                    .map(|number| issued_fragment_number(&arn, *number as u64))
                    .collect();
                assert_eq!(
                    got, want,
                    "case {case:?}: a read at the instant the framing reported ({instant}) \
                     must start the session with that chunk, so it delivers {want:?}, got \
                     {got:?}"
                );
            }
        }
    }
}
