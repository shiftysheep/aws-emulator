// SPDX-License-Identifier: CC0-1.0

//! A playback window that reaches back BEHIND the stream record the control
//! plane created, while the stream's retention still covers it.
//!
//! The rule both streaming-session operations follow: the period a
//! SERVER-stamped range end must fall inside is the addressed stream's own
//! retention — its `DataRetentionInHours` before the present instant, reaching
//! back over the media the archive still holds — and how long the stream RECORD
//! has existed never narrows it. A window ending inside that period is therefore
//! the archive's to answer however recently the record was created: when the
//! archive holds no fragment there the answer is the absence the operations
//! model (HTTP 404 `ResourceNotFoundException` with one entirely fixed
//! sentence, `smithy_query(query="doc",shape="ResourceNotFoundException")`: the
//! two session operations "throw this error if a session with a `PlaybackMode`
//! of `ON_DEMAND` or `LIVE_REPLAY` is requested for a stream that has no
//! fragments within the requested time range"), and when it holds media there
//! the session is minted. Only an end before the period itself is the parameter
//! fault the operations model (HTTP 400 `InvalidArgumentException`) naming that
//! end — the model puts no other bound on a range
//! (`smithy_query(query="shape",shape="DASHTimestampRange")`: the end must be
//! later than the start, within 24 hours of it, and in the past for
//! `SERVER_TIMESTAMP`).
//!
//! The stream here was created moments ago and its archive was ingested after
//! that, so every row lands on the one distinction the rule draws: inside the
//! retention span (behind the record's creation included) against before it.
//! Every request walks the real router: routing, restJson1 deserialization,
//! constraint validation and the handler.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader as archived_media;
use smithy_server_runtime::MultiServiceRouter;

use archived_media::state::{service_state, ArchivedStream, StoredFragment};

use crate::archived_media_read_path::{media, register_stream};

/// The region every request in this suite is signed for, which is the region the
/// stream below is registered in.
const REGION: &str = "us-east-1";

/// The endpoint every request addresses: this emulator, on loopback.
const EMULATOR_ENDPOINT: &str = "127.0.0.1:9297";

/// One hour, in seconds.
const HOUR_SECS: i64 = 60 * 60;

/// A fragment number shaped like a real one: a long, increasing decimal, as the
/// modelled `FragmentNumberString` (`^[0-9]+$`) admits.
const FRAGMENT_BASE: u64 = 9_134_385_233_318_143_200;

/// The stream every row reads: created moments ago, retaining a day.
const STREAM: &str = "young-record-with-a-day-of-retention";

/// How long the stream has existed for: a minute, so every window placed behind
/// its creation is still well inside the day it retains.
const CREATED_AGO_SECS: i64 = 60;

/// The retention the stream carries, in hours — the span that decides where its
/// period starts.
const RETENTION_HOURS: u32 = 24;

/// The sentence a session request over a window the archive holds no fragment in
/// is answered with: entirely fixed text.
const NO_FRAGMENTS: &str = "No fragments found in the stream for the streaming request.";

/// The error shape that absence travels as, at HTTP 404.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The error shape a range the stream cannot be asked about travels as, at HTTP
/// 400.
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The sentence a range whose server-stamped end lies before the stream's
/// retention period is refused with: fixed text around that end in epoch
/// milliseconds, which is its one variable part, taken from the request.
fn out_of_retention(end_secs: i64) -> String {
    format!(
        "End timestamp {} is outside of the stream retention period.",
        end_secs * 1_000
    )
}

/// One streaming-session operation: its route, the member it carries its
/// fragment selector in, and the member its session URL is reported in.
struct SessionOperation {
    path: &'static str,
    selector_member: &'static str,
    url_member: &'static str,
}

/// Both operations that mint a streaming session over a timestamp range: the
/// rule is the stream's, so neither protocol may differ on it.
const SESSION_OPERATIONS: &[SessionOperation] = &[
    SessionOperation {
        path: "/getHLSStreamingSessionURL",
        selector_member: "HLSFragmentSelector",
        url_member: "HLSStreamingSessionURL",
    },
    SessionOperation {
        path: "/getDASHStreamingSessionURL",
        selector_member: "DASHFragmentSelector",
        url_member: "DASHStreamingSessionURL",
    },
];

/// The playback modes whose session carries a timestamp range.
const RANGED_PLAYBACK_MODES: [&str; 2] = ["ON_DEMAND", "LIVE_REPLAY"];

/// Which of a fragment's two timestamps a selector reads
/// (`smithy_query(query="shape",shape="FragmentSelectorType")`): only the one
/// this service stamps itself is bounded by the retention period.
const SELECTOR_TYPES: [&str; 2] = ["SERVER_TIMESTAMP", "PRODUCER_TIMESTAMP"];

/// What a row expects a read to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The period admits the end and the archive holds no fragment there.
    NoFragments,
    /// The end lies before the period.
    OutOfRetention,
    /// The period admits the end and the archive holds media there.
    Served,
}

/// One window a session is asked for.
#[derive(Debug, Clone, Copy)]
struct Window {
    case: &'static str,
    /// The window's start, in seconds before the present instant.
    start_ago_secs: i64,
    /// The window's end, in seconds before the present instant.
    end_ago_secs: i64,
    /// What a SERVER-stamped range over it gets; a PRODUCER-stamped one is
    /// bounded by the period nowhere, so it gets [`Window::producer_answer`].
    server_answer: Answer,
    producer_answer: Answer,
}

/// A router over one engine carrying both this service's archive and the Kinesis
/// Video Streams registry its reads resolve a stream in.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(archived_media::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// POST one restJson1 call and answer its status, the error shape it names
    /// and its body.
    async fn call(&self, path: &str, body: &serde_json::Value) -> (u16, String, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{EMULATOR_ENDPOINT}{path}"))
            .header("host", EMULATOR_ENDPOINT)
            .header("content-type", "application/json")
            // The SigV4 credential scope names the region the read is scoped to;
            // the signature itself is not checked here.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/kinesisvideo/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: serde_json::Value =
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null);
        let code = parsed
            .get("__type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .split(':')
            .next()
            .unwrap_or_default()
            .to_string();
        (status, code, parsed)
    }

    /// Register the stream with its retention and seed its archive with one
    /// fragment at each instant of `fragments_ago_secs`, the way `CreateStream`
    /// plus the ingest plane leave the two stores.
    fn seed(&self, now: SystemTime, fragments_ago_secs: &[i64]) {
        let created_at = now
            - Duration::from_secs(u64::try_from(CREATED_AGO_SECS).expect("a positive age"));
        let archived = ArchivedStream::new(STREAM, REGION, created_at, RETENTION_HOURS);
        register_stream(&self.engine, &archived);
        let state = service_state(&*self.engine).expect("the archived-media store");
        let mut state = state.lock();
        state.put_stream(archived);
        for (index, ago_secs) in fragments_ago_secs.iter().rev().enumerate() {
            let at =
                now - Duration::from_secs(u64::try_from(*ago_secs).expect("a positive age"));
            let index = u64::try_from(index).expect("a small index");
            assert!(
                state.append_fragment(
                    STREAM,
                    StoredFragment::new(
                        (FRAGMENT_BASE + index).to_string(),
                        at,
                        at,
                        2_000,
                        media(index),
                    ),
                ),
                "case seed: the archive must accept fragment {index}"
            );
        }
    }

    /// How many streaming sessions this service holds.
    fn recorded_sessions(&self) -> usize {
        let state = service_state(&*self.engine).expect("the archived-media store");
        let held = state.lock().sessions.len();
        held
    }
}

/// Epoch seconds at `now`, the instant every window is placed relative to.
fn now_secs(now: SystemTime) -> i64 {
    i64::try_from(
        now.duration_since(UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_secs(),
    )
    .expect("an epoch second this archive can hold")
}

/// RULE: a server-stamped session range is bounded by the addressed stream's
/// RETENTION alone — its `DataRetentionInHours` before the present instant,
/// reaching back over media the archive still holds — so a window ending behind
/// the stream record's own creation, inside that span, is answered from the
/// archive (HTTP 404 [`NO_FRAGMENTS`] where it holds nothing, the minted session
/// where it holds media) and only a window ending before the span is the
/// [`INVALID_ARGUMENT`] refusal naming that end; a producer-stamped range is
/// bounded by the period nowhere.
///
/// The rows differ along what the rule generalises over: how far behind the
/// record's creation the window ends (a second, an hour, most of the retention
/// span), whether it ends before the span, and whether the archive holds media
/// in it — each driven through both session operations, in both playback modes
/// that carry a range, on both timestamps a selector reads.
#[tokio::test]
async fn a_window_behind_the_stream_record_is_bounded_by_the_retention_alone() {
    let now = SystemTime::now();
    let harness = Harness::new();
    // The archive was ingested AFTER the record was created, so nothing is
    // stamped in the stretch the rows below reach back into.
    harness.seed(now, &[30, 20, 10]);
    let now_secs = now_secs(now);
    let span_secs = i64::from(RETENTION_HOURS) * HOUR_SECS;

    let windows: &[Window] = &[
        Window {
            // The recorded shape of the defect: a window ending a breath before
            // the stream the control plane had just created.
            case: "ending a second before the record was created",
            start_ago_secs: CREATED_AGO_SECS + 61,
            end_ago_secs: CREATED_AGO_SECS + 1,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
        Window {
            case: "ending an hour before the record was created",
            start_ago_secs: CREATED_AGO_SECS + HOUR_SECS + 60,
            end_ago_secs: CREATED_AGO_SECS + HOUR_SECS,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
        Window {
            case: "ending an hour inside the far end of the retention span",
            start_ago_secs: span_secs - HOUR_SECS + 60,
            end_ago_secs: span_secs - HOUR_SECS,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
        Window {
            case: "ending an hour before the retention span reaches",
            start_ago_secs: span_secs + HOUR_SECS + 60,
            end_ago_secs: span_secs + HOUR_SECS,
            server_answer: Answer::OutOfRetention,
            producer_answer: Answer::NoFragments,
        },
        Window {
            // The positive control: the media the archive really holds, which
            // was ingested after the record was created.
            case: "over the media the archive holds",
            start_ago_secs: 40,
            end_ago_secs: 5,
            server_answer: Answer::Served,
            producer_answer: Answer::Served,
        },
    ];

    let mut minted = 0_usize;
    for window in windows {
        for operation in SESSION_OPERATIONS {
            for playback_mode in RANGED_PLAYBACK_MODES {
                for selector_type in SELECTOR_TYPES {
                    let case = format!(
                        "{} over {} in {playback_mode} on {selector_type}",
                        window.case, operation.path
                    );
                    let end_secs = now_secs - window.end_ago_secs;
                    let mut body = serde_json::json!({
                        "StreamName": STREAM,
                        "PlaybackMode": playback_mode,
                    });
                    body[operation.selector_member] = serde_json::json!({
                        "FragmentSelectorType": selector_type,
                        "TimestampRange": {
                            "StartTimestamp": now_secs - window.start_ago_secs,
                            "EndTimestamp": end_secs,
                        },
                    });
                    let (status, code, parsed) = harness.call(operation.path, &body).await;
                    let message = parsed
                        .get("Message")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let expected = if selector_type == "SERVER_TIMESTAMP" {
                        window.server_answer
                    } else {
                        window.producer_answer
                    };
                    match expected {
                        Answer::NoFragments => assert_eq!(
                            (status, code.as_str(), message.as_str()),
                            (404, NOT_FOUND, NO_FRAGMENTS),
                            "case {case}: expected (404, {NOT_FOUND:?}, {NO_FRAGMENTS:?}), got \
                             ({status}, {code:?}, {message:?})"
                        ),
                        Answer::OutOfRetention => {
                            let refusal = out_of_retention(end_secs);
                            assert_eq!(
                                (status, code.as_str(), message.as_str()),
                                (400, INVALID_ARGUMENT, refusal.as_str()),
                                "case {case}: expected (400, {INVALID_ARGUMENT:?}, {refusal:?}), \
                                 got ({status}, {code:?}, {message:?})"
                            );
                        }
                        Answer::Served => {
                            let url = parsed
                                .get(operation.url_member)
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or_default();
                            assert_eq!(
                                status, 200,
                                "case {case}: expected HTTP 200, got {status} / {code:?} with \
                                 {message:?}"
                            );
                            assert!(
                                url.contains("://"),
                                "case {case}: expected a session URL back, got {url:?}"
                            );
                            minted += 1;
                        }
                    }
                }
            }
        }
    }

    // Every success above minted a session this service holds, and no refusal
    // minted one.
    let sessions = harness.recorded_sessions();
    assert_eq!(
        sessions, minted,
        "expected {minted} recorded streaming session(s), one per session served, held {sessions}"
    );
}
