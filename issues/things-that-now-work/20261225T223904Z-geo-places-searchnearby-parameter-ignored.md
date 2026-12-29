Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: c98afc5488b9275a7d1390a0c3bd418d702da979

# SearchNearby silently drops the Phonemes and CrossReferences AdditionalFeatures values, with no handler note saying why

_Filed: 2026-12-25T22:39:04Z_
_Operation: SearchNearby | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `c98afc5488b9275a7d1390a0c3bd418d702da979`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SearchNearbyAdditionalFeature` declares five values — Access, Contact, CrossReferences, Phonemes, TimeZone — and `SearchNearbyResultItem` models a `Phonemes` and a `CrossReferences` member to carry two of them. The handler honours only three of the five: it projects `contacts`, `access_points` and `time_zone` through `RequestedFeatures` and never populates `phonemes` or `cross_references`, which fall to `..SearchNearbyResultItem::default()` (i.e. absent) whether or not the request asked for them.

That by itself could be a data limitation of the seeded catalog — but SearchNearby is the ONLY operation of this crate that states nothing about it. Its three siblings whose enums declare the same two values each carry an explicit handler note saying the catalog holds no data for them and that the members therefore stay absent; `SearchNearbyAdditionalFeature` is character-for-character the same value list as `SearchTextAdditionalFeature`, yet `search_nearby.rs`'s hand-written header says nothing at all about `AdditionalFeatures`. A reader (or the next maintainer) cannot tell from this handler whether the two values are unanswerable by design or simply unwired, which is the same gap the crate has already closed for GetPlace, SearchText and Suggest.

## Evidence

Model (both values are declared for this operation, and the result item carries them):
- `smithy_query(query="shape",shape="SearchNearbyAdditionalFeature")` -> `"values": ["TimeZone", "Phonemes", "Access", "Contact", "CrossReferences"]`
- operation doc, quoted in the handler itself, services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_nearby.rs:49-50: "Also, the API can return phonemes, time zones and more based on requested parameters."
- services/service-com-amazonaws-geoplaces-placesservice/src/ops/types/search_nearby_types.rs:70 `pub phonemes: Option<PhonemeDetails>,` and :72 `pub cross_references: Option<Vec<CrossReference>>,`

This crate's own siblings state the rule; SearchNearby does not:
- services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_text.rs:24-28: "//! * `AdditionalFeatures` values `Phonemes` and `CrossReferences` ask for data no / //!   record holds (no transcription, no other data source's id), so those members / //!   stay absent whether or not they are asked for; `Contact`, `Access` and / //!   `TimeZone` report what the records hold"
- services/service-com-amazonaws-geoplaces-placesservice/src/ops/suggest.rs:26: "//! * `AdditionalFeatures` values `Phonemes` and `CrossReferences` ask for data no"
- services/service-com-amazonaws-geoplaces-placesservice/src/ops/get_place.rs:28-30: "//! * `Phonemes` and `CrossReferences` ask for data no record holds (no / //!   transcription of the address components, no other data source's id for the / //!   place), so those members stay absent whether or not they are asked for."
- the two enums are identical: services/service-com-amazonaws-geoplaces-placesservice/src/ops/types/shared_types.rs:387 `pub const SEARCH_NEARBY_ADDITIONAL_FEATURE_VALUES: &[&str] = &["Access", "Contact", "CrossReferences", "Phonemes", "TimeZone"];` vs :395 `pub const SEARCH_TEXT_ADDITIONAL_FEATURE_VALUES: &[&str] = &["Access", "Contact", "CrossReferences", "Phonemes", "TimeZone"];`
- SearchNearby's whole hand-written header, services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_nearby.rs:3-7, mentions no request member at all: "//! @op SearchNearby / //! Searches the seeded place catalog in [`crate::state`] around a position and / //! pages the matches nearest first — the same records GetPlace, Geocode, / //! ReverseGeocode and SearchText answer from."
- the handler projects three of the five values only, services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_nearby.rs:384-388: "contacts: features.contacts(place), / access_points: features.access_points(place), / time_zone: features.time_zone(place), / political_view: political_view.clone(), / ..SearchNearbyResultItem::default()" — and `RequestedFeatures` exposes only `contacts`, `access_points` and `time_zone` (src/state.rs:276-290), so nothing in the crate can answer Phonemes or CrossReferences for this operation.

Test coverage: tests/all/additional_feature_gating.rs exercises the gating of the answered features; no test and no comment covers the two values SearchNearby drops, which is exactly what the sibling notes supply for the other operations.

## Steps to Reproduce

1. POST /v2/search-nearby with {"QueryPosition": [-122.3493, 47.6205], "QueryRadius": 1000, "AdditionalFeatures": ["Phonemes", "CrossReferences", "TimeZone"]}
2. Observe the response: every result item carries TimeZone, but no item carries Phonemes or CrossReferences, although the request named both values and SearchNearbyResultItem models both members
3. Open services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_nearby.rs and read the header (lines 3-7): unlike get_place.rs:28-30, search_text.rs:24-28 and suggest.rs:26, it states nothing about the AdditionalFeatures values this operation cannot answer
4. Compare shared_types.rs:387 with shared_types.rs:395: SearchNearby's and SearchText's AdditionalFeature value lists are identical, so the two handlers face the same two unanswerable values and only one of them says so
