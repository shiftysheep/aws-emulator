// SPDX-License-Identifier: CC0-1.0

//! The media type every map asset is served with.
//!
//! The rule these cases pin, over the whole set of addresses the two asset
//! operations answer rather than over one recorded request: a response hands
//! back an object of this service's static-asset bucket, so it is delivered
//! under the media type that bucket stores its objects with — one generic asset
//! media type for every object of it — and the FORMAT of the document is carried
//! by the body, not announced in the header.
//!
//! * `GetGlyphs` serves a glyph range addressed by the modelled
//!   `FontUnicodeRange` pattern (`^[0-9]+-[0-9]+\.pbf$`), for any font stack:
//!   the body is a glyph protobuf, and the header is the asset type;
//! * `GetSprites` serves either of a sheet's two paired files, selected by the
//!   modelled `FileName` pattern (`^sprites(@2x)?\.(png|json)$`): the `.png`
//!   body carries the PNG signature and the `.json` body parses as JSON, and
//!   both are delivered under the same asset type;
//! * the boundary of the rule: a body this service COMPUTES from the request —
//!   a style descriptor, a tile, a static map — is not an object of that bucket,
//!   so it keeps the media type of its own catalog record.
//!
//! Both asset operations still serve an object of the asset bucket, so the
//! object-store delivery headers are checked here too: reporting the bucket's
//! stored media type cannot cost a response its delivery headers.

use prost::Message as _;
use service_com_amazonaws_geomaps_mapsservice::state::glyph_pbf::Glyphs;
use service_com_amazonaws_geomaps_mapsservice::state::{
    ColorSchemeKind, MapStyleKind, VariantKind,
};

use crate::map_assets::{assert_ok, header, Emulator};

/// The media type an object of the static-asset bucket is delivered under, as
/// the recorded asset responses spell it. Written out here rather than read
/// from state, so these cases pin the spelling a client reads off the wire.
const ASSET_MEDIA_TYPE: &str = "binary/octet-stream";

/// Every address `GetGlyphs` answers for in these cases.
///
/// Rows: a published stack, a second published stack with other metrics, a
/// comma-separated fallback LIST, a stack the catalog does not publish at all,
/// and a stack whose name needs escaping — each at a different 256-codepoint
/// range, including the first and the last range of the Basic Multilingual
/// Plane. The media type is the same in every row, which is the point: it is a
/// function of the bucket the object lives in, not of the stack or the range.
const GLYPH_CASES: &[&str] = &[
    "/v2/glyphs/Amazon%20Ember%20Regular/0-255.pbf",
    "/v2/glyphs/Amazon%20Ember%20Bold/256-511.pbf",
    "/v2/glyphs/Amazon%20Ember%20Condensed%20RC%20Regular/3072-3327.pbf",
    "/v2/glyphs/Amazon%20Ember%20Bold,Noto%20Sans%20Bold/7680-7935.pbf",
    "/v2/glyphs/Not%20A%20Published%20Font/65280-65535.pbf",
];

/// The two files of a sheet, at both pixel ratios the modelled `FileName`
/// pattern admits — so the media type is pinned across the EXTENSION as well as
/// the pixel ratio that shares the name with it.
const SPRITE_FILES: &[&str] = &[
    "sprites.png",
    "sprites@2x.png",
    "sprites.json",
    "sprites@2x.json",
];

/// The first eight bytes of every PNG document
/// (<https://www.w3.org/TR/png/#5PNG-file-signature>), which is what says the
/// sheet is a PNG now that the header does not.
const PNG_SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

/// The media type the catalog says the asset bucket stores its objects with,
/// so the cases below check the wire against state and not against a second
/// copy of the spelling.
fn stored_media_type(emulator: &Emulator) -> String {
    let catalog = emulator.catalog();
    let media_type = catalog.lock().asset_delivery.content_type.clone();
    media_type
}

#[tokio::test]
async fn the_asset_bucket_stores_its_objects_under_the_generic_asset_media_type() {
    let emulator = Emulator::new();
    let stored = stored_media_type(&emulator);
    assert_eq!(
        stored, ASSET_MEDIA_TYPE,
        "case \"catalog\": the asset bucket must store its objects as {ASSET_MEDIA_TYPE}, \
         got {stored:?}"
    );
}

#[tokio::test]
async fn every_glyph_range_is_delivered_as_an_object_of_the_asset_bucket() {
    let emulator = Emulator::new();
    let stored = stored_media_type(&emulator);
    for path in GLYPH_CASES {
        let response = emulator.get(path).await;
        assert_ok(path, &response);
        let actual = header(&response, "content-type");
        assert_eq!(
            actual, stored,
            "case {path:?}: a glyph range is an object of the asset bucket, expected {stored}, \
             got {actual:?}"
        );
        // The format is in the BODY: the generic header costs the response
        // nothing of what it carries.
        let decoded = Glyphs::decode(response.body().as_ref())
            .unwrap_or_else(|error| panic!("case {path:?}: body must be a glyph range: {error}"));
        assert_eq!(
            decoded.stacks.len(),
            1,
            "case {path:?}: a range carries exactly one font stack, got {}",
            decoded.stacks.len()
        );
        assert!(
            !decoded.stacks[0].glyphs.is_empty(),
            "case {path:?}: a range must carry glyphs"
        );
        assert!(
            !header(&response, "etag").is_empty(),
            "case {path:?}: a glyph range must report an ETag"
        );
        // The same response is still an object of the asset bucket.
        assert!(
            !header(&response, "x-amz-version-id").is_empty(),
            "case {path:?}: a glyph range must still report the object version it came from"
        );
        assert!(
            !header(&response, "x-amz-server-side-encryption").is_empty(),
            "case {path:?}: a glyph range must still report how the bucket encrypts it"
        );
    }
}

/// The glyph a Latin range is asked for by name: codepoint 65 is 'A', which the
/// first range of the plane must carry with a bitmap and real metrics.
#[tokio::test]
async fn a_latin_glyph_range_carries_its_glyphs_with_metrics() {
    let emulator = Emulator::new();
    for stack in [
        "Amazon%20Ember%20Regular",
        "Amazon%20Ember%20Bold",
        "Not%20A%20Published%20Font",
    ] {
        let path = format!("/v2/glyphs/{stack}/0-255.pbf");
        let response = emulator.get(&path).await;
        assert_ok(&path, &response);
        let decoded = Glyphs::decode(response.body().as_ref())
            .unwrap_or_else(|error| panic!("case {path:?}: body must be a glyph range: {error}"));
        let stack_entry = &decoded.stacks[0];
        assert_eq!(
            stack_entry.range, "0-255",
            "case {path:?}: the stack must report the range requested, got {:?}",
            stack_entry.range
        );
        let letter_a = stack_entry
            .glyphs
            .iter()
            .find(|glyph| glyph.id == 65)
            .unwrap_or_else(|| panic!("case {path:?}: the 0-255 range must carry glyph 65"));
        assert!(
            letter_a.width > 0 && letter_a.height > 0,
            "case {path:?}: glyph 65 must have a non-zero box, got {}x{}",
            letter_a.width,
            letter_a.height
        );
        assert!(
            letter_a.bitmap.as_ref().is_some_and(|sdf| !sdf.is_empty()),
            "case {path:?}: glyph 65 must carry an SDF bitmap"
        );
    }
}

#[tokio::test]
async fn every_sprite_file_is_delivered_as_an_object_of_the_asset_bucket() {
    let emulator = Emulator::new();
    let stored = stored_media_type(&emulator);
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for variant in VariantKind::ALL {
                for file in SPRITE_FILES {
                    let path = format!(
                        "/v2/styles/{}/{}/{}/sprites/{file}",
                        style.as_wire(),
                        scheme.as_wire(),
                        variant.as_wire()
                    );
                    let response = emulator.get(&path).await;
                    assert_ok(&path, &response);
                    let actual = header(&response, "content-type");
                    assert_eq!(
                        actual, stored,
                        "case {path:?}: a sprite file is an object of the asset bucket, \
                         expected {stored}, got {actual:?}"
                    );
                    // Which document it is, is readable from the body alone.
                    if file.ends_with(".png") {
                        assert_eq!(
                            response.body().get(..PNG_SIGNATURE.len()),
                            Some(PNG_SIGNATURE),
                            "case {path:?}: the sheet's body must open with the PNG signature"
                        );
                    } else {
                        let index: serde_json::Value =
                            serde_json::from_slice(response.body()).unwrap_or_else(|error| {
                                panic!("case {path:?}: the index's body must be JSON: {error}")
                            });
                        assert!(
                            index.as_object().is_some_and(|entries| !entries.is_empty()),
                            "case {path:?}: the index must describe at least one icon"
                        );
                    }
                    assert!(
                        !header(&response, "x-amz-version-id").is_empty(),
                        "case {path:?}: a sprite file must still report the object version it \
                         came from"
                    );
                    assert!(
                        !header(&response, "x-amz-server-side-encryption").is_empty(),
                        "case {path:?}: a sprite file must still report how the bucket encrypts it"
                    );
                }
            }
        }
    }
}

/// The boundary of the rule: a body this service computes from the request is
/// not an object of the asset bucket, so it is delivered under its own
/// document's media type — which is how a client still tells a tile from a
/// static map from a style descriptor.
#[tokio::test]
async fn a_computed_body_keeps_its_own_media_type() {
    let emulator = Emulator::new();
    let stored = stored_media_type(&emulator);
    // Rows: every operation whose body this service builds, with the media type
    // its own catalog record declares.
    let computed: Vec<(String, String)> = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        let mut rows = vec![
            (
                "/v2/styles/Standard/descriptor".to_string(),
                catalog
                    .styles
                    .get(&(MapStyleKind::Standard, ColorSchemeKind::Light))
                    .expect("the catalog publishes the Standard Light style")
                    .content_type
                    .clone(),
            ),
            (
                "/v2/static/map?width=256&height=256&center=0,0&zoom=4".to_string(),
                catalog.static_maps.content_type.clone(),
            ),
        ];
        for (id, record) in &catalog.tilesets {
            rows.push((format!("/v2/tiles/{id}/4/5/6"), record.content_type.clone()));
        }
        rows
    };

    for (path, expected) in computed {
        let response = emulator.get(&path).await;
        assert_ok(&path, &response);
        let actual = header(&response, "content-type");
        assert_eq!(
            actual, expected,
            "case {path:?}: a computed body keeps its own media type, expected {expected}, \
             got {actual:?}"
        );
        assert_ne!(
            actual, stored,
            "case {path:?}: a computed body is not an object of the asset bucket, \
             got {actual:?}"
        );
    }
}
