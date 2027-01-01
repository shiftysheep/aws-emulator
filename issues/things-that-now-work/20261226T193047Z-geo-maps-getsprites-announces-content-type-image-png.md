Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: geo-maps.sprites-returns-valid-png-blob
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: geo-maps.sprites-returns-valid-png-blob|run#7|AssertionError|assert content_type == "binary/octet-stream", (
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: 893cbf52920053bbd542bb0278c8711c1bc8162f

# geo-maps: GetSprites announces Content-Type image/png instead of binary/octet-stream for the sprite PNG sheet

> _Note: this issue was identified against the code base at commit `893cbf52920053bbd542bb0278c8711c1bc8162f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSprites

## Description
One net-new root cause in the geo-maps emulator, grounded in one failing behavioral check. The emulator serves GetSprites successfully (HTTP 200, a well-formed PNG body with correct magic bytes), so this is a response-fidelity defect, not a bootstrap gap.

Related but DISTINCT from the two open geo-maps issues, neither of which covers this operation or carries this check's replay key: 20261225T232829Z-geo-maps-getglyphs-announces-content-type-application-protobuf.md covers the GetGlyphs Content-Type (a different operation and a different catalog field, AssetDeliveryRecord::glyph_content_type), and 20261030T093746Z-geo-maps-four-fidelity-divergences-in-gettile-getstaticmap.md covers GetTile/GetStaticMap refusal messages plus the GetTile mvt Content-Type. Fixing either leaves the sprite media type unchanged. (Note the glyphs issue's prose asserts that the sprite assets are already served as "binary/octet-stream"; that is not what the current checkout does, as cited below.)

=== Cause 1 of 1: GetSprites serves the sprite sheet under the image media type instead of the asset bucket's generic object media type ===
AWS: Smithy (services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json) binds GetSpritesResponse$ContentType to the Content-Type header, GetSpritesResponse$Blob to the HTTP payload, plus CacheControl and ETag headers; GetSprites models NO errors and a defaulted 200 success status, and FileName is @httpLabel with pattern ^sprites(@2x)?\.(png|json)$. The model documents ContentType only as the "Header that represents the format of the response" and Blob only as "the body of the sprite sheet or JSON offset file (image/png or application/json, depending on input)" — it states no header VALUE, so the value is recorded behavior only: real GetSprites for FileName="sprites.png" answers 200 with Content-Type "binary/octet-stream" (fixed text; not derived from the request's Style, ColorScheme, Variant or FileName) and a PNG body. Sprite files are stored objects of the asset bucket the endpoint serves static content from, and AWS delivers them under that bucket's generic object media type rather than a per-format image type; the format is discoverable from the PNG signature in the body, not from the header.
Emulator: returns Content-Type "image/png" for the same call. The value is hard-coded as crate::state::SPRITE_SHEET_MEDIA_TYPE (services/service-com-amazonaws-geomaps-mapsservice/src/state.rs:564 `pub const SPRITE_SHEET_MEDIA_TYPE: &str = "image/png";`), seeded into AssetDeliveryRecord::sprite_sheet_content_type (state.rs:592), selected by AssetDeliveryRecord::sprite_content_type for SpriteFileKind::Sheet (state.rs:605-610) and read by the handler at src/ops/get_sprites.rs:208-211, then assigned to the response's content_type at src/ops/get_sprites.rs:228. No HTTP status, error code or error message diverges here — the sole divergence is the header value; the body and status are correct.
Why: a client, cache or CDN that picks a decode path, a storage policy or a content-negotiation branch from the Content-Type AWS announces for sprite assets sees a type AWS does not send, and any assertion or branch keyed on "binary/octet-stream" takes the wrong path. A client that trusts the header rather than the PNG signature also draws the wrong conclusion about how the asset bucket delivers its objects, which is uniform across glyph and sprite assets on real AWS.
Fix: this service's state — the sprite media type the asset-delivery record carries (services/service-com-amazonaws-geomaps-mapsservice/src/state.rs, SPRITE_SHEET_MEDIA_TYPE / AssetDeliveryRecord::sprite_sheet_content_type and the sprite_content_type selector) as consumed by the GetSprites handler's ContentType serialization (src/ops/get_sprites.rs). The sibling sprite INDEX media type (SPRITE_INDEX_MEDIA_TYPE, state.rs:568, "application/json") is NOT graded by any failing check and is not claimed here.
Traces: geo-maps.sprites-returns-valid-png-blob.

## Evidence
Behavioral suite: geo-maps 16/24 passed, 8 mismatched, 0 errored/skipped/unloadable. Seven of the eight mismatches are marked "OWNED by" an open issue and were skipped; this issue covers the one remaining failure.

[mismatch] geo-maps.sprites-returns-valid-png-blob
  Call: get_sprites(FileName="sprites.png", Style="Standard", ColorScheme="Light", Variant="Default")
  Expected: resp["ContentType"].lower() == "binary/octet-stream"
  Actual:   AssertionError: expected Content-Type 'binary/octet-stream' for a sprite PNG blob, got 'image/png'
  (The preceding assertions in the same check PASSED: the response was HTTP 200, the Blob was non-empty, and it carried the PNG magic bytes b"\x89PNG\r\n\x1a\n". Only the announced media type diverges.)

Source of the diverging value in the checkout:
  services/service-com-amazonaws-geomaps-mapsservice/src/state.rs:564  pub const SPRITE_SHEET_MEDIA_TYPE: &str = "image/png";
  services/service-com-amazonaws-geomaps-mapsservice/src/state.rs:592  AssetDeliveryRecord::sprite_sheet_content_type
  services/service-com-amazonaws-geomaps-mapsservice/src/state.rs:605-610  AssetDeliveryRecord::sprite_content_type(SpriteFileKind::Sheet)
  services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_sprites.rs:208-211  reads sprite_content_type into `delivered_as`
  services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_sprites.rs:228  content_type: Some(delivered_as)

Model facts used (smithy_query query="operation", operation="GetSprites", model_path="services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json"): output { Blob @httpPayload, ContentType @httpHeader("Content-Type"), CacheControl @httpHeader("Cache-Control"), ETag @httpHeader("ETag") }; errors: []; http GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}, code 200 (defaulted). The model pins no header value, hence "recorded behavior only" for binary/octet-stream.

## Steps to Reproduce
1. git_clone the repo and boot the emulator (run_behavioral_suite builds and boots it).
2. Point a botocore geo-maps client at the emulator endpoint.
3. Call get_sprites(FileName="sprites.png", Style="Standard", ColorScheme="Light", Variant="Default").
4. Read resp["ContentType"] — it is 'image/png' instead of 'binary/octet-stream'. resp["Blob"] is a valid PNG (magic bytes b"\x89PNG\r\n\x1a\n"), so only the announced media type is wrong.
5. Re-replay geo-maps.sprites-returns-valid-png-blob to confirm the fix.

## Reconciliation, 20261231 — the header direction is SETTLED the other way

The `Content-Type` of the glyph and sprite assets had been flipped between the generic
object media type and the media type of the document each response carries several times,
once per report, because the two corpora record it differently. It is now settled, as
`20261231T100159Z-maps-geo-getglyphs-getsprites-getstaticmap-announce-the-wrong.md` required
before either direction could be closed: the emulator announces the FORMAT of the document
in the payload — `application/protobuf` for a glyph range, `image/png` for a sprite sheet,
`application/json` for a sprite index — and that is what this crate's state now carries.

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

The cause this report filed is therefore NOT a defect of the emulator as it now stands. Do
not flip the header back: a report that asks for the generic type on this operation should be
closed as not-a-defect against the two points above. This report's other causes, where it has
any, are unaffected.

It stays filed as CLOSED rather than reopened: there is nothing left to fix behind it — the
value it asked for is the one the modelled contract contradicts — so the check it is grounded
in is deemed not-a-defect, and reopening it would only invite the next flip. The half of it
that still holds is certified on the wire by this crate's
`tests/all/asset_media_types.rs`: the sheet is a real PNG, carrying the signature in its
bytes, and the header names that format.
