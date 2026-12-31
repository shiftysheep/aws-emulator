Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-sprites-variant-case-sensitive
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-sprites-variant-case-sensitive geo-maps-static-map-bounding-box-length-bound geo-maps-static-map-compact-overlay-length geo-maps-static-map-label-size-enum geo-maps-static-map-political-view-pattern geo-maps-static-map-zoom-range geo-maps-style-descriptor-case-sensitive-values-refused geo-maps-style-descriptor-poi-density-values geo-maps-tile-address-range-refusals geo-maps-tile-tileset-length-bound geo-maps-tile-x-label-length-bound
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetSprites|4xx->4xx|$.Error
Issue-Key: maps.geo|GetSprites|4xx->4xx|$headers.cache-control
Issue-Key: maps.geo|GetSprites|4xx->4xx|$headers.content-type
Issue-Key: maps.geo|GetSprites|4xx->4xx|status
Issue-Key: maps.geo|GetStaticMap|4xx->4xx|$.fieldList[*].message
Issue-Key: maps.geo|GetStaticMap|4xx->4xx|$.message
Issue-Key: maps.geo|GetStaticMap|2xx->4xx|$.__wire_length__
Issue-Key: maps.geo|GetStaticMap|2xx->4xx|$.__wire_sha256__
Issue-Key: maps.geo|GetStaticMap|2xx->4xx|$headers.content-type
Issue-Key: maps.geo|GetStaticMap|2xx->4xx|$headers.x-amz-geo-pricing-bucket
Issue-Key: maps.geo|GetStaticMap|2xx->4xx|status
Issue-Key: maps.geo|GetStaticMap|4xx->4xx|$.fieldList
Issue-Key: maps.geo|GetStaticMap|4xx->4xx|$.reason
Issue-Key: maps.geo|GetStaticMap|4xx->2xx|$.fieldList
Issue-Key: maps.geo|GetStaticMap|4xx->2xx|$.message
Issue-Key: maps.geo|GetStaticMap|4xx->2xx|$.reason
Issue-Key: maps.geo|GetStaticMap|4xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetStaticMap|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: maps.geo|GetStaticMap|4xx->2xx|status
Issue-Key: maps.geo|GetStyleDescriptor|4xx->4xx|$.fieldList
Issue-Key: maps.geo|GetStyleDescriptor|4xx->4xx|$.message
Issue-Key: maps.geo|GetStyleDescriptor|4xx->4xx|$.reason
Issue-Key: maps.geo|GetStyleDescriptor|4xx->4xx|$headers.cache-control
Issue-Key: maps.geo|GetStyleDescriptor|4xx->2xx|$.fieldList
Issue-Key: maps.geo|GetStyleDescriptor|4xx->2xx|$.message
Issue-Key: maps.geo|GetStyleDescriptor|4xx->2xx|$.reason
Issue-Key: maps.geo|GetStyleDescriptor|4xx->2xx|$headers.cache-control
Issue-Key: maps.geo|GetStyleDescriptor|4xx->2xx|status
Issue-Key: maps.geo|GetTile|4xx->4xx|$.fieldList[*].message
Issue-Key: maps.geo|GetTile|4xx->4xx|$.message
Issue-Key: maps.geo|GetTile|4xx->4xx|$.fieldList
Issue-Key: maps.geo|GetTile|4xx->4xx|$.reason
Issue-Key: maps.geo|GetTile|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: maps.geo|GetTile|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: 0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe

# maps.geo refusals are emulator-authored: ValidationException envelope, message wording, wrong status class, and bounds not applied

> _Note: this issue was identified against the code base at commit `0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetStaticMap

## Description
maps.geo input refusal is not AWS's: the emulator emits generic Smithy constraint-violation sentences instead of the service's own field messages, omits the two @required members of ValidationException, picks the wrong error class/status for two refusal classes, accepts two requests AWS refuses and refuses one request AWS serves. Smithy: com.amazonaws.geomaps#ValidationException {Message @required jsonName "message", Reason @required jsonName "reason" (enum ValidationExceptionReason: UnknownOperation|Missing|CannotParse|FieldValidationFailed|Other|UnknownField), FieldList @required jsonName "fieldList" of ValidationExceptionField {Name @required jsonName "name", Message @required jsonName "message"}}, @error client @httpError 400. Ten net-new causes, all in the geo-maps request-validation layer.

Cause 1 of 10: GetSprites for a style/variant whose asset does not exist answers the wrong error family entirely.
AWS: the sprite asset read is backed by the published static-asset store, and an absent key is refused with HTTP 404 and an XML S3-style body — Error {Code: NoSuchKey, Message: "The specified key does not exist.", Key: <the static-assets object key derived from the requested Style/ColorScheme/Variant/FileName>, RequestId, HostId} — with Content-Type: application/xml and Cache-Control: max-age=86400,must-revalidate. Fixed text: "NoSuchKey" and "The specified key does not exist."; variable: the Key, which is the object path built from the request path members (RequestId/HostId are per-run and are not asserted).
Emulator: answers HTTP 400 with Content-Type: application/json and no Error member at all, and emits no Cache-Control.
Why: a client distinguishing "this sprite variant does not exist" (404/NoSuchKey, retry with another variant) from "your request was malformed" (400) takes the wrong branch, and an XML-parsing client gets JSON it cannot read.
Fix: the GetSprites handler's asset-lookup miss path in the geo-maps crate — it must serve the static-asset 404 envelope, not the API validation envelope.
Traces: geo-maps-sprites-variant-case-sensitive#task#2 (cluster also covers task#3).

Cause 2 of 10: GetStaticMap BoundingBox entry-count message.
AWS: BoundingBox is a PositionListString carrying longitude,latitude pairs (Smithy: @length max 100, @pattern ^(-?\d{1,3}(\.\d{1,14})?,-?\d{1,2}(\.\d{1,14})?)(,...)*$); a bounding box that is not exactly two pairs is refused with the field message "'BoundingBox' must have exactly 4 entries." — AWS counts the comma-separated ENTRIES of the string, names the member in single quotes, and ends the sentence with a period. The same sentence appears as ValidationException.message and as fieldList[0].message with name 'BoundingBox'.
Emulator: answers 400 with "BoundingBox takes at most 2 longitude,latitude pair(s)" in both places — emulator wording, counting pairs rather than entries, with no member quoting and no terminating period.
Why: a client that surfaces or matches on the service message shows text AWS never emits and cannot tell the user the real requirement (4 entries).
Fix: the GetStaticMap validation module's BoundingBox check and its message template.
Traces: geo-maps-static-map-bounding-box-length-bound#task#2 (cluster also covers task#3).

Cause 3 of 10: GetStaticMap refuses a compact overlay AWS renders.
AWS: CompactOverlay is @length min 1 max 5000 (Smithy); an overlay string inside that bound is accepted and the request is served 200 with the rendered PNG (Content-Type: image/png, x-amz-geo-pricing-bucket: Core).
Emulator: answers 400 application/json with no image payload and no pricing-bucket header, refusing a request that satisfies every modeled constraint.
Why: a valid static-map render with an overlay is unavailable — the caller cannot produce the map at all, not merely get a differently worded error.
Fix: the GetStaticMap CompactOverlay parser/validator — its accept condition is narrower than the modeled @length bound.
Traces: geo-maps-static-map-compact-overlay-length#task#1.

Cause 4 of 10: GetStaticMap CompactOverlay @length refusal is a generic Smithy sentence and drops reason/fieldList.
AWS: an over-long CompactOverlay is refused with message "'CompactOverlay' must have length at most 5000", reason "FieldValidationFailed", and fieldList [{name: "CompactOverlay", message: "'CompactOverlay' must have length at most 5000"}]. Fixed text: "'<Member>' must have length at most <max>"; variable: the member name and the modeled maximum (here CompactOverlay/5000 from @length max 5000). AWS does NOT echo the rejected value.
Emulator: answers 400 with "1 validation error detected: Value at 'compactOverlay' failed to satisfy constraint: Member must have length less than or equal to 5000" and omits both reason and fieldList, which the model marks @required.
Why: the response is not a well-formed ValidationException — a generated SDK deserializing it gets absent required members, and any caller keyed on reason=FieldValidationFailed or on fieldList[].name to highlight the offending field has nothing to read.
Fix: the geo-maps ValidationException builder (message template + always populating Reason and FieldList) and the GetStaticMap length check that feeds it.
Traces: geo-maps-static-map-compact-overlay-length#task#2 (cluster also covers geo-maps-static-map-label-size-enum#task#2, geo-maps-static-map-label-size-enum#task#3, geo-maps-static-map-political-view-pattern#task#2, geo-maps-static-map-political-view-pattern#task#3, geo-maps-static-map-zoom-range#task#4, geo-maps-static-map-zoom-range#task#5).

Cause 5 of 10: GetStaticMap accepts a Zoom the service refuses.
AWS: Zoom is @range min 0 max 20 (Smithy: GetStaticMap.Zoom, SensitiveFloat), but the service additionally requires a strictly positive zoom and refuses the boundary value with 400 ValidationException — message "'Zoom' must be greater than 0.", reason "FieldValidationFailed", fieldList [{name: "Zoom", message: "'Zoom' must be greater than 0."}], Content-Type: application/json plus an x-amzn-errortype header. Fixed text: "'Zoom' must be greater than 0.".
Emulator: answers 200 with an image body (Content-Type: image/jpeg) and no error members or x-amzn-errortype at all.
Why: a caller is handed a map for a zoom AWS would never render, so a client that relies on the refusal to clamp or re-ask silently ships a wrong-scale image.
Fix: the GetStaticMap Zoom validation — the lower bound is exclusive of 0, and the refusal must be raised before rendering.
Traces: geo-maps-static-map-zoom-range#task#3.

Cause 6 of 10: GetStyleDescriptor unsupported-style refusal is generic Smithy text and drops reason/fieldList and Cache-Control.
AWS: Style is the MapStyle enum (Smithy values: Standard, Monochrome, Hybrid, Satellite) and is case-sensitive; an unsupported spelling is refused with the service's own sentence "<value> is not a supported map style. For more information about the list of supported map styles, see https://docs.aws.amazon.com/location/latest/developerguide/map-styles.html.", reason "FieldValidationFailed", fieldList [{name: "Style", message: <the same sentence>}], and Cache-Control: max-age=86400,must-revalidate. Fixed text: " is not a supported map style. For more information about the list of supported map styles, see https://docs.aws.amazon.com/location/latest/developerguide/map-styles.html."; variable: the rejected style token taken from the request path.
Emulator: answers 400 with "1 validation error detected: Value '<value>' at 'style' failed to satisfy constraint: Member must satisfy enum value set: [Standard, Monochrome, Hybrid, Satellite]", omits reason and fieldList, and emits no Cache-Control.
Why: the documented remediation link AWS hands the caller is lost, the required ValidationException members are absent, and the refusal is uncacheable.
Fix: the GetStyleDescriptor Style resolution path plus the shared ValidationException builder.
Traces: geo-maps-style-descriptor-case-sensitive-values-refused#task#1 (cluster also covers task#2, task#3 and geo-maps-style-descriptor-poi-density-values#task#1).

Cause 7 of 10: GetStyleDescriptor accepts PoiDensity for a style that does not support it.
AWS: PoiDensity is an enum query member (Smithy: GetStyleDescriptor.PoiDensity @httpQuery "poi-density"), but it is only meaningful for some styles; combined with a style that does not support it the request is refused 400 with message "PoiDensity is not supported for style.", reason "FieldValidationFailed", fieldList [{name: "PoiDensity", message: "PoiDensity is not supported for style."}]. The sentence is fixed text.
Emulator: answers 200 with a style document (and Cache-Control: max-age=3600 rather than the asset directive), accepting the unsupported combination.
Why: a client gets a style descriptor back for an option combination AWS rejects, so option validation written against AWS passes locally and fails in production.
Fix: the GetStyleDescriptor cross-member validation (style x option support matrix) before the descriptor is composed.
Traces: geo-maps-style-descriptor-poi-density-values#task#2.

Cause 8 of 10: GetTile tile-address range message.
AWS: Z/X/Y are @pattern \d+ path labels (Smithy: GetTile.Z/X/Y), and an address outside the pyramid for the requested zoom is refused with the field message "X must be an integer in the range 0..2^Zoom-1 (0..1)." in both ValidationException.message and fieldList[0].message. Fixed text: "<Member> must be an integer in the range 0..2^Zoom-1 (0..<max>)."; variable: the axis member name and the computed upper bound 2^Zoom-1 taken from the request's Z.
Emulator: answers 400 with "zoom 1 addresses tiles 0..2 on each axis" in both places — emulator wording, no member name, and an inclusive upper bound one greater than AWS's.
Why: the message both reads differently and states a different valid range, so a client that parses it to clamp its tile requests computes an out-of-range address.
Fix: the GetTile address-range check and its message template.
Traces: geo-maps-tile-address-range-refusals#task#2 (cluster also covers task#4).

Cause 9 of 10: GetTile unknown tileset answers 404 ResourceNotFoundException instead of 400 ValidationException.
AWS: Tileset is a closed set for this service; a name outside it is a field validation failure, refused with HTTP 400 ValidationException — message "'Tileset' must be one of raster.dem, raster.satellite, vector.basemap, vector.traffic.", reason "FieldValidationFailed", fieldList [{name: "Tileset", message: <the same sentence>}]. Fixed text: "'Tileset' must be one of " followed by the supported tileset list and a period. GetTile does model ResourceNotFoundException @httpError 404 (Smithy), but not for this refusal class.
Emulator: answers HTTP 404 with x-amzn-errortype: ResourceNotFoundException and message "no tileset named `vector.unlisted`" — emulator wording with backticks — and no reason/fieldList.
Why: a caller retrying 404s as "not provisioned yet" loops on a request that can never succeed, and never learns which tilesets exist.
Fix: the GetTile tileset resolution — an unknown tileset name is a 400 ValidationException from the validation layer, not a 404 from the lookup.
Traces: geo-maps-tile-address-range-refusals#task#5 (cluster also covers geo-maps-tile-tileset-length-bound#task#2).

Cause 10 of 10: GetTile Tileset @length refusal is a generic Smithy sentence that echoes the rejected value and drops reason/fieldList.
AWS: Tileset is @length min 1 max 100 (Smithy); an over-long value is refused with message "'Tileset' must have length at most 100", reason "FieldValidationFailed", fieldList [{name: "Tileset", message: "'Tileset' must have length at most 100"}]. Fixed text: "'<Member>' must have length at most <max>"; variable: the member name and the modeled maximum. AWS does not quote the rejected value.
Emulator: answers 400 with "1 validation error detected: Value '<the whole rejected tileset string>' at 'tileset' failed to satisfy constraint: Member must have length less than or equal to 100" and omits reason and fieldList.
Why: same as cause 4 — the required ValidationException members are absent and the message leaks the rejected value AWS deliberately does not echo.
Fix: the shared geo-maps ValidationException builder plus the GetTile length check.
Traces: geo-maps-tile-tileset-length-bound#task#3 (cluster also covers geo-maps-tile-x-label-length-bound#task#2).

## Evidence
Replay of trace set simparity-wire-aws-v1 (48 steps, 0 passed, 24 divergence clusters). Per cause, expected vs actual:

Cause 1 — geo-maps-sprites-variant-case-sensitive#task#2, GetSprites, expected 404 got 400:
  $.Error: missing (expected {'Code': 'NoSuchKey', 'Message': 'The specified key does not exist.', 'Key': 'static-assets/v2/styles/Standard/Dark/default/sprites/sprites.png', 'RequestId': '<shaped-not-asserted>', 'HostId': '<shaped-not-asserted>'}, got None)
  $headers.content-type: expected 'application/xml', got 'application/json'
  $headers.cache-control: missing (expected 'max-age=86400,must-revalidate', got None)

Cause 2 — geo-maps-static-map-bounding-box-length-bound#task#2, GetStaticMap, 400 -> 400:
  $.message: expected "'BoundingBox' must have exactly 4 entries.", got 'BoundingBox takes at most 2 longitude,latitude pair(s)'
  $.fieldList[0].message: same divergence

Cause 3 — geo-maps-static-map-compact-overlay-length#task#1, GetStaticMap, expected 200 got 400:
  $headers.content-type: expected 'image/png', got 'application/json'
  $headers.x-amz-geo-pricing-bucket: missing (expected 'Core', got None); payload absent

Cause 4 — geo-maps-static-map-compact-overlay-length#task#2, GetStaticMap, 400 -> 400:
  $.message: expected "'CompactOverlay' must have length at most 5000", got "1 validation error detected: Value at 'compactOverlay' failed to satisfy constraint: Member must have length less than or equal to 5000"
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'CompactOverlay', 'message': "'CompactOverlay' must have length at most 5000"}], got None)

Cause 5 — geo-maps-static-map-zoom-range#task#3, GetStaticMap, expected 400 got 200:
  $.message: missing (expected "'Zoom' must be greater than 0.", got None)
  $.reason: missing (expected 'FieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'Zoom', 'message': "'Zoom' must be greater than 0."}], got None)
  $headers.content-type: expected 'application/json', got 'image/jpeg'
  $headers.x-amzn-errortype: missing

Cause 6 — geo-maps-style-descriptor-case-sensitive-values-refused#task#1, GetStyleDescriptor, 400 -> 400:
  $.message: expected 'monochrome is not a supported map style. For more information about the list of supported map styles, see https://docs.aws.amazon.com/location/latest/developerguide/map-styles.html.', got "1 validation error detected: Value 'monochrome' at 'style' failed to satisfy constraint: Member must satisfy enum value set: [Standard, Monochrome, Hybrid, Satellite]"
  $.reason: missing (expected 'FieldValidationFailed'); $.fieldList: missing (expected [{'name': 'Style', ...}])
  $headers.cache-control: missing (expected 'max-age=86400,must-revalidate')

Cause 7 — geo-maps-style-descriptor-poi-density-values#task#2, GetStyleDescriptor, expected 400 got 200:
  $.message: missing (expected 'PoiDensity is not supported for style.')
  $.reason / $.fieldList: missing (expected 'FieldValidationFailed' / [{'name': 'PoiDensity', 'message': 'PoiDensity is not supported for style.'}])
  $headers.cache-control: expected 'max-age=86400,must-revalidate', got 'max-age=3600'

Cause 8 — geo-maps-tile-address-range-refusals#task#2, GetTile, 400 -> 400:
  $.message and $.fieldList[0].message: expected 'X must be an integer in the range 0..2^Zoom-1 (0..1).', got 'zoom 1 addresses tiles 0..2 on each axis'

Cause 9 — geo-maps-tile-address-range-refusals#task#5, GetTile, expected 400 got 404:
  $.message: expected "'Tileset' must be one of raster.dem, raster.satellite, vector.basemap, vector.traffic.", got 'no tileset named `vector.unlisted`'
  $.reason / $.fieldList: missing
  $headers.x-amzn-errortype: got 'ResourceNotFoundException'

Cause 10 — geo-maps-tile-tileset-length-bound#task#3, GetTile, 400 -> 400:
  $.message: expected "'Tileset' must have length at most 100", got "1 validation error detected: Value 'vector.aaaa…' at 'tileset' failed to satisfy constraint: Member must have length less than or equal to 100"
  $.reason / $.fieldList: missing

Model citations: Smithy com.amazonaws.geomaps#ValidationException {Message/Reason/FieldList all @required, jsonName message/reason/fieldList}, ValidationExceptionReason enum includes FieldValidationFailed; GetStaticMap.BoundingBox @length max 100 @pattern ^(-?\d{1,3}...)$; GetStaticMap.CompactOverlay @length min 1 max 5000; GetStaticMap.Zoom @range min 0 max 20; GetStyleDescriptor.Style -> MapStyle enum [Standard, Monochrome, Hybrid, Satellite]; GetStyleDescriptor.PoiDensity @httpQuery "poi-density"; GetTile.Tileset @required @length min 1 max 100 @pattern ^[-.\w]+$; GetTile errors include ValidationException(400) and ResourceNotFoundException(404).

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: geo-maps-sprites-variant-case-sensitive step task#2 — GET a sprites asset for a Style/ColorScheme/Variant combination with no stored object; expect 404 application/xml with Error.Code=NoSuchKey.
4. Cause 2: geo-maps-static-map-bounding-box-length-bound step task#2 — GET /v2/static/map?bounding-box=<not exactly 4 entries>; compare message and fieldList[0].message.
5. Cause 3: geo-maps-static-map-compact-overlay-length step task#1 — GET /v2/static/map with a compact-overlay within @length 1..5000; expect 200 image/png with x-amz-geo-pricing-bucket.
6. Cause 4: geo-maps-static-map-compact-overlay-length step task#2 — compact-overlay longer than 5000; compare message, reason and fieldList.
7. Cause 5: geo-maps-static-map-zoom-range step task#3 — GET /v2/static/map?zoom=0; expect 400 ValidationException, not a rendered image.
8. Cause 6: geo-maps-style-descriptor-case-sensitive-values-refused step task#1 — GET /v2/styles/monochrome/descriptor; compare message, reason, fieldList and Cache-Control.
9. Cause 7: geo-maps-style-descriptor-poi-density-values step task#2 — GET /v2/styles/{Style}/descriptor?poi-density=... for a style that does not support it; expect 400.
10. Cause 8: geo-maps-tile-address-range-refusals step task#2 — GET /v2/tiles/{Tileset}/1/{X}/{Y} with X beyond 2^Zoom-1; compare message and fieldList[0].message.
11. Cause 9: geo-maps-tile-address-range-refusals step task#5 — GET /v2/tiles/vector.unlisted/{Z}/{X}/{Y}; expect 400 ValidationException, not 404 ResourceNotFoundException.
12. Cause 10: geo-maps-tile-tileset-length-bound step task#3 — Tileset longer than 100 chars; compare message, reason and fieldList.
