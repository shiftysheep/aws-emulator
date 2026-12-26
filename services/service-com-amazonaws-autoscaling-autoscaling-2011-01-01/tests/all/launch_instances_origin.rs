// SPDX-License-Identifier: CC0-1.0

//! WHERE a `LaunchInstances` answer reports each collection of instances as having come from.
//!
//! THE RULE: every collection a successful launch reports names the place the instances in it
//! came into the group FROM — `Origin` — and that place is read off each instance's own
//! record, never assumed: Amazon EC2 for capacity Amazon EC2 provided, and the group's own
//! warm pool for an instance the group had already prepared there. Those are the ends this
//! service names an instance's move between (the same places its instance lifecycle events
//! report as `detail.Origin`), so a collection and the event of the same move cannot
//! disagree, and instances that came from different places are reported as different
//! collections the way instances bought on different markets are.
//!
//! The rows span what the rule generalises over: how much capacity the launch asks for, how
//! the request states its placement (by subnet, by Availability Zone, by Availability Zone
//! id), whether the group buys its capacity outright or under a mixed instances policy that
//! splits one launch over two markets (so one answer carries two collections), and whether
//! the group keeps a warm pool at all. Every row derives the origin it expects for each
//! reported instance id from the state that owns the answer — the ids the group's warm pool
//! had PREPARED before the launch — rather than from a constant, and cross-checks that the
//! ids a collection reports as having come from Amazon EC2 are instances Amazon EC2 holds.

use std::time::Instant;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{
    borrowed, create_launch_template, ec2_query, element_body, emulator, p, query, seed_subnets,
    tag_value, tag_values, CONDITION_DEADLINE, LOOK_AGAIN_AT_THE_GROUP, REGION,
};

/// The launch template every group here launches from.
const TEMPLATE: &str = "lt-launch-origin";

/// The two places an instance can come INTO an Auto Scaling group from, as this service names
/// them on the wire: Amazon EC2 itself, and the group's own warm pool. Written out here
/// rather than read from a constant of the crate under test.
const ORIGIN_EC2: &str = "EC2";
const ORIGIN_WARM_POOL: &str = "WarmPool";

/// One collection as a client reads it off the answer: where it says its instances came from,
/// and the ids in it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedCollection {
    origin: String,
    instance_ids: Vec<String>,
}

/// The collections one `LaunchInstances` answer reports, in the order it reports them.
///
/// Read member by member rather than as whole blocks: a collection NESTS a list of its own
/// (`InstanceIds`), so each member of the answer is read across the answer in document order
/// and the two lists are paired by position — which is the order the service reports them in.
/// A collection that reports no origin at all leaves the two lists of different lengths,
/// which is what the first assertion here is about.
fn reported_collections(case: &str, body: &str) -> Vec<ReportedCollection> {
    let instances = element_body(body, "Instances").unwrap_or_default();
    let origins = tag_values(instances, "Origin");
    let groups: Vec<Vec<String>> = tag_values(instances, "InstanceIds")
        .iter()
        .map(|ids| tag_values(ids, "member"))
        .collect();
    assert_eq!(
        origins.len(),
        groups.len(),
        "case {case:?}: every collection must report where its instances came from, got \
         {origins:?} for {groups:?}"
    );
    origins
        .into_iter()
        .zip(groups)
        .map(|(origin, instance_ids)| ReportedCollection {
            origin,
            instance_ids,
        })
        .collect()
}

/// Whether Amazon EC2 holds `instance_id` — the service that owns the capacity a collection
/// reporting [`ORIGIN_EC2`] says it came from.
async fn ec2_holds(router: &MultiServiceRouter, case: &str, instance_id: &str) -> bool {
    let (status, body) = ec2_query(
        router,
        "DescribeInstances",
        &[p("InstanceId.1", instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances for {instance_id} expected 200, got {status}: {body}"
    );
    tag_value(&body, "instanceId") == instance_id
}

/// How a row states the placement its launch asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// By subnet id (`SubnetIds`).
    Subnet,
    /// By Availability Zone name (`AvailabilityZones`).
    Zone,
    /// By Availability Zone id (`AvailabilityZoneIds`).
    ZoneId,
}

/// One row of the table: how the group buys its capacity, how the launch states where to
/// place the instances, how much capacity it asks for, how many collections the answer must
/// carry, and whether the group keeps a warm pool.
struct Row {
    case: &'static str,
    /// The `InstancesDistribution` members the group's mixed instances policy states, or
    /// `None` for a group that launches from its own launch template.
    distribution: Option<&'static [(&'static str, &'static str)]>,
    placement: Placement,
    capacity: i32,
    collections: usize,
    /// `MaxGroupPreparedCapacity` of a warm pool put on the group before the launch, for a
    /// row that keeps one.
    warm_pool_capacity: Option<i32>,
}

const ROWS: &[Row] = &[
    Row {
        case: "one unit placed by subnet",
        distribution: None,
        placement: Placement::Subnet,
        capacity: 1,
        collections: 1,
        warm_pool_capacity: None,
    },
    Row {
        case: "three units placed by subnet, reported as one collection",
        distribution: None,
        placement: Placement::Subnet,
        capacity: 3,
        collections: 1,
        warm_pool_capacity: None,
    },
    Row {
        case: "two units placed by Availability Zone",
        distribution: None,
        placement: Placement::Zone,
        capacity: 2,
        collections: 1,
        warm_pool_capacity: None,
    },
    Row {
        case: "one unit placed by Availability Zone id",
        distribution: None,
        placement: Placement::ZoneId,
        capacity: 1,
        collections: 1,
        warm_pool_capacity: None,
    },
    Row {
        case: "a launch split over two markets, reported as two collections",
        distribution: Some(&[
            ("OnDemandBaseCapacity", "1"),
            ("OnDemandPercentageAboveBaseCapacity", "0"),
        ]),
        placement: Placement::Subnet,
        capacity: 2,
        collections: 2,
        warm_pool_capacity: None,
    },
    Row {
        case: "a group that keeps a warm pool beside the launch",
        distribution: None,
        placement: Placement::Subnet,
        capacity: 1,
        collections: 1,
        warm_pool_capacity: Some(3),
    },
];

/// RULE: every collection reports where its instances came from, and the place it names is
/// the one the account's own state says they came from.
#[tokio::test]
async fn every_launched_collection_reports_where_its_instances_came_from() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One engine per row, so the instances and the warm pool a row reads are its own.
        let (router, engine) = emulator();
        let subnets = seed_subnets(&engine, 1);
        create_launch_template(&router, TEMPLATE).await;

        let name = format!("asg-launch-origin-{index}");
        let mut create = vec![
            p("AutoScalingGroupName", name.clone()),
            p("MinSize", "0"),
            p("MaxSize", "10"),
            p("DesiredCapacity", "0"),
            p("VPCZoneIdentifier", subnets[0].id.clone()),
        ];
        match row.distribution {
            Some(members) => {
                create.push(p(
                    "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.\
                     LaunchTemplateName",
                    TEMPLATE,
                ));
                for (member, value) in members {
                    create.push(p(
                        &format!("MixedInstancesPolicy.InstancesDistribution.{member}"),
                        *value,
                    ));
                }
            }
            None => create.push(p("LaunchTemplate.LaunchTemplateName", TEMPLATE)),
        }
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&create)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
        );

        // The ids the group's warm pool has PREPARED before the launch: an id the launch
        // reports that the pool held came out of that pool, and every other one came from
        // Amazon EC2. Read from the state that owns them rather than assumed.
        let prepared = match row.warm_pool_capacity {
            Some(capacity) => {
                let (status, body) = query(
                    &router,
                    "PutWarmPool",
                    &[
                        ("AutoScalingGroupName", name.as_str()),
                        ("MaxGroupPreparedCapacity", capacity.to_string().as_str()),
                    ],
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: PutWarmPool expected 200, got {status}: {body}"
                );
                prepared_instances(&router, case, &name, usize::try_from(capacity).unwrap_or(0))
                    .await
            }
            None => Vec::new(),
        };

        let mut launch = vec![
            p("AutoScalingGroupName", name.clone()),
            p("RequestedCapacity", row.capacity.to_string()),
            p("ClientToken", format!("launch-origin-{index}")),
        ];
        match row.placement {
            Placement::Subnet => launch.push(p("SubnetIds.member.1", subnets[0].id.clone())),
            Placement::Zone => {
                launch.push(p("AvailabilityZones.member.1", subnets[0].zone.clone()));
            }
            // The zone's id is the one Amazon EC2's own catalog pairs with its name, so the
            // two spellings name one zone.
            Placement::ZoneId => launch.push(p("AvailabilityZoneIds.member.1", zone_id_of(case, &subnets[0].zone))),
        }
        let (status, body) = query(&router, "LaunchInstances", &borrowed(&launch)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: LaunchInstances expected 200, got {status}: {body}"
        );

        let collections = reported_collections(case, &body);
        assert_eq!(
            collections.len(),
            row.collections,
            "case {case:?}: expected {} collection(s), got {collections:?} in {body}",
            row.collections
        );
        let launched: usize = collections
            .iter()
            .map(|collection| collection.instance_ids.len())
            .sum();
        assert_eq!(
            launched,
            usize::try_from(row.capacity).expect("a small capacity"),
            "case {case:?}: expected every unit asked for to be reported in a collection, got \
             {collections:?}"
        );

        for collection in &collections {
            // The place the state says the instances of this collection came from: the pool's
            // own, for an id it had prepared, and Amazon EC2 for one it had not.
            let expected: Vec<&str> = collection
                .instance_ids
                .iter()
                .map(|id| {
                    if prepared.contains(id) {
                        ORIGIN_WARM_POOL
                    } else {
                        ORIGIN_EC2
                    }
                })
                .collect();
            let first = expected.first().copied();
            assert!(
                expected.iter().all(|place| Some(*place) == first),
                "case {case:?}: instances from different places must be reported as different \
                 collections, got {collection:?} against the prepared pool {prepared:?}"
            );
            assert_eq!(
                Some(collection.origin.as_str()),
                first,
                "case {case:?}: expected the collection to report the place its instances came \
                 from, got {collection:?} against the prepared pool {prepared:?} in {body}"
            );
            // And an id reported as Amazon EC2 capacity is an instance Amazon EC2 holds.
            if collection.origin == ORIGIN_EC2 {
                for instance_id in &collection.instance_ids {
                    assert!(
                        ec2_holds(&router, case, instance_id).await,
                        "case {case:?}: {instance_id} is reported as having come from Amazon \
                         EC2, so Amazon EC2 must hold it"
                    );
                }
            }
        }

        // A repeat of the client token answers the launch it already made, so it reports the
        // same origins: one launch, one answer.
        let (status, repeat) = query(&router, "LaunchInstances", &borrowed(&launch)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the repeat of the client token expected 200, got {status}: {repeat}"
        );
        assert_eq!(
            reported_collections(case, &repeat),
            collections,
            "case {case:?}: the repeat of a client token must answer the launch it already \
             made, got {repeat}"
        );
    }
}

/// The id Amazon EC2's own catalog pairs with the zone `zone_name` of [`REGION`] — never
/// written out here, so a zone name and its id are the pair that service holds.
fn zone_id_of(case: &str, zone_name: &str) -> String {
    ec2::availability_zones_in_region(REGION)
        .into_iter()
        .find(|zone| zone.zone_name == zone_name)
        .map(|zone| zone.zone_id)
        .unwrap_or_else(|| panic!("case {case:?}: {REGION} must hold the zone {zone_name}"))
}

/// Read `group`'s warm pool until it holds `wanted` prepared instances, or a generous
/// deadline passes — the CONDITION, never a fixed wait. Answers the ids it last reported.
async fn prepared_instances(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + CONDITION_DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeWarmPool",
            &[("AutoScalingGroupName", group)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeWarmPool expected 200, got {status}: {body}"
        );
        let ids = tag_values(&body, "InstanceId");
        if ids.len() >= wanted || Instant::now() >= deadline {
            assert_eq!(
                ids.len(),
                wanted,
                "case {case:?}: expected the pool to prepare {wanted} instance(s), got {ids:?}"
            );
            return ids;
        }
        tokio::time::sleep(LOOK_AGAIN_AT_THE_GROUP).await;
    }
}
