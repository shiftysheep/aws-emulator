// SPDX-License-Identifier: CC0-1.0

//! WHICH LOCATION a routing policy's location identifier names, and the sentence a change
//! naming no location at all is refused with.
//!
//! An AZ-affinity record set "specifies the location that [it] answers DNS queries from" and a
//! geoproximity one states "where your resources are located": both name that location by the
//! IDENTIFIER Amazon Web Services publishes for it rather than by free text, so an identifier
//! outside the published set names no location and the change that carries it cannot be made.
//!
//! What each identifier may be comes from the member's own documentation:
//!
//! * `AZAffinity$LocationId` is "the ID of the location. You can specify only generally
//!   available Availability Zones and Zone Groups. Zone Group, Region, and partition IDs must
//!   belong to a partition that you can use. Specify the ID in lowercase, in the format that
//!   corresponds to `LocationType`", and it spells the format of each of the five location
//!   types out: an Availability Zone ID "(not the Availability Zone name or a Local Zone ID),
//!   such as `use1-az1`", a Zone Group "that an Availability Zone belongs to (not a Local Zone
//!   group), such as `us-east-1-zg-1`", "the Region code, such as `us-east-1`", "the partition
//!   name, such as `aws`", and for `Global` "the value `global`";
//! * `GeoProximityLocation$LocalZoneGroup` "specifies an Amazon Web Services Local Zone Group",
//!   which "is usually the Local Zone code without the ending character. For example, if the
//!   Local Zone is `us-east-1-bue-1a` the Local Zone Group is `us-east-1-bue-1`" — so a group
//!   is named inside the Region it extends.
//!
//! Every one of those formats is anchored on the Regions this service names (the modelled
//! Region set [`RESOURCE_RECORD_SET_REGION_VALUES`]), which is what makes an identifier
//! resolvable from the request alone: an Availability Zone and a Zone Group are inside a
//! Region, a Local Zone group extends one, and a Region code is one.
//!
//! Read from
//! `smithy_query(query="shape",shape="AZAffinity,GeoProximityLocation",model_path="services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json")`.

use crate::ops::types::shared_types::{
    AZAffinity, GeoProximityLocation, RESOURCE_RECORD_SET_REGION_VALUES,
};

/// The five `AZAffinityLocationType` values, which is what fixes the FORMAT the `LocationId`
/// beside one is written in ("in the format that corresponds to `LocationType`").
const LOCATION_TYPE_AVAILABILITY_ZONE: &str = "AvailabilityZone";
const LOCATION_TYPE_AVAILABILITY_ZONE_GROUP: &str = "AvailabilityZoneGroup";
const LOCATION_TYPE_REGION: &str = "Region";
const LOCATION_TYPE_PARTITION: &str = "Partition";
const LOCATION_TYPE_GLOBAL: &str = "Global";

/// The one location id the `Global` location type names: "For `Global`, the value `global`"
/// — the location that is "all locations", of which there is exactly one.
const GLOBAL_LOCATION_ID: &str = "global";

/// The label an Availability Zone id carries between the Region's own short code and the
/// number of the zone inside it, from the published form `use1-az1`.
const AVAILABILITY_ZONE_LABEL: &str = "-az";

/// The label a Zone Group id carries between the Region and the number of the group inside it,
/// from the published form `us-east-1-zg-1`.
const ZONE_GROUP_LABEL: &str = "-zg-";

/// The partitions an identifier may name.
///
/// SOURCE: the partition names Amazon Web Services publishes for its partitions — the one
/// every commercial Region is in (`aws`), the China partition, the GovCloud partition, the
/// isolated partitions and the European Sovereign Cloud one — which is what
/// `AZAffinity$LocationId` asks for under the `Partition` location type ("the partition name,
/// such as `aws`") and what "must belong to a partition that you can use" is about. They are
/// the same names an ARN carries in its partition field.
const PARTITION_NAMES: &[&str] = &[
    "aws",
    "aws-cn",
    "aws-us-gov",
    "aws-iso",
    "aws-iso-b",
    "aws-iso-e",
    "aws-iso-f",
    "aws-eusc",
];

/// What each WORD of a Region's name contributes to the short code the Availability Zone ids
/// inside that Region carry.
///
/// SOURCE: the published Availability Zone ID form — `us-east-1`'s zones are `use1-az1` and so
/// on, `ap-southeast-1`'s are `apse1-az1`, `ca-central-1`'s are `cac1-az1`, `us-gov-west-1`'s
/// are `usgw1-az1` — in which the Region's first label is carried whole, each later word
/// contributes the initials of the compass direction (or other word) it names, and the
/// Region's number closes the code.
const REGION_WORD_LABELS: &[(&str, &str)] = &[
    ("north", "n"),
    ("south", "s"),
    ("east", "e"),
    ("west", "w"),
    ("northeast", "ne"),
    ("northwest", "nw"),
    ("southeast", "se"),
    ("southwest", "sw"),
    ("central", "c"),
    ("gov", "g"),
];

/// What the word `word` of a Region's name contributes to that Region's short code
/// ([`REGION_WORD_LABELS`]); its own initial for a word the table does not name, so a Region
/// named with a word nobody published a label for still has a code rather than none.
fn region_word_label(word: &str) -> &str {
    REGION_WORD_LABELS
        .iter()
        .find(|(named, _)| *named == word)
        .map_or_else(|| word.get(..1).unwrap_or_default(), |(_, label)| *label)
}

/// The short code the Availability Zone ids of the Region `region` carry
/// ([`REGION_WORD_LABELS`]).
#[must_use]
pub fn availability_zone_id_prefix(region: &str) -> String {
    let region = region.to_ascii_lowercase();
    let mut words = region.split('-');
    let mut code = words.next().unwrap_or_default().to_string();
    let mut number = "";
    for word in words {
        if word.bytes().all(|byte| byte.is_ascii_digit()) {
            number = word;
            continue;
        }
        code.push_str(region_word_label(word));
    }
    code.push_str(number);
    code
}

/// Whether `value` is a number of something inside a location: at least one digit and nothing
/// else, as every published zone, group and Region number is written.
fn names_a_number(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `region` is an Amazon Web Services Region this service names
/// ([`RESOURCE_RECORD_SET_REGION_VALUES`], the model's own Region set).
///
/// Compared without regard to case, like every other Region name this service resolves.
#[must_use]
pub fn names_a_region(region: &str) -> bool {
    RESOURCE_RECORD_SET_REGION_VALUES
        .iter()
        .any(|named| named.eq_ignore_ascii_case(region))
}

/// Whether `id` is the ID of an Availability Zone inside a Region this service names: the
/// Region's short code, the zone label and the number of the zone (`use1-az1`).
#[must_use]
pub fn names_an_availability_zone(id: &str) -> bool {
    let Some((code, number)) = id.split_once(AVAILABILITY_ZONE_LABEL) else {
        return false;
    };
    names_a_number(number)
        && RESOURCE_RECORD_SET_REGION_VALUES
            .iter()
            .any(|region| availability_zone_id_prefix(region) == code)
}

/// Whether `id` is the ID of a Zone Group inside a Region this service names: the Region, the
/// group label and the number of the group (`us-east-1-zg-1`).
#[must_use]
pub fn names_a_zone_group(id: &str) -> bool {
    let Some((region, number)) = id.rsplit_once(ZONE_GROUP_LABEL) else {
        return false;
    };
    names_a_number(number) && names_a_region(region)
}

/// The Region a Local Zone GROUP extends, and `None` for a value that is no Local Zone group
/// of a Region this service names.
///
/// A group is named inside the Region it extends — the Region, the Local Zone's own place and
/// the number of the group (`us-east-1-bue-1`, the documented example) — so decomposing the
/// name is what both says WHETHER it is a group ([`names_a_local_zone_group`]) and says WHICH
/// Region it belongs to, which is where the service places it
/// (`crate::state::geo_proximity::local_zone_group_place`, the one consumer of that half).
///
/// The place inside the Region is the city code a Local Zone is published under, which is
/// letters; the Region is matched without regard to case, as every Region name this service
/// resolves is.
#[must_use]
pub fn local_zone_group_region(group: &str) -> Option<&str> {
    let (inside, number) = group.rsplit_once('-')?;
    let (region, place) = inside.rsplit_once('-')?;
    (names_a_number(number)
        && !place.is_empty()
        && place.bytes().all(|byte| byte.is_ascii_alphabetic())
        && names_a_region(region))
    .then_some(region)
}

/// Whether `group` is the ID of a Local Zone group of a Region this service names
/// ([`local_zone_group_region`]).
#[must_use]
pub fn names_a_local_zone_group(group: &str) -> bool {
    local_zone_group_region(group).is_some()
}

/// Whether `id` names a location of the kind `location_type` names.
///
/// The id is read in lower case, which is the one case the published identifiers are written
/// in ("specify the ID in lowercase").
#[must_use]
pub fn names_an_az_affinity_location(location_type: &str, id: &str) -> bool {
    let id = id.trim().to_ascii_lowercase();
    match location_type {
        LOCATION_TYPE_AVAILABILITY_ZONE => names_an_availability_zone(&id),
        LOCATION_TYPE_AVAILABILITY_ZONE_GROUP => names_a_zone_group(&id),
        LOCATION_TYPE_REGION => names_a_region(&id),
        LOCATION_TYPE_PARTITION => PARTITION_NAMES.contains(&id.as_str()),
        LOCATION_TYPE_GLOBAL => id == GLOBAL_LOCATION_ID,
        // A location type outside the modelled enum fixes no format at all: the boundary
        // validator refuses one before a handler runs, so nothing is held to a format this
        // service cannot state.
        _ => true,
    }
}

/// Why an AZ-affinity location names no location of the kind it says it is, if it does not —
/// and `None` for a location that states no kind or no id, which fixes no format to read the
/// other member in.
///
/// The REQUEST's own fault rather than something the zone decides: the id is read against the
/// format its location type fixes, and the sentence states that pairing — the location type
/// that was asked for and the id that is no location of it — in the service's own words for
/// it, with both parts taken from the change.
#[must_use]
pub fn az_affinity_location_problem(affinity: &AZAffinity) -> Option<String> {
    let id = affinity
        .location_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())?;
    let location_type = affinity
        .location_type
        .as_deref()
        .map(str::trim)
        .filter(|location_type| !location_type.is_empty())?;
    (!names_an_az_affinity_location(location_type, id)).then(|| {
        format!("AWSAffinity Location Type '{location_type}' has invalid Location Id {id}")
    })
}

/// The change-batch problem a geoproximity location naming a Local Zone group this service does
/// not have is reported as, or `None` for one that names a group — and `None` as well for a
/// location that names no group at all, which is another member's place to state.
#[must_use]
pub fn local_zone_group_problem(location: &GeoProximityLocation) -> Option<String> {
    let group = location
        .local_zone_group
        .as_deref()
        .map(str::trim)
        .filter(|group| !group.is_empty())?;
    (!names_a_local_zone_group(group)).then(|| {
        format!("Cannot find GeoProximityLocation with LocalZoneGroup = {group}. No changes made.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an Availability Zone id carries the short code of the Region its zone is in, which
    /// is that Region's first label, the initials of its later words and its number.
    ///
    /// The rows are the published forms of Regions named in several ways: one compass word, a
    /// compound one, a central Region, a partition-qualified one.
    #[test]
    fn a_zones_short_code_is_read_off_its_regions_name() {
        // (the Region, the short code its Availability Zone ids carry)
        let rows: &[(&str, &str)] = &[
            ("us-east-1", "use1"),
            ("us-west-2", "usw2"),
            ("eu-west-1", "euw1"),
            ("ap-northeast-1", "apne1"),
            ("ap-southeast-2", "apse2"),
            ("ca-central-1", "cac1"),
            ("us-gov-west-1", "usgw1"),
            ("me-south-1", "mes1"),
            ("US-EAST-1", "use1"),
        ];
        for (region, expected) in rows {
            let code = availability_zone_id_prefix(region);
            assert_eq!(
                code, *expected,
                "case {region:?}: expected {expected:?}, got {code:?}"
            );
        }
    }

    /// RULE: an AZ-affinity location id names a location of the kind its `LocationType` names,
    /// and an id outside that kind's published format names no location.
    #[test]
    fn an_az_affinity_location_id_is_read_in_the_format_its_type_fixes() {
        // (case, LocationType, LocationId, whether it names a location)
        let rows: &[(&str, &str, &str, bool)] = &[
            ("an Availability Zone id", "AvailabilityZone", "use1-az1", true),
            ("a zone of another Region", "AvailabilityZone", "apse1-az3", true),
            ("a zone of no Region", "AvailabilityZone", "zz9-az1", false),
            ("a Region code as a zone", "AvailabilityZone", "us-east-1", false),
            ("a Local Zone id as a zone", "AvailabilityZone", "us-west-2-den-1a", false),
            ("a Zone Group", "AvailabilityZoneGroup", "us-east-1-zg-1", true),
            ("a group of no Region", "AvailabilityZoneGroup", "zz-south-9-zg-1", false),
            ("a Local Zone group as a Zone Group", "AvailabilityZoneGroup", "us-west-2-den-1", false),
            ("a Region code", "Region", "eu-central-1", true),
            ("a Region this service does not name", "Region", "eu-central-9", false),
            // Sixty-four letters: inside the modelled @length and no location of any kind.
            ("sixty-four letters as a Region", "Region", LONG_ID, false),
            ("the commercial partition", "Partition", "aws", true),
            ("another partition", "Partition", "aws-us-gov", true),
            ("a partition nobody publishes", "Partition", "aws-nowhere", false),
            ("the global location", "Global", "global", true),
            ("another id under Global", "Global", "everywhere", false),
            ("an id in upper case", "Region", "US-WEST-2", true),
        ];
        for (case, location_type, id, expected) in rows {
            let named = names_an_az_affinity_location(location_type, id);
            assert_eq!(
                named, *expected,
                "case {case:?}: expected {expected}, got {named} for {id:?}"
            );
        }
    }

    /// Sixty-four letters: an identifier inside `AZAffinity$LocationId`'s modelled
    /// `@length 1..64` that names no location of any kind.
    const LONG_ID: &str = "qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq";

    /// RULE: a Local Zone group is named inside the Region it extends — the Region, the Local
    /// Zone's own place and the group's number — so a group of no Region this service names, or
    /// one written in another form, names no group.
    #[test]
    fn a_local_zone_group_is_named_inside_the_region_it_extends() {
        // (case, the group, whether it names a Local Zone group)
        let rows: &[(&str, &str, bool)] = &[
            // The documented example, and the one from the member's CLI output.
            ("the documented group", "us-east-1-bue-1", true),
            ("the group the describe prints", "us-west-2-den-1", true),
            ("a group of another Region", "ap-south-1-ccu-1", true),
            ("the same group in upper case", "US-EAST-1-BUE-1", true),
            ("a group of no Region", "zz-south-9-abc-1", false),
            ("a Local Zone rather than its group", "us-east-1-bue-1a", false),
            ("the Region alone", "us-east-1", false),
            ("a group with no number", "us-east-1-bue", false),
            ("a group with no place", "us-east-1-1", false),
            ("free text", "local-zone-group", false),
            (
                "a sixty-four character group",
                "zz-local-zone-group-abcdefghijabcdefghijabcdefghijabcdefghijabcd",
                false,
            ),
        ];
        for (case, group, expected) in rows {
            let named = names_a_local_zone_group(group);
            assert_eq!(
                named, *expected,
                "case {case:?}: expected {expected}, got {named} for {group:?}"
            );
        }
    }

    /// RULE: the refusal of a location this service does not have names the member the
    /// identifier was read from and quotes that identifier, and a location it has is no problem
    /// at all.
    #[test]
    fn a_location_that_names_nothing_is_reported_against_its_own_member() {
        let unknown = AZAffinity {
            location_type: Some("Region".to_string()),
            location_id: Some("eu-central-9".to_string()),
        };
        let problem = az_affinity_location_problem(&unknown);
        assert_eq!(
            problem.as_deref(),
            Some("AWSAffinity Location Type 'Region' has invalid Location Id eu-central-9"),
            "case \"a Region nobody has\": got {problem:?}"
        );
        let known = AZAffinity {
            location_type: Some("Region".to_string()),
            location_id: Some("eu-central-1".to_string()),
        };
        assert!(
            az_affinity_location_problem(&known).is_none(),
            "case \"a Region this service names\": expected no problem, got {:?}",
            az_affinity_location_problem(&known)
        );
        let group = GeoProximityLocation {
            local_zone_group: Some("zz-nowhere-1".to_string()),
            ..GeoProximityLocation::default()
        };
        let problem = local_zone_group_problem(&group);
        assert_eq!(
            problem.as_deref(),
            Some(
                "Cannot find GeoProximityLocation with LocalZoneGroup = zz-nowhere-1. No changes \
                 made."
            ),
            "case \"a Local Zone group nobody has\": got {problem:?}"
        );
        let placed = GeoProximityLocation {
            local_zone_group: Some("us-west-2-lax-1".to_string()),
            ..GeoProximityLocation::default()
        };
        assert!(
            local_zone_group_problem(&placed).is_none(),
            "case \"a Local Zone group of a Region\": expected no problem, got {:?}",
            local_zone_group_problem(&placed)
        );
        let elsewhere = GeoProximityLocation {
            aws_region: Some("us-west-2".to_string()),
            ..GeoProximityLocation::default()
        };
        assert!(
            local_zone_group_problem(&elsewhere).is_none(),
            "case \"a location that states no group\": expected no problem, got {:?}",
            local_zone_group_problem(&elsewhere)
        );
        // Nothing fixes the format of an id whose location type the change left out, so there
        // is no format it is no location of.
        let untyped = AZAffinity {
            location_type: None,
            location_id: Some("nowhere".to_string()),
        };
        assert!(
            az_affinity_location_problem(&untyped).is_none(),
            "case \"a location that states no type\": expected no problem, got {:?}",
            az_affinity_location_problem(&untyped)
        );
    }
}
