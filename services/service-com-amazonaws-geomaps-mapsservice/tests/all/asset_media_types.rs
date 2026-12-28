// SPDX-License-Identifier: CC0-1.0

//! The media type every map asset is served with.
//!
//! The rule these cases pin, over the whole set of addresses the two asset
//! operations answer rather than over one recorded request: a response that
//! hands back a STORED OBJECT of the map-asset bucket announces that bucket's
//! generic object media type, whichever document the object is, and the format
//! of that document stays discoverable from the body.
//!
//! * `GetGlyphs` serves a glyph range addressed by the modelled
//!   `FontUnicodeRange` pattern (`^[0-9]+-[0-9]+\.pbf$`), for any font stack;
//! * `GetSprites` serves either of a sheet's two paired files, selected by the
//!   modelled `FileName` pattern (`^sprites(@2x)?\.(png|json)$`);
//! * each of those bodies is still the document it is — the glyph protobuf
//!   decodes, the `.png` body carries the PNG signature and the `.json` body
//!   parses as JSON — which is how a client learns the format the header does
//!   not announce;
//! * the other side of the rule: a body this service COMPUTES from the request —
//!   a style descriptor, a tile, a static map — is not a bucket object, so it
//!   keeps the media type of its own catalog record.
//!
//! Both asset operations serve an object of the asset bucket, so the
//! object-store delivery headers are checked here too: the media type a
//! response announces cannot cost it its delivery headers.

use prost::Message as _;
use service_com_amazonaws_geomaps_mapsservice::state::glyph_pbf::Glyphs;
use service_com_amazonaws_geomaps_mapsservice::state::{
    ColorSchemeKind, MapStyleKind, VariantKind,
};

use crate::map_assets::{assert_ok, header, stored_asset_media_type, Emulator};

/// The media type every stored asset of the asset bucket is delivered under.
/// Written out here rather than read from state, so these cases pin the
/// spelling a client reads off the wire.
const ASSET_MEDIA_TYPE: &str = "binary/octet-stream";

/// Every address `GetGlyphs` answers for in these cases.
///
/// Rows: a published stack, a second published stack with other metrics, a
/// comma-separated fallback LIST, a stack the catalog does not publish at all,
/// and a stack whose name needs escaping — each at a different 256-codepoint
/// range, including the first and the last range of the Basic Multilingual
/// Plane. The media type is the same in every row, which is the point: it is a
/// function of where the asset is stored, not of the stack or the range.
const GLYPH_CASES: &[&str] = &[
    "/v2/glyphs/Amazon%20Ember%20Regular/0-255.pbf",
    "/v2/glyphs/Amazon%20Ember%20Bold/256-511.pbf",
    "/v2/glyphs/Amazon%20Ember%20Condensed%20RC%20Regular/3072-3327.pbf",
    "/v2/glyphs/Amazon%20Ember%20Bold,Noto%20Sans%20Bold/7680-7935.pbf",
    "/v2/glyphs/Not%20A%20Published%20Font/65280-65535.pbf",
];

/// The two files of a sheet, at both pixel ratios the modelled `FileName`
/// pattern admits — so the rule is pinned across the EXTENSION as well as the
/// pixel ratio that shares the name with it.
const SPRITE_FILES: &[&str] = &[
    "sprites.png",
    "sprites@2x.png",
    "sprites.json",
    "sprites@2x.json",
];

/// The first eight bytes of every PNG document
/// (<https://www.w3.org/TR/png/#5PNG-file-signature>), which is what tells a
/// client the sheet is a PNG now that the header does not.
const PNG_SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

/// The catalog states ONE media type for the objects of the asset bucket, and
/// it is the generic object type — the spelling the cases below check the wire
/// against, read here through the helper `map_assets.rs` owns so the wire is
/// checked against state and not against a second copy of it.
#[tokio::test]
async fn the_catalog_states_one_media_type_for_every_stored_asset() {
    let emulator = Emulator::new();
    let stored = stored_asset_media_type(&emulator);
    assert_eq!(
        stored, ASSET_MEDIA_TYPE,
        "case \"catalog\": a stored asset must be delivered as {ASSET_MEDIA_TYPE}, got {stored:?}"
    );
}

#[tokio::test]
async fn every_glyph_range_is_delivered_as_a_stored_object() {
    let emulator = Emulator::new();
    let stored = stored_asset_media_type(&emulator);
    for path in GLYPH_CASES {
        let response = emulator.get(path).await;
        assert_ok(path, &response);
        let actual = header(&response, "content-type");
        assert_eq!(
            actual, stored,
            "case {path:?}: a glyph range is announced from the catalog, expected {stored}, \
             got {actual:?}"
        );
        assert_eq!(
            actual, ASSET_MEDIA_TYPE,
            "case {path:?}: a glyph range is announced as {ASSET_MEDIA_TYPE}, got {actual:?}"
        );
        // The format the header does NOT announce is still in the body.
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

/// Each of a sheet's two paired files is announced as the stored object it is,
/// and still carries the object-store delivery headers.
#[tokio::test]
async fn every_sprite_file_is_delivered_as_a_stored_object() {
    let emulator = Emulator::new();
    let stored = stored_asset_media_type(&emulator);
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
                        "case {path:?}: a sprite file is announced from the catalog, \
                         expected {stored}, got {actual:?}"
                    );
                    assert_eq!(
                        actual, ASSET_MEDIA_TYPE,
                        "case {path:?}: a sprite file is announced as {ASSET_MEDIA_TYPE}, \
                         got {actual:?}"
                    );
                    // The format the header does NOT announce is still in the body.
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

/// The two paired files of ONE sheet are announced ALIKE: they are two objects
/// of the same bucket, so the extension — and the pixel ratio that shares the
/// `FileName` with it — changes the body but not the media type.
///
/// This is the discriminating half of the rule: a response that announced the
/// sheet and its index differently would be announcing the document inside the
/// object rather than how the bucket delivers it.
#[tokio::test]
async fn a_sheets_two_paired_files_are_announced_alike() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for variant in VariantKind::ALL {
                // Rows: both pixel ratios the modelled `FileName` admits, each
                // read as the pair of files that ratio names.
                for ratio in ["sprites", "sprites@2x"] {
                    let address = |extension: &str| {
                        format!(
                            "/v2/styles/{}/{}/{}/sprites/{ratio}.{extension}",
                            style.as_wire(),
                            scheme.as_wire(),
                            variant.as_wire()
                        )
                    };
                    let sheet_path = address("png");
                    let index_path = address("json");
                    let sheet = emulator.get(&sheet_path).await;
                    let index = emulator.get(&index_path).await;
                    assert_ok(&sheet_path, &sheet);
                    assert_ok(&index_path, &index);
                    let sheet_type = header(&sheet, "content-type");
                    let index_type = header(&index, "content-type");
                    assert_eq!(
                        sheet_type, ASSET_MEDIA_TYPE,
                        "case {sheet_path:?}: expected {ASSET_MEDIA_TYPE}, got {sheet_type:?}"
                    );
                    assert_eq!(
                        index_type, ASSET_MEDIA_TYPE,
                        "case {index_path:?}: expected {ASSET_MEDIA_TYPE}, got {index_type:?}"
                    );
                    assert_eq!(
                        sheet_type, index_type,
                        "case {sheet_path:?}: the two paired files are two objects of one \
                         bucket, so they are announced alike, got {sheet_type:?} and \
                         {index_type:?}"
                    );
                    // They are still two different documents: only the header
                    // they share is generic.
                    assert_ne!(
                        sheet.body(),
                        index.body(),
                        "case {sheet_path:?}: the sheet and its index are two documents"
                    );
                }
            }
        }
    }
}

/// The other side of the rule: a body this service computes from the request is
/// NOT an object of the asset bucket, so it is announced under the media type
/// its own catalog record states for that document — which is how a client tells
/// a tile from a static map from a style descriptor.
#[tokio::test]
async fn a_computed_body_keeps_its_own_media_type() {
    let emulator = Emulator::new();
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

    let stored = stored_asset_media_type(&emulator);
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
            "case {path:?}: a computed body is not an object of the asset bucket, so it is not \
             announced as one, got {actual:?}"
        );
    }
}
