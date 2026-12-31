Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-glyphs-fontstack-unicode-ranges
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-glyphs-fontstack-unicode-ranges geo-maps-sprites-style-color-variants geo-maps-sprites-variant-case-sensitive geo-maps-static-map-compact-overlay-length geo-maps-static-map-label-size-enum geo-maps-static-map-political-view-pattern geo-maps-static-map-zoom-range
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetGlyphs|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetSprites|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetStaticMap|2xx->2xx|$headers.content-type
Issue-Related: 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: 0ba58420d03e215ec5106c1464d88787ed737350

# maps.geo: GetGlyphs/GetSprites/GetStaticMap announce the wrong Content-Type and the sprites.json index geometry diverges (4 causes)

> _Note: this issue was identified against the code base at commit `0ba58420d03e215ec5106c1464d88787ed737350`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlyphs, GetSprites, GetStaticMap

## Description
Four net-new root causes in the maps.geo (geo-maps) static-asset delivery path, each grounded in a wire divergence cluster of the simparity-wire-aws-v1 corpus. The emulator answers every one of these calls 200 (28/48 corpus steps pass, emulator_up=true), so these are fidelity defects, not a bootstrap gap. Three of the four are about the media type the asset response is ANNOUNCED under; the fourth is the content of the sprite index document. Seven other divergence clusters in this run are marked OWNED by open issues (GetStyleDescriptor style document x3, GetSprites/GetGlyphs synthesized asset bytes x2, GetSprites sprite-index for the vector-basemap workflow, GetStyleDescriptor sprite URL) and are skipped here.

=== Cause 1 of 4: GetGlyphs announces the glyph range as binary/octet-stream instead of the protobuf media type the recordings show ===
AWS: Smithy (services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json) binds GetGlyphsResponse$ContentType to the Content-Type header, GetGlyphsResponse$Blob to the HTTP payload, and models GetGlyphs as GET /v2/glyphs/{FontStack}/{FontUnicodeRange} with success code 200 and NO errors; FontUnicodeRange is @pattern ^[0-9]+-[0-9]+\.pbf$. The model pins no media-type string. Recorded behavior only: every recorded GetGlyphs 200 for a supported font stack and a well-formed <start>-<end>.pbf range announces Content-Type 'application/protobuf'. That string is fixed text of the response contract — it is not derived from FontStack or FontUnicodeRange, and it does not vary across the three recorded ranges.
Emulator: answers the same requests 200 but announces Content-Type 'binary/octet-stream'.
Why: any client, cache, CDN or proxy that selects handling by the declared media type (and any SDK/stack assertion pinned to the Geo Maps glyph contract) sees a media type the recorded service never sends, so content-negotiating and pass-through layers behave differently against the emulator than against the recording.
Fix: the Content-Type the GetGlyphs response is serialized with — the glyph media-type source of truth in this service's asset state as consumed by the GetGlyphs handler (services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_glyphs.rs, the content_type it fills from the asset-delivery record in src/state).
RECONCILE FIRST: open behavioral issue 20261231T005135Z-geo-maps-getglyphs-announces-the-glyph-range-as.md asserts the OPPOSITE direction for this exact header (it says AWS serves 'binary/octet-stream' and the emulator wrongly served 'application/protobuf'). The emulator now serves 'binary/octet-stream', so this wire corpus and that issue cannot both be satisfied. Do not flip the header back and forth: settle which value the recorded wire responses carry (this corpus records 'application/protobuf' on all three steps) and make both corpora agree before closing either.
Traces: geo-maps-glyphs-fontstack-unicode-ranges#task#1, #task#2, #task#3.

=== Cause 2 of 4: GetSprites announces the sprite SHEET as binary/octet-stream instead of the image media type the recordings show ===
AWS: Smithy binds GetSpritesResponse$ContentType to the Content-Type header and GetSpritesResponse$Blob to the payload; GetSprites is GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName} with FileName @pattern ^sprites(@2x)?\.(png|json)$, success 200, no modeled errors. The model pins no media-type string. Recorded behavior only: a GetSprites for a .png FileName returns 200 announcing Content-Type 'image/png' — fixed text keyed off the requested file's kind (the .png member of the FileName pattern), identical across styles, colour schemes and variants in the recordings.
Emulator: answers 200 announcing 'binary/octet-stream' for the same .png requests.
Why: same client/proxy/CDN consequence as Cause 1 — a consumer that branches on the declared media type never recognises the sheet as an image.
Fix: the GetSprites handler/serializer's Content-Type selection (services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_sprites.rs, the content_type filled from the sprite file kind in src/state/assets.rs); keep the sheet (.png) / index (.json) distinction the recordings show.
RECONCILE FIRST: open behavioral issue 20261230T134703Z-geo-maps-getsprites-announces-image-png-for-the.md asserts the opposite direction for this same header; see the reconciliation note in Cause 1 — this corpus records 'image/png' on all three steps of this cluster.
Traces: geo-maps-sprites-style-color-variants#task#1, #task#2, geo-maps-sprites-variant-case-sensitive#task#1.

=== Cause 3 of 4: the sprites.json index publishes synthesized uniform plate geometry instead of the published per-icon frames ===
AWS: the model says nothing about the index document's contents (GetSpritesResponse$Blob is an opaque payload; the prose only notes the body is the PNG or the JSON index depending on FileName). Recorded behavior only: the sprites.json index for a style/colour-scheme/variant is the published sprite catalogue — each icon entry carries the frame of THAT icon in the sheet (its own width and height) and an x offset that is the running sum of the widths of the icons packed before it. Variable-width plates differ from one another (for example the recorded shield rectangle plates are wider than the square glyph cells, and the long/xlong variants wider still), and every x offset downstream of such a plate follows from those widths.
Emulator: serves an index whose entries are a synthesized uniform grid — the variable-width shield plates are emitted at the generic cell width/height instead of their published extents, and because the widths are wrong every subsequent x offset is wrong too, so the divergence propagates through the whole tail of the index (shield plates, then shopping/ski/stadium/swimming/taxi/theater/toll-booth/train/truck-* entries). The step's response also diverges on the Content-Type header in the same cluster (Cause 2's defect, same request family).
Why: a renderer that blits an icon using the index's width/height/x crops or smears every affected sprite — the icon drawn is not the icon the style asked for — so maps rendered against the emulator are visibly wrong even though the sheet bytes are served 200.
Fix: the sprite sheet/index generator in this service's state (services/service-com-amazonaws-geomaps-mapsservice/src/state/assets.rs) must emit each icon's published frame and derive x from the real packing, rather than laying every entry out on a fixed-size grid; the sheet bytes and the index must come from one source of truth so they cannot disagree.
NOT COVERED by the open issue it resembles: 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md carries the vector-basemap-workflow cluster (geo-maps-vector-basemap-style-workflow#task#3, which the replay marks OWNED and which is skipped here); the cluster filed here is a separate, unowned cluster covering the style/colour-variant request family with a wider diverging key set.
Traces: geo-maps-sprites-style-color-variants#task#3.

=== Cause 4 of 4: GetStaticMap announces image/jpeg for the rendered map image instead of the PNG media type the recordings show ===
AWS: Smithy binds GetStaticMapResponse$ContentType to the Content-Type header and GetStaticMapResponse$Blob to the payload; GetStaticMap is GET /v2/static/{FileName} with FileName @pattern ^map(@2x)?$, success 200, errors AccessDeniedException(403)/ValidationException(400)/ThrottlingException(429)/InternalServerException(500). There is NO format/media-type selector anywhere in the request (no such httpQuery member), so the media type is fixed by the operation, not chosen by the caller. Recorded behavior only: every recorded GetStaticMap 200 — across compact-overlay, label-size, political-view and zoom request shapes — announces Content-Type 'image/png'.
Emulator: announces 'image/jpeg' on all six of those recorded steps.
Why: a client that decodes or stores the body by its declared media type writes a .jpeg that is not a JPEG (or fails to decode it), and browsers/CDNs keyed on the header mishandle the image; because no request member can select the format, no caller can work around it.
Fix: the GetStaticMap handler/serializer's Content-Type selection (services/service-com-amazonaws-geomaps-mapsservice/src/ops/get_static_map.rs and the static-map media type in src/state), which must announce the same media type the rendered payload actually is, for both map and map@2x.
Traces: geo-maps-static-map-compact-overlay-length#task#1, geo-maps-static-map-label-size-enum#task#1, #task#4, geo-maps-static-map-political-view-pattern#task#1, geo-maps-static-map-zoom-range#task#1, #task#2.

## Evidence
Wire replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 15 fixtures replayed, 48 steps, 28 passed, 20 mismatched, 0 errored, 0 blocked, score 58.3%, emulator_up=true, bootstrap_signal=false, 11 divergence clusters. The four clusters below carry an empty owned_by and an empty stub_path (net-new); the other seven are owned by open issues.

Cause 1 — geo-maps-glyphs-fontstack-unicode-ranges#task#1 (mismatch, status 200 -> 200, 3 steps in cluster):
  $headers.content-type: value_mismatch (expected 'application/protobuf', got 'binary/octet-stream')
  divergence_key: service=maps.geo|GetGlyphs|status=200->200|keys=$headers.content-type
  Fixed text of the expected header: the whole value 'application/protobuf'; no part of it is request-derived.

Cause 2 — geo-maps-sprites-style-color-variants#task#1 (mismatch, 200 -> 200, 3 steps in cluster: #task#1, #task#2, geo-maps-sprites-variant-case-sensitive#task#1):
  $headers.content-type: value_mismatch (expected 'image/png', got 'binary/octet-stream')
  divergence_key: service=maps.geo|GetSprites|status=200->200|keys=$headers.content-type
  Fixed text: 'image/png' for any FileName matching ^sprites(@2x)?\.png$.

Cause 3 — geo-maps-sprites-style-color-variants#task#3 (mismatch, 200 -> 200, 1 step), sprites.json index, 42 diverging keys including $headers.content-type. Representative entries (expected -> actual), illustrating the uniform-grid synthesis rather than being themselves the requirement:
  $.shield-rectangle-green.width 30 -> 20, $.shield-rectangle-green.x 405 -> 384
  $.shield-rectangle-white.width 26 -> 20, $.shield-rectangle-white.height 16 -> 20, $.shield-rectangle-white.x 605 -> 549
  $.shield-rectangle-green-long.width 48 -> 27, $.shield-rectangle-white-long.width 42 -> 27
  $.shield-kite-white-long.height 23 -> 20, $.shield-white-red-square-kite.width 23 -> 20 / .height 26 -> 20
  $.shield-hgv-speed_limit.x 1877 -> 1876, $.shield-hgv-trailer_restriction.x 1907 -> 1906 (one-pixel drift carried forward from an earlier wrong width)
  plus every following entry's x (shopping, ski, stadium, swimming, taxi, theater, toll-booth, train, truck-parking, truck-services, truck-weigh-station).
  The requirement is the relation — each entry's width/height is the icon's own published frame and x is the running sum of preceding widths — not these particular numbers.

Cause 4 — geo-maps-static-map-compact-overlay-length#task#1 (mismatch, 200 -> 200, 6 steps in cluster):
  $headers.content-type: value_mismatch (expected 'image/png', got 'image/jpeg')
  divergence_key: service=maps.geo|GetStaticMap|status=200->200|keys=$headers.content-type
  Affected: geo-maps-static-map-compact-overlay-length#task#1, geo-maps-static-map-label-size-enum#task#1 and #task#4, geo-maps-static-map-political-view-pattern#task#1, geo-maps-static-map-zoom-range#task#1 and #task#2 — i.e. the header is wrong for every recorded static-map request shape, not one parameterisation.

## Steps to Reproduce
1. git_clone the repo; the emulator is built and booted from the checkout.
2. replay_wire_corpus() against trace set simparity-wire-aws-v1.
3. Cause 1: replay geo-maps-glyphs-fontstack-unicode-ranges step task#1 (GET /v2/glyphs/{FontStack}/{FontUnicodeRange} for a supported font stack and a well-formed N-M.pbf range). The response is 200 but its Content-Type header is 'binary/octet-stream' where the recording has 'application/protobuf'. Steps task#2 and task#3 of the same fixture diverge identically.
4. Cause 2: replay geo-maps-sprites-style-color-variants step task#1 (GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.png). 200 with Content-Type 'binary/octet-stream' instead of 'image/png'; same for task#2 and for geo-maps-sprites-variant-case-sensitive#task#1.
5. Cause 3: replay geo-maps-sprites-style-color-variants step task#3 (the sprites.json index for the same style/colour-scheme/variant) and compare the index entries: the variable-width shield plates are emitted at the generic cell width/height and every x offset after them is shifted accordingly; the step also diverges on Content-Type.
6. Cause 4: replay geo-maps-static-map-compact-overlay-length step task#1 (GET /v2/static/map with the recorded query) and read the Content-Type header: 'image/jpeg' instead of 'image/png'. Repeat with geo-maps-static-map-label-size-enum#task#1/#task#4, geo-maps-static-map-political-view-pattern#task#1 and geo-maps-static-map-zoom-range#task#1/#task#2.
7. After fixing, re-replay all of: geo-maps-glyphs-fontstack-unicode-ranges#task#1, geo-maps-sprites-style-color-variants#task#1, geo-maps-sprites-style-color-variants#task#3 and geo-maps-static-map-compact-overlay-length#task#1 — all four causes must pass before closing; reconcile Causes 1 and 2 with the two open behavioral issues named in the description so the header is not flipped back.
