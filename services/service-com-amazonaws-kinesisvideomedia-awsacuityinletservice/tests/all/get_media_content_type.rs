// SPDX-License-Identifier: CC0-1.0

//! What `GetMedia$ContentType` describes: the CONTAINER the read hands back.
//!
//! The rule under test: `GetMedia` answers the content type of the chunk stream it
//! returns — Kinesis Video Streams stores producer fragments as Matroska and serves them
//! as `video/webm` — for every stream, whatever media type the stream is configured with.
//! A stream's `MediaType` names the codecs a producer writes INSIDE those fragments, it is
//! held by the Kinesis Video Streams control plane, and it is reported where the model
//! binds it: on that plane's own read (`DescribeStream$StreamInfo$MediaType`). It may name
//! several codecs at once, so it is no content type of a single returned stream.
//!
//! The table spans the configured media types: a stream created without one, the two
//! values the control plane's model documents as valid examples, an audio-only one and a
//! second video codec — and, for each, a stream with no media at all and a stream with a
//! log, read from either end of it. A second case changes a stream's media type through
//! `UpdateStream` and reads again, since the configured value may change at any time while
//! what the read plane serves does not.

use bytes::Bytes;
use serde_json::json;

use crate::control_plane_stream_reads::{error_code, json as body_of, status, Harness};

/// The content type the Matroska chunk stream this service serves is reported with,
/// spelled out here rather than read from the crate, so a case pins the VALUE and not
/// whatever the crate currently holds.
const SERVED_CONTAINER: &str = "video/webm";

/// The media this suite produces: two chunks of different lengths and contents, so a read
/// that answered the wrong bytes cannot pass for one that answered these.
const MEDIA: &[&[u8]] = &[b"content-type-chunk-one", b"\x00\x01\xff-two"];

/// The configured media types the table spans. `video/h264` and `video/h264,audio/aac`
/// are the control plane model's own documented example values
/// (`smithy_query(query="doc", shape="CreateStreamInput", member="MediaType")`); the rest
/// are an audio-only type and a second video codec, neither of them a value the report
/// behind this suite cited. `None` is a stream created without the member, which the
/// model documents as the default.
const CONFIGURED_MEDIA_TYPES: &[Option<&str>] = &[
    None,
    Some("video/h264"),
    Some("video/h264,audio/aac"),
    Some("audio/aac"),
    Some("video/h265"),
];

fn content_type(response: &http::Response<Bytes>) -> String {
    response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// Create `name` through the control plane, with `media_type` when one is configured, and
/// answer the `StreamARN` it minted.
async fn create_stream(harness: &Harness, name: &str, media_type: Option<&str>) -> String {
    let mut request = serde_json::Map::new();
    request.insert("StreamName".to_string(), json!(name));
    request.insert("DataRetentionInHours".to_string(), json!(1));
    if let Some(media_type) = media_type {
        request.insert("MediaType".to_string(), json!(media_type));
    }
    let response = harness
        .call("/createStream", &serde_json::Value::Object(request))
        .await;
    assert_eq!(
        status(&response),
        200,
        "case \"create {name} as {media_type:?}\": expected HTTP 200, got {} ({})",
        status(&response),
        error_code(&response)
    );
    body_of(&response)
        .get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case \"create {name}\": CreateStream answered no StreamARN"))
        .to_string()
}

/// The `StreamInfo` the control plane reports for `name`.
async fn stream_info(harness: &Harness, name: &str) -> serde_json::Value {
    let response = harness
        .call("/describeStream", &json!({ "StreamName": name }))
        .await;
    assert_eq!(
        status(&response),
        200,
        "case \"describe {name}\": expected HTTP 200, got {} ({})",
        status(&response),
        error_code(&response)
    );
    body_of(&response)
        .get("StreamInfo")
        .cloned()
        .unwrap_or_else(|| panic!("case \"describe {name}\": no StreamInfo"))
}

/// The `MediaType` the control plane reports for `name`, absent for a stream created
/// without one.
async fn reported_media_type(harness: &Harness, name: &str) -> Option<String> {
    stream_info(harness, name)
        .await
        .get("MediaType")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

/// The `Content-Type` a `GetMedia` read of `name` answers, with the payload's emptiness
/// beside it, so a case can state what the read served as well as how it labelled it.
async fn read_media(harness: &Harness, name: &str, selector: &str) -> (u16, String, bool) {
    let response = harness
        .get_media(
            &json!({ "StreamName": name }),
            json!({ "StartSelectorType": selector }),
        )
        .await;
    (
        status(&response),
        content_type(&response),
        response.body().is_empty(),
    )
}

/// RULE: `GetMedia` reports the content type of the chunk stream it returns — the
/// Matroska container this service serves — for every stream, whatever `MediaType` the
/// control plane holds for it; that configured value is reported by the control plane's
/// own read instead.
#[tokio::test]
async fn get_media_reports_the_served_container_whatever_the_stream_is_configured_with() {
    let harness = Harness::new();

    for (index, configured) in CONFIGURED_MEDIA_TYPES.iter().enumerate() {
        let name = format!("probe-content-type-{index}");
        create_stream(&harness, &name, *configured).await;

        // The configured value is not lost: the control plane reports it where the model
        // binds it, which is where a consumer of the stream reads it.
        let reported = reported_media_type(&harness, &name).await;
        assert_eq!(
            reported.as_deref(),
            *configured,
            "case \"MediaType {configured:?}\": expected DescribeStream to report the \
             configured media type, got {reported:?}"
        );

        // Rows differ along whether the stream has a media log at all: a registered stream
        // nothing was produced to answers an empty payload, and still labels it.
        for (stage, produced) in [("no media", false), ("a log of media", true)] {
            if produced {
                harness.produce(Some(&name), None, MEDIA);
            }
            // Either end of the log: the whole of it, and its newest chunk alone.
            for selector in ["EARLIEST", "NOW"] {
                let case = format!("MediaType {configured:?} / {stage} / {selector}");
                let (status, content_type, empty) = read_media(&harness, &name, selector).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200, got {status}"
                );
                assert_eq!(
                    content_type, SERVED_CONTAINER,
                    "case {case:?}: expected {SERVED_CONTAINER:?}, got {content_type:?}"
                );
                assert_eq!(
                    empty, !produced,
                    "case {case:?}: expected {} payload, got {}",
                    if produced { "a served" } else { "an empty" },
                    if empty { "an empty one" } else { "a served one" }
                );
            }
        }
    }
}

/// RULE: the same one, over time — a stream's `MediaType` may be changed whenever the
/// control plane allows it, and what the read plane serves, and so the content type it
/// reports, does not follow it.
#[tokio::test]
async fn changing_the_configured_media_type_does_not_change_the_served_container() {
    let harness = Harness::new();
    let name = "probe-content-type-updated";
    create_stream(&harness, name, Some("video/h264")).await;
    harness.produce(Some(name), None, MEDIA);

    let (status_before, before, empty_before) = read_media(&harness, name, "EARLIEST").await;
    assert_eq!(
        status_before, 200,
        "case \"before the update\": expected HTTP 200, got {status_before}"
    );
    assert!(
        !empty_before,
        "case \"before the update\": expected the produced media, got an empty payload"
    );

    // `UpdateStream` writes the record's metadata, so it needs the stream ACTIVE — the
    // status the control plane's own clock owes it — and the version of the read it quotes.
    harness.wait_until_active(name).await;
    let version = stream_info(&harness, name)
        .await
        .get("Version")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    let updated = harness
        .call(
            "/updateStream",
            &json!({
                "StreamName": name,
                "CurrentVersion": version,
                "MediaType": "video/h265,audio/aac",
            }),
        )
        .await;
    assert_eq!(
        status(&updated),
        200,
        "case \"update the media type\": expected HTTP 200, got {} ({})",
        status(&updated),
        error_code(&updated)
    );
    let reported = reported_media_type(&harness, name).await;
    assert_eq!(
        reported.as_deref(),
        Some("video/h265,audio/aac"),
        "case \"update the media type\": expected the control plane to report the new \
         media type, got {reported:?}"
    );

    let (status_after, after, empty_after) = read_media(&harness, name, "EARLIEST").await;
    assert_eq!(
        status_after, 200,
        "case \"after the update\": expected HTTP 200, got {status_after}"
    );
    assert!(
        !empty_after,
        "case \"after the update\": expected the produced media, got an empty payload"
    );
    assert_eq!(
        after, before,
        "case \"after the update\": expected the content type to be unchanged at \
         {before:?}, got {after:?}"
    );
    assert_eq!(
        after, SERVED_CONTAINER,
        "case \"after the update\": expected {SERVED_CONTAINER:?}, got {after:?}"
    );
}
