// SPDX-License-Identifier: CC0-1.0

//! The identifiers this service PRINTS into a fixed-width hexadecimal field, driven over the
//! wire the service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST
//! whose body carries `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire
//! protocol").
//!
//! THE RULE: every identifier EC2 publishes is ALLOTTED out of its field's own space instead of
//! being the next value of a count written out with leading zeros, so no identifier it hands a
//! caller carries a run of `0`s as long as an account id — and therefore none of them contains
//! the account number the same responses carry. A count printed into a field wider than the
//! count is the opposite: it reads as a run of `0`s with one or two significant digits at its
//! end, which is not the form AWS hands out and which a consumer that rewrites account numbers
//! out of a response (a log scrubber, a support workflow) rewrites the identifier along with,
//! because the account number is then a prefix of the identifier rather than a value disjoint
//! from it.
//!
//! The rows span what the rule generalises over: the FIELD an identifier is printed into — the
//! long resource-id form (`<prefix>-` and 17 lowercase hexadecimal digits), a reservation id in
//! that same form but off a run of its own, the thirteen upper-case digits of a private hosted
//! zone id, and the fifteen-digit last group of a `ScheduledInstanceId` — and WHERE the
//! identifier comes from: a mint the store spends per call, and a published catalog whose ids
//! are derived from a place in it rather than stored.

use ec2::ops::types::ScheduledInstanceRecurrence;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ScheduledInstanceSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, emulator};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The Availability Zone of [`REGION`] every subnet and purchase of this suite sits in — the
/// Region's own first zone, which the service derives from the Region name.
const ZONE: &str = "us-east-1a";

/// How many identifiers of one family a row collects: enough that a count would show as a run of
/// consecutive values, and few enough to stay a fast test.
const MINTS: usize = 3;

/// One form field.
fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One call that has to succeed, answering its body.
async fn ec2_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with {body}"
    );
    body
}

/// One element a response has to carry.
fn required(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The longest run of `0` characters in `value`.
///
/// What tells an identifier allotted out of its space from a count printed into it: a count
/// carries everything above its significant digits as `0`s, so the run it leaves is as long as
/// the field it was printed into minus those digits.
fn longest_zero_run(value: &str) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for character in value.chars() {
        if character == '0' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    longest
}

/// One family of identifiers the service published, as the rule is asserted over it.
struct Family {
    /// What the row is, for the assertion messages.
    case: &'static str,
    /// The text every identifier of the family begins with.
    prefix: &'static str,
    /// The identifiers themselves, in the order the service published them.
    ids: Vec<String>,
}

/// Assert the rule over one family.
fn assert_carries_no_account_number(family: &Family) {
    let Family { case, prefix, ids } = family;
    let account = ::engine::emulator_account_id();
    assert!(
        ids.len() >= 2,
        "case {case:?}: expected at least two identifiers to compare, got {ids:?}"
    );
    for (position, id) in ids.iter().enumerate() {
        assert!(
            id.starts_with(prefix),
            "case {case:?} id {position}: expected an identifier under {prefix:?}, got {id:?}"
        );
        // The defect itself: an account id is a twelve-digit number, so an identifier that
        // contains it is one a caller masking the account out of a response cannot read back.
        assert!(
            !id.contains(account),
            "case {case:?} id {position}: expected an identifier that does not contain the \
             account number {account:?}, got {id:?}"
        );
        // And the general form of it, independent of which account this emulator serves: a
        // printed count leaves a run of `0`s at least as long as an account id is.
        assert!(
            longest_zero_run(id) < account.len(),
            "case {case:?} id {position}: expected an allotted identifier rather than a count \
             printed with leading zeros, got {id:?} with a run of {run} zeros",
            run = longest_zero_run(id)
        );
        assert_eq!(
            ids.iter().filter(|other| *other == id).count(),
            1,
            "case {case:?} id {position}: expected {id:?} to be published once, got {ids:?}"
        );
    }
}

/// The reservation ids and instance ids of [`MINTS`] launches, as two families.
async fn launched(router: &MultiServiceRouter) -> (Vec<String>, Vec<String>) {
    // The image the store's own catalog answers for, as the instance-lifecycle suite's launches
    // name it.
    const AMI: &str = "ami-0123456789abcdef0";
    let mut reservations = Vec::new();
    let mut instances = Vec::new();
    for nth in 0..MINTS {
        let case = "a launch";
        let body = ec2_ok(
            router,
            case,
            "RunInstances",
            &[
                p("ImageId", AMI),
                p("MinCount", "1"),
                p("MaxCount", "1"),
                p("InstanceType", "t3.micro"),
            ],
        )
        .await;
        let case = format!("{case} ({nth})");
        reservations.push(required(&case, &body, "reservationId"));
        instances.push(required(&case, &body, "instanceId"));
    }
    (reservations, instances)
}

/// The private hosted zone ids the interface endpoints of [`MINTS`] services are published with.
async fn hosted_zones(router: &MultiServiceRouter) -> Vec<String> {
    // Three labels of the Region's endpoint-service catalog, which the service reports through
    // `DescribeVpcEndpointServices` and holds in
    // `ec2::state::endpoint_services_in_region`; each is published for interface
    // endpoints only, so each create stands up an endpoint network interface and a private
    // hosted zone of its own.
    const SERVICES: [&str; MINTS] = ["logs", "kms", "lambda"];
    let case = "the VPC the endpoints are created in";
    let body = ec2_ok(router, case, "CreateVpc", &[p("CidrBlock", "10.80.0.0/16")]).await;
    let vpc_id = required(case, &body, "vpcId");
    // An interface endpoint enables private DNS by default, and a private hosted zone needs the
    // VPC to answer DNS hostnames.
    ec2_ok(
        router,
        "the VPC answers DNS hostnames",
        "ModifyVpcAttribute",
        &[
            p("VpcId", &vpc_id),
            p("EnableDnsHostnames.Value", "true"),
        ],
    )
    .await;
    let case = "the subnet the endpoint interfaces sit in";
    let body = ec2_ok(
        router,
        case,
        "CreateSubnet",
        &[
            p("VpcId", &vpc_id),
            p("CidrBlock", "10.80.1.0/24"),
            p("AvailabilityZone", ZONE),
        ],
    )
    .await;
    let subnet_id = required(case, &body, "subnetId");

    let mut zones: Vec<String> = Vec::new();
    for label in SERVICES {
        let case = "an interface endpoint";
        let body = ec2_ok(
            router,
            case,
            "CreateVpcEndpoint",
            &[
                p("VpcId", &vpc_id),
                p("ServiceName", &format!("com.amazonaws.{REGION}.{label}")),
                p("VpcEndpointType", "Interface"),
                p("SubnetId.1", &subnet_id),
            ],
        )
        .await;
        // A name whose private hosted zone does not exist yet is reported under the published
        // sentinel rather than under a zone id, so those entries carry no minted identifier.
        let published = elements(&body, "hostedZoneId")
            .into_iter()
            .find(|zone| zone != ec2::state::HOSTED_ZONE_ID_PENDING)
            .unwrap_or_else(|| panic!("case {case:?} ({label}): no minted hostedZoneId in {body}"));
        zones.push(published);
    }
    zones
}

/// The `ScheduledInstanceId`s of [`MINTS`] purchases, read back through the describe that
/// reports them.
///
/// `PurchaseScheduledInstances` is still a scaffold under its own issue, so the purchases are
/// written through the store's own writer, the way the Scheduled Instances suite seeds an
/// inventory.
async fn scheduled_instances(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
) -> Vec<String> {
    let now = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_secs()).unwrap_or_default())
        .unwrap_or_default();
    {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        for nth in 0..MINTS {
            guard
                .insert_scheduled_instance(ScheduledInstanceSpec {
                    availability_zone: ZONE.to_string(),
                    platform: "Linux/UNIX".to_string(),
                    instance_type: "c4.large".to_string(),
                    network_platform: "EC2-VPC".to_string(),
                    instance_count: 1,
                    hourly_price: "0.080".to_string(),
                    slot_duration_in_hours: 4,
                    recurrence: ScheduledInstanceRecurrence {
                        frequency: Some("Daily".to_string()),
                        interval: None,
                        occurrence_day_set: None,
                        occurrence_relative_to_end: Some(false),
                        occurrence_unit: None,
                    },
                    term_start_secs: now,
                    purchased_at_secs: now,
                })
                .unwrap_or_else(|| panic!("purchase {nth}: the store holds far fewer than its ceiling"));
        }
    }
    let body = ec2_ok(router, "the stored purchases", "DescribeScheduledInstances", &[]).await;
    elements(&body, "scheduledInstanceId")
}

/// RULE: no identifier this service publishes contains the account number the same responses
/// carry, because each one is allotted out of its field's space rather than printed as a count.
#[tokio::test]
async fn published_identifiers_carry_no_account_number() {
    let (router, engine) = emulator();

    let mut vpc_ids: Vec<String> = Vec::new();
    for nth in 0..MINTS {
        let case = "a created VPC";
        let body = ec2_ok(
            &router,
            case,
            "CreateVpc",
            &[p("CidrBlock", &format!("10.{}.0.0/16", 90 + nth))],
        )
        .await;
        vpc_ids.push(required(case, &body, "vpcId"));
    }

    let (reservation_ids, instance_ids) = launched(&router).await;
    let zone_ids = hosted_zones(&router).await;
    let offering_ids = elements(
        &ec2_ok(
            &router,
            "the published Dedicated Host reservation offerings",
            "DescribeHostReservationOfferings",
            &[],
        )
        .await,
        "offeringId",
    );
    let scheduled_ids = scheduled_instances(&router, &engine).await;

    let families = [
        Family {
            case: "the ids of created VPCs",
            prefix: "vpc-",
            ids: vpc_ids,
        },
        Family {
            case: "the reservation ids of launches",
            prefix: "r-",
            ids: reservation_ids,
        },
        Family {
            case: "the instance ids of launches",
            prefix: "i-",
            ids: instance_ids,
        },
        Family {
            case: "the private hosted zone ids of interface endpoints",
            prefix: "Z",
            ids: zone_ids,
        },
        Family {
            case: "the ids of the published host reservation offerings",
            prefix: "hro-",
            ids: offering_ids,
        },
        Family {
            case: "the ids of stored Scheduled Instance purchases",
            prefix: "sci-",
            ids: scheduled_ids,
        },
    ];
    for family in &families {
        assert_carries_no_account_number(family);
    }
}
