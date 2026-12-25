Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: geo-maps.glyphs-returns-nonempty-glyph-blob geo-maps.sprites-returns-valid-png-blob
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: geo-maps.glyphs-returns-nonempty-glyph-blob|run#4|AssertionError|assert resp["ContentType"] == "binary/octet-stream", f"unexpected ContentType {resp.get('ContentType')!r}"
Issue-Key: geo-maps.sprites-returns-valid-png-blob|run#7|AssertionError|assert content_type == "binary/octet-stream", (
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: b99505d235480dc6b019fa682e77d2615b72a523

# geo-maps: GetGlyphs and GetSprites report format-specific Content-Type instead of AWS's generic binary/octet-stream

> _Note: this issue was identified against the code base at commit `b99505d235480dc6b019fa682e77d2615b72a523`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlyphs, GetSprites

## Description
Two net-new root causes in the geo-maps emulator's static-asset responses. Both are fidelity defects, not bootstrap gaps: the emulator answers both calls with 200 and a non-empty body, it just labels the body with the wrong media type. The only open geo-maps issue, 20261030T093746Z-geo-maps-four-fidelity-divergences-in-gettile-getstaticmap.md, covers GetTile/GetStaticMap/GetGlyphs refusal wording and the GetTile vector Content-Type; it does NOT cover either cause below (neither failing check is marked OWNED by it), so they are filed here. The two causes do share a theme — Geo Maps serves these asset routes generically, as opaque objects of its asset bucket, rather than announcing the document format — but they live in two different places in the emulator and each must be closed on its own.

=== Cause 1 of 2: GetGlyphs returns Content-Type 'application/protobuf' instead of 'binary/octet-stream' ===
AWS: Smithy (services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json) binds GetGlyphsResponse$ContentType to the Content-Type header and documents it only as "Header that represents the format of the response"; the model does not pin a value, so this is recorded behavior only: real GetGlyphs serves a glyph range as an opaque asset object and the recorded response carries Content-Type "binary/octet-stream" (fixed text, not derived from the request) together with a non-empty ETag and a glyph PBF body. The format is carried by the body (the protobuf itself), not by the header.
Emulator: returns Content-Type "application/protobuf" for GetGlyphs(FontStack="Noto Sans Regular", FontUnicodeRange="0-255.pbf"), i.e. the media type of the document rather than the generic asset media type AWS reports.
Why: a client or cache keyed on the response media type sees a type real Geo Maps never emits; code that branches on Content-Type to decide whether a glyph range is an opaque asset (and style/renderer stacks and tests pinned to the AWS contract) takes the wrong branch. Because the check fails on the header, the glyph PBF body assertions behind it (exactly one Tile stack whose name equals the requested FontStack and whose range is "0-255", glyph ids inside 0-255 including 65 for 'A', with an SDF bitmap and non-zero width/height) were never reached and must be confirmed while fixing this.
Fix: the glyph asset's media type in this service's state (crate::state::assets GLYPH_CONTENT_TYPE, as consumed by the GetGlyphs handler when it fills GetGlyphsOutput.content_type); see Traces for file/line citations.
Traces: geo-maps.glyphs-returns-nonempty-glyph-blob. Component: services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_glyphs.rs:182 (content_type: Some(assets::GLYPH_CONTENT_TYPE.to_string())).

=== Cause 2 of 2: GetSprites returns Content-Type 'image/png' instead of 'binary/octet-stream' ===
AWS: Smithy binds GetSpritesResponse$ContentType to the Content-Type header; the member doc says only "Header that represents the format of the response", and the Blob doc notes the body is "the sprite sheet or JSON offset file (image/png or application/json, depending on input)" — a description of the document, not of the header value. Recorded behavior only: real GetSprites(FileName="sprites.png", Style="Standard", ColorScheme="Light", Variant="Default") returns 200 with Content-Type "binary/octet-stream" (fixed text) and a body whose first eight bytes are the PNG signature \x89PNG\r\n\x1a\n — the format is verified by the magic bytes, not announced in the header.
Emulator: returns Content-Type "image/png" for that same request, choosing the media type per FileName extension instead of serving the sprite file as a generic asset object.
Why: clients that assert or dispatch on the documented API contract for sprite responses diverge from real AWS; anything that treats "image/png" as proof of a rendered image, or that expects the opaque asset type on both of a sheet's paired files, behaves differently against the emulator than against the service.
Fix: the per-file media type the GetSprites handler reports (crate::state::assets::SpriteFileKind::content_type(), consumed when GetSpritesOutput.content_type is filled); see Traces for file/line citations.
Traces: geo-maps.sprites-returns-valid-png-blob. Component: services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_sprites.rs:217 (content_type: Some(file.kind.content_type().to_string())).

## Evidence
Behavioral suite: geo-maps 16/24 passed, 8 mismatched, 0 errored/skipped/unloadable. Six of the eight failures are marked OWNED by 20261030T093746Z-geo-maps-four-fidelity-divergences-in-gettile-getstaticmap.md and are skipped; the two below are not owned by any open issue.

Cause 1 — geo-maps.glyphs-returns-nonempty-glyph-blob:
  call: get_glyphs(FontStack="Noto Sans Regular", FontUnicodeRange="0-255.pbf")
  expected: resp["ContentType"] == "binary/octet-stream"
  actual:   AssertionError: unexpected ContentType 'application/protobuf'
  (status 200 and a non-empty blob; the ETag and glyph-PBF structural assertions after the header assertion were not reached.)

Cause 2 — geo-maps.sprites-returns-valid-png-blob:
  call: get_sprites(FileName="sprites.png", Style="Standard", ColorScheme="Light", Variant="Default")
  expected: resp["ContentType"].lower() == "binary/octet-stream"
  actual:   AssertionError: expected Content-Type 'binary/octet-stream' for a sprite PNG blob, got 'image/png'
  (the blob itself passed the PNG magic-byte check, so only the header diverges.)

## Steps to Reproduce
1. git_clone the repo and boot the emulator (run_behavioral_suite builds and boots it).
2. Point a botocore geo-maps client at the emulator endpoint.
3. Cause 1: call get_glyphs(FontStack="Noto Sans Regular", FontUnicodeRange="0-255.pbf") and read resp["ContentType"] — it is 'application/protobuf' instead of 'binary/octet-stream'. Then read resp["ETag"] and decode resp["Blob"] as a glyph PBF and confirm it carries exactly one stack named "Noto Sans Regular" with range "0-255" and glyphs in 0-255 (including id 65 with a non-empty SDF bitmap and non-zero width/height) — those assertions sit behind the header check and are currently unverified.
4. Cause 2: call get_sprites(FileName="sprites.png", Style="Standard", ColorScheme="Light", Variant="Default") and read resp["ContentType"] — it is 'image/png' instead of 'binary/octet-stream'; resp["Blob"] already begins with the PNG signature.
5. Re-replay geo-maps.glyphs-returns-nonempty-glyph-blob and geo-maps.sprites-returns-valid-png-blob to confirm the fix.
