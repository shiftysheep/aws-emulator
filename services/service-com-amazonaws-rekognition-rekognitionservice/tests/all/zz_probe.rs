// SPDX-License-Identifier: CC0-1.0

//! `DetectText` over a PHOTOGRAPH — a frame that renders no text — end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: RekognitionService.DetectText`), dispatched
//! through the same [`MultiServiceRouter`] the production emulator mounts.
//!
//! THE RULE UNDER TEST: `DetectText` "detects text in the input image and converts it into
//! machine-readable text" and "returns text in an array of `TextDetection` elements", each of
//! which "provides information about a single word or line of text that was detected in the
//! image" (`smithy_query(query="operation",operation="DetectText")`). What is detected is read
//! off the image's own pixels, so only text the frame really renders is reported: a frame whose
//! ink is a PICTURE's — the dark part of what it shows, which no letterform drew — renders no
//! word and no line, and `TextDetections` is the empty list for it. The list has no minimum
//! (`TextDetectionList`), so the empty one is the answer, beside the `TextModelVersion` every
//! answer about a frame this detector went over names.
//!
//! What makes this suite necessary beside
//! [`crate::detect_text_in_a_submitted_image`], which reads drawn portraits and even fields: a
//! photograph carries plenty of INK. Lit ground, a garment, hair, the features of a face and the
//! grain of the film give marks of every size along rows of their own, and a recogniser's bank —
//! every printable character in a few dozen faces — holds a shape some of those marks come near.
//! Coming near is not evidence that a character was drawn, and reporting those marks says a
//! frame carries words that carries none: a client branching on whether the upload holds text
//! then branches the wrong way on every picture.
//!
//! The rows span what the rule generalises over: WHAT the frame holds (a photographed person,
//! two people, an empty frame, filled shapes standing where words would), the LIGHT it was taken
//! in, the GRAIN over it, its SIZE, and the FORMAT it was submitted in.
//!
//! Nothing here depends on the clock: this operation answers what it read at the instant it was
//! asked.
//!
//! TODO: this file belongs at `tests/all/detect_text_over_a_photograph.rs`, which is the suite it
//! is; it stands here only because the tooling that added it could create a file but not rename
//! one. Rename it on the next touch of this suite.

use embedded_graphics::mono_font::ascii;
use image::{GrayImage, ImageFormat, Luma};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The page of words, the harness, the dispatch helper, the reduced reply and the encoder come
// from the suites that already own them rather than being built a second time here.
use crate::detect_text_reads_a_page_of_words::drawn_page;
use crate::face_collections::{bytes_image, call, Reply};
use crate::face_detection::{encode, harness_with_object_store};
use crate::photographic_enrolment::{Photograph, Subject};

/// The operation under test.
const OPERATION: &str = "DetectText";

/// The tones a frame of FILLED SHAPES is drawn in: a light ground and solid ink.
const PAPER: u8 = 235;
const SHAPE: u8 = 30;

/// Two FILLED SHAPES side by side, each `aspect` times as wide as it is tall, standing where the
/// words of a line would: solid ink, and no stroke of any letterform.
fn filled_shapes(width: u32, height: u32, aspect: f32) -> GrayImage {
    let mut drawn = GrayImage::from_pixel(width, height, Luma([PAPER]));
    let tall = 0.1 * height as f32;
    let wide = tall * aspect;
    for centre in [
        0.44 * width as f32 - wide / 2.0,
        0.56 * width as f32 + wide / 2.0,
    ] {
        let (x0, y0) = (centre - wide / 2.0, 0.41 * height as f32 - tall / 2.0);
        for y in y0 as u32..(y0 + tall) as u32 {
            for x in x0 as u32..(x0 + wide) as u32 {
                drawn.put_pixel(x.min(width - 1), y.min(height - 1), Luma([SHAPE]));
            }
        }
    }
    drawn
}

/// One `DetectText` call on the inline bytes of `frame`.
async fn detect_text_in(router: &MultiServiceRouter, frame: &[u8]) -> Reply {
    call(router, OPERATION, json!({ "Image": bytes_image(frame) })).await
}

/// RULE: a frame that renders no text is answered 200 with the EMPTY `TextDetections`, and with
/// the detector that went over it named either way.
#[tokio::test]
async fn a_frame_that_renders_no_text_reports_no_text_detection() {
    let router = harness_with_object_store();

    // The photographs: one person, two people, nobody, under several lights and grains and on
    // two frame sizes. Each is drawn by the generator the enrolment suite already owns.
    let photographs: Vec<(&str, Photograph)> = vec![
        ("a head-and-shoulders portrait", Photograph::portrait()),
        ("the same under heavy grain", Photograph::portrait().with_grain(16)),
        ("the same with no grain at all", Photograph::portrait().with_grain(0)),
        (
            "the same in a bright light",
            Photograph::portrait().with_light(200, 230, 170),
        ),
        (
            "the same in a dim light",
            Photograph::portrait().with_light(40, 70, 120),
        ),
        (
            "two people on a larger frame",
            Photograph::portrait()
                .with_size(640, 480)
                .with_subjects(vec![
                    Subject::new(220.0, 200.0, 70.0),
                    Subject::new(430.0, 210.0, 60.0),
                ]),
        ),
        (
            "one person on a larger frame",
            Photograph::portrait()
                .with_size(640, 480)
                .with_subjects(vec![Subject::new(320.0, 200.0, 90.0)]),
        ),
        (
            "a frame with nobody in it",
            Photograph::portrait().with_subjects(Vec::new()),
        ),
    ];

    let mut rows: Vec<(String, Vec<u8>)> = Vec::new();
    for (case, photograph) in photographs {
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            rows.push((format!("{case} as {format:?}"), photograph.bytes(format)));
        }
    }
    // And frames of filled shapes, at the proportions a character of a line could stand at.
    for aspect in [0.6f32, 1.0, 1.6] {
        rows.push((
            format!("two filled shapes {aspect} times as wide as tall"),
            encode(&filled_shapes(640, 480, aspect), ImageFormat::Png),
        ));
    }

    for (case, frame) in rows {
        let reply = detect_text_in(&router, &frame).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: an image this operation reads is answered, got {} with {:?}",
            reply.status, reply.body
        );
        let detections = reply.list("TextDetections");
        assert!(
            detections.is_empty(),
            "case {case:?}: a frame rendering no text reports no word and no line, got \
             {detections:?}"
        );
        let version = reply.string("TextModelVersion");
        assert!(
            version.is_some_and(|version| !version.is_empty()),
            "case {case:?}: a frame this detector went over names the detector, got {:?}",
            reply.body
        );
    }
}

/// RULE, the other half: what suppresses a picture's ink does not suppress a frame's own text.
///
/// The same operation over a frame that really does RENDER words reports them, so the rule above
/// is about what the ink IS and not about reporting less: every detection is a line or a word,
/// each carrying the text read off the frame and the geometry it was read at.
#[tokio::test]
async fn a_frame_that_renders_words_still_reports_them() {
    let router = harness_with_object_store();

    for (case, larger) in [("set small", 4u32), ("set large", 7)] {
        let frame = encode(
            &drawn_page(&["SIMPARITY LEDGER"], &ascii::FONT_7X13, larger),
            ImageFormat::Png,
        );
        let reply = detect_text_in(&router, &frame).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: a frame of words is answered, got {} with {:?}",
            reply.status, reply.body
        );
        let detections = reply.list("TextDetections");
        assert!(
            !detections.is_empty(),
            "case {case:?}: a frame rendering words reports them, got {:?}",
            reply.body
        );
        let lines: Vec<&Value> = detections
            .iter()
            .filter(|detection| detection.get("Type").and_then(Value::as_str) == Some("LINE"))
            .collect();
        assert!(
            !lines.is_empty(),
            "case {case:?}: the words of a frame are reported as a line of them too, got \
             {detections:?}"
        );
        for detection in &detections {
            let text = detection.get("DetectedText").and_then(Value::as_str);
            assert!(
                text.is_some_and(|text| !text.trim().is_empty()),
                "case {case:?}: every detection spells what was read, got {detection:?}"
            );
            assert!(
                detection
                    .get("Geometry")
                    .and_then(|geometry| geometry.get("BoundingBox"))
                    .is_some(),
                "case {case:?}: every detection is reported where its ink was measured, got \
                 {detection:?}"
            );
        }
    }
}
