Issue-Severity: LOW
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 7a51f2b71ab423371d409c55406570b1e1680099

# ReverseGeocode silently drops the Intersections AdditionalFeatures value, with no handler note saying why

_Filed: 2026-12-24T03:57:59Z_
_Operation: ReverseGeocode | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `7a51f2b71ab423371d409c55406570b1e1680099`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ReverseGeocodeRequest$AdditionalFeatures` targets an enum of THREE values — TimeZone, Access, Intersections. The handler routes the member through the service-wide gate `crate::state::RequestedFeatures`, which knows only three feature names (Access, Contact, TimeZone) and exposes only three projections. So `Intersections` reaches the gate, answers `false`, and gates nothing: the result members it asks for — `ReverseGeocodeResultItem$Intersections` and `$MainAddress`, both declared on the crate's own result struct — are never assigned by the handler and fall to `..ReverseGeocodeResultItem::default()`, i.e. stay absent whether or not the request asks for the feature.

That by itself can be the honest answer for data the seeded catalog does not hold (no `AddressRecord` field records an intersection). What is wrong is that ReverseGeocode drops the value with neither an effect nor a stated reason, even though its module doc HAS the very section the crate uses for this — "One request member this catalog cannot distinguish on" — and that section accounts for `Heading` alone. The crate's standing convention is that every `AdditionalFeatures` value whose answer the catalog cannot give is named in the handler's own module doc together with the reason (SearchText and Suggest both do, for their own enums), and neither of the crate's two feature suites crosses this value: the gating suite tables only Contacts/AccessPoints/TimeZone and the unrecorded-dimension suite only Phonemes/CrossReferences. A reader cannot tell a deliberate no-op from an oversight.

## Evidence

The model's enum, quoted: smithy_query(query="shape",shape="ReverseGeocodeAdditionalFeature") -> {"ReverseGeocodeAdditionalFeature": {"type": "enum", "values": ["TimeZone", "Access", "Intersections"]}}, and the request member is "A list of optional additional parameters, such as time zone that can be requested for each result" (ReverseGeocodeRequest$AdditionalFeatures).

The gate knows three features only — services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:227-231: "pub const FEATURE_ACCESS: &str = \"Access\"; /// See [`FEATURE_ACCESS`]. pub const FEATURE_CONTACT: &str = \"Contact\"; /// See [`FEATURE_ACCESS`]. pub const FEATURE_TIME_ZONE: &str = \"TimeZone\";" — with three projections (src/state.rs:269-283) under the doc "which feature gates which member, and the rule that a gated member is reported only when the request asked for its feature, are decided once for the whole service rather than per handler" (src/state.rs:236-239). The handler builds it at src/ops/reverse_geocode.rs:267: `let features = crate::state::RequestedFeatures::new(input.additional_features.as_deref());`

The members are declared and never set: src/ops/types/reverse_geocode_types.rs:60-61 — "pub intersections: Option<Vec<Intersection>>, pub main_address: Option<RelatedPlace>," — while the handler's result literal (src/ops/reverse_geocode.rs:290-315) names place_id, place_type, title, address, postal_code_details, position, distance, map_view, categories, food_types, access_points, time_zone, political_view and then "..ReverseGeocodeResultItem::default()" (reverse_geocode.rs:314). A crate-wide grep for `intersections` matches only the type definitions (reverse_geocode_types.rs:60, geocode_types.rs:78) — nothing assigns them.

The handler's own section that should name it. src/ops/reverse_geocode.rs:17-25: "//! One request member this catalog cannot distinguish on: //! //! * `Heading` is \"the heading in degrees from true north in a navigation //!   context\" ... The degrees it //!   models are still a contract: a value outside them is refused rather than //!   ignored ([`crate::state::REVERSE_GEOCODE_HEADING`])." — `AdditionalFeatures` is absent from it. Against the siblings that do state it: src/ops/search_text.rs:24-28 ("`AdditionalFeatures` values `Phonemes` and `CrossReferences` ask for data no record holds ... so those members stay absent whether or not they are asked for") and src/ops/suggest.rs:26-29.

Test coverage: tests/all/additional_feature_gating.rs:82-86 lists ReverseGeocode with `members: &["AccessPoints", "TimeZone"], features: &[FEATURE_ACCESS, FEATURE_TIME_ZONE]` — the suite's ASKED table (lines 97-104) never sends `Intersections`; tests/all/unrecorded_search_dimensions.rs:59-65 covers only Phonemes and CrossReferences, and its PROJECTIONS table (lines 165-182) does not include ReverseGeocode at all. A grep of tests/ for `Intersections` finds one comment (result_item_composition.rs:336) and no request.

## Steps to Reproduce

1. POST /v2/reverse-geocode with {"QueryPosition":[-122.3493,47.6205],"AdditionalFeatures":["TimeZone","Access"]} and keep the response.
2. POST /v2/reverse-geocode with {"QueryPosition":[-122.3493,47.6205],"AdditionalFeatures":["TimeZone","Access","Intersections"]}.
3. The two responses are byte-identical: no result item carries Intersections or MainAddress, because src/ops/reverse_geocode.rs:290-315 never assigns them and crate::state::RequestedFeatures (src/state.rs:227-290) gates only Access, Contact and TimeZone.
4. Read src/ops/reverse_geocode.rs:17-25: the handler's "One request member this catalog cannot distinguish on" section names Heading only, so nothing states whether dropping Intersections is deliberate.
5. Compare with src/ops/search_text.rs:24-28 and src/ops/suggest.rs:26-29, and check tests/all/additional_feature_gating.rs:82-86 plus tests/all/unrecorded_search_dimensions.rs:59-65/165-182: no suite ever sends Intersections to /v2/reverse-geocode.
