// SPDX-License-Identifier: CC0-1.0

//! The `TargetCapacitySpecification` a fleet reads back, driven over the wire the service
//! actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`] harness.
//!
//! RULE: a fleet reports the size it was ASKED for — the total, the On-Demand and Spot parts
//! (0 for a part the request assigned none of) and the capacity type that fills the rest — and
//! it reports a target capacity UNIT only when the request named one: "you can specify this
//! parameter only when using attributed-based instance type selection"
//! (`smithy_query(query="doc",shape="TargetCapacitySpecificationRequest",member="TargetCapacityUnitType")`),
//! so a fleet whose capacity is the plain number of instances has no unit of its own and a read
//! of it reports none rather than a value nobody asked for.
//!
//! The rows span what the rule generalises over: which members the request carries (the total
//! alone, the total with a capacity type, the total split into parts, the total with a unit),
//! which capacity type fills the rest, and whether the fleet asks for capacity at all — and one
//! further row modifies a fleet's size, which must leave the members the modification does not
//! name exactly as the create left them.

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, FLEET_TYPE_MAINTAIN};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, emulator, indexed};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `TargetCapacitySpecification.<member>` parameter.
fn capacity(member: &str, value: impl Into<String>) -> (String, String) {
    p(&format!("TargetCapacitySpecification.{member}"), value)
}

/// An AMI of the published catalog a fresh account can already see, read out of the service's
/// OWN state so the suite cannot invent an id.
fn image_id() -> String {
    Ec2State::default()
        .images
        .keys()
        .next()
        .cloned()
        .expect("a fresh account must publish at least one image")
}

async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
    body
}

/// One launch template every fleet of this suite places from.
async fn launch_template(router: &MultiServiceRouter) -> String {
    element(
        &ok(
            router,
            "the suite's own launch template",
            "CreateLaunchTemplate",
            &[
                p("LaunchTemplateName", "fleet-target-capacity"),
                p("LaunchTemplateData.ImageId", image_id()),
                p("LaunchTemplateData.InstanceType", "t3.micro"),
            ],
        )
        .await,
        "launchTemplateId",
    )
    .expect("CreateLaunchTemplate reports the template it created")
}

/// One row: the capacity members the create carries, and the capacity the fleet must read back.
struct Row {
    case: &'static str,
    /// `(member, value)` of the request's `TargetCapacitySpecification`.
    asked: &'static [(&'static str, &'static str)],
    /// The totals the read must report, in document order: total, On-Demand, Spot.
    totals: (&'static str, &'static str, &'static str),
    /// The capacity type that fills the units no member assigned.
    default_type: &'static str,
    /// The unit the read must report, or `None` where the fleet has none of its own.
    unit: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the total alone, asking for no capacity at all",
        asked: &[("TotalTargetCapacity", "0")],
        totals: ("0", "0", "0"),
        // "The default target capacity type" a fleet that named none is filled by.
        default_type: "spot",
        unit: None,
    },
    Row {
        case: "no capacity, filled by On-Demand",
        asked: &[
            ("TotalTargetCapacity", "0"),
            ("DefaultTargetCapacityType", "on-demand"),
        ],
        totals: ("0", "0", "0"),
        default_type: "on-demand",
        unit: None,
    },
    Row {
        case: "a total split into an On-Demand part",
        asked: &[
            ("TotalTargetCapacity", "2"),
            ("OnDemandTargetCapacity", "2"),
            ("DefaultTargetCapacityType", "on-demand"),
        ],
        totals: ("2", "2", "0"),
        default_type: "on-demand",
        unit: None,
    },
    Row {
        case: "a total split into a Spot part",
        asked: &[
            ("TotalTargetCapacity", "2"),
            ("SpotTargetCapacity", "1"),
            ("DefaultTargetCapacityType", "spot"),
        ],
        totals: ("2", "0", "1"),
        default_type: "spot",
        unit: None,
    },
    Row {
        case: "a total measured in a unit the request names",
        asked: &[
            ("TotalTargetCapacity", "1"),
            ("DefaultTargetCapacityType", "on-demand"),
            ("TargetCapacityUnitType", "units"),
        ],
        totals: ("1", "0", "0"),
        default_type: "on-demand",
        unit: Some("units"),
    },
];

/// The capacity members `DescribeFleets` reports for one fleet.
async fn reported_capacity(
    router: &MultiServiceRouter,
    case: &str,
    fleet_id: &str,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let body = ok(
        router,
        case,
        "DescribeFleets",
        &indexed("FleetId", &[fleet_id]),
    )
    .await;
    (
        element(&body, "totalTargetCapacity"),
        element(&body, "onDemandTargetCapacity"),
        element(&body, "spotTargetCapacity"),
        element(&body, "defaultTargetCapacityType"),
        element(&body, "targetCapacityUnitType"),
    )
}

/// Create one fleet with `asked` and answer its `FleetId`.
async fn create_fleet(
    router: &MultiServiceRouter,
    case: &str,
    template_id: &str,
    asked: &[(&str, &str)],
) -> String {
    let mut params = vec![
        p(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
            template_id,
        ),
        // "You must specify a value, otherwise the request fails"
        // (`FleetLaunchTemplateSpecificationRequest$Version`).
        p(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
            "$Default",
        ),
        p("Type", FLEET_TYPE_MAINTAIN),
    ];
    for (member, value) in asked {
        params.push(capacity(member, *value));
    }
    element(&ok(router, case, "CreateFleet", &params).await, "fleetId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateFleet reports the fleet it created"))
}

#[tokio::test]
async fn a_fleet_reads_back_the_target_capacity_it_was_asked_for() {
    let (router, _engine) = emulator();
    let template_id = launch_template(&router).await;

    for row in ROWS {
        let case = row.case;
        let fleet_id = create_fleet(&router, case, &template_id, row.asked).await;
        let (total, on_demand, spot, default_type, unit) =
            reported_capacity(&router, case, &fleet_id).await;
        let (wanted_total, wanted_on_demand, wanted_spot) = row.totals;
        assert_eq!(
            (
                total.as_deref(),
                on_demand.as_deref(),
                spot.as_deref(),
                default_type.as_deref()
            ),
            (
                Some(wanted_total),
                Some(wanted_on_demand),
                Some(wanted_spot),
                Some(row.default_type)
            ),
            "case {case:?}: expected the capacity the request asked for, got total \
             {total:?}, On-Demand {on_demand:?}, Spot {spot:?}, type {default_type:?}"
        );
        assert_eq!(
            unit.as_deref(),
            row.unit,
            "case {case:?}: expected the target capacity unit {:?}, got {unit:?}",
            row.unit
        );
    }

    // A modification names the size and nothing else, so what it does not name stays as the
    // create left it: a fleet that was never asked for a unit of its own still has none.
    let case = "a modification of a fleet that carries no unit";
    let fleet_id = create_fleet(
        &router,
        case,
        &template_id,
        &[
            ("TotalTargetCapacity", "0"),
            ("DefaultTargetCapacityType", "on-demand"),
        ],
    )
    .await;
    ok(
        &router,
        case,
        "ModifyFleet",
        &[
            p("FleetId", fleet_id.clone()),
            capacity("TotalTargetCapacity", "1"),
        ],
    )
    .await;
    let (total, _, _, default_type, unit) = reported_capacity(&router, case, &fleet_id).await;
    assert_eq!(
        (total.as_deref(), default_type.as_deref()),
        (Some("1"), Some("on-demand")),
        "case {case:?}: the modification sets the total and leaves the capacity type, got total \
         {total:?} and type {default_type:?}"
    );
    assert_eq!(
        unit, None,
        "case {case:?}: a fleet asked for no unit of its own still reports none, got {unit:?}"
    );
}
