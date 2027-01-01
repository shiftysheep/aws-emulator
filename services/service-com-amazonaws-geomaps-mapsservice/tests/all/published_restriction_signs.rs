// SPDX-License-Identifier: CC0-1.0

//! `GetSprites`: the box a heavy-goods-vehicle restriction sign falls back to
//! when the published index gives it no figure of its own.
//!
//! The published footprints of this family, and the offsets they add up to, are
//! pinned beside the route plates in `map_assets.rs` so each rule is checked
//! once — the golden table
//! `a_plate_is_reported_at_the_footprint_its_own_sheet_publishes` carries every
//! sign whose published footprint this catalog reads, the published offsets of
//! the run are in `the_second_rows_offsets_follow_each_sheets_own_plates`, and
//! the packing those offsets follow from is
//! `the_iconography_abuts_in_listing_order_and_wraps_at_the_sheet_width`.
//!
//! What is left here is the one rule none of those cover: the FALLBACK. A
//! regulatory sign the published index gives no figure for is reported at the
//! family's square, the way a route shield with no published plate is reported
//! at the box its name's digit capacity states
//! (`route_shield_boxes_follow_the_digit_capacity_in_the_name`). The cases below
//! drive it over names no sheet of this catalog carries, so they pin the rule
//! and not a lookup of the published list.

use service_com_amazonaws_geomaps_mapsservice::state::{
    restriction_shield_box, ColorSchemeKind, RESTRICTION_SHIELD_BOX,
};

/// A restriction sign the published index gives no figure of its own is
/// reported at the family's square.
#[test]
fn an_unpublished_restriction_sign_falls_back_to_the_family_square() {
    // Rows: a name of the family's shape; a name that merely EXTENDS a
    // published sign's name, which is a different sign rather than a wider
    // drawing of one and so must not inherit that sign's figure; a name that is
    // a published sign's own name with a hyphenated width word, which is not a
    // published plate either; and the empty-suffix edge of the family prefix.
    let unpublished = [
        "shield-hgv-zz_restriction",
        "shield-hgv-hazmat_corrosive_usa_extra",
        "shield-hgv-hazmat_corrosive_usa-long",
        "shield-hgv-",
    ];
    for name in unpublished {
        // On every sheet: a name no index publishes a figure for falls back to
        // the family's square whichever colour scheme's sheet is asked for.
        for scheme in ColorSchemeKind::ALL {
            let case = format!("{name} {}", scheme.as_wire());
            let actual = restriction_shield_box(scheme, name);
            assert_eq!(
                actual,
                (RESTRICTION_SHIELD_BOX, RESTRICTION_SHIELD_BOX),
                "case {case:?}: expected the family's {RESTRICTION_SHIELD_BOX}px square, \
                 got {actual:?}"
            );
        }
    }
}
