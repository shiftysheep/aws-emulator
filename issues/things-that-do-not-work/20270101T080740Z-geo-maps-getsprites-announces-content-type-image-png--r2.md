Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: geo-maps.sprites-returns-valid-png-blob
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: geo-maps.sprites-returns-valid-png-blob|run#7|AssertionError|assert content_type == "binary/octet-stream", (
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: 8f46ee69ae5a5bef12be6636e81cfa8b1a6dacdd

# geo-maps: GetSprites announces Content-Type image/png for the sprite PNG sheet instead of binary/octet-stream

> _Note: this issue was identified against the code base at commit `8f46ee69ae5a5bef12be6636e81cfa8b1a6dacdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSprites

## Description
One net-new root cause in the geo-maps emulator, grounded in one failing behavioral check. The emulator answers the call with 200 (24/28 geo-maps checks pass in this run), so this is a response-header fidelity report, not a bootstrap gap. The other three failing geo-maps checks in this run are marked OWNED by the two open geo-maps issues (20261030T093746Z-geo-maps-four-fidelity-divergences-in-gettile-getstaticmap.md and 20261231T005135Z-geo-maps-getglyphs-announces-the-glyph-range-as.md) and are skipped here.

=== Cause 1 of 1: the GetSprites success response declares the sprite sheet under the PNG media type instead of the generic object media type ===
AWS: Smithy (services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json) binds GetSpritesResponse$ContentType to the Content-Type header ("Header that represents the format of the response"), GetSpritesResponse$Blob to the HTTP payload and GetSpritesResponse$ETag to ETag; GetSprites is GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName} with success status 200 and models NO errors. FileName is @pattern ^sprites(@2x)?\.(png|json)$. The model pins no media-type STRING for ContentType; its only prose on the formats is on Blob ("image/png or application/json, depending on input"). Recorded behavior only: the behavioral corpus records a GetSprites for FileName=sprites.png, Style=Standard, ColorScheme=Light, Variant=Default returning 200 whose Content-Type is the fixed text "binary/octet-stream" — i.e. the sheet is served as a generic stored object and its PNG-ness is carried by the payload's magic bytes (\x89PNG\r\n\x1a\n), not by the header. That string is fixed text, not derived from any request member.
Emulator: returns ContentType "image/png" for the same request. The handler sets content_type from the selected sprite file kind's stored media type (services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_sprites.rs:220, file.kind.media_type(), from crate::state::assets::SpriteFileKind::media_type), i.e. the media type of the document rather than the generic object media type this corpus records.
Why: a client, cache, CDN or proxy that selects handling by the declared media type sees a media type this recording of Geo Maps never sends, so content-negotiating and pass-through layers behave differently against the emulator than against the recording, and any assertion pinned to the recorded sprite contract fails.
Fix: the Content-Type the GetSprites response is serialized with — the sprite-file media type in this service's state as consumed by the handler (citations under Traces).
IMPORTANT, read before changing anything: this exact header has been flipped between the generic and the typed value repeatedly (fixed issues 20261217T004147Z, 20261219T213107Z, 20261220T101508Z, 20261226T144716Z, 20261226T193047Z, 20261230T134703Z) and was then SETTLED the typed way by 20261231T100159Z-maps-geo-getglyphs-getsprites-getstaticmap-announce-the-wrong.md, on the grounds that the model calls ContentType "the format of the response" and that seven wire steps across three fixtures addressing the sprite/glyph endpoints record the typed values against three steps that record the generic one. This report does NOT overturn that; it records that the behavioral corpus still demands "binary/octet-stream" here and so the two corpora cannot both be satisfied. A fixer should either close this as not-a-defect against that reconciliation, or, if the behavioral corpus is authoritative, change the value in ONE place for glyphs and sprites together — not flip it again per report.
Traces: geo-maps.sprites-returns-valid-png-blob; handler citation services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_sprites.rs:207-223 (media type chosen at :220).

## Evidence
Behavioral suite, this run: geo-maps 24/28 passed, 4 mismatched, 0 errored/skipped/unloadable. Three of the four mismatches are marked OWNED by open geo-maps issues and were skipped; the one below is the only surviving failure.

geo-maps.sprites-returns-valid-png-blob (mismatch):
  resp = client.get_sprites(FileName="sprites.png", Style="Standard", ColorScheme="Light", Variant="Default")
  -> 200, non-empty Blob whose first 8 bytes ARE the PNG signature (that assertion passed), but
  AssertionError: expected Content-Type 'binary/octet-stream' for a sprite PNG blob, got 'image/png'
  (check_geo_maps_sprites_returns_valid_png_blob.py line 27).
  Expected ContentType: "binary/octet-stream" — entirely fixed text, no part taken from the request or state.
  Actual ContentType: "image/png".
  Status (200), error code (none) and payload shape are otherwise as recorded; only the declared media type diverges.

The check's own comment states the contract it pins: "Real AWS serves sprite files generically rather than 'image/png'; the format is verified above via the PNG magic-byte signature, not the header." The contradicting wire evidence is catalogued in the reconciliation note of 20261231T100159Z-maps-geo-getglyphs-getsprites-getstaticmap-announce-the-wrong.md and pinned by services/service-com-amazonaws-geomaps-mapsservice/tests/all/asset_media_types.rs.

## Steps to Reproduce
1. git_clone the repo and boot the emulator (run_behavioral_suite builds and boots it).
2. Point a botocore geo-maps client at the emulator endpoint.
3. resp = client.get_sprites(FileName="sprites.png", Style="Standard", ColorScheme="Light", Variant="Default").
4. Read resp["ContentType"]: it is 'image/png'; the behavioral corpus records 'binary/octet-stream'.
5. resp["Blob"].read() still starts with the PNG signature, so only the declared media type differs.
6. Before changing it, read 20261231T100159Z-maps-geo-getglyphs-getsprites-getstaticmap-announce-the-wrong.md and the wire fixtures it cites (geo-maps-sprites-style-color-variants, geo-maps-sprites-variant-case-sensitive, geo-maps-glyphs-fontstack-unicode-ranges vs geo-maps-vector-basemap-style-workflow) and decide which corpus governs; then re-replay geo-maps.sprites-returns-valid-png-blob plus that crate's tests/all/asset_media_types.rs.
