// SPDX-License-Identifier: CC0-1.0

//! What a patch-group deregister does with a `BaselineId` of a form Patch Manager names a
//! baseline by that names no baseline reachable through the endpoint.
//!
//! RULE under test: `DeregisterPatchBaselineForPatchGroup` acts ON a baseline and models exactly
//! two errors (`smithy_query(query="operation",
//! operation="DeregisterPatchBaselineForPatchGroup")`: `InvalidResourceId` at HTTP 400 and
//! `InternalServerError` at HTTP 500), so a reference no baseline of this endpoint stands behind
//! is refused 400 `InvalidResourceId` — a shape carrying no member at all, so the error code is
//! the whole of the body and no message travels with it — and nothing is taken away: the
//! registration the group really holds is still reported afterwards. The other side of the rule
//! is the same call against a baseline the endpoint DOES hold, which is served and reports the
//! two values the request named.
//!
//! The rows differ along the WAY the reference misses — which minted id it is, the hexadecimal
//! edges of that id's digits, the bare and the ARN spelling of one, and an ARN naming another
//! Region, another account, another service or another resource type — and along whether a
//! baseline stands behind it at all.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — and the baseline and the pairing every row reads around
//! were created here, so each answer is computed from persisted state.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call_in_region, error_code, router, ACCOUNT, REGION};

/// A second endpoint, so a row can name this Region's baseline through another Region's ARN.
const OTHER_REGION: &str = "eu-central-1";

/// An account that is not the one these calls are signed for, so a row can name the held
/// baseline under somebody else's ARN.
const OTHER_ACCOUNT: &str = "210987654321";

/// The patch group every row names: inside `PatchGroup`'s published band
/// (`smithy_query(query="shape", shape="PatchGroup")`: `length 1..256`).
const PATCH_GROUP: &str = "payments fleet";

/// The error class a reference no baseline stands behind is refused with.
const INVALID_RESOURCE_ID: &str = "InvalidResourceId";

/// The ARN of the patch baseline `baseline_id` names in `region`, the form Patch Manager names
/// one by (`arn:aws:ssm:<region>:<account>:patchbaseline/<id>`).
fn baseline_arn(region: &str, baseline_id: &str) -> String {
    format!("arn:aws:ssm:{region}:{ACCOUNT}:patchbaseline/{baseline_id}")
}

/// `CreatePatchBaseline` at [`REGION`]'s endpoint, asserting it succeeded and answering the
/// `BaselineId` it minted. The body names an approved patch because a baseline has to approve
/// something (see `all/patch_baseline_approval_coverage.rs`).
async fn create_baseline(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, response) = call_in_region(
        router,
        REGION,
        "CreatePatchBaseline",
        &json!({
            "Name": name,
            "OperatingSystem": "WINDOWS",
            "ApprovedPatches": ["KB2124261"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: CreatePatchBaseline {name:?} must succeed, got {status} {response}"
    );
    response["BaselineId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a create reports a BaselineId, got {response}"))
        .to_string()
}

/// One `DeregisterPatchBaselineForPatchGroup` of [`PATCH_GROUP`] against `reference`.
async fn deregister(router: &MultiServiceRouter, reference: &str) -> (u16, Value) {
    call_in_region(
        router,
        REGION,
        "DeregisterPatchBaselineForPatchGroup",
        &json!({ "BaselineId": reference, "PatchGroup": PATCH_GROUP }),
    )
    .await
}

/// The patch groups `GetPatchBaseline` reports as included in the baseline `baseline_id`:
/// "Patch groups included in the patch baseline" — the projection of the registrations that
/// name it, which is what a deregister takes away.
async fn patch_groups_of(router: &MultiServiceRouter, case: &str, baseline_id: &str) -> Vec<String> {
    let (status, response) = call_in_region(
        router,
        REGION,
        "GetPatchBaseline",
        &json!({ "BaselineId": baseline_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: GetPatchBaseline {baseline_id:?} must succeed, got {status} {response}"
    );
    response["PatchGroups"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: a baseline read reports PatchGroups, got {response}"))
        .iter()
        .filter_map(|group| group.as_str().map(str::to_string))
        .collect()
}

/// RULE: every reference no baseline of this endpoint stands behind is refused 400
/// `InvalidResourceId` with no message member and takes nothing away, while the baseline the
/// endpoint holds the pairing under is served and takes it away.
#[tokio::test]
async fn a_deregister_of_a_baseline_this_endpoint_holds_none_of_is_an_invalid_resource_id() {
    let router = router();
    let held = create_baseline(&router, "the held baseline", "Deregister.Unresolvable").await;
    let other_held = create_baseline(&router, "a second held baseline", "Deregister.Bystander").await;
    let (status, registered) = call_in_region(
        &router,
        REGION,
        "RegisterPatchBaselineForPatchGroup",
        &json!({ "BaselineId": held, "PatchGroup": PATCH_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the pairing every row reads around must be registered, got {status} {registered}"
    );

    // The held id with its last hexadecimal digit moved: as well formed as the held one, and
    // minted by nothing.
    let mut near_miss: Vec<char> = held.chars().collect();
    let last = near_miss.len() - 1;
    near_miss[last] = if near_miss[last] == 'f' { '0' } else { 'f' };
    let near_miss: String = near_miss.into_iter().collect();

    // (case, the reference the deregister names). Every row is a form Patch Manager names a
    // baseline by — the id it mints (`pb-` and seventeen lowercase hexadecimal digits) or an ARN
    // — so each one reaches the resolution rather than being refused for its spelling.
    let rows: Vec<(&str, String)> = vec![
        (
            "a minted id at the low edge of the hexadecimal digits",
            format!("pb-{}", "0".repeat(17)),
        ),
        (
            "a minted id at the high edge of those digits",
            format!("pb-{}", "f".repeat(17)),
        ),
        (
            "a minted id of mixed digits nothing is held under",
            "pb-7f3b2a194c5d4e6f8".to_string(),
        ),
        ("the held id with one digit moved", near_miss.clone()),
        (
            "the ARN of a minted id at the high edge",
            baseline_arn(REGION, &format!("pb-{}", "f".repeat(17))),
        ),
        (
            "the ARN of the held id with one digit moved",
            baseline_arn(REGION, &near_miss),
        ),
        (
            "the held baseline's id at another Region's ARN",
            baseline_arn(OTHER_REGION, &held),
        ),
        (
            "the held baseline's id in another account's ARN",
            format!("arn:aws:ssm:{REGION}:{OTHER_ACCOUNT}:patchbaseline/{held}"),
        ),
        (
            "the held baseline's id under another service's ARN",
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:patchbaseline/{held}"),
        ),
        (
            "an ARN of another resource type carrying the held id",
            format!("arn:aws:ssm:{REGION}:{ACCOUNT}:document/{held}"),
        ),
    ];

    for (case, reference) in &rows {
        let (status, response) = deregister(&router, reference).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, INVALID_RESOURCE_ID),
            "case {case:?}: expected 400 {INVALID_RESOURCE_ID} for {reference:?}, got {status} \
             {response}"
        );
        // The shape declares no member at all, so the refusal states the code and nothing else:
        // no message, and no pairing reported back.
        assert!(
            response["Message"].is_null(),
            "case {case:?}: the refusal carries no Message member, got {response}"
        );
        assert!(
            response["BaselineId"].is_null() && response["PatchGroup"].is_null(),
            "case {case:?}: a refusal reports no pairing, got {response}"
        );
        // Nothing was taken away: the group is still included in the baseline it was registered
        // with.
        let included = patch_groups_of(&router, case, &held).await;
        assert_eq!(
            included,
            vec![PATCH_GROUP.to_string()],
            "case {case:?}: the refused deregister leaves the pairing in place, got {included:?}"
        );
    }

    // The other side of the rule, first half: a baseline this endpoint DOES hold is resolved, so
    // the call is served — and it takes away the pairing of THAT baseline, which this group has
    // none of, so the registration it really holds survives.
    let (status, response) = deregister(&router, &other_held).await;
    assert_eq!(
        (status, response["BaselineId"].as_str(), response["PatchGroup"].as_str()),
        (200, Some(other_held.as_str()), Some(PATCH_GROUP)),
        "case a held baseline the group is not registered with: the deregister is served and \
         reports the two values the request named, got {status} {response}"
    );
    let included = patch_groups_of(&router, "a held bystander baseline", &held).await;
    assert_eq!(
        included,
        vec![PATCH_GROUP.to_string()],
        "case a held baseline the group is not registered with: the pairing of the other \
         baseline stays, got {included:?}"
    );

    // Second half: the baseline the pairing IS held under takes it away, so the baseline then
    // includes the group no more.
    let (status, response) = deregister(&router, &held).await;
    assert_eq!(
        (status, response["BaselineId"].as_str()),
        (200, Some(held.as_str())),
        "case the baseline the pairing is held under: the deregister is served, got {status} \
         {response}"
    );
    let included = patch_groups_of(&router, "the pairing taken away", &held).await;
    assert!(
        included.is_empty(),
        "case the pairing taken away: the baseline includes the group no more, got {included:?}"
    );
}
