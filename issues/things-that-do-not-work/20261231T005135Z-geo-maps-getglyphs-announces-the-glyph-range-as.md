Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: geo-maps.glyphs-returns-nonempty-glyph-blob
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: geo-maps.glyphs-returns-nonempty-glyph-blob|run#4|AssertionError|assert resp["ContentType"] == "binary/octet-stream", f"unexpected ContentType {resp.get('ContentType')!r}"
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: f5b3297bc87515ed5f03952e64b05d1253031153

# geo-maps: GetGlyphs announces the glyph range as application/protobuf instead of binary/octet-stream

> _Note: this issue was identified against the code base at commit `f5b3297bc87515ed5f03952e64b05d1253031153`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlyphs

## Description
One net-new root cause in the geo-maps emulator, grounded in a failing behavioral check. The emulator answers the call with 200 (23/28 geo-maps checks pass), so this is a fidelity defect, not a bootstrap gap. Neither open geo-maps issue covers it: 20261030T093746Z-geo-maps-four-fidelity-divergences-in-gettile-getstaticmap.md covers GetTile/GetStaticMap validation-message wording, the GetGlyphs invalid-range 404-vs-ValidationException ROUTING defect (not the success response's headers) and the GetTile vector-tile Content-Type; 20261230T134703Z-geo-maps-getsprites-announces-image-png-for-the.md covers GetSprites' Content-Type and the ContourLines layer name. The four other failing geo-maps checks in this run are marked OWNED by those two issues and are skipped here.

=== Cause 1 of 1: the GetGlyphs success response declares the glyph .pbf under a protobuf media type instead of the generic object media type ===
AWS: Smithy (services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json) binds GetGlyphsResponse$ContentType to the Content-Type header ("Header that represents the format of the response"), GetGlyphsResponse$Blob to the HTTP payload and GetGlyphsResponse$ETag to ETag; GetGlyphs is GET /v2/glyphs/{FontStack}/{FontUnicodeRange} with success status 200 and models NO errors. The model pins no media-type string for ContentType. Recorded behavior only: a GetGlyphs for a supported font stack and a well-formed 256-wide range returns 200 whose Content-Type is the fixed text "binary/octet-stream" — real Geo Maps serves the glyph range as a generic stored object rather than announcing a protobuf media type; the PBF-ness of the body is carried by its bytes, not by the header. That string is fixed text, not derived from FontStack or FontUnicodeRange.
Emulator: returns ContentType "application/protobuf" for the same request. The handler fills content_type from the catalog's asset-delivery record (crate::state::AssetDeliveryRecord::glyph_content_type, read at services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_glyphs.rs:181 and set on the output at :191), i.e. the stored media type of the document kind rather than the generic object media type AWS announces.
Why: a client, cache, CDN or proxy that selects handling by the response's declared media type sees a media type real GetGlyphs never sends, so content-negotiating and pass-through layers behave differently against the emulator than against AWS, and any SDK/stack assertion pinned to the Geo Maps glyph contract fails.
Fix: the Content-Type the GetGlyphs response is serialized with — the glyph_content_type value in this service's state (services/service-com-amazonaws-geomaps-mapsservice/src/state, the asset-delivery record) as consumed by services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_glyphs.rs:181,191. Note the same recording family shows GetSprites announcing its PNG sheet generically too (separate open issue), so whatever single source of truth supplies these object media types should be corrected consistently.
Traces: geo-maps.glyphs-returns-nonempty-glyph-blob.

## Evidence
Behavioral suite: geo-maps 23/28 passed, 5 mismatched, 0 errored/skipped/unloadable. Four of the five mismatches are marked OWNED by the two open geo-maps issues and are skipped; the one below is net-new.

geo-maps.glyphs-returns-nonempty-glyph-blob (mismatch):
  client.get_glyphs(FontStack="Noto Sans Regular", FontUnicodeRange="0-255.pbf") -> 200 with a non-empty Blob, but
  AssertionError: unexpected ContentType 'application/protobuf'
  (check_geo_maps_glyphs_returns_nonempty_glyph_blob.py line 20).
  Expected ContentType: "binary/octet-stream" (fixed text). Actual: "application/protobuf".

Because the check asserts ContentType before it inspects the payload, the remaining assertions of that check were NOT reached and remain unverified: a non-empty ETag header, and that the Blob decodes as a glyph PBF with exactly one stacks entry (field 1) whose name (field 1) is the requested font stack "Noto Sans Regular", whose range (field 2) is "0-255", and whose glyphs (field 3) carry ids within 0-255 including 65 ('A') with a non-empty SDF bitmap (field 2) and positive width/height (fields 3/4). Confirm those while fixing the header.

## Steps to Reproduce
1. git_clone the repo and boot the emulator (run_behavioral_suite builds and boots it).
2. Point a botocore geo-maps client at the emulator endpoint.
3. resp = client.get_glyphs(FontStack="Noto Sans Regular", FontUnicodeRange="0-255.pbf").
4. Read resp["ContentType"]: it is 'application/protobuf' instead of 'binary/octet-stream'.
5. Then read resp["ETag"] and decode resp["Blob"].read() as a glyph PBF and confirm the stack name/range and the 0-255 glyph set (including a glyph for 'A' with a bitmap and non-zero extent) — those assertions were never reached in this run.
6. Re-replay geo-maps.glyphs-returns-nonempty-glyph-blob to confirm the fix.
