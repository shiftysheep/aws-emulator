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
Issue-Commit: 324e67f5ced4c07562a83578650b4cc990814a1d

# GetSprites and GetGlyphs set Content-Type from the synthesized payload instead of the published asset's recorded type

> _Note: this issue was identified against the code base at commit `324e67f5ced4c07562a83578650b4cc990814a1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSprites

## Description
The three asset-serving operations of Amazon Location Maps that return a raw binary @httpPayload inside the vector-basemap workflow fixture - GetSprites with FileName=sprites.png, GetSprites with FileName=sprites.json and GetGlyphs - all answer 200 but describe the body with a Content-Type the emulator derives from the payload it just synthesized, rather than the Content-Type the real service returns for the published asset. Every one of these three clusters diverges on $headers.content-type, and each also diverges on the payload that header describes. There are 3 causes in this issue and all 3 must be closed.

Cause 1 of 3: GetSprites for the sprites.png sprite sheet answers with Content-Type 'image/png' and a body that is not the published sprite atlas.
AWS: Smithy: GetSprites, GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}, http code 200 (defaulted); input FileName (@httpLabel, @required, @pattern ^sprites(@2x)?\.(png|json)$) plus Style (MapStyle enum), ColorScheme (ColorScheme enum) and Variant (Variant enum), all @httpLabel @required; output GetSpritesResponse with member Blob (@httpPayload, Blob) and the @httpHeader members ContentType (Content-Type), CacheControl (Cache-Control) and ETag; errors: none modeled. The model types the payload as an opaque Blob and does not fix the header value, so the header and the bytes are recorded behavior only: the recorded response for a sprites.png request carries Content-Type 'binary/octet-stream' - the service hands back the stored atlas as an opaque octet stream, it does not re-type it per file extension - and the body is the published sprite atlas for that (Style, ColorScheme, Variant), an immutable asset whose length and sha256 are therefore the requirement for that label triple.
Emulator: answers 200 but with Content-Type 'image/png', and with a body of 3056 bytes against the recorded 120949 (sha256 16f99926380ad62a2c0c49e2ab5eaa9bf728c6217babf2480204eca5387c8f7f against the recorded 79fb0e71750a9b00152aaae4966e8e2e0b868ecd04bde28e6fef72baf85749cd) - i.e. it renders a small placeholder sheet and then labels the response with the MIME type of the thing it rendered.
Why: a client caches and dispatches on Content-Type. A renderer or proxy that is handed 'image/png' where the service returns an opaque octet stream will take a different decode path than it does against AWS, and any conditional-request or content-negotiation layer keyed on the header behaves differently; combined with a sheet roughly forty times too small, every icon-image rectangle blitted out of the atlas lands on the wrong pixels or outside the bitmap, so road shields and POI icons render blank or as fragments.
Fix: the GetSprites handler's response construction in the geomaps service crate - the ContentType @httpHeader member must be populated from the stored asset's recorded content type rather than inferred from the FileName extension or from the generated payload, and the payload branch for the .png FileName values must serve the stored atlas bytes.
Traces: geo-maps-vector-basemap-style-workflow#task#2 (representative).

Cause 2 of 3: GetSprites for the sprites.json atlas index answers with the wrong Content-Type and reports the shape-named plates, the heavy-goods-vehicle signs and the trailing place icons at a uniform family box.
AWS: Smithy: same GetSprites surface as cause 1 (FileName @pattern admits sprites.json; output Blob is an opaque @httpPayload with the ContentType @httpHeader). Recorded behavior only: the recorded response carries the same opaque Content-Type the .png form does ('binary/octet-stream'), and the index body gives each sprite its own measured box - the published atlas assigns per-sprite width/height and a packed x offset, so shield-hgv-length_restriction is 30x34, shield-hgv-length_restriction_kpra_usa is 34x35 at x=1804, shield-hgv-trailer_restriction_usa is 30x30 at x=1932, shield-kite-white is 18x23 at x=184, shield-mashreq is 23x24 at x=202, shield-na is 22x28 at x=248 and so on, with every sprite after a resized plate shifted by the accumulated width. Those are the published atlas's own values for that (Style, ColorScheme, Variant); the requirement is that each entry carry the stored sprite's measured box and that the x offsets be the running sum of the preceding boxes.
Emulator: answers 200, diverges on $headers.content-type, and emits a uniform per-family box for the plate sprites (24x24 for the hgv restriction signs, 20x20 for the kite/mashreq/na plates) so every width/height above is replaced by the family default and every following x offset is short by the accumulated difference (e.g. x=1798 instead of 1804, 1822 instead of 1838, 1856 instead of 1872, 1916 instead of 1932, 1940 instead of 1962, and the trailing place icons - shopping, ski, stadium, swimming, taxi, theater, toll-booth, train, truck-parking, truck-services, truck-weigh-station - all shifted with them). Hypothesis: the header is derived from the .json extension of the generated index the same way cause 1 derives it from the .png, which is why this cluster carries $headers.content-type alongside the geometry keys and is not covered by the existing sprite-index issue.
Why: the sprites.json index is the address book for the sprite sheet - a renderer reads width/height/x/y per icon and blits exactly that rectangle. A defaulted box and a shifted offset mean the icon is cropped or overlaps its neighbour even when the sheet itself is right, and a Content-Type the client does not expect changes how the index is fetched and cached.
Fix: the GetSprites handler's sprites.json branch in the geomaps service crate - the index must be serialized from the stored per-sprite metadata (measured box plus packed offset) rather than from a per-family default, and the ContentType @httpHeader must come from the stored asset's recorded type.
Traces: geo-maps-vector-basemap-style-workflow#task#3.

Cause 3 of 3: GetGlyphs answers with Content-Type 'application/protobuf' and a glyph range that is not the published asset.
AWS: Smithy: GetGlyphs, GET /v2/glyphs/{FontStack}/{FontUnicodeRange}, http code 200 (defaulted); input FontStack (@httpLabel, @length max 1000, @required) and FontUnicodeRange (@httpLabel, @length max 50, @pattern ^[0-9]+-[0-9]+\.pbf$, @required); output GetGlyphsResponse with Blob (@httpPayload, Blob) and the @httpHeader members ContentType (Content-Type), CacheControl and ETag; errors: none modeled. Recorded behavior only: the recorded response carries Content-Type 'binary/octet-stream' and the body is the published SDF glyph range for that (FontStack, FontUnicodeRange) - an immutable asset, so the recorded length and sha256 are the requirement for that pair.
Emulator: answers 200 with Content-Type 'application/protobuf' and a body of 139603 bytes against the recorded 79062 (sha256 9044c401cc493f75b5832ff33eeb9f53e43875fa2605dcab75395a88d2e5c2aa against the recorded 6caf4cd6cd7527a06080129bc7c98d62f61a86691a38658afef79f86fe6a3a39) - again the header names the kind of payload the emulator manufactured rather than the type the asset is served with.
Why: MapLibre GL via the Amazon Location SDK parses this payload as a protobuf SDF glyph range and reads per-glyph bitmaps and advance metrics from it; bytes that are not the published range make label layout wrong where the parse succeeds and abort tile rendering where it does not, and a client that branches on Content-Type sees a type AWS never sends.
Fix: the GetGlyphs handler's response construction in the geomaps service crate - populate ContentType from the stored glyph-range asset's recorded content type and hand the stored bytes for (FontStack, FontUnicodeRange) to the @httpPayload serializer unmodified.
Traces: geo-maps-vector-basemap-style-workflow#task#4.

Related but not covering: open issue 20261208T171419Z-maps-geo-getglyphs-and-getsprites-serve-synthesized-asset-bytes-instead.md owns only the keys maps.geo|GetGlyphs|2xx->2xx|$.__wire_length__/$.__wire_sha256__ and the GetSprites equivalents, i.e. the blob bytes alone; it says nothing about the Content-Type header, which is why the replay reports all three clusters here with owned_by empty. Open issue 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md owns the sprite-index geometry cluster of fixture geo-maps-sprites-style-color-variants only and does not cover cause 2's cluster. Open issue 20261225T224353Z-maps-geo-getstyledescriptor-serves-a-synthesized-style-document--r2.md is about GetStyleDescriptor and covers none of these causes.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 4 fixtures, 12 steps, 5 passed, 7 mismatched, 0 errored, 0 blocked, score 41.7%; emulator_up=true ("/__admin/health answered 200 and the :45339 data listener accepts"), bootstrap_signal=false. Seven divergence clusters, all service=maps.geo and all 200 expected / 200 actual; four are owned by open issues, the three below are net-new (stub_path empty, owned_by empty).

Cause 1 - GetSprites, fixture geo-maps-vector-basemap-style-workflow step task#2, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1:
  $headers.content-type: value_mismatch (expected 'binary/octet-stream', got 'image/png')
  $.__wire_length__: value_mismatch (expected 120949, got 3056)
  $.__wire_sha256__: value_mismatch (expected '79fb0e71750a9b00152aaae4966e8e2e0b868ecd04bde28e6fef72baf85749cd', got '16f99926380ad62a2c0c49e2ab5eaa9bf728c6217babf2480204eca5387c8f7f')
  divergence_key: service=maps.geo|GetSprites|status=200->200|keys=$.__wire_length__,$.__wire_sha256__,$headers.content-type

Cause 2 - GetSprites, fixture geo-maps-vector-basemap-style-workflow step task#3, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1. The cluster's key set is service=maps.geo|GetSprites|status=200->200|keys=$.shield-hgv-length_restriction.height,$.shield-hgv-length_restriction.width,...,$.truck-weigh-station.x,$headers.content-type - i.e. the per-sprite box and offset keys of the sprites.json index plus the Content-Type header. Reported entries include:
  $.shield-hgv-length_restriction.width: expected 30, got 24; .height: expected 34, got 24
  $.shield-hgv-length_restriction_kpra_usa.width: expected 34, got 24; .height: expected 35, got 24; .x: expected 1804, got 1798
  $.shield-hgv-length_restriction_usa.x: expected 1838, got 1822
  $.shield-hgv-speed_limit.x: expected 1872, got 1856
  $.shield-hgv-trailer_restriction.x: expected 1902, got 1886
  $.shield-hgv-trailer_restriction_usa.width: expected 30, got 24; .height: expected 30, got 24; .x: expected 1932, got 1916
  $.shield-hgv-weight_per_axle_restriction.height: expected 36, got 30; .x: expected 1962, got 1940
  $.shield-kite-white.width: expected 18, got 20; .height: expected 23, got 20; .x: expected 184, got 189
  $.shield-mashreq.width: expected 23, got 20; .height: expected 24, got 20; .x: expected 202, got 209
  $.shield-na.width: expected 22, got 20; .height: expected 28, got 20; .x: expected 248, got 252
  (the full detail is capped by the replay reporter; the key list shows the divergence continues through the rectangle/sadc/kite plates and every trailing place icon offset)

Cause 3 - GetGlyphs, fixture geo-maps-vector-basemap-style-workflow step task#4, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1:
  $headers.content-type: value_mismatch (expected 'binary/octet-stream', got 'application/protobuf')
  $.__wire_length__: value_mismatch (expected 79062, got 139603)
  $.__wire_sha256__: value_mismatch (expected '6caf4cd6cd7527a06080129bc7c98d62f61a86691a38658afef79f86fe6a3a39', got '9044c401cc493f75b5832ff33eeb9f53e43875fa2605dcab75395a88d2e5c2aa')
  divergence_key: service=maps.geo|GetGlyphs|status=200->200|keys=$.__wire_length__,$.__wire_sha256__,$headers.content-type

No HTTP status and no error code or error message diverges in any of the three causes: the fault is confined to the Content-Type header and the payload it describes. The expected header values and the expected length/sha256/box values are properties of the published assets addressed by the path labels, not per-run values - each step re-requests the same asset and gets the same wrong header and payload. Host and port in the replay output ($.sprite references a 127.0.0.1 address) are environment-specific and are not part of any requirement here.

## Steps to Reproduce
1. Clone this repository, boot the emulator built from the checkout and replay trace set simparity-wire-aws-v1 (4 fixtures, 12 steps).
2. Cause 1: replay fixture geo-maps-vector-basemap-style-workflow, step task#2 - GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/sprites.png for the style, color scheme and variant the fixture's style descriptor references. Inspect the response Content-Type header and the body: the recording answers 200 with Content-Type 'binary/octet-stream' and a 120949-byte atlas (sha256 79fb0e71...f85749cd); the emulator answers 200 with Content-Type 'image/png' and 3056 bytes (sha256 16f99926...387c8f7f).
3. Cause 2: replay the same fixture, step task#3 - the same URI with FileName=sprites.json. Compare the response Content-Type against the recorded one, then compare each atlas entry's width/height/x: the published index gives shield-hgv-length_restriction a 30x34 box, shield-hgv-length_restriction_kpra_usa 34x35 at x=1804 and shield-kite-white 18x23 at x=184, while the emulator reports 24x24 / 24x24 at x=1798 / 20x20 at x=189 and every subsequent x offset short by the accumulated width difference, through to the trailing truck-weigh-station entry.
4. Cause 3: replay the same fixture, step task#4 - GET /v2/glyphs/{FontStack}/{FontUnicodeRange} for the fixture's font stack and <start>-<end>.pbf range. The recording answers 200 with Content-Type 'binary/octet-stream' and a 79062-byte range (sha256 6caf4cd6...fe6a3a39); the emulator answers 200 with Content-Type 'application/protobuf' and 139603 bytes (sha256 9044c401...d2e5c2aa).
5. All three address fixed, versioned assets, so re-running any step returns the same diverging header and payload. After the fix each step's Content-Type must equal the recorded value and each body must match the recorded length, sha256 and - for sprites.json - the recorded per-sprite boxes and offsets exactly.
