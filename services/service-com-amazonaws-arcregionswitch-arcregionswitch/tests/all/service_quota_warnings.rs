// SPDX-License-Identifier: CC0-1.0

//! What `ListServiceQuotaWarnings` reports.
//!
//! THE RULE UNDER TEST: Region switch checks a plan's service quotas only when the plan's
//! `serviceQuotaChecksEnabled` says so, and it performs those checks as the plan's own
//! `executionRole` — so a plan whose role does not resolve to a role of the account cannot
//! be checked in either of the Regions it covers, and carries one warning per Region with
//! the status the model gives that case, `insufficientPermissions`. The warnings are
//! derived from the stored plan and from IAM's store on every read, so creating the role
//! clears them and deleting it raises them again, and no read changes what a later one
//! sees. The listing narrows to the plan ARNs the request names, ignores an ARN that names
//! no accessible plan, and pages by position like every other listing of this service.
//!
//! The tables span what the rule generalises over: whether the checks are enabled, left to
//! the service default or turned off; whether the account holds the role; which Regions the
//! plan covers; which plan ARNs the request names; and the page size it asks for.

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::service_quota_warnings::QUOTA_WARNING_INSUFFICIENT_PERMISSIONS;

use crate::switch_support::{
    allow, approval_step, create_plan, error_code, given_no_role, given_role, given_role_policy,
    given_session, plan_request, role_arn, workflow_of, Emulator, ACCOUNT, SESSION_KEY_ID,
};

/// The role every plan below is performed as, and which a case decides whether the account
/// holds.
const SWITCH_ROLE: &str = "ArcRegionSwitchRole";

/// A `CreatePlan` request for a plan covering `regions` performed as `execution_role`, with
/// `serviceQuotaChecksEnabled` set to `checks` — left out of the request entirely for
/// `None`, which is what makes the service's own default the value stored.
fn quota_plan_request(
    name: &str,
    regions: [&str; 2],
    execution_role: &str,
    checks: Option<bool>,
) -> Value {
    let mut request = plan_request(
        name,
        regions,
        execution_role,
        // A manual approval drives nothing regional, so nothing but the quota checks is
        // what these cases observe.
        json!([workflow_of("activate", vec![approval_step("Approve")])]),
    );
    if let Some(enabled) = checks {
        request["serviceQuotaChecksEnabled"] = json!(enabled);
    }
    request
}

/// Call `ListServiceQuotaWarnings` with `request` and answer the parsed response, asserting
/// it succeeded.
async fn warnings(emulator: &Emulator, case: &str, request: &Value) -> Value {
    let (status, body) = emulator
        .call("ListServiceQuotaWarnings", request)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListServiceQuotaWarnings expected 200, got {status} with {body}"
    );
    body
}

/// Every warning the listing reports for `request`.
async fn summaries(emulator: &Emulator, case: &str, request: &Value) -> Vec<Value> {
    warnings(emulator, case, request).await["serviceQuotaWarningSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `quotaRegion` of every warning reported for `request`.
async fn warned_regions(emulator: &Emulator, case: &str, request: &Value) -> Vec<String> {
    summaries(emulator, case, request)
        .await
        .iter()
        .map(|warning| {
            warning["quotaRegion"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// One row of the table about which plans carry a warning.
struct Row {
    case: &'static str,
    /// The plan's name, so each row is its own plan.
    name: &'static str,
    /// The Regions the plan covers.
    regions: [&'static str; 2],
    /// What the request says about `serviceQuotaChecksEnabled`.
    checks: Option<bool>,
    /// Whether the account holds the role the plan is performed as.
    held: bool,
    /// The Regions the warnings name, in the order the listing reports them.
    warned: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "checks on, the plan's role not held",
        name: "checks-on",
        regions: ["us-west-2", "us-east-1"],
        checks: Some(true),
        held: false,
        warned: &["us-east-1", "us-west-2"],
    },
    Row {
        case: "checks left to the service default, the plan's role not held",
        name: "checks-default",
        regions: ["us-east-1", "us-west-2"],
        checks: None,
        held: false,
        warned: &["us-east-1", "us-west-2"],
    },
    Row {
        case: "checks on, between another pair of Regions",
        name: "checks-eu",
        regions: ["eu-west-1", "ap-southeast-2"],
        checks: Some(true),
        held: false,
        warned: &["ap-southeast-2", "eu-west-1"],
    },
    Row {
        case: "checks turned off, the plan's role not held",
        name: "checks-off",
        regions: ["us-east-1", "us-west-2"],
        checks: Some(false),
        held: false,
        warned: &[],
    },
    Row {
        case: "checks on, the plan's role held",
        name: "checks-on-role-held",
        regions: ["us-east-1", "us-west-2"],
        checks: Some(true),
        held: true,
        warned: &[],
    },
];

#[tokio::test]
async fn a_plan_that_cannot_be_checked_warns_for_each_of_its_regions() {
    for Row {
        case,
        name,
        regions,
        checks,
        held,
        warned,
    } in ROWS
    {
        let emulator = Emulator::with_identity();
        let role = role_arn(SWITCH_ROLE);
        if *held {
            given_role(&emulator.engine, SWITCH_ROLE);
        }
        let plan_arn = create_plan(
            &emulator,
            case,
            &quota_plan_request(name, *regions, &role, *checks),
        )
        .await;

        let reported = summaries(&emulator, case, &json!({})).await;
        let listed: Vec<&str> = reported
            .iter()
            .map(|warning| warning["quotaRegion"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            listed, *warned,
            "case {case:?}: expected warnings for {warned:?}, got {reported:?}"
        );
        for warning in &reported {
            assert_eq!(
                warning["status"],
                json!(QUOTA_WARNING_INSUFFICIENT_PERMISSIONS),
                "case {case:?}: expected the documented status, got {warning}"
            );
            assert_eq!(
                warning["planArn"],
                json!(plan_arn),
                "case {case:?}: expected the warning to name its plan, got {warning}"
            );
            assert_eq!(
                warning["accountId"],
                json!(ACCOUNT),
                "case {case:?}: expected the warning to name the plan's owner, got {warning}"
            );
            assert!(
                warning["requestId"].is_null() && warning["caseId"].is_null(),
                "case {case:?}: expected no quota increase request to be named, got {warning}"
            );
            assert!(
                warning["warningMessage"]
                    .as_str()
                    .is_some_and(|message| message.contains(&role)
                        && message.contains(warning["quotaRegion"].as_str().unwrap_or_default())),
                "case {case:?}: expected the message to name the role and the Region, got \
                 {warning}"
            );
            assert!(
                warning["lastCheckedAt"].is_number() && warning["warningCreatedAt"].is_number(),
                "case {case:?}: expected both instants reported, got {warning}"
            );
        }
    }
}

/// RULE: the warnings are derived from the plan and from IAM's store on every read, so
/// creating the role clears them, deleting it raises the same warnings again, and reading
/// twice reports the same thing.
#[tokio::test]
async fn the_warnings_follow_the_role_the_account_holds() {
    let emulator = Emulator::with_identity();
    let role = role_arn(SWITCH_ROLE);
    create_plan(
        &emulator,
        "a plan whose role comes and goes",
        &quota_plan_request("quota-lifecycle", ["us-east-1", "us-west-2"], &role, None),
    )
    .await;

    // (what the account holds, the Regions warned about)
    let stages: [(&str, bool, &[&str]); 4] = [
        ("no role yet", false, &["us-east-1", "us-west-2"]),
        ("the role created", true, &[]),
        (
            "the role deleted again",
            false,
            &["us-east-1", "us-west-2"],
        ),
        ("the role created once more", true, &[]),
    ];
    for (stage, held, expected) in stages {
        if held {
            given_role(&emulator.engine, SWITCH_ROLE);
        } else {
            given_no_role(&emulator.engine, SWITCH_ROLE);
        }
        let once = warned_regions(&emulator, stage, &json!({})).await;
        assert_eq!(
            once, expected,
            "case {stage:?}: expected warnings for {expected:?}, got {once:?}"
        );
        let twice = warned_regions(&emulator, stage, &json!({})).await;
        assert_eq!(
            twice, once,
            "case {stage:?}: a second read must report the same warnings"
        );
    }
}

/// RULE: `planArns` narrows the listing to the plans it names, an ARN naming no accessible
/// plan is ignored rather than refused, and a request naming no plan at all narrows
/// nothing.
#[tokio::test]
async fn the_listing_narrows_to_the_plan_arns_the_request_names() {
    let emulator = Emulator::with_identity();
    let role = role_arn(SWITCH_ROLE);
    let first = create_plan(
        &emulator,
        "the first plan",
        &quota_plan_request("quota-first", ["us-east-1", "us-west-2"], &role, Some(true)),
    )
    .await;
    let second = create_plan(
        &emulator,
        "the second plan",
        &quota_plan_request(
            "quota-second",
            ["eu-west-1", "eu-central-1"],
            &role,
            Some(true),
        ),
    )
    .await;
    // A plan ARN of this account that no plan is stored under: the form a deleted plan's
    // ARN has, which the caller cannot access.
    let unknown = format!("arn:aws:arc-region-switch::{ACCOUNT}:plan/quota-gone:zzzzzz");

    // (case, the `planArns` the request carries, the plans the warnings name)
    let rows: Vec<(&str, Value, Vec<&String>)> = vec![
        ("the member omitted", json!({}), vec![&first, &second]),
        (
            "an empty list, which names no plan",
            json!({"planArns": []}),
            vec![&first, &second],
        ),
        (
            "one of the two plans",
            json!({"planArns": [first]}),
            vec![&first],
        ),
        (
            "the other plan",
            json!({"planArns": [second]}),
            vec![&second],
        ),
        (
            "both plans",
            json!({"planArns": [second, first]}),
            vec![&first, &second],
        ),
        (
            "a plan ARN that names no accessible plan",
            json!({"planArns": [unknown]}),
            Vec::new(),
        ),
        (
            "one accessible plan beside an inaccessible one",
            json!({"planArns": [unknown, second]}),
            vec![&second],
        ),
    ];
    for (case, request, expected) in rows {
        let reported = summaries(&emulator, case, &request).await;
        // Two Regions per plan, so each selected plan contributes two warnings.
        let plans: Vec<String> = reported
            .iter()
            .map(|warning| warning["planArn"].as_str().unwrap_or_default().to_string())
            .collect();
        let wanted: Vec<String> = expected
            .iter()
            .flat_map(|arn| [(*arn).clone(), (*arn).clone()])
            .collect();
        assert_eq!(
            plans, wanted,
            "case {case:?}: expected warnings for {expected:?}, got {reported:?}"
        );
    }
}

/// RULE: the listing pages by position — each page carries at most `maxResults` warnings
/// and a token only while a further page exists — and a position the listing never handed
/// a token out for is refused rather than answered with a page.
#[tokio::test]
async fn the_listing_pages_by_position() {
    let emulator = Emulator::with_identity();
    let role = role_arn(SWITCH_ROLE);
    for name in ["quota-page-a", "quota-page-b"] {
        create_plan(
            &emulator,
            name,
            &quota_plan_request(name, ["us-east-1", "us-west-2"], &role, Some(true)),
        )
        .await;
    }
    // Two plans covering two Regions each: four warnings to page over.
    let whole = warned_regions(&emulator, "the whole listing", &json!({})).await;
    assert_eq!(
        whole.len(),
        4,
        "case \"the whole listing\": expected four warnings, got {whole:?}"
    );

    for page_size in [1_usize, 2, 3, 4, 100] {
        let case = format!("maxResults {page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = json!({"maxResults": page_size});
            if let Some(token) = &token {
                request["nextToken"] = json!(token);
            }
            let page = warnings(&emulator, &case, &request).await;
            let items = page["serviceQuotaWarningSummaries"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert!(
                items.len() <= page_size,
                "case {case:?}: expected at most {page_size} warnings on a page, got {}",
                items.len()
            );
            seen.extend(items.iter().map(|warning| {
                warning["quotaRegion"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            }));
            match page["nextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            seen, whole,
            "case {case:?}: expected paging to report the whole listing in order, got {seen:?}"
        );
    }

    // A position at the end of the listing is no token this listing issued.
    let (status, body) = emulator
        .call("ListServiceQuotaWarnings", &json!({"nextToken": "4"}))
        .await;
    assert_eq!(
        status, 400,
        "case \"a token past the end\": expected 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "IllegalArgumentException",
        "case \"a token past the end\": expected the invalid-argument refusal, got {body}"
    );
}

/// RULE: the listing asks IAM first and addresses no resource of its own, so a principal
/// whose policies do not allow this action is refused 403 and told nothing about any plan.
#[tokio::test]
async fn an_unauthorized_caller_is_refused() {
    let emulator = Emulator::with_identity();
    let role = role_arn(SWITCH_ROLE);
    create_plan(
        &emulator,
        "a plan nobody unauthorized may read",
        &quota_plan_request("quota-authz", ["us-east-1", "us-west-2"], &role, Some(true)),
    )
    .await;
    given_session(&emulator.engine);

    // (case, the actions the caller's policy allows, the status the call then gets)
    let rows: [(&str, Value, u16); 3] = [
        (
            "a policy allowing another service's actions only",
            json!("route53:ListHostedZones"),
            403,
        ),
        (
            "a policy allowing another action of this service only",
            json!("arc-region-switch:ListPlans"),
            403,
        ),
        (
            "a policy allowing this action",
            json!("arc-region-switch:ListServiceQuotaWarnings"),
            200,
        ),
    ];
    for (case, actions, expected) in rows {
        given_role_policy(&emulator.engine, Some(&allow(actions, json!("*"))));
        let (status, body) = emulator
            .call_as(SESSION_KEY_ID, "ListServiceQuotaWarnings", &json!({}))
            .await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} with {body}"
        );
        if expected == 403 {
            assert_eq!(
                error_code(&body),
                "AccessDeniedException",
                "case {case:?}: expected the modelled refusal, got {body}"
            );
            assert!(
                body["serviceQuotaWarningSummaries"].is_null(),
                "case {case:?}: expected a refusal to report no warning, got {body}"
            );
        }
    }
}
