// SPDX-License-Identifier: CC0-1.0

//! Secondary addresses: the places one result is RELATED to by its secondary
//! designators.
//!
//! "A secondary address is one that includes secondary designators, such as a
//! Suite or Unit Number, Building, or Floor information"
//! (`GetPlaceResponse$SecondaryAddresses`), so a secondary address and the main
//! address it belongs to are two records of the SAME street address: the main one
//! names the number and the street, each secondary one names those plus its own
//! designator ([`AddressRecord::secondary_address_components`]). The relation is
//! therefore read off the addresses themselves rather than stored beside them — a
//! place is a secondary address of the place whose street address it adds
//! designators to.
//!
//! Both directions of it are reported, each by the member the result shapes
//! declare for it:
//!
//! * `MainAddress` — "the main address corresponding to a place of type Secondary
//!   Address" — for a result that IS a secondary address.
//! * `SecondaryAddresses` — "all secondary addresses that are associated with a
//!   main address" — for a result that is the main address of some.
//!
//! Both are asked for by the `SecondaryAddresses` additional feature
//! ([`FEATURE_SECONDARY_ADDRESSES`]), which every operation whose own
//! `*AdditionalFeature` enum declares that value gates them behind, and both
//! report a `RelatedPlace` rendered exactly as the result it hangs off is: the
//! same political view, language and address naming, so one answer is read in one
//! rendering.
//!
//! A feature gates a member only where the operation's own enum declares the value
//! that asks for it. An operation whose result the model gives `MainAddress` while
//! its enum declares no such value can never be ASKED for the relation, so nothing
//! gates the member there and it is reported wherever the catalog holds the
//! relation ([`ComAmazonawsGeoplacesPlacesserviceState::main_address_reported`]).
//!
//! The relation is RESOLVED against the catalog and RENDERED afterwards, because
//! a handler that composes its response off the catalog lock
//! ([`copied_out`](crate::state::copied_out)) has to read the related records
//! while it holds the guard and project them once it has let go.

use super::*;
use crate::ops::types::{RelatedPlace, SecondaryAddressComponent};

/// The `PlaceType`s a MAIN address is held at: the address types a secondary
/// address adds its designators to.
///
/// SOURCE: `com.amazonaws.geoplaces#PlaceType` (`PLACE_TYPE_VALUES` in
/// `ops::types::shared_types`), whose address types are the point address, the
/// interpolated address and the secondary address itself.
const MAIN_ADDRESS_PLACE_TYPES: [&str; 2] = [PLACE_TYPE_POINT_ADDRESS, "InterpolatedAddress"];

/// One secondary designator of an address: the modeled
/// `SecondaryAddressComponent`, "components that correspond to secondary
/// identifiers on an address. The only component type supported currently is
/// Unit".
#[derive(Debug, Clone)]
pub struct SecondaryAddressComponentRecord {
    /// `SecondaryAddressComponent$Number`: "number that uniquely identifies a
    /// secondary address".
    pub number: String,
    /// `SecondaryAddressComponent$Designator`: "the designator of the secondary
    /// address component", as the postal data abbreviates it ("Apt"), or empty
    /// where the data names the number alone.
    pub designator: String,
}

impl SecondaryAddressComponentRecord {
    /// The designator the postal data holds for `number`.
    pub fn new(designator: &str, number: &str) -> Self {
        Self {
            number: number.to_string(),
            designator: designator.to_string(),
        }
    }

    /// This component as a postal address WRITES it: the designator before the
    /// number it designates, and the number alone where the data names no
    /// designator.
    pub fn written(&self) -> String {
        if self.designator.is_empty() {
            return self.number.clone();
        }
        format!("{} {}", self.designator, self.number)
    }

    /// This component as the modeled `SecondaryAddressComponent`.
    fn to_modeled(&self) -> SecondaryAddressComponent {
        SecondaryAddressComponent {
            number: self.number.clone(),
            designator: (!self.designator.is_empty()).then(|| self.designator.clone()),
        }
    }
}

impl AddressRecord {
    /// `Address.SecondaryAddressComponents`, or `None` for an address that names
    /// no secondary designator: a main address carries the member not as an empty
    /// list but not at all.
    pub fn secondary_address_components_modeled(&self) -> Option<Vec<SecondaryAddressComponent>> {
        if self.secondary_address_components.is_empty() {
            return None;
        }
        Some(
            self.secondary_address_components
                .iter()
                .map(SecondaryAddressComponentRecord::to_modeled)
                .collect(),
        )
    }

    /// Does this address include secondary designators — is it a SECONDARY
    /// address rather than a main one?
    pub fn has_secondary_designators(&self) -> bool {
        !self.secondary_address_components.is_empty()
    }

    /// Do these two addresses name the same street address — the same point of
    /// delivery down to, but not including, their secondary designators?
    ///
    /// That is what makes one address a secondary address OF another: the two
    /// agree on every component a postal address holds above its designators, so
    /// the designators are the whole of the difference between them.
    pub fn names_same_street_address(&self, other: &Self) -> bool {
        self.country_code3 == other.country_code3
            && self.region_code == other.region_code
            && self.sub_region_name == other.sub_region_name
            && self.locality == other.locality
            && self.district == other.district
            && self.postal_code == other.postal_code
            && self.street == other.street
            && self.address_number == other.address_number
    }
}

impl PlaceRecord {
    /// Is this place a secondary address — a place "of type Secondary Address"
    /// (`GetPlaceResponse$MainAddress`)?
    pub fn is_secondary_address(&self) -> bool {
        self.place_type == PLACE_TYPE_SECONDARY_ADDRESS
    }
}

impl ComAmazonawsGeoplacesPlacesserviceState {
    /// The main address of `place`: the record whose street address this place's
    /// own adds its secondary designators to, or `None` for a place that is not a
    /// secondary address, and for one whose main address the catalog holds no
    /// record of.
    ///
    /// The addresses are compared AS THE POLITICAL VIEW attributes them, the same
    /// attribution the result reporting the relation is composed from.
    pub fn main_address_of(
        &self,
        place: &PlaceRecord,
        political_view: Option<&str>,
    ) -> Option<&PlaceRecord> {
        if !place.is_secondary_address() {
            return None;
        }
        let address = place.address_in(political_view);
        self.places.iter().find(|candidate| {
            MAIN_ADDRESS_PLACE_TYPES.contains(&candidate.place_type.as_str())
                && candidate
                    .address_in(political_view)
                    .names_same_street_address(address)
        })
    }

    /// Every secondary address of `place`, in catalog order: the records whose
    /// address is this place's own with secondary designators added. A place that
    /// IS a secondary address has none of its own.
    pub fn secondary_addresses_of(
        &self,
        place: &PlaceRecord,
        political_view: Option<&str>,
    ) -> Vec<&PlaceRecord> {
        if place.is_secondary_address() {
            return Vec::new();
        }
        let address = place.address_in(political_view);
        self.places
            .iter()
            .filter(|candidate| {
                candidate.is_secondary_address()
                    && candidate
                        .address_in(political_view)
                        .names_same_street_address(address)
            })
            .collect()
    }

    /// The places one result is related to by their secondary designators, read
    /// out of the catalog for a request that ASKED for them.
    ///
    /// A request that did not name [`FEATURE_SECONDARY_ADDRESSES`] relates
    /// nothing — the members it would report are not reported — so the relation
    /// is not resolved either, and no request pays for a catalog walk whose answer
    /// it cannot be shown.
    pub fn related_places(
        &self,
        place: &PlaceRecord,
        features: RequestedFeatures<'_>,
        political_view: Option<&str>,
    ) -> RelatedPlaces {
        if !features.wants(FEATURE_SECONDARY_ADDRESSES) {
            return RelatedPlaces::default();
        }
        RelatedPlaces {
            main_address: self.main_address_of(place, political_view).cloned(),
            secondary_addresses: self
                .secondary_addresses_of(place, political_view)
                .into_iter()
                .cloned()
                .collect(),
        }
    }

    /// `MainAddress` for a result whose operation gates the member behind no
    /// feature at all: "the main address corresponding to a place of type
    /// Secondary Address", rendered exactly as the result naming it is, for a
    /// result that IS a secondary address and for no other.
    ///
    /// The operation's own `*AdditionalFeature` enum declares no value that asks
    /// for the relation, so no request to it can ask and there is nothing to gate
    /// on; the member the model still declares on its result is reported wherever
    /// the catalog holds the relation. `ReverseGeocodeResultItem$MainAddress` is
    /// the one member of this service in that position — its enum is TimeZone |
    /// Access | Intersections, and its result shape declares no
    /// `SecondaryAddresses` to go with it — while every other reported member an
    /// `AdditionalFeatures` value stands for belongs to an operation whose enum
    /// does declare that value, and so goes through [`Self::related_places`] or
    /// [`RequestedFeatures`].
    pub fn main_address_reported(
        &self,
        place: &PlaceRecord,
        rendering: PlaceRendering<'_>,
    ) -> Option<RelatedPlace> {
        self.main_address_of(place, rendering.political_view)
            .map(|main| related(main, rendering))
    }
}

/// How one request RENDERS a place: the attribution, the language and the address
/// naming its results are composed under, and the features it asked for.
///
/// A related place is reported as the result it hangs off is, so the rendering
/// travels as one value rather than as four arguments per member.
///
/// Every projection that renders a place BESIDE a result reads it — the related
/// places here and the crossings in [`NearbyIntersections`] — so each of them is
/// visible to this service's state and to nothing outside it.
#[derive(Clone, Copy)]
pub struct PlaceRendering<'a> {
    pub(super) features: RequestedFeatures<'a>,
    pub(super) political_view: Option<&'a str>,
    pub(super) language: ResultLanguage<'a>,
    pub(super) naming: AddressNaming<'a>,
}

impl<'a> PlaceRendering<'a> {
    /// The rendering one request composes its results under.
    pub fn new(
        features: RequestedFeatures<'a>,
        political_view: Option<&'a str>,
        language: ResultLanguage<'a>,
        naming: AddressNaming<'a>,
    ) -> Self {
        Self {
            features,
            political_view,
            language,
            naming,
        }
    }
}

/// The places ONE result is related to by their secondary designators, as the
/// records the catalog holds for them: the main address this result belongs to,
/// and the secondary addresses that belong to this result.
///
/// The records are copied out of the catalog so the relation can be resolved
/// under the catalog lock and rendered after it is released.
#[derive(Debug, Clone, Default)]
pub struct RelatedPlaces {
    main_address: Option<PlaceRecord>,
    secondary_addresses: Vec<PlaceRecord>,
}

impl RelatedPlaces {
    /// `MainAddress`: "the main address corresponding to a place of type Secondary
    /// Address", for a result that is one and whose request asked for it.
    pub fn main_address(&self, rendering: PlaceRendering<'_>) -> Option<RelatedPlace> {
        self.main_address
            .as_ref()
            .map(|main| related(main, rendering))
    }

    /// `SecondaryAddresses`: "all secondary addresses that are associated with a
    /// main address". The modeled list is `len 1..`, so a result the catalog holds
    /// no secondary address of reports no list at all.
    pub fn secondary_addresses(&self, rendering: PlaceRendering<'_>) -> Option<Vec<RelatedPlace>> {
        if self.secondary_addresses.is_empty() {
            return None;
        }
        Some(
            self.secondary_addresses
                .iter()
                .map(|secondary| related(secondary, rendering))
                .collect(),
        )
    }
}

/// One `RelatedPlace`: "place that is related to the result item", projected out
/// of the record the same way the place's own result is, under the same
/// rendering. Its `AccessPoints` stay behind the feature that gates every other
/// reported access point ([`FEATURE_ACCESS`]), so a request reports them for the
/// places it names or for none of them.
fn related(place: &PlaceRecord, rendering: PlaceRendering<'_>) -> RelatedPlace {
    RelatedPlace {
        place_id: place.place_id_in(rendering.political_view).to_string(),
        place_type: place.place_type.clone(),
        title: place.title_modeled_in(rendering.political_view, rendering.language),
        address: Some(place.address_modeled_in(
            rendering.political_view,
            rendering.language,
            rendering.naming,
        )),
        position: Some(place.position_modeled()),
        access_points: rendering.features.access_points(place),
    }
}
