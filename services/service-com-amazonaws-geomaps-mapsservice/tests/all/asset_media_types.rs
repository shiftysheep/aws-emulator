// SPDX-License-Identifier: CC0-1.0

//! The media type every map asset is served with.
//!
//! The rule these cases pin, over the whole set of addresses the two asset
//! operations answer rather than over one recorded request: a response announces
//! the media type of the DOCUMENT it hands back, read from this service's
//! catalog.
//!
//! * `GetGlyphs` serves a glyph range addressed by the modelled
//!   `FontUnicodeRange` pattern (`^[0-9]+-[0-9]+\.pbf$`), for any font stack:
//!   the body is a glyph protobuf and so is the media type it is announced
//!   under;
//! * `GetSprites` serves either of a sheet's two paired files, selected by the
//!   modelled `FileName` pattern (`^sprites(@2x)?\.(png|json)$`): the `.png`
//!   body carries the PNG signature and the `.json` body parses as JSON, and
//!   each is delivered under the media type of the document it is, as
//!   `GetSpritesResponse$Blob` documents the pair;
//! * the other side of the rule: a body this service COMPUTES from the request —
//!   a style descriptor, a tile, a static map — keeps the media type of its own
//!   catalog record.
//!
//! Both asset operations still serve an object of the asset bucket, so the
//! object-store delivery headers are checked here too: the media type a
//! response announces cannot cost it its delivery headers.

use prost::Message as _;
use service_com_amazonaws_geomaps_mapsservice::state::glyph_pbf::Glyphs;
use service_com_amazonaws_geomaps_mapsservice::state::{
    ColorSchemeKind, MapStyleKind, VariantKind,
};

use crate::map_assets::{
    assert_ok, header, stored_glyph_media_type, stored_sprite_media_type, Emulator,
};

/// The media type each of a sheet's two paired files is delivered under, as
/// `GetSpritesResponse$Blob` spells them ("image/png or application/json,
/// depending on input"). Written out here rather than read from state, so these
/// cases pin the spelling a client reads off the wire.
const SHEET_MEDIA_TYPE: &str = "image/png";
const INDEX_MEDIA_TYPE: &str = "application/json";

/// The media type a glyph range is delivered under, as the recorded glyph
/// responses spell it: the protobuf document the body is.
const GLYPH_MEDIA_TYPE: &str = "application/protobuf";

/// Every address `GetGlyphs` answers for in these cases.
///
/// Rows: a published stack, a second published stack with other metrics, a
/// comma-separated fallback LIST, a stack the catalog does not publish at all,
/// and a stack whose name needs escaping — each at a different 256-codepoint
/// range, including the first and the last range of the Basic Multilingual
/// Plane. The media type is the same in every row, which is the point: it is a
/// function of the document a glyph range is, not of the stack or the range.
const GLYPH_CASES: &[&str] = &[
    "/v2/glyphs/Amazon%20Ember%20Regular/0-255.pbf",
    "/v2/glyphs/Amazon%20Ember%20Bold/256-511.pbf",
    "/v2/glyphs/Amazon%20Ember%20Condensed%20RC%20Regular/3072-3327.pbf",
    "/v2/glyphs/Amazon%20Ember%20Bold,Noto%20Sans%20Bold/7680-7935.pbf",
    "/v2/glyphs/Not%20A%20Published%20Font/65280-65535.pbf",
];

/// The two files of a sheet, at both pixel ratios the modelled `FileName`
/// pattern admits, each with the media type the document it names is announced
/// under — so the rule is pinned across the EXTENSION as well as the pixel
/// ratio that shares the name with it.
const SPRITE_FILES: &[(&str, &str)] = &[
    ("sprites.png", SHEET_MEDIA_TYPE),
    ("sprites@2x.png", SHEET_MEDIA_TYPE),
    ("sprites.json", INDEX_MEDIA_TYPE),
    ("sprites@2x.json", INDEX_MEDIA_TYPE),
];

/// The first eight bytes of every PNG document
/// (<https://www.w3.org/TR/png/#5PNG-file-signature>), which is what the sheet's
/// announced media type must agree with.
const PNG_SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

/// The media type the catalog states for one of a sheet's two paired files, and the
/// one it states for a glyph range, are read through the helpers `map_assets.rs`
/// owns, so these cases check the wire against state and not against a second copy
/// of either spelling.
#[tokio::test]
async fn the_catalog_states_a_media_type_per_kind_of_stored_asset() {
    let emulator = Emulator::new();
    for (file_name, expected) in SPRITE_FILES {
        let stored = stored_sprite_media_type(&emulator, file_name);
        assert_eq!(
            stored, *expected,
            "case {file_name:?}: a sprite file must be delivered as {expected}, got {stored:?}"
        );
    }
    let glyphs = stored_glyph_media_type(&emulator);
    assert_eq!(
        glyphs, GLYPH_MEDIA_TYPE,
        "case \"catalog\": a glyph range must be delivered as {GLYPH_MEDIA_TYPE}, got {glyphs:?}"
    );
}

#[tokio::test]
async fn every_glyph_range_is_delivered_as_the_protobuf_it_is() {
    let emulator = Emulator::new();
    let stored = stored_glyph_media_type(&emulator);
    for path in GLYPH_CASES {
        let response = emulator.get(path).await;
        assert_ok(path, &response);
        let actual = header(&response, "content-type");
        assert_eq!(
            actual, stored,
            "case {path:?}: a glyph range is a protobuf document, expected {stored}, \
             got {actual:?}"
        );
        assert_eq!(
            actual, GLYPH_MEDIA_TYPE,
            "case {path:?}: a glyph range is announced as {GLYPH_MEDIA_TYPE}, got {actual:?}"
        );
        // The format the header announces is the format of the body.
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

/// Each of a sheet's two paired files is announced as the document it is, and
/// still carries the object-store delivery headers.
#[tokio::test]
async fn every_sprite_file_is_delivered_as_the_document_it_is() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for variant in VariantKind::ALL {
                for (file, _) in SPRITE_FILES {
                    let stored = stored_sprite_media_type(&emulator, file);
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
                        "case {path:?}: a sprite file is announced as the document it is, \
                         expected {stored}, got {actual:?}"
                    );
                    // The format the header announces is the format of the body.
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

/// The two paired files of ONE sheet are announced as the two different
/// documents they are: the same address but for the extension answers under a
/// different media type, and the pixel ratio — which is part of the same
/// `FileName` — changes neither of them.
///
/// This is the discriminating half of the rule: a sheet and its index share
/// every path label except the extension, so a response that announced them
/// alike would be announcing the address rather than the document.
#[tokio::test]
async fn a_sheets_two_paired_files_are_announced_as_two_different_documents() {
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
                        sheet_type, SHEET_MEDIA_TYPE,
                        "case {sheet_path:?}: expected {SHEET_MEDIA_TYPE}, got {sheet_type:?}"
                    );
                    assert_eq!(
                        index_type, INDEX_MEDIA_TYPE,
                        "case {index_path:?}: expected {INDEX_MEDIA_TYPE}, got {index_type:?}"
                    );
                    assert_ne!(
                        sheet_type, index_type,
                        "case {sheet_path:?}: the two paired files are two documents, so they \
                         cannot be announced alike, got {sheet_type:?} for both"
                    );
                }
            }
        }
    }
}

/// The other side of the rule: a body this service computes from the request is
/// announced under the media type its own catalog record states for that
/// document — which is how a client tells a tile from a static map from a style
/// descriptor.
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

    for (path, expected) in computed {
        let response = emulator.get(&path).await;
        assert_ok(&path, &response);
        let actual = header(&response, "content-type");
        assert_eq!(
            actual, expected,
            "case {path:?}: a computed body keeps its own media type, expected {expected}, \
             got {actual:?}"
        );
    }
}
