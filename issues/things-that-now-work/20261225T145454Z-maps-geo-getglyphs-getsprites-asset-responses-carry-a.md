Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-glyphs-fontstack-unicode-ranges
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-glyphs-fontstack-unicode-ranges geo-maps-sprites-style-color-variants
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetGlyphs|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetSprites|2xx->2xx|$headers.content-type
Issue-Related: 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: 8a7530ccc4d7305690247705d9796c6efc4abd7b

# maps.geo: GetGlyphs/GetSprites asset responses carry a placeholder Content-Type and a mis-sized sprite index

> _Note: this issue was identified against the code base at commit `8a7530ccc4d7305690247705d9796c6efc4abd7b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSprites

## Description
Three net-new maps.geo causes, all in the GeoMaps asset-serving path (GetGlyphs and GetSprites). The shared fault is that the asset responses are described generically rather than from the asset the request names: the Content-Type header is a fixed placeholder instead of the media type of the payload, and the sprites.json index describes a uniform synthetic grid instead of the sheet actually served. A fixer must close ALL THREE causes before submitting.

=== Cause 1 of 3: GetGlyphs answers 200 with Content-Type 'binary/octet-stream' instead of 'application/protobuf' ===
AWS: Smithy (services/service-com-amazonaws-geomaps-mapsservice) binds GetGlyphsResponse$ContentType to the HTTP header `Content-Type` (httpHeader: "Content-Type") and GetGlyphsResponse$Blob to httpPayload; the operation is GET /v2/glyphs/{FontStack}/{FontUnicodeRange} with GetGlyphsRequest$FontUnicodeRange constrained by @pattern ^[0-9]+-[0-9]+\.pbf$, i.e. the payload is a MapLibre/Mapbox glyph protobuf range. The model does not enumerate the header's value, so for the exact token this is recorded behavior only: the recording shows AWS answering status 200 with `Content-Type: application/protobuf`. The whole header value is fixed text for this operation - there is no variable part taken from the request.
Emulator: answers status 200 (status itself matches) but sets `Content-Type: binary/octet-stream`.
Why: a client relying on AWS's behavior reads GetGlyphsResponse$ContentType, or lets a GL renderer sniff the media type, to decide the range is a glyph protobuf. 'binary/octet-stream' is not a protobuf media type, so a renderer that validates the type rejects the font range and no map labels are drawn; a CDN or cache keyed on content type also stores the range under the wrong type.
Fix: the GetGlyphs handler's response serializer - the ContentType output member / `Content-Type` header must be set from the asset kind the operation serves (the glyph PBF payload), not left at a generic binary default.
Traces: geo-maps-glyphs-fontstack-unicode-ranges#task#1 (cluster representative; #task#2 and #task#3 of the same fixture are the cluster's other members).

=== Cause 2 of 3: GetSprites answers 200 with Content-Type 'binary/octet-stream' instead of 'image/png' for a .png FileName ===
AWS: Smithy binds GetSpritesResponse$ContentType to the HTTP header `Content-Type` and GetSpritesResponse$Blob to httpPayload; GetSpritesRequest$FileName is constrained by @pattern ^sprites(@2x)?\.(png|json)$, so one operation serves either a PNG sprite sheet or a JSON sprite index and the media type is a function of the requested FileName's extension. The exact token is recorded behavior only: for a `.png`/`@2x.png` FileName the recording shows status 200 with `Content-Type: image/png`. The fixed text is the media type itself; the variable part is which of the two media types applies, taken from the FileName in the request URI.
Emulator: answers status 200 with `Content-Type: binary/octet-stream` for the same `.png` request - it does not derive the media type from FileName at all.
Why: a client building the icon atlas decodes the sheet by its declared media type. An opaque octet stream means the image decoder is never selected, so the sprite sheet is not loaded and every icon-bearing layer in the style renders without icons.
Fix: the GetSprites handler's response serializer - select the `Content-Type` header / ContentType output member from the FileName extension the request carried (.png -> image/png, .json -> application/json) instead of emitting one fixed value.
Traces: geo-maps-sprites-style-color-variants#task#1 (cluster representative; #task#2 is the cluster's other member).

=== Cause 3 of 3: sprites.json reports every icon at a uniform box and packs the x/y offsets on that stride, so the index does not describe the sheet ===
AWS: recorded behavior only - the Smithy model types the GetSprites `.json` payload as an opaque Blob (httpPayload) and says nothing about the index's structure, so the requirement is what the recording shows. In AWS's sprites.json each icon carries its own real box: the heavy-goods-vehicle hazmat/restriction shield plates are 34x34 or 30x30 rather than the common icon size, and each subsequent entry's `x` (and `y` where a row wraps) advances by the real width of the icons preceding it on the sheet.
Emulator: emits every entry at a single uniform 24x24 box and lays the offsets out on that uniform stride. The width and height of every over-sized plate are wrong, and because the stride is too small the positional drift accumulates along the sheet for every entry that follows the first over-sized plate - e.g. shield-hgv-hazmat_flammable_usa width/height 34 reported as 24; shield-hgv-hazmat_flammablesolid_combustible_usa x 1288 reported as 1278; shield-hgv-hazmat_general width/height 30 reported as 24 and x 1356 reported as 1326; shield-hgv-hazmat_other_usa x 1484 reported as 1422. (Those particular numbers are this recording's values; the requirement is that the box equals the icon's published dimensions and that the offsets advance by them.)
Why: the index no longer describes the bytes the emulator serves alongside it. A renderer crops the rectangle sprites.json names, so every road shield and POI icon positioned after the first over-sized plate is cropped at the wrong size and the wrong place - shields render clipped, or show a neighbouring icon's pixels.
Fix: GetSprites' sprites.json generator (the sprite-index builder in the GeoMaps asset/state component) - take each entry's width/height from the icon's published dimensions and advance the x/y packing by those dimensions rather than by a fixed cell size.
Traces: geo-maps-sprites-style-color-variants#task#3.

Related open issues (none of which carries these replay keys, so none covers these causes): 20261030T093746Z-geo-maps-four-fidelity-divergences-in-gettile-getstaticmap.md reports a Content-Type divergence on GetTile and 4xx refusals, not the 200 Content-Type of GetGlyphs/GetSprites; 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md reports the same sprite-index fault but owns only the geo-maps-vector-basemap-style-workflow#task#3 step, and the replay reports geo-maps-sprites-style-color-variants#task#3 as unowned; 20261208T171419Z-maps-geo-getglyphs-and-getsprites-serve-synthesized-asset-bytes-instead.md covers the asset BYTES (wire sha/length), not the response headers or the index geometry.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 12/12 steps mismatched, 0 blocked, 0 errored).

Cause 1 - fixture geo-maps-glyphs-fontstack-unicode-ranges, step task#1, operation GetGlyphs, verdict mismatch, expected_status 200 / actual_status 200:
  $headers.content-type: value_mismatch (expected 'application/protobuf', got 'binary/octet-stream')
  affected_count 3: geo-maps-glyphs-fontstack-unicode-ranges#task#1, #task#2, #task#3
  divergence_key: service=maps.geo|GetGlyphs|status=200->200|keys=$headers.content-type
  owned_by: [] , stub_path: ""

Cause 2 - fixture geo-maps-sprites-style-color-variants, step task#1, operation GetSprites, verdict mismatch, expected_status 200 / actual_status 200:
  $headers.content-type: value_mismatch (expected 'image/png', got 'binary/octet-stream')
  affected_count 2: geo-maps-sprites-style-color-variants#task#1, #task#2
  divergence_key: service=maps.geo|GetSprites|status=200->200|keys=$headers.content-type
  owned_by: [] , stub_path: ""

Cause 3 - fixture geo-maps-sprites-style-color-variants, step task#3, operation GetSprites, verdict mismatch, expected_status 200 / actual_status 200 (excerpt; the cluster's key list names ~150 index paths):
  $.shield-hgv-hazmat_flammable_usa.width: value_mismatch (expected 34, got 24)
  $.shield-hgv-hazmat_flammable_usa.height: value_mismatch (expected 34, got 24)
  $.shield-hgv-hazmat_flammablesolid_combustible_usa.x: value_mismatch (expected 1288, got 1278)
  $.shield-hgv-hazmat_gas_usa.x: value_mismatch (expected 1322, got 1302)
  $.shield-hgv-hazmat_general.width/height: value_mismatch (expected 30, got 24)
  $.shield-hgv-hazmat_general.x: value_mismatch (expected 1356, got 1326)
  $.shield-hgv-hazmat_harmful_for_water.x: value_mismatch (expected 1386, got 1350)
  $.shield-hgv-hazmat_other_usa.x: value_mismatch (expected 1484, got 1422)
  ... every width/height is reported as 24 and the x drift grows monotonically along the sheet; the same cluster also carries $headers.content-type.
  divergence_key: service=maps.geo|GetSprites|status=200->200|keys=$.shield-hgv-...,$headers.content-type
  owned_by: [] , stub_path: ""

Smithy consulted: services/service-com-amazonaws-geomaps-mapsservice/smithy-model/com-amazonaws-geomaps-mapsservice.json - GetGlyphs (output ContentType httpHeader "Content-Type", Blob httpPayload, GET /v2/glyphs/{FontStack}/{FontUnicodeRange}, FontUnicodeRange @pattern ^[0-9]+-[0-9]+\.pbf$, no modeled errors) and GetSprites (output ContentType httpHeader "Content-Type", Blob httpPayload, GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}, FileName @pattern ^sprites(@2x)?\.(png|json)$, no modeled errors). Neither model enumerates the Content-Type value or the sprites.json structure, so the token and the index layout are taken from the recorded responses.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire fixture corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay fixture geo-maps-glyphs-fontstack-unicode-ranges, step task#1 - GET /v2/glyphs/{FontStack}/{FontUnicodeRange} (a `<lo>-<hi>.pbf` range). Inspect the response `Content-Type` header: the recording has `application/protobuf`, the emulator returns `binary/octet-stream`. Steps task#2 and task#3 of the same fixture reproduce it for the other requested ranges.
4. Cause 2: replay fixture geo-maps-sprites-style-color-variants, step task#1 - GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.png (and the @2x form at step task#2). Inspect the response `Content-Type` header: the recording has `image/png`, the emulator returns `binary/octet-stream`.
5. Cause 3: replay fixture geo-maps-sprites-style-color-variants, step task#3 - GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.json. Parse the JSON index and compare each entry's width/height/x/y against the recording: every entry comes back 24x24 and the x offsets are packed on a 24-px stride, so the over-sized shield plates (shield-hgv-hazmat_*, shield-hgv-*_restriction*, shield-rectangle-*, shield-kite-*) have the wrong box and every entry after the first over-sized plate is offset.
6. Confirming a fix: re-replay geo-maps-glyphs-fontstack-unicode-ranges#task#1, geo-maps-sprites-style-color-variants#task#1 and geo-maps-sprites-style-color-variants#task#3 - all three must pass.
