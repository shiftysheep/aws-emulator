Issue-Source: trace-sweep-divergence
Issue-Trace: autocomplete-bias-position-entry-count
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autocomplete-bias-position-entry-count autocomplete-include-countries-bounds autocomplete-query-and-filter-bounds-refused autocomplete-query-text-length-bounds-rejected geocode-address-number-length-bound getplace-place-id-length-bound reverse-geocode-additional-features-count-bounds reverse-geocode-include-place-types-count-bounds search-nearby-business-chain-filter-bounds search-nearby-next-token-bounds search-text-query-and-geometry-bounds-refused search-text-query-id-bounds suggest-additional-features-count-bounds suggest-query-and-geometry-bounds-refused suggest-query-text-length-bounds-rejected
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|Autocomplete|4xx->4xx|$.fieldList[*].message
Issue-Key: geo-places|Autocomplete|4xx->4xx|$.message
Issue-Key: geo-places|Geocode|4xx->4xx|$.fieldList[*].message
Issue-Key: geo-places|Geocode|4xx->4xx|$.message
Issue-Key: geo-places|Geocode|4xx->4xx|$.fieldList[*]
Issue-Key: geo-places|GetPlace|4xx->4xx|$.fieldList[*].message
Issue-Key: geo-places|GetPlace|4xx->4xx|$.message
Issue-Key: geo-places|ReverseGeocode|4xx->4xx|$.fieldList[*].message
Issue-Key: geo-places|ReverseGeocode|4xx->4xx|$.message
Issue-Key: geo-places|SearchNearby|4xx->4xx|$.fieldList[*].message
Issue-Key: geo-places|SearchNearby|4xx->4xx|$.message
Issue-Key: geo-places|SearchText|4xx->4xx|$.fieldList[*].message
Issue-Key: geo-places|SearchText|4xx->4xx|$.message
Issue-Key: geo-places|Suggest|4xx->4xx|$.fieldList[*].message
Issue-Key: geo-places|Suggest|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 43999cde755369b017dd94f6ad4a5e65e6d92fc3

# geo-places ValidationException length-constraint messages reworded ('must have a length of at most N')

> _Note: this issue was identified against the code base at commit `43999cde755369b017dd94f6ad4a5e65e6d92fc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Autocomplete

## Description
Eight distinct causes, all one family: when a request violates a modeled @length constraint, geo-places refuses it 400 ValidationException whose Message and whose per-field FieldList entry both use AWS's fixed wording "'<member path>' must have length at most <N>" / "'<member path>' must have length at least <N>". The emulator substitutes its own template, "'<member path>' must have a length of at most <N>" / "...a length of at least <N>" — the same status (400), the same reason, the same field names, but a message no AWS client ever sees. Only the member path (taken from the request's own member, dotted for nested members such as 'QueryComponents.AddressNumber' or 'Filter.IncludeBusinessChains') and the bound <N> (taken from the model's length trait) are variable; the rest is fixed text and is reproduced wrongly here. Each cause below is one operation/member where the corpus pins the wording; all eight must be closed.

=== Cause 1 of 8: Autocomplete.BiasPosition length ===
AWS: Smithy — AutocompleteRequest$BiasPosition targets Position with @length(min:2,max:2); over-length refusal is ValidationException (HTTP 400, reason FieldValidationFailed), message "'BiasPosition' must have length at most 2", repeated as the single fieldList entry {name:'BiasPosition'}.
Emulator: same 400 and same field name, but message and fieldList[0].message read "'BiasPosition' must have a length of at most 2".
Why: a client (or a test, or a support log) matching on AWS's refusal text does not recognise the emulator's, so error-text assertions and message-driven branching diverge from production.
Fix: the shared constraint-message builder the service's validation layer uses to render @length violations (state.rs's check_* helpers that mint ValidationException/ValidationExceptionField), not the per-operation handlers.
Traces: autocomplete-bias-position-entry-count#task#2 (representative; cluster also covers autocomplete-bias-position-entry-count#task#3, autocomplete-include-countries-bounds#task#2 and #task#3, autocomplete-query-and-filter-bounds-refused#task#3, autocomplete-query-text-length-bounds-rejected#task#2 and #task#3).

=== Cause 2 of 8: Geocode QueryComponents.AddressNumber max length ===
AWS: Smithy — GeocodeRequest$QueryComponents -> GeocodeQueryComponents$AddressNumber, @length max 100; refusal message "'QueryComponents.AddressNumber' must have length at most 100" in Message and in the fieldList entry named 'QueryComponents.AddressNumber'.
Emulator: "'QueryComponents.AddressNumber' must have a length of at most 100".
Why: as Cause 1.
Fix: same constraint-message builder.
Traces: geocode-address-number-length-bound#task#2.

=== Cause 3 of 8: Geocode QueryComponents.AddressNumber min length, plus an extra pattern violation merged into Message ===
AWS: same member, @length min 1; refusal message "'QueryComponents.AddressNumber' must have length at least 1" with ONE fieldList entry carrying exactly that text.
Emulator: message reads "'QueryComponents.AddressNumber' must have a length of at least 1; 'QueryComponents.AddressNumber' must match regex ^[^;]+$" — the reworded length text AND a second, pattern-constraint sentence AWS does not emit for this input, semicolon-joined into the top-level Message, while fieldList[0].message carries only the reworded length half. AWS reports the single violation it refused on.
Why: the client sees a refusal citing a regex it did not violate, and Message and FieldList disagree with each other.
Fix: the constraint-message builder plus the validation layer's rule that one refused member reports the violations AWS reports for it (the length bound), not every constraint on the member.
Traces: geocode-address-number-length-bound#task#3.

=== Cause 4 of 8: GetPlace.PlaceId max length ===
AWS: Smithy — GetPlaceRequest$PlaceId (@httpLabel, @length max 500); refusal message "'PlaceId' must have length at most 500", echoed in the fieldList entry named 'PlaceId'.
Emulator: "'PlaceId' must have a length of at most 500".
Why: as Cause 1.
Fix: same constraint-message builder.
Traces: getplace-place-id-length-bound#task#4.

=== Cause 5 of 8: ReverseGeocode.AdditionalFeatures min length ===
AWS: Smithy — ReverseGeocodeRequest$AdditionalFeatures targets ReverseGeocodeAdditionalFeatureList, @length(min:1,max:3); refusal message "'AdditionalFeatures' must have length at least 1".
Emulator: "'AdditionalFeatures' must have a length of at least 1".
Why: as Cause 1.
Fix: same constraint-message builder.
Traces: reverse-geocode-additional-features-count-bounds#task#2 (cluster also covers reverse-geocode-include-place-types-count-bounds#task#2).

=== Cause 6 of 8: SearchNearby Filter.IncludeBusinessChains max length ===
AWS: Smithy — SearchNearbyFilter$IncludeBusinessChains (FilterBusinessChainList, max 10 entries); refusal message "'Filter.IncludeBusinessChains' must have length at most 10" with the fieldList entry named 'Filter.IncludeBusinessChains'.
Emulator: "'Filter.IncludeBusinessChains' must have a length of at most 10".
Why: as Cause 1.
Fix: same constraint-message builder.
Traces: search-nearby-business-chain-filter-bounds#task#2 (cluster also covers #task#3, search-nearby-next-token-bounds#task#2 and #task#3).

=== Cause 7 of 8: SearchText.BiasPosition min length ===
AWS: Smithy — SearchTextRequest$BiasPosition (Position, @length(min:2,max:2)); refusal message "'BiasPosition' must have length at least 2".
Emulator: "'BiasPosition' must have a length of at least 2".
Why: as Cause 1.
Fix: same constraint-message builder.
Traces: search-text-query-and-geometry-bounds-refused#task#4 (cluster also covers #task#5, #task#6, #task#7, search-text-query-id-bounds#task#2 and #task#3).

=== Cause 8 of 8: Suggest.AdditionalFeatures min length ===
AWS: Smithy — SuggestRequest$AdditionalFeatures (SuggestAdditionalFeatureList, @length(min:1,max:5)); refusal message "'AdditionalFeatures' must have length at least 1".
Emulator: "'AdditionalFeatures' must have a length of at least 1".
Why: as Cause 1.
Fix: same constraint-message builder.
Traces: suggest-additional-features-count-bounds#task#2 (cluster also covers suggest-query-and-geometry-bounds-refused#task#3, #task#4, #task#5, #task#8, #task#9, suggest-query-text-length-bounds-rejected#task#2 and #task#3).

No open geo-places issue covers this wording family: 20261223T213330Z-geo-places-autocomplete-wrong-behavior--r3.md is about AutocompleteResultItem$Language, 20261228T192212Z-geo-places-searchtext-omits-maxresults-from-the-queryid-mutual-exclusion.md is about one SearchText mutual-exclusion field list, and 20261229T143526Z-geo-places-data-plane-searchnearby-filters-suggest-and.md is about catalog coverage.

## Evidence
Every cause: HTTP status matches (400) and the fieldList field NAMES match; only the message text diverges, in both $.message and $.fieldList[*].message.
Cause 1 — expected $.message and $.fieldList[0].message "'BiasPosition' must have length at most 2"; actual "'BiasPosition' must have a length of at most 2" (autocomplete-bias-position-entry-count#task#2, 7 affected steps).
Cause 2 — expected "'QueryComponents.AddressNumber' must have length at most 100"; actual "...must have a length of at most 100".
Cause 3 — expected $.message "'QueryComponents.AddressNumber' must have length at least 1" and ONE matching fieldList entry; actual $.message "'QueryComponents.AddressNumber' must have a length of at least 1; 'QueryComponents.AddressNumber' must match regex ^[^;]+$" while $.fieldList[0].message is only the first half.
Cause 4 — expected "'PlaceId' must have length at most 500"; actual "...a length of at most 500".
Cause 5 — expected "'AdditionalFeatures' must have length at least 1"; actual "...a length of at least 1".
Cause 6 — expected "'Filter.IncludeBusinessChains' must have length at most 10"; actual "...a length of at most 10".
Cause 7 — expected "'BiasPosition' must have length at least 2"; actual "...a length of at least 2".
Cause 8 — expected "'AdditionalFeatures' must have length at least 1"; actual "...a length of at least 1".
Supporting source: the refusals are minted by the shared check_* / ValidationException helpers in services/service-com-amazonaws-geoplaces-placesservice/src/state.rs, which every ops/*.rs handler calls (e.g. ops/autocomplete.rs:215-224, 237-242).

## Steps to Reproduce
1. Boot the emulator and point a geo-places client at it.
2. Cause 1: client.autocomplete(QueryText="Spok", BiasPosition=[-117.4,47.66,0.0]) (three entries) -> 400 ValidationException; read Message and FieldList[0].Message and compare with AWS's "'BiasPosition' must have length at most 2".
3. Cause 2/3: client.geocode(QueryComponents={"AddressNumber": "<101 chars>"}) and then "" -> compare the refusal text with "'QueryComponents.AddressNumber' must have length at most 100" / "... at least 1" and note the extra "must match regex ^[^;]+$" clause in the second.
4. Cause 4: client.get_place(PlaceId="<501 chars>").
5. Cause 5/8: reverse_geocode / suggest with AdditionalFeatures=[].
6. Cause 6: search_nearby with Filter={"IncludeBusinessChains": [11 ids]}.
7. Cause 7: search_text with BiasPosition=[-122.0] (one entry).
8. Or replay the fixture steps in Issue-Trace/Issue-Step and trace_ids.
