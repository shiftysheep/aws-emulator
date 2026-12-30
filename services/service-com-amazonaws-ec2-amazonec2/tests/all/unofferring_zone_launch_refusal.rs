// SPDX-License-Identifier: CC0-1.0

//! The per-Availability-Zone offerings boundary, driven over the wire this service speaks
//! (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML; README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! The rule under test: which instance types an Availability Zone offers is a fact of the
//! hardware installed in THAT zone, so the zones of one Region need not agree — a zone can be
//! listed by `DescribeAvailabilityZones` and still be reported by
//! `DescribeInstanceTypeOfferings(LocationType='availability-zone')` as offering a given type
//! in none of its locations. A subnet in such a zone is a legal subnet; only the LAUNCH is
//! refused, with HTTP 400 `Unsupported` and the sentence that names the type, the zone and
//! the zones that do offer it, and nothing is launched. A launch into a zone that does offer
//! the type is served and reads back from that zone.
//!
//! The rows span the class the rule generalises over: both published boundaries (a family AWS
//! retired before it built the Region's newest zone, and the Nitro hardware a zone AWS has
//! stopped extending never got), both sides of each boundary, a Region that publishes a
//! reduced zone and one that does not, Graviton beside x86, and both members a launch names a
//! zone through — the subnet it is placed in and `Placement.AvailabilityZone`.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements, error_code, error_message, filters};

/// The image every launch here names. Which image an instance came from has no bearing on
/// which zones offer its instance type.
const AMI: &str = "ami-0123456789abcdef0";

/// One form field.
fn param(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One call that must be served, as its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action} in {region}, got {status} with body \
         {body}"
    );
    body
}

/// The Availability Zone NAMES `region` lists, as `DescribeAvailabilityZones` reports them.
async fn listed_zones(router: &MultiServiceRouter, case: &str, region: &str) -> Vec<String> {
    let body = ok(router, case, region, "DescribeAvailabilityZones", &[]).await;
    elements(&body, "zoneName")
}

/// The Availability Zone NAMES that offer `instance_type`, as
/// `DescribeInstanceTypeOfferings(LocationType='availability-zone')` reports them.
async fn offering_zones(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    instance_type: &str,
) -> Vec<String> {
    let mut params = vec![param("LocationType", "availability-zone")];
    params.extend(filters(&[("instance-type", &[instance_type])]));
    let body = ok(
        router,
        case,
        region,
        "DescribeInstanceTypeOfferings",
        &params,
    )
    .await;
    elements(&body, "location")
}

/// A subnet of a new VPC, in `zone`, whose addresses are taken from `block` (the third octet
/// of a `10.<block>.0.0/16` network), as its subnet id.
async fn subnet_in_zone(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    zone: &str,
    block: u8,
) -> String {
    let body = ok(
        router,
        case,
        region,
        "CreateVpc",
        &[param("CidrBlock", &format!("10.{block}.0.0/16"))],
    )
    .await;
    let vpc_id = elements(&body, "vpcId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc reported no vpcId"));
    let body = ok(
        router,
        case,
        region,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", &format!("10.{block}.1.0/24")),
            param("AvailabilityZone", zone),
        ],
    )
    .await;
    elements(&body, "subnetId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet reported no subnetId"))
}

/// Every instance the account holds in `region`, by id.
async fn instance_ids(router: &MultiServiceRouter, case: &str, region: &str) -> Vec<String> {
    let body = ok(router, case, region, "DescribeInstances", &[]).await;
    elements(&body, "instanceId")
}

/// One row of the offerings table: the case, the Region, the instance type, whether EVERY
/// zone the Region lists offers it, and whether the type runs the x86_64 image the launch legs
/// name (an arm64-only type is covered by the offerings read alone, the AMI's architecture not
/// being this suite's subject).
type OfferingRow = (&'static str, &'static str, &'static str, bool, bool);

/// The rows every test here is driven over.
///
/// `us-east-1` is a Region that publishes a zone AWS has stopped extending, `eu-west-1` one
/// whose zones all have the current hardware; the types span the burstable, general purpose,
/// compute optimized and Graviton families, the Xen hypervisor and the Nitro System, and both
/// sides of AWS's "Previous generation instances" list.
const ROWS: [OfferingRow; 7] = [
    (
        "a Nitro burstable type",
        "us-east-1",
        "t3.micro",
        false,
        true,
    ),
    (
        "a Nitro general purpose type",
        "us-east-1",
        "m6i.large",
        false,
        true,
    ),
    (
        "a Graviton compute type",
        "us-east-1",
        "c7g.medium",
        false,
        false,
    ),
    (
        "a retired general purpose family",
        "us-east-1",
        "m1.small",
        false,
        true,
    ),
    (
        "a Xen current generation",
        "us-east-1",
        "t2.micro",
        true,
        true,
    ),
    (
        "a Nitro type where every zone has it",
        "eu-west-1",
        "t3.micro",
        true,
        true,
    ),
    (
        "a Xen type where every zone has it",
        "eu-west-1",
        "t2.micro",
        true,
        true,
    ),
];

/// An instance type is offered in the zones whose hardware has it, which can be a PROPER
/// subset of the zones the Region lists — so the offerings boundary a capacity-aware client
/// reads really exists, and the two reads legitimately disagree.
#[tokio::test]
async fn an_instance_type_is_offered_in_a_subset_of_the_listed_zones() {
    let (router, _engine) = super::ec2_query::emulator();

    for (row, region, instance_type, everywhere, _) in ROWS {
        let case = format!("{row}: {instance_type} in {region}");
        let listed: BTreeSet<String> = listed_zones(&router, &case, region)
            .await
            .into_iter()
            .collect();
        let offered: BTreeSet<String> = offering_zones(&router, &case, region, instance_type)
            .await
            .into_iter()
            .collect();
        assert!(
            !offered.is_empty(),
            "case {case:?}: a type the Region is offered has at least one zone, got {offered:?}"
        );
        assert!(
            offered.is_subset(&listed),
            "case {case:?}: every offering is in a zone the Region lists, got {offered:?} \
             against {listed:?}"
        );
        if everywhere {
            assert_eq!(
                offered, listed,
                "case {case:?}: every listed zone has this type's hardware, got {offered:?}"
            );
        } else {
            assert!(
                offered.len() < listed.len(),
                "case {case:?}: expected a proper subset of the listed zones {listed:?}, got \
                 {offered:?}"
            );
        }
    }
}

/// A launch into a zone that offers no such type is refused HTTP 400 `Unsupported`, naming
/// the type, the zone and the zones that do offer it, and leaves no instance behind — whether
/// the request named the zone through its subnet or through `Placement.AvailabilityZone`.
#[tokio::test]
async fn a_launch_into_an_unofferring_zone_is_refused_unsupported() {
    let (router, _engine) = super::ec2_query::emulator();
    let mut block = 10u8;

    for (row, region, instance_type, everywhere, _) in ROWS {
        if everywhere {
            continue;
        }
        let case = format!("{row}: {instance_type} in {region}");
        let listed = listed_zones(&router, &case, region).await;
        let offered = offering_zones(&router, &case, region, instance_type).await;
        for zone in listed.iter().filter(|zone| !offered.contains(zone)) {
            let expected_message = format!(
                "Your requested instance type ({instance_type}) is not supported in your \
                 requested Availability Zone ({zone}). Please retry your request by not \
                 specifying an Availability Zone or choosing {}.",
                offered.join(", ")
            );
            block += 1;
            let subnet_id = subnet_in_zone(&router, &case, region, zone, block).await;
            let forms: [(&str, Vec<(String, String)>); 2] = [
                ("subnet", vec![param("SubnetId", &subnet_id)]),
                (
                    "placement",
                    vec![param("Placement.AvailabilityZone", zone)],
                ),
            ];
            for (form, placed) in forms {
                let case = format!("{case} into {zone} by {form}");
                let mut params = vec![
                    param("ImageId", AMI),
                    param("MinCount", "1"),
                    param("MaxCount", "1"),
                    param("InstanceType", instance_type),
                ];
                params.extend(placed);
                let (status, body) = call(&router, region, "RunInstances", &params).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: a zone that does not offer the type refuses the launch, got \
                     {status} with body {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "Unsupported",
                    "case {case:?}: expected the Unsupported code, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    expected_message,
                    "case {case:?}: expected the refusal to state the rule, got {body}"
                );
            }
        }
        assert!(
            instance_ids(&router, &case, region).await.is_empty(),
            "case {case:?}: a refused launch leaves no instance behind"
        );
    }
}

/// The same launch into a zone that DOES offer the type is served, and the instance reads
/// back from that zone with that type — the offerings a client enumerates and the launch it
/// then makes answer from one fact.
#[tokio::test]
async fn a_launch_into_an_offering_zone_is_served_and_reads_back() {
    let (router, _engine) = super::ec2_query::emulator();
    let mut block = 100u8;

    for (row, region, instance_type, _, x86_image) in ROWS {
        // An arm64-only type cannot run the x86_64 image the launch legs name, so it is
        // covered by the offerings read alone.
        if !x86_image {
            continue;
        }
        let case = format!("{row}: {instance_type} in {region}");
        let offered = offering_zones(&router, &case, region, instance_type).await;
        let zone = offered
            .last()
            .unwrap_or_else(|| panic!("case {case:?}: no zone offers {instance_type}"))
            .clone();
        block += 1;
        let subnet_id = subnet_in_zone(&router, &case, region, &zone, block).await;
        let launched = ok(
            &router,
            &case,
            region,
            "RunInstances",
            &[
                param("ImageId", AMI),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("InstanceType", instance_type),
                param("SubnetId", &subnet_id),
            ],
        )
        .await;
        let instance_id = elements(&launched, "instanceId")
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the launch reported no instanceId"));
        let described = ok(
            &router,
            &case,
            region,
            "DescribeInstances",
            &[param("InstanceId.1", &instance_id)],
        )
        .await;
        assert!(
            elements(&described, "availabilityZone").contains(&zone),
            "case {case:?}: the instance must read back from {zone}, got {described}"
        );
        assert!(
            elements(&described, "instanceType").contains(&instance_type.to_string()),
            "case {case:?}: the instance must read back as {instance_type}, got {described}"
        );
    }
}
