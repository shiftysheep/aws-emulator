Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-glyphs-fontstack-unicode-ranges
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-glyphs-fontstack-unicode-ranges geo-maps-sprites-style-color-variants geo-maps-sprites-variant-case-sensitive geo-maps-static-map-bounding-box-length-bound geo-maps-static-map-label-size-enum geo-maps-static-map-political-view-pattern geo-maps-static-map-zoom-range geo-maps-tile-address-range-refusals geo-maps-tile-tileset-length-bound geo-maps-tile-x-label-length-bound
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetGlyphs|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetSprites|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetSprites|2xx->2xx|$headers.cache-control
Issue-Key: maps.geo|GetStaticMap|2xx->2xx|$headers.x-amz-geo-pricing-bucket
Issue-Key: maps.geo|GetStaticMap|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetTile|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetTile|2xx->2xx|$headers.x-amz-geo-pricing-bucket
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: 0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe

# maps.geo asset and raster responses carry emulator-chosen Content-Type, Cache-Control and PricingBucket headers

> _Note: this issue was identified against the code base at commit `0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetGlyphs

## Description
Every maps.geo operation that returns an @httpPayload Blob also binds response metadata to HTTP headers: GetGlyphs/GetSprites/GetStyleDescriptor bind ContentType -> Content-Type and CacheControl -> Cache-Control, and GetStaticMap/GetTile additionally bind a @required PricingBucket -> x-amz-geo-pricing-bucket (Smithy: GetGlyphsResponse/GetSpritesResponse/GetStaticMapResponse/GetTileResponse members ContentType {httpHeader Content-Type}, CacheControl {httpHeader Cache-Control}, PricingBucket {httpHeader x-amz-geo-pricing-bucket, required}). The emulator derives all three from how it synthesized the body rather than from the asset class the operation serves, so the headers diverge on all five asset/raster operations. This is 6 distinct net-new causes in one component; the payload-byte defects of GetGlyphs/GetSprites are already tracked by the open issue 20261208T171419Z-maps-geo-getglyphs-and-getsprites-serve-synthesized-asset-bytes-instead.md, which covers the BYTES only and does not carry these header keys.

Cause 1 of 6: GetGlyphs Content-Type.
AWS: a glyph range is served as a Mapbox glyph protobuf and the Content-Type header is the protobuf media type; the recorded response for GET /v2/glyphs/{FontStack}/{FontUnicodeRange} carries Content-Type: application/protobuf (recorded behavior only — the model types ContentType as String and states no value).
Emulator: answers 200 with Content-Type: binary/octet-stream.
Why: a MapLibre/Mapbox client selects its glyph decoder from the response media type; on an opaque binary/octet-stream the glyph range is treated as an unknown blob and label rendering never starts, so the 200 is useless even when the bytes are right.
Fix: the GetGlyphs handler's response serializer in the geo-maps service crate — ContentType must come from the asset class being served (glyph PBF), not from the generated payload.
Traces: geo-maps-glyphs-fontstack-unicode-ranges#task#1 (cluster also covers task#2, task#3).

Cause 2 of 6: GetSprites Content-Type for the sprite sheet.
AWS: FileName is constrained by @pattern ^sprites(@2x)?\.(png|json)$ (Smithy: GetSprites.FileName), so the response type follows the requested file extension — a .png request is served Content-Type: image/png (and a .json request the JSON index type). Recorded behavior only for the exact token.
Emulator: answers 200 with Content-Type: binary/octet-stream for sprites.png.
Why: a client that dispatches on media type cannot load the sprite sheet as an image, so no icon in the style renders.
Fix: same serializer — pick ContentType from the FileName extension and the asset class, not from the synthesized blob.
Traces: geo-maps-sprites-style-color-variants#task#1 (cluster also covers task#2).

Cause 3 of 6: GetSprites Cache-Control.
AWS: the sprite asset response carries Cache-Control: max-age=86400,must-revalidate — the fixed text is the full directive list including the must-revalidate directive (recorded behavior only).
Emulator: answers Cache-Control: max-age=86400, dropping must-revalidate.
Why: a caching client/CDN is told it may keep serving a stale sprite sheet without revalidating, so a style refresh never reaches it.
Fix: the CacheControl value for asset responses in the geo-maps crate's response builder.
Traces: geo-maps-sprites-variant-case-sensitive#task#1.

Cause 4 of 6: GetStaticMap x-amz-geo-pricing-bucket.
AWS: GetStaticMapResponse.PricingBucket is @required and bound to x-amz-geo-pricing-bucket (Smithy); the recorded value for a static-map render is Core.
Emulator: answers x-amz-geo-pricing-bucket: StaticMaps — an operation-named token that is not the service's pricing bucket vocabulary.
Why: a caller that attributes spend per pricing bucket reads a bucket name AWS never emits, so cost attribution for static maps is silently mis-bucketed.
Fix: the GetStaticMap handler's PricingBucket assignment — the bucket is a billing classification, not the operation name.
Traces: geo-maps-static-map-bounding-box-length-bound#task#1.

Cause 5 of 6: GetStaticMap Content-Type for FileName=map.
AWS: FileName is constrained by @pattern ^map(@2x)?$ and the rendered static map is served as PNG — the recorded response carries Content-Type: image/png (recorded behavior only).
Emulator: answers Content-Type: image/jpeg (and, in the same cluster, x-amz-geo-pricing-bucket: StaticMaps as in cause 4).
Why: a client that stores or re-serves the response by its declared type writes a .jpeg whose bytes are not the PNG AWS returns, and any PNG-specific handling (alpha, lossless overlays) is skipped.
Fix: the GetStaticMap response serializer — the image encoding and the declared ContentType must both be the PNG the operation serves.
Traces: geo-maps-static-map-label-size-enum#task#1 (cluster also covers geo-maps-static-map-label-size-enum#task#4, geo-maps-static-map-political-view-pattern#task#1, geo-maps-static-map-zoom-range#task#1, geo-maps-static-map-zoom-range#task#2).

Cause 6 of 6: GetTile Content-Type and x-amz-geo-pricing-bucket.
AWS: a vector tile is served with Content-Type: application/x-protobuf, and GetTileResponse.PricingBucket (@required, httpHeader x-amz-geo-pricing-bucket) is Tiles for a tile read.
Emulator: answers Content-Type: application/vnd.mapbox-vector-tile and x-amz-geo-pricing-bucket: MapTiles.
Why: tile clients and proxies keyed on application/x-protobuf refuse or mis-route the tile, and the pricing bucket again names the emulator's operation rather than the service's billing bucket.
Fix: the GetTile response serializer in the geo-maps crate — ContentType per tileset family, PricingBucket from the billing classification table.
Traces: geo-maps-tile-address-range-refusals#task#1 (cluster also covers geo-maps-tile-address-range-refusals#task#3, geo-maps-tile-tileset-length-bound#task#1, geo-maps-tile-x-label-length-bound#task#1).

## Evidence
Replay of trace set simparity-wire-aws-v1 (48 steps, 0 passed). All six clusters answered the expected HTTP status; only the bound header members diverge.

Cause 1 — geo-maps-glyphs-fontstack-unicode-ranges#task#1, GetGlyphs, 200 -> 200:
  $headers.content-type: expected 'application/protobuf', got 'binary/octet-stream'

Cause 2 — geo-maps-sprites-style-color-variants#task#1, GetSprites, 200 -> 200:
  $headers.content-type: expected 'image/png', got 'binary/octet-stream'

Cause 3 — geo-maps-sprites-variant-case-sensitive#task#1, GetSprites, 200 -> 200:
  $headers.content-type: expected 'image/png', got 'binary/octet-stream'
  $headers.cache-control: expected 'max-age=86400,must-revalidate', got 'max-age=86400'

Cause 4 — geo-maps-static-map-bounding-box-length-bound#task#1, GetStaticMap, 200 -> 200:
  $headers.x-amz-geo-pricing-bucket: expected 'Core', got 'StaticMaps'

Cause 5 — geo-maps-static-map-label-size-enum#task#1, GetStaticMap, 200 -> 200:
  $headers.content-type: expected 'image/png', got 'image/jpeg'
  $headers.x-amz-geo-pricing-bucket: expected 'Core', got 'StaticMaps'

Cause 6 — geo-maps-tile-address-range-refusals#task#1, GetTile, 200 -> 200:
  $headers.content-type: expected 'application/x-protobuf', got 'application/vnd.mapbox-vector-tile'
  $headers.x-amz-geo-pricing-bucket: expected 'Tiles', got 'MapTiles'

Model citations: Smithy com.amazonaws.geomaps — GetGlyphsResponse/GetSpritesResponse/GetStyleDescriptorResponse {ContentType @httpHeader("Content-Type"), CacheControl @httpHeader("Cache-Control")}; GetStaticMapResponse/GetTileResponse additionally {PricingBucket @required @httpHeader("x-amz-geo-pricing-bucket")}; GetSprites.FileName @pattern ^sprites(@2x)?\.(png|json)$; GetStaticMap.FileName @pattern ^map(@2x)?$.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: replay geo-maps-glyphs-fontstack-unicode-ranges step task#1 — GET /v2/glyphs/{FontStack}/{FontUnicodeRange}; inspect the Content-Type response header.
4. Cause 2: replay geo-maps-sprites-style-color-variants step task#1 — GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.png; inspect Content-Type.
5. Cause 3: replay geo-maps-sprites-variant-case-sensitive step task#1; inspect Content-Type and Cache-Control.
6. Cause 4: replay geo-maps-static-map-bounding-box-length-bound step task#1 — GET /v2/static/map; inspect x-amz-geo-pricing-bucket.
7. Cause 5: replay geo-maps-static-map-label-size-enum step task#1; inspect Content-Type and x-amz-geo-pricing-bucket.
8. Cause 6: replay geo-maps-tile-address-range-refusals step task#1 — GET /v2/tiles/{Tileset}/{Z}/{X}/{Y}; inspect Content-Type and x-amz-geo-pricing-bucket.
9. Each header must equal the recorded AWS value listed under Evidence.
