Issue-Severity: LOW
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 4ae537d753d9ebb53d2999a83c50a18d6cdcadd4

# Geocode silently drops the SecondaryAddresses and Intersections AdditionalFeatures values, with no handler note saying why

_Filed: 2026-12-22T23:05:11Z_
_Operation: Geocode | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `4ae537d753d9ebb53d2999a83c50a18d6cdcadd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GeocodeRequest$AdditionalFeatures` targets an enum of FOUR values — TimeZone, Access, SecondaryAddresses, Intersections. The handler routes the member through the service-wide gate `crate::state::RequestedFeatures`, which knows only three feature names (Access, Contact, TimeZone) and exposes only three projections (`contacts`, `access_points`, `time_zone`). So `SecondaryAddresses` and `Intersections` reach the gate, answer `false`, and gate nothing: the three result members they ask for — `GeocodeResultItem$Intersections`, `$SecondaryAddresses` and `$MainAddress`, all three declared on the crate's own output struct — are never assigned by the handler and fall to `..GeocodeResultItem::default()`, i.e. stay absent whether or not the request asks for the features.

That by itself can be the honest answer for data the seeded catalog does not hold (no `AddressRecord` field records an intersection or a secondary address). What is wrong is that Geocode is the one handler in this crate that drops such a value with neither an effect nor a stated reason. The crate's standing convention is that EVERY `AdditionalFeatures` value whose answer the catalog cannot give is named in the handler's own module doc together with the reason: SearchText names `Phonemes` and `CrossReferences` and says which of its values do report; Suggest does the same for its five. Geocode's module doc names exactly one member the catalog cannot distinguish on — `PostalCodeMode` — and says nothing about `AdditionalFeatures` at all, even though the handler's own inline comment enumerates all four values of the enum. Nor does the crate's unrecorded-dimension suite pin the rule for these two: it crosses only `Phonemes` and `CrossReferences`, over GetPlace, SearchText, SearchNearby and Suggest, and never over Geocode. A reader cannot tell a deliberate no-op from an oversight.

## Evidence

The model's enum, quoted: smithy_query(query="shape",shape="GeocodeAdditionalFeature") -> {"GeocodeAdditionalFeature": {"type": "enum", "values": ["TimeZone", "Access", "SecondaryAddresses", "Intersections"]}}, reproduced in the crate at services/service-com-amazonaws-geoplaces-placesservice/src/ops/types/shared_types.rs:315 — `pub const GEOCODE_ADDITIONAL_FEATURE_VALUES: &[&str] = &["Access", "Intersections", "SecondaryAddresses", "TimeZone"];`

The handler itself names all four and honours two. services/service-com-amazonaws-geoplaces-placesservice/src/ops/geocode.rs:426-429: "// `MatchScores` and `ParsedQuery` ... Neither is gated behind // `AdditionalFeatures` (whose enum is TimeZone | Access | // SecondaryAddresses | Intersections), so both are reported for // every result the query matched." The gate it uses knows three features only — src/state.rs:227-231: "pub const FEATURE_ACCESS: &str = \"Access\"; /// See [`FEATURE_ACCESS`]. pub const FEATURE_CONTACT: &str = \"Contact\"; /// See [`FEATURE_ACCESS`]. pub const FEATURE_TIME_ZONE: &str = \"TimeZone\";" — and exposes three projections only (src/state.rs:269-283: `pub fn contacts`, `pub fn access_points`, `pub fn time_zone`), under the doc at src/state.rs:236-239 "which feature gates which member, and the rule that a gated member is reported only when the request asked for its feature, are decided once for the whole service rather than per handler."

The members those two values ask for are declared and never set. src/ops/types/geocode_types.rs:78-80: "pub intersections: Option<Vec<Intersection>>, pub main_address: Option<RelatedPlace>, pub secondary_addresses: Option<Vec<RelatedPlace>>," — and the handler's result literal at src/ops/geocode.rs:434-468 names place_id, place_type, title, address, postal_code_details, position, distance, map_view, categories, food_types, access_points, time_zone, political_view, match_scores, parsed_query, translations and then "..GeocodeResultItem::default()" (geocode.rs:468); none of the three is ever assigned anywhere in the crate (no match for `intersections`/`secondary_addresses`/`main_address` outside the type definitions).

The sibling convention it breaks. src/ops/search_text.rs:24-28: "//! * `AdditionalFeatures` values `Phonemes` and `CrossReferences` ask for data no //!   record holds (no transcription, no other data source's id), so those members //!   stay absent whether or not they are asked for; `Contact`, `Access` and //!   `TimeZone` report what the records hold //!   ([`crate::state::RequestedFeatures`])." src/ops/suggest.rs:26-29: "//! * `AdditionalFeatures` values `Phonemes` and `CrossReferences` ask for data no //!   record holds ... `Core` is the core fields every //!   suggestion carries, and `TimeZone` and `Access` report what the records hold." Against src/ops/geocode.rs:27-36, whose whole such section is "//! One request member this catalog cannot distinguish on: //! * `PostalCodeMode` chooses how a postal code that SPANS several localities is //!   enumerated into result entries..." — `AdditionalFeatures` is not mentioned.

Test coverage: tests/all/unrecorded_search_dimensions.rs:54-65 declares only `const PHONEMES: &str = "Phonemes";` / `const CROSS_REFERENCES: &str = "CrossReferences";` / `const UNRECORDED_MEMBERS: [&str; 2] = ["Phonemes", "CrossReferences"];`, and its `PROJECTIONS` table (lines 165-182) covers GetPlace, SearchText, SearchNearby and Suggest. No test anywhere under tests/ sends `AdditionalFeatures: ["SecondaryAddresses"]` or `["Intersections"]` to /v2/geocode.

## Steps to Reproduce

1. POST /v2/geocode with {"QueryText":"1600 Pennsylvania Ave","AdditionalFeatures":["TimeZone","Access"]} and keep the response.
2. POST /v2/geocode with {"QueryText":"1600 Pennsylvania Ave","AdditionalFeatures":["TimeZone","Access","SecondaryAddresses","Intersections"]}.
3. The two responses are byte-identical: no result item carries Intersections, SecondaryAddresses or MainAddress, because src/ops/geocode.rs:434-468 never assigns them and crate::state::RequestedFeatures (src/state.rs:227-290) gates only Access, Contact and TimeZone.
4. Read src/ops/geocode.rs:27-36: the module doc accounts for PostalCodeMode only, while the same handler's comment at geocode.rs:426-429 names SecondaryAddresses and Intersections as values of the enum — so neither the header nor any test states whether dropping them is deliberate.
5. Compare with src/ops/search_text.rs:24-28 and src/ops/suggest.rs:26-29, where every AdditionalFeatures value the catalog cannot answer is named with its reason.
