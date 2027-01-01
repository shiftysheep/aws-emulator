// SPDX-License-Identifier: CC0-1.0

//! `DescribeFleets` with an explicit id SELECTION beside a page size, driven over the wire the
//! service actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! RULE: a page size over a selection the request already bounds names two different answers, so
//! EC2 refuses the pair rather than serving one of them and ignoring the other — a page of some
//! of the fleets a caller asked for, with a token for the rest, reads as "these are the fleets
//! you named" and the ones left out read as deleted. The refusal is HTTP 400
//! `InvalidParameterCombination` with the fixed sentence `Parameter: FleetId and Parameter:
//! MaxResults can not be specified together.`, which carries nothing from the request.
//!
//! The rows span what the rule generalises over — how many ids the selection names, which page
//! size is asked for (one, the number of ids, more than there are fleets), and whether anything
//! else narrows the call — while the two neighbours of the pair are shown to be served: the same
//! ids WITHOUT a page size report every fleet named, and a page size WITHOUT ids pages the
//! account's fleets.

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, FLEET_TYPE_MAINTAIN};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, emulator, error_code, error_message, indexed};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The sentence EC2 refuses the pair with, in full: fixed text with no part of the request in
/// it.
const REFUSAL: &str = "Parameter: FleetId and Parameter: MaxResults can not be specified together.";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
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

/// Three fleets of the account, as their `FleetId`s — of a type a report naming no id reports,
/// each asking for no capacity at all, which "if the request type is `maintain`" a fleet may do.
async fn seed_fleets(router: &MultiServiceRouter) -> Vec<String> {
    let case = "three fleets of the account";
    let template_id = element(
        &ok(
            router,
            case,
            "CreateLaunchTemplate",
            &[
                p("LaunchTemplateName", "describe-fleets-page-size"),
                p("LaunchTemplateData.ImageId", image_id()),
                p("LaunchTemplateData.InstanceType", "t3.micro"),
            ],
        )
        .await,
        "launchTemplateId",
    )
    .expect("CreateLaunchTemplate reports the template it created");

    let mut fleets = Vec::new();
    for _ in 0..3 {
        let body = ok(
            router,
            case,
            "CreateFleet",
            &[
                p(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
                    template_id.clone(),
                ),
                // "You must specify a value, otherwise the request fails"
                // (`FleetLaunchTemplateSpecificationRequest$Version`).
                p(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
                    "$Default",
                ),
                p("Type", FLEET_TYPE_MAINTAIN),
                p("TargetCapacitySpecification.TotalTargetCapacity", "0"),
                p(
                    "TargetCapacitySpecification.DefaultTargetCapacityType",
                    "on-demand",
                ),
            ],
        )
        .await;
        fleets.push(
            element(&body, "fleetId").expect("CreateFleet reports the fleet it created"),
        );
    }
    fleets.sort();
    fleets
}

/// One row: the ids the request names, the page size beside them, and whether a filter narrows
/// it as well.
struct Row {
    case: &'static str,
    /// How many of the account's fleets the request names by id.
    ids: usize,
    /// The `MaxResults` value sent beside them.
    max_results: &'static str,
    /// Whether the request also carries a filter, which changes nothing about the pair.
    with_filter: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "one id and a page of one",
        ids: 1,
        max_results: "1",
        with_filter: false,
    },
    Row {
        case: "three ids and a page of one",
        ids: 3,
        max_results: "1",
        with_filter: false,
    },
    Row {
        case: "three ids and a page as large as the selection",
        ids: 3,
        max_results: "3",
        with_filter: false,
    },
    Row {
        case: "three ids and a page larger than the account has fleets",
        ids: 3,
        max_results: "50",
        with_filter: false,
    },
    Row {
        case: "ids, a page size and a filter beside them",
        ids: 2,
        max_results: "1",
        with_filter: true,
    },
];

#[tokio::test]
async fn naming_fleet_ids_beside_a_page_size_is_refused() {
    let (router, _engine) = emulator();
    let fleets = seed_fleets(&router).await;

    for row in ROWS {
        let case = row.case;
        let named: Vec<&str> = fleets
            .iter()
            .take(row.ids)
            .map(String::as_str)
            .collect();
        let mut params = indexed("FleetId", &named);
        params.push(p("MaxResults", row.max_results));
        if row.with_filter {
            params.extend(super::ec2_query::filters(&[(
                "type",
                &[FLEET_TYPE_MAINTAIN],
            )]));
        }
        let (status, body) = call(&router, REGION, "DescribeFleets", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidParameterCombination",
            "case {case:?}: expected InvalidParameterCombination, got {body}"
        );
        assert_eq!(
            error_message(&body),
            REFUSAL,
            "case {case:?}: expected EC2's own sentence for the pair, got {body}"
        );
    }

    // ...and nothing was refused about either parameter on its own: the same ids with no page
    // size report every fleet they name, and a page size with no ids pages the account's
    // fleets.
    let case = "the same ids with no page size";
    let named: Vec<&str> = fleets.iter().map(String::as_str).collect();
    let body = ok(&router, case, "DescribeFleets", &indexed("FleetId", &named)).await;
    let mut reported = elements(&body, "fleetId");
    reported.sort();
    assert_eq!(
        reported, fleets,
        "case {case:?}: expected every fleet the request named, got {reported:?}"
    );

    let case = "a page size with no ids";
    let body = ok(&router, case, "DescribeFleets", &[p("MaxResults", "1")]).await;
    assert_eq!(
        elements(&body, "fleetId").len(),
        1,
        "case {case:?}: expected a page of one fleet, got {body}"
    );
    assert!(
        element(&body, "nextToken").is_some(),
        "case {case:?}: two fleets follow the page, so a token is reported: {body}"
    );
}
