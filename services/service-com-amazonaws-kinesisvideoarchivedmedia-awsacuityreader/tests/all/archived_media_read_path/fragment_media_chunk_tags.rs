// SPDX-License-Identifier: CC0-1.0

//! What the chunks `GetMediaForFragmentList` serves CARRY, read back through a
//! maintained Matroska reader.
//!
//! The payload of this read is "a sequence of chunks from the specified
//! stream", and the chunks it returns "also include the following additional
//! Matroska (MKV) tags": the fragment's number and its two timestamps. So a
//! served chunk is the fragment's archived document with that metadata written
//! into it — the frames and the track declarations the producer ingested,
//! unchanged, plus the three tags a client maps chunks back to fragments by. A
//! timestamp tag states epoch seconds with three decimal places, the unit and the
//! resolution `ListFragments` reports the same fragment's instants at.
//!
//! Every case here drives the real router through
//! [`super::seeded`]'s archive, so what is asserted is what a client's demuxer
//! sees on the wire.

use std::io::Cursor;

use service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader::state::{
    from_epoch_millis, service_state, StoredFragment,
};
use webm_iterable::matroska_spec::{Master, MatroskaSpec};
use webm_iterable::WebmIterator;

use super::{
    body_json, content_type, fragment_number, media, media_units, producer_secs, seeded,
    server_secs, Harness, STREAM, T0_SECS,
};

/// The three tag names a served chunk carries its fragment's metadata under: the
/// fragment number, the server-side instant and the producer-side instant, under
/// the names a Kinesis Video Streams reader client reads them by — the same three
/// the live media plane of one stream frames its own chunks with.
const FRAGMENT_NUMBER_TAG: &str = "AWS_KINESISVIDEO_FRAGMENT_NUMBER";
const SERVER_TIMESTAMP_TAG: &str = "AWS_KINESISVIDEO_SERVER_TIMESTAMP";
const PRODUCER_TIMESTAMP_TAG: &str = "AWS_KINESISVIDEO_PRODUCER_TIMESTAMP";

/// How many metadata tags one served chunk carries.
const TAGS_PER_CHUNK: usize = 3;

/// What one walk of a served payload sees.
#[derive(Debug, Default)]
struct Served {
    /// How many Matroska documents — chunks — the payload holds.
    documents: usize,
    /// Every `SimpleTag` of the payload, as (name, value), in document order.
    tags: Vec<(String, String)>,
    /// The frames the payload's Clusters carry, in document order.
    frames: Vec<Vec<u8>>,
    /// The `CodecPrivate` of every track the payload declares.
    codec_private: Vec<Vec<u8>>,
    /// Every `CodecID` it declares.
    codec_ids: Vec<String>,
    /// Every `TimestampScale` it declares.
    scales: Vec<u64>,
    /// How many tags are written AFTER a Cluster of their own document opened:
    /// a client reading forwards learns which fragment a frame belongs to before
    /// it reads one, so this is zero.
    tags_after_a_cluster: usize,
    /// How many `Tags` masters the payload holds. One per chunk this service
    /// stamped, plus one for every group of the producer's own that survived —
    /// never an empty one.
    tags_masters: usize,
}

/// The payload read by the maintained Matroska reader — what a client's demuxer
/// sees.
fn walk(case: &str, payload: &[u8]) -> Served {
    let mut seen = Served::default();
    let mut name: Option<String> = None;
    let mut inside_cluster = false;
    for read in WebmIterator::new(Cursor::new(payload), &[]) {
        let Ok(element) = read else {
            panic!(
                "case {case}: the payload must read as Matroska, got {:?} after {} documents",
                read.err(),
                seen.documents
            );
        };
        match &element {
            MatroskaSpec::Segment(Master::Start) => {
                seen.documents += 1;
                inside_cluster = false;
            }
            MatroskaSpec::Cluster(Master::Start) => inside_cluster = true,
            MatroskaSpec::Tags(Master::Start) => seen.tags_masters += 1,
            MatroskaSpec::TimestampScale(nanos) => seen.scales.push(*nanos),
            MatroskaSpec::CodecID(codec_id) => seen.codec_ids.push(codec_id.clone()),
            MatroskaSpec::CodecPrivate(private) => seen.codec_private.push(private.clone()),
            MatroskaSpec::TagName(value) => name = Some(value.clone()),
            MatroskaSpec::TagString(value) => {
                let Some(name) = name.take() else {
                    panic!("case {case}: a TagString with no TagName in front of it");
                };
                if inside_cluster {
                    seen.tags_after_a_cluster += 1;
                }
                seen.tags.push((name, value.clone()));
            }
            MatroskaSpec::SimpleBlock(_) => {
                let Ok(block) = ::webm_iterable::matroska_spec::SimpleBlock::try_from(&element)
                else {
                    panic!("case {case}: a SimpleBlock the reader cannot read");
                };
                seen.frames.push(block.raw_frame_data().to_vec());
            }
            _ => {}
        }
    }
    seen
}

/// `millis` since the epoch as a timestamp tag states it: epoch seconds with
/// three decimal places, the millisecond the archive recorded.
fn epoch_seconds_text(millis: i64) -> String {
    let sign = if millis < 0 { "-" } else { "" };
    let magnitude = millis.unsigned_abs();
    format!("{sign}{}.{:03}", magnitude / 1_000, magnitude % 1_000)
}

/// The metadata the `index`-th seeded fragment's chunk must carry: its number and
/// its two recorded instants, each as the epoch seconds the archive stamped it at.
fn expected_tags(index: u64) -> Vec<(String, String)> {
    vec![
        (FRAGMENT_NUMBER_TAG.to_string(), fragment_number(index)),
        (
            SERVER_TIMESTAMP_TAG.to_string(),
            epoch_seconds_text(server_secs(index) * 1_000),
        ),
        (
            PRODUCER_TIMESTAMP_TAG.to_string(),
            epoch_seconds_text(producer_secs(index) * 1_000),
        ),
    ]
}

/// Ask for `fragments` of the seeded stream and return the 200 payload.
async fn served(harness: &Harness, case: &str, fragments: &[String]) -> Vec<u8> {
    let body = serde_json::json!({ "StreamName": STREAM, "Fragments": fragments });
    let response = harness.post("/getMediaForFragmentList", &body).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "case {case}: expected HTTP 200, got {} with body {:?}",
        response.status(),
        String::from_utf8_lossy(response.body())
    );
    assert_eq!(
        content_type(&response),
        "video/webm",
        "case {case}: the archive is served as its own container type"
    );
    response.body().to_vec()
}

/// Append `fragment` to the seeded stream's archive.
fn seed(harness: &Harness, case: &str, fragment: StoredFragment) {
    let state = service_state(&*harness.engine).expect("the service store");
    let mut state = state.lock();
    assert!(
        state.append_fragment(STREAM, fragment),
        "case {case}: the seeded stream must exist"
    );
}

/// RULE: the payload is one chunk per requested fragment, in the order the
/// request lists them, and every chunk carries its own fragment's number and its
/// two recorded timestamps as Matroska tags.
#[tokio::test]
async fn every_served_chunk_carries_the_metadata_of_the_fragment_it_came_from() {
    let harness = seeded();
    // (case, the fragment indexes requested, in request order) — the rule
    // generalises over how many fragments are asked for, in which order, and
    // whether one is named more than once.
    let cases: Vec<(&str, Vec<u64>)> = vec![
        ("one fragment", vec![0]),
        ("two in archive order", vec![0, 1]),
        ("two in reverse order", vec![1, 0]),
        ("the same fragment twice", vec![2, 2]),
        ("a non-contiguous selection", vec![4, 1, 3]),
        ("the whole archive", vec![0, 1, 2, 3, 4]),
    ];

    for (case, indexes) in cases {
        let requested: Vec<String> = indexes.iter().copied().map(fragment_number).collect();
        let payload = served(&harness, case, &requested).await;
        let seen = walk(case, &payload);

        assert_eq!(
            seen.documents,
            indexes.len(),
            "case {case}: expected one chunk per requested fragment, got {} for {indexes:?}",
            seen.documents
        );
        let expected: Vec<(String, String)> =
            indexes.iter().copied().flat_map(expected_tags).collect();
        assert_eq!(
            seen.tags, expected,
            "case {case}: expected the metadata of {indexes:?}, got {:?}",
            seen.tags
        );
        assert_eq!(
            seen.tags_after_a_cluster, 0,
            "case {case}: the metadata describes the media that follows it, got {} tag(s) \
             after a Cluster",
            seen.tags_after_a_cluster
        );
        // The media itself is the archive's own: the frames of exactly the
        // requested fragments, in request order.
        let frames: Vec<Vec<u8>> = indexes.iter().copied().flat_map(media_units).collect();
        assert_eq!(
            seen.frames, frames,
            "case {case}: expected the frames of {indexes:?}, got {} frames",
            seen.frames.len()
        );
    }
}

/// RULE: a served chunk is the fragment's STORED container with the metadata
/// added — nothing the producer ingested is dropped or rewritten.
#[tokio::test]
async fn a_served_chunk_keeps_everything_the_stored_container_declared() {
    let harness = seeded();

    for index in [0u64, 3, 4] {
        let case = format!("fragment {index}");
        let case = case.as_str();
        let payload = served(&harness, case, &[fragment_number(index)]).await;
        let stored = walk(case, &media(index));
        let seen = walk(case, &payload);

        assert_eq!(
            seen.frames, stored.frames,
            "case {case}: the served frames are the archived ones"
        );
        assert_eq!(
            seen.codec_ids, stored.codec_ids,
            "case {case}: the served track declares the archived codec"
        );
        assert_eq!(
            seen.codec_private, stored.codec_private,
            "case {case}: the served track declares the archived codec private data"
        );
        assert_eq!(
            seen.scales, stored.scales,
            "case {case}: the served document keeps the archived timecode scale"
        );
        assert_eq!(
            stored.tags,
            Vec::new(),
            "case {case}: the archived document carries no metadata of its own, \
             so the served tags are added ones"
        );
        assert_eq!(
            seen.tags,
            expected_tags(index),
            "case {case}: expected the fragment's own metadata, got {:?}",
            seen.tags
        );
    }
}

/// RULE: the metadata timestamps are the instants the archive recorded for that
/// fragment, at the millisecond precision it records them with — the server-side
/// tag the server instant, the producer-side tag the producer instant.
#[tokio::test]
async fn the_metadata_timestamps_are_the_archives_own_recorded_instants() {
    let harness = seeded();
    // (case, producer millis, server millis, the two expected tag values) — the
    // rule generalises over the instant, so the rows differ in whether the
    // recorded value has a sub-second part, and in how far from the epoch it is.
    let cases: Vec<(&str, i64, i64, &str, &str)> = vec![
        ("the epoch itself", 0, 0, "0.000", "0.000"),
        ("a sub-second instant", 123, 1_500, "0.123", "1.500"),
        ("a whole second", 7_000, 8_000, "7.000", "8.000"),
        (
            "an instant with milliseconds",
            1_761_000_000_123,
            1_761_000_060_987,
            "1761000000.123",
            "1761000060.987",
        ),
        (
            "an instant far ahead of it",
            4_102_444_800_001,
            4_102_444_800_999,
            "4102444800.001",
            "4102444800.999",
        ),
        (
            "an instant before the epoch",
            -1_500,
            -500,
            "-1.500",
            "-0.500",
        ),
    ];

    for (row, (case, producer_millis, server_millis, producer_text, server_text)) in
        cases.into_iter().enumerate()
    {
        let number = fragment_number(40 + row as u64);
        seed(
            &harness,
            case,
            StoredFragment::new(
                number.clone(),
                from_epoch_millis(producer_millis),
                from_epoch_millis(server_millis),
                2_000,
                media(0),
            ),
        );
        let payload = served(&harness, case, std::slice::from_ref(&number)).await;
        let seen = walk(case, &payload);
        let expected = vec![
            (FRAGMENT_NUMBER_TAG.to_string(), number),
            (SERVER_TIMESTAMP_TAG.to_string(), server_text.to_string()),
            (PRODUCER_TIMESTAMP_TAG.to_string(), producer_text.to_string()),
        ];
        assert_eq!(
            seen.tags, expected,
            "case {case}: expected the recorded instants, got {:?}",
            seen.tags
        );
    }
}

/// The epoch seconds `ListFragments` reported in `member` of one fragment, to the
/// three decimal places a timestamp tag states — the form a client compares the
/// two views of one archive record in.
fn reported_seconds(case: &str, fragment: &serde_json::Value, member: &str) -> String {
    let seconds = fragment[member].as_f64().unwrap_or_else(|| {
        panic!("case {case}: expected {member} as epoch seconds, got {fragment:?}")
    });
    format!("{seconds:.3}")
}

/// RULE: the instants a served chunk's timestamp tags state are the instants
/// `ListFragments` reports for that same fragment number — one archived record
/// read two ways, so the two views cannot drift.
#[tokio::test]
async fn the_chunk_timestamp_tags_state_the_instants_list_fragments_reports() {
    let harness = seeded();
    let case = "the fragments the archive reports";
    // (case, producer millis, server millis) — the rows differ in where each
    // instant falls inside its second, which is what the rendering generalises
    // over: whole seconds, a sub-second part a decimal fraction of a second
    // cannot hold exactly, and a part at either end of the millisecond range.
    let rows: Vec<(&str, i64, i64)> = vec![
        (
            "whole seconds",
            (T0_SECS + 500) * 1_000,
            (T0_SECS + 560) * 1_000,
        ),
        (
            "a sub-second part a decimal fraction cannot hold exactly",
            (T0_SECS + 501) * 1_000 + 484,
            (T0_SECS + 561) * 1_000 + 7,
        ),
        (
            "the first and the last millisecond of a second",
            (T0_SECS + 502) * 1_000 + 1,
            (T0_SECS + 562) * 1_000 + 999,
        ),
    ];

    let mut numbers: Vec<String> = Vec::new();
    for (row, (row_case, producer_millis, server_millis)) in rows.iter().enumerate() {
        let number = fragment_number(120 + row as u64);
        seed(
            &harness,
            row_case,
            StoredFragment::new(
                number.clone(),
                from_epoch_millis(*producer_millis),
                from_epoch_millis(*server_millis),
                2_000,
                media(0),
            ),
        );
        numbers.push(number);
    }

    // What the archive REPORTS for exactly those fragments, over a window that
    // holds them and none of the stream's other media.
    let listed = harness
        .post(
            "/listFragments",
            &serde_json::json!({
                "StreamName": STREAM,
                "FragmentSelector": {
                    "FragmentSelectorType": "PRODUCER_TIMESTAMP",
                    "TimestampRange": {
                        "StartTimestamp": T0_SECS + 499,
                        "EndTimestamp": T0_SECS + 510,
                    },
                },
            }),
        )
        .await;
    assert_eq!(
        listed.status().as_u16(),
        200,
        "case {case}: expected HTTP 200, got {} with body {:?}",
        listed.status(),
        String::from_utf8_lossy(listed.body())
    );
    let reported = body_json(&listed);
    let fragments = reported["Fragments"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let listed_numbers: Vec<String> = fragments
        .iter()
        .map(|fragment| {
            fragment["FragmentNumber"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        listed_numbers, numbers,
        "case {case}: expected the archive to report {numbers:?}, got {listed_numbers:?}"
    );

    // And the chunks served for them carry those same instants, fragment for
    // fragment, in the order the request named them.
    let payload = served(&harness, case, &numbers).await;
    let seen = walk(case, &payload);
    let expected: Vec<(String, String)> = fragments
        .iter()
        .zip(numbers.iter())
        .flat_map(|(fragment, number)| {
            vec![
                (FRAGMENT_NUMBER_TAG.to_string(), number.clone()),
                (
                    SERVER_TIMESTAMP_TAG.to_string(),
                    reported_seconds(case, fragment, "ServerTimestamp"),
                ),
                (
                    PRODUCER_TIMESTAMP_TAG.to_string(),
                    reported_seconds(case, fragment, "ProducerTimestamp"),
                ),
            ]
        })
        .collect();
    assert_eq!(
        seen.tags, expected,
        "case {case}: expected the instants the archive reports, got {:?}",
        seen.tags
    );
}

/// RULE: the metadata of a chunk is the metadata of the fragment it is served
/// for, written once — a document that already carries this service's tags is
/// served with one set of them, stating the archive's current values.
#[tokio::test]
async fn a_chunk_already_carrying_the_metadata_is_served_with_one_set_of_it() {
    let harness = seeded();
    let case = "a served chunk re-ingested";

    // The bytes a client got back for one fragment, ingested again as another
    // fragment of the same stream: the tags in them are the FIRST fragment's.
    let served_once = served(&harness, case, &[fragment_number(0)]).await;
    let number = fragment_number(60);
    seed(
        &harness,
        case,
        StoredFragment::new(
            number.clone(),
            from_epoch_millis(1_761_000_500_250),
            from_epoch_millis(1_761_000_560_750),
            2_000,
            served_once.clone(),
        ),
    );

    let payload = served(&harness, case, std::slice::from_ref(&number)).await;
    let seen = walk(case, &payload);
    assert_eq!(
        seen.tags.len(),
        TAGS_PER_CHUNK,
        "case {case}: expected {TAGS_PER_CHUNK} tags, got {:?}",
        seen.tags
    );
    assert_eq!(
        seen.tags_masters, 1,
        "case {case}: expected one Tags master, got {}",
        seen.tags_masters
    );
    assert_eq!(
        seen.tags,
        vec![
            (FRAGMENT_NUMBER_TAG.to_string(), number),
            (
                SERVER_TIMESTAMP_TAG.to_string(),
                "1761000560.750".to_string()
            ),
            (
                PRODUCER_TIMESTAMP_TAG.to_string(),
                "1761000500.250".to_string()
            ),
        ],
        "case {case}: expected the metadata of the fragment it was served for, got {:?}",
        seen.tags
    );
    assert_eq!(
        seen.frames,
        walk(case, &media(0)).frames,
        "case {case}: the frames are still the archived ones"
    );
}

/// A Matroska document carrying `tags` as one producer-authored `Tag` group —
/// (name, value) pairs, in the order given — in front of a Cluster of no frames.
///
/// Written by the maintained Matroska writer, so what the archive holds is a
/// document a producer could have written rather than bytes shaped to look like
/// one.
fn media_with_producer_tags(case: &str, tags: &[(&str, &str)]) -> Vec<u8> {
    let mut document: Vec<MatroskaSpec> = vec![
        MatroskaSpec::Ebml(Master::Start),
        MatroskaSpec::DocType("matroska".to_string()),
        MatroskaSpec::Ebml(Master::End),
        MatroskaSpec::Segment(Master::Start),
        MatroskaSpec::Info(Master::Start),
        // The Matroska default: one millisecond per timecode tick, in nanoseconds.
        MatroskaSpec::TimestampScale(1_000_000),
        MatroskaSpec::Info(Master::End),
        MatroskaSpec::Tags(Master::Start),
        MatroskaSpec::Tag(Master::Start),
    ];
    for (name, value) in tags {
        document.extend([
            MatroskaSpec::SimpleTag(Master::Start),
            MatroskaSpec::TagName((*name).to_string()),
            MatroskaSpec::TagString((*value).to_string()),
            MatroskaSpec::SimpleTag(Master::End),
        ]);
    }
    document.extend([
        MatroskaSpec::Tag(Master::End),
        MatroskaSpec::Tags(Master::End),
        MatroskaSpec::Cluster(Master::Start),
        MatroskaSpec::Timestamp(0),
        MatroskaSpec::Cluster(Master::End),
        MatroskaSpec::Segment(Master::End),
    ]);

    let mut written: Vec<u8> = Vec::new();
    {
        let mut writer = ::webm_iterable::WebmWriter::new(&mut written);
        for element in &document {
            assert!(
                writer.write(element).is_ok(),
                "case {case}: the fixture document writes"
            );
        }
    }
    written
}

/// One row of the producer-tag table: the `Tag` group the document carries and
/// the tags the served chunk must carry in front of this service's three.
struct ProducerTagRow {
    case: &'static str,
    /// The (name, value) pairs the producer wrote, in order.
    written: Vec<(&'static str, &'static str)>,
    /// The ones the served chunk still carries.
    kept: Vec<(String, String)>,
}

/// RULE: only the metadata this service writes gives way to the metadata it
/// writes again — every other tag the producer put in the document is served
/// where the producer put it.
#[tokio::test]
async fn a_producers_own_tags_survive_beside_the_services_metadata() {
    let harness = seeded();
    /// A tag name of the producer's own, which this service writes none of.
    const PRODUCER_TAG: &str = "TITLE";
    let rows: Vec<ProducerTagRow> = vec![
        ProducerTagRow {
            case: "a producer tag beside a stale service tag",
            written: vec![
                (PRODUCER_TAG, "a recorded session"),
                (FRAGMENT_NUMBER_TAG, "9999999999999999999"),
            ],
            kept: vec![(PRODUCER_TAG.to_string(), "a recorded session".to_string())],
        },
        ProducerTagRow {
            case: "producer tags only",
            written: vec![(PRODUCER_TAG, "another session")],
            kept: vec![(PRODUCER_TAG.to_string(), "another session".to_string())],
        },
        ProducerTagRow {
            case: "a group of nothing but stale service tags",
            written: vec![
                (SERVER_TIMESTAMP_TAG, "1"),
                (PRODUCER_TIMESTAMP_TAG, "2"),
            ],
            kept: Vec::new(),
        },
    ];

    for (row, entry) in rows.into_iter().enumerate() {
        let ProducerTagRow {
            case,
            written,
            kept,
        } = entry;
        let number = fragment_number(100 + row as u64);
        seed(
            &harness,
            case,
            StoredFragment::new(
                number.clone(),
                from_epoch_millis(1_761_001_000_500),
                from_epoch_millis(1_761_001_060_250),
                2_000,
                media_with_producer_tags(case, &written),
            ),
        );
        let payload = served(&harness, case, std::slice::from_ref(&number)).await;
        let seen = walk(case, &payload);
        let mut expected = kept;
        expected.extend([
            (FRAGMENT_NUMBER_TAG.to_string(), number),
            (
                SERVER_TIMESTAMP_TAG.to_string(),
                "1761001060.250".to_string(),
            ),
            (
                PRODUCER_TIMESTAMP_TAG.to_string(),
                "1761001000.500".to_string(),
            ),
        ]);
        assert_eq!(
            seen.tags, expected,
            "case {case}: expected the producer's own tags and this service's current \
             metadata, got {:?}",
            seen.tags
        );
        // One `Tags` master for this service's metadata, and the producer's own
        // only when a group of theirs survived — never an empty one.
        let masters = if expected.len() > TAGS_PER_CHUNK { 2 } else { 1 };
        assert_eq!(
            seen.tags_masters, masters,
            "case {case}: expected {masters} Tags master(s), got {}",
            seen.tags_masters
        );
    }
}

/// RULE: one request is answered by the same chunks however the fragments are
/// grouped across requests — a chunk is a function of the fragment alone, so
/// asking for two fragments gives exactly the two chunks asked for one at a time.
#[tokio::test]
async fn a_chunk_is_the_same_bytes_however_the_request_groups_it() {
    let harness = seeded();
    let cases: Vec<(&str, Vec<u64>)> = vec![
        ("two fragments", vec![1, 2]),
        ("the same fragment twice", vec![3, 3]),
        ("the whole archive, reversed", vec![4, 3, 2, 1, 0]),
    ];

    for (case, indexes) in cases {
        let requested: Vec<String> = indexes.iter().copied().map(fragment_number).collect();
        let together = served(&harness, case, &requested).await;
        let mut apart: Vec<u8> = Vec::new();
        for number in &requested {
            apart.extend_from_slice(&served(&harness, case, std::slice::from_ref(number)).await);
        }
        assert_eq!(
            together, apart,
            "case {case}: expected the concatenation of the chunks of {indexes:?}, got {} bytes \
             against {} bytes",
            together.len(),
            apart.len()
        );
    }
}

/// RULE: the archive is SERVED, not judged — media that does not read as a
/// Matroska document has no element tree to carry a tag in, and is handed back
/// exactly as it was archived rather than refused or rewritten.
#[tokio::test]
async fn media_that_is_not_a_matroska_document_is_served_as_archived() {
    let harness = seeded();
    // (case, the archived bytes)
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("bytes that open no element", vec![b'z'; 64]),
        ("an empty fragment", Vec::new()),
        (
            "a Cluster of frames that opens no Segment",
            vec![0x1F, 0x43, 0xB6, 0x75, 0x84, 0xE7, 0x81, 0x00],
        ),
    ];

    for (row, (case, bytes)) in cases.into_iter().enumerate() {
        let number = fragment_number(80 + row as u64);
        seed(
            &harness,
            case,
            StoredFragment::new(
                number.clone(),
                from_epoch_millis(1_761_000_900_000),
                from_epoch_millis(1_761_000_960_000),
                2_000,
                bytes.clone(),
            ),
        );
        let payload = served(&harness, case, &[number]).await;
        assert_eq!(
            payload, bytes,
            "case {case}: expected the archived bytes unaltered, got {} bytes",
            payload.len()
        );
    }
}
