// SPDX-License-Identifier: CC0-1.0

//! A `GetMedia` continuation token held across an ingest that is not a plain append.
//!
//! The rule under test, one level above any single call:
//!
//! > A continuation token is a resumption cursor over ONE stream's NUMBERING: it names the
//! > position in that numbering the session it was handed to has been delivered THROUGH, so
//! > the read presenting it delivers exactly the fragments the stream numbered after that
//! > position — answered in the order this operation documents for the stream it returns, by
//! > fragment number — with none of them skipped and none of the chunks that session already
//! > handed over repeated
//! > (`GetMediaOutput$Payload`: "In the event your GetMedia call terminates, you can use this
//! > continuation token in your next request to get the next chunk where the last request
//! > terminated"). A mutation of the log moves nothing: a fragment the ingest plane takes in
//! > CAPTURE order lands INSIDE the log — a reconnecting producer's session legitimately names
//! > instants an earlier session already covered — and carries a LATER number wherever it
//! > lands, so it is media no session of that cursor chain has handed over and the cursor
//! > delivers it; a fragment the per-stream ceiling evicts is simply no longer there to
//! > deliver. So the client that follows the token channel — the only channel the model hands
//! > the token back through — is given every chunk the stream numbered after the one it last
//! > read, exactly as the sibling FRAGMENT_NUMBER cursor over that same numbering gives it
//! > (`crate::get_media_fragment_number_cursor_across_an_out_of_order_ingest`).
//!
//! The rows span what the rule generalises over: how much media the log holds when the
//! token is handed out (one chunk, three, five, a log at its per-stream ceiling), WHERE the
//! arriving fragment's capture instant puts it (before every fragment held, on the same
//! instant as one of them, between two of them, at the end — the plain append an in-order
//! producer makes), and how many fragments the reconnecting session produces (one, two at
//! either end of the log). Every cursor the first read handed out is resumed, not just the
//! last one, so the rows cover a token held at every position in the log.
//!
//! Every answer is read over the wire through the router the production emulator mounts;
//! the fragments are produced through the ingest plane's own state writer
//! (`ingest_fragment`), which is the one write that takes a fragment in capture order and
//! the one that bounds what a stream's log holds.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;

use media::ops::get_media::ID_TAGS;

use crate::control_plane_stream_reads::{error_code, status, Harness, REGION};
use crate::get_media::{issued_fragment_number, read_kvs_tags, split_payload};

/// The position in its stream's numbering that the fragment number `number` states — the
/// ordinal of the fragment it names, which is what this suite keys its media bytes by.
fn position_of(number: &str) -> u64 {
    media::state::fragment_position_in(number).unwrap_or(u64::MAX)
}

/// `numbers`, in the order a `GetMedia` payload answers the chunks carrying them: by
/// fragment number, which for one stream's numbers is by the position each states.
fn answered_in_number_order(numbers: &[String]) -> Vec<String> {
    let mut answered = numbers.to_vec();
    answered.sort_by_key(|number| position_of(number));
    answered
}

/// The chunks the session that resumes on the cursor handed out with fragment `own` must
/// deliver, out of the fragment numbers `in_the_log` holds IN LOG ORDER.
///
/// The rule as the client holding that cursor sees it: a whole-log read handed it every
/// fragment the stream had numbered up to `own` and none numbered later, so the fragments
/// still to deliver are exactly the ones numbered after `own` — wherever the log holds them
/// — answered in fragment-number order.
fn resumes_with(in_the_log: &[String], own: &str) -> Vec<String> {
    let after = position_of(own);
    let left: Vec<String> = in_the_log
        .iter()
        .filter(|number| position_of(number) > after)
        .cloned()
        .collect();
    answered_in_number_order(&left)
}

/// The epoch instant every capture instant in this suite is laid out from.
const BASE_MILLIS: u64 = 1_761_000_000_000;

/// The two framing tags this suite reads (`GetMediaOutput$Payload`).
const FRAGMENT_NUMBER_TAG: &str = "AWS_KINESISVIDEO_FRAGMENT_NUMBER";
const CONTINUATION_TOKEN_TAG: &str = "AWS_KINESISVIDEO_CONTINUATION_TOKEN";

fn at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// The media bytes of the fragment stored under `number`: distinct per fragment, so a
/// payload that served the wrong chunk cannot pass.
fn chunk_bytes(number: usize) -> Vec<u8> {
    format!("fragment-{number:05}-media").into_bytes()
}

/// The slices [`split_payload`] takes, over media this suite built as owned buffers.
fn as_slices(media: &[Vec<u8>]) -> Vec<&[u8]> {
    media.iter().map(Vec::as_slice).collect()
}

/// `StartSelector` for a read of the whole log.
fn earliest() -> serde_json::Value {
    serde_json::json!({ "StartSelectorType": "EARLIEST" })
}

/// `StartSelector` for a read that resumes on `token`.
fn continuation(token: &str) -> serde_json::Value {
    serde_json::json!({
        "StartSelectorType": "CONTINUATION_TOKEN",
        "ContinuationToken": token,
    })
}

/// `StartSelector` for the SIBLING resumption cursor of the same intent: start with the
/// chunk after fragment `number`.
fn after_fragment(number: &str) -> serde_json::Value {
    serde_json::json!({
        "StartSelectorType": "FRAGMENT_NUMBER",
        "AfterFragmentNumber": number,
    })
}

/// One row: the capture instants (as milliseconds after [`BASE_MILLIS`]) the producer's
/// first session writes, and the ones a RECONNECTING session writes after a reader has been
/// handed a cursor for every chunk the first session left.
#[derive(Clone, Debug)]
struct Row {
    case: &'static str,
    first_session: &'static [u64],
    reconnected_session: &'static [u64],
}

/// The rows: the arriving capture instant lands at every place in the log order it can, over
/// logs of different lengths.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one chunk held, the reconnecting session captured earlier",
            first_session: &[10_000],
            reconnected_session: &[0],
        },
        Row {
            case: "one chunk held, the reconnecting session captured later",
            first_session: &[10_000],
            reconnected_session: &[20_000],
        },
        Row {
            case: "the arriving capture is older than every chunk held",
            first_session: &[10_000, 20_000, 30_000],
            reconnected_session: &[0],
        },
        Row {
            case: "the arriving capture lands between two chunks held",
            first_session: &[10_000, 20_000, 30_000],
            reconnected_session: &[25_000],
        },
        Row {
            case: "the arriving capture names the instant a held chunk already covers",
            first_session: &[10_000, 20_000, 30_000],
            reconnected_session: &[20_000],
        },
        Row {
            case: "the arriving capture lands at the end of the log",
            first_session: &[10_000, 20_000, 30_000],
            reconnected_session: &[40_000],
        },
        Row {
            case: "a reconnecting session at either end of the log",
            first_session: &[10_000, 20_000, 30_000],
            reconnected_session: &[5_000, 40_000],
        },
        Row {
            case: "five chunks held, two arriving captures inside and before them",
            first_session: &[10_000, 20_000, 30_000, 40_000, 50_000],
            reconnected_session: &[15_000, 0],
        },
    ]
}

/// Produce one fragment captured `offset` milliseconds after [`BASE_MILLIS`] to `stream`,
/// through the ingest plane's one write, and answer the fragment number it minted.
///
/// The SERVER timestamp follows the order the fragments were received in, whatever their
/// capture instants do: it is when this service accepted the fragment, which a reconnecting
/// session cannot move backwards.
fn produce(
    harness: &Harness,
    case: &str,
    stream: &str,
    arn: &str,
    number: usize,
    offset: u64,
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
                producer_timestamp: at(BASE_MILLIS + offset),
                server_timestamp: at(BASE_MILLIS + 1_000_000 + number as u64),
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

/// The fragment numbers a payload delivered, read out of each delivered chunk's own framing
/// element by scanning for it: nothing is assumed about WHICH chunks the payload carries, so
/// a payload that delivered the wrong ones is reported as the numbers it carried.
fn delivered_fragment_numbers(payload: &[u8]) -> Vec<String> {
    let mut delivered = Vec::new();
    for offset in 0..payload.len() {
        if !payload[offset..].starts_with(ID_TAGS) {
            continue;
        }
        if let Some((_, number)) = read_kvs_tags(&payload[offset..])
            .into_iter()
            .find(|(tag, _)| tag == FRAGMENT_NUMBER_TAG)
        {
            delivered.push(number);
        }
    }
    delivered
}

/// RULE: a continuation token resumes with the fragments the session it names has not been
/// handed, so a fragment a reconnecting producer's session had taken into the log BEHIND that
/// cursor is still delivered — the token channel skips no media the stream numbered after the
/// chunk that carried it, and answers exactly what the sibling FRAGMENT_NUMBER cursor of the
/// same intent answers.
#[tokio::test]
async fn a_cursor_resumes_with_every_fragment_an_out_of_order_ingest_added() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let harness = Harness::new();
        let name = format!("cursor-order-probe-{index}");
        let arn = harness.create_stream(&name).await;
        let addressing = serde_json::json!({ "StreamName": name });

        // The first session's media, written in capture order: the log it leaves is the
        // order that producer wrote it in. Each entry is (fragment number, capture offset).
        let mut captured: Vec<(usize, u64)> = Vec::new();
        for offset in row.first_session {
            let number = captured.len() + 1;
            produce(&harness, case, &name, &arn, number, *offset);
            captured.push((number, *offset));
        }

        // One read of the whole log: every chunk carries the token that resumes after it, so
        // the client holding that token has been handed every fragment numbered up to it.
        let first = harness.get_media(&addressing, earliest()).await;
        assert_eq!(
            status(&first),
            200,
            "case {case:?}: the first read expected HTTP 200, got {} ({})",
            status(&first),
            error_code(&first)
        );
        let held: Vec<Vec<u8>> = captured
            .iter()
            .map(|(number, _)| chunk_bytes(*number))
            .collect();
        let cursors: Vec<(String, String)> = split_payload(
            &format!("{case}: the first read"),
            first.body(),
            &as_slices(&held),
        )
        .iter()
        .map(|chunk| {
            (
                chunk.tag(FRAGMENT_NUMBER_TAG),
                chunk.tag(CONTINUATION_TOKEN_TAG),
            )
        })
        .collect();
        assert_eq!(
            cursors.len(),
            captured.len(),
            "case {case:?}: expected one cursor per held chunk, got {cursors:?}"
        );

        // The reconnecting session, whose capture instants may name instants the first
        // session already covered.
        for offset in row.reconnected_session {
            let number = captured.len() + 1;
            produce(&harness, case, &name, &arn, number, *offset);
            captured.push((number, *offset));
        }

        // The log as it must be now: ordered by capture instant, with the fragments of one
        // instant in the order they were received (a stable sort of the receive order).
        let mut log_order = captured.clone();
        log_order.sort_by_key(|(_, offset)| *offset);
        let in_the_log: Vec<String> = log_order
            .iter()
            .map(|(number, _)| issued_fragment_number(&arn, *number as u64))
            .collect();
        // And the order a payload answers that run in: by fragment number, which is the
        // order `GetMedia` documents for the stream it returns.
        let expected_order: Vec<String> = answered_in_number_order(&in_the_log);
        let whole = harness.get_media(&addressing, earliest()).await;
        assert_eq!(
            status(&whole),
            200,
            "case {case:?}: reading the whole log expected HTTP 200, got {} ({})",
            status(&whole),
            error_code(&whole)
        );
        let answered = delivered_fragment_numbers(whole.body());
        assert_eq!(
            answered, expected_order,
            "case {case:?}: expected the log answered in fragment-number order \
             {expected_order:?}, got {answered:?}"
        );

        // Every token the first read handed out resumes with the chunks its client has not
        // been handed: the fragments this stream numbered after the chunk that carried it,
        // from the lowest index the log holds one of them at.
        for (own_number, token) in &cursors {
            let expected = resumes_with(&in_the_log, own_number);
            let resumed = harness.get_media(&addressing, continuation(token)).await;
            assert_eq!(
                status(&resumed),
                200,
                "case {case:?}: resuming after fragment {own_number} expected HTTP 200, \
                 got {} ({})",
                status(&resumed),
                error_code(&resumed)
            );
            let answered = delivered_fragment_numbers(resumed.body());
            assert_eq!(
                answered, expected,
                "case {case:?}: the cursor handed out with fragment {own_number} must resume \
                 with {expected:?} from the log {in_the_log:?}, got {answered:?}"
            );
            // The invariant the cursor exists for: no fragment the stream numbered after the
            // chunk that carried the token is left out, wherever the log holds it.
            for number in &in_the_log {
                if position_of(number) > position_of(own_number) {
                    assert!(
                        answered.contains(number),
                        "case {case:?}: resuming after fragment {own_number} skipped fragment \
                         {number}, which this stream numbered later; it answered {answered:?}"
                    );
                }
            }
            // And the two resumption cursors of this one handler agree: the same intent
            // expressed over the stream's numbering answers the same chunks.
            let sibling = harness
                .get_media(&addressing, after_fragment(own_number))
                .await;
            assert_eq!(
                status(&sibling),
                200,
                "case {case:?}: reading after fragment {own_number} expected HTTP 200, \
                 got {} ({})",
                status(&sibling),
                error_code(&sibling)
            );
            let by_number = delivered_fragment_numbers(sibling.body());
            assert_eq!(
                by_number, answered,
                "case {case:?}: the token handed out with fragment {own_number} must answer \
                 what AfterFragmentNumber={own_number} answers ({answered:?}), got {by_number:?}"
            );
            // And the media bytes delivered are those fragments' own, in that order: the
            // framing alone would not catch a chunk served under another's number.
            let media: Vec<Vec<u8>> = expected
                .iter()
                .map(|number| {
                    chunk_bytes(usize::try_from(position_of(number)).unwrap_or_default())
                })
                .collect();
            split_payload(
                &format!("{case}: resume after fragment {own_number}"),
                resumed.body(),
                &as_slices(&media),
            );
        }
    }
}

/// RULE (the same one, where the log is also EVICTING): a log at its per-stream ceiling
/// drops a fragment to make room for the arriving one, and a cursor the reader already holds
/// still resumes with every fragment the log holds that the stream numbered after the chunk
/// which carried it — the arriving fragment carries a later number wherever the capture order
/// puts it, and the evicted one is simply no longer there to deliver.
#[tokio::test]
async fn a_cursor_survives_an_out_of_order_ingest_at_the_log_ceiling() {
    let ceiling = media::state::MAX_STORED_FRAGMENTS_PER_STREAM;
    let case = "a log at its ceiling takes a capture older than all of it";
    let harness = Harness::new();
    let name = "cursor-ceiling-probe";
    let arn = harness.create_stream(name).await;
    let addressing = serde_json::json!({ "StreamName": name });

    // Fill the log exactly to its ceiling, leaving room BEFORE the first capture instant.
    for number in 1..=ceiling {
        produce(&harness, case, name, &arn, number, 1_000 * number as u64);
    }

    // One cursor per chunk the log holds, handed out before anything moves.
    let first = harness.get_media(&addressing, earliest()).await;
    assert_eq!(
        status(&first),
        200,
        "case {case:?}: the first read expected HTTP 200, got {} ({})",
        status(&first),
        error_code(&first)
    );
    let held: Vec<Vec<u8>> = (1..=ceiling).map(chunk_bytes).collect();
    let cursors: Vec<String> = split_payload(
        &format!("{case}: the first read"),
        first.body(),
        &as_slices(&held),
    )
    .iter()
    .map(|chunk| chunk.tag(CONTINUATION_TOKEN_TAG))
    .collect();
    assert_eq!(
        cursors.len(),
        ceiling,
        "case {case:?}: expected one cursor per held chunk, got {}",
        cursors.len()
    );

    // A fragment captured before every one held: it is taken at the oldest end, and the log
    // is already full, so the fragment behind it is what the ceiling evicts.
    let arriving = ceiling + 1;
    produce(&harness, case, name, &arn, arriving, 0);

    let order: Vec<String> = {
        let state = media::state::service_state(&*harness.engine).expect("the media store");
        let store = state.lock();
        store
            .log_by_arn(&arn)
            .map(|log| {
                log.fragments
                    .iter()
                    .map(|fragment| fragment.fragment_number.clone())
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut expected_order: Vec<String> = vec![issued_fragment_number(&arn, arriving as u64)];
    expected_order.extend((2..=ceiling).map(|number| issued_fragment_number(&arn, number as u64)));
    assert!(
        order == expected_order,
        "case {case:?}: expected the arriving fragment at the oldest end and the fragment \
         behind it evicted ({} fragment(s) starting {:?}), got {} starting {:?}",
        expected_order.len(),
        &expected_order[..expected_order.len().min(4)],
        order.len(),
        &order[..order.len().min(4)]
    );

    // Which cursor is resumed: the one handed out with the chunk the eviction took, one in
    // the middle of the log, and the one handed out with the last chunk — which sat at the
    // end of the log, where a session that delivered everything stops, until the arriving
    // fragment landed behind it.
    for cursor_at in [0, ceiling / 2, ceiling - 1] {
        // The chunk that carried this cursor, hence the numbering its client had been
        // handed: the first read answered the log in fragment-number order.
        let own = issued_fragment_number(&arn, cursor_at as u64 + 1);
        let expected = resumes_with(&order, &own);
        let token = cursors
            .get(cursor_at)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the read handed out cursor {cursor_at}"));
        let resumed = harness.get_media(&addressing, continuation(&token)).await;
        assert_eq!(
            status(&resumed),
            200,
            "case {case:?}: resuming on cursor {cursor_at} expected HTTP 200, got {} ({})",
            status(&resumed),
            error_code(&resumed)
        );
        let answered = delivered_fragment_numbers(resumed.body());
        assert!(
            answered == expected,
            "case {case:?}: the cursor handed out with chunk {own} must resume with \
             {} fragment(s) starting {:?}, got {} starting {:?}",
            expected.len(),
            &expected[..expected.len().min(4)],
            answered.len(),
            &answered[..answered.len().min(4)]
        );
        // The invariant: the fragment the reconnecting session added is media no read of
        // this cursor chain had handed over, so it reaches the client holding it.
        assert!(
            answered.contains(&issued_fragment_number(&arn, arriving as u64)),
            "case {case:?}: the cursor handed out with chunk {own} must hand over fragment \
             {arriving}, which arrived after it; it answered {} fragment(s) starting {:?}",
            answered.len(),
            &answered[..answered.len().min(4)]
        );
    }
}
