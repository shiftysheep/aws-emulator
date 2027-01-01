// SPDX-License-Identifier: CC0-1.0

//! A Converse-API attachment carried by REFERENCE, end to end over HTTP, with Amazon S3
//! mounted beside this service on one engine — the way the assembled emulator runs them.
//!
//! Three rules are asserted here, each over a SET of inputs rather than over the one
//! request that showed them:
//!
//! * a content block whose source is an `s3Location` is served from the bytes that
//!   location addresses, so the turn it earns — its answer, its stop reason and the input
//!   tokens it is billed — is the very turn the same bytes supplied INLINE earn, whichever
//!   kind of attachment carries them, and `CountTokens` publishes that same count;
//! * a location this account cannot read is refused `400 ValidationException` before any
//!   turn is produced, however the location fails to resolve;
//! * a message carries a BOUNDED number of attachments of each kind, so a content list
//!   past the published limit is refused rather than served.

use serde_json::{json, Value};
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bedrock_runtime_inference::{post_json, Call};
use crate::inference_input_limits::{create_bucket, emulator_with_object_store, s3_call};

/// A model the Converse API serves and this plane counts tokens for, which every row
/// below is invoked against: the count a turn is billed and the count `CountTokens`
/// publishes are asserted to agree, so one model has to be served by both.
const MODEL_ID: &str = "anthropic.claude-3-sonnet-20240229-v1:0";

/// The bucket every attachment below is read out of.
const BUCKET: &str = "bedrock-attachments";

/// The prompt a turn carrying an attachment is asked, which is the same for every row so
/// the only difference between two rows is the attachment itself.
const PROMPT: &str = "What does the attachment say?";

/// Base64 of `bytes`, the JSON encoding of a Smithy blob member, with the codec the wire
/// protocol itself uses.
fn base64(bytes: &[u8]) -> String {
    aws_smithy_types::base64::encode(bytes)
}

/// A real PNG header of `width` by `height`: the signature the format publishes and the
/// `IHDR` chunk that states the geometry, which is what an image's published token cost is
/// a function of. Written as the bytes of the format so the suite depends on no encoder.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
    bytes.extend_from_slice(&[0, 0, 0, 0]);
    bytes
}

/// Write `body` to `key` through Amazon S3's own `PutObject`, the way a caller puts the
/// attachment in place before it points a request at it.
async fn put_object(router: &MultiServiceRouter, key: &str, body: &[u8]) {
    let answer = s3_call(router, "PUT", &format!("/{BUCKET}/{key}"), body).await;
    assert!(
        (200..300).contains(&answer.status),
        "the attachment {key:?} must be written, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
}

/// One Converse call carrying `blocks` as the one user turn's content.
async fn converse(router: &MultiServiceRouter, blocks: Value) -> Call {
    post_json(
        router,
        &format!("/model/{MODEL_ID}/converse"),
        &json!({"messages": [{"role": "user", "content": blocks}]}),
    )
    .await
}

/// `CountTokens` over the same Converse-shaped input.
async fn counted(router: &MultiServiceRouter, blocks: Value) -> i64 {
    let call = post_json(
        router,
        &format!("/model/{MODEL_ID}/count-tokens"),
        &json!({"input": {"converse": {"messages": [{"role": "user", "content": blocks}]}}}),
    )
    .await;
    assert_eq!(
        call.status,
        200,
        "CountTokens must answer the same input, got {} / {}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    call.json()["inputTokens"]
        .as_i64()
        .expect("inputTokens is a modelled integer")
}

/// The assistant text one answer carries, joined over its content blocks.
fn said(call: &Call) -> String {
    call.json()["output"]["message"]["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block["text"].as_str())
                .collect::<Vec<&str>>()
                .join("")
        })
        .unwrap_or_default()
}

/// The `message` an error response states.
fn message_of(call: &Call) -> String {
    call.json()["message"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One attachment the rule is asserted over: the object written for it, and the content
/// block that carries it inline and the one that carries it by reference.
struct AttachmentRow {
    case: &'static str,
    key: &'static str,
    body: Vec<u8>,
    /// The content block carrying `body` inline, as a template with the source filled in.
    inline: Value,
    located: Value,
    /// The text the attachment HOLDS that only it holds, which a turn handed it reports;
    /// `None` for an attachment that holds no text at all.
    holds: Option<&'static str>,
}

/// The attachment table: the rows differ along the KIND of attachment (a document, an
/// image), along the document format carrying the text (plain text, Markdown, comma
/// separated values — each a different entry of `DocumentFormat`) and along the geometry
/// of the picture, so the rule is asserted over every carrier of a located payload this
/// service reads rather than over the one the report showed.
fn attachment_rows() -> Vec<AttachmentRow> {
    let document = |format: &str, name: &str, source: Value| {
        json!({"document": {"format": format, "name": name, "source": source}})
    };
    let image = |source: Value| json!({"image": {"format": "png", "source": source}});
    vec![
        AttachmentRow {
            case: "a plain-text document",
            key: "notes/ledger.txt",
            body: b"The ledger balances. Tracking code: TK-4F21A9.".to_vec(),
            inline: document(
                "txt",
                "ledger",
                json!({"bytes": base64(b"The ledger balances. Tracking code: TK-4F21A9.")}),
            ),
            located: document(
                "txt",
                "ledger",
                json!({"s3Location": {"uri": format!("s3://{BUCKET}/notes/ledger.txt")}}),
            ),
            holds: Some("TK-4F21A9"),
        },
        AttachmentRow {
            case: "a Markdown document of several lines",
            key: "notes/release.md",
            body: b"# Release\n\n- code: TK-77C3B0\n- shipped\n".to_vec(),
            inline: document(
                "md",
                "release notes",
                json!({"bytes": base64(b"# Release\n\n- code: TK-77C3B0\n- shipped\n")}),
            ),
            located: document(
                "md",
                "release notes",
                json!({"s3Location": {"uri": format!("s3://{BUCKET}/notes/release.md")}}),
            ),
            holds: Some("TK-77C3B0"),
        },
        AttachmentRow {
            case: "a comma-separated document",
            key: "rows/shelves.csv",
            body: b"shelf,boxes\n1,3\nlabel,BL-91D2EE-A\n".to_vec(),
            inline: document(
                "csv",
                "shelves",
                json!({"bytes": base64(b"shelf,boxes\n1,3\nlabel,BL-91D2EE-A\n")}),
            ),
            located: document(
                "csv",
                "shelves",
                json!({"s3Location": {"uri": format!("s3://{BUCKET}/rows/shelves.csv")}}),
            ),
            holds: Some("BL-91D2EE-A"),
        },
        AttachmentRow {
            case: "a small picture",
            key: "pictures/small.png",
            body: png(4, 4),
            inline: image(json!({"bytes": base64(&png(4, 4))})),
            located: image(json!({"s3Location": {"uri": format!("s3://{BUCKET}/pictures/small.png")}})),
            holds: None,
        },
        AttachmentRow {
            case: "a picture of many tokens",
            key: "pictures/large.png",
            body: png(1200, 900),
            inline: image(json!({"bytes": base64(&png(1200, 900))})),
            located: image(json!({"s3Location": {"uri": format!("s3://{BUCKET}/pictures/large.png")}})),
            holds: None,
        },
    ]
}

/// RULE: an attachment carried by reference is served from the bytes its location
/// addresses, so the turn it earns is the one the same bytes supplied inline earn — the
/// same answer, the same stop reason and the same input tokens, which `CountTokens`
/// publishes too — and a turn handed a document reports the text that document holds.
#[tokio::test]
async fn a_located_attachment_is_served_as_the_same_bytes_supplied_inline() {
    let router = emulator_with_object_store();
    create_bucket(&router, BUCKET).await;

    // What the bare prompt costs, so an attachment's own contribution is the difference.
    let bare = json!([{"text": PROMPT}]);
    let bare_call = converse(&router, bare.clone()).await;
    let bare_tokens = bare_call.json()["usage"]["inputTokens"]
        .as_i64()
        .expect("inputTokens is a modelled integer");

    for row in attachment_rows() {
        let case = row.case;
        put_object(&router, row.key, &row.body).await;

        let inline = converse(&router, json!([{"text": PROMPT}, row.inline.clone()])).await;
        let located = converse(&router, json!([{"text": PROMPT}, row.located.clone()])).await;
        for (form, call) in [("inline", &inline), ("located", &located)] {
            assert_eq!(
                call.status,
                200,
                "case {case:?} / {form}: expected the turn to be served, got {} / {}",
                call.status,
                String::from_utf8_lossy(&call.body)
            );
        }
        assert_eq!(
            (said(&located), located.json()["usage"].clone(), located.json()["stopReason"].clone()),
            (said(&inline), inline.json()["usage"].clone(), inline.json()["stopReason"].clone()),
            "case {case:?}: expected the located attachment to earn the inline turn, got \
             {} against {}",
            located.json(),
            inline.json()
        );

        let billed = located.json()["usage"]["inputTokens"]
            .as_i64()
            .expect("inputTokens is a modelled integer");
        assert!(
            billed > bare_tokens,
            "case {case:?}: expected the attachment to be billed over the bare prompt's \
             {bare_tokens}, got {billed}"
        );
        let published = counted(&router, json!([{"text": PROMPT}, row.located.clone()])).await;
        assert_eq!(
            published, billed,
            "case {case:?}: expected CountTokens to publish the count the turn is billed \
             ({billed}), got {published}"
        );

        if let Some(holds) = row.holds {
            let answered = said(&located);
            assert!(
                answered.contains(holds),
                "case {case:?}: expected the answer to report {holds:?}, which only the \
                 attachment holds, got {answered:?}"
            );
            assert_eq!(
                located.json()["stopReason"].as_str(),
                Some("end_turn"),
                "case {case:?}: expected a turn that reported the attachment to have \
                 finished, got {}",
                located.json()
            );
        }
    }

    // A bigger picture is read as more of the model's input than a smaller one, which is
    // what makes the count the picture's own rather than a flat charge per block.
    let small = converse(
        &router,
        json!([{"text": PROMPT}, {"image": {"format": "png", "source": {"s3Location": {"uri": format!("s3://{BUCKET}/pictures/small.png")}}}}]),
    )
    .await;
    let large = converse(
        &router,
        json!([{"text": PROMPT}, {"image": {"format": "png", "source": {"s3Location": {"uri": format!("s3://{BUCKET}/pictures/large.png")}}}}]),
    )
    .await;
    assert!(
        large.json()["usage"]["inputTokens"].as_i64() > small.json()["usage"]["inputTokens"].as_i64(),
        "case \"two pictures of different geometry\": expected the larger picture to be \
         billed more, got {} against {}",
        large.json()["usage"],
        small.json()["usage"]
    );
}

/// One location that resolves to nothing, and the kind of block carrying it.
struct UnreadableRow {
    case: &'static str,
    block: Value,
}

/// The unreadable table: the rows differ along HOW the location fails to resolve — a key
/// that was never written, a bucket this account never created, a URI naming no object at
/// all — and along which kind of block carries it, because the same answer is owed
/// wherever the model would have read nothing.
fn unreadable_rows() -> Vec<UnreadableRow> {
    let document = |uri: String| {
        json!({"document": {"format": "txt", "name": "missing", "source": {"s3Location": {"uri": uri}}}})
    };
    vec![
        UnreadableRow {
            case: "a document key that was never written",
            block: document(format!("s3://{BUCKET}/notes/never-written.txt")),
        },
        UnreadableRow {
            case: "a bucket this account never created",
            block: document("s3://bedrock-no-such-bucket/notes/ledger.txt".to_string()),
        },
        UnreadableRow {
            case: "a URI naming a bucket and no object",
            block: document(format!("s3://{BUCKET}")),
        },
        UnreadableRow {
            case: "an image key that was never written",
            block: json!({"image": {"format": "png", "source": {"s3Location": {"uri": format!("s3://{BUCKET}/pictures/never-written.png")}}}}),
        },
        UnreadableRow {
            case: "a video key that was never written",
            block: json!({"video": {"format": "mp4", "source": {"s3Location": {"uri": format!("s3://{BUCKET}/clips/never-written.mp4")}}}}),
        },
    ]
}

/// RULE: a located source this account cannot read refuses the request `400
/// ValidationException` before any turn is produced, however the location fails to
/// resolve — and the same request against an object that IS there is served.
#[tokio::test]
async fn a_located_source_that_cannot_be_read_is_refused() {
    let router = emulator_with_object_store();
    create_bucket(&router, BUCKET).await;
    put_object(&router, "notes/ledger.txt", b"The ledger balances.").await;

    for row in unreadable_rows() {
        let case = row.case;
        for surface in ["converse", "converse-stream"] {
            let call = post_json(
                &router,
                &format!("/model/{MODEL_ID}/{surface}"),
                &json!({"messages": [{"role": "user", "content": [{"text": PROMPT}, row.block.clone()]}]}),
            )
            .await;
            assert_eq!(
                call.status,
                400,
                "case {case:?} / {surface}: expected 400, got {} / {}",
                call.status,
                String::from_utf8_lossy(&call.body)
            );
            assert_eq!(
                call.error_code(),
                "ValidationException",
                "case {case:?} / {surface}: expected ValidationException, got {:?}",
                call.error_code()
            );
            let stated = message_of(&call);
            assert_eq!(
                stated,
                state::s3_content_source::UNREADABLE_S3_SOURCE_MESSAGE,
                "case {case:?} / {surface}: expected the refusal sentence, got {stated:?}"
            );
            assert!(
                call.json()["output"].is_null(),
                "case {case:?} / {surface}: expected no turn beside the refusal, got {}",
                call.json()
            );
        }
        // The count published for the same input is refused for the same reason: it is
        // the count the refused turn would have been billed.
        let counting = post_json(
            &router,
            &format!("/model/{MODEL_ID}/count-tokens"),
            &json!({"input": {"converse": {"messages": [
                {"role": "user", "content": [{"text": PROMPT}, row.block.clone()]}
            ]}}}),
        )
        .await;
        assert_eq!(
            (counting.status, message_of(&counting)),
            (
                400,
                state::s3_content_source::UNREADABLE_S3_SOURCE_MESSAGE.to_string()
            ),
            "case {case:?} / count-tokens: expected the same refusal, got {} / {}",
            counting.status,
            String::from_utf8_lossy(&counting.body)
        );
    }

    // The control: the very same request against an object that IS there is served.
    let served = converse(
        &router,
        json!([
            {"text": PROMPT},
            {"document": {"format": "txt", "name": "ledger", "source": {"s3Location": {"uri": format!("s3://{BUCKET}/notes/ledger.txt")}}}},
        ]),
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "case \"a key that was written\": expected the turn to be served, got {} / {}",
        served.status,
        String::from_utf8_lossy(&served.body)
    );
}

/// RULE: a message carries at most the published number of attachments of each kind, so a
/// content list one past the limit is refused `400 ValidationException` stating that
/// limit while one AT the limit is served — whichever form the attachments are carried in.
#[tokio::test]
async fn a_message_carries_a_bounded_number_of_attachments_of_each_kind() {
    let router = emulator_with_object_store();
    create_bucket(&router, BUCKET).await;
    put_object(&router, "notes/ledger.txt", b"The ledger balances.").await;
    put_object(&router, "pictures/small.png", &png(4, 4)).await;

    let located_document = json!({"document": {
        "format": "txt",
        "name": "ledger",
        "source": {"s3Location": {"uri": format!("s3://{BUCKET}/notes/ledger.txt")}},
    }});
    let inline_document = json!({"document": {
        "format": "txt",
        "name": "ledger",
        "source": {"bytes": base64(b"The ledger balances.")},
    }});
    let located_image = json!({"image": {
        "format": "png",
        "source": {"s3Location": {"uri": format!("s3://{BUCKET}/pictures/small.png")}},
    }});

    // The rows differ along the kind bounded, along the limit itself, and along whether
    // the attachments are carried inline or by reference — a block refers to the same
    // attachment either way, so it counts either way.
    let limits: Vec<(&str, usize, &str, &Value)> = vec![
        (
            "documents carried by reference",
            state::conversation_turns::MAX_DOCUMENTS_PER_MESSAGE,
            state::conversation_turns::TOO_MANY_DOCUMENTS_MESSAGE,
            &located_document,
        ),
        (
            "documents carried inline",
            state::conversation_turns::MAX_DOCUMENTS_PER_MESSAGE,
            state::conversation_turns::TOO_MANY_DOCUMENTS_MESSAGE,
            &inline_document,
        ),
        (
            "images carried by reference",
            state::conversation_turns::MAX_IMAGES_PER_MESSAGE,
            state::conversation_turns::TOO_MANY_IMAGES_MESSAGE,
            &located_image,
        ),
    ];
    for (case, limit, expected, block) in limits {
        for (size, count, refused) in [
            ("at the limit", limit, false),
            ("one past the limit", limit + 1, true),
        ] {
            let mut blocks = vec![json!({"text": PROMPT})];
            blocks.extend(std::iter::repeat_n(block.clone(), count));
            let call = converse(&router, Value::Array(blocks)).await;
            if !refused {
                assert_eq!(
                    call.status,
                    200,
                    "case {case:?} / {size}: expected {count} to be served, got {} / {}",
                    call.status,
                    String::from_utf8_lossy(&call.body)
                );
                continue;
            }
            assert_eq!(
                call.status,
                400,
                "case {case:?} / {size}: expected {count} to be refused, got {} / {}",
                call.status,
                String::from_utf8_lossy(&call.body)
            );
            assert_eq!(
                call.error_code(),
                "ValidationException",
                "case {case:?} / {size}: expected ValidationException, got {:?}",
                call.error_code()
            );
            let stated = message_of(&call);
            assert_eq!(
                stated, expected,
                "case {case:?} / {size}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
