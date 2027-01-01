// SPDX-License-Identifier: CC0-1.0

//! The Region a request designates for a plan is one of the Regions that plan covers.
//!
//! The rule under test: a plan's `regions` is the WHOLE set of Amazon Web Services Regions
//! it covers (`RegionList`, `@length(min: 2, max: 2)`; `CreatePlan` is documented as
//! "You must specify a name for the plan, the primary Region, and at least one additional
//! Region", which leaves exactly one additional Region beside the primary), so every
//! Region a request designates for a plan — `CreatePlan`'s `primaryRegion` and
//! `StartPlanExecution`'s `targetRegion` — has to be one of them. The `Region` shape's
//! pattern says what a Region LOOKS like and nothing about which Regions a plan covers, so
//! the boundary validator cannot refuse one the plan does not cover.
//!
//! A designation outside the pair is refused with a 400 and nothing is stored; an accepted
//! one leaves a plan that is coherent in the Region it calls primary — available there
//! (`GetPlanInRegion`) and targetable there (`StartPlanExecution`).
//!
//! The CODE the refusal carries is the one the REFUSING operation's own model binds:
//! `CreatePlan` declares no error shape at all, so its refusal goes out under the error
//! code this service's request validation answers with, `ValidationException`, while
//! `StartPlanExecution` declares `IllegalArgumentException` and answers that.
//!
//! The request/response helpers are shared with [`crate::plan_lifecycle`]: every case
//! drives the emulator through the same `MultiServiceRouter::dispatch` the router serves on
//! a socket (`awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`).

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state;

use crate::plan_lifecycle::{
    call, call_in_region, create_request, default_workflows, error_code, error_message, router,
};

/// The plans every case spans: Region pairs that differ in their Regions, their ordering
/// and their geography, each with the Region the request designates as primary — one the
/// pair covers, or one it does not.
///
/// Every Region below is a value of the model's `Region` shape (pattern
/// `^[a-z]{2}-[a-z-]+-\d+$`, from `smithy_query(query="shape", shape="Region",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
const PRIMARY_REGION_CASES: &[(&str, [&str; 2], Option<&str>)] = &[
    ("the first Region of the pair", ["us-east-1", "us-west-2"], Some("us-east-1")),
    ("the second Region of the pair", ["us-east-1", "us-west-2"], Some("us-west-2")),
    (
        "the second Region of a pair given in the other order",
        ["us-west-2", "us-east-1"],
        Some("us-east-1"),
    ),
    (
        "a covered Region of a pair in another geography",
        ["ap-southeast-2", "sa-east-1"],
        Some("sa-east-1"),
    ),
    ("no primary Region at all", ["eu-west-1", "eu-central-1"], None),
    (
        "a Region neighbouring one of the pair",
        ["eu-west-1", "eu-central-1"],
        Some("eu-west-2"),
    ),
    (
        "a Region on another continent",
        ["us-east-1", "us-west-2"],
        Some("eu-west-1"),
    ),
    (
        "a Region in another partition's naming space",
        ["us-east-1", "us-west-2"],
        Some("us-gov-west-1"),
    ),
    (
        "a Region with more label segments than either of the pair",
        ["ap-southeast-2", "sa-east-1"],
        Some("ap-southeast-4"),
    ),
];

/// A `CreatePlan` request for one row, with the primary Region the row designates.
fn request_for(name: &str, regions: [&str; 2], primary_region: Option<&str>) -> Value {
    let mut request = create_request(name, regions, "activePassive", default_workflows());
    if let Some(primary) = primary_region {
        request["primaryRegion"] = json!(primary);
    }
    request
}

/// Whether a row's primary Region is one the pair covers.
fn is_covered(regions: [&str; 2], primary_region: Option<&str>) -> bool {
    primary_region.is_none_or(|primary| regions.contains(&primary))
}

/// `CreatePlan` stores a plan whose primary Region its own Regions cover, and refuses one
/// whose primary Region they do not — with nothing stored for the refusal.
#[tokio::test]
async fn create_plan_accepts_only_a_primary_region_the_plan_covers() {
    let router = router();
    for (index, (case, regions, primary_region)) in PRIMARY_REGION_CASES.iter().enumerate() {
        let name = format!("primary-{index}");
        let request = request_for(&name, *regions, *primary_region);
        let (status, body) = call(&router, "CreatePlan", &request).await;

        if is_covered(*regions, *primary_region) {
            assert_eq!(
                status, 200,
                "case {case:?}: CreatePlan expected 200, got {status} with {body}"
            );
            assert_eq!(
                body["plan"]["primaryRegion"],
                primary_region.map_or(Value::Null, |primary| json!(primary)),
                "case {case:?}: expected the designated primary Region {primary_region:?}, got {body}"
            );
            // Read back through the implemented reader: what was stored is what a later
            // caller sees.
            let arn = body["plan"]["arn"].as_str().unwrap_or_default().to_string();
            let (status, fetched) = call(&router, "GetPlan", &json!({"arn": arn})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetPlan expected 200, got {status} with {fetched}"
            );
            assert_eq!(
                fetched["plan"]["primaryRegion"], body["plan"]["primaryRegion"],
                "case {case:?}: expected GetPlan to report the stored primary Region {}, got {fetched}",
                body["plan"]["primaryRegion"]
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: CreatePlan expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        let expected = format!(
            "primaryRegion {} is not one of the plan's Regions ({})",
            primary_region.unwrap_or_default(),
            regions.join(", ")
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );

        // Nothing was stored: the refused name is in no listing.
        let (status, page) = call(&router, "ListPlans", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListPlans expected 200, got {status} with {page}"
        );
        let listed: Vec<String> = page["plans"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| entry["name"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            !listed.contains(&name),
            "case {case:?}: expected {name:?} to be stored nowhere, got {listed:?}"
        );
    }
}

/// A plan the service accepted is coherent in the Region it calls primary: the plan is
/// available there, and an execution can target it from there.
#[tokio::test]
async fn an_accepted_plan_is_usable_in_the_region_it_calls_primary() {
    let router = router();
    let rows: Vec<(&str, [&str; 2], &str)> = PRIMARY_REGION_CASES
        .iter()
        .filter_map(|(case, regions, primary_region)| {
            let primary = (*primary_region)?;
            regions.contains(&primary).then_some((*case, *regions, primary))
        })
        .collect();
    assert!(
        rows.len() >= 2,
        "the rule needs more than one accepted row to span, got {}",
        rows.len()
    );

    for (index, (case, regions, primary)) in rows.into_iter().enumerate() {
        let name = format!("coherent-{index}");
        let request = request_for(&name, regions, Some(primary));
        let (status, created) = call(&router, "CreatePlan", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreatePlan expected 200, got {status} with {created}"
        );
        let arn = created["plan"]["arn"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // The plan is available in its own primary Region.
        let (status, in_region) =
            call_in_region(&router, primary, "GetPlanInRegion", &json!({"arn": arn})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPlanInRegion from {primary} expected 200, got {status} with \
             {in_region}"
        );
        assert_eq!(
            in_region["plan"]["arn"],
            json!(arn),
            "case {case:?}: expected the plan {arn} from its primary Region, got {in_region}"
        );

        // And an execution can target it there.
        let (status, started) = call(
            &router,
            "StartPlanExecution",
            &json!({"planArn": arn, "targetRegion": primary, "action": "activate"}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartPlanExecution targeting {primary} expected 200, got {status} \
             with {started}"
        );
    }
}

/// `StartPlanExecution` reads the same rule for its `targetRegion`: a Region the plan does
/// not cover is refused, as an invalid argument, with the same sentence.
#[tokio::test]
async fn start_plan_execution_refuses_a_target_region_the_plan_does_not_cover() {
    let router = router();
    let regions = ["eu-west-1", "eu-central-1"];
    let request = request_for("targeted", regions, Some("eu-west-1"));
    let (status, created) = call(&router, "CreatePlan", &request).await;
    assert_eq!(
        status, 200,
        "CreatePlan expected 200, got {status} with {created}"
    );
    let arn = created["plan"]["arn"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // Rows differ in how far the designated Region sits from the pair.
    for case in ["eu-west-2", "us-east-1", "ap-southeast-4", "us-gov-west-1"] {
        let (status, body) = call(
            &router,
            "StartPlanExecution",
            &json!({"planArn": arn, "targetRegion": case, "action": "activate"}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: StartPlanExecution expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "IllegalArgumentException",
            "case {case:?}: expected IllegalArgumentException, got {body}"
        );
        let expected = format!(
            "targetRegion {case} is not one of the plan's Regions ({})",
            regions.join(", ")
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );
    }
}

/// The one reading of the rule, exercised directly: a designated Region the plan covers is
/// no violation, one it does not names the member, the Region and the plan's Regions, and
/// a request designating none is no violation at all.
#[test]
fn the_uncovered_region_violation_names_the_member_and_the_plans_regions() {
    for (case, regions, designated) in PRIMARY_REGION_CASES {
        let covered: Vec<String> = regions.iter().map(|r| (*r).to_string()).collect();
        let violation = state::uncovered_region_violation("primaryRegion", *designated, &covered);
        if is_covered(*regions, *designated) {
            assert_eq!(
                violation, None,
                "case {case:?}: a covered Region is no violation, got {violation:?}"
            );
        } else {
            assert_eq!(
                violation,
                Some(format!(
                    "primaryRegion {} is not one of the plan's Regions ({})",
                    designated.unwrap_or_default(),
                    covered.join(", ")
                )),
                "case {case:?}: unexpected refusal {violation:?}"
            );
        }
    }
}
