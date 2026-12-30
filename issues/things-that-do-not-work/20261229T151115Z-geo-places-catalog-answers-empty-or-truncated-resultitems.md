Issue-Source: trace-sweep-divergence
Issue-Trace: geocode-address-number-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geocode-address-number-length-bound get-place-additional-features-count-rejected getplace-address-names-mode-enum getplace-place-id-length-bound autocomplete-bias-position-entry-count autocomplete-include-countries-bounds autocomplete-query-and-filter-bounds-refused reverse-geocode-include-place-types-count-bounds reverse-geocode-include-place-types-enum reverse-geocode-max-results-range search-nearby-business-chain-filter-bounds search-nearby-business-chain-length-bounds-rejected search-text-query-and-geometry-bounds-refused search-text-travel-mode-values suggest-query-and-geometry-bounds-refused suggest-travel-mode-enum-rejected
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|Geocode|2xx->2xx|$.ResultItems[*]
Issue-Key: geo-places|Autocomplete|2xx->2xx|$.ResultItems[*]
Issue-Key: geo-places|Autocomplete|2xx->2xx|$headers.x-amz-geo-pricing-bucket
Issue-Key: geo-places|ReverseGeocode|2xx->2xx|$.ResultItems[*]
Issue-Key: geo-places|ReverseGeocode|2xx->2xx|$.ResultItems[*].PlaceType
Issue-Key: geo-places|SearchNearby|2xx->2xx|$.ResultItems
Issue-Key: geo-places|SearchNearby|2xx->2xx|$.ResultItems[*]
Issue-Key: geo-places|SearchText|2xx->2xx|$.ResultItems[*]
Issue-Key: geo-places|Suggest|2xx->2xx|$.QueryRefinements[*]
Issue-Key: geo-places|Suggest|2xx->2xx|$.ResultItems
Issue-Key: geo-places|Suggest|2xx->2xx|$.ResultItems[*].Query
Issue-Key: geo-places|Suggest|2xx->2xx|$.ResultItems[*].SuggestResultItemType
Issue-Key: geo-places|Suggest|2xx->2xx|$.ResultItems[*].Title
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 43999cde755369b017dd94f6ad4a5e65e6d92fc3

# geo-places catalog answers empty or truncated ResultItems for recorded place queries

> _Note: this issue was identified against the code base at commit `43999cde755369b017dd94f6ad4a5e65e6d92fc3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Geocode

## Description
Ten causes, all the same shape: a well-formed query that AWS answers HTTP 200 with populated ResultItems is answered 200 with an EMPTY list, a list missing its leading item, or an item of the wrong kind. The status, the headers and the envelope are right; the place data is not there. Each operation's result CONTENT is recorded behavior only (the model bounds ResultItems at 0..N and guarantees no count), so the requirement below is the recording's: for the anchors and queries these fixtures use, AWS returns at least the leading result with its PlaceId, PlaceType, Title and Address. All ten must be closed.

=== Cause 1 of 10: Geocode returns no result for a street address ===
AWS: Smithy — GeocodeRequest$QueryText / $QueryComponents, output GeocodeResultItemList (len 0..100). Recorded: geocoding a US street address returns a 'Street' result whose Title and Address.Label render the street, locality, region, postal code and country, with Country/Region/SubRegion/Locality/District/PostalCode/Street/StreetComponents, Position, MapView, MatchScores and ParsedQuery populated.
Emulator: ResultItems[0] is absent (HTTP 200, empty list).
Why: a client geocoding a real address gets no coordinates, so every downstream map/route call has nothing to work from.
Fix: the seeded place catalog in the service's state (state/seed.rs), which Geocode projects from — the handler's scoring itself replays on the records that exist.
Traces: geocode-address-number-length-bound#task#1 (cluster also covers get-place-additional-features-count-rejected#task#1, getplace-address-names-mode-enum#setup#1, getplace-place-id-length-bound#setup#1).

=== Cause 2 of 10: Autocomplete completes a partial locality to nothing ===
AWS: Smithy — AutocompleteRequest$QueryText (1..200), output AutocompleteResultItemList (0..20). Recorded: a partially typed US city name with a nearby BiasPosition returns a 'Locality' completion carrying PlaceId, PlaceType, Title and Address.Label for that city.
Emulator: ResultItems[0] absent.
Why: a type-ahead box stays empty for a real city prefix.
Fix: the seeded place catalog in the service's state (locality coverage near the biased anchors).
Traces: autocomplete-bias-position-entry-count#task#1 (cluster also covers autocomplete-include-countries-bounds#task#1, autocomplete-query-and-filter-bounds-refused#task#1).

=== Cause 3 of 10: ReverseGeocode returns nothing for a downtown coordinate ===
AWS: Smithy — ReverseGeocodeRequest$QueryPosition (required), output ReverseGeocodeResultItemList (0..100). Recorded: a coordinate on a dense urban block returns the point address at it (Address with AddressNumber, Street, StreetComponents, District, PostalCode, Region, SubRegion, Country), its Position, Distance and MapView, followed by the Intersection places around it.
Emulator: ResultItems[0] and the following items are absent.
Why: reverse geocoding a valid coordinate yields no address at all.
Fix: the seeded place catalog in the service's state (point addresses and intersections at the queried anchors).
Traces: reverse-geocode-include-place-types-count-bounds#task#1.

=== Cause 4 of 10: ReverseGeocode returns nothing for a city-centre coordinate ===
AWS: as Cause 3. Recorded: a coordinate in a US city returns a 'Locality' result with Country/Region/SubRegion/Locality/PostalCode, Position, Distance 0 and MapView.
Emulator: ResultItems[0] absent.
Why: as Cause 3.
Fix: the seeded place catalog in the service's state.
Traces: reverse-geocode-include-place-types-enum#task#1 (cluster also covers reverse-geocode-max-results-range#task#1).

=== Cause 5 of 10: ReverseGeocode's leading result is a Country and the second result is missing ===
AWS: as Cause 3, with MaxResults (range 1..100) raising the number of candidates. Recorded: the leading item is the point address at the coordinate and at least one further point address follows, each with AddressNumber, Street, Position, Distance and MapView.
Emulator: ResultItems[0].PlaceType is 'Country' — the coarsest record covering the point — and ResultItems[1] is absent, so MaxResults above the default has nothing to fill.
Why: a client asking for several candidates to pick the right building receives one country-level answer.
Fix: the seeded place catalog in the service's state (point-address coverage at each anchor); the handler's nearest-first ranking is correct on the records that exist.
Traces: reverse-geocode-max-results-range#task#2.

=== Cause 6 of 10: SearchNearby with a business-chain filter matches nothing ===
AWS: Smithy — SearchNearbyFilter$IncludeBusinessChains, output SearchNearbyResultItemList (0..100). Recorded: a chain-filtered nearby search in a city centre returns the chain's branches as 'PointOfInterest' items with Address, Position, Distance, Categories and BusinessChains.
Emulator: ResultItems = [].
Why: chain-based discovery (store/fuel locators) silently shows no results.
Fix: the seeded place catalog in the service's state (branded chain coverage near the queried anchors).
Traces: search-nearby-business-chain-filter-bounds#task#1.

=== Cause 7 of 10: SearchNearby returns nothing for a chain POI query ===
AWS: as Cause 6. Recorded: the search returns a 'PointOfInterest' whose Address.Label leads with the business name, with Categories and BusinessChains populated.
Emulator: ResultItems[0] absent.
Why: as Cause 6.
Fix: the seeded place catalog in the service's state.
Traces: search-nearby-business-chain-length-bounds-rejected#task#1.

=== Cause 8 of 10: SearchText returns nothing for a city query ===
AWS: Smithy — SearchTextRequest$QueryText, output SearchTextResultItemList (0..100). Recorded: searching a US city name with a nearby bias returns a 'Locality' result with PlaceId, Title, full Address, Position, Distance and MapView.
Emulator: ResultItems[0] absent.
Why: free-text place search answers nothing for a real city.
Fix: the seeded place catalog in the service's state.
Traces: search-text-query-and-geometry-bounds-refused#task#1 (cluster also covers search-text-travel-mode-values#task#1, #task#2, #task#3).

=== Cause 9 of 10: Suggest returns no suggestions and no query refinements ===
AWS: Smithy — SuggestRequest$QueryText, output SuggestResultItemList (0..100) and QueryRefinementList (0..10). Recorded: a truncated city name returns Place suggestions (SuggestResultItemType 'Place', each with Title and Place.PlaceId/PlaceType/Address.Label) AND a QueryRefinements entry giving RefinedTerm, OriginalTerm, StartIndex and EndIndex for the completed term.
Emulator: ResultItems = [] and QueryRefinements[0] absent.
Why: the type-ahead box is empty and the "did you mean" refinement never appears.
Fix: the seeded place catalog in the service's state, plus Suggest's query-refinement projection which only emits a refinement when a candidate matched.
Traces: suggest-query-and-geometry-bounds-refused#task#1.

=== Cause 10 of 10: Suggest returns a Place where AWS returns a category Query suggestion ===
AWS: as Cause 9, plus SuggestResultItem$Query (QueryId + QueryType). Recorded: a category-like partial term suggests the CATEGORY as a query to re-run — SuggestResultItemType 'Query', Title the category term, and a Query member carrying an opaque QueryId and QueryType 'Category' (the QueryId value itself is per-run and not a requirement).
Emulator: the leading item is a Place suggestion titled with a matching business name, SuggestResultItemType 'Place', and no Query member at all — the handler never mints category query suggestions.
Why: a client cannot take the "search this category" path at all, since the QueryId that SearchText consumes is never handed out.
Fix: Suggest's handler (ops/suggest.rs) — the query-term/category suggestion branch and the QueryId it mints (state.rs's encode_query_id) — plus the category vocabulary in the seeded catalog.
Traces: suggest-travel-mode-enum-rejected#task#1 (cluster also covers #task#2, #task#3).

The open behavioral issue 20261229T143526Z-geo-places-data-plane-searchnearby-filters-suggest-and.md reports the same catalog root cause from five BEHAVIORAL checks, but carries none of these wire fixture steps and none of Causes 1, 2, 5, 8, 9 or 10; the other two open geo-places issues are about AutocompleteResultItem$Language and a SearchText refusal message.

## Evidence
All ten: HTTP 200 expected and returned; the divergence is the content of ResultItems.
Cause 1 — expected ResultItems[0] = {PlaceId, PlaceType 'Street', Title 'Capitol Way S, Olympia, WA 98501, United States', Address{Label, Country{Code2 US,Code3 USA,Name}, Region{WA}, SubRegion, Locality, District, PostalCode, Street, StreetComponents}, Position, MapView, MatchScores, ParsedQuery}; actual None (4 affected steps).
Cause 2 — expected ResultItems[0] = {PlaceId, PlaceType 'Locality', Title 'United States, WA, 99201, Spokane', Address.Label 'Spokane, WA, United States'}; actual None (3 affected steps).
Cause 3 — expected ResultItems[0] a point address ('1446 Bannock St, Denver, CO 80202, United States') plus ResultItems[1] an 'Intersection' item; actual None.
Cause 4 — expected ResultItems[0] = {PlaceType 'Locality', Title 'Tacoma, WA, United States', Address{...}, Position, Distance 0, MapView}; actual None (2 affected steps).
Cause 5 — expected ResultItems[0] a point address and ResultItems[1] a second one ('1466 Bannock St, ...'); actual ResultItems[0].PlaceType 'Country' and ResultItems[1] None.
Cause 6 — expected ResultItems = [{PlaceType 'PointOfInterest', Address.Label 'Chevron, 400 W Burnside St, Portland, OR 97209-3818, United States', Categories[petrol-gasoline_station, car_repair-service], BusinessChains[...]}]; actual [].
Cause 7 — expected ResultItems[0] = {PlaceType 'PointOfInterest', Address.Label '24 Hour Fitness, 3699 Wilshire Blvd, Los Angeles, CA 90010-2704, United States', Categories[fitness-health_club], BusinessChains[{Name '24 Hour Fitness', Id '24_Hour_Fitness'}]}; actual None.
Cause 8 — expected ResultItems[0] = {PlaceType 'Locality', Title 'Portland, OR, United States', Address{...}, Position, Distance, MapView}; actual None (4 affected steps).
Cause 9 — expected ResultItems with two 'Place' suggestions (Portland Int'l Airport, Portland Art Museum) and QueryRefinements[0] = {RefinedTerm 'Portland', OriginalTerm 'Portl', StartIndex 0, EndIndex 5}; actual ResultItems [] and QueryRefinements[0] None.
Cause 10 — expected ResultItems[0].Title 'Coffee', SuggestResultItemType 'Query', Query = {QueryId <opaque>, QueryType 'Category'}; actual Title 'STARBUCKS', SuggestResultItemType 'Place', Query None (3 affected steps).
Supporting source: services/service-com-amazonaws-geoplaces-placesservice/src/state/seed.rs seeds a small catalog (see the state.rs module docs at lines 1-27 and seed_catalog) that holds no records at many of the anchors these fixtures query; the handlers project from it (e.g. ops/autocomplete.rs:271-330).

## Steps to Reproduce
1. Boot the emulator and point a geo-places client at it.
2. Cause 1: client.geocode(QueryText="Capitol Way S, Olympia, WA 98501") -> observe ResultItems == [].
3. Cause 2: client.autocomplete(QueryText="Spok", BiasPosition=[-117.42,47.66]) -> observe ResultItems == [].
4. Causes 3-5: client.reverse_geocode(QueryPosition=[-104.99007,39.73924], MaxResults=5) and the Tacoma anchor -> observe [] or a single 'Country' item.
5. Causes 6-7: client.search_nearby(QueryPosition=[-122.67487,45.52284], QueryRadius=4000, Filter={"IncludeBusinessChains":["Chevron"]}) and the Los Angeles anchor -> observe [].
6. Cause 8: client.search_text(QueryText="Portland", BiasPosition=[-122.676,45.512]) -> observe [].
7. Causes 9-10: client.suggest(QueryText="Portl") and client.suggest(QueryText="Coffe") -> observe no suggestions / a Place item with no Query member.
8. Or replay the fixture steps in Issue-Trace/Issue-Step and trace_ids.
