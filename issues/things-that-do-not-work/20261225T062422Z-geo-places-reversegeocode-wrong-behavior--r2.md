Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: d8850de5734fb4a2af55cdac5f4dc1dd5d71932b

# ReverseGeocode never reports MainAddress, because it gates it behind a feature its own enum cannot express

_Filed: 2026-12-25T06:24:22Z_
_Operation: ReverseGeocode | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d8850de5734fb4a2af55cdac5f4dc1dd5d71932b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ReverseGeocodeResultItem` declares a `MainAddress` member, and the seeded catalog holds the relation it names (a `SecondaryAddress` record and the `PointAddress` whose street address it adds designators to — the crate resolves it in `state/secondary.rs`). The ReverseGeocode handler, however, never calls `related_places` at all, and never sets `main_address`: the member falls through `..ReverseGeocodeResultItem::default()` and is structurally unreachable.

The cause is that this crate gates both directions of the relation behind the `SecondaryAddresses` *additional feature* — `related_places` returns `RelatedPlaces::default()` unless `features.wants(FEATURE_SECONDARY_ADDRESSES)` — and then applies that gate to an operation whose own `ReverseGeocodeAdditionalFeature` enum does not declare the value. So no reverse-geocode request can ever lift the gate, and the modelled member is dead code.

The model attaches a feature requirement to exactly one member of this service (`CrossReferences`: "Requires the CrossReferences additional feature to be enabled."); it attaches none to `MainAddress`. The crate's gate for `MainAddress`/`SecondaryAddresses` is therefore its own invention, and it is only coherent for the two operations whose enums declare the value. The observable inconsistency: reverse-geocoding the position of the seeded record `1301 Second Avenue Suite 1200` returns an item whose `PlaceType` is `SecondaryAddress` and which carries no `MainAddress`, while `GetPlace` on the very `PlaceId` that item hands out (with `additional-features=SecondaryAddresses`) does return `MainAddress` for the same record — so the two operations disagree about a relation both result shapes declare.

## Evidence

Smithy model — `ReverseGeocodeResultItem` declares the member (smithy_query query="shape" shape="ReverseGeocodeResultItem"):
  "MainAddress": {"target": "RelatedPlace", "doc": "<p>The main address corresponding to a place of type Secondary Address.</p>"}

Smithy model — the operation's feature enum has no value that can ask for it (smithy_query query="shape" shape="ReverseGeocodeAdditionalFeature"):
  "ReverseGeocodeAdditionalFeature": {"type": "enum", "values": ["TimeZone", "Access", "Intersections"]}

Smithy model — the ONLY member the model itself puts behind an additional feature (`GetPlaceResponse$CrossReferences`): "The list of supplier references available for this place. Requires the <code>CrossReferences</code> additional feature to be enabled." No such sentence exists on `MainAddress` or `SecondaryAddresses`.

Repo side A — the gate, in this crate's shared state (services/service-com-amazonaws-geoplaces-placesservice/src/state/secondary.rs:199-201):
        if !features.wants(FEATURE_SECONDARY_ADDRESSES) {
            return RelatedPlaces::default();
        }

Repo side B — the handler never even resolves the relation; `main_address` is absent from the item literal (services/service-com-amazonaws-geoplaces-placesservice/src/ops/reverse_geocode.rs:300-325), ending in `..ReverseGeocodeResultItem::default()` with no `main_address` field.

Repo side C — the handler doc admits the member is permanently absent (services/service-com-amazonaws-geoplaces-placesservice/src/ops/reverse_geocode.rs:22-25):
  //! for. The result's `MainAddress` is asked for by the `SecondaryAddresses` value
  //! ([`crate::state::RelatedPlaces`]), which this operation's own enum does not
  //! declare — so no reverse-geocode request asks for the relation and the member
  //! stays absent, while GetPlace and Geocode, whose enums do declare it, report it.

Repo side D — the siblings do report it, from the same catalog:
  services/service-com-amazonaws-geoplaces-placesservice/src/ops/get_place.rs:355  `main_address: related.main_address(rendering),`
  services/service-com-amazonaws-geoplaces-placesservice/src/ops/geocode.rs:494   `main_address: related.main_address(rendering),`

Test coverage: `tests/all/secondary_addresses.rs` pins the relation for GetPlace and Geocode only — "the two operations whose own `*AdditionalFeature` enum declares the value (`GetPlaceAdditionalFeature`, `GeocodeAdditionalFeature`)" (secondary_addresses.rs:22-24). A grep of `tests/` for `MainAddress` matches only that file, so NO existing test pins ReverseGeocode's absence of the member; `tests/all/additional_feature_gating.rs:36-40` lists the gated members as `Contacts`/`AccessPoints`/`TimeZone` only, and its "every member the gating does NOT decide must come back byte for byte the same" assertion is satisfied by a `MainAddress` reported unconditionally.

## Steps to Reproduce

1. Seed the emulator (the default catalog) and call `POST /v2/geocode` with `{"QueryText": "1301 Second Avenue Suite 1200"}` to get the secondary-address record's `Position` and `PlaceId`.
2. Call `GET /v2/place/{PlaceId}?additional-features=SecondaryAddresses` and observe the response carries `MainAddress` naming `1301 Second Avenue`.
3. Call `POST /v2/reverse-geocode` with `{"QueryPosition": <that Position>, "MaxResults": 100}` and observe the item whose `PlaceType` is `SecondaryAddress` (the same `PlaceId`) carries NO `MainAddress`.
4. Try to ask for it: there is no `AdditionalFeatures` value that can — `ReverseGeocodeAdditionalFeature` declares only `TimeZone`, `Access`, `Intersections`, and sending `"AdditionalFeatures": ["SecondaryAddresses"]` is refused with a ValidationException before the handler runs.
5. Confirm the member is unreachable in code: `src/ops/reverse_geocode.rs` never calls `crate::state::ComAmazonawsGeoplacesPlacesserviceState::related_places`, and `src/state/secondary.rs:199` would return `RelatedPlaces::default()` for every reverse-geocode request anyway.
