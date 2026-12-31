// SPDX-License-Identifier: CC0-1.0

//! `DescribeInstanceTypeOfferings` end-to-end: which instance types a Region reports
//! as offered, in which locations, and how a caller narrows and pages them.
//!
//! Every call goes over the wire the service actually speaks, through the shared
//! `super::ec2_query` harness: an `application/x-www-form-urlencoded` ec2Query POST
//! dispatched through the same `MultiServiceRouter` the emulator serves with, carrying
//! the Region in the SigV4 `Credential=` scope, which is where the service reads the
//! Region it is being asked about.
//!
//! The rules under test:
//!
//! 1. A Region reports the instance types it offers in each location of the requested
//!    `LocationType`: the Region itself for `region` (the default when a request names
//!    none, where the whole modelled `InstanceType` catalog is offered), its Availability
//!    Zones for `availability-zone`, their AZ IDs for `availability-zone-id`, and nothing
//!    for `outpost`, because no operation of this emulator creates an Outpost. Not every
//!    zone offers every type — the Region's newest zone offers only the current generations,
//!    and a zone AWS has stopped extending offers only the hardware installed before it
//!    stopped — which is why the describe reports per location at all. A `LocationType`
//!    outside the modelled enum is refused.
//! 2. `Filters` (`instance-type`, `location`) are ANDed with one another and ORed over
//!    each filter's values, with EC2's `*` and `?` wildcards; a filter the operation
//!    does not document is refused with `InvalidParameterValue`.
//! 3. `MaxResults` and `NextToken` page the matching offerings: each page holds at most
//!    `MaxResults` items, the walk reports every matching offering exactly once, and
//!    the last page carries no token. A token this service did not mint is refused with this
//!    read's own recorded code, `InvalidPaginationToken.Malformed`, and `MaxResults` outside
//!    the modelled 5..1000 range is refused at the boundary.
//! 4. `DryRun` performs nothing and answers 412 `DryRunOperation`.
//! 5. The describe is a read: repeating it answers the same offerings.
//!
//! Offering ORDER within a response is deliberately not asserted — EC2 says the order
//! of elements in a response might vary — so every comparison here is over a sorted
//! set. What the pagination test does rely on is that the order is STABLE across
//! calls, which is what makes a cursor token see each offering exactly once.

use std::collections::BTreeSet;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message, filters, unescaped};

/// One `DescribeInstanceTypeOfferings` call signed for `region` and carrying `params`,
/// as its HTTP status and XML body.
async fn describe(
    router: &MultiServiceRouter,
    region: &str,
    params: &[(String, String)],
) -> (u16, String) {
    super::ec2_query::call(router, region, "DescribeInstanceTypeOfferings", params).await
}

/// One offering of a `DescribeInstanceTypeOfferings` response.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Offering {
    pub(crate) instance_type: String,
    pub(crate) location_type: String,
    pub(crate) location: String,
}

/// Every offering in an ec2Query `DescribeInstanceTypeOfferings` body, in the order the
/// response carried them. Each offering is one `<item>` of the
/// `<instanceTypeOfferingSet>` list — and the list's first element carries an `xmlns`
/// attribute, so the opening tag is read up to its `>`.
pub(crate) fn offerings(case: &str, body: &str) -> Vec<Offering> {
    let list = element(body, "instanceTypeOfferingSet").unwrap_or_default();
    list.split("<item")
        .skip(1)
        .map(|rest| {
            let after_tag = rest.split_once('>').map(|(_, rest)| rest).unwrap_or(rest);
            let item = after_tag.split("</item>").next().unwrap_or_default();
            let member = |name: &str| {
                element(item, name)
                    .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in offering {item:?}"))
            };
            Offering {
                instance_type: member("instanceType"),
                location_type: member("locationType"),
                location: member("location"),
            }
        })
        .collect()
}

/// Every offering a request reports over a whole `NextToken` walk, with the number of
/// pages it took. Each page is asserted to hold at most `page_size` offerings when the
/// request names one.
async fn walk(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    params: &[(String, String)],
    page_size: Option<usize>,
) -> (Vec<Offering>, usize) {
    let mut seen: Vec<Offering> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut call_params = params.to_vec();
        if let Some(page_size) = page_size {
            call_params.push(("MaxResults".to_string(), page_size.to_string()));
        }
        if let Some(token) = &token {
            call_params.push(("NextToken".to_string(), token.clone()));
        }
        let (status, body) = describe(router, region, &call_params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 on page {}, got {status} {body}",
            pages + 1
        );
        let page = offerings(case, &body);
        if let Some(page_size) = page_size {
            assert!(
                page.len() <= page_size,
                "case {case:?}: a page holds at most {page_size} offerings, got {}",
                page.len()
            );
        }
        seen.extend(page);
        pages += 1;
        assert!(
            pages <= 1_000,
            "case {case:?}: the walk must terminate, got {pages} pages"
        );
        token = element(&body, "nextToken");
        if token.is_none() {
            return (seen, pages);
        }
    }
}

/// The set of locations a response reports offerings in.
fn locations(case: &str, body: &str) -> BTreeSet<String> {
    offerings(case, body)
        .into_iter()
        .map(|offering| offering.location)
        .collect()
}

/// The set of instance types a response reports.
fn instance_types(case: &str, body: &str) -> BTreeSet<String> {
    offerings(case, body)
        .into_iter()
        .map(|offering| offering.instance_type)
        .collect()
}

/// `BTreeSet` of owned strings from a slice of string literals.
fn owned(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

/// `LocationType=<value>` as a form field.
fn location_type(value: &str) -> Vec<(String, String)> {
    vec![("LocationType".to_string(), value.to_string())]
}

/// Instance types from the modelled `InstanceType` catalog
/// (`smithy_query(query="shape",shape="InstanceType")`) used as the narrowing filter in
/// the location tests. None of them is cited by the issue this suite closes, and they
/// span four generations and three architectures — and every one of them is CURRENT
/// generation, so every zone of a Region offers at least the Xen-hypervisor one of them
/// ([`every_zone`]).
const CATALOG_SAMPLE: [&str; 4] = ["t2.nano", "m5.large", "c6g.medium", "r7iz.32xlarge"];

/// The entries of [`CATALOG_SAMPLE`] built on the AWS Nitro System — which is every one of
/// them but the burstable Xen family's `t2.nano`.
///
/// A zone AWS has stopped extending ([`CONSTRAINED_ZONES`]) got none of the Nitro hardware,
/// so it offers none of these while the Xen entry beside them is offered there too.
const NITRO_SAMPLE: [&str; 3] = ["m5.large", "c6g.medium", "r7iz.32xlarge"];

/// The Availability Zones AWS publishes a REDUCED offering set for, by zone NAME.
///
/// A zone AWS has run out of room to grow in keeps the hardware already installed in it and
/// gets none of the newer kind, so its published offering set names none of the families
/// built on the AWS Nitro System while the Xen-hypervisor families beside them are still
/// offered there (`crate::state::location_offers_instance_type`).
const CONSTRAINED_ZONES: [&str; 1] = ["us-east-1e"];

/// The locations of `region` that offer no Nitro type, named the way `in_zone_order` names
/// that Region's locations — by zone name or by AZ ID.
///
/// A zone of [`CONSTRAINED_ZONES`] is taken at its POSITION in the Region's published zone
/// order, so the same physical zone is named whichever spelling a request asked for.
fn constrained_locations(region: &str, in_zone_order: &[String]) -> BTreeSet<String> {
    zone_names_in_zone_order(region)
        .iter()
        .zip(in_zone_order)
        .filter(|(zone_name, _)| CONSTRAINED_ZONES.contains(&zone_name.as_str()))
        .map(|(_, location)| location.clone())
        .collect()
}

/// The Availability Zone NAMES `region` publishes, in the order it publishes them — the
/// last of them being the Region's NEWEST zone.
fn zone_names_in_zone_order(region: &str) -> Vec<String> {
    service_common::aws_availability_zones::zone_letters(region)
        .iter()
        .map(|letter| format!("{region}{letter}"))
        .collect()
}

/// This account's AZ IDs for `region`, in the order of its published zone NAMES.
///
/// A zone name is mapped onto a zone id per account ("Regions and Zones"), so the order of
/// the ids is not the order of the names: the mapping recorded for this account puts
/// `us-west-2`'s first zone name on its SECOND zone id (the `account_availability_zone_ids`
/// suite pins the whole mapping), while the other Regions here map name `n` onto id `n`.
fn zone_ids_in_zone_order(region: &str) -> Vec<String> {
    let count = service_common::aws_availability_zones::zone_letters(region).len();
    let (prefix, numbers): (&str, Vec<usize>) = match region {
        "us-west-2" => ("usw2", vec![2, 1, 3, 4]),
        "us-east-1" => ("use1", (1..=count).collect()),
        "eu-west-1" => ("euw1", (1..=count).collect()),
        "ap-northeast-2" => ("apne2", (1..=count).collect()),
        other => panic!("no account zone-id mapping pinned for {other:?}"),
    };
    assert_eq!(
        numbers.len(),
        count,
        "case {region}: the pinned zone-id mapping must cover every published zone"
    );
    numbers
        .iter()
        .map(|number| format!("{prefix}-az{number}"))
        .collect()
}

/// Every Availability Zone `region` publishes, by name.
///
/// Every zone offers at least the Xen-hypervisor entry of [`CATALOG_SAMPLE`]: AWS installs
/// current hardware wherever a Region has room, and the zones it has stopped extending keep
/// the hardware already installed in them
/// (`crate::state::location_offers_instance_type`).
fn every_zone(region: &str) -> BTreeSet<String> {
    zone_names_in_zone_order(region).into_iter().collect()
}

/// The zones of `region` that offer the PREVIOUS-generation instance types: every zone that
/// Region publishes except its NEWEST, the last one it publishes.
///
/// AWS does not offer every instance type in every Availability Zone, which is why a
/// `LocationType` of `availability-zone` reports per zone at all: a family AWS has retired
/// was never installed in a zone built after that retirement, so the Region's newest zone
/// offers only the current generations. A Region publishing three zones therefore offers a
/// previous generation in two of them, and one publishing six offers it in five.
fn zones_offering_previous_generation(region: &str) -> BTreeSet<String> {
    all_but_the_newest(&zone_names_in_zone_order(region))
}

/// The AZ-IDs of every zone `region` publishes.
fn every_zone_id(region: &str) -> BTreeSet<String> {
    zone_ids_in_zone_order(region).into_iter().collect()
}

/// Every location of `in_zone_order` except the last — the Region's newest zone.
fn all_but_the_newest(in_zone_order: &[String]) -> BTreeSet<String> {
    in_zone_order
        .iter()
        .take(in_zone_order.len().saturating_sub(1))
        .cloned()
        .collect()
}

/// One row of the location-type table: the case name, the `LocationType` form fields the
/// request carries, and the locations the Region is expected to report.
type LocationTypeCase = (
    &'static str,
    Vec<(String, String)>,
    fn(&str) -> BTreeSet<String>,
);

/// One row of the filter table: the case name, the `Filters` form fields the request
/// carries, and the instance types and locations expected back.
type FilterCase = (
    &'static str,
    Vec<(String, String)>,
    BTreeSet<String>,
    BTreeSet<String>,
);

// ---------------------------------------------------------------------------
// Rule 1: a Region's locations, per LocationType
// ---------------------------------------------------------------------------

/// Each `LocationType` reports the offerings of its own locations of the Region the
/// request was signed for, and a request naming no `LocationType` reports the Region's.
///
/// The rows span every value of the modelled `LocationType` enum
/// (`smithy_query(query="shape",shape="LocationType")`) plus the absent-member case, and
/// each is checked in two Regions whose names have a different shape, so the locations
/// cannot be a constant. The requests carry an `instance-type` filter only to keep the
/// body small; rule 1's claim about the full catalog is asserted by
/// `every_catalogued_instance_type_is_offered_in_the_region` below.
#[tokio::test]
async fn each_location_type_reports_the_locations_of_its_own_kind() {
    let (router, _engine) = super::ec2_query::emulator();
    let cases: [LocationTypeCase; 5] = [
        ("absent", Vec::new(), |region| owned(&[region])),
        ("region", location_type("region"), |region| {
            owned(&[region])
        }),
        (
            "availability-zone",
            location_type("availability-zone"),
            every_zone,
        ),
        (
            "availability-zone-id",
            location_type("availability-zone-id"),
            every_zone_id,
        ),
        // An Outpost is hardware in a customer's own facility and no operation of this
        // emulator creates one, so a Region offers no instance type in an Outpost.
        ("outpost", location_type("outpost"), |_| BTreeSet::new()),
    ];

    for (case, location_fields, expected) in cases {
        for region in ["us-east-1", "ap-northeast-2"] {
            let mut params = location_fields.clone();
            params.extend(filters(&[("instance-type", &CATALOG_SAMPLE)]));
            let (status, body) = describe(&router, region, &params).await;
            assert_eq!(
                status, 200,
                "case {case:?}/{region}: expected 200, got {status} {body}"
            );
            let expected_locations = expected(region);
            assert_eq!(
                locations(case, &body),
                expected_locations,
                "case {case:?}/{region}: expected offerings in {expected_locations:?}, got {body}"
            );
            // Every location of the kind offers each filtered instance type, except a zone
            // AWS has stopped extending, which offers only the ones that are not built on the
            // Nitro System.
            let constrained = match case {
                "availability-zone" => {
                    constrained_locations(region, &zone_names_in_zone_order(region))
                }
                "availability-zone-id" => {
                    constrained_locations(region, &zone_ids_in_zone_order(region))
                }
                _ => BTreeSet::new(),
            };
            let reported = offerings(case, &body);
            assert_eq!(
                reported.len(),
                expected_locations.len() * CATALOG_SAMPLE.len()
                    - constrained.len() * NITRO_SAMPLE.len(),
                "case {case:?}/{region}: expected each location to offer every filtered type \
                 its hardware has, got {reported:?}"
            );
            for offering in &reported {
                assert!(
                    !constrained.contains(&offering.location)
                        || !NITRO_SAMPLE.contains(&offering.instance_type.as_str()),
                    "case {case:?}/{region}: a zone AWS has stopped extending offers no Nitro \
                     type, got {offering:?}"
                );
                let expected_type = if case == "absent" { "region" } else { case };
                assert_eq!(
                    offering.location_type, expected_type,
                    "case {case:?}/{region}: expected locationType {expected_type:?}, got {offering:?}"
                );
            }
        }
    }
}

/// Every instance type the modelled `InstanceType` catalog declares is offered in the
/// current Region EXCEPT the ones AWS publishes no Region for, and nothing outside the
/// catalog is offered at all.
///
/// The catalog is read from the value list the model generated, so the assertion is over
/// the whole class rather than over a sample: a type the model declares and the Region is
/// offered but the emulator withheld, or a type it offered that the model does not declare,
/// both fail here. The whole-host sizes of the newest families, and the bare metal size of a
/// previous generation storage optimized one, and the bare metal sizes of the High Memory
/// family whose names state a memory size, are taken out by NAME, those being the types no
/// Region's published offering set names — as is the NARROW size of the newest machine learning
/// training family, whose published offering set names its whole-host size alone. The rule
/// `region_restricted_instance_type_offerings` and
/// `high_memory_instance_type_offerings` cover.
/// `u-6tb1.112xlarge` and `x2gd.medium` are checked by name as entries the issue did not
/// cite. The catalog is larger than one page, so the offerings are collected over a
/// `NextToken` walk.
#[tokio::test]
async fn every_catalogued_instance_type_is_offered_in_the_region() {
    let (router, _engine) = super::ec2_query::emulator();
    const REGION: &str = "eu-west-1";
    /// The types AWS publishes no Region for, so no Region offers them in any location.
    const UNOFFERED_ANYWHERE: [&str; 35] = [
        "c8gb.metal-24xl",
        "c8gb.metal-48xl",
        "c8ib.metal-48xl",
        "c8ib.metal-96xl",
        "i3.metal",
        "m8gb.metal-24xl",
        "m8gb.metal-48xl",
        "m8gn.metal-24xl",
        "m8gn.metal-48xl",
        "m8ib.metal-48xl",
        "m8ib.metal-96xl",
        "m8idb.metal-48xl",
        "m8idb.metal-96xl",
        "m8in.metal-48xl",
        "m8in.metal-96xl",
        "m9g.metal-24xl",
        "m9gd.metal-24xl",
        "r8gb.metal-24xl",
        "r8gb.metal-48xl",
        "r8gn.metal-24xl",
        "r8gn.metal-48xl",
        "r8ib.metal-48xl",
        "r8ib.metal-96xl",
        "r8idb.metal-48xl",
        "r8idb.metal-96xl",
        "r8idn.metal-48xl",
        "r8idn.metal-96xl",
        "r8in.metal-48xl",
        "r8in.metal-96xl",
        "trn2.3xlarge",
        "u-6tb1.metal",
        "u-9tb1.metal",
        "u-12tb1.metal",
        "u-18tb1.metal",
        "u-24tb1.metal",
    ];
    let catalog: BTreeSet<String> = ec2::ops::types::INSTANCE_TYPE_VALUES
        .iter()
        .filter(|value| !UNOFFERED_ANYWHERE.contains(value))
        .map(|value| (*value).to_string())
        .collect();
    assert!(
        catalog.len() > 100,
        "case catalog: the modelled InstanceType enum should carry the whole fleet, got {}",
        catalog.len()
    );

    let (walked, _pages) = walk(&router, REGION, "region", &[], None).await;
    let reported: BTreeSet<String> = walked
        .iter()
        .map(|offering| offering.instance_type.clone())
        .collect();
    assert_eq!(
        reported, catalog,
        "case region: the offerings must be exactly the modelled catalog; \
         missing {:?}, unexpected {:?}",
        catalog.difference(&reported).collect::<Vec<_>>(),
        reported.difference(&catalog).collect::<Vec<_>>()
    );
    assert_eq!(
        walked.len(),
        catalog.len(),
        "case region: the Region offers each type once, got {} offerings",
        walked.len()
    );
    for pinned in ["u-6tb1.112xlarge", "x2gd.medium"] {
        assert!(
            reported.contains(pinned),
            "case region: expected {pinned:?} among the offerings, got {} types",
            reported.len()
        );
    }
}

/// A Region's NEWEST Availability Zone — the last zone it publishes — offers only the
/// CURRENT-generation instance types, and a zone AWS has stopped extending
/// ([`CONSTRAINED_ZONES`]) offers none of the types built on the AWS Nitro System, while
/// every other zone offers everything its Region is.
///
/// Which zone lacks which type is a fact of the hardware installed in that zone: a family AWS
/// has retired was never installed in a zone added after that retirement, so the newest zone
/// reports no offering of it, and a zone AWS has run out of room to grow in got none of the
/// Nitro hardware, so it reports no offering of a Nitro type whichever generation it is. A
/// client choosing a zone by the offerings therefore reads one zone fewer for a retired family
/// than for a current one, and fewer again for a Nitro type in a Region that publishes a
/// reduced zone. Both spellings of a zone answer the
/// same, a zone id naming the same zone as its name, and the `region` location reports the
/// type whichever generation it is, a Region offering a type wherever any of its zones does.
///
/// The rows span both sides of AWS's "Previous generation instances" list and both sides of
/// the Nitro line — five retired
/// families and five current ones, across general purpose, compute optimized, burstable,
/// storage optimized and accelerated families, x86 and Graviton, and sizes from `medium` to a
/// whole host — none of them cited by the issue this test closes except as the class it names.
/// Each row is asked of three Regions with three different zone counts, so the boundary
/// cannot be a constant, and asked by zone NAME and by AZ ID, whose orders differ in
/// `us-west-2`.
#[tokio::test]
async fn the_newest_zone_offers_only_the_current_generations() {
    let (router, _engine) = super::ec2_query::emulator();
    // (case, instance type, whether AWS still lists the family as current generation, whether
    // the type is built on the AWS Nitro System)
    const TYPES: [(&str, &str, bool, bool); 10] = [
        ("retired general purpose", "m2.4xlarge", false, false),
        ("retired compute optimized", "c1.medium", false, false),
        ("retired burstable", "t1.micro", false, false),
        ("retired storage optimized", "i2.8xlarge", false, false),
        ("retired graviton whole host", "a1.metal", false, true),
        ("current general purpose", "m5.large", true, true),
        ("current storage optimized", "i4i.metal", true, true),
        ("current accelerated", "inf1.24xlarge", true, true),
        ("current graviton", "r6g.medium", true, true),
        ("current whole host", "c7i.metal-48xl", true, true),
    ];

    for (row, instance_type, current_generation, nitro) in TYPES {
        for region in ["eu-west-1", "us-west-2", "us-east-1"] {
            let forms: [(&str, Vec<String>); 2] = [
                ("availability-zone", zone_names_in_zone_order(region)),
                ("availability-zone-id", zone_ids_in_zone_order(region)),
            ];
            for (form, in_zone_order) in forms {
                let case = format!("{row} {instance_type} in {region} by {form}");
                let mut expected: BTreeSet<String> = if current_generation {
                    in_zone_order.iter().cloned().collect()
                } else {
                    all_but_the_newest(&in_zone_order)
                };
                if nitro {
                    for location in constrained_locations(region, &in_zone_order) {
                        expected.remove(&location);
                    }
                }
                let mut params = location_type(form);
                params.extend(filters(&[("instance-type", &[instance_type])]));
                let (status, body) = describe(&router, region, &params).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200, got {status} {body}"
                );
                let reported = locations(&case, &body);
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected offerings in {expected:?}, got {reported:?}"
                );
                let types = instance_types(&case, &body);
                assert_eq!(
                    types,
                    owned(&[instance_type]),
                    "case {case:?}: expected only the filtered type, got {types:?}"
                );
            }

            // The Region itself offers the type whichever generation it is: a Region offers
            // what any of its zones offers.
            let case = format!("{row} {instance_type} in {region} by region");
            let mut params = location_type("region");
            params.extend(filters(&[("instance-type", &[instance_type])]));
            let (status, body) = describe(&router, region, &params).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} {body}"
            );
            let reported = locations(&case, &body);
            assert_eq!(
                reported,
                owned(&[region]),
                "case {case:?}: expected the Region itself, got {reported:?}"
            );
        }
    }
}

/// A `LocationType` outside the modelled enum is refused with HTTP 400
/// `InvalidParameterValue`, in EC2's own sentence for that parameter — the value it could not
/// read and the location types it accepts — rather than answered as the Region, with an empty
/// list, or with the framework's model-constraint code over a clause that states the catalog.
///
/// The modelled `LocationType` enum (`smithy_query(query="shape",shape="LocationType")`)
/// is a constraint the request walk enforces before the handler runs, so the refusal here
/// is the boundary validator's, worded by this service; the handler keeps its own path for
/// the same case, in the same words, so no unknown value can ever read as the default
/// `region`.
///
/// The rows differ in how the value is wrong: a near-miss plural, a member-cased value, a
/// value from another API's vocabulary, the value the fixtures of this class carry, and the
/// empty string.
#[tokio::test]
async fn an_unknown_location_type_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    let cases: [(&str, &str); 5] = [
        ("plural near-miss", "availability-zones"),
        ("member-cased", "AvailabilityZone"),
        ("another vocabulary", "local-zone"),
        ("an abbreviation", "az"),
        ("empty", ""),
    ];
    // The location types the sentence offers: the modelled catalog, in the order AWS states
    // it (`ec2::ops::types::LOCATION_TYPE_VALUES`, generated from the model), so a
    // regenerated enum is covered without editing this row.
    let accepted = ec2::ops::types::LOCATION_TYPE_VALUES.join(", ");

    for (case, value) in cases {
        let (status, body) = describe(&router, "us-east-1", &location_type(value)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for LocationType {value:?}, got {status} {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "InvalidParameterValue",
            "case {case:?}: expected EC2's parameter-value code, got {code:?} in {body}"
        );
        let message = unescaped(&element(&body, "Message").unwrap_or_default());
        let expected = format!("Invalid value for location type: {value}. Must be one of [{accepted}]");
        assert_eq!(
            message, expected,
            "case {case:?}: expected EC2's sentence {expected:?}, got {message:?}"
        );
        assert!(
            element(&body, "instanceTypeOfferingSet").is_none(),
            "case {case:?}: a refused request reports no offerings, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2: Filters
// ---------------------------------------------------------------------------

/// `Filters` are ANDed with one another and ORed over each filter's values, with EC2's
/// `*` and `?` wildcards.
///
/// The rows differ in which documented filter is used, in how many values it carries, in
/// which wildcard narrows it, and in whether the filters select nothing. Every
/// expectation is computed from the modelled catalog, never written out by hand.
///
/// The LOCATIONS a row reports follow the per-zone offerings: a row narrowed to
/// current-generation types reports every zone of the Region ([`every_zone`]), while one
/// narrowed to a previous-generation family reports only the zones
/// [`zones_offering_previous_generation`] names, the Region's newest zone never having been
/// installed with a retired family.
#[tokio::test]
async fn filters_and_over_names_and_or_over_values() {
    let (router, _engine) = super::ec2_query::emulator();
    let region = "eu-west-1";
    let all_zones = every_zone(region);
    let previous_generation_zones = zones_offering_previous_generation(region);
    let catalog = ec2::ops::types::INSTANCE_TYPE_VALUES;

    let cases: [FilterCase; 7] = [
        (
            "one instance-type value",
            filters(&[("instance-type", &["m5.large"])]),
            owned(&["m5.large"]),
            all_zones.clone(),
        ),
        (
            "three instance-type values ORed",
            filters(&[("instance-type", &["m5.large", "t3.nano", "c6g.medium"])]),
            owned(&["m5.large", "t3.nano", "c6g.medium"]),
            all_zones.clone(),
        ),
        (
            "instance-type wildcard *",
            filters(&[("instance-type", &["m5d.*"])]),
            catalog
                .iter()
                .filter(|value| value.starts_with("m5d."))
                .map(|value| (*value).to_string())
                .collect(),
            all_zones.clone(),
        ),
        (
            // A previous-generation family (AWS's "Previous generation instances" page lists
            // `m2`) is offered in every zone of the Region but its newest.
            "instance-type wildcard * over a previous generation",
            filters(&[("instance-type", &["m2.*"])]),
            catalog
                .iter()
                .filter(|value| value.starts_with("m2."))
                .map(|value| (*value).to_string())
                .collect(),
            previous_generation_zones,
        ),
        (
            // `c?.large` matches a previous-generation family (`c3.large`) and current ones
            // (`c5.large`, `c6.large`…), so the zones it reports are the union: every zone.
            "instance-type wildcard ?",
            filters(&[("instance-type", &["c?.large"])]),
            catalog
                .iter()
                .filter(|value| {
                    value.len() == "c5.large".len()
                        && value.starts_with('c')
                        && value.ends_with(".large")
                })
                .map(|value| (*value).to_string())
                .collect(),
            all_zones.clone(),
        ),
        (
            "location ANDed with instance-type",
            filters(&[
                ("instance-type", &["m5.large", "t3.nano"]),
                ("location", &["eu-west-1b"]),
            ]),
            owned(&["m5.large", "t3.nano"]),
            owned(&["eu-west-1b"]),
        ),
        (
            "location that is no zone of the Region",
            filters(&[("location", &["us-east-1a"])]),
            BTreeSet::new(),
            BTreeSet::new(),
        ),
    ];

    for (case, filter_fields, expected_types, expected_locations) in cases {
        let mut params = location_type("availability-zone");
        params.extend(filter_fields);
        let (status, body) = describe(&router, region, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {body}"
        );
        assert_eq!(
            instance_types(case, &body),
            expected_types,
            "case {case:?}: expected {expected_types:?}, got {body}"
        );
        assert_eq!(
            locations(case, &body),
            expected_locations,
            "case {case:?}: expected locations {expected_locations:?}, got {body}"
        );
    }
}

/// A filter name this operation does not document is refused with `InvalidParameterValue`
/// naming it, rather than silently ignored.
///
/// The rows differ in how the name is wrong: a near-miss of a documented filter, a
/// member-cased name, a name from another describe, and no name at all. The two names the
/// operation DOES document
/// (`smithy_query(query="doc",shape="DescribeInstanceTypeOfferingsRequest",member="Filters")`)
/// are accepted in the same test.
#[tokio::test]
async fn an_unknown_filter_name_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    for name in ["instance-type", "location"] {
        let (status, body) = describe(
            &router,
            "us-east-1",
            &filters(&[(name, &["m5.large", "us-east-1"])]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {name:?}: a documented filter must be accepted, got {status} {body}"
        );
    }

    let cases: [(&str, &str); 4] = [
        ("plural near-miss", "instance-types"),
        ("member-cased", "InstanceType"),
        ("another describe's filter", "zone-name"),
        ("no name", ""),
    ];
    for (case, name) in cases {
        let (status, body) =
            describe(&router, "us-east-1", &filters(&[(name, &["m5.large"])])).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterValue",
            "case {case:?}: expected InvalidParameterValue, got {body}"
        );
        let message = unescaped(&element(&body, "Message").unwrap_or_default());
        assert!(
            message.contains(&format!("'{name}'")),
            "case {case:?}: the message must name the filter {name:?}, got {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 3: MaxResults / NextToken
// ---------------------------------------------------------------------------

/// A `NextToken` walk reports every matching offering exactly once, in pages of at most
/// `MaxResults`, and the last page carries no token.
///
/// The rows are page sizes spanning the modelled `DITOMaxResults` range 5..1000
/// (`smithy_query(query="shape",shape="DITOMaxResults")`): its lower bound, a size that
/// does not divide the result count, a size larger than the result count, and its upper
/// bound. The expectation is the un-paged answer to the same request, so paging is
/// asserted to change only the packaging.
#[tokio::test]
async fn a_next_token_walk_reports_every_offering_once() {
    let (router, _engine) = super::ec2_query::emulator();
    // `c5*` keeps the walk to a few dozen offerings per zone while still spanning three
    // locations, so a small page size means many pages.
    let narrowing = || {
        let mut params = location_type("availability-zone");
        params.extend(filters(&[("instance-type", &["c5*"])]));
        params
    };

    let (status, body) = describe(&router, "us-west-2", &narrowing()).await;
    assert_eq!(
        status, 200,
        "case unpaged: expected 200, got {status} {body}"
    );
    let unpaged = offerings("unpaged", &body);
    assert!(
        unpaged.len() > 20,
        "case unpaged: the walk needs several pages' worth of offerings, got {}",
        unpaged.len()
    );
    assert!(
        element(&body, "nextToken").is_none(),
        "case unpaged: fewer offerings than one page holds ends the walk, got {body}"
    );
    let expected: BTreeSet<Offering> = unpaged.iter().cloned().collect();
    assert_eq!(
        expected.len(),
        unpaged.len(),
        "case unpaged: an offering is reported once, got {unpaged:?}"
    );

    for page_size in [5usize, 7, 1000, unpaged.len() + 1] {
        let case = format!("MaxResults={page_size}");
        let (seen, pages) = walk(
            &router,
            "us-west-2",
            &case,
            &narrowing(),
            Some(page_size),
        )
        .await;
        assert_eq!(
            seen.len(),
            unpaged.len(),
            "case {case:?}: expected {} offerings over the walk, got {}",
            unpaged.len(),
            seen.len()
        );
        assert_eq!(
            seen.iter().cloned().collect::<BTreeSet<Offering>>(),
            expected,
            "case {case:?}: the walk must report exactly the un-paged offerings"
        );
        let expected_pages = unpaged.len().div_ceil(page_size);
        assert_eq!(
            pages, expected_pages,
            "case {case:?}: expected {expected_pages} pages for {} offerings, got {pages}",
            unpaged.len()
        );
    }
}

/// `MaxResults` outside the modelled 5..1000 range is refused, each published bound is
/// accepted, and the value one past each bound is not.
#[tokio::test]
async fn max_results_is_held_to_its_modelled_range() {
    let (router, _engine) = super::ec2_query::emulator();
    // (case, MaxResults, is it inside the modelled range)
    let cases: [(&str, &str, bool); 6] = [
        ("one below the minimum", "4", false),
        ("the minimum", "5", true),
        ("inside", "250", true),
        ("the maximum", "1000", true),
        ("one above the maximum", "1001", false),
        ("zero", "0", false),
    ];

    for (case, value, inside) in cases {
        let params = vec![("MaxResults".to_string(), value.to_string())];
        let (status, body) = describe(&router, "us-east-1", &params).await;
        if inside {
            assert_eq!(
                status, 200,
                "case {case:?}: MaxResults={value} is inside 5..1000, got {status} {body}"
            );
            let page = offerings(case, &body);
            let limit: usize = value.parse().expect("a numeric MaxResults");
            assert!(
                page.len() <= limit,
                "case {case:?}: a page holds at most {limit} offerings, got {}",
                page.len()
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: MaxResults={value} is outside 5..1000, got {status} {body}"
            );
            assert!(
                element(&body, "instanceTypeOfferingSet").is_none(),
                "case {case:?}: a refused request reports no offerings, got {body}"
            );
        }
    }
}

/// A `NextToken` this service did not mint is refused with this read's own recorded code —
/// `InvalidPaginationToken.Malformed`, with the sentence that names the member whose value would
/// not parse — rather than restarting the walk at the first offering.
///
/// The rows differ in how the token is wrong: not a token at all, hex that decodes to
/// something else, a cursor presented unencoded, and an empty one.
#[tokio::test]
async fn an_unknown_next_token_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();
    let cases: [(&str, &str); 4] = [
        ("not a token", "not-a-token"),
        ("hex of something else", "99999999"),
        ("an unencoded cursor", "us-east-1 m5.large"),
        ("empty", ""),
    ];

    for (case, token) in cases {
        let params = vec![("NextToken".to_string(), token.to_string())];
        let (status, body) = describe(&router, "us-east-1", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for NextToken {token:?}, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidPaginationToken.Malformed",
            "case {case:?}: expected InvalidPaginationToken.Malformed, got {body}"
        );
        assert_eq!(
            error_message(&body),
            "Unable to parse NextToken",
            "case {case:?}: expected the parse sentence, got {body}"
        );
        assert!(
            element(&body, "instanceTypeOfferingSet").is_none(),
            "case {case:?}: a refused request reports no offerings, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 4: DryRun
// ---------------------------------------------------------------------------

/// A `DryRun` request performs nothing and is answered 412 `DryRunOperation`, while the
/// same call without it answers the Region's offerings.
#[tokio::test]
async fn a_dry_run_is_refused_with_dry_run_operation() {
    let (router, _engine) = super::ec2_query::emulator();
    for case in ["DryRun alone", "DryRun beside a filter"] {
        let mut params = vec![("DryRun".to_string(), "true".to_string())];
        if case.contains("filter") {
            params.extend(filters(&[("instance-type", &["m5.large"])]));
        }
        let (status, body) = describe(&router, "us-east-1", &params).await;
        assert_eq!(
            status, 412,
            "case {case:?}: expected 412, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "DryRunOperation",
            "case {case:?}: expected DryRunOperation, got {body}"
        );
        assert!(
            element(&body, "instanceTypeOfferingSet").is_none(),
            "case {case:?}: a dry run reports no offerings, got {body}"
        );
    }

    // `DryRun=false` is not a dry run: the request is performed.
    let params = vec![("DryRun".to_string(), "false".to_string())];
    let (status, body) = describe(&router, "us-east-1", &params).await;
    assert_eq!(
        status, 200,
        "case \"DryRun=false\": expected 200, got {status} {body}"
    );
    assert!(
        !offerings("DryRun=false", &body).is_empty(),
        "case \"DryRun=false\": expected the Region's offerings, got {body}"
    );
}

// ---------------------------------------------------------------------------
// Rule 5: the describe is a read
// ---------------------------------------------------------------------------

/// Repeating the describe answers the same offerings: the call reports facts of a Region
/// and persists nothing, so no caller can see a later call differ.
///
/// The rows differ in what the repeated request asks for: the whole Region, one zone's
/// offerings, and one page of a walk — the last also pins that a token keeps its meaning
/// across calls.
#[tokio::test]
async fn repeating_the_describe_answers_the_same_offerings() {
    let (router, _engine) = super::ec2_query::emulator();
    let cases: [(&str, Vec<(String, String)>); 3] = [
        ("the whole Region", Vec::new()),
        ("one zone", {
            let mut params = location_type("availability-zone");
            params.extend(filters(&[("location", &["us-east-1c"])]));
            params
        }),
        ("one page", {
            let mut params = vec![("MaxResults".to_string(), "5".to_string())];
            params.extend(filters(&[("instance-type", &["m5*"])]));
            params
        }),
    ];

    for (case, params) in cases {
        let (first_status, first_body) = describe(&router, "us-east-1", &params).await;
        let (second_status, second_body) = describe(&router, "us-east-1", &params).await;
        assert_eq!(
            first_status, 200,
            "case {case:?}: expected 200, got {first_status} {first_body}"
        );
        assert_eq!(
            second_status, first_status,
            "case {case:?}: a repeat answers the same status, got {second_status}"
        );
        let first = offerings(case, &first_body);
        let second = offerings(case, &second_body);
        assert!(
            !first.is_empty(),
            "case {case:?}: expected offerings to compare, got {first_body}"
        );
        assert_eq!(
            first, second,
            "case {case:?}: a repeat answers the same offerings in the same order"
        );
        assert_eq!(
            element(&first_body, "nextToken"),
            element(&second_body, "nextToken"),
            "case {case:?}: a repeat answers the same token"
        );
    }
}
