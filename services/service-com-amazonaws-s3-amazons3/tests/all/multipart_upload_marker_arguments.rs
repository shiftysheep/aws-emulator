// SPDX-License-Identifier: CC0-1.0

//! What a listing of a bucket's multipart uploads does with the `upload-id-marker` a request
//! states, end to end.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] owns, and the initiation and listing helpers
//! [`super::multipart_upload_listing`] owns), so what is pinned is the wire behaviour.
//!
//! Two rules, each asserted over a SET of markers rather than one request:
//!
//! 1. the element that says where the listing BEGAN reports the marker the listing APPLIED —
//!    "if key-marker is not specified, the upload-id-marker parameter is ignored"
//!    (`ListMultipartUploadsRequest$UploadIdMarker`), so a marker stated without the key that
//!    anchors it narrowed nothing and `UploadIdMarker` is empty, while one stated beside a
//!    key-marker is reported back. A client that resumes from an echoed marker the listing
//!    never applied restarts from a position no page of it ever began at;
//! 2. a marker the listing DOES apply has to be an upload id: the value a previous page
//!    reported as its `NextUploadIdMarker`, which is one this service minted. Text that no
//!    minting could have produced names no upload, so the listing is refused with
//!    `InvalidArgument` (400), the sentence S3 publishes for that marker and the
//!    `<ArgumentName>` / `<ArgumentValue>` pair naming the parameter and the marker as sent.
//!
//! The rows differ along what the rules generalise over: whether a `key-marker` anchors the
//! marker (absent, stated empty, naming a key the bucket holds), and WHAT the marker is — an id
//! this very bucket minted, a word, a token one character short of and one past an id's width,
//! a token of an id's width carrying a character no id is written in, and the parameter stated
//! with no value at all.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::router;
use super::multipart_upload_listing::{initiate, list_uploads, listing, upload_listing_of};
use super::object_and_tagging_roundtrip::{bucket, text};

/// The code a listing refuses a marker it cannot resume from with, and that code's status.
const INVALID_ARGUMENT: &str = "InvalidArgument";
const INVALID_ARGUMENT_STATUS: u16 = 400;

/// The sentence S3 refuses an `upload-id-marker` that is no upload id with, and the query
/// parameter its `<ArgumentName>` names.
const INVALID_UPLOAD_ID_MARKER_MESSAGE: &str = "Invalid uploadId marker";
const UPLOAD_ID_MARKER_PARAMETER: &str = "upload-id-marker";

/// The keys this suite's uploads are initiated for: two of one key, so a marker anchored to
/// that key has a position to resume after, and one of another.
const KEYS: [&str; 3] = ["alpha.bin", "alpha.bin", "beta.bin"];

/// Initiate every upload of [`KEYS`], answering `(key, upload id)` per initiation.
async fn initiated(router: &MultiServiceRouter, name: &str) -> Vec<(String, String)> {
    let mut recorded = Vec::new();
    for key in KEYS {
        let id = initiate(router, name, key, &[]).await;
        recorded.push((key.to_string(), id));
    }
    recorded
}

#[tokio::test]
async fn a_listing_reports_the_upload_id_marker_it_applied_and_no_other() {
    let router = router();
    let name = "upload-id-marker-echo";
    bucket(&router, name).await;
    let uploads = initiated(&router, name).await;
    let (anchor_key, anchor_id) = uploads
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the bucket must hold an upload to anchor a marker to"));

    // (case, the key-marker the request states, whether the listing applies the marker).
    let rows: [(&str, String, bool); 4] = [
        ("no key-marker at all", String::new(), false),
        (
            "a key-marker stated with no value",
            "&key-marker=".to_string(),
            false,
        ),
        (
            "a key-marker naming the marked upload's key",
            format!("&key-marker={anchor_key}"),
            true,
        ),
        (
            "a key-marker naming another key the bucket holds",
            "&key-marker=beta.bin".to_string(),
            true,
        ),
    ];
    for (case, key_marker, applied) in rows {
        let page = listing(
            &router,
            name,
            case,
            &format!("{key_marker}&upload-id-marker={anchor_id}"),
        )
        .await;
        let expected = match applied {
            true => anchor_id.clone(),
            false => String::new(),
        };
        assert_eq!(
            page.field("UploadIdMarker"),
            expected,
            "case {case:?}: expected the marker the listing applied ({expected:?}), got {:?}",
            page.field("UploadIdMarker")
        );
    }

    // And a listing that states no marker at all reports none either, so the element above is
    // about the marker and not about the element's presence.
    let page = listing(&router, name, "neither marker", "").await;
    assert_eq!(
        page.field("UploadIdMarker"),
        String::new(),
        "case {:?}: a listing that resumed after nothing reports no marker, got {:?}",
        "neither marker",
        page.field("UploadIdMarker")
    );
}

#[tokio::test]
async fn a_listing_refuses_an_upload_id_marker_that_is_no_upload_id() {
    let router = router();
    let name = "upload-id-marker-refusals";
    bucket(&router, name).await;
    let uploads = initiated(&router, name).await;
    let (anchor_key, anchor_id) = uploads
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the bucket must hold an upload to anchor a marker to"));
    let width = anchor_id.chars().count();

    // Markers that are no upload id: a word, a token one character short of an id's width and
    // one past it, and a token of exactly that width carrying a character an id is never
    // written in. Each is stated beside the `key-marker` that anchors it, which is when the
    // listing reads it at all.
    let refused: [(&str, String); 5] = [
        ("a word that is no id", "not-an-upload-id".to_string()),
        (
            "one character short of an id's width",
            "a".repeat(width - 1),
        ),
        ("one character past an id's width", "a".repeat(width + 1)),
        (
            "an id's width, with a character no id carries",
            format!("{}!", "a".repeat(width - 1)),
        ),
        (
            "an id's width, with a separator no id carries",
            format!("{}/", "a".repeat(width - 1)),
        ),
    ];
    for (case, marker) in refused {
        let answer = list_uploads(
            &router,
            name,
            &format!("&key-marker={anchor_key}&upload-id-marker={marker}"),
            &[],
        )
        .await;
        assert_eq!(
            answer.status,
            INVALID_ARGUMENT_STATUS,
            "case {case:?}: expected HTTP {INVALID_ARGUMENT_STATUS}, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            INVALID_ARGUMENT,
            "case {case:?}: expected the {INVALID_ARGUMENT:?} code, got {:?}",
            answer.error_code()
        );
        assert_eq!(
            answer.error_message(),
            INVALID_UPLOAD_ID_MARKER_MESSAGE,
            "case {case:?}: expected the published sentence \
             {INVALID_UPLOAD_ID_MARKER_MESSAGE:?}, got {:?}",
            answer.error_message()
        );
        assert_eq!(
            answer.element("ArgumentName").as_deref(),
            Some(UPLOAD_ID_MARKER_PARAMETER),
            "case {case:?}: the envelope must name the parameter it rejected, got {:?} in {:?}",
            answer.element("ArgumentName"),
            text(&answer)
        );
        assert_eq!(
            answer.element("ArgumentValue").as_deref(),
            Some(marker.as_str()),
            "case {case:?}: the envelope must echo the marker the request carried, got {:?} in \
             {:?}",
            answer.element("ArgumentValue"),
            text(&answer)
        );
    }

    // And the markers a listing DOES resume from are served, so every refusal above was about
    // the value naming no upload rather than about the parameter being there: an id this bucket
    // minted, and the parameter stated with no value at all, which states no position.
    let served: [(&str, String); 2] = [
        ("an id this bucket minted", anchor_id.clone()),
        ("the parameter stated with no value", String::new()),
    ];
    for (case, marker) in served {
        let answer = list_uploads(
            &router,
            name,
            &format!("&key-marker={anchor_key}&upload-id-marker={marker}"),
            &[],
        )
        .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: a marker a page can resume from is served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        let page = upload_listing_of(&answer);
        assert_eq!(
            page.field("UploadIdMarker"),
            marker,
            "case {case:?}: the listing reports the marker it applied, got {:?}",
            page.field("UploadIdMarker")
        );
    }

    // A marker the listing IGNORES is not read as a value at all: without the key-marker that
    // anchors it, even a token that is no upload id leaves the listing served.
    let ignored = list_uploads(
        &router,
        name,
        "&upload-id-marker=not-an-upload-id",
        &[],
    )
    .await;
    assert_eq!(
        ignored.status,
        200,
        "case {:?}: a marker with no key-marker is ignored rather than read, got {} with body \
         {:?}",
        "no key-marker at all",
        ignored.status,
        text(&ignored)
    );
    assert_eq!(
        upload_listing_of(&ignored).entries().len(),
        uploads.len(),
        "case {:?}: an ignored marker narrows nothing, so every upload is reported",
        "no key-marker at all"
    );
}
