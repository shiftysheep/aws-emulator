// SPDX-License-Identifier: CC0-1.0

//! The Category IDs a category filter may name.
//!
//! A `Category` is reported with an `Id` and a `Name` ("Category$Id", "the category
//! name", `Category`), and `SearchNearbyFilter$IncludeCategories` /
//! `$ExcludeCategories` name the categories "that results must belong too" by that
//! id. The ids themselves come from the service's published category list rather
//! than from the model, which carries the `Category` structure shape and no
//! enumeration of its values — so the ids this service recognises are written out
//! here ([`SUPPORTED_CATEGORY_IDS`]), and that register is what makes an entry a
//! caller wrote checkable: an entry naming no supported id names no category at
//! all, and is refused instead of quietly selecting nothing.

use super::*;

/// Where a caller reads the supported Category IDs: the place-filtering section of
/// the service's own documentation, which the refusal below points at so a client
/// that sent an unsupported id can look the supported ones up.
pub const CATEGORY_IDS_DOC_URL: &str =
    "https://docs.aws.amazon.com/location/latest/developerguide/places-filtering.html#place-categories";

/// The `Category$Id` values this service supports: the ids its place records carry
/// and the only ones a category filter admits.
///
/// SOURCE: the supported Category IDs published in the place-filtering guide
/// ([`CATEGORY_IDS_DOC_URL`]) — the register the model itself does not carry.
/// Written out here rather than taken from a crate, so this service adds no entry
/// to the workspace's dependency lock.
///
/// The register is wider than the catalog: a supported id no seeded place carries
/// is a category that simply has no places yet, which a search answers with an
/// empty list, while an id that is not here names nothing at all and is refused
/// ([`check_category_ids`]). Every id a seeded place carries is one of these.
pub const SUPPORTED_CATEGORY_IDS: &[&str] = &[
    "airport",
    "amusement_park",
    "aquarium",
    "art_gallery",
    "atm",
    "bakery",
    "bank",
    "bar",
    "beach",
    "bookstore",
    "bridge",
    "bus_stop",
    "campground",
    "car_rental",
    "car_repair",
    "casino",
    "cemetery",
    "cinema",
    "city_hall",
    "coffee_shop",
    "convention_center",
    "courthouse",
    "department_store",
    "electric_vehicle_charging_station",
    "embassy",
    "fire_station",
    "fitness_center",
    "food_court",
    "golf_course",
    "government_office",
    "grocery_store",
    "hardware_store",
    "hospital",
    "hotel",
    "library",
    "market",
    "monument",
    "museum",
    "nightclub",
    "observation_deck",
    "park",
    "parking_lot",
    "performing_arts",
    "petrol-gasoline_station",
    "pharmacy",
    "police_station",
    "post_office",
    "restaurant",
    "school",
    "shopping_center",
    "stadium",
    "subway_station",
    "supermarket",
    "theater",
    "tourist_attraction",
    "train_station",
    "transit_station",
    "university",
    "winery",
    "zoo",
];

/// Is `entry` one of the [supported Category IDs](SUPPORTED_CATEGORY_IDS)?
///
/// Compared without case, the way a category filter matches a record's own id
/// ([`PlaceRecord::has_category`]): a value this answers for is a value the filter
/// can go on to select places with.
pub fn is_supported_category_id(entry: &str) -> bool {
    SUPPORTED_CATEGORY_IDS
        .iter()
        .any(|supported| entry.eq_ignore_ascii_case(supported))
}

/// The model's path to the filter member an inclusion list of categories arrives
/// on, spelled as the model spells it — which is how a refusal names it.
pub const INCLUDE_CATEGORIES_MEMBER: &str = "Filter.IncludeCategories";

/// See [`INCLUDE_CATEGORIES_MEMBER`]: the exclusion half of the same dimension.
pub const EXCLUDE_CATEGORIES_MEMBER: &str = "Filter.ExcludeCategories";

/// The refusal a category filter earns for entries that name no supported Category
/// ID: the member at fault, the offending entries as the request wrote them, and
/// where the supported ids are published.
pub fn invalid_category_ids(member: &str, entries: &[String]) -> String {
    member_rule(
        member,
        &format!(
            "contains the following entries that are invalid Category IDs: {}. For \
             more information about the list of supported Category IDs, see \
             {CATEGORY_IDS_DOC_URL}",
            entries.join(", ")
        ),
    )
}

/// Refuse a category filter naming any id this service does not support, naming
/// every offending entry in the order the request wrote them.
///
/// An absent or empty list constrains nothing and so names no id to check
/// ([`non_empty`]).
pub fn check_category_ids(
    member: &str,
    entries: Option<&[String]>,
) -> Result<(), ValidationException> {
    let Some(entries) = non_empty(entries) else {
        return Ok(());
    };
    let invalid: Vec<String> = entries
        .iter()
        .filter(|entry| !is_supported_category_id(entry))
        .cloned()
        .collect();
    if invalid.is_empty() {
        return Ok(());
    }
    Err(validation_exception(
        REASON_FIELD_VALIDATION_FAILED,
        member,
        invalid_category_ids(member, &invalid),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every category id the seeded catalog carries is a supported Category ID, so
    /// a client that feeds back an id it was just handed is never refused by the
    /// filter that reported it.
    #[test]
    fn every_seeded_category_id_is_supported() {
        let state = ComAmazonawsGeoplacesPlacesserviceState::default();
        let mut seen = 0_usize;
        for place in &state.places {
            for category in &place.categories {
                seen += 1;
                assert!(
                    is_supported_category_id(&category.id),
                    "case {}: the catalog reports the category id {:?}, which a \
                     category filter must then accept",
                    place.title,
                    category.id
                );
            }
        }
        assert!(
            seen > 0,
            "case coverage: the catalog must carry categories for the rule to mean \
             anything, got {seen}"
        );
    }

    /// The register admits an id whatever case it is written in, and admits
    /// nothing else.
    #[test]
    fn an_id_outside_the_register_is_not_supported() {
        for supported in ["coffee_shop", "COFFEE_SHOP", "Petrol-Gasoline_Station"] {
            assert!(
                is_supported_category_id(supported),
                "case {supported}: expected a supported Category ID"
            );
        }
        for unsupported in ["", "coffee shop", "coffee_shop_", "not_a_category_id"] {
            assert!(
                !is_supported_category_id(unsupported),
                "case {unsupported:?}: expected an id outside the register to be \
                 unsupported"
            );
        }
    }
}
