Issue-Source: trace-sweep-divergence
Issue-Trace: geocode-address-number-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geocode-address-number-length-bound reverse-geocode-include-place-types-count-bounds getplace-address-names-mode-enum getplace-place-id-length-bound
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|Geocode|2xx->2xx|$.ResultItems[*]
Issue-Key: geo-places|ReverseGeocode|2xx->2xx|$.ResultItems[*]
Issue-Key: geo-places|GetPlace|2xx->2xx|$.Address.SubRegion.Name
Issue-Key: geo-places|GetPlace|2xx->2xx|$.MapView[*]
Issue-Key: geo-places|GetPlace|2xx->2xx|$.Position[*]
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 531802651ab7ee32ee8cdfbdfff5200bc48ecb4b

# geo-places catalog answers diverge from AWS place data: dropped results, coordinates and administrative names

> _Note: this issue was identified against the code base at commit `531802651ab7ee32ee8cdfbdfff5200bc48ecb4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Geocode

## Description
Four causes in how the seeded place catalog in services/service-com-amazonaws-geoplaces-placesservice/src/state/ is matched and projected. Every read operation of this service answers out of that one catalog, so a record that is unreachable for a query, or held at the wrong coordinates, or renamed on the way out, diverges on every operation that reports it. All four must be closed.

NOTE on existing issues: the only geo-places issue that covered catalog coverage (20261229T151115Z-geo-places-catalog-answers-empty-or-truncated-resultitems.md) is RESOLVED, so it covers none of these; the open geo-places issues are about PricingBucket/AdditionalFeatures (20261229T151115Z-geo-places-pricingbucket-tier-and-additionalfeatures-projection-are.md, 20261230T005439Z-geo-places-mishandles-the-additionalfeatures-member-on-getplace.md), request validation (20261229T151115Z-geo-places-request-validation-wrong-reason-mis-ordered.md, 20261229T151115Z-geo-places-appends-a-uniqueitems-duplicate-values-violation.md, 20261228T192212Z-geo-places-searchtext-omits-maxresults-from-the-queryid-mutual-exclusion.md) and Autocomplete result selection/Language (20261230T005439Z-geo-places-autocomplete-completes-a-locality-prefix-with.md, 20261223T213330Z-geo-places-autocomplete-wrong-behavior--r3.md). None of them covers a cause below.

=== Cause 1 of 4: Geocode answers a street-granularity structured query with an empty ResultItems ===
AWS: Smithy - Geocode (POST /v2/geocode, 200) takes GeocodeRequest$QueryComponents and answers GeocodeResponse$ResultItems (GeocodeResultItemList, len 0..100). Recorded behavior: a structured query that names the country, region, locality and street of a street the place data holds WITHOUT a house number is resolved to that street - one result item with PlaceType 'Street', the assembled Title/Address.Label of the street, its Country/Region/SubRegion/Locality/District/PostalCode/Street and StreetComponents, its Position and MapView, MatchScores.Overall 1, and a ParsedQuery naming only the components the query actually resolved (Country, Region, Locality, Street - no AddressNumber span). An address number the data holds no numbered address for narrows the match, it does not void it.
Emulator: ResultItems comes back absent/empty with HTTP 200 - no result item at all for a street the seeded catalog does hold (the 'Capitol Way S' street record exists in src/state/seed.rs around lines 1060-1067).
Why: a client geocoding an address whose house number is not in the data gets zero candidates instead of the street-level match AWS returns, so address resolution silently fails rather than degrading granularity, and any caller that then calls GetPlace with the returned handle has no handle to call with.
Hypothesis: the structured-component match requires every supplied component to be present on the record, so an AddressNumber component against a record whose address_number is None scores no match and the record is filtered out.
Fix: Geocode's handler and the structured-component matching it calls (component_candidates / PlaceRecord::component_score in the service's state) - a component the record holds at coarser granularity must still resolve to that coarser place, with ParsedQuery and MatchScores reporting only the components that did resolve.
Traces: geocode-address-number-length-bound#task#1.

=== Cause 2 of 4: ReverseGeocode never reports Intersection result items ===
AWS: Smithy - ReverseGeocode takes ReverseGeocodeRequest$Filter.IncludePlaceTypes (ReverseGeocodeFilterPlaceTypeList, 1..7, uniqueItems, documented as "the included place types") and MaxResults (1..100), and answers ResultItems (0..100) where each item's PlaceType is a PlaceType enum value, 'Intersection' among them. Recorded behavior: a reverse geocode of a point on a block, with the place types that include Intersection requested, is answered with the covering address FOLLOWED BY the nearby street crossings as their own result items - PlaceType 'Intersection', Title written as the crossing of the two streets, Address.Intersection listing both street names, Address.District the district the crossing sits in, Position, Distance and MapView.
Emulator: only the first result item is served; ResultItems[1] and ResultItems[2] are absent (HTTP 200 both). The crossings are in the catalog (src/state/seed.rs around lines 1159-1181) but no Intersection-typed item reaches the response.
Why: a client asking which intersections are near a coordinate receives only the street address, with no error and no indication that the requested place type was dropped, so turn-by-turn and "nearest cross street" features see nothing. This is distinct from the already-filed ReverseGeocodeResultItem$Intersections member (a member ON an item, open issue 20261229T151115Z-geo-places-pricingbucket-tier-and-additionalfeatures-projection-are.md cause 3): here whole result ITEMS of PlaceType 'Intersection' are missing.
Hypothesis: ReverseGeocode selects only records whose MapView COVERS the queried point (box_contains), and crossing records are seeded without an extent, so they can never cover a point and are never candidates.
Fix: ReverseGeocode's handler (ops/reverse_geocode.rs) - candidate selection must admit the place types the request's Filter.IncludePlaceTypes names within the query radius, not only records whose stored extent contains the point, and rank/trim them by Distance under MaxResults.
Traces: reverse-geocode-include-place-types-count-bounds#task#1.

=== Cause 3 of 4: a locality record's Position and MapView are approximations, not the place data's coordinates ===
AWS: Smithy - GetPlaceResponse$Position (Position, len 2..2, [longitude, latitude] in WGS 84) and $MapView (BoundingBox, len 4..4, "[{westward lng}, {southern lat}, {eastward lng}, {northern lat}]"). Recorded behavior: a locality is reported at the place data's own coordinate, carried to five decimal places, and its MapView is the box that really encloses the settlement, also to five decimals - neither value is rounded to a coarser grid, and the box is not a fixed delta around the position.
Emulator: the same place is served at a coordinate rounded to four decimals and a MapView rounded to three, differing from the recorded values in the fourth/fifth decimal on every one of the six numbers - e.g. the locality that AWS reports at Position [-122.44164, 47.25517] with MapView [-122.56187, 47.16561, -122.34848, 47.31888] is served at [-122.4443, 47.2529] with MapView [-122.557, 47.152, -122.348, 47.317] (HTTP 200 both).
Why: a client that round-trips the handle (GetPlace -> ReverseGeocode of the returned Position, or a map fit to the returned MapView) lands tens to hundreds of metres off and frames a different extent; distance and ranking computed from these coordinates differ from AWS's for every operation that reports this record.
Fix: the seeded catalog record's coordinates in the service's state (the locality's PlaceRecord::new position and .with_map_view in src/state/seed.rs) - the record must carry the place data's own coordinate and the real enclosing box at the precision the service reports (COORDINATE_DECIMALS), rather than a value rounded to a coarser grid.
Traces: getplace-place-id-length-bound#task#2 and getplace-address-names-mode-enum#task#2 (the same six coordinate members diverge in both).

=== Cause 4 of 4: AddressNamesMode=Administrative folds the division word into Address.SubRegion.Name ===
AWS: Smithy - GetPlaceRequest$AddressNamesMode (GetPlaceAddressNamesMode, sole value 'Administrative', bound as httpQuery address-names-mode) and Address$SubRegion$Name, documented as the "name for the county or sub-region". Recorded behavior: with Administrative requested for a US address, Address.SubRegion.Name is the BARE administrative name of the county - the name alone, without the division word that the display Title/Label of the place that IS that county writes beside it.
Emulator: Address.SubRegion.Name comes back with the division word appended ('<County> County' where AWS reports '<County>'), HTTP 200 both. The service deliberately rewrites it: AddressRecord::named_administratively in src/state/naming.rs replaces sub_region_name with sub_region_display() and clears sub_region_division.
Why: a client that keys on Address.SubRegion.Name (a county lookup table, a dedupe against a normalized-mode response of the same place, a join with the SubRegion-typed place record) sees a different string for the same county depending on whether AddressNamesMode was sent, and never matches AWS's value.
Fix: the service's address-naming projection (AddressRecord::named / named_administratively in state/naming.rs) - administrative naming must not append the division word to the SubRegion component's Name; the division word belongs only to the display name of the place that IS the sub-region.
Traces: getplace-address-names-mode-enum#task#2.

## Evidence
Cause 1 - geocode-address-number-length-bound#task#1, HTTP 200 expected and 200 actual: $.ResultItems[0] expected a full Street-typed item (PlaceType 'Street', Title and Address.Label 'Capitol Way S, Olympia, WA 98501, United States', Address.Country {Code2 'US', Code3 'USA', Name 'United States'}, Region {Code 'WA', Name 'Washington'}, SubRegion.Name 'Thurston', Locality 'Olympia', District 'Downtown Olympia', PostalCode '98501', Street 'Capitol Way S', StreetComponents [{BaseName 'Capitol', Type 'Way', TypePlacement 'AfterBaseName', TypeSeparator ' ', Suffix 'S', Language 'en'}], Position [-122.90079, 47.03897], MapView [-122.90169, 47.02531, -122.90065, 47.04491], MatchScores.Overall 1, ParsedQuery with Country/Region/Locality/Street spans); actual None.
Cause 2 - reverse-geocode-include-place-types-count-bounds#task#1, HTTP 200 both: $.ResultItems[1] expected {PlaceType 'Intersection', Title 'W 14th Ave & Bannock St, Denver, CO, United States', Address.Intersection ['W 14th Ave', 'Bannock St'], Address.District 'Civic Center', Position [-104.99024, 39.73846], MapView [-104.99034, 39.73846, -104.99024, 39.74]} and $.ResultItems[2] the Bannock St & W Colfax Ave crossing; both actual None. (The seeded crossings exist at src/state/seed.rs:1159-1181 but are titled/districted differently and carry no extent.)
Cause 3 - getplace-place-id-length-bound#task#2 and getplace-address-names-mode-enum#task#2, HTTP 200 both: $.Position[0] expected -122.44164, got -122.4443; $.Position[1] expected 47.25517, got 47.2529; $.MapView[0] expected -122.56187, got -122.557; $.MapView[1] expected 47.16561, got 47.152; $.MapView[2] expected -122.34848, got -122.348; $.MapView[3] expected 47.31888, got 47.317. Supporting source: services/service-com-amazonaws-geoplaces-placesservice/src/state/seed.rs:1108-1115 (the locality record's seeded position and with_map_view), projected by PlaceRecord::position_modeled / map_view_modeled (src/state.rs:2497-2507).
Cause 4 - getplace-address-names-mode-enum#task#2, HTTP 200 both: $.Address.SubRegion.Name expected 'Pierce', got 'Pierce County'. Supporting source: services/service-com-amazonaws-geoplaces-placesservice/src/state/naming.rs:143-154 (named_administratively sets sub_region_name = sub_region_display()).

## Steps to Reproduce
1. Boot the emulator and point a geo-places client at it.
2. Cause 1: client.geocode(QueryComponents={Country:'USA', Region:'Washington', Locality:'Olympia', Street:'Capitol Way S', AddressNumber:<a value at the member's length bound>}) -> observe HTTP 200 with no ResultItems instead of the Street-granularity result item.
3. Cause 2: client.reverse_geocode(QueryPosition=[-104.99007, 39.73924], Filter={IncludePlaceTypes:[...,'Intersection']}, MaxResults=3) -> observe only one result item, none of PlaceType 'Intersection'.
4. Cause 3: resolve the Tacoma locality handle (any search) and client.get_place(PlaceId=<handle>) -> compare Position/MapView against the recorded five-decimal coordinates.
5. Cause 4: client.get_place(PlaceId=<that handle>, AddressNamesMode='Administrative') -> observe Address.SubRegion.Name 'Pierce County' instead of 'Pierce'.
6. Or replay the fixture steps named in Issue-Trace/Issue-Step and Issue-Trace-Ids.
