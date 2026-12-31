// SPDX-License-Identifier: CC0-1.0

//! `GetMedia`'s `NOW` start selector over a log whose index order is NOT the order the
//! service received its fragments in.
//!
//! The rule under test, one level above any single call:
//!
//! > `NOW` starts the session with the ONE chunk the service received most recently — the
//! > fragment the stream NUMBERED last, since a number is minted per fragment as it is
//! > taken in, whatever index the log's own (capture) order puts it at — and the session
//! > runs from there over the stream's own order, by fragment number, so it carries that
//! > chunk and anything the stream numbers after it, and the chunk that IS the latest chunk
//! > on the stream reports no milliseconds behind it
//! > (`StartSelector$StartSelectorType`: "NOW - Start with the latest chunk on the
//! > stream.", stated beside "EARLIEST - Start with earliest available chunk on the
//! > stream."; `GetMediaOutput$Payload`'s `AWS_KINESISVIDEO_MILLIS_BEHIND_NOW`: "how far
//! > behind the chunk returned in the response is from the latest chunk on the stream").
//! > The server STAMP does not name that chunk: it has millisecond resolution and one
//! > ingest session dates every fragment it takes at one instant, so a `SERVER_TIMESTAMP`
//! > read at the newest stamp — the chunks CONTAINING that instant — starts where `NOW`
//! > does only when that stamp names a single chunk. Either run is answered in the order
//! > this operation documents for the stream it returns: by fragment number.
//!
//! The rows span what the rule generalises over: how much media the log holds (none, one
//! chunk, two, three, four), WHERE the chunk received most recently sits in the log's
//! capture order (at its end — the plain append an in-order producer makes, at its start,
//! in its middle, and with the whole receive order reversed), and how many fragments share
//! the greatest server stamp (one, two, a whole ingest session's worth — which is what one
//! `/putMedia` request, stamping every fragment it takes with one server instant,
//! produces).
//!
//! The last case drives the same rule through the real ingest plane: a reconnecting
//! producer session whose capture instants fall inside the span the log already covers,
//! whose fragment is therefore taken into the log ahead of the one received before it.

use std::time::{Duration, SystemTime};

use bytes::Bytes;
use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;

use crate::control_plane_stream_reads::{error_code, status, Harness, REGION};
use crate::get_media::{issued_fragment_number, split_payload};
use crate::put_media_ingest::{cluster, ingest_headers, Container};

/// The epoch instant every stamp in this suite is laid out from, on a whole second so an
/// instant sent as epoch seconds is exact.
const BASE_MILLIS: u64 = 1_761_000_000_000;

/// The address every request in this suite arrives on: this emulator's own data endpoint
/// host, the one the harness beside it reads streams at.
const HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The framing tags this suite reads (`GetMediaOutput$Payload`).
const FRAGMENT_NUMBER_TAG: &str = "AWS_KINESISVIDEO_FRAGMENT_NUMBER";
const SERVER_TIMESTAMP_TAG: &str = "AWS_KINESISVIDEO_SERVER_TIMESTAMP";
const MILLIS_BEHIND_NOW_TAG: &str = "AWS_KINESISVIDEO_MILLIS_BEHIND_NOW";

fn at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// An epoch-millisecond instant as the epoch-seconds number restJson1 binds a timestamp
/// from. Every instant this suite sends is a whole second, which an `f64` carries exactly.
fn as_epoch_seconds(millis: u64) -> serde_json::Value {
    serde_json::json!(millis as f64 / 1000.0)
}

/// The media bytes of the fragment the ingest stored under `number`: distinct per
/// fragment, so a payload that served the wrong chunk cannot pass.
fn chunk_bytes(number: usize) -> Vec<u8> {
    format!("now-fragment-{number:05}-media").into_bytes()
}

/// The slices [`split_payload`] takes, over media this suite built as owned buffers.
fn as_slices(media: &[Vec<u8>]) -> Vec<&[u8]> {
    media.iter().map(Vec::as_slice).collect()
}

/// `StartSelector` for a `NOW` read.
fn now() -> serde_json::Value {
    serde_json::json!({ "StartSelectorType": "NOW" })
}

/// Produce one fragment to `stream` through the ingest plane's own state writer — the one
/// write that takes a fragment in CAPTURE order — stamped with the capture instant
/// `producer_offset` and the receive instant `server_offset` milliseconds after
/// [`BASE_MILLIS`], and answer the fragment number it minted.
fn produce(
    harness: &Harness,
    case: &str,
    stream: &str,
    arn: &str,
    number: usize,
    producer_offset: u64,
    server_offset: u64,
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
                producer_timestamp: at(BASE_MILLIS + producer_offset),
                server_timestamp: at(BASE_MILLIS + server_offset),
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

/// The chunks this service's media log holds for the stream `arn` names, in log order.
fn stored_chunks(harness: &Harness, arn: &str) -> Vec<Vec<u8>> {
    let state = media::state::service_state(&*harness.engine).expect("the media store");
    let store = state.lock();
    store
        .log_by_arn(arn)
        .map(|log| {
            log.fragments
                .iter()
                .map(|fragment| fragment.chunk.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// One chunk's framing, as this suite reads it.
#[derive(Debug, Clone)]
struct Framing {
    number: String,
    server_millis: u64,
    millis_behind_now: i64,
}

/// The framing of every chunk a payload delivered, given the media bytes the expected
/// chunks hold.
fn delivered(case: &str, payload: &[u8], expected_media: &[Vec<u8>]) -> Vec<Framing> {
    split_payload(case, payload, &as_slices(expected_media))
        .iter()
        .map(|chunk| Framing {
            number: chunk.tag(FRAGMENT_NUMBER_TAG),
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

/// One row of the table: the fragments the producer wrote, in the order the service
/// RECEIVED them, and the chunks a `NOW` read must then deliver.
#[derive(Clone, Debug)]
struct Row {
    case: &'static str,
    /// `(capture offset, receive offset)` in milliseconds after [`BASE_MILLIS`], one per
    /// fragment, in receive order — so the fragment numbers the writes mint are 1, 2, 3 …
    /// down this list, while the log holds them in capture order.
    received: &'static [(u64, u64)],
    /// The fragment numbers the `NOW` read must deliver, in the order the payload carries
    /// them — by fragment number — written out per row rather than computed, so the table
    /// is its own oracle.
    delivered: &'static [usize],
    /// The fragment numbers a `SERVER_TIMESTAMP` read at the newest receive instant must
    /// deliver: the chunks CONTAINING that instant and everything the stream numbered after
    /// the earliest-numbered of them, which is the same run `NOW` delivers exactly when one
    /// fragment carries that stamp.
    by_stamp: &'static [usize],
}

/// The rows: the chunk received most recently sits at every place the log's capture order
/// can put it, over logs of different lengths and with the newest receive instant held by
/// one fragment or two.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a log that holds nothing",
            received: &[],
            delivered: &[],
            by_stamp: &[],
        },
        Row {
            case: "one chunk, which is the latest chunk there is",
            received: &[(10_000, 10_000)],
            delivered: &[1],
            by_stamp: &[1],
        },
        Row {
            case: "capture order and receive order agree, so the latest chunk is the last",
            received: &[(10_000, 10_000), (20_000, 20_000), (30_000, 30_000)],
            delivered: &[3],
            by_stamp: &[3],
        },
        Row {
            case: "the chunk received last was captured before everything held",
            received: &[(20_000, 10_000), (10_000, 20_000)],
            delivered: &[2],
            by_stamp: &[2],
        },
        Row {
            case: "the chunk received last was captured between two chunks held",
            received: &[(10_000, 10_000), (30_000, 20_000), (20_000, 30_000)],
            delivered: &[3],
            by_stamp: &[3],
        },
        Row {
            case: "receive order is the reverse of capture order",
            received: &[(30_000, 10_000), (20_000, 20_000), (10_000, 30_000)],
            delivered: &[3],
            by_stamp: &[3],
        },
        Row {
            case: "two chunks share the newest receive instant, as one ingest session stamps them",
            received: &[(10_000, 10_000), (30_000, 20_000), (20_000, 20_000)],
            delivered: &[3],
            by_stamp: &[2, 3],
        },
        Row {
            case: "one ingest session stamps every chunk the log holds with one instant",
            received: &[(10_000, 10_000), (20_000, 10_000), (30_000, 10_000)],
            delivered: &[3],
            by_stamp: &[1, 2, 3],
        },
        Row {
            case: "a second ingest session, whose two chunks share their own instant",
            received: &[
                (10_000, 10_000),
                (20_000, 10_000),
                (30_000, 20_000),
                (40_000, 20_000),
            ],
            delivered: &[4],
            by_stamp: &[3, 4],
        },
        Row {
            case: "three chunks share one receive instant and the latest was captured in the \
                   middle",
            received: &[(30_000, 10_000), (10_000, 10_000), (20_000, 10_000)],
            delivered: &[3],
            by_stamp: &[1, 2, 3],
        },
    ]
}

/// RULE: a `NOW` read's session starts at the chunk the service received most recently —
/// the one the stream numbered last, at whatever index capture order puts it — and runs
/// from there over the stream's own order, by fragment number, so the chunk that IS the
/// latest chunk on the stream reports no milliseconds behind it. It is not every
/// chunk sharing the newest server stamp, which is what a `SERVER_TIMESTAMP` read at that
/// instant delivers, and it is not the whole log, which is what `EARLIEST` delivers.
#[tokio::test]
async fn now_starts_at_the_chunk_the_service_received_most_recently() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let harness = Harness::new();
        let name = format!("now-cursor-probe-{index}");
        let arn = harness.create_stream(&name).await;
        let addressing = serde_json::json!({ "StreamName": name });

        for (number, (producer_offset, receive_offset)) in row.received.iter().enumerate() {
            produce(
                &harness,
                case,
                &name,
                &arn,
                number + 1,
                *producer_offset,
                *receive_offset,
            );
        }

        let response = harness.get_media(&addressing, now()).await;
        assert_eq!(
            status(&response),
            200,
            "case {case:?}: the NOW read expected HTTP 200, got {} ({})",
            status(&response),
            error_code(&response)
        );

        if row.delivered.is_empty() {
            assert!(
                response.body().is_empty(),
                "case {case:?}: a log with no chunk at all has no latest chunk, so the \
                 payload must be empty, got {} byte(s)",
                response.body().len()
            );
            continue;
        }

        let expected_media: Vec<Vec<u8>> = row.delivered.iter().copied().map(chunk_bytes).collect();
        let expected_numbers: Vec<String> = row
            .delivered
            .iter()
            .map(|number| issued_fragment_number(&arn, *number as u64))
            .collect();
        let got = delivered(case, response.body(), &expected_media);
        let numbers = numbers_of(&got);
        assert_eq!(
            numbers, expected_numbers,
            "case {case:?}: expected the chunks {expected_numbers:?}, got {numbers:?}"
        );

        // The instant the chunk received most recently reached the service, taken from the
        // row's own receive offsets.
        let newest_receive = row
            .received
            .iter()
            .map(|(_, receive_offset)| *receive_offset)
            .max()
            .unwrap_or_default();
        // The chunk that IS the latest chunk on the stream reports no milliseconds behind
        // it, and the payload answers the run by fragment number, so that chunk — minted
        // when the service received it, after every other chunk of this run — is the last
        // one the payload carries.
        let latest = got.last().expect("a delivered chunk");
        assert_eq!(
            latest.server_millis,
            BASE_MILLIS + newest_receive,
            "case {case:?}: the session must carry the chunk received most recently \
             (at {}) as its highest-numbered chunk, got fragment {} received at {}",
            BASE_MILLIS + newest_receive,
            latest.number,
            latest.server_millis
        );
        assert_eq!(
            latest.millis_behind_now, 0,
            "case {case:?}: the chunk received most recently IS the latest chunk on the \
             stream, so it must report 0 ms behind it, got {}",
            latest.millis_behind_now
        );
        // And every chunk the session carries reports its own distance from that instant.
        for framing in &got {
            let expected = i64::try_from((BASE_MILLIS + newest_receive) - framing.server_millis)
                .unwrap_or(i64::MAX);
            assert_eq!(
                framing.millis_behind_now, expected,
                "case {case:?}: fragment {}, received at {}, must report {expected} ms behind \
                 the latest chunk, got {}",
                framing.number, framing.server_millis, framing.millis_behind_now
            );
        }

        // One cursor rule, two spellings: a `SERVER_TIMESTAMP` read at the instant the
        // latest chunk reached the service delivers the chunks CONTAINING that instant and
        // everything stamped later, which is the run `NOW` delivers exactly when one
        // fragment carries that stamp and a longer one when a producer session shares it.
        let by_stamp_media: Vec<Vec<u8>> = row.by_stamp.iter().copied().map(chunk_bytes).collect();
        let by_stamp_expected: Vec<String> = row
            .by_stamp
            .iter()
            .map(|number| issued_fragment_number(&arn, *number as u64))
            .collect();
        let by_stamp = harness
            .get_media(
                &addressing,
                serde_json::json!({
                    "StartSelectorType": "SERVER_TIMESTAMP",
                    "StartTimestamp": as_epoch_seconds(BASE_MILLIS + newest_receive),
                }),
            )
            .await;
        assert_eq!(
            status(&by_stamp),
            200,
            "case {case:?}: the SERVER_TIMESTAMP read expected HTTP 200, got {} ({})",
            status(&by_stamp),
            error_code(&by_stamp)
        );
        let by_stamp_numbers = numbers_of(&delivered(case, by_stamp.body(), &by_stamp_media));
        assert_eq!(
            by_stamp_numbers, by_stamp_expected,
            "case {case:?}: a SERVER_TIMESTAMP read at the newest receive instant must deliver \
             the chunks containing it ({by_stamp_expected:?}), got {by_stamp_numbers:?}"
        );

        // And `NOW` names a different starting point from `EARLIEST`, which answers the
        // whole log: the two deliver the same chunks only where the latest chunk is the
        // earliest one the log still holds.
        let whole_log: Vec<usize> = (1..=row.received.len()).collect();
        let whole_log_media: Vec<Vec<u8>> = whole_log.iter().copied().map(chunk_bytes).collect();
        let whole_log_numbers: Vec<String> = whole_log
            .iter()
            .map(|number| issued_fragment_number(&arn, *number as u64))
            .collect();
        let earliest = harness
            .get_media(
                &addressing,
                serde_json::json!({ "StartSelectorType": "EARLIEST" }),
            )
            .await;
        assert_eq!(
            status(&earliest),
            200,
            "case {case:?}: the EARLIEST read expected HTTP 200, got {} ({})",
            status(&earliest),
            error_code(&earliest)
        );
        let earliest_numbers = numbers_of(&delivered(case, earliest.body(), &whole_log_media));
        assert_eq!(
            earliest_numbers, whole_log_numbers,
            "case {case:?}: an EARLIEST read answers the whole log ({whole_log_numbers:?}), got \
             {earliest_numbers:?}"
        );
        assert_eq!(
            numbers == earliest_numbers,
            row.delivered.len() == row.received.len(),
            "case {case:?}: NOW delivered {numbers:?} and EARLIEST {earliest_numbers:?}, which \
             may name the same chunks only when the latest chunk is the earliest one held"
        );
    }
}

/// POST one ingest session at this emulator's data endpoint: the headers a producer sends
/// and the container as the body.
async fn put_media(
    harness: &Harness,
    headers: &[(&'static str, String)],
    body: Vec<u8>,
) -> http::Response<Bytes> {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{HOST}/putMedia"))
        .header("host", HOST)
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261202/us-east-1/kinesisvideo/\
             aws4_request, SignedHeaders=host, Signature=0000",
        );
    for (name, value) in headers {
        request = request.header(*name, value.clone());
    }
    harness
        .router
        .dispatch(
            request
                .body(Bytes::from(body))
                .expect("a well-formed request"),
        )
        .await
}

/// RULE, through the real ingest plane: a reconnecting producer session may name capture
/// instants an earlier session already covered, so the fragment the service received LAST
/// can sit at a lower index than one it received earlier — and a `NOW` read starts at that
/// last-received chunk, which reports 0 ms behind the latest chunk on the stream, whatever
/// the log's own order does with it.
#[tokio::test]
async fn now_starts_at_the_chunk_a_reconnecting_producer_sent_last() {
    let harness = Harness::new();
    let name = "now-after-a-reconnecting-producer";
    let arn = harness.create_stream(name).await;

    // One baseline for both sessions, so the second session's single Cluster is captured
    // ten seconds BEFORE the first session's — which the ingest plane accepts, because a
    // new connection states its own baseline.
    let producer_start = at(BASE_MILLIS);
    for (case, timecode, marker) in [
        ("the first session, captured later", 20_000u64, 0xA1u8),
        ("the second session, captured earlier", 10_000, 0xB2),
    ] {
        let response = put_media(
            &harness,
            &ingest_headers(
                ("x-amzn-stream-name", name.to_string()),
                "RELATIVE",
                producer_start,
            ),
            Container::of(vec![cluster(timecode, 2, 33, marker)]).bytes(),
        )
        .await;
        assert_eq!(
            status(&response),
            200,
            "case {case:?}: expected HTTP 200, got {} ({}) {:?}",
            status(&response),
            error_code(&response),
            String::from_utf8_lossy(response.body())
        );
    }

    // The log the two sessions left, in its own (capture) order: the fragment received
    // last was captured first, so it is the one at index 0 — and a `NOW` read answers that
    // chunk alone, since the stream numbered it last.
    let held = stored_chunks(&harness, &arn);
    assert_eq!(
        held.len(),
        2,
        "case \"two producer sessions\": expected two persisted fragments, got {}",
        held.len()
    );
    let answered_media: Vec<Vec<u8>> = held[..1].to_vec();

    let response = harness
        .get_media(&serde_json::json!({ "StreamName": name }), now())
        .await;
    assert_eq!(
        status(&response),
        200,
        "case \"NOW after the reconnecting session\": expected HTTP 200, got {} ({})",
        status(&response),
        error_code(&response)
    );
    let got = delivered(
        "NOW after the reconnecting session",
        response.body(),
        &answered_media,
    );
    let numbers = numbers_of(&got);
    assert_eq!(
        numbers,
        vec![issued_fragment_number(&arn, 2)],
        "case \"NOW after the reconnecting session\": the session must start at the fragment \
         the service received last (the stream's newest number) and carry it alone, \
         got {numbers:?}"
    );
    let newest_received = got
        .iter()
        .map(|framing| framing.server_millis)
        .max()
        .unwrap_or_default();
    let latest = got.last().expect("a delivered chunk");
    assert_eq!(
        latest.server_millis, newest_received,
        "case \"NOW after the reconnecting session\": the chunk the service received most \
         recently (at {newest_received}) carries the stream's newest fragment number, so it \
         is the last chunk the payload carries, got fragment {} received at {}",
        latest.number, latest.server_millis
    );
    assert_eq!(
        latest.millis_behind_now, 0,
        "case \"NOW after the reconnecting session\": the chunk received most recently IS \
         the latest chunk on the stream, so it must report 0 ms behind it, got {}",
        latest.millis_behind_now
    );
}

/// RULE, through the real ingest plane: one `/putMedia` session stamps EVERY fragment it
/// takes with one server instant, so the newest server stamp a log so written carries names
/// every chunk of it — and a `NOW` read still starts at the latest chunk alone, the one the
/// stream numbered last, instead of answering the backlog an `EARLIEST` read answers.
#[tokio::test]
async fn now_after_one_ingest_session_starts_at_that_sessions_newest_chunk() {
    const CASE: &str = "one ingest session, three Clusters";

    let harness = Harness::new();
    let name = "now-after-one-ingest-session";
    let arn = harness.create_stream(name).await;

    // Three Clusters in ONE request, captured in order, which the ingest plane takes as
    // three fragments numbered 1, 2 and 3 and dates with the one instant it received the
    // request at.
    let response = put_media(
        &harness,
        &ingest_headers(
            ("x-amzn-stream-name", name.to_string()),
            "RELATIVE",
            at(BASE_MILLIS),
        ),
        Container::of(vec![
            cluster(10_000, 2, 33, 0xC1),
            cluster(20_000, 2, 33, 0xC2),
            cluster(30_000, 2, 33, 0xC3),
        ])
        .bytes(),
    )
    .await;
    assert_eq!(
        status(&response),
        200,
        "case {CASE:?}: the ingest expected HTTP 200, got {} ({}) {:?}",
        status(&response),
        error_code(&response),
        String::from_utf8_lossy(response.body())
    );

    // The log that session left, in its own (capture) order, which here is also the order
    // it was received in: fragment 1, 2, then 3.
    let held = stored_chunks(&harness, &arn);
    assert_eq!(
        held.len(),
        3,
        "case {CASE:?}: expected three persisted fragments, got {}",
        held.len()
    );

    // An EARLIEST read answers the whole log, and its framing shows the condition under
    // test: every fragment of the one session carries the SAME server stamp.
    let earliest = harness
        .get_media(
            &serde_json::json!({ "StreamName": name }),
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    assert_eq!(
        status(&earliest),
        200,
        "case {CASE:?}: the EARLIEST read expected HTTP 200, got {} ({})",
        status(&earliest),
        error_code(&earliest)
    );
    let whole_log = delivered(CASE, earliest.body(), &held);
    let whole_log_numbers = numbers_of(&whole_log);
    assert_eq!(
        whole_log_numbers,
        vec![
            issued_fragment_number(&arn, 1),
            issued_fragment_number(&arn, 2),
            issued_fragment_number(&arn, 3)
        ],
        "case {CASE:?}: an EARLIEST read answers every chunk the log holds, got \
         {whole_log_numbers:?}"
    );
    let shared_stamp = whole_log
        .first()
        .expect("a delivered chunk")
        .server_millis;
    for framing in &whole_log {
        assert_eq!(
            framing.server_millis, shared_stamp,
            "case {CASE:?}: one ingest session stamps every fragment it takes with one \
             instant, so fragment {} must report {shared_stamp}, got {}",
            framing.number, framing.server_millis
        );
    }

    // And the NOW read starts at the latest chunk: fragment 3 alone, reporting no
    // milliseconds behind the latest chunk on the stream.
    let live_edge = harness
        .get_media(&serde_json::json!({ "StreamName": name }), now())
        .await;
    assert_eq!(
        status(&live_edge),
        200,
        "case {CASE:?}: the NOW read expected HTTP 200, got {} ({})",
        status(&live_edge),
        error_code(&live_edge)
    );
    let latest_only: Vec<Vec<u8>> = held[2..].to_vec();
    let got = delivered(CASE, live_edge.body(), &latest_only);
    let numbers = numbers_of(&got);
    assert_eq!(
        numbers,
        vec![issued_fragment_number(&arn, 3)],
        "case {CASE:?}: NOW starts with the latest chunk on the stream (fragment 3), got \
         {numbers:?}"
    );
    let latest = got.last().expect("a delivered chunk");
    assert_eq!(
        latest.millis_behind_now, 0,
        "case {CASE:?}: the chunk NOW starts with IS the latest chunk on the stream, so it \
         must report 0 ms behind it, got {}",
        latest.millis_behind_now
    );
    assert_ne!(
        live_edge.body(),
        earliest.body(),
        "case {CASE:?}: NOW and EARLIEST are distinct starting points, so a log of three \
         chunks must not answer both reads with one payload of {} byte(s)",
        live_edge.body().len()
    );
}
