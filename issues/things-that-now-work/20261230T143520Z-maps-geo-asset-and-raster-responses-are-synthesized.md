Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-vector-basemap-style-workflow
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-vector-basemap-style-workflow geo-maps-static-map-bounding-box-length-bound
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetSprites|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetGlyphs|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetStaticMap|2xx->2xx|$headers.content-type
Issue-Related: 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md
Issue-Related: 20261208T171419Z-maps-geo-getglyphs-and-getsprites-serve-synthesized-asset-bytes-instead.md
Issue-Related: 20261230T005500Z-maps-geo-getstaticmap-serves-a-placeholder-raster-content.md
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: e6d3e1fc55d8335490c178eebbbddb3bf621b6a1

# maps.geo asset and raster responses are synthesized: wrong Content-Type and wrong payload

> _Note: this issue was identified against the code base at commit `e6d3e1fc55d8335490c178eebbbddb3bf621b6a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSprites

## Description
Four causes in this bundle, all maps.geo, all the same shape of defect: an operation that is modeled as returning an opaque @httpPayload Blob plus a Content-Type header instead returns a locally generated body and labels it with a Content-Type the service does not use. Every step returns 200, so only the header and the payload diverge.

Cause 1 of 4: GetSprites sprites.png serves a generated PNG with Content-Type image/png.
  AWS: Smithy GetSprites -> GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName} (FileName @pattern ^sprites(@2x)?\\.(png|json)$), output {Blob @httpPayload, ContentType @httpHeader Content-Type, CacheControl, ETag}. Recorded behavior: the sprite sheet is served as the published asset bytes with Content-Type 'binary/octet-stream' - the service does not sniff a media type per asset, it returns the opaque octet-stream label for the sprite payload. The body is the published sheet (the recording's sheet is ~120 KB; the exact length and digest are per-asset, not a requirement in themselves - what is required is that the bytes are the published asset rather than a locally drawn image).
  Emulator: 200 with Content-Type 'image/png' and a ~3 KB generated raster whose sha256 differs from the published sheet.
  Why: a map client loads the sprite sheet and indexes into it with the offsets from sprites.json; a synthesized sheet of a different size cannot contain the plates at those coordinates, so icons render as wrong crops or blanks, and a client that keys off the response Content-Type sees a type the real service never sends.
  Fix: GetSprites' handler/serializer - serve the published asset bytes for the (Style, ColorScheme, Variant, FileName) tuple and set Content-Type to the value the service uses for the sprite payload.
  Traces: geo-maps-vector-basemap-style-workflow#task#2 ($headers.content-type 'binary/octet-stream' -> 'image/png'; $.__wire_length__ 120949 -> 3096; $.__wire_sha256__ differs).

Cause 2 of 4: GetSprites sprites.json reports sprite-index geometry from a generated sheet.
  AWS: recorded behavior only - the sprites.json index maps each icon name to {x, y, width, height, pixelRatio} describing its box in the PUBLISHED sheet; the shield plates are variable-width (the long/xlong rectangle plates are much wider than the square ones) and the x offsets accumulate across the row.
  Emulator: emits a uniform family box - the rectangle plates all come back at width 20 (27/34 for the long/xlong families) and height 20 regardless of the plate, and every subsequent icon's x offset is shifted by the accumulated error, so icons from `shield-rectangle-*` onward through `truck-weigh-station` land at wrong coordinates.
  Why: the index is the contract between the style document and the sheet; wrong widths/heights/offsets crop the wrong pixels for every affected icon even if the sheet itself were correct.
  Fix: the sprite-index generation for GetSprites (the state/catalog that backs the sprite sheet), which must carry per-icon geometry rather than a per-family default box.
  Traces: geo-maps-vector-basemap-style-workflow#task#3 (dozens of $.<icon>.width/.height/.x value_mismatches plus $headers.content-type). Open issue 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md and 20261229T143832Z-maps-geo-synthesizes-published-catalog-content-sprite-index.md describe the same family of symptom for OTHER fixtures, but the replay reported this cluster as unowned (`owned_by` empty), so it is filed here and must be re-replayed with the key above.

Cause 3 of 4: GetGlyphs serves generated glyph PBFs with Content-Type application/protobuf.
  AWS: Smithy GetGlyphs -> GET /v2/glyphs/{FontStack}/{FontUnicodeRange} (FontUnicodeRange @pattern ^[0-9]+-[0-9]+\\.pbf$), output {Blob @httpPayload, ContentType @httpHeader Content-Type, CacheControl, ETag}. Recorded behavior: the glyph range is returned as the published PBF bytes under Content-Type 'binary/octet-stream'.
  Emulator: 200 with Content-Type 'application/protobuf' and a locally built PBF (139603 bytes against the published range's 79062, different sha256).
  Why: a renderer that caches by Content-Type or that expects the published glyph metrics lays out labels against glyphs that are not the service's, and the header does not match the service for any glyph request.
  Fix: GetGlyphs' handler/serializer - serve the published range bytes and the service's Content-Type.
  Traces: geo-maps-vector-basemap-style-workflow#task#4.

Cause 4 of 4: GetStaticMap ignores the requested raster format and always answers image/png.
  AWS: Smithy GetStaticMap -> GET /v2/static/{FileName} with output {Blob @httpPayload, ContentType @httpHeader Content-Type, CacheControl, ETag, PricingBucket @httpHeader x-amz-geo-pricing-bucket required}. Recorded behavior: the response's Content-Type is the media type of the raster the service actually rendered for the request - the recorded bounding-box request is answered with 'image/jpeg' - and the body is a real rendered map (its length tracks the requested width/height, not a fixed few hundred bytes).
  Emulator: 200 with Content-Type 'image/png' for that same request and a 492-byte placeholder body.
  Why: a client that decodes by Content-Type, or that stores the tile with the extension the header implies, gets a mislabelled image; and a placeholder body of a few hundred bytes is not a map at any requested size.
  Fix: GetStaticMap's handler/serializer - select and report the raster media type the request resolves to and emit a body consistent with the requested dimensions.
  Traces: geo-maps-static-map-bounding-box-length-bound#task#1 ($headers.content-type 'image/jpeg' -> 'image/png'; content-length 492). Open issue 20261230T005500Z-maps-geo-getstaticmap-serves-a-placeholder-raster-content.md owns the sibling cluster geo-maps-static-map-political-view-pattern#task#1 (content-length only); the replay reported THIS cluster as unowned, so the Content-Type divergence is filed here.

## Evidence
All four steps: expected_status 200, actual_status 200 - the divergence is in the Content-Type header and the payload.

Cause 1 - geo-maps-vector-basemap-style-workflow#task#2, GetSprites:
  $headers.content-type: expected 'binary/octet-stream', got 'image/png'
  $.__wire_length__: expected 120949, got 3096
  $.__wire_sha256__: expected '79fb0e71750a9b00152aaae4966e8e2e0b868ecd04bde28e6fef72baf85749cd', got '83d1b15d4c494cb041ae15fc883fdc0f68d4690bfa6a8ace7db2a13991fe6d48'

Cause 2 - geo-maps-vector-basemap-style-workflow#task#3, GetSprites (sprites.json), excerpt:
  $.shield-rectangle-blue.width expected 30, got 20; $.shield-rectangle-blue.x expected 327, got 297
  $.shield-rectangle-blue-long.width expected 57, got 27
  $.shield-rectangle-white-xlong.width expected 74, got 34; .height expected 16, got 20; .x expected 531, got 404
  $.shield-rectangle-jp.width expected 24, got 20; .height expected 18, got 20; .x expected 435, got 364
  $.shield-sadc.width expected 24, got 20; .height expected 19, got 20; .x expected 661, got 505
  ... continuing through $.shopping.x, $.ski.x, $.swimming.x, $.taxi.x, $.theater.x, $.toll-booth.x, $.train.x, $.truck-parking.*, $.truck-services.x, $.truck-weigh-station.x, plus $headers.content-type

Cause 3 - geo-maps-vector-basemap-style-workflow#task#4, GetGlyphs:
  $headers.content-type: expected 'binary/octet-stream', got 'application/protobuf'
  $.__wire_length__: expected 79062, got 139603
  $.__wire_sha256__: expected '6caf4cd6cd7527a06080129bc7c98d62f61a86691a38658afef79f86fe6a3a39', got '9044c401cc493f75b5832ff33eeb9f53e43875fa2605dcab75395a88d2e5c2aa'

Cause 4 - geo-maps-static-map-bounding-box-length-bound#task#1, GetStaticMap:
  $headers.content-type: expected 'image/jpeg', got 'image/png'
  $headers.content-length: 492 (placeholder body)

(The byte lengths and digests above are the recording's instantiation of the published assets; the requirement is that the served bytes are the published asset and that the header is the service's, not these literal numbers.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: fixture geo-maps-vector-basemap-style-workflow step task#2 - GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.png; inspect the Content-Type header and the body digest/length.
3. Cause 2: same fixture step task#3 - GET .../sprites/sprites.json; compare each icon's width/height/x against the recorded index.
4. Cause 3: same fixture step task#4 - GET /v2/glyphs/{FontStack}/{FontUnicodeRange}; inspect the Content-Type header and the body digest/length.
5. Cause 4: fixture geo-maps-static-map-bounding-box-length-bound step task#1 - GET /v2/static/map with a bounding-box request; inspect the Content-Type header and the body size.
6. Every step answers 200, so the comparison is on $headers.content-type and the payload.
