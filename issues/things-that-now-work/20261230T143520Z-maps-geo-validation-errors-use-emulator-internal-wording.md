Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-style-descriptor-case-sensitive-values-refused
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-style-descriptor-case-sensitive-values-refused geo-maps-tile-address-range-refusals
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetStyleDescriptor|4xx->4xx|$.fieldList[*]
Issue-Key: maps.geo|GetStyleDescriptor|4xx->4xx|$.fieldList[*].message
Issue-Key: maps.geo|GetStyleDescriptor|4xx->4xx|$.message
Issue-Key: maps.geo|GetTile|4xx->4xx|$.fieldList[*].message
Issue-Key: maps.geo|GetTile|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: e6d3e1fc55d8335490c178eebbbddb3bf621b6a1

# maps.geo validation errors use emulator-internal wording and omit modeled fieldList entries

> _Note: this issue was identified against the code base at commit `e6d3e1fc55d8335490c178eebbbddb3bf621b6a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetStyleDescriptor

## Description
Two causes in this bundle. Both are maps.geo 400 ValidationException responses where the HTTP status (400) and the error shape are right but the human-readable `message` is the emulator's own phrasing rather than the service's, and in one case the modeled `fieldList` is short an entry. Smithy (services/service-com-amazonaws-geomaps-mapsservice): ValidationException is httpError 400 with REQUIRED members Message (jsonName `message`), Reason (`reason`) and FieldList (`fieldList`, list of ValidationExceptionField{name,message} - both members required). So the per-field list is part of the contract, not decoration.

Cause 1 of 2: GetStyleDescriptor rejects an invalid/unsupported `political-view` with the wrong documentation reference and with only ONE fieldList entry.
  AWS: for a political-view value that is not a valid ISO country code, the message is the fixed text "'PoliticalView' must contain a valid country code in compliance with ISO-3166-1-Alpha-2 or ISO-3166-1-Alpha-3 standards. <value> is not a valid country code. For more information on the supported country codes, see https://www.iso.org/iso-3166-country-codes.html." - the only variable part is <value>, the political-view string exactly as the client sent it (case preserved; the recorded request sent a lower-case value and the response echoes it verbatim). The same text appears both at $.message and at $.fieldList[0].message, with $.fieldList[0].name = "PoliticalView". AWS additionally emits a SECOND fieldList entry for the same field, name "PoliticalView", whose message is the fixed text "<value> is not a supported political view for style <Style>. For more information about the list of supported political views, see https://docs.aws.amazon.com/location/latest/developerguide/maps-localization-internationalization.html." - variable parts are <value> (the request's political-view) and <Style> (the MapStyle httpLabel from the request URI). Smithy: GetStyleDescriptor.PoliticalView -> CountryCode, @length 2..3, @pattern ^([A-Z]{2}|[A-Z]{3})$; ValidationException.FieldList required. Status/code taken from the recorded response (400 ValidationException).
  Emulator: returns 400 ValidationException with the first sentence pair correct but the trailing citation replaced by "...see https://docs.aws.amazon.com/location/latest/developerguide/map-political-views.html." at BOTH $.message and $.fieldList[0].message, and emits only one fieldList element - $.fieldList[1] is absent.
  Why: a client that surfaces the validation message to an operator gets a link the service never returns, and a client that walks fieldList to explain WHICH constraint failed never learns that the value was additionally unsupported for the requested style - it sees a one-entry list where the service returns two, so per-field remediation logic silently handles half the problem.
  Fix: GetStyleDescriptor's input validation / ValidationException construction - the political-view validator must emit the ISO-3166 citation in the message template and append the second "not a supported political view for style" field entry.
  Traces: geo-maps-style-descriptor-case-sensitive-values-refused#task#3 (expected_status 400, actual_status 400; $.message, $.fieldList[0].message value_mismatch, $.fieldList[1] missing).

Cause 2 of 2: GetTile rejects an out-of-range Z with the emulator's internal tileset phrasing instead of the service's field message.
  AWS: an out-of-range zoom label yields 400 ValidationException whose message is the fixed text "'Z' must be between 0 and <max>." - the variable part is <max>, the maximum zoom the addressed tileset serves (17 for the tileset in the recording). The identical text is repeated at $.fieldList[0].message. Smithy: GetTile.Z -> SensitiveString @httpLabel, @length max 2, @pattern \\d+, required; GetTile errors include ValidationException (httpError 400).
  Emulator: returns 400 ValidationException whose $.message and $.fieldList[0].message are instead "tileset `vector.basemap` has tiles for zoom 0..=17" - internal wording that names the tileset and uses Rust range syntax, and that does not name the offending input member at all.
  Why: the quoted member name ('Z') is how a client maps the failure back to a request parameter; a message that names a tileset instead means message-driven error handling and operator-facing surfaces do not recognise this as a parameter-range rejection, and the wording differs from AWS for every out-of-range tile request, not just this one.
  Fix: GetTile's tile-address validation / its ValidationException message construction.
  Traces: geo-maps-tile-address-range-refusals#task#4 (expected_status 400, actual_status 400; $.message and $.fieldList[0].message value_mismatch).

Neither cause was reported as owned by an open issue by the replay (`owned_by` empty for both clusters); no currently open maps.geo issue covers validation-message wording.

## Evidence
Cause 1 - geo-maps-style-descriptor-case-sensitive-values-refused#task#3, GetStyleDescriptor, expected 400 / actual 400:
  $.message expected "'PoliticalView' must contain a valid country code in compliance with ISO-3166-1-Alpha-2 or ISO-3166-1-Alpha-3 standards. tur is not a valid country code. For more information on the supported country codes, see https://www.iso.org/iso-3166-country-codes.html."
  $.message actual   "'PoliticalView' must contain a valid country code in compliance with ISO-3166-1-Alpha-2 or ISO-3166-1-Alpha-3 standards. tur is not a valid country code. For more information on the supported country codes, see https://docs.aws.amazon.com/location/latest/developerguide/map-political-views.html."
  $.fieldList[0].message: same mismatch.
  $.fieldList[1]: missing - expected {'name': 'PoliticalView', 'message': '<value> is not a supported political view for style <Style>. For more information about the list of supported political views, see https://docs.aws.amazon.com/location/latest/developerguide/maps-localization-internationalization.html.'} (recording instantiates <value>=tur, <Style>=Monochrome), got None.

Cause 2 - geo-maps-tile-address-range-refusals#task#4, GetTile, expected 400 / actual 400:
  $.message expected "'Z' must be between 0 and 17." (fixed text "'Z' must be between 0 and " + tileset max zoom + "."), got "tileset `vector.basemap` has tiles for zoom 0..=17".
  $.fieldList[0].message: same mismatch.

Model references: ValidationException {message required, reason required, fieldList required: list<ValidationExceptionField{name required, message required}>}, httpError 400; GetTile errors include ValidationException; GetStyleDescriptor.PoliticalView @length 2..3 @pattern ^([A-Z]{2}|[A-Z]{3})$.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay fixture geo-maps-style-descriptor-case-sensitive-values-refused, step task#3 - GET /v2/styles/{Style}/descriptor with a lower-case/unsupported political-view value. Compare $.message, $.fieldList[0].message and the presence of $.fieldList[1] against the recorded 400 body.
3. Cause 2: replay fixture geo-maps-tile-address-range-refusals, step task#4 - GET /v2/tiles/{Tileset}/{Z}/{X}/{Y} with a Z above the tileset maximum. Compare $.message and $.fieldList[0].message against the recorded 400 body.
4. Both steps return the right status (400) and error shape, so only the message/fieldList comparison shows the divergence.
