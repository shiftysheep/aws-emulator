// SPDX-License-Identifier: CC0-1.0

//! WHICH Availability Zone of a Region offers WHICH instance type, as
//! `DescribeInstanceTypeOfferings` reports it per location.
//!
//! The rule under test: an offering is a fact of ONE physical zone, so a Region reports a
//! (type, location) pair exactly when the published offering set of that location names the
//! type — never as the cross product of the Region's zones with its catalog. A zone can
//! therefore lack a whole family its neighbours offer, and can lack ONE size of a family it
//! otherwise offers, whichever generation the type is; a type the zone's set does not name is
//! reported neither by the zone's NAME nor by its AZ ID, both spellings naming the same
//! physical zone; and because a Region offers a type wherever any of its zones does, a type no
//! zone of the Region offers is not reported for the Region itself either.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness, and every comparison is over a SET of locations: EC2 says the order of elements in
//! a response might vary, so the order is not asserted here (the `instance_type_offerings`
//! suite covers the paging that order serves).

use std::collections::BTreeSet;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::filters;
use super::instance_type_offerings::{Offering, offerings};

/// The Region every call here is signed for: the one whose per-zone offering sets this
/// emulator carries, and the one whose zone NAMES this account maps onto AZ IDs out of order,
/// so a test that mixed the two spellings up could not pass.
const REGION: &str = "us-west-2";

/// This account's mapping of the Region's published zone NAMES onto the AZ IDs that name the
/// physical zones, as `DescribeAvailabilityZones` reports it (the whole mapping is pinned by
/// the `account_availability_zone_ids` suite).
const ZONES: [(&str, &str); 4] = [
    ("us-west-2a", "usw2-az2"),
    ("us-west-2b", "usw2-az1"),
    ("us-west-2c", "usw2-az3"),
    ("us-west-2d", "usw2-az4"),
];

/// Every AZ ID of the Region.
fn every_zone_id() -> BTreeSet<String> {
    ZONES
        .iter()
        .map(|(_, zone_id)| (*zone_id).to_string())
        .collect()
}

/// `zone_ids` as a set.
fn owned(zone_ids: &[&str]) -> BTreeSet<String> {
    zone_ids
        .iter()
        .map(|zone_id| (*zone_id).to_string())
        .collect()
}

/// The zone NAMES that name the zones `zone_ids` names.
fn zone_names_of(zone_ids: &BTreeSet<String>) -> BTreeSet<String> {
    ZONES
        .iter()
        .filter(|(_, zone_id)| zone_ids.contains(*zone_id))
        .map(|(zone_name, _)| (*zone_name).to_string())
        .collect()
}

/// The offerings the Region reports for `location_type`, narrowed to the instance types
/// `wanted` names (EC2 `*` wildcards included).
async fn describe(
    router: &MultiServiceRouter,
    case: &str,
    location_type: &str,
    wanted: &[&str],
) -> Vec<Offering> {
    let mut params = vec![("LocationType".to_string(), location_type.to_string())];
    params.extend(filters(&[("instance-type", wanted)]));
    let (status, body) =
        super::ec2_query::call(router, REGION, "DescribeInstanceTypeOfferings", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status} with body {body}"
    );
    offerings(case, &body)
}

/// The locations of those offerings.
fn locations_of(found: &[Offering]) -> BTreeSet<String> {
    found
        .iter()
        .map(|offering| offering.location.clone())
        .collect()
}

/// One row of the table: the case, one instance type or family, and the AZ IDs whose published
/// offering set names it.
type OfferingCase = (&'static str, &'static str, &'static [&'static str]);

/// Each instance type is offered in the zones whose published set names it and in no others —
/// read by AZ ID, by zone NAME, and for the Region as a whole.
///
/// The rows span the ways a published set differs from the Region's catalog: a family one zone
/// never got, a family a MIDDLE zone never got (so the boundary is not "the newest zone"), a
/// family only two of the four zones got, one whole-host SIZE no zone got beside a virtualized
/// size of the same family that every zone got, and — as the control the rule is a difference
/// from — families every zone got, across storage, general purpose and Graviton compute, none
/// of them cited by the issue this suite closes.
#[tokio::test]
async fn a_zone_offers_exactly_its_published_offering_set() {
    let (router, _engine) = super::ec2_query::emulator();
    const ALL: &[&str] = &["usw2-az1", "usw2-az2", "usw2-az3", "usw2-az4"];
    const CASES: [OfferingCase; 10] = [
        (
            "a compute family the newest zone never got",
            "c4.large",
            &["usw2-az1", "usw2-az2", "usw2-az3"],
        ),
        (
            "another size of that same family",
            "c4.8xlarge",
            &["usw2-az1", "usw2-az2", "usw2-az3"],
        ),
        (
            "a family one MIDDLE zone never got",
            "c5ad.4xlarge",
            &["usw2-az1", "usw2-az2", "usw2-az4"],
        ),
        (
            "a storage family only two zones got",
            "h1.16xlarge",
            &["usw2-az1", "usw2-az3"],
        ),
        (
            "an FPGA family only two zones got",
            "f2.12xlarge",
            &["usw2-az1", "usw2-az3"],
        ),
        ("a whole-host size no zone got", "g7.metal", &[]),
        (
            "a virtualized size of that same family, which every zone got",
            "g7.8xlarge",
            ALL,
        ),
        ("a storage family every zone got", "i4i.metal", ALL),
        ("a general purpose family every zone got", "m5.large", ALL),
        ("a Graviton family every zone got", "r6g.medium", ALL),
    ];

    for (row, instance_type, offered_in) in CASES {
        let by_id = owned(offered_in);
        let by_name = zone_names_of(&by_id);

        let case = format!("{row} ({instance_type}) by AZ ID");
        let found = describe(&router, &case, "availability-zone-id", &[instance_type]).await;
        assert_eq!(
            locations_of(&found),
            by_id,
            "case {case:?}: expected offerings in {by_id:?}, got {found:?}"
        );

        let case = format!("{row} ({instance_type}) by zone name");
        let found = describe(&router, &case, "availability-zone", &[instance_type]).await;
        assert_eq!(
            locations_of(&found),
            by_name,
            "case {case:?}: expected offerings in {by_name:?}, got {found:?}"
        );

        // A Region offers a type wherever any of its zones does, so the Region reports it
        // exactly when some zone's set names it.
        let case = format!("{row} ({instance_type}) by region");
        let found = describe(&router, &case, "region", &[instance_type]).await;
        let types: BTreeSet<String> = found
            .iter()
            .map(|offering| offering.instance_type.clone())
            .collect();
        let expected: BTreeSet<String> = if by_id.is_empty() {
            BTreeSet::new()
        } else {
            [instance_type.to_string()].into_iter().collect()
        };
        assert_eq!(
            types, expected,
            "case {case:?}: expected the Region to report {expected:?}, got {found:?}"
        );
    }
}

/// A family a zone never got is missing from that zone at EVERY size the catalog publishes for
/// it, and present at every size in the zones that did get it.
///
/// The sizes are read off the modelled `InstanceType` catalog
/// (`ec2::ops::types::INSTANCE_TYPE_VALUES`) rather than written out here, so the assertion is
/// over the whole family however many sizes it has, and the request narrows the describe with
/// the wildcard the operation documents for its `instance-type` filter.
#[tokio::test]
async fn a_family_a_zone_never_got_is_missing_at_every_size() {
    let (router, _engine) = super::ec2_query::emulator();
    const FAMILIES: [OfferingCase; 3] = [
        (
            "a network optimized family the newest zone never got",
            "c6in",
            &["usw2-az1", "usw2-az2", "usw2-az3"],
        ),
        (
            "a storage family only two zones got",
            "h1",
            &["usw2-az1", "usw2-az3"],
        ),
        (
            "a family every zone got",
            "i4i",
            &["usw2-az1", "usw2-az2", "usw2-az3", "usw2-az4"],
        ),
    ];

    for (case, family, offered_in) in FAMILIES {
        let prefix = format!("{family}.");
        let sizes: Vec<&str> = ec2::ops::types::INSTANCE_TYPE_VALUES
            .iter()
            .copied()
            .filter(|instance_type| instance_type.starts_with(&prefix))
            .collect();
        assert!(
            sizes.len() > 1,
            "case {case:?}: the catalog must publish several sizes of {family}, got {sizes:?}"
        );
        let expected: BTreeSet<(String, String)> = sizes
            .iter()
            .flat_map(|instance_type| {
                offered_in
                    .iter()
                    .map(move |zone_id| ((*instance_type).to_string(), (*zone_id).to_string()))
            })
            .collect();

        let wildcard = format!("{family}.*");
        let found = describe(&router, case, "availability-zone-id", &[&wildcard]).await;
        let pairs: BTreeSet<(String, String)> = found
            .iter()
            .map(|offering| (offering.instance_type.clone(), offering.location.clone()))
            .collect();
        assert_eq!(
            pairs, expected,
            "case {case:?}: expected every size of {family} in {offered_in:?} and nowhere else; \
             missing {:?}, unexpected {:?}",
            expected.difference(&pairs).collect::<Vec<_>>(),
            pairs.difference(&expected).collect::<Vec<_>>()
        );
        let reported_in = locations_of(&found);
        for zone_id in every_zone_id().difference(&owned(offered_in)) {
            assert!(
                !reported_in.contains(zone_id),
                "case {case:?}: {zone_id} offers no size of {family}, got {reported_in:?}"
            );
        }
    }
}
