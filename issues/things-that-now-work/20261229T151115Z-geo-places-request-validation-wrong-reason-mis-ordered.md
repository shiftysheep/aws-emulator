Issue-Source: trace-sweep-divergence
Issue-Trace: suggest-query-and-geometry-bounds-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: suggest-query-and-geometry-bounds-refused getplace-place-id-length-bound search-nearby-next-token-bounds search-text-query-id-bounds search-text-query-and-geometry-bounds-refused search-nearby-business-chain-filter-bounds search-nearby-business-chain-length-bounds-rejected autocomplete-include-countries-bounds
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|Suggest|4xx->2xx|$.fieldList
Issue-Key: geo-places|Suggest|4xx->2xx|$.message
Issue-Key: geo-places|Suggest|4xx->2xx|$.reason
Issue-Key: geo-places|Suggest|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: geo-places|Suggest|4xx->2xx|status
Issue-Key: geo-places|GetPlace|4xx->4xx|$.reason
Issue-Key: geo-places|SearchNearby|4xx->4xx|$.reason
Issue-Key: geo-places|SearchText|4xx->4xx|$.reason
Issue-Key: geo-places|SearchNearby|4xx->2xx|$.fieldList
Issue-Key: geo-places|SearchNearby|4xx->2xx|$.message
Issue-Key: geo-places|SearchNearby|4xx->2xx|$.reason
Issue-Key: geo-places|SearchNearby|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: geo-places|SearchNearby|4xx->2xx|status
Issue-Key: geo-places|Autocomplete|2xx->4xx|$.ResultItems
Issue-Key: geo-places|Autocomplete|2xx->4xx|$headers.x-amz-geo-pricing-bucket
Issue-Key: geo-places|Autocomplete|2xx->4xx|status
Issue-Related: 20261229T151115Z-geo-places-validationexception-length-constraint-messages-reworded-must.md
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 43999cde755369b017dd94f6ad4a5e65e6d92fc3

# geo-places request validation: wrong Reason, mis-ordered mutual-exclusion lists, missing refusals

> _Note: this issue was identified against the code base at commit `43999cde755369b017dd94f6ad4a5e65e6d92fc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Suggest

## Description
Seven causes in geo-places' request-validation layer: two requests AWS refuses are answered 200, one request AWS accepts is refused 400, three refusals carry the wrong ValidationException Reason, and one names its mutually exclusive fields in the wrong order. All seven must be closed.

=== Cause 1 of 7: Suggest does not enforce the exactly-one area group ===
AWS: Smithy — SuggestRequest$BiasPosition documents "The fields BiasPosition, FilterBoundingBox, and FilterCircle are mutually exclusive", and recorded behavior is that Suggest REQUIRES exactly one of them: a request that sets none is refused 400 ValidationException with Reason 'FieldValidationFailed', Message "Exactly one of the following fields must be set: 'BiasPosition', 'Filter.BoundingBox', 'Filter.Circle'." and a fieldList entry per member of the group ('BiasPosition', 'Filter.BoundingBox', 'Filter.Circle'), each carrying that same message. The member names and their order are fixed text; nothing in the message is per-request.
Emulator: answers HTTP 200 — no Message, no reason, no fieldList, no x-amzn-errortype — because it models the group as at-most-one (crate::state::members_present + only_one_of_exception, refusing only when more than one is present) rather than exactly-one for this operation.
Why: a client that omits the area entirely gets a successful but unanchored suggestion list instead of the 400 that tells it to supply a bias or a filter geometry, so a real integration fails only in production.
Fix: Suggest's input validation in its handler (ops/suggest.rs), which must require one of the area group the way SearchText's exactly-one group is required.
Traces: suggest-query-and-geometry-bounds-refused#task#2.

=== Cause 2 of 7: SearchNearby accepts unlisted BusinessChain IDs ===
AWS: Smithy — SearchNearbyFilter$IncludeBusinessChains plus ValidationException (HTTP 400). Recorded behavior: an entry that is not a supported BusinessChain ID is refused with Reason 'FieldValidationFailed' and Message "'Filter.IncludeBusinessChains' contains the following entries that are invalid BusinessChain IDs: <comma-separated unlisted ids from the request>. For more information about the list of supported BusinessChain IDs, see https://docs.aws.amazon.com/location/latest/developerguide/places-filtering.html#business-chains" — only the id list is variable — and one fieldList entry named 'Filter.IncludeBusinessChains' carrying that text.
Emulator: answers 200 with no error at all; the handler applies IncludeBusinessChains as a plain retain over the catalog and validates no entry against a supported-id vocabulary.
Why: a client that mistypes a chain id gets an empty/unfiltered 200 instead of a 400 naming the bad id, so the mistake surfaces as "no places here".
Fix: SearchNearby's input validation in its handler (ops/search_nearby.rs) — a supported BusinessChain ID vocabulary checked before the filter is applied. (The analogous Category ID gap is Cause 3 of the open behavioral issue 20261229T143526Z-geo-places-data-plane-searchnearby-filters-suggest-and.md; that issue carries neither this wire step nor the BusinessChain vocabulary.)
Traces: search-nearby-business-chain-filter-bounds#task#4 (cluster also covers search-nearby-business-chain-length-bounds-rejected#task#2, #task#3, #task#4).

=== Cause 3 of 7: Autocomplete refuses an in-bounds IncludeCountries request ===
AWS: Smithy — AutocompleteFilter$IncludeCountries; a request whose country filter is within its modeled bounds is answered HTTP 200 with ResultItems (a Locality result with PlaceId, PlaceType, Title and Address.Label) and the x-amz-geo-pricing-bucket header.
Emulator: refuses the same request with HTTP 400 and returns no ResultItems and no pricing-bucket header at all.
Why: a valid country-filtered autocomplete is rejected outright, so the feature is unusable for the inputs AWS accepts.
Fix: Autocomplete's IncludeCountries validation in its handler (ops/autocomplete.rs, the country-filter path around the include_countries retain), which refuses inputs inside the modeled bound.
Traces: autocomplete-include-countries-bounds#task#4.

=== Cause 4 of 7: GetPlace reports Reason 'CannotParse' for a PlaceId length violation ===
AWS: Smithy — ValidationException$Reason is a ValidationExceptionReason enum ('UnknownOperation','Missing','CannotParse','FieldValidationFailed','Other','UnknownField'); a field that violates its own constraint is refused with Reason 'FieldValidationFailed' — 'CannotParse' is for input that cannot be read at all.
Emulator: answers 400 with reason 'CannotParse' for a PlaceId that is merely out of bounds, because it classifies any opaque-handle decode failure as unparseable.
Why: a client branching on Reason treats a field-level validation error as a malformed-request error, and never surfaces the offending field.
Fix: GetPlace's PlaceId validation / the opaque-handle decode path (state.rs's decode_opaque and the GetPlace handler), which must classify a constraint violation on a named field as FieldValidationFailed.
Traces: getplace-place-id-length-bound#task#3.

=== Cause 5 of 7: SearchNearby reports Reason 'CannotParse' for a NextToken violation ===
AWS: as Cause 4 — SearchNearbyRequest$NextToken (Token, @length 1..2000) out of bounds is refused with Reason 'FieldValidationFailed'.
Emulator: 400 with reason 'CannotParse'.
Why: as Cause 4; pagination errors are misclassified.
Fix: same opaque-token decode/classification path, reached from SearchNearby's handler.
Traces: search-nearby-next-token-bounds#task#1.

=== Cause 6 of 7: SearchText reports Reason 'CannotParse' for a QueryId violation ===
AWS: as Cause 4 — SearchTextRequest$QueryId (@length 1..500) out of bounds is refused with Reason 'FieldValidationFailed'.
Emulator: 400 with reason 'CannotParse'.
Why: as Cause 4.
Fix: same opaque-token decode/classification path, reached from SearchText's handler.
Traces: search-text-query-id-bounds#task#1.

=== Cause 7 of 7: SearchText lists its mutually exclusive fields in the wrong order ===
AWS: Smithy — SearchTextRequest declares QueryText before QueryId, and the exactly-one refusal names them in that declared order: Message and every fieldList entry read "Exactly one of the following fields must be set: 'QueryText', 'QueryId'." (all fixed text).
Emulator: emits "Exactly one of the following fields must be set: 'QueryId', 'QueryText'." in Message and in both fieldList entries — the group's members sorted rather than kept in model order.
Why: the refusal text differs from production for every request that sets neither field, so message assertions and documentation copied from AWS do not match.
Fix: the mutual-exclusion message builder in the service's validation layer (crate::state::only_one_of_exception and the member-group constants it renders), which must preserve the model's member order.
Traces: search-text-query-and-geometry-bounds-refused#task#2. (The related open issue 20261228T192212Z-geo-places-searchtext-omits-maxresults-from-the-queryid-mutual-exclusion.md is about a MISSING MaxResults entry in a different SearchText refusal and does not carry this step or this ordering defect.)

## Evidence
Cause 1 — expected HTTP 400 with $.reason 'FieldValidationFailed', $.message "Exactly one of the following fields must be set: 'BiasPosition', 'Filter.BoundingBox', 'Filter.Circle'.", $.fieldList of three entries ('BiasPosition','Filter.BoundingBox','Filter.Circle') each with that message, and an x-amzn-errortype header; actual HTTP 200 with none of them (suggest-query-and-geometry-bounds-refused#task#2).
Cause 2 — expected HTTP 400, $.reason 'FieldValidationFailed', $.message "'Filter.IncludeBusinessChains' contains the following entries that are invalid BusinessChain IDs: Not_A_Listed_Chain. For more information about the list of supported BusinessChain IDs, see https://docs.aws.amazon.com/location/latest/developerguide/places-filtering.html#business-chains" and a matching fieldList entry; actual HTTP 200, no body error, no x-amzn-errortype (4 affected steps).
Cause 3 — expected HTTP 200 with $.ResultItems = [{PlaceId, PlaceType 'Locality', Title, Address.Label}] and the x-amz-geo-pricing-bucket header; actual HTTP 400 with no ResultItems and no header.
Cause 4 — expected $.reason 'FieldValidationFailed'; actual 'CannotParse' (status 400 both).
Cause 5 — expected $.reason 'FieldValidationFailed'; actual 'CannotParse'.
Cause 6 — expected $.reason 'FieldValidationFailed'; actual 'CannotParse'.
Cause 7 — expected $.message and $.fieldList[0].message and $.fieldList[1].message "Exactly one of the following fields must be set: 'QueryText', 'QueryId'."; actual "Exactly one of the following fields must be set: 'QueryId', 'QueryText'."
Supporting source: the at-most-one group logic is services/service-com-amazonaws-geoplaces-placesservice/src/ops/autocomplete.rs:244-263 (crate::state::members_present / only_one_of_exception over crate::state::AREA_GROUP), mirrored by the other handlers; opaque handles are decoded exactly by state.rs's decode_opaque / resolve_place (state.rs:3903-3911).

## Steps to Reproduce
1. Boot the emulator and point a geo-places client at it.
2. Cause 1: client.suggest(QueryText="Portl") with no BiasPosition, Filter.BoundingBox or Filter.Circle -> observe HTTP 200 instead of the 400 ValidationException naming all three fields.
3. Cause 2: client.search_nearby(QueryPosition=[-122.6765,45.5231], QueryRadius=4000, Filter={"IncludeBusinessChains":["Not_A_Listed_Chain"]}) -> observe HTTP 200 instead of the 400 naming the unlisted id.
4. Cause 3: replay autocomplete-include-countries-bounds#task#4 (an IncludeCountries filter inside its modeled bound) -> observe HTTP 400 where AWS answers 200 with a Locality result.
5. Causes 4-6: client.get_place(PlaceId="<501 chars>"), client.search_nearby(..., NextToken="<2001 chars>"), client.search_text(QueryId="<501 chars>") -> read Reason, observe 'CannotParse'.
6. Cause 7: client.search_text(BiasPosition=[-122.0,45.0]) with neither QueryText nor QueryId -> read Message, observe the fields listed as 'QueryId', 'QueryText'.
7. Or replay the fixture steps in Issue-Trace/Issue-Step and trace_ids.
