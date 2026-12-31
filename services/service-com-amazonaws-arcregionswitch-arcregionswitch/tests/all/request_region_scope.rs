// SPDX-License-Identifier: CC0-1.0

//! The Region a request is scoped to, as this service reads it off the wire.
//!
//! The rule under test: the Region field of a request's SigV4 credential scope is
//! caller-supplied text, so this service reads it under the Region grammar its model
//! states for a Region (`Region`'s pattern `^[a-z]{2}-[a-z-]+-\d+$`, from
//! `smithy_query(query="shape", shape="Region", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`)
//! rather than taking it as text: a scope whose Region field is a Region label scopes the
//! request to that Region, and one whose field is anything else names no Region, so the
//! request is attributed to the same default Region as one carrying no scope at all.
//!
//! That one reading decides both things a scoped Region is used for: the Region reported
//! in the modelled `GetPlanEvaluationStatusResponse$region` member, and which Region's
//! plans the `...InRegion` reads answer for. Neither can therefore report, or resolve
//! against, a Region the model's own pattern does not admit.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket (`awsJson1_0`, `POST /`,
//! `X-Amz-Target: ArcRegionSwitch.<Operation>`).

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::{
    DEFAULT_REGION, PLAN_READ_NOT_FOUND_STATUS,
};

use crate::plan_lifecycle::{call_in_region, create_plan, error_code, router};

/// One row: why the scope's Region field is what it is, the field itself, and the Region
/// the request is scoped to as a result — the field when it is a Region label, and
/// [`DEFAULT_REGION`] when it names no Region.
struct Row {
    case: &'static str,
    scope_region: String,
    scoped_to: String,
}

/// The scope Regions every case below is driven with: Region labels differing along what
/// the grammar generalises over (segment count, geography, the trailing number), and text
/// that is not a Region label differing along how it departs from the grammar (a word,
/// separators, case, a missing part, length, and characters that would reach past a
/// Region into a path or an authority).
///
/// A scope carrying no Region field at all is not among them: the router itself reads the
/// credential scope to decide which service serves a request, so such a request reaches no
/// handler. That value is read by the grammar's own suite in the crate's `state` module.
fn rows() -> Vec<Row> {
    let label = |case: &'static str, region: &str| Row {
        case,
        scope_region: region.to_string(),
        scoped_to: region.to_string(),
    };
    let not_a_label = |case: &'static str, region: String| Row {
        case,
        scope_region: region,
        scoped_to: DEFAULT_REGION.to_string(),
    };
    vec![
        label("a two-segment Region", "us-east-1"),
        label("another continent", "eu-central-1"),
        label("the southern hemisphere", "ap-southeast-2"),
        label("a three-segment Region", "us-gov-west-1"),
        label("a multi-digit number", "ap-southeast-10"),
        not_a_label("a word", "local".to_string()),
        not_a_label("a bare token", "test".to_string()),
        not_a_label("underscores for separators", "us_east_1".to_string()),
        not_a_label("upper case", "US-EAST-1".to_string()),
        not_a_label("no trailing number", "us-east".to_string()),
        not_a_label("an empty number", "us-east-".to_string()),
        not_a_label("a one-letter prefix", "u-east-1".to_string()),
        not_a_label("digits for the prefix", "12-east-1".to_string()),
        not_a_label("a digit inside a segment", "us-ea5t-1".to_string()),
        not_a_label("a Region with a port", "us-east-1:443".to_string()),
        not_a_label("300 bytes of text", "x".repeat(300)),
    ]
}

/// Whether `value` is a value of the model's `Region` shape, read straight off that
/// shape's pattern `^[a-z]{2}-[a-z-]+-\d+$`: two lowercase letters, a `-`, one or more
/// characters from `[a-z-]`, a `-`, and one or more digits.
fn matches_the_region_pattern(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix(|byte: char| byte.is_ascii_lowercase())
        .and_then(|rest| rest.strip_prefix(|byte: char| byte.is_ascii_lowercase()))
        .and_then(|rest| rest.strip_prefix('-'))
    else {
        return false;
    };
    let Some((middle, digits)) = rest.rsplit_once('-') else {
        return false;
    };
    !middle.is_empty()
        && middle
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'-')
        && !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// `GetPlanEvaluationStatus` reports the Region the request is scoped to, and reports a
/// value of the modelled `Region` shape whatever the caller signed with.
#[tokio::test]
async fn the_evaluation_status_reports_the_region_the_scope_names() {
    let router = router();
    let arn = create_plan(&router, "scoped", ["us-east-1", "us-west-2"]).await;

    for Row {
        case,
        scope_region,
        scoped_to,
    } in rows()
    {
        let (status, body) = call_in_region(
            &router,
            &scope_region,
            "GetPlanEvaluationStatus",
            &json!({"planArn": arn}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {body}"
        );
        assert_eq!(
            body["region"],
            json!(scoped_to),
            "case {case:?}: expected the Region {scoped_to} for a scope naming \
             {scope_region:?}, got {}",
            body["region"]
        );
        let reported = body["region"].as_str().unwrap_or_default();
        assert!(
            matches_the_region_pattern(reported),
            "case {case:?}: expected a value of the Region shape, got {reported:?}"
        );
    }
}

/// The same reading decides what the Region-scoped reads answer for: a scope naming no
/// Region reaches the plans of the default Region, and a scope naming one reaches that
/// Region's — so a plan covering the default Region resolves for a request signed with
/// text that is no Region, and one covering neither is refused.
#[tokio::test]
async fn a_region_scoped_read_resolves_against_the_region_the_scope_names() {
    let router = router();
    // One plan covering the Region a request naming no Region falls back to, and one
    // covering two Regions no row names: whether a row's scope named a Region decides
    // which of the two resolves.
    let here_regions = [DEFAULT_REGION, "us-west-2"];
    let elsewhere_regions = ["eu-west-1", "eu-central-1"];
    let here = create_plan(&router, "here", here_regions).await;
    let elsewhere = create_plan(&router, "elsewhere", elsewhere_regions).await;

    for Row {
        case,
        scope_region,
        scoped_to,
    } in rows()
    {
        for (plan, arn, covered) in [
            ("here", &here, here_regions),
            ("elsewhere", &elsewhere, elsewhere_regions),
        ] {
            let expected_status = if covered.contains(&scoped_to.as_str()) {
                200
            } else {
                PLAN_READ_NOT_FOUND_STATUS
            };
            let (status, body) =
                call_in_region(&router, &scope_region, "GetPlanInRegion", &json!({"arn": arn}))
                    .await;
            assert_eq!(
                status, expected_status,
                "case {case:?}: GetPlanInRegion on the {plan} plan for a scope naming \
                 {scope_region:?} (scoped to {scoped_to}) expected {expected_status}, got \
                 {status} with {body}"
            );
            if expected_status == 200 {
                assert_eq!(
                    body["plan"]["arn"],
                    json!(arn),
                    "case {case:?}: expected the {plan} plan {arn}, got {body}"
                );
            } else {
                let code = error_code(&body);
                assert_eq!(
                    code, "ResourceNotFoundException",
                    "case {case:?}: expected ResourceNotFoundException on the {plan} plan, \
                     got {code:?} in {body}"
                );
            }
        }
    }
}

/// The reported Region is a read: calling with a scope that names no Region changes
/// nothing a later caller sees, in either direction.
#[tokio::test]
async fn reading_with_an_unusable_scope_changes_nothing_a_later_caller_sees() {
    let router = router();
    let arn = create_plan(&router, "stable", ["us-east-1", "us-west-2"]).await;
    let request = json!({"planArn": arn});

    let (status, before) =
        call_in_region(&router, "us-west-2", "GetPlanEvaluationStatus", &request).await;
    assert_eq!(status, 200, "expected 200, got {status} with {before}");

    for scope_region in ["local", "us-west", "US-WEST-2"] {
        let (status, body) = call_in_region(
            &router,
            scope_region,
            "GetPlanEvaluationStatus",
            &request,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {scope_region:?}: expected 200, got {status} with {body}"
        );
    }

    let (status, after) =
        call_in_region(&router, "us-west-2", "GetPlanEvaluationStatus", &request).await;
    assert_eq!(status, 200, "expected 200, got {status} with {after}");
    assert_eq!(
        strip_region(&after),
        strip_region(&before),
        "expected the evaluation to report what it reported before, got {after}"
    );
}

/// An evaluation response without the member the scope decides: what must not change
/// between two reads from the same Region.
fn strip_region(body: &Value) -> Value {
    let mut copy = body.clone();
    if let Some(object) = copy.as_object_mut() {
        object.remove("region");
    }
    copy
}
