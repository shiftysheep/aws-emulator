Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: geo-maps.glyphs-returns-nonempty-glyph-blob
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: geo-maps.glyphs-returns-nonempty-glyph-blob|run#4|AssertionError|assert resp["ContentType"] == "binary/octet-stream", f"unexpected ContentType {resp.get('ContentType')!r}"
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: 1b07469c9fa2e9abc312a536b63d1d55b88924aa

# geo-maps: GetGlyphs announces Content-Type application/protobuf instead of binary/octet-stream

> _Note: this issue was identified against the code base at commit `1b07469c9fa2e9abc312a536b63d1d55b88924aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlyphs

## Description
One net-new root cause in the geo-maps emulator, grounded in a failing behavioral check. The emulator serves GetGlyphs successfully (200 + a blob), so this is a fidelity defect, not a bootstrap gap. Related but DISTINCT from the open issue 20261030T093746Z-geo-maps-four-fidelity-divergences-in-gettile-getstaticmap.md, whose Cause 4 covers GetTile's Content-Type for mvt tilesets (a different operation and a different catalog record field); that issue's replay key set does not include this check and its Cause 4 fix does not touch the glyph media type.

=== Cause 1 of 1: GetGlyphs serves the glyph range under the protobuf media type instead of the asset bucket's generic object media type ===
AWS: Smithy (services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json) binds GetGlyphsResponse$ContentType to the Content-Type header, GetGlyphsResponse$Blob to the HTTP payload, and GetGlyphsResponse$ETag to the ETag header; GetGlyphs models no errors and a 200 success status. The model documents ContentType only as the "Header that represents the format of the response" — it states no value, so the value is recorded behavior only: real GetGlyphs on a supported font stack and an aligned 256-wide range answers 200 with Content-Type "binary/octet-stream" (fixed text; not derived from the request's FontStack or FontUnicodeRange) plus a non-empty ETag and a glyph PBF body. The glyph range is a stored object of the asset bucket, and AWS delivers it under that bucket's generic object type rather than a protobuf type.
Emulator: returns Content-Type "application/protobuf" for the same call. The value is hard-coded as crate::state::GLYPH_MEDIA_TYPE (services/service-com-amazonaws-geomaps-mapsservice/src/state.rs:557), seeded into AssetDeliveryRecord::glyph_content_type (state.rs:704) and read back by the handler (src/ops/get_glyphs.rs:179 and set as content_type at :188). Note the record ALREADY carries the correct value in its sibling field content_type: "binary/octet-stream" (state.rs:703), which the sprite assets are served with; only the glyph-specific override diverges.
Why: a client, cache or CDN that selects a glyph decoder or a storage policy by Content-Type does not see the media type AWS announces for glyph ranges, and any assertion or content-negotiation branch keyed on "binary/octet-stream" takes the wrong path. Because the check fails on this header before reading the body, the rest of the contract this check grades — a non-empty ETag, and a glyph PBF whose single stacks entry (field 1) carries name == the requested FontStack and range == "0-255", with per-glyph ids inside 0-255 including 65 ('A') and that glyph carrying a non-empty SDF bitmap and non-zero width/height — is currently UNVERIFIED and must be confirmed while fixing this.
Fix: this service's state — the glyph media type the asset-delivery record carries (services/service-com-amazonaws-geomaps-mapsservice/src/state.rs, GLYPH_MEDIA_TYPE / AssetDeliveryRecord::glyph_content_type) as consumed by the GetGlyphs handler's ContentType serialization (src/ops/get_glyphs.rs).
Traces: geo-maps.glyphs-returns-nonempty-glyph-blob.

## Evidence
Behavioral suite: 17/24 geo-maps checks passed, 7 mismatched, 0 errored/skipped/unloadable. Six of the seven are marked "OWNED by 20261030T093746Z-geo-maps-four-fidelity-divergences-in-gettile-getstaticmap.md" and were skipped; this issue covers the one remaining failure.

[mismatch] geo-maps.glyphs-returns-nonempty-glyph-blob
  Call: get_glyphs(FontStack="Noto Sans Regular", FontUnicodeRange="0-255.pbf")
  Expected: resp["ContentType"] == "binary/octet-stream"
  Actual:   AssertionError: unexpected ContentType 'application/protobuf'
  (HTTP status 200 and a non-empty Blob were returned; the ETag and the PBF-body assertions that follow in the same check were never reached.)

Source of the diverging value in the checkout: services/service-com-amazonaws-geomaps-mapsservice/src/state.rs:557 `pub const GLYPH_MEDIA_TYPE: &str = "application/protobuf";`, seeded at state.rs:704 into AssetDeliveryRecord::glyph_content_type and read at src/ops/get_glyphs.rs:179, assigned to the response at src/ops/get_glyphs.rs:188.

## Steps to Reproduce
1. git_clone the repo and boot the emulator (run_behavioral_suite builds and boots it).
2. Point a botocore geo-maps client at the emulator endpoint.
3. Call get_glyphs(FontStack="Noto Sans Regular", FontUnicodeRange="0-255.pbf").
4. Read resp["ContentType"] — it is 'application/protobuf' instead of 'binary/octet-stream'.
5. After the header is corrected, also confirm the rest of the response: resp["ETag"] is non-empty, and resp["Blob"] decodes as a glyph PBF with exactly one stacks submessage (field 1) whose name (field 1) equals the requested FontStack and whose range (field 2) is "0-255", carrying glyphs (field 3) with ids inside 0-255 that include 65 ('A'), and that glyph having a non-empty bitmap (field 2) and non-zero width (field 3) and height (field 4).
6. Re-replay geo-maps.glyphs-returns-nonempty-glyph-blob to confirm the fix.

## Reconciliation, 20261231 — the header direction is SETTLED the other way

The `Content-Type` of the glyph and sprite assets had been flipped between the generic object
media type and the media type of the document each response carries several times, once per
report, because the two corpora record it differently. It is now settled, as
`20261231T100159Z-maps-geo-getglyphs-getsprites-getstaticmap-announce-the-wrong.md` required
before either direction could be closed: the emulator announces the FORMAT of the document in
the payload — `application/protobuf` for a glyph range, `image/png` for a sprite sheet,
`application/json` for a sprite index.

What settled it, in order of weight:

1. The modelled contract, the only evidence that is not one recording: `ContentType` is
   "Header that represents the format of the response" on `GetGlyphsResponse`,
   `GetSpritesResponse` and `GetStaticMapResponse` alike, and `GetSpritesResponse$Blob`
   names the formats that header takes — "image/png or application/json, depending on
   input". A generic octet-stream type names no format and appears nowhere in the model.
2. The wire corpus is not self-consistent, and its majority is the typed reading: it records
   the typed values on seven steps across three fixtures that address the glyph and sprite
   endpoints directly (`geo-maps-glyphs-fontstack-unicode-ranges` #task#1-3,
   `geo-maps-sprites-style-color-variants` #task#1-2 and #task#3,
   `geo-maps-sprites-variant-case-sensitive` #task#1) against the three steps of
   `geo-maps-vector-basemap-style-workflow` that record the generic one. No member of either
   request distinguishes the two groups, so no rule can satisfy both.

The cause this report filed is therefore NOT a defect of the emulator as it now stands. Do not
flip the header back: a report that asks for the generic type on this operation should be
closed as not-a-defect against the two points above.

It stays filed as CLOSED rather than reopened: there is nothing left to fix behind it — the
value it asked for is the one the modelled contract contradicts — so the check it is grounded
in is deemed not-a-defect, and reopening it would only invite the next flip. The half of it
that still holds is certified on the wire by this crate's
`tests/all/asset_media_types.rs`: the glyph range decodes as the protobuf document it is, for
every stack and range, and the header names that format.
