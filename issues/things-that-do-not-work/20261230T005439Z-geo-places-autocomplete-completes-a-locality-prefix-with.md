Issue-Source: trace-sweep-divergence
Issue-Trace: autocomplete-include-countries-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: autocomplete-include-countries-bounds
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|Autocomplete|2xx->2xx|$.ResultItems[*].PlaceType
Issue-Key: geo-places|Autocomplete|2xx->2xx|$.ResultItems[*].Title
Issue-Related: 20261229T151115Z-geo-places-catalog-answers-empty-or-truncated-resultitems.md
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365

# geo-places Autocomplete completes a locality prefix with a PointOfInterest result

> _Note: this issue was identified against the code base at commit `fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Autocomplete

## Description
One cause: a country-filtered Autocomplete for a partial city name is answered HTTP 200 with a result of the wrong KIND — a nearby business instead of the locality being typed.
AWS: Smithy — AutocompleteRequest$QueryText (SensitiveString, @length 1..200, @required) with Filter.IncludeCountries and a BiasPosition (Position, @length 2..2); the output is AutocompleteResultItemList (0..20) whose AutocompleteResultItem has @required PlaceId, PlaceType (PlaceType enum) and Title. The model guarantees no particular candidate, so the ranking is recorded behavior only: a partially typed city name inside the filtered country, biased to a position in that city, is completed to the CITY — the leading item has PlaceType 'Locality' and a Title that renders the locality, region and country, not a street-addressed business.
Emulator: the leading item has PlaceType 'PointOfInterest' and a Title rendering a business at a street address near the bias position (HTTP 200, envelope and required members otherwise present). Hypothesis: the handler ranks the seeded catalog by distance from BiasPosition without preferring the place type the query text is a prefix of, so the nearest POI outranks the locality.
Why: a type-ahead box offers a single restaurant instead of the city the user is typing, and the PlaceId handed back resolves to that POI — so the follow-up GetPlace/SearchText the client makes is about the wrong place entirely. Type-filtered UIs that key on PlaceType drop the result.
Fix: Autocomplete's handler — the candidate selection/ranking that chooses which catalog records a query-text prefix completes to, and the place-type preference applied before the distance tiebreak — together with locality coverage in the seeded catalog near the biased anchors.
Traces: autocomplete-include-countries-bounds#task#1.
The same step also carries the x-amz-geo-pricing-bucket 'Core'-instead-of-'Label' mismatch; that half is already filed as Cause 1 of the open issue 20261229T151115Z-geo-places-pricingbucket-tier-and-additionalfeatures-projection-are.md and is NOT part of this issue. The open issue 20261229T151115Z-geo-places-catalog-answers-empty-or-truncated-resultitems.md covers Autocomplete steps that return an EMPTY list, and carries neither this step nor the wrong-result-kind key; it does not cover this divergence.

## Evidence
autocomplete-include-countries-bounds#task#1 — HTTP 200 expected and returned. Expected $.ResultItems[0].PlaceType 'Locality' with a locality Title (the fixture pins the Title as shaped-not-asserted); actual PlaceType 'PointOfInterest' with a Title of the form '<business name>, <address number> <street>, <locality>, <region> <postcode>, <country>' (recorded run: 'Sizzle Pie, 926 W Burnside St, Portland, OR 97209, United States' — a per-catalog value, not a requirement). Also present on the step and filed elsewhere: header x-amz-geo-pricing-bucket expected 'Label', actual 'Core'.
Source under services/service-com-amazonaws-geoplaces-placesservice/src: ops/autocomplete.rs projects and ranks candidates from the catalog seeded in state/seed.rs.

## Steps to Reproduce
1. Boot the emulator and point a geo-places client at it.
2. client.autocomplete(QueryText=<a prefix of a city name, e.g. "Portl">, Filter={"IncludeCountries": ["USA"]}, BiasPosition=<a position in that city>).
3. Inspect ResultItems[0]: observe PlaceType 'PointOfInterest' and a business Title where AWS returns PlaceType 'Locality' and the city's title.
4. Or replay fixture autocomplete-include-countries-bounds step task#1.
