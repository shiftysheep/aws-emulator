// SPDX-License-Identifier: CC0-1.0

//! The zones a SCARCE instance family is offered in, as
//! `DescribeInstanceTypeOfferings(LocationType='availability-zone-id')` reports them.
//!
//! The rule under test: a Region reports an offering row for exactly the (instance type,
//! location) pairs that location's published offering set names, so a family AWS installed in
//! only part of a Region is reported in a strict SUBSET of that Region's zone ids — never in
//! all of them, and never in a zone reached by counting through the Region's zone list. The
//! subset differs from family to family: one family reached the Region's oldest zone alone,
//! another its newest two, another two zones that are not neighbours, and one whole-host SIZE
//! can be missing from a zone that offers every virtualized size of the same family.
//!
//! Each row's zone ids are the ones that zone's published offering set names — the same source
//! the `published_zone_offering_sets` suite reads, which covers the families every zone got —
//! and the sizes of a family are read off the modelled `InstanceType` catalog
//! (`ec2::ops::types::INSTANCE_TYPE_VALUES`,
//! `smithy_query(query="shape",shape="InstanceType")`) rather than written out here, so a
//! family is held at every size it publishes.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness. EC2 says the order of elements in a response might vary, so every comparison here
//! is over a SET.

use std::collections::BTreeSet;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::filters;
use super::instance_type_offerings::{Offering, offerings};

/// The Region every call here is signed for: the one whose per-zone offering sets this
/// emulator carries, and whose zone NAMES this account maps onto AZ IDs out of order, so a
/// test that mixed the two spellings up could not pass.
const REGION: &str = "us-west-2";

/// This account's mapping of the Region's published zone NAMES onto the AZ IDs that name the
/// physical zones (the whole mapping is pinned by the `account_availability_zone_ids` suite).
const ZONES: [(&str, &str); 4] = [
    ("us-west-2a", "usw2-az2"),
    ("us-west-2b", "usw2-az1"),
    ("us-west-2c", "usw2-az3"),
    ("us-west-2d", "usw2-az4"),
];

/// Every AZ ID of the Region, for the rows that are the control the rule is a difference from.
const ALL: &[&str] = &["usw2-az1", "usw2-az2", "usw2-az3", "usw2-az4"];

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

/// The (instance type, location) pairs of those offerings.
fn pairs_of(found: &[Offering]) -> BTreeSet<(String, String)> {
    found
        .iter()
        .map(|offering| (offering.instance_type.clone(), offering.location.clone()))
        .collect()
}

/// The sizes the modelled catalog publishes for `family`.
fn sizes_of(case: &str, family: &str) -> Vec<&'static str> {
    let prefix = format!("{family}.");
    let sizes: Vec<&'static str> = ec2::ops::types::INSTANCE_TYPE_VALUES
        .iter()
        .copied()
        .filter(|instance_type| instance_type.starts_with(&prefix))
        .collect();
    assert!(
        sizes.len() > 1,
        "case {case:?}: the catalog must publish several sizes of {family}, got {sizes:?}"
    );
    sizes
}

/// One row: the case, one instance type or family, and the AZ IDs whose published offering set
/// names it.
type OfferingCase = (&'static str, &'static str, &'static [&'static str]);

/// A scarce instance type is reported in exactly the zones whose published set names it, read
/// by AZ ID and by zone NAME alike, and the Region reports it because some zone offers it.
///
/// The rows differ along WHICH subset of the Region's zones a family reached — the newest two,
/// all but one middle zone, all but the oldest, two zones that are not neighbours, the oldest
/// alone — so no single offset or boundary zone could satisfy them together.
#[tokio::test]
async fn a_scarce_family_is_offered_in_the_zones_its_published_set_names() {
    let (router, _engine) = super::ec2_query::emulator();
    const CASES: [OfferingCase; 12] = [
        (
            "an Apple family only the two newest zones got",
            "mac-m4max.metal",
            &["usw2-az3", "usw2-az4"],
        ),
        (
            "an Apple family one middle zone never got",
            "mac2-m1ultra.metal",
            &["usw2-az1", "usw2-az3", "usw2-az4"],
        ),
        (
            "an accelerated family the oldest zone never got",
            "p5en.48xlarge",
            &["usw2-az2", "usw2-az3", "usw2-az4"],
        ),
        (
            "an accelerated family a middle zone never got, the newest having it",
            "p6-b200.48xlarge",
            &["usw2-az1", "usw2-az2", "usw2-az4"],
        ),
        (
            "an accelerated family in two zones that are not neighbours",
            "p3dn.24xlarge",
            &["usw2-az1", "usw2-az3"],
        ),
        (
            "a training family in the oldest and the newest zone",
            "trn1.32xlarge",
            &["usw2-az1", "usw2-az4"],
        ),
        (
            "a video family only the oldest zone got",
            "vt1.3xlarge",
            &["usw2-az1"],
        ),
        (
            "a memory family only the two oldest zones got",
            "x8aedz.metal-24xl",
            &["usw2-az1", "usw2-az2"],
        ),
        (
            "a High Memory size the newest zone never got",
            "u7i-6tb.112xlarge",
            &["usw2-az1", "usw2-az2", "usw2-az3"],
        ),
        (
            "a whole-host size the newest zone never got",
            "r5d.metal",
            &["usw2-az1", "usw2-az2", "usw2-az3"],
        ),
        (
            "a virtualized size of that same family, which every zone got",
            "r5d.16xlarge",
            ALL,
        ),
        (
            "a general purpose family every zone got, cited by no recording here",
            "m6i.2xlarge",
            ALL,
        ),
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

        // The two spellings name the same physical zone, so they report the same offerings.
        let case = format!("{row} ({instance_type}) by zone name");
        let found = describe(&router, &case, "availability-zone", &[instance_type]).await;
        assert_eq!(
            locations_of(&found),
            by_name,
            "case {case:?}: expected offerings in {by_name:?}, got {found:?}"
        );

        // A Region offers a type wherever any of its zones does.
        let case = format!("{row} ({instance_type}) by region");
        let found = describe(&router, &case, "region", &[instance_type]).await;
        let types: BTreeSet<String> = found
            .iter()
            .map(|offering| offering.instance_type.clone())
            .collect();
        let expected: BTreeSet<String> = [instance_type.to_string()].into_iter().collect();
        assert_eq!(
            types, expected,
            "case {case:?}: expected the Region to report {expected:?}, got {found:?}"
        );
    }
}

/// A scarce family is reported at EVERY size the catalog publishes for it in the zones that got
/// it, and at none of them in the zones that did not — so the membership is a fact of the
/// family and the zone rather than of the one size a recording happened to ask about.
///
/// The sizes come from the modelled catalog, so these rows hold the families at sizes no
/// recording of this issue names.
#[tokio::test]
async fn a_scarce_family_is_whole_in_the_zones_that_got_it() {
    let (router, _engine) = super::ec2_query::emulator();
    const FAMILIES: [OfferingCase; 5] = [
        (
            "a video family only the oldest zone got",
            "vt1",
            &["usw2-az1"],
        ),
        (
            "a memory family only the two oldest zones got",
            "x8aedz",
            &["usw2-az1", "usw2-az2"],
        ),
        (
            "a training family in the oldest and the newest zone",
            "trn1",
            &["usw2-az1", "usw2-az4"],
        ),
        (
            "a network optimized family the newest zone never got",
            "m5dn",
            &["usw2-az1", "usw2-az2", "usw2-az3"],
        ),
        (
            "a Graviton memory family the newest zone never got",
            "x8g",
            &["usw2-az1", "usw2-az2", "usw2-az3"],
        ),
    ];

    for (case, family, offered_in) in FAMILIES {
        let sizes = sizes_of(case, family);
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
        let pairs = pairs_of(&found);
        assert_eq!(
            pairs, expected,
            "case {case:?}: expected every size of {family} in {offered_in:?} and nowhere else; \
             missing {:?}, unexpected {:?}",
            expected.difference(&pairs).collect::<Vec<_>>(),
            pairs.difference(&expected).collect::<Vec<_>>()
        );
    }
}

/// A zone that withholds ONE whole-host size still offers every other size of that family, and
/// every zone that got the whole family offers all of them.
///
/// The size ladder is read off the modelled catalog, so the case holds whatever sizes the
/// family publishes rather than a list repeated from the catalog's own table.
#[tokio::test]
async fn a_withheld_whole_host_size_leaves_its_siblings_offered() {
    let (router, _engine) = super::ec2_query::emulator();
    const FAMILY: &str = "r5d";
    const WITHHELD: &str = "r5d.metal";
    const WITHHOLDING_ZONE: &str = "usw2-az4";
    let case = "a whole-host size one zone withholds";

    let expected: BTreeSet<(String, String)> = sizes_of(case, FAMILY)
        .iter()
        .flat_map(|instance_type| {
            ALL.iter()
                .filter(|zone_id| {
                    *instance_type != WITHHELD || **zone_id != WITHHOLDING_ZONE
                })
                .map(move |zone_id| ((*instance_type).to_string(), (*zone_id).to_string()))
        })
        .collect();

    let wildcard = format!("{FAMILY}.*");
    let found = describe(&router, case, "availability-zone-id", &[&wildcard]).await;
    let pairs = pairs_of(&found);
    assert_eq!(
        pairs, expected,
        "case {case:?}: expected every size of {FAMILY} in every zone except {WITHHELD} in \
         {WITHHOLDING_ZONE}; missing {:?}, unexpected {:?}",
        expected.difference(&pairs).collect::<Vec<_>>(),
        pairs.difference(&expected).collect::<Vec<_>>()
    );
}
