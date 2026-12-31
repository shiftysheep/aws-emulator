// SPDX-License-Identifier: CC0-1.0

//! The ONE reading both read planes of a stream make of a wire timestamp a caller sends.
//!
//! The rule under test: a timestamp a caller sends arrives as epoch SECONDS with a
//! fractional part, and both read planes of one stream read it as the NEAREST millisecond —
//! the live media log `GetMedia` places a start selector on, and the archive
//! `ListFragments` bounds its range by — so one number on the wire names one millisecond of
//! one archive whichever plane is asked, and neither plane lands on the millisecond before
//! the one the caller meant.
//!
//! Each row names one millisecond and seeds the three fragments around it (the millisecond
//! before it, the millisecond itself, the one after), then asks each plane for the media
//! from that instant on: both must answer the two fragments stamped at or after it, which a
//! plane reading the wire number down to the previous millisecond cannot do, since it would
//! also answer the fragment before it.
//!
//! The rows span where in a second the instant falls — a whole second, the first and the
//! last millisecond of a second, a half second (which a double holds exactly), and
//! sub-second parts a decimal fraction of a second cannot hold exactly, including one whose
//! double sits just under the millisecond it names.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader as archived_media;
use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;

use crate::control_plane_stream_reads::{error_code, json, status, Harness, REGION};
use crate::get_media::split_payload;
use crate::refusal_message_fidelity::message;

/// The epoch instant every stamp in this suite is laid out from, on a whole second.
const BASE_MILLIS: u64 = 1_761_000_000_000;

/// How long each ingested fragment is said to run, in milliseconds.
const FRAGMENT_DURATION_MILLIS: u64 = 1_000;

/// The framing tag the live plane states a chunk's fragment number in
/// (`GetMediaOutput$Payload`).
const FRAGMENT_NUMBER_TAG: &str = "AWS_KINESISVIDEO_FRAGMENT_NUMBER";

/// An epoch second whose milliseconds overflow the signed 64-bit millisecond space, and one
/// that underflows it: the two wire values no millisecond of this archive is named by.
const SECONDS_ABOVE_THE_MILLISECOND_SPACE: f64 = 1.0e16;
const SECONDS_BELOW_THE_MILLISECOND_SPACE: f64 = -1.0e16;

/// The sentence a `StartTimestamp` the epoch-millisecond space cannot hold is refused with,
/// written out here rather than read off the handler's own constant: a test that re-asserted
/// that constant would follow any drift of it instead of pinning the wording.
const OUT_OF_RANGE_MESSAGE: &str = "StartSelector.StartTimestamp is out of range.";

/// An epoch second far past every instant this suite seeds, as the upper bound of an archive
/// range wide enough to hold all of them.
const A_SECOND_PAST_EVERY_STAMP: f64 = 4_000_000_000.0;

fn at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// An epoch-millisecond instant as the epoch-seconds number restJson1 binds a timestamp
/// from — the wire form a client names an instant in, whose decimal fraction of a second is
/// not a binary fraction, so a plane reading it has to round it back to the millisecond the
/// client meant.
fn as_epoch_seconds(millis: u64) -> serde_json::Value {
    serde_json::json!(millis as f64 / 1000.0)
}

/// The media bytes the fragment numbered `number` holds: distinct per fragment, so a payload
/// that served the wrong chunk cannot pass.
fn chunk_bytes(number: usize) -> Vec<u8> {
    format!("one-wire-timestamp-reading-{number:05}-media").into_bytes()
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

/// Record one produced fragment on BOTH read planes of `stream`, captured and received at
/// `stamp_millis` — one instant for both of a fragment's stamps, so a row drives both
/// timestamp selectors — and answer the fragment number the ingest minted for it.
fn ingest(harness: &Harness, case: &str, stream: &str, number: usize, stamp_millis: u64) {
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
                producer_timestamp: at(stamp_millis),
                server_timestamp: at(stamp_millis),
                duration_millis: FRAGMENT_DURATION_MILLIS,
            },
        )
        .unwrap_or_else(|| panic!("case {case:?}: a registered stream must take media"));
    assert_eq!(
        media::state::fragment_position_in(&minted),
        Some(number as u64),
        "case {case:?}: fragment numbers are minted in receive order, got {minted:?}"
    );
}

/// The fragment numbers the LIVE plane answered for a session started at `instant` on
/// `selector_type`, read off the framing of every chunk the payload carried.
///
/// The payload is split against the media of `expected`, so a session that delivered another
/// run of the log is reported as the chunks it served.
async fn live_plane_numbers(
    harness: &Harness,
    case: &str,
    addressing: &serde_json::Value,
    selector_type: &str,
    instant: serde_json::Value,
    expected: &[usize],
) -> Vec<String> {
    let response = harness
        .get_media(
            addressing,
            serde_json::json!({
                "StartSelectorType": selector_type,
                "StartTimestamp": instant,
            }),
        )
        .await;
    assert_eq!(
        status(&response),
        200,
        "case {case:?}: the live read expected HTTP 200, got {} ({})",
        status(&response),
        error_code(&response)
    );
    let media: Vec<Vec<u8>> = expected.iter().copied().map(chunk_bytes).collect();
    let slices: Vec<&[u8]> = media.iter().map(Vec::as_slice).collect();
    split_payload(case, response.body(), &slices)
        .iter()
        .map(|chunk| chunk.tag(FRAGMENT_NUMBER_TAG))
        .collect()
}

/// One `ListFragments` page the ARCHIVE plane answered over the range `[from, to]` read on
/// `selector_type`, as the fragment numbers it reported.
async fn archive_plane_numbers(
    harness: &Harness,
    case: &str,
    addressing: &serde_json::Value,
    selector_type: &str,
    from: serde_json::Value,
    to: serde_json::Value,
) -> Vec<String> {
    let mut body = addressing.as_object().cloned().unwrap_or_default();
    body.insert(
        "FragmentSelector".to_string(),
        serde_json::json!({
            "FragmentSelectorType": selector_type,
            "TimestampRange": { "StartTimestamp": from, "EndTimestamp": to },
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

/// One row of the table: the millisecond past [`BASE_MILLIS`] both planes are asked for,
/// which the row seeds the stream around.
struct Row {
    case: &'static str,
    instant_millis: u64,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a whole second",
            instant_millis: 2_000,
        },
        Row {
            case: "the first millisecond of a second",
            instant_millis: 1_001,
        },
        Row {
            case: "the last millisecond of a second",
            instant_millis: 2_999,
        },
        Row {
            case: "a half second, which a double holds exactly",
            instant_millis: 3_500,
        },
        Row {
            case: "a sub-second part whose double sits just under the millisecond it names",
            instant_millis: 9_484,
        },
        Row {
            case: "another sub-second part a decimal fraction of a second cannot hold exactly",
            instant_millis: 7_123,
        },
        Row {
            case: "a sub-second part of seven milliseconds",
            instant_millis: 5_007,
        },
        Row {
            case: "a sub-second part three quarters into the second",
            instant_millis: 6_750,
        },
    ]
}

/// RULE: both read planes of one stream read a wire timestamp as the NEAREST millisecond, so
/// a request naming one instant selects the same fragments of one archive on the live plane
/// (a `GetMedia` start selector) and on the archive plane (a `ListFragments` range bound) —
/// the fragments stamped at or after that millisecond, and not the one stamped before it.
#[tokio::test]
async fn both_read_planes_read_one_wire_timestamp_as_one_millisecond() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let harness = harness_with_the_archive_plane();
        let name = format!("one-wire-timestamp-{index}");
        let arn = harness.create_stream(&name).await;
        // The archive serves a stream only while the control-plane registry holds it
        // active, so the read waits for that status the way a client does.
        harness.wait_until_active(&name).await;
        let addressing = serde_json::json!({ "StreamName": name });

        // The three fragments around the named millisecond, in receive order: the one
        // stamped a millisecond before it, the one stamped AT it, and the one a millisecond
        // after.
        let instant = BASE_MILLIS + row.instant_millis;
        for (held, stamp) in [instant - 1, instant, instant + 1].into_iter().enumerate() {
            ingest(&harness, case, &name, held + 1, stamp);
        }

        // The fragments stamped at or after the named millisecond — what each plane has to
        // answer — and the answer of a plane that read the wire number down to the previous
        // millisecond instead.
        let expected: Vec<String> = [2u64, 3]
            .iter()
            .map(|position| media::state::fragment_number_text(&arn, *position))
            .collect();
        let a_millisecond_early: Vec<String> = [1u64, 2, 3]
            .iter()
            .map(|position| media::state::fragment_number_text(&arn, *position))
            .collect();
        let wire = as_epoch_seconds(instant);

        for selector_type in ["PRODUCER_TIMESTAMP", "SERVER_TIMESTAMP"] {
            let case = format!("{case}, read on {selector_type}");
            let live = live_plane_numbers(
                &harness,
                &case,
                &addressing,
                selector_type,
                wire.clone(),
                &[2, 3],
            )
            .await;
            let archived = archive_plane_numbers(
                &harness,
                &case,
                &addressing,
                selector_type,
                wire.clone(),
                serde_json::json!(A_SECOND_PAST_EVERY_STAMP),
            )
            .await;

            assert_eq!(
                live, expected,
                "case {case:?}: a live session started at {wire} must deliver the chunks \
                 stamped at or after that millisecond {expected:?}, got {live:?}"
            );
            assert_eq!(
                archived, live,
                "case {case:?}: one wire timestamp names one millisecond of one archive, so \
                 the archive plane must report the live plane's fragments {live:?}, got \
                 {archived:?}"
            );
            for (plane, answered) in [("the live plane", &live), ("the archive plane", &archived)] {
                assert_ne!(
                    answered.as_slice(),
                    a_millisecond_early.as_slice(),
                    "case {case:?}: {plane} must read {wire} as the millisecond the caller \
                     named, not as the millisecond before it"
                );
            }
        }
    }
}

/// RULE: a wire timestamp the epoch-millisecond space cannot hold names no millisecond of
/// this archive — so the live plane, whose start selector has to NAME one, refuses it
/// (`InvalidArgumentException`, HTTP 400, the sentence above), while the archive plane's
/// range bound, which only has to sit on one side of every stamp, is read at the end of the
/// space it came from: a bound above every stamp selects nothing, one below every stamp
/// selects the whole archive.
#[tokio::test]
async fn a_wire_timestamp_outside_the_millisecond_space_is_refused_by_the_selector_that_names_one()
{
    let harness = harness_with_the_archive_plane();
    let name = "wire-timestamp-out-of-range";
    let arn = harness.create_stream(name).await;
    harness.wait_until_active(name).await;
    let addressing = serde_json::json!({ "StreamName": name });
    for (held, stamp) in [BASE_MILLIS, BASE_MILLIS + 1_000].into_iter().enumerate() {
        ingest(&harness, "out of range", name, held + 1, stamp);
    }
    let held: Vec<String> = [1u64, 2]
        .iter()
        .map(|position| media::state::fragment_number_text(&arn, *position))
        .collect();

    for (value_case, value) in [
        (
            "an epoch second above the millisecond space",
            SECONDS_ABOVE_THE_MILLISECOND_SPACE,
        ),
        (
            "an epoch second below the millisecond space",
            SECONDS_BELOW_THE_MILLISECOND_SPACE,
        ),
    ] {
        for selector_type in ["PRODUCER_TIMESTAMP", "SERVER_TIMESTAMP"] {
            let case = format!("{value_case}, read on {selector_type}");
            let response = harness
                .get_media(
                    &addressing,
                    serde_json::json!({
                        "StartSelectorType": selector_type,
                        "StartTimestamp": value,
                    }),
                )
                .await;
            assert_eq!(
                status(&response),
                400,
                "case {case:?}: expected HTTP 400, got {}",
                status(&response)
            );
            assert_eq!(
                error_code(&response),
                "InvalidArgumentException",
                "case {case:?}: expected InvalidArgumentException, got {:?}",
                error_code(&response)
            );
            let stated = message(&response);
            assert_eq!(
                stated, OUT_OF_RANGE_MESSAGE,
                "case {case:?}: expected {OUT_OF_RANGE_MESSAGE:?}, got {stated:?}"
            );
        }
    }

    // The archive plane's bounds, read at the end of the space each came from.
    for selector_type in ["PRODUCER_TIMESTAMP", "SERVER_TIMESTAMP"] {
        let case = format!("a range above every stamp, read on {selector_type}");
        let above = archive_plane_numbers(
            &harness,
            &case,
            &addressing,
            selector_type,
            serde_json::json!(SECONDS_ABOVE_THE_MILLISECOND_SPACE),
            serde_json::json!(SECONDS_ABOVE_THE_MILLISECOND_SPACE),
        )
        .await;
        assert!(
            above.is_empty(),
            "case {case:?}: a range starting above every stamp holds no fragment, got {above:?}"
        );

        let case = format!("a range opening below every stamp, read on {selector_type}");
        let below = archive_plane_numbers(
            &harness,
            &case,
            &addressing,
            selector_type,
            serde_json::json!(SECONDS_BELOW_THE_MILLISECOND_SPACE),
            serde_json::json!(A_SECOND_PAST_EVERY_STAMP),
        )
        .await;
        assert_eq!(
            below, held,
            "case {case:?}: a range opening below every stamp holds the whole archive \
             {held:?}, got {below:?}"
        );
    }
}
