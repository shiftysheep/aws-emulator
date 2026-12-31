// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN `CreateDeployment` applies the stage half of its request, and
//! for the deployment-content refusals a canary earns.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client sees,
//! not what a handler returns. The emulator, the deployable api, the `CreateDeployment` call
//! and the refusal assertion are this crate's existing harness, reused from
//! `rest_api_lifecycle`, `deployment_preconditions`, `stage_variable_value_refusal` and
//! `stage_lifecycle`.
//!
//! The rules under test, each over a TABLE of inputs rather than one recorded call:
//!
//! * `CreateDeployment` creates the DEPLOYMENT first and applies the stage half of the
//!   request afterwards, so a refusal of that half — any stage variable the stage may not
//!   carry — leaves the deployment it already created in the api, with no stage moved onto
//!   it and an existing stage still serving the snapshot and the variables it had;
//! * `variables` is "a map that defines the stage variables for the Stage resource that is
//!   ASSOCIATED WITH THE NEW DEPLOYMENT" (`CreateDeployment$variables`), so a deployment to a
//!   stage the api already has gives that stage the variables the request declared, and a
//!   request declaring none leaves the ones it had;
//! * `canarySettings.percentTraffic` is "the percent (0-100) of traffic diverted to a canary
//!   deployment", and on this operation that share is deployment CONTENT: a share outside the
//!   window is refused with the content sentence, which echoes the share the request sent;
//! * a stage that CARRIES a canary serves two deployments at once, so a plain deployment to
//!   it — one naming no `canarySettings` — is refused until the canary settings are given or
//!   the canary is removed.

use serde_json::{json, Value};

use service_com_amazonaws_apigateway_backplanecontrolservice::ops::create_deployment::{
    canary_percent_traffic_out_of_range, canary_settings_required_for_stage,
};

use crate::deployment_preconditions::{
    assert_refusal, create_deployment, deployable_api, deployments_of, stage_count, BAD_REQUEST,
};
use crate::patch_updates::{op, patch};
use crate::rest_api_lifecycle::{assert_failure, string_member, Answer, Gateway};
use crate::stage_lifecycle::get_stage;

/// Assert `answer` succeeded with the status its operation models.
fn assert_accepted(answer: &Answer, status: u16, case: &str) {
    assert_eq!(
        answer.status, status,
        "case {case}: expected {status}, got {} with {:?}",
        answer.status, answer.body
    );
}

/// The stage part of a request the service refuses, as `(case, the `variables` map)`.
///
/// Source for each bound: the service's own refusals of a stage variable — the character set a
/// NAME is spelled from, the published length of a VALUE (512) and the published number of
/// variables one stage may carry (100) — which the `stage_variable_name_refusal`,
/// `stage_variable_value_length_bound` and `stage_variable_count_bound` suites pin
/// sentence-for-sentence. The rows differ along WHICH half of the stage part is outside its
/// bound, which is what this rule generalises over.
fn refused_stage_parts() -> Vec<(&'static str, Value)> {
    let mut over_the_count = serde_json::Map::new();
    for index in 0..=100 {
        over_the_count.insert(format!("v{index}"), json!("ok"));
    }
    vec![
        (
            "a variable name outside the word characters a name is spelled from",
            json!({ "tint-name": "coral" }),
        ),
        (
            "a variable value one character past the published length",
            json!({ "tint_name": "c".repeat(513) }),
        ),
        (
            "one variable past the published per-stage quota",
            Value::Object(over_the_count),
        ),
    ]
}

#[tokio::test]
async fn a_refused_stage_part_leaves_the_deployment_the_call_already_created() {
    for (case, variables) in refused_stage_parts() {
        let gateway = Gateway::new();
        let (api, _root) = deployable_api(&gateway, "stage-part-atomicity").await;
        // The control deployment, so the refusal below is read against an api that already
        // holds one.
        let control = create_deployment(&gateway, &api, json!({})).await;
        assert_accepted(&control, 201, case);
        let control = string_member(&control.body, "id", case);
        let before = deployments_of(&gateway, &api, case).await;
        assert_eq!(
            before,
            vec![control.clone()],
            "case {case}: expected the control deployment alone before the refusal"
        );

        let refused = create_deployment(
            &gateway,
            &api,
            json!({ "stageName": "stray", "variables": variables }),
        )
        .await;
        assert_failure(&refused, BAD_REQUEST.0, BAD_REQUEST.1, case);

        // The deployment was taken before the stage half was applied, so it is still there —
        // and nothing points at it: the stage the request named was never created.
        let after = deployments_of(&gateway, &api, case).await;
        let added: Vec<&String> = after.iter().filter(|id| **id != control).collect();
        assert_eq!(
            added.len(),
            1,
            "case {case}: expected the refused call to leave one stageless deployment, got \
             {after:?} against {before:?}"
        );
        assert_eq!(
            stage_count(&gateway, &api, case).await,
            0,
            "case {case}: expected the refused call to leave no stage behind"
        );
    }
}

#[tokio::test]
async fn a_refused_stage_part_leaves_a_live_stage_on_the_snapshot_it_already_served() {
    for (case, variables) in refused_stage_parts() {
        let gateway = Gateway::new();
        let (api, _root) = deployable_api(&gateway, "stage-part-live-stage").await;
        let deployed = create_deployment(
            &gateway,
            &api,
            json!({ "stageName": "live", "variables": { "tint_name": "teal" } }),
        )
        .await;
        assert_accepted(&deployed, 201, case);
        let served = string_member(&deployed.body, "id", case);

        let refused = create_deployment(
            &gateway,
            &api,
            json!({ "stageName": "live", "variables": variables }),
        )
        .await;
        assert_failure(&refused, BAD_REQUEST.0, BAD_REQUEST.1, case);

        // The live stage keeps the deployment it served and the variables it carried: the
        // stage half is applied only once it is known to be applicable.
        let live = get_stage(&gateway, &api, "live").await;
        assert_eq!(
            live.body["deploymentId"].as_str(),
            Some(served.as_str()),
            "case {case}: expected the live stage to keep serving {served}, got {:?}",
            live.body
        );
        assert_eq!(
            live.body["variables"],
            json!({ "tint_name": "teal" }),
            "case {case}: expected the live stage to keep its own variables, got {:?}",
            live.body["variables"]
        );
    }
}

#[tokio::test]
async fn a_deployment_to_a_live_stage_gives_it_the_variables_the_request_declared() {
    // Rows differ along what the request declares about the stage's variables: a new value
    // for the one it had, a different name, two of them, and the member left out altogether.
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "a new value for the variable the stage had",
            json!({ "variables": { "tint_name": "coral" } }),
            json!({ "tint_name": "coral" }),
        ),
        (
            "a variable of another name",
            json!({ "variables": { "table": "pets" } }),
            json!({ "table": "pets" }),
        ),
        (
            "two variables",
            json!({ "variables": { "tint_name": "coral", "table": "pets" } }),
            json!({ "tint_name": "coral", "table": "pets" }),
        ),
        (
            "no variables member at all",
            json!({}),
            json!({ "tint_name": "teal" }),
        ),
    ];

    for (case, declared, expected) in rows {
        let gateway = Gateway::new();
        let (api, _root) = deployable_api(&gateway, "redeploy-variables").await;
        let first = create_deployment(
            &gateway,
            &api,
            json!({ "stageName": "live", "variables": { "tint_name": "teal" } }),
        )
        .await;
        assert_accepted(&first, 201, case);

        let mut request = json!({ "stageName": "live" });
        if let (Some(target), Some(source)) = (request.as_object_mut(), declared.as_object()) {
            for (member, value) in source {
                target.insert(member.clone(), value.clone());
            }
        }
        let second = create_deployment(&gateway, &api, request).await;
        assert_accepted(&second, 201, case);
        let second = string_member(&second.body, "id", case);

        let live = get_stage(&gateway, &api, "live").await;
        assert_eq!(
            live.body["deploymentId"].as_str(),
            Some(second.as_str()),
            "case {case}: expected the stage to serve the new deployment, got {:?}",
            live.body
        );
        assert_eq!(
            live.body["variables"], expected,
            "case {case}: expected {expected:?} on the stage, got {:?}",
            live.body["variables"]
        );
    }
}

#[tokio::test]
async fn a_canary_share_outside_the_window_is_refused_naming_the_share_the_request_sent() {
    // The window is the member's own: "the percent (0-100) of traffic diverted to a canary
    // deployment" (`DeploymentCanarySettings$percentTraffic`). The rows take each published
    // bound, one past each of them, and values well outside in both directions.
    let outside: &[f64] = &[-0.5, 100.5, -1.0, 101.0, 150.0, -1000.0];
    let inside: &[f64] = &[0.0, 100.0, 0.5, 99.5];

    let gateway = Gateway::new();
    let (api, _root) = deployable_api(&gateway, "canary-share-window").await;
    let deployed = create_deployment(&gateway, &api, json!({ "stageName": "canary" })).await;
    assert_accepted(&deployed, 201, "the stage the canary is a share of");

    for share in outside {
        let case = format!("CreateDeployment(canarySettings.percentTraffic={share})");
        let refused = create_deployment(
            &gateway,
            &api,
            json!({ "stageName": "canary", "canarySettings": { "percentTraffic": share } }),
        )
        .await;
        assert_refusal(
            &refused,
            BAD_REQUEST,
            &canary_percent_traffic_out_of_range(*share),
            &case,
        );
    }

    // The positive control: each published bound and a share inside the window is accepted,
    // so the rows above are refused for the share they named and nothing else.
    for share in inside {
        let case = format!("CreateDeployment(canarySettings.percentTraffic={share})");
        let accepted = create_deployment(
            &gateway,
            &api,
            json!({ "stageName": "canary", "canarySettings": { "percentTraffic": share } }),
        )
        .await;
        assert_accepted(&accepted, 201, &case);
    }
}

#[tokio::test]
async fn a_plain_deployment_to_a_stage_carrying_a_canary_is_refused_until_the_canary_is_given() {
    // Rows differ along the stage the canary sits on, so the sentence names the stage the
    // request asked for rather than one spelling of it.
    for stage in ["live", "prod-2", "Stage_3"] {
        let case = format!("CreateDeployment(stageName={stage:?}) with no canarySettings");
        let gateway = Gateway::new();
        let (api, _root) = deployable_api(&gateway, "plain-redeploy-to-a-canary-stage").await;
        let deployed = create_deployment(&gateway, &api, json!({ "stageName": stage })).await;
        assert_accepted(&deployed, 201, &case);
        // The canary the stage carries, put there by the call that deploys to it.
        let canaried = create_deployment(
            &gateway,
            &api,
            json!({ "stageName": stage, "canarySettings": { "percentTraffic": 25.0 } }),
        )
        .await;
        assert_accepted(&canaried, 201, &case);
        let before = deployments_of(&gateway, &api, &case).await;

        let refused = create_deployment(&gateway, &api, json!({ "stageName": stage })).await;
        assert_refusal(
            &refused,
            BAD_REQUEST,
            &canary_settings_required_for_stage(stage),
            &case,
        );
        assert_eq!(
            deployments_of(&gateway, &api, &case).await,
            before,
            "case {case}: expected the refused call to leave the deployments as they were"
        );

        // The same call CARRYING canary settings deploys to the canary, and the same plain
        // call is accepted once the canary is removed: the refusal is about the share the
        // stage holds, not about the stage.
        let with_canary = create_deployment(
            &gateway,
            &api,
            json!({ "stageName": stage, "canarySettings": { "percentTraffic": 10.0 } }),
        )
        .await;
        assert_accepted(&with_canary, 201, &case);
        let removed = patch(
            &gateway,
            &format!("/restapis/{api}/stages/{stage}"),
            vec![op("remove", "/canarySettings", None)],
        )
        .await;
        assert_accepted(&removed, 200, &case);
        let plain = create_deployment(&gateway, &api, json!({ "stageName": stage })).await;
        assert_accepted(&plain, 201, &case);
        let live = get_stage(&gateway, &api, stage).await;
        assert_eq!(
            live.body["deploymentId"].as_str(),
            Some(string_member(&plain.body, "id", &case).as_str()),
            "case {case}: expected the stage to serve the deployment the plain call created, \
             got {:?}",
            live.body
        );
    }
}
