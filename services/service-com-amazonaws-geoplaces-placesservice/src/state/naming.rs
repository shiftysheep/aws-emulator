// SPDX-License-Identifier: CC0-1.0

//! WHICH names a result reports for its address components: the choice a
//! request's `AddressNamesMode` member makes.
//!
//! "Specifies how address names are returned. If not set, the service returns
//! normalized (official) names by default. When set to `Matched`, address names
//! in the response are based on the input query rather than official names. When
//! set to `Administrative`, the service returns the official administrative names
//! for address components. `Administrative` currently applies only to addresses in
//! the United States" (`GeocodeRequest$AddressNamesMode`), so the member picks a
//! NAMING and the components come back under it: the names the catalog holds, the
//! official administrative ones, or the caller's own words for the components the
//! request named.

use super::*;

/// The `AddressNamesMode` value that asks for administrative names: the only value
/// GetPlace and ReverseGeocode model, and the administrative one of Geocode's two
/// (`GEOCODE_ADDRESS_NAMES_MODE_VALUES`, `GET_PLACE_ADDRESS_NAMES_MODE_VALUES` and
/// `REVERSE_GEOCODE_ADDRESS_NAMES_MODE_VALUES` in `ops::types::shared_types`).
pub const ADDRESS_NAMES_MODE_ADMINISTRATIVE: &str = "Administrative";

/// The `AddressNamesMode` value that asks for the names the request itself used:
/// the other value of Geocode's enum (`GEOCODE_ADDRESS_NAMES_MODE_VALUES`), which
/// GetPlace and ReverseGeocode do not model.
pub const ADDRESS_NAMES_MODE_MATCHED: &str = "Matched";

/// How the address components of a result are NAMED.
///
/// The naming is a property of the ADDRESS, not of the operation: every operation
/// that reports an `Address` reports it under one of these, and the three that
/// model `AddressNamesMode` let the request choose. The matched naming reads the
/// request as well as the record, so it borrows the match the result was composed
/// from.
#[derive(Debug, Clone, Copy, Default)]
pub enum AddressNaming<'q> {
    /// "If not set, the service returns normalized (official) names by default":
    /// each component reports the name the catalog holds for it, which for a
    /// sub-region is "name for the county or sub-region" (`Address$SubRegion$Name`)
    /// — what the area is CALLED, without the administrative division word its
    /// display title writes beside it.
    #[default]
    Normalized,
    /// "The service returns the official administrative names for address
    /// components": each component reports the name the governing authority
    /// records for the area, which for every component this catalog holds is the
    /// name the catalog holds — `Address$SubRegion$Name` is "name for the county
    /// or sub-region", the county's own name, and that name is both its
    /// normalized and its official administrative one. The administrative
    /// division word a display title writes beside it
    /// ([`AddressRecord::sub_region_display`]) is part of the NAME OF THE PLACE
    /// that IS the sub-region and not of the component, so no naming writes it
    /// into the component.
    Administrative,
    /// "Address names in the response are based on the input query rather than
    /// official names": each component the request NAMED is reported as the
    /// request spelled it — the span of the query that was recognized as that
    /// component, or the `QueryComponents` member's own text — and a component the
    /// request never named keeps the name the catalog holds for it, there being no
    /// caller's word to report in its place.
    Matched(&'q MatchExplanation),
}

/// The naming a request asked for, from the `AddressNamesMode` member it sent.
///
/// The RECORD-level namings, for an operation whose enum models no other: a
/// request that sends no member asks for the default normalized naming, and one
/// sending `Administrative` for the official administrative names. The matched
/// naming reads the caller's query as well as the record, so it is reached through
/// [`AddressNaming::requested`], which is handed that query's match.
impl From<Option<&str>> for AddressNaming<'_> {
    fn from(mode: Option<&str>) -> Self {
        match mode {
            Some(mode) if mode == ADDRESS_NAMES_MODE_ADMINISTRATIVE => Self::Administrative,
            _ => Self::Normalized,
        }
    }
}

impl<'q> AddressNaming<'q> {
    /// The naming a request asked for, where the operation's enum models
    /// `Matched` too: `query_match` is how the caller's query matched the result
    /// being composed ([`PlaceRecord::explain_match`]), which is where the matched
    /// naming reads each component's name from.
    pub fn requested(mode: Option<&str>, query_match: &'q MatchExplanation) -> Self {
        match mode {
            Some(mode) if mode == ADDRESS_NAMES_MODE_MATCHED => Self::Matched(query_match),
            other => Self::from(other),
        }
    }
}

impl MatchExplanation {
    /// The text the REQUEST used for one address component, as the caller sent it,
    /// or `None` when the request never named that component.
    ///
    /// A component may be named more than once — a free-form query and a
    /// `QueryComponents` member can both answer it — so the caller's word for it is
    /// taken from the span that answered it BEST, and from the first of equals,
    /// which keeps a free-text span ahead of a structured one of the same score
    /// ([`PlaceRecord::explain_match`] records them in that order).
    pub fn matched_text(&self, component: &str) -> Option<&str> {
        self.spans_of(component)?
            .into_iter()
            // The best score is the MINIMUM under the reversed comparison, which
            // is the first of equal scores rather than the last.
            .min_by(|left, right| right.score.total_cmp(&left.score))
            .map(|matched| matched.value.as_str())
            .filter(|value| !value.is_empty())
    }
}

impl AddressRecord {
    /// This address with its components named as `naming` asks for them.
    ///
    /// Administrative naming reports the official administrative name of every
    /// component, which is the name this catalog holds for it: a US county is
    /// recorded under its own name, and the administrative division word its
    /// display title writes beside it ([`AddressRecord::sub_region_display`])
    /// names the PLACE that is the county rather than the component, which
    /// `Address$SubRegion$Name` documents as the "name for the county or
    /// sub-region". So the address is reported unchanged, and a client keying on
    /// a component reads the same string whether or not the request asked for
    /// administrative names.
    ///
    /// Matched naming reports the caller's own word for every component the
    /// request named, and leaves the rest as the catalog holds them. Like a
    /// language rendering ([`AddressRecord::rendered_in`]) it RENAMES what this
    /// record holds and never adds a component the place does not have, so a query
    /// word recognized as a component this address lacks renames nothing. The
    /// assembled `Address$Label` is "the correctly formatted address", built from
    /// the names the catalog holds, so no naming rewrites it.
    pub fn named(self, naming: AddressNaming<'_>) -> Self {
        match naming {
            AddressNaming::Normalized | AddressNaming::Administrative => self,
            AddressNaming::Matched(query_match) => self.named_as_matched(query_match),
        }
    }

    /// This address under [`AddressNaming::Matched`]: every component the request
    /// named, and that this record holds, renamed to the caller's own word for it.
    fn named_as_matched(mut self, query_match: &MatchExplanation) -> Self {
        // A component the record holds under a name reports the caller's word for
        // it instead; one the record leaves empty is not filled in, there being no
        // name of this place for the query to have named differently.
        for (component, held) in [
            ("Country", &mut self.country_name),
            ("Region", &mut self.region_name),
            ("Locality", &mut self.locality),
            ("PostalCode", &mut self.postal_code),
        ] {
            if let Some(value) = query_match.matched_text(component) {
                if !held.is_empty() {
                    *held = value.to_string();
                }
            }
        }
        for (component, held) in [
            ("District", &mut self.district),
            ("Street", &mut self.street),
            ("AddressNumber", &mut self.address_number),
        ] {
            if let (Some(value), Some(held)) = (query_match.matched_text(component), held.as_mut())
            {
                *held = value.to_string();
            }
        }
        if let Some(value) = query_match.matched_text("SubRegion") {
            if !self.sub_region_name.is_empty() {
                // The caller's word for the sub-region stands in for the whole
                // name, so no division word is left to write beside it.
                self.sub_region_name = value.to_string();
                self.sub_region_division = String::new();
            }
        }
        self
    }
}
