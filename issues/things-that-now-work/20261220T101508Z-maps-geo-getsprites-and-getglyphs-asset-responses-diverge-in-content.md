Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-vector-basemap-style-workflow
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-vector-basemap-style-workflow
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetSprites|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetGlyphs|2xx->2xx|$headers.content-type
Issue-Related: 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md
Issue-Related: 20261208T171419Z-maps-geo-getglyphs-and-getsprites-serve-synthesized-asset-bytes-instead.md
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: b6683ec03b75b0978c7f52f811c3888bfef9f182

# GetSprites and GetGlyphs asset responses diverge in Content-Type and in payload content

> _Note: this issue was identified against the code base at commit `b6683ec03b75b0978c7f52f811c3888bfef9f182`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSprites, GetGlyphs

## Description
The three asset fetches a basemap client makes after loading a style descriptor — the sprite sheet, the sprite index and a glyph range — all answer 200 but diverge from the recorded AWS responses, each on both the Content-Type header and the payload. All three are deterministic published assets addressed purely by path labels, so the recorded media type and bytes are the requirement for a given set of labels. There are 3 causes in this issue and all three must be closed.

Related but not covering: 20261208T171419Z-maps-geo-getglyphs-and-getsprites-serve-synthesized-asset-bytes-instead.md (open) is about the glyph/sprite-sheet bytes of the geo-maps-glyphs-fontstack-unicode-ranges and geo-maps-sprites-style-color-variants fixtures — those steps now PASS, while the three clusters below are reported with owned_by=[] and stub_path="", i.e. no open issue carries their replay key. 20261219T213107Z-geo-maps-getglyphs-and-getsprites-report-format-specific.md (open) is a BEHAVIORAL issue about the same two Content-Type values seen through the SDK; it carries no wire replay key, so these wire clusters are not gated by it and are filed here. 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md (open) OWNS the sprite-index cluster of fixture geo-maps-sprites-style-color-variants#task#3, which is therefore skipped — it does not own the distinct cluster in Cause 2.

=== Cause 1 of 3: GetSprites sprites.png returns a generated sheet labelled image/png instead of the published atlas labelled binary/octet-stream ===
AWS: Smithy (services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json): GetSprites, GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}, http code 200; input FileName (@httpLabel, @required, @pattern ^sprites(@2x)?\.(png|json)$), Style (MapStyle enum, @httpLabel, @required), ColorScheme and Variant (@httpLabel, @required); output GetSpritesResponse members Blob (@httpPayload), Content-Type, Cache-Control, ETag (@httpHeader); no modeled errors. The model pins no header value and says nothing about the bytes, so this is recorded behavior only: AWS serves the sprite atlas for that (Style, ColorScheme, Variant) as an opaque asset object — Content-Type is the fixed text 'binary/octet-stream' (not derived from FileName), and the body is the published PNG, byte-identical on every call, so its recorded length and sha256 are the requirement for those labels.
Emulator: 200 with Content-Type 'image/png' — the media type of the document, chosen from the FileName extension — and a body of 2830 bytes (sha256 b1f789f2bb27278e05e1766b2aec23af2f544f816dccc1f03f35ec60836d82a4) where the published atlas for these labels is 120949 bytes (sha256 79fb0e71750a9b00152aaae4966e8e2e0b868ecd04bde28e6fef72baf85749cd) — roughly 2% of the asset, i.e. a rendered placeholder sheet.
Why: a renderer blits fixed x/y/width/height rectangles out of this image using the companion sprites.json. A sheet of a different size means every icon lookup lands on the wrong pixels or outside the bitmap, so road shields and POI icons come out blank or as fragments of other icons. A cache or client keyed on the response media type additionally sees a type real Geo Maps never emits, and the ETag names content that is not the asset.
Fix: the GetSprites handler's payload branch for the .png FileName values and the media type it reports — serve the stored sheet bytes for the requested (Style, ColorScheme, Variant) and report the generic asset media type instead of rendering a sheet and labelling it per extension. See Traces for file/line citations.
Traces: geo-maps-vector-basemap-style-workflow#task#2 (GetSprites, 200->200). Component: services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_sprites.rs:207 (`assets::SpriteFileKind::Sheet => assets::render_sprite_sheet(&layout)`) and :217 (`content_type: Some(file.kind.content_type().to_string())`).

=== Cause 2 of 3: GetSprites sprites.json reports a uniform icon box and drifting atlas offsets ===
AWS: same Smithy binding as Cause 1; for the .json forms of FileName the body is the published sprite index that describes the companion sheet. Recorded behavior only: each entry's width/height is that icon's own published footprint (the recording has 30x30 plates, 34x34 hazmat plates and other per-icon sizes) and x/y are its packed position in the published atlas, so a run of entries whose boxes are reported too small shifts the x of every entry packed after them.
Emulator: 200 with every reported entry at a uniform 24x24 box and the offsets after each mis-sized run shifted left. Examples: $.shield-hgv-general_truck_restriction width/height expected 30/30, got 24/24; $.shield-hgv-hazmat_corrosive_usa width/height expected 34/34, got 24/24 and x expected 1148, got 1124; $.shield-hgv-hazmat_explosives_usa x expected 1182, got 1148; $.shield-hgv-hazmat_flammable_usa x expected 1250, got 1196 — the drift grows along the sheet and continues through the shield-*, truck-*, train, taxi, theater, toll-booth, stadium, swimming, ski and shopping entries. The same cluster also reports $headers.content-type diverging (the index is labelled application/json rather than the generic asset type, same root as Cause 1's header half).
Why: the index IS the icon geometry — a client uses each entry's x/y/width/height to cut the icon out of the sheet. A uniform box plus shifted offsets means every icon after the first mis-sized entry is cut from the wrong place, so shields render cropped or overlapping even when the sheet itself is correct.
Fix: the sprite-index builder in the geomaps crate's asset layer must report each icon's published footprint and packed offset rather than laying the sheet out on a constant grid; the handler's media type for the index belongs with Cause 1's fix.
Traces: geo-maps-vector-basemap-style-workflow#task#3 (GetSprites, 200->200). Component: services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_sprites.rs:205-208 (`assets::layout_sprites(&sheet, file.pixel_ratio)` then `assets::sprite_index_json(&layout)`).

=== Cause 3 of 3: GetGlyphs returns a generated glyph range labelled application/protobuf instead of the published range labelled binary/octet-stream ===
AWS: Smithy: GetGlyphs, GET /v2/glyphs/{FontStack}/{FontUnicodeRange}, http code 200; input FontStack (@httpLabel, @length max 1000, @required) and FontUnicodeRange (@httpLabel, @length max 50, @pattern ^[0-9]+-[0-9]+\.pbf$, @required); output GetGlyphsResponse members Blob (@httpPayload), Content-Type, Cache-Control, ETag (@httpHeader); no modeled errors. Recorded behavior only for both the header and the bytes: AWS serves the published SDF glyph range for that (FontStack, FontUnicodeRange) as an opaque asset — Content-Type is the fixed text 'binary/octet-stream' and the body is the immutable range asset, so its recorded length and sha256 are the requirement for those labels.
Emulator: 200 with Content-Type 'application/protobuf' and a body of 139603 bytes (sha256 9044c401cc493f75b5832ff33eeb9f53e43875fa2605dcab75395a88d2e5c2aa) where the published range for these labels is 79062 bytes (sha256 6caf4cd6cd7527a06080129bc7c98d62f61a86691a38658afef79f86fe6a3a39) — about 1.8x the asset, i.e. a synthesized PBF. The sibling fixture geo-maps-glyphs-fontstack-unicode-ranges now passes, so the defect survives for the font stack/range this workflow requests.
Why: the client parses this payload as a protobuf SDF glyph range and reads each glyph's bitmap and advance metrics from it. Bytes that are not the published range make label layout wrong where the parse succeeds and abort tile rendering where it does not; anything caching on the returned ETag caches content that does not correspond to the asset it names, and a consumer branching on the media type sees one AWS never emits.
Fix: the GetGlyphs handler's payload source and reported media type in the geomaps crate — read the stored glyph-range asset keyed by (FontStack, FontUnicodeRange) and hand it to the @httpPayload serializer unmodified, with the generic asset media type.
Traces: geo-maps-vector-basemap-style-workflow#task#4 (GetGlyphs, 200->200). Component: services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_glyphs.rs (the `content_type: Some(assets::GLYPH_CONTENT_TYPE...)` fill and the glyph-body generator it serves).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 4 fixtures, 12 steps, 5 passed, 7 mismatched, 0 errored/blocked, score 41.7%; emulator_up=true, bootstrap_signal=false. Three of the seven clusters are the asset routes below; all three report stub_path="" and owned_by=[].

Cause 1 — divergence_key service=maps.geo|GetSprites|status=200->200|keys=$.__wire_length__,$.__wire_sha256__,$headers.content-type; fixture geo-maps-vector-basemap-style-workflow step task#2 (affected: geo-maps-vector-basemap-style-workflow#task#2; affected_count 1):
  expected status 200, actual status 200
  $.__wire_sha256__: expected '79fb0e71750a9b00152aaae4966e8e2e0b868ecd04bde28e6fef72baf85749cd', got 'b1f789f2bb27278e05e1766b2aec23af2f544f816dccc1f03f35ec60836d82a4'
  $.__wire_length__: expected 120949, got 2830
  $headers.content-type: expected 'binary/octet-stream', got 'image/png'

Cause 2 — divergence_key service=maps.geo|GetSprites|status=200->200|keys=$.shield-hgv-*.width/.height/.x, ... ,$headers.content-type; fixture geo-maps-vector-basemap-style-workflow step task#3 (affected: geo-maps-vector-basemap-style-workflow#task#3; affected_count 1):
  expected status 200, actual status 200
  $.shield-hgv-general_truck_restriction.width/.height: expected 30/30, got 24/24
  $.shield-hgv-general_truck_restriction_usa.x: expected 1058, got 1052
  $.shield-hgv-hazmat_any_jpn.width/.height: expected 30/30, got 24/24; .x expected 1088, got 1076
  $.shield-hgv-hazmat_any_usa.x: expected 1118, got 1100
  $.shield-hgv-hazmat_corrosive_usa.width/.height: expected 34/34, got 24/24; .x expected 1148, got 1124
  $.shield-hgv-hazmat_explosives_usa.x: expected 1182, got 1148
  $.shield-hgv-hazmat_explosivesandflammable_usa.x: expected 1216, got 1172
  $.shield-hgv-hazmat_flammable_usa.x: expected 1250, got 1196
  ... continuing through shield-hgv-hazmat_*, height/length/weight/width_restriction*, shield-kite-*, shield-mashreq, shield-rectangle-*, shield-sadc, truck-parking, truck-services, truck-weigh-station, train, taxi, theater, toll-booth, stadium, swimming, ski, shopping; plus $headers.content-type.
  (The equivalent cluster of fixture geo-maps-sprites-style-color-variants#task#3 IS owned by 20261208T094500Z-...-the-plates-after-the-blue-pentagon-... and was skipped; this one is unowned.)

Cause 3 — divergence_key service=maps.geo|GetGlyphs|status=200->200|keys=$.__wire_length__,$.__wire_sha256__,$headers.content-type; fixture geo-maps-vector-basemap-style-workflow step task#4 (affected: geo-maps-vector-basemap-style-workflow#task#4; affected_count 1):
  expected status 200, actual status 200
  $.__wire_sha256__: expected '6caf4cd6cd7527a06080129bc7c98d62f61a86691a38658afef79f86fe6a3a39', got '9044c401cc493f75b5832ff33eeb9f53e43875fa2605dcab75395a88d2e5c2aa'
  $.__wire_length__: expected 79062, got 139603
  $headers.content-type: expected 'binary/octet-stream', got 'application/protobuf'

No status, error code or error message diverges in any cause — every expected and actual status is 200 and these operations model no errors. The lengths, sha256 values and icon boxes/offsets are properties of the published assets addressed by the path labels, not per-run values: re-requesting the same labels returns the same diverging response.

## Steps to Reproduce
1. git_clone the repo; the emulator is built and booted from that checkout.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus) and look at the three maps.geo asset clusters of fixture geo-maps-vector-basemap-style-workflow.
3. Cause 1: replay step task#2 — GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.png for the labels the fixture's style descriptor (task#1) points at. Read the Content-Type header: it is 'image/png' instead of 'binary/octet-stream'. Measure the body: 2830 bytes (sha256 b1f789f2...836d82a4) against the recorded 120949 bytes (sha256 79fb0e71...f85749cd).
4. Cause 2: replay step task#3 — the same path with FileName=sprites.json. Read the Content-Type header (not 'binary/octet-stream') and compare the index entries against the recording: every entry is reported at a 24x24 box (recorded 30x30 and 34x34 for the HGV plates) and the x offsets after each mis-sized run are shifted left by a growing amount (e.g. shield-hgv-hazmat_flammable_usa.x 1196 instead of 1250).
5. Cause 3: replay step task#4 — GET /v2/glyphs/{FontStack}/{FontUnicodeRange} for the fixture's font stack and range. Content-Type is 'application/protobuf' instead of 'binary/octet-stream' and the body is 139603 bytes (sha256 9044c401...d2e5c2aa) against the recorded 79062 bytes (sha256 6caf4cd6...fe6a3a39).
6. All three are fixed assets, so re-running a step returns the same diverging response; after the fix each step's Content-Type must be 'binary/octet-stream' and each body must match the recorded length/sha256 (Cause 2: each index entry's published width/height/x/y). Re-replay geo-maps-vector-basemap-style-workflow#task#2, #task#3 and #task#4 to confirm.
