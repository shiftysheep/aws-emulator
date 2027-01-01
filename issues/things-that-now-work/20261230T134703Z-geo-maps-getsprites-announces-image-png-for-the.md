Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: geo-maps.sprites-returns-valid-png-blob geo-maps.tile-additional-feature-unknown-value-rejected
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: geo-maps.sprites-returns-valid-png-blob|run#7|AssertionError|assert content_type == "binary/octet-stream", (
Issue-Key: geo-maps.tile-additional-feature-unknown-value-rejected|run#10|AssertionError|assert "contours" in names, f"ContourLines tile has no contours layer: {names!r} (without it: {plain!r})"
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: 531802651ab7ee32ee8cdfbdfff5200bc48ecb4b

# geo-maps: GetSprites announces image/png for the PNG sprite sheet, and GetTile names the ContourLines layer contour_lines instead of contours

> _Note: this issue was identified against the code base at commit `531802651ab7ee32ee8cdfbdfff5200bc48ecb4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSprites, GetTile

## Description
Two net-new root causes in the geo-maps emulator, each grounded in a failing behavioral check. The emulator answers both calls with 200 (24/28 geo-maps checks pass), so these are fidelity defects, not bootstrap gaps. The one open geo-maps issue (20261030T093746Z-geo-maps-four-fidelity-divergences-in-gettile-getstaticmap.md) covers neither: its four causes are validation-message wording for GetTile/GetStaticMap, the GetGlyphs 404-vs-ValidationException routing, and the GetTile Content-Type for vector.basemap — nothing about GetSprites' Content-Type or the name of the layer AdditionalFeatures adds. The two checks it owns (geo-maps.glyphs-invalid-unicode-range-rejected, geo-maps.static-map-mutually-exclusive-params-rejected) are skipped here.

=== Cause 1 of 2: GetSprites serves the sprite SHEET under image/png instead of the generic binary/octet-stream ===
AWS: Smithy (services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json) binds GetSpritesResponse$ContentType to the Content-Type header ("Header that represents the format of the response") and constrains GetSpritesRequest$FileName with @pattern ^sprites(@2x)?\.(png|json)$; the model does NOT state which media-type string the PNG file is announced under (Blob's prose only says the body is "image/png or application/json, depending on input"). Recorded behavior only: a GetSprites for FileName="sprites.png" (Style=Standard, ColorScheme=Light, Variant=Default) returns HTTP 200 whose body carries the PNG magic bytes \x89PNG\r\n\x1a\n and whose Content-Type is the fixed text "binary/octet-stream" — real AWS serves the sprite object generically rather than under the image media type. That string is not request-derived; the PNG-ness of the payload is carried by the bytes, not the header.
Emulator: returns ContentType "image/png" for the same request, because the handler announces the file under the media type of the document kind it chose (crate::state::assets::SpriteFileKind::media_type, used at services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_sprites.rs:218).
Why: a client or cache that keys its handling off the response's declared media type — and any SDK/stack assertion pinned to the Geo Maps sprite contract — sees a media type real GetSprites never sends for the sheet, so content-negotiating or pass-through layers (proxies, CDNs, browser fetches that branch on Content-Type) behave differently against the emulator than against AWS.
Fix: the GetSprites serializer/handler's Content-Type selection — the media type the stored static-asset object is announced under in services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_sprites.rs (the content_type field it fills from SpriteFileKind::media_type in crate::state::assets). The sprite SHEET must be announced generically; keep the sheet/index distinction wherever the recording shows one.
Traces: geo-maps.sprites-returns-valid-png-blob.

=== Cause 2 of 2: GetTile names the layer added by AdditionalFeatures=["ContourLines"] contour_lines, not contours ===
AWS: Smithy models GetTileRequest$AdditionalFeatures as a TileAdditionalFeatureList (@length max 4, @uniqueItems) of the enum TileAdditionalFeature, whose ContourLines member is documented "Map elevation contour lines."; GetTile returns Content-Type application/x-protobuf (an MVT vector tile). The model says nothing about MVT layer names — recorded behavior only: a vector.basemap tile fetched with AdditionalFeatures=["ContourLines"] carries, in addition to every layer the plain tile has, one extra layer whose Tile.layers name (field 3 / field 1) is "contours"; the plain tile for the same z/x/y has no such layer. The layer name is fixed text of the tileset's schema, not derived from the request.
Emulator: serves the extra layer under the name "contour_lines" — the plain tile decodes to ['land','water','landuse','roads','buildings','places','boundaries'] and the ContourLines tile to ['land','water','landuse','roads','buildings','places','boundaries','contour_lines'], so the expected "contours" layer is absent. The name is machine-derived from the enum member by PascalCase→snake_case in crate::state::assets::additional_feature_layer / snake_case (services/service-com-amazonaws-geomaps-mapsservice/src/state/assets.rs:518-538), which happens to agree with the tileset's other layer names but not with the contour layer AWS publishes.
Why: a renderer or style document that reads the contour layer by name (MapLibre source-layer, any client filtering Tile.layers) finds no contour geometry at all against the emulator even though it asked for and was charged for the feature, and the style layers this emulator itself gates on the layer's presence (assets::is_feature_layer, used for contour line width) key off the same wrong spelling.
Fix: the mapping from a TileAdditionalFeature member to the tile layer it adds — crate::state::assets::additional_feature_layer in services/service-com-amazonaws-geomaps-mapsservice/src/state/assets.rs, consumed by vector_tile_bytes and is_feature_layer — must yield the layer name the tileset publishes for ContourLines rather than a purely mechanical snake_case of the member, and the published style's source-layer must follow the same single source of truth so the two cannot drift.
Traces: geo-maps.tile-additional-feature-unknown-value-rejected.

## Evidence
Behavioral suite: 24/28 geo-maps checks passed, 4 mismatched, 0 errored/skipped/unloadable. Two of the four mismatches are marked OWNED by 20261030T093746Z-geo-maps-four-fidelity-divergences-in-gettile-getstaticmap.md and are skipped; the two below are net-new.

Cause 1 — geo-maps.sprites-returns-valid-png-blob (mismatch):
  get_sprites(FileName="sprites.png", Style="Standard", ColorScheme="Light", Variant="Default") -> 200, body begins with the PNG magic bytes (that assertion passed), but
  AssertionError: expected Content-Type 'binary/octet-stream' for a sprite PNG blob, got 'image/png'
  (check_geo_maps_sprites_returns_valid_png_blob.py line 27). Expected ContentType: "binary/octet-stream"; actual: "image/png".

Cause 2 — geo-maps.tile-additional-feature-unknown-value-rejected (mismatch):
  The refusal half of the check passed: get_tile(AdditionalFeatures=["Contours"] / ["Transit","Contours"], Tileset="vector.basemap", Z="10", X="165", Y="360") is refused 400 ValidationException with the expected per-index message and FieldList.
  The positive half failed at line 81:
  AssertionError: ContourLines tile has no contours layer: ['land', 'water', 'landuse', 'roads', 'buildings', 'places', 'boundaries', 'contour_lines'] (without it: ['land', 'water', 'landuse', 'roads', 'buildings', 'places', 'boundaries'])
  i.e. GetTile(AdditionalFeatures=["ContourLines"]) does add exactly one layer, but names it "contour_lines" where AWS names it "contours". ContentType application/x-protobuf and the no-duplicate/superset assertions were satisfied.

## Steps to Reproduce
1. git_clone the repo and boot the emulator (run_behavioral_suite builds and boots it).
2. Point a botocore geo-maps client at the emulator endpoint.
3. Cause 1: resp = client.get_sprites(FileName="sprites.png", Style="Standard", ColorScheme="Light", Variant="Default"). resp["Blob"].read() starts with b"\x89PNG\r\n\x1a\n" as expected, but resp["ContentType"] is 'image/png' instead of 'binary/octet-stream'.
4. Cause 2: plain = client.get_tile(Tileset="vector.basemap", Z="10", X="165", Y="360")["Blob"].read(); resp = client.get_tile(Tileset="vector.basemap", Z="10", X="165", Y="360", AdditionalFeatures=["ContourLines"]). Decode both as Mapbox Vector Tiles and list the names of Tile.layers (field 3, name in field 1): the ContourLines tile adds 'contour_lines' where AWS adds 'contours'.
5. Re-replay geo-maps.sprites-returns-valid-png-blob and geo-maps.tile-additional-feature-unknown-value-rejected to confirm the fix.

## Reconciliation, 20261231 — cause 1's header direction is SETTLED the other way

Cause 2 (the `contours` layer name) stands. Cause 1's direction does not: the `Content-Type`
of the glyph and sprite assets had been flipped between the generic object media type and the
media type of the document each response carries several times, once per report, because the
two corpora record it differently. It is now settled, as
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

Do not flip the header back: a report that asks for the generic type on this operation should
be closed as not-a-defect against the two points above.

Cause 1 stays filed as CLOSED rather than reopened: there is nothing left to fix behind it —
the value it asked for is the one the modelled contract contradicts — so the check it is
grounded in is deemed not-a-defect, and reopening it would only invite the next flip. The half
of it that still holds is certified on the wire by this crate's
`tests/all/asset_media_types.rs`: the sheet is a real PNG, carrying the signature in its
bytes, and the header names that format.
