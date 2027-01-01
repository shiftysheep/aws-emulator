// SPDX-License-Identifier: CC0-1.0

//! WHICH instance types each Availability Zone of a Region offers, as AWS publishes it per
//! zone.
//!
//! An offering is a fact of ONE physical zone: AWS installs a family in the zones it has room
//! and demand for it in, so the offering set of a zone is a published list rather than a
//! function of the instance type's name, and two zones of one Region differ in both
//! directions — a zone can lack a family its neighbours offer, and a family can reach one zone
//! generations before another. The parts of that list a name DOES yield are read beside this
//! one ([`super::location_offers_instance_type`] carries the retirement and hardware
//! boundaries); what cannot be derived at all is carried here as data, keyed by the AZ ID,
//! which names the same physical zone for every account while a zone NAME is mapped onto it
//! per account.
//!
//! A zone with no entry here offers everything its Region does, which is what the published
//! offering sets say for the rest of the fleet.

use super::*;

/// One zone's withheld offerings: the AZ ID of the zone, and the instance types its published
/// offering set does NOT name — each entry either a whole FAMILY (`c4`, every size of it) or
/// one exact instance type (`g7.metal`, the size alone, its siblings being offered there).
type WithheldOfferings = (&'static str, &'static [&'static str]);

/// The published offering sets, as the types each zone withholds.
///
/// Read off `DescribeInstanceTypeOfferings(LocationType='availability-zone-id')` in the Region
/// the entries belong to: `us-west-2` publishes four zones, and its newest (`usw2-az4`) is
/// offered a far smaller part of the fleet than the three before it, while the older three
/// differ from one another too — a zone that never got one family and another that never got a
/// different one. A whole-host size can be withheld where the virtualized sizes beside it are
/// offered, which is why an entry may name one type rather than a family.
///
/// A family AWS installed in only one or two zones of the Region is therefore named by the row
/// of EVERY zone that lacks it: the scarce accelerated, machine learning, Apple-hardware and
/// High Memory families are offered in a strict subset of the Region's zone ids, and that
/// subset is not the same from family to family — one reached the oldest zone alone, another
/// the newest two, another two zones that are not neighbours. Nothing about a type's name
/// yields which, so each is carried here rather than derived.
static WITHHELD_ZONE_OFFERINGS: &[WithheldOfferings] = &[
    ("usw2-az1", &["g7.metal", "mac-m4max", "p5en"]),
    (
        "usw2-az2",
        &[
            "f2",
            "g7.metal",
            "h1",
            "mac-m4max",
            "mac2-m1ultra",
            "p3dn",
            "trn1",
            "u7in-32tb",
            "vt1",
        ],
    ),
    (
        "usw2-az3",
        &[
            "c5ad", "g7.metal", "p6-b200", "p6-b300", "trn1", "vt1", "x8aedz",
        ],
    ),
    (
        "usw2-az4",
        &[
            "c4",
            "c6in",
            "f2",
            "g4dn",
            "g5",
            "g5g",
            "g7.metal",
            "h1",
            "i9g",
            "i9ge",
            "im4gn",
            "is4gen",
            "m4",
            "m5dn",
            "m5n",
            "m5zn",
            "m8azn",
            "m8gb",
            "m8gn",
            "mac2-m2",
            "mac2-m2pro",
            "p3dn",
            "p4de",
            "p6-b300",
            "r4",
            "r5b",
            "r5d.metal",
            "r5n",
            "r6idn",
            "r6in",
            "r8gb",
            "r8gn",
            "t2",
            "u-3tb1",
            "u-6tb1",
            "u7i-12tb",
            "u7i-6tb",
            "u7i-8tb",
            "u7in-16tb",
            "u7in-32tb",
            "vt1",
            "x1",
            "x1e",
            "x2idn",
            "x2iedn",
            "x2iezn",
            "x8aedz",
            "x8g",
            "x9g",
            "x9gd",
            "z1d",
        ],
    ),
];

/// Whether the zone whose AZ ID is `zone_id` withholds `instance_type` — whether its published
/// offering set names neither the type nor the family it belongs to.
fn zone_withholds_instance_type(zone_id: &str, instance_type: &str) -> bool {
    let family = instance_family_of(instance_type);
    WITHHELD_ZONE_OFFERINGS
        .iter()
        .filter(|(withholding, _)| *withholding == zone_id)
        .any(|(_, withheld)| {
            withheld
                .iter()
                .any(|entry| *entry == instance_type || *entry == family)
        })
}

/// Whether the published offering sets admit `instance_type` in `location` of `region`, named
/// as `location_type`.
///
/// A location naming ONE zone — by zone name or by AZ ID, which answer the same, the id being
/// read off the Region's own zone list either way — is admitted exactly when that zone's set
/// names the type. The Region ITSELF offers a type wherever any of its zones does, so a type
/// every zone of the Region withholds is reported in none of its locations, the Region
/// included.
pub(super) fn published_zone_offerings_admit(
    region: &str,
    location: &str,
    location_type: &str,
    instance_type: &str,
) -> bool {
    // A type no zone withholds is offered wherever its locations are, so the Region's zone
    // list is not read at all for it: a describe walks every type of the catalog against every
    // location, and all but a few of them are answered by this one scan of the table.
    let withheld_somewhere = WITHHELD_ZONE_OFFERINGS
        .iter()
        .any(|(zone_id, _)| zone_withholds_instance_type(zone_id, instance_type));
    if !withheld_somewhere {
        return true;
    }
    let zones = availability_zones_in_region(region);
    let select: Option<fn(&AvailabilityZoneRecord) -> &str> = match location_type {
        LOCATION_TYPE_AVAILABILITY_ZONE => Some(|zone| zone.zone_name.as_str()),
        LOCATION_TYPE_AVAILABILITY_ZONE_ID => Some(|zone| zone.zone_id.as_str()),
        _ => None,
    };
    match select {
        Some(select) => zones
            .iter()
            .filter(|zone| select(zone) == location)
            .all(|zone| !zone_withholds_instance_type(&zone.zone_id, instance_type)),
        None => {
            zones.is_empty()
                || zones
                    .iter()
                    .any(|zone| !zone_withholds_instance_type(&zone.zone_id, instance_type))
        }
    }
}
