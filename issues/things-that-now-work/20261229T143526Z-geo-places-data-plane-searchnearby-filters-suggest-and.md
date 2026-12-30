Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: geo-places.search-nearby-business-chain-include-exclude geo-places.search-nearby-food-type-include-exclude geo-places.search-nearby-unlisted-category-rejected geo-places.suggest-max-results-above-bound-rejected geo-places.reverse-geocode-results-nearest-first-within-radius
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places.search-nearby-business-chain-include-exclude|run#3|AssertionError|assert included, f"no {_CHAIN} place was found within {_RADIUS_M} m of the query position"
Issue-Key: geo-places.search-nearby-food-type-include-exclude|run#3|AssertionError|assert included, f"no place serving {_FOOD!r} was found within {_RADIUS_M} m"
Issue-Key: geo-places.search-nearby-unlisted-category-rejected|run#3|AssertionError|assert control, f"no {_CATEGORY!r} place was found within {_RADIUS_M} m"
Issue-Key: geo-places.suggest-max-results-above-bound-rejected|run#3|AssertionError|assert isinstance(small, list) and 1 <= len(small) <= _SMALL, (
Issue-Key: geo-places.reverse-geocode-results-nearest-first-within-radius|run#5|AssertionError|assert 2 <= len(items) <= _LIMIT, (
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe

# geo-places data plane: SearchNearby filters, Suggest and ReverseGeocode answer empty or single-result for real-world queries (5 causes)

> _Note: this issue was identified against the code base at commit `0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchNearby

## Description
Five distinct root causes in the geo-places catalog/data-plane projection, all grounded in failing behavioral checks. Each must be closed before submitting.

=== Cause 1 of 5: SearchNearby business-chain inclusion filter matches nothing ===
AWS: Smithy — SearchNearby.Filter -> SearchNearbyFilter$IncludeBusinessChains / $ExcludeBusinessChains (FilterBusinessChainList, 1..10 entries of 1..100 chars, free-form text matched against the BusinessChain$Id/$Name a result reports); SearchNearbyResultItem$BusinessChains, $Distance, $PlaceId. The model guarantees no result count (ResultItems len 0..100), so the data expectation is recorded behavior only: AWS's global place data holds the branches of common retail/fuel chains, so a SearchNearby with IncludeBusinessChains=[<chain>] inside a several-kilometre radius of a major city centre returns the branches of that chain, each with that chain id in BusinessChains and Distance <= QueryRadius, and the matching ExcludeBusinessChains drops exactly those places from an unfiltered search of the same neighbourhood.
Emulator: ResultItems comes back empty for IncludeBusinessChains=["Chevron"] within a 4000 m radius of a downtown-Portland position; the check fails with "no Chevron place was found within 4000 m of the query position". The filter predicate itself is correct (state::PlaceRecord::has_business_chain matches id or name case-insensitively); the catalog seeded in state/seed.rs holds branded chains only for coffee (Starbucks, Compass Coffee, Blue Bottle Coffee) and holds no places at all around many real metro anchors, so the inclusion filter has nothing to select and the exclusion half of the behavior is never reachable.
Why: a client that filters a nearby search by a business chain gets an empty answer where AWS returns branches, so chain-based discovery (store locators, fuel/brand finders) silently shows "no results" instead of places, and nothing ever exercises the exclusion path either.
Fix: the seeded place catalog in the service's state (state/seed.rs), which SearchNearby projects its results from — not the SearchNearby filter predicates.
Traces: geo-places.search-nearby-business-chain-include-exclude

=== Cause 2 of 5: SearchNearby food-type inclusion filter matches nothing ===
AWS: Smithy — SearchNearbyFilter$IncludeFoodTypes / $ExcludeFoodTypes (FilterFoodTypeList, free-form entries matched against the FoodType$Id/$LocalizedName of a result), SearchNearbyResultItem$FoodTypes. Result content is recorded behavior only: a nearby search filtered to a common cuisine inside a multi-kilometre radius of a city centre returns places whose FoodTypes carry that food-type id, and ExcludeFoodTypes drops such a place from an unfiltered search of the same neighbourhood.
Emulator: ResultItems is empty for IncludeFoodTypes=["pizza"] within 2500 m of a downtown-Portland position — "no place serving 'pizza' was found within 2500 m". PlaceRecord::has_food_type matches correctly; the catalog carries only the food types "American", "Farm to Table", "Coffee" and "French", so no common cuisine beyond those can ever be selected, and again no place exists near the queried anchor.
Why: cuisine-filtered nearby search returns nothing where AWS returns restaurants, and the exclusion branch of the same filter is never exercised.
Fix: the seeded place catalog in the service's state (state/seed.rs): food-type coverage for common cuisines, on places near the anchors queries use.
Traces: geo-places.search-nearby-food-type-include-exclude

=== Cause 3 of 5: SearchNearby category filter matches nothing, and an unlisted Category ID is not refused ===
AWS: Smithy — SearchNearbyFilter$IncludeCategories (FilterCategoryList), SearchNearbyResultItem$Categories (Category$Id/$Name), and ValidationException (HTTP 400). Recorded behavior: a nearby search filtered to a supported category id returns only places carrying that id in Categories, and the SAME request with one unlisted category id beside a valid one is refused 400 ValidationException with the message template (fixed text, with the offending ids taken from the request): "'Filter.IncludeCategories' contains the following entries that are invalid Category IDs: <comma-separated unlisted ids>. For more information about the list of supported Category IDs, see https://docs.aws.amazon.com/location/latest/developerguide/places-filtering.html#place-categories" — only the id list is variable; the rest is fixed text.
Emulator: the control request (IncludeCategories=["petrol-gasoline_station"], 3000 m around downtown Portland) answers 200 with an empty ResultItems — "no 'petrol-gasoline_station' place was found within 3000 m" — because the catalog's categories are its own small set (coffee_shop, restaurant, ...) with no fuel-station category and no places near that anchor. Consequently the refusal half was never reached; the handler (ops/search_nearby.rs) applies IncludeCategories as a plain retain over the catalog and validates no entry against a supported Category ID list, so an unlisted id is accepted and answered 200 instead of refused with ValidationException.
Why: category-filtered discovery returns empty where AWS returns places, and a client that mistypes or passes an unsupported category id gets a silent empty 200 instead of the 400 ValidationException naming the bad id, so the bug surfaces as "no places here" rather than as a client error.
Fix: the seeded place catalog in the service's state (category coverage, including fuel stations, on places near the queried anchors) plus SearchNearby's input validation in its handler, which must refuse unlisted Category IDs with the ValidationException message above.
Traces: geo-places.search-nearby-unlisted-category-rejected

=== Cause 4 of 5: Suggest returns no suggestions for a partial place name ===
AWS: Smithy — Suggest.QueryText (required, 1..200), MaxResults (range 1..100, default 20), BiasPosition, output ResultItems (SuggestResultItemList, len 0..100). Recorded behavior: Suggest is type-ahead — a truncated well-known place name with a BiasPosition near that place returns at least one suggestion and no more than MaxResults of them.
Emulator: Suggest(QueryText="Coors Fiel", BiasPosition near downtown Denver, MaxResults=3) returns ResultItems=[] — "MaxResults=3 gave [], expected 1..3 suggestions". The catalog holds no places in that metro at all, so no prefix of any landmark there can be completed.
Why: an autocomplete/type-ahead client gets no suggestions at all for a valid partial query, so the suggestion box stays empty; the downstream MaxResults bound assertions (accepting 100, refusing 101 with ValidationException "'MaxResults' must not be greater than 100") never get exercised either.
Fix: the seeded place catalog in the service's state (landmark coverage near the anchors queries bias to), which Suggest projects its suggestions from.
Traces: geo-places.suggest-max-results-above-bound-rejected

=== Cause 5 of 5: ReverseGeocode returns one result where the radius encloses several addresses ===
AWS: Smithy — ReverseGeocode.QueryPosition (required), QueryRadius (DistanceMeters, range 1..21000000), MaxResults (range 1..100, default 1), output ResultItems (ReverseGeocodeResultItemList, len 0..100) with ReverseGeocodeResultItem$Distance and $PlaceId. Recorded behavior: in a dense urban block, ReverseGeocode with an explicit MaxResults above 1 and a few-hundred-metre QueryRadius returns several distinct places, none farther than QueryRadius, ranked nearest first by the Distance each reports.
Emulator: for QueryPosition in a dense downtown block with QueryRadius=400 and MaxResults=8 only ONE result comes back — "got 1 results for MaxResults=8 in a dense block, expected 2..8". The catalog holds no point addresses in that neighbourhood, so the only record covering the point is a coarse one and MaxResults above the default has nothing to fill.
Why: a client reverse-geocoding a coordinate and asking for several candidates (to pick the right building or to show nearby addresses) receives a single coarse answer, so MaxResults and the nearest-first ranking it depends on are effectively inert.
Fix: the seeded place catalog in the service's state — several point addresses covering each dense anchor at varied distances, as seed_catalog's own doc comment says the catalog must hold; the ReverseGeocode handler's ranking and radius bound themselves replay correctly on the records that exist.
Traces: geo-places.reverse-geocode-results-nearest-first-within-radius

Neither open geo-places issue covers these: 20261223T213330Z-geo-places-autocomplete-wrong-behavior--r3.md is about AutocompleteResultItem$Language, and 20261228T192212Z-geo-places-searchtext-omits-maxresults-from-the-queryid-mutual-exclusion.md is about a SearchText refusal message.

## Evidence
Cause 1 — expected: SearchNearby(QueryPosition=[-122.6765,45.5231], QueryRadius=4000, MaxResults=20, Filter={IncludeBusinessChains:["Chevron"]}) returns >=1 item, each with "Chevron" among its BusinessChains ids and Distance<=4000; actual: ResultItems=[] (HTTP 200). AssertionError: "no Chevron place was found within 4000 m of the query position".

Cause 2 — expected: SearchNearby(QueryPosition=[-122.6765,45.5231], QueryRadius=2500, MaxResults=20, Filter={IncludeFoodTypes:["pizza"]}) returns >=1 item whose FoodTypes contain "pizza"; actual: ResultItems=[] (HTTP 200). AssertionError: "no place serving 'pizza' was found within 2500 m".

Cause 3 — expected: SearchNearby(..., QueryRadius=3000, Filter={IncludeCategories:["petrol-gasoline_station"]}) returns >=1 item carrying that category id, and the same call with Filter={IncludeCategories:["petrol-gasoline_station","orbital_launch_pad_q"]} is refused 400 ValidationException with Message "'Filter.IncludeCategories' contains the following entries that are invalid Category IDs: orbital_launch_pad_q. For more information about the list of supported Category IDs, see https://docs.aws.amazon.com/location/latest/developerguide/places-filtering.html#place-categories" (only the id list varies). Actual: control answered 200 with ResultItems=[] — AssertionError: "no 'petrol-gasoline_station' place was found within 3000 m" — so the refusal was never reached; ops/search_nearby.rs contains no supported-Category-ID validation, it only retains candidates whose records carry a named category.

Cause 4 — expected: Suggest(QueryText="Coors Fiel", BiasPosition=[-104.99428,39.75594], MaxResults=3) returns 1..3 ResultItems; actual: ResultItems=[] (HTTP 200). AssertionError: "MaxResults=3 gave [], expected 1..3 suggestions".

Cause 5 — expected: ReverseGeocode(QueryPosition=[-104.98741,39.74398], QueryRadius=400, MaxResults=8) returns 2..8 distinct ResultItems, every Distance a non-negative integer <= 400 and ascending; actual: 1 item. AssertionError: "got 1 results for MaxResults=8 in a dense block, expected 2..8".

Supporting source evidence: services/service-com-amazonaws-geoplaces-placesservice/src/state/seed.rs seeds only Washington DC, Seattle, San Francisco, New York, Paris TX, Paris FR and a disputed-territory area; business chains are limited to Starbucks / Compass Coffee / Blue Bottle Coffee, food types to American / Farm to Table / Coffee / French, and categories to coffee_shop / restaurant and similar. The filter predicates in state.rs (has_business_chain, has_food_type, has_category) and the SearchNearby/ReverseGeocode ranking themselves behave correctly on the records that exist.

## Steps to Reproduce
1. Boot the emulator and point a botocore geo-places client at it.
2. Cause 1: client.search_nearby(QueryPosition=[-122.6765,45.5231], QueryRadius=4000, MaxResults=20, Filter={"IncludeBusinessChains":["Chevron"]}) -> observe ResultItems == [].
3. Cause 2: client.search_nearby(QueryPosition=[-122.6765,45.5231], QueryRadius=2500, MaxResults=20, Filter={"IncludeFoodTypes":["pizza"]}) -> observe ResultItems == [].
4. Cause 3: client.search_nearby(QueryPosition=[-122.6765,45.5231], QueryRadius=3000, MaxResults=10, Filter={"IncludeCategories":["petrol-gasoline_station"]}) -> observe ResultItems == []; then repeat with Filter={"IncludeCategories":["petrol-gasoline_station","orbital_launch_pad_q"]} -> observe HTTP 200 instead of a 400 ValidationException naming the unlisted id.
5. Cause 4: client.suggest(QueryText="Coors Fiel", BiasPosition=[-104.99428,39.75594], MaxResults=3) -> observe ResultItems == [].
6. Cause 5: client.reverse_geocode(QueryPosition=[-104.98741,39.74398], QueryRadius=400, MaxResults=8) -> observe exactly one ResultItem.
7. Or replay the five behavioral checks listed in trace_ids.
