// SPDX-License-Identifier: CC0-1.0

//! The archived Matroska document one fragment IS, which the suites of this crate's
//! media family seed an archive with.
//!
//! Kinesis Video Streams archives every fragment as a Matroska document of its own, and
//! the reads of the archive look inside it: a streaming session determines the type of
//! its media "from the codec IDs of the tracks in the first fragment" and its
//! initialization fragment from that track's codec private data. So a suite that seeds
//! an archive directly seeds this, the container an ingest would have written, rather
//! than a bare marker no read can classify.
//!
//! The document is written here, from the element ids the Matroska specification fixes
//! and the EBML variable-size integers of RFC 8794 section 4.4, so the bytes a read
//! hands back are not bytes the code under test produced.
//!
//! It carries no test of its own: it is the fixture the media suites beside it share, in
//! the crate whose test target links the three planes they drive.
//!
//! The router's `core/router/tests/all/kinesisvideo_clip_muxes_the_ingested_fragments.rs`
//! writes the same document for the cross-service suites that stay there, which mount
//! services this crate's test target does not link; a change to the container's shape
//! belongs in both.

/// Matroska `EBML` — the document's header (level 0).
const ID_EBML: &[u8] = &[0x1A, 0x45, 0xDF, 0xA3];
/// Matroska `DocType`.
const ID_DOC_TYPE: &[u8] = &[0x42, 0x82];
/// Matroska `Segment` (level 0), the master element the media sits in.
const ID_SEGMENT: &[u8] = &[0x18, 0x53, 0x80, 0x67];
/// Matroska `Info`.
const ID_INFO: &[u8] = &[0x15, 0x49, 0xA9, 0x66];
/// Matroska `TimestampScale` (nanoseconds per timecode tick).
const ID_TIMESTAMP_SCALE: &[u8] = &[0x2A, 0xD7, 0xB1];
/// Matroska `Tracks`.
const ID_TRACKS: &[u8] = &[0x16, 0x54, 0xAE, 0x6B];
/// Matroska `TrackEntry`.
const ID_TRACK_ENTRY: &[u8] = &[0xAE];
/// Matroska `TrackNumber`.
const ID_TRACK_NUMBER: &[u8] = &[0xD7];
/// Matroska `TrackType`.
const ID_TRACK_TYPE: &[u8] = &[0x83];
/// Matroska `CodecID`.
const ID_CODEC_ID: &[u8] = &[0x86];
/// Matroska `CodecPrivate`.
const ID_CODEC_PRIVATE: &[u8] = &[0x63, 0xA2];
/// Matroska `Video` (a `TrackEntry`'s video settings).
const ID_VIDEO: &[u8] = &[0xE0];
/// Matroska `PixelWidth`.
const ID_PIXEL_WIDTH: &[u8] = &[0xB0];
/// Matroska `PixelHeight`.
const ID_PIXEL_HEIGHT: &[u8] = &[0xBA];
/// Matroska `Cluster`.
const ID_CLUSTER: &[u8] = &[0x1F, 0x43, 0xB6, 0x75];
/// Matroska `Timestamp` (a Cluster's own timecode).
const ID_TIMESTAMP: &[u8] = &[0xE7];
/// Matroska `SimpleBlock` (one frame).
const ID_SIMPLE_BLOCK: &[u8] = &[0xA3];

/// Matroska `TrackType` 1: a video track.
const TRACK_TYPE_VIDEO: u64 = 1;

/// The `SimpleBlock` flag that says the frame is a keyframe.
const KEYFRAME_FLAG: u8 = 0x80;

/// The default Matroska timecode scale: one millisecond per tick, in nanoseconds.
pub(crate) const MILLISECOND_SCALE_NANOS: u64 = 1_000_000;

/// The Matroska codec id of H.264, the one the Kinesis Video Streams producers write.
const AVC_CODEC_ID: &str = "V_MPEG4/ISO/AVC";

/// The track number the document declares and writes its frames on.
const TRACK_NUMBER: u64 = 1;

/// The geometry the document declares for its track.
const PIXEL_WIDTH: u64 = 64;
/// Its height.
const PIXEL_HEIGHT: u64 = 48;

/// Append the EBML variable-size integer (RFC 8794 section 4.4) encoding `size`, in the
/// shortest width that holds it.
fn push_ebml_size(out: &mut Vec<u8>, size: u64) {
    for width in 1..=8u32 {
        let bits = 7 * width;
        // The all-ones data bits of a width are the "unknown size" encoding, so a size
        // that would need them goes in the next width up.
        let largest = (1u64 << bits) - 2;
        if size <= largest {
            let value = (1u64 << bits) | size;
            let bytes = value.to_be_bytes();
            out.extend_from_slice(&bytes[8 - width as usize..]);
            return;
        }
    }
    panic!("case an element body of {size} bytes: larger than the largest EBML size");
}

/// Append one EBML element: its id (itself already a variable-size integer), its size,
/// then `body`.
fn push_ebml_element(out: &mut Vec<u8>, id: &[u8], body: &[u8]) {
    out.extend_from_slice(id);
    push_ebml_size(out, body.len() as u64);
    out.extend_from_slice(body);
}

/// `value` as a Matroska unsigned-integer element body: big-endian, shortest form.
fn uint_body(value: u64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let first = bytes.iter().position(|byte| *byte != 0).unwrap_or(7);
    bytes[first..].to_vec()
}

/// The AVC decoder configuration record (ISO/IEC 14496-15) the track declares: the
/// configuration version, the profile, its compatibility and the level, the four-byte
/// length framing of the units inside a frame, then one sequence and one picture
/// parameter set, each preceded by its own 16-bit big-endian length.
fn avc_record() -> Vec<u8> {
    let sequence_set: &[u8] = &[0x67, 0x64, 0x00, 0x1F, 0xAC, 0xD9, 0x40];
    let picture_set: &[u8] = &[0x68, 0xEE, 0x3C, 0xB0];
    let mut record = vec![
        1,
        sequence_set[1],
        sequence_set[2],
        sequence_set[3],
        // `lengthSizeMinusOne` of 3 — four-byte lengths — with the reserved bits set.
        0xFF,
        // One sequence parameter set, with the reserved bits set.
        0xE1,
    ];
    record.extend_from_slice(&(sequence_set.len() as u16).to_be_bytes());
    record.extend_from_slice(sequence_set);
    record.push(1);
    record.extend_from_slice(&(picture_set.len() as u16).to_be_bytes());
    record.extend_from_slice(picture_set);
    record
}

/// One frame of the media: its units in the length-prefixed framing the track's record
/// states, carrying `marker` so one frame's bytes cannot be mistaken for another's.
pub(crate) fn frame(marker: u8) -> Vec<u8> {
    // One unit: a four-byte big-endian length, the NAL header of a coded slice of an
    // instantaneous decoding refresh picture (type 5), then the slice's own bytes.
    let unit: Vec<u8> = vec![0x65, marker, marker ^ 0x5A, 0xA7, marker.wrapping_add(7), 0x1D];
    let mut framed = (unit.len() as u32).to_be_bytes().to_vec();
    framed.extend_from_slice(&unit);
    framed
}

/// One ARCHIVED fragment as this family holds it: a Matroska document of its own — one
/// Cluster, one frame that `marker` makes distinct — declaring the H.264 track and the
/// decoder configuration record of that track.
pub(crate) fn archived_fragment(marker: u8) -> Vec<u8> {
    archived_fragment_placed(MILLISECOND_SCALE_NANOS, &[(0, marker)])
}

/// One ARCHIVED fragment whose frames sit where the caller places them: the document
/// [`archived_fragment`] writes, declaring `scale_nanos` nanoseconds per timecode tick
/// and carrying one frame per entry of `placed` — (the frame's offset from the Cluster
/// timecode, in those ticks; the marker that makes its bytes distinct).
///
/// What a suite about the TIMELINE a read writes those frames on seeds: the offsets and
/// the tick a container declares are what put a frame at an instant, so they are the
/// fixture's parameters rather than constants.
pub(crate) fn archived_fragment_placed(scale_nanos: u64, placed: &[(i16, u8)]) -> Vec<u8> {
    let frames: Vec<(i16, Vec<u8>)> = placed
        .iter()
        .map(|(offset_ticks, marker)| (*offset_ticks, frame(*marker)))
        .collect();
    written_document(scale_nanos, Some(&avc_record()), &[cluster_body(0, &frames)])
}

/// One Cluster's body: its own `Timestamp`, in the container's ticks, then one
/// `SimpleBlock` per frame at the offset from that timecode its entry names.
fn cluster_body(timecode: u64, frames: &[(i16, Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    push_ebml_element(&mut body, ID_TIMESTAMP, &uint_body(timecode));
    for (offset_ticks, frame) in frames {
        // A `SimpleBlock` body is the track number as a variable-size integer, the
        // frame's signed 16-bit offset from the Cluster timecode, one flags byte, then
        // the frame itself.
        let mut block = vec![0x80 | TRACK_NUMBER as u8];
        block.extend_from_slice(&offset_ticks.to_be_bytes());
        block.push(KEYFRAME_FLAG);
        block.extend_from_slice(frame);
        push_ebml_element(&mut body, ID_SIMPLE_BLOCK, &block);
    }
    body
}

/// The Matroska document whose header declares the H.264 track — with `codec_private`,
/// or with none — and `scale_nanos` nanoseconds per timecode tick, carrying `clusters`.
fn written_document(
    scale_nanos: u64,
    codec_private: Option<&[u8]>,
    clusters: &[Vec<u8>],
) -> Vec<u8> {
    let mut document = Vec::new();
    let mut header = Vec::new();
    push_ebml_element(&mut header, ID_DOC_TYPE, b"matroska");
    push_ebml_element(&mut document, ID_EBML, &header);

    let mut segment = Vec::new();
    let mut info = Vec::new();
    push_ebml_element(&mut info, ID_TIMESTAMP_SCALE, &uint_body(scale_nanos));
    push_ebml_element(&mut segment, ID_INFO, &info);

    let mut entry = Vec::new();
    push_ebml_element(&mut entry, ID_TRACK_NUMBER, &uint_body(TRACK_NUMBER));
    push_ebml_element(&mut entry, ID_TRACK_TYPE, &uint_body(TRACK_TYPE_VIDEO));
    push_ebml_element(&mut entry, ID_CODEC_ID, AVC_CODEC_ID.as_bytes());
    if let Some(private) = codec_private {
        push_ebml_element(&mut entry, ID_CODEC_PRIVATE, private);
    }
    let mut video = Vec::new();
    push_ebml_element(&mut video, ID_PIXEL_WIDTH, &uint_body(PIXEL_WIDTH));
    push_ebml_element(&mut video, ID_PIXEL_HEIGHT, &uint_body(PIXEL_HEIGHT));
    push_ebml_element(&mut entry, ID_VIDEO, &video);
    let mut tracks = Vec::new();
    push_ebml_element(&mut tracks, ID_TRACK_ENTRY, &entry);
    push_ebml_element(&mut segment, ID_TRACKS, &tracks);

    for body in clusters {
        push_ebml_element(&mut segment, ID_CLUSTER, body);
    }
    push_ebml_element(&mut document, ID_SEGMENT, &segment);
    document
}
