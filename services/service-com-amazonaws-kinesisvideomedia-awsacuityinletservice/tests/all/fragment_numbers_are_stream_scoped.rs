// SPDX-License-Identifier: CC0-1.0

//! The fragment numbers a stream ISSUES, and what a read resumes with when it presents one
//! back.
//!
//! Two rules, one level above any single call:
//!
//! > 1. A fragment number is issued per STREAM: no two streams of one account are ever issued
//! >    the same number, so a number one stream issued names no fragment of another and a
//! >    `GetMedia` on that other stream is refused HTTP 400 `InvalidArgumentException`
//! >    ("Invalid checksum") rather than served another stream's media — while the same
//! >    number stays live on the stream that issued it.
//! > 2. A continuation token resumes STRICTLY AFTER the chunk it was handed out with: the
//! >    read presenting it is given exactly the fragments the stream numbered after that
//! >    chunk ("you can use this continuation token in your next request to get the next chunk
//! >    where the last request terminated"), so a consumer that checkpoints on the token and
//! >    resumes is never handed a chunk it has already processed, however much the stream has
//! >    advanced since.
//!
//! The first rule's rows span how many fragments each stream has issued and which of them is
//! presented (the first, the last, one in between), and the streams differ in name, in
//! creation order and in how much media they hold. The second's span how much media the
//! stream holds when the token is handed out, how much is ingested before it is presented
//! (none, one fragment, several) and WHICH chunk's token is resumed \u2014 every one the read
//! handed out, not just the last.

use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;

use crate::control_plane_stream_reads::{error_code, status, Harness};
use crate::get_media::{split_payload, CONTINUATION_TOKEN_TAG};
use crate::refusal_message_fidelity::message;

/// The framing tag every chunk states its own fragment number in
/// (`GetMediaOutput$Payload`).
const FRAGMENT_NUMBER_TAG: &str = "AWS_KINESISVIDEO_FRAGMENT_NUMBER";

/// The sentence a number that is a fragment number but not one of the addressed stream is
/// refused with, written out here rather than read off the handler's own constant.
const INVALID_CHECKSUM: &str = "Invalid checksum";

/// The media bytes of the fragment `at` of the stream `stream`: distinct per stream and per
/// fragment, so a payload that served another stream's chunk cannot pass.
fn chunk_bytes(stream: usize, at: usize) -> Vec<u8> {
    format!("stream-{stream:02}-fragment-{at:03}-media").into_bytes()
}

/// RULE 1: two streams of one account are never issued one fragment number, and a number one
/// of them issued is refused on another while still reading the stream that issued it.
#[tokio::test]
async fn one_streams_fragment_number_names_no_fragment_of_another() {
    let harness = Harness::new();

    // Three streams created in turn, holding different amounts of media: the rows below
    // present each stream's numbers against each of the others.
    let held: &[usize] = &[2, 1, 3];
    let mut streams: Vec<(String, String, Vec<String>)> = Vec::new();
    for (index, count) in held.iter().copied().enumerate() {
        let name = format!("stream-scoped-numbers-{index}");
        let arn = harness.create_stream(&name).await;
        let media: Vec<Vec<u8>> = (0..count).map(|at| chunk_bytes(index, at)).collect();
        let slices: Vec<&[u8]> = media.iter().map(Vec::as_slice).collect();
        let numbers = harness.produce(Some(&name), None, &slices);
        assert_eq!(
            numbers.len(),
            count,
            "setup {name:?}: every seeded chunk must be stored, got {numbers:?}"
        );
        streams.push((name, arn, numbers));
    }

    // No number any stream issued is a number any other issued.
    for (index, (name, _, numbers)) in streams.iter().enumerate() {
        for (other_index, (other_name, _, other_numbers)) in streams.iter().enumerate() {
            if other_index == index {
                continue;
            }
            for number in numbers {
                assert!(
                    !other_numbers.contains(number),
                    "case {name:?} against {other_name:?}: no two streams of one account may be \
                     issued one fragment number, and both were issued {number:?} \
                     ({numbers:?} / {other_numbers:?})"
                );
            }
        }
    }

    // And a number one stream issued names no fragment of another: the read is refused,
    // whichever identifier addressed the stream.
    for (index, (name, arn, _)) in streams.iter().enumerate() {
        for (other_index, (other_name, _, other_numbers)) in streams.iter().enumerate() {
            if other_index == index {
                continue;
            }
            for (at, number) in other_numbers.iter().enumerate() {
                for (addressing_case, addressing) in [
                    ("by name", serde_json::json!({ "StreamName": name })),
                    ("by ARN", serde_json::json!({ "StreamARN": arn })),
                ] {
                    let case = format!(
                        "{name:?} read after fragment {at} of {other_name:?}, addressed \
                         {addressing_case}"
                    );
                    let response = harness
                        .get_media(
                            &addressing,
                            serde_json::json!({
                                "StartSelectorType": "FRAGMENT_NUMBER",
                                "AfterFragmentNumber": number,
                            }),
                        )
                        .await;
                    assert_eq!(
                        status(&response),
                        400,
                        "case {case:?}: expected HTTP 400, got {} ({})",
                        status(&response),
                        error_code(&response)
                    );
                    assert_eq!(
                        error_code(&response),
                        "InvalidArgumentException",
                        "case {case:?}: expected InvalidArgumentException, got {:?}",
                        error_code(&response)
                    );
                    let answered = message(&response);
                    assert_eq!(
                        answered, INVALID_CHECKSUM,
                        "case {case:?}: expected {INVALID_CHECKSUM:?}, got {answered:?}"
                    );
                }
            }
        }
    }

    // The positive control: every number is still live on the stream that issued it — a read
    // after its last fragment is served (with nothing left to deliver), so the refusals above
    // are about WHICH stream issued the number and not about the number itself.
    for (index, (name, _, numbers)) in streams.iter().enumerate() {
        for (at, number) in numbers.iter().enumerate() {
            let case = format!("{name:?} read after its own fragment {at}");
            let response = harness
                .get_media(
                    &serde_json::json!({ "StreamName": name }),
                    serde_json::json!({
                        "StartSelectorType": "FRAGMENT_NUMBER",
                        "AfterFragmentNumber": number,
                    }),
                )
                .await;
            assert_eq!(
                status(&response),
                200,
                "case {case:?}: expected HTTP 200, got {} ({}) {:?}",
                status(&response),
                error_code(&response),
                message(&response)
            );
            let expected: Vec<Vec<u8>> = (at + 1..held[index]).map(|next| chunk_bytes(index, next)).collect();
            let slices: Vec<&[u8]> = expected.iter().map(Vec::as_slice).collect();
            let delivered: Vec<String> = split_payload(&case, response.body(), &slices)
                .iter()
                .map(|chunk| chunk.tag(FRAGMENT_NUMBER_TAG))
                .collect();
            assert_eq!(
                delivered,
                numbers[at + 1..].to_vec(),
                "case {case:?}: a read after a stream's own fragment serves the chunks it \
                 numbered after it, got {delivered:?}"
            );
        }
    }
}

/// One row: how much media the stream holds when the tokens are handed out, and how much is
/// ingested before each of them is presented back.
struct Resume {
    case: &'static str,
    delivered: usize,
    ingested_after: usize,
}

/// RULE 2: a continuation token resumes with exactly the fragments the stream numbered after
/// the chunk it was handed out with — none of them skipped, and nothing the session carrying
/// that chunk already delivered repeated — however much the stream advanced in between.
#[tokio::test]
async fn a_continuation_token_resumes_strictly_after_the_chunk_it_was_handed_out_with() {
    let rows = [
        Resume {
            case: "one chunk delivered, nothing ingested since",
            delivered: 1,
            ingested_after: 0,
        },
        Resume {
            case: "one chunk delivered, one ingested since",
            delivered: 1,
            ingested_after: 1,
        },
        Resume {
            case: "two chunks delivered, nothing ingested since",
            delivered: 2,
            ingested_after: 0,
        },
        Resume {
            case: "two chunks delivered, two ingested since",
            delivered: 2,
            ingested_after: 2,
        },
        Resume {
            case: "four chunks delivered, three ingested since",
            delivered: 4,
            ingested_after: 3,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let harness = Harness::new();
        let name = format!("resume-after-the-chunk-{index}");
        harness.create_stream(&name).await;
        let addressing = serde_json::json!({ "StreamName": name });

        // The media the first read delivers, and the media ingested after it.
        let early: Vec<Vec<u8>> = (0..row.delivered).map(|at| chunk_bytes(index, at)).collect();
        let early_slices: Vec<&[u8]> = early.iter().map(Vec::as_slice).collect();
        let early_numbers = harness.produce(Some(&name), None, &early_slices);

        let first = harness
            .get_media(
                &addressing,
                serde_json::json!({ "StartSelectorType": "EARLIEST" }),
            )
            .await;
        assert_eq!(
            status(&first),
            200,
            "case {case:?}: the first read expected HTTP 200, got {} ({})",
            status(&first),
            error_code(&first)
        );
        let handed: Vec<(String, String)> = split_payload(case, first.body(), &early_slices)
            .iter()
            .map(|chunk| {
                (
                    chunk.tag(FRAGMENT_NUMBER_TAG),
                    chunk.tag(CONTINUATION_TOKEN_TAG),
                )
            })
            .collect();
        assert_eq!(
            handed.len(),
            row.delivered,
            "case {case:?}: expected one cursor per delivered chunk, got {handed:?}"
        );

        // The stream advances: more media is produced after every token was handed out.
        let later: Vec<Vec<u8>> = (row.delivered..row.delivered + row.ingested_after)
            .map(|at| chunk_bytes(index, at))
            .collect();
        let later_slices: Vec<&[u8]> = later.iter().map(Vec::as_slice).collect();
        let later_numbers = harness.produce(Some(&name), None, &later_slices);

        // Every token the first read handed out, presented back: each resumes with the
        // fragments the stream numbered after the chunk that carried it, and with nothing
        // that chunk's own session had already delivered.
        let every_number: Vec<String> = early_numbers
            .iter()
            .chain(later_numbers.iter())
            .cloned()
            .collect();
        for (delivered_through, (own_number, token)) in handed.iter().enumerate() {
            let case = format!("{case}, resuming on the token of chunk {delivered_through}");
            let expected: Vec<String> = every_number[delivered_through + 1..].to_vec();
            let expected_media: Vec<&[u8]> = (delivered_through + 1
                ..row.delivered + row.ingested_after)
                .map(|at| {
                    if at < row.delivered {
                        early[at].as_slice()
                    } else {
                        later[at - row.delivered].as_slice()
                    }
                })
                .collect();
            let resumed = harness
                .get_media(
                    &addressing,
                    serde_json::json!({
                        "StartSelectorType": "CONTINUATION_TOKEN",
                        "ContinuationToken": token,
                    }),
                )
                .await;
            assert_eq!(
                status(&resumed),
                200,
                "case {case:?}: expected HTTP 200, got {} ({}) {:?}",
                status(&resumed),
                error_code(&resumed),
                message(&resumed)
            );
            let answered: Vec<String> = split_payload(&case, resumed.body(), &expected_media)
                .iter()
                .map(|chunk| chunk.tag(FRAGMENT_NUMBER_TAG))
                .collect();
            assert_eq!(
                answered, expected,
                "case {case:?}: the token handed out with fragment {own_number} must resume \
                 with exactly the fragments numbered after it {expected:?}, got {answered:?}"
            );
            assert!(
                !answered.contains(own_number),
                "case {case:?}: the chunk that carried the token was already delivered, so the \
                 resumed session must not carry fragment {own_number} again; it answered \
                 {answered:?}"
            );
            // Nothing the stream numbered after that chunk is skipped either, whichever end
            // of the stream it was numbered at.
            for number in &every_number {
                let after = media::state::fragment_position_in(number)
                    > media::state::fragment_position_in(own_number);
                assert_eq!(
                    answered.contains(number),
                    after,
                    "case {case:?}: fragment {number} was numbered {} fragment {own_number}, so \
                     the resumed session must {} it; it answered {answered:?}",
                    if after { "after" } else { "at or before" },
                    if after { "carry" } else { "leave out" }
                );
            }
        }
    }
}
