Issue-Severity: LOW
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 51a26568b789c07e28d5b5394cdf61b9ec0e968e

# ReverseGeocode silently drops Heading, with no handler note saying why

_Filed: 2026-12-13T22:04:57Z_
_Operation: ReverseGeocode | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `51a26568b789c07e28d5b5394cdf61b9ec0e968e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ReverseGeocodeRequest$Heading` is deserialized onto the input struct and then never read by the handler: `handle` references `input.max_results`, `input.query_radius`, `input.language`, `input.political_view`, `input.query_position`, `input.filter`, `input.additional_features`, `input.address_names_mode` and `input.intended_use`, but nothing in the file touches `input.heading`. Every OTHER request member this crate cannot act on is accounted for in its handler's own module doc — Autocomplete enumerates `PostalCodeMode` and `AdditionalFeatures`, Suggest enumerates `TravelMode`, `AdditionalFeatures` and `IntendedUse`, each with the reason the catalog cannot distinguish on it. ReverseGeocode's module doc enumerates only `AddressNamesMode`, so `Heading` is the one input member of this crate that is dropped with neither an effect nor a stated reason, leaving a reader unable to tell a deliberate no-op from an oversight.

## Evidence

The member is modelled and documented: smithy_query(query="doc",shape="ReverseGeocodeRequest",member="Heading") -> "The heading in degrees from true north in a navigation context. The heading is measured as the angle clockwise from the North direction."; smithy_query(query="operation",operation="ReverseGeocode") -> "Heading": {"target": "Heading", "default": 0, "range": {"min": 0.0, "max": 360.0}, "sensitive": true, "type": "double"}, and the handler file reproduces it at services/service-com-amazonaws-geoplaces-placesservice/src/ops/reverse_geocode.rs:73-74 ("//! * `Heading` (Heading, range 0..360, default 0) **required** — The heading in degrees from //!   true north in a navigation context..."). It is stored on the input and read nowhere: grep for `heading|Heading` over src/ returns only services/service-com-amazonaws-geoplaces-placesservice/src/ops/types/reverse_geocode_types.rs:26 ("pub heading: f64,") and the two doc lines above — the whole `handle` body (reverse_geocode.rs:193-306) never names it. The sibling convention it breaks: services/service-com-amazonaws-geoplaces-placesservice/src/ops/autocomplete.rs:9-17 "//! Two request members this catalog cannot distinguish on: ... * `PostalCodeMode` chooses how a postal code that SPANS several localities is //!   enumerated..." and services/service-com-amazonaws-geoplaces-placesservice/src/ops/suggest.rs:21-31 "//! Three request members this catalog cannot distinguish on: //! * `TravelMode` \"is used to improve the relevance of search results\". The catalog //!   holds no road network...", against reverse_geocode.rs:9-12, whose only such note covers `AddressNamesMode`. No test exercises `Heading` (no match for it under tests/).

## Steps to Reproduce

1. POST /v2/reverse-geocode with {"QueryPosition":[-122.330062,47.603832],"QueryRadius":1000,"Heading":0}.
2. POST /v2/reverse-geocode with the same body but "Heading": 180.
3. Both responses are byte-identical: the handler never reads `input.heading` (reverse_geocode.rs:193-306).
4. Compare with autocomplete.rs:9-17 and suggest.rs:21-31, where each member the catalog cannot act on is named and justified in the handler's module doc; reverse_geocode.rs:9-12 names only `AddressNamesMode`.
