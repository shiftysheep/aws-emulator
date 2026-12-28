// SPDX-License-Identifier: CC0-1.0

//! An object KEY carrying relative-path segments is stored, read and listed LITERALLY.
//!
//! The rule under test: an object key is "a sequence of Unicode characters whose UTF-8 encoding
//! is at most 1,024 bytes long" (`smithy_query(query="doc",shape="ObjectKey")`) and `/` is one of
//! them, so the segments a key is written with — `.` and `..` included — are characters of the
//! name and not a path to resolve. The key the request addressed is therefore the key the write
//! stores, the key a read of the same address answers and the key a listing reports; and a
//! delimiter-ed listing rolls such a key up under the prefix its FIRST separator ends, exactly as
//! it rolls up any other key.
//!
//! Why it matters: keys are commonly built from file paths, which carry `.` and `..` segments, so
//! a client that normalised them away would write one key and read another — and a listing that
//! did not roll them up would report an empty bucket to a client whose uploads succeeded.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour.

use super::bucket_lifecycle::{router, send};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// The bytes every object here holds, so a read-back can be compared.
const PAYLOAD: &[u8] = b"12345678";

/// RULE: a key carrying relative-path segments round-trips — the write stores it, a read of the
/// same address answers it, and the bucket's listing reports that very key.
///
/// The rows differ along WHERE the segments sit and which they are: a `.` segment in the middle,
/// a `..` segment that would ascend one level, one that would ascend past the bucket, a leading
/// `.` segment, an EMPTY segment, a trailing `.` segment and a key that is nothing but segments.
#[tokio::test]
async fn a_key_with_relative_path_segments_round_trips() {
    let router = router();
    let name = "relative-path-segments";
    bucket(&router, name).await;

    let keys = [
        ("a dot segment in the middle", "videos/./clip.wmv"),
        ("a parent segment in the middle", "videos/2014/../clip.wmv"),
        (
            "parent segments that walk back to the bucket segment",
            "videos/2014/../../video1.wmv",
        ),
        ("a leading dot segment", "./leading.wmv"),
        ("an empty segment", "videos//clip.wmv"),
        ("a trailing dot segment", "videos/."),
        ("a key that is nothing but a parent segment", ".."),
    ];

    for (case, key) in keys {
        let written = put_object(&router, name, key, PAYLOAD, &[]).await;
        assert_eq!(
            written.status,
            200,
            "case {case:?} ({key:?}): the write must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );
        let read = get_object(&router, name, key, "", &[]).await;
        assert_eq!(
            (read.status, read.body.as_ref()),
            (200, PAYLOAD),
            "case {case:?} ({key:?}): the read of that same address must answer the stored \
             bytes, got {} with body {:?}",
            read.status,
            text(&read)
        );
    }

    // And the bucket's own listing reports every one of those keys, spelled exactly as the
    // writes addressed them.
    let listed = send(&router, "GET", &format!("/{name}?list-type=2"), &[], "").await;
    let body = text(&listed);
    assert_eq!(
        listed.status, 200,
        "the listing must be served, got {} with body {body:?}",
        listed.status
    );
    for (case, key) in keys {
        assert!(
            body.contains(&format!("<Key>{key}</Key>")),
            "case {case:?}: the listing must report the literal key {key:?}, got {body:?}"
        );
    }
}

/// RULE: a delimiter-ed listing rolls a key carrying relative-path segments up under the prefix
/// its first delimiter ends, and counts the rolled-up prefix beside the keys it reports —
/// `KeyCount` is the number of `<Contents>` plus the number of `<CommonPrefixes>`.
///
/// The rows differ along what the bucket holds beside the rolled-up keys: a top-level key, two
/// keys under one prefix (which roll up to ONE prefix), and a key under another prefix.
#[tokio::test]
async fn a_delimiter_rolls_up_a_key_with_relative_path_segments() {
    let router = router();
    let name = "relative-path-roll-up";
    bucket(&router, name).await;

    // Two keys under `videos/`, one under `audio/`, and one at the top level: a delimiter-ed
    // listing reports the top-level key and ONE prefix per rolled-up directory.
    for key in [
        "videos/2014/../../video1.wmv",
        "videos/./clip.wmv",
        "audio/../audio/track.mp3",
        "copied.wmv",
    ] {
        let written = put_object(&router, name, key, PAYLOAD, &[]).await;
        assert_eq!(
            written.status,
            200,
            "the write of {key:?} must be served, got {} with body {:?}",
            written.status,
            text(&written)
        );
    }

    let listed = send(
        &router,
        "GET",
        &format!("/{name}?list-type=2&delimiter=/"),
        &[],
        "",
    )
    .await;
    let body = text(&listed);
    assert_eq!(
        listed.status, 200,
        "the delimiter-ed listing must be served, got {} with body {body:?}",
        listed.status
    );
    for (case, expected) in [
        ("the top-level key", "<Key>copied.wmv</Key>"),
        (
            "the prefix the video keys roll up under",
            "<Prefix>videos/</Prefix>",
        ),
        (
            "the prefix the audio key rolls up under",
            "<Prefix>audio/</Prefix>",
        ),
        ("the count of keys and prefixes", "<KeyCount>3</KeyCount>"),
    ] {
        assert!(
            body.contains(expected),
            "case {case:?}: the listing must carry {expected:?}, got {body:?}"
        );
    }
    // A rolled-up key is NOT reported as a key of its own: the prefix stands for it.
    for rolled in ["<Key>videos/", "<Key>audio/"] {
        assert!(
            !body.contains(rolled),
            "case \"a rolled-up key\": the listing must report the prefix rather than {rolled:?}, \
             got {body:?}"
        );
    }
}
