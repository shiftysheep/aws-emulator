// SPDX-License-Identifier: CC0-1.0

//! The region a request is served in and the region a minted campaign ARN is rooted in
//! are ONE decision, driven through an operation that makes each of them.
//!
//! The rule under test: a region value this service is handed is the Region it serves the
//! request in, and the Region the ARNs it mints while serving it are rooted in, only while
//! that value is a Region this service's own ARNs can carry, and the service's default
//! Region otherwise — one decision, so the region a campaign RECORD is filed under and the
//! region the ARN of that record NAMES can never be two different Regions.
//!
//! Each row drives `CreateCampaign`, which mints the ARN, and `ListCampaigns`, which only
//! resolves the region its records live in — the two callers of that decision — and asserts
//! that the Region the minted ARN names is the Region whose listing reports the record, and
//! that the request's own scope reaches that same listing.
//!
//! The rows differ along what a credential-scope region can differ by: its separator, its
//! case, how many fields it has, the width of its trailing ordinal and its length either
//! side of the published label bound.

use serde_json::json;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::DEFAULT_REGION;

use super::common::{call, onboard_instance, router, Harness};

/// The credential-scope regions the cases run over, as `(case, signed scope, the Region
/// the service serves that scope in)`.
///
/// The served Region is spelled out per row rather than computed, so the table states the
/// rule rather than restating the code: a scope of the grammar `Arn`'s `@pattern` states
/// for the Region field (`[a-z]{2}-[a-z]+-\d{1,2}`, within the `[a-z0-9-]{1,20}` label
/// bound `service_common::arn::region_label` reads a Region under — see
/// `smithy_query(query="shape", shape="Arn")`) is served as itself, and every other scope
/// is served in the default Region.
fn scopes() -> Vec<(&'static str, String, String)> {
    // `us-` and `-1` are five of the characters a three-field label spends, so the middle
    // field fills the rest of the bound, which is stated once in
    // `service_common::arn::MAX_REGION_LENGTH`.
    let bound = ::service_common::arn::MAX_REGION_LENGTH;
    let at_bound = format!("us-{}-1", "w".repeat(bound - 5));
    let past_bound = format!("us-{}-1", "w".repeat(bound - 4));
    vec![
        (
            "a region of the partition",
            "eu-west-3".to_string(),
            "eu-west-3".to_string(),
        ),
        (
            "a two-digit ordinal",
            "ap-northeast-11".to_string(),
            "ap-northeast-11".to_string(),
        ),
        ("the label bound itself", at_bound.clone(), at_bound),
        (
            "one character past the label bound",
            past_bound,
            DEFAULT_REGION.to_string(),
        ),
        (
            "underscores for dashes",
            "eu_west_3".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            "upper case",
            "EU-WEST-3".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            "four fields",
            "us-gov-west-1".to_string(),
            DEFAULT_REGION.to_string(),
        ),
        (
            "an ordinal of three digits",
            "eu-west-300".to_string(),
            DEFAULT_REGION.to_string(),
        ),
    ]
}

/// The Region field of `arn`, read through the shared ARN parse rather than by counting
/// colons here.
fn region_of(arn: &str, case: &str) -> String {
    ::service_common::arn::parse(arn)
        .unwrap_or_else(|| panic!("case {case:?}: {arn:?} is not a well-formed resource ARN"))
        .region
        .to_string()
}

/// `CreateCampaign` signed for `scope`, handing back the minted `(id, arn)`.
async fn create_campaign(
    router: &Harness,
    scope: &str,
    instance: &str,
    name: &str,
    case: &str,
) -> (String, String) {
    let (status, body) = call(
        router,
        scope,
        "PUT",
        "/v2/campaigns",
        &json!({
            "name": name,
            "connectInstanceId": instance,
            // `outboundMode` and `defaultOutboundConfig` are both required by the model.
            "channelSubtypeConfig": {
                "telephony": {
                    "outboundMode": {"agentless": {}},
                    "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"}
                }
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCampaign expected 200, got {status} {body}"
    );
    (
        body["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no minted id: {body}"))
            .to_string(),
        body["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no minted arn: {body}"))
            .to_string(),
    )
}

/// The `(id, arn)` pairs `ListCampaigns` reports to a caller signing for `scope`,
/// asserting the listing succeeded — the operation that makes the region decision for the
/// records a request resolves in, and mints no ARN of its own.
async fn listed(router: &Harness, scope: &str, case: &str) -> Vec<(String, String)> {
    let (status, body) = call(router, scope, "POST", "/v2/campaigns-summary", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListCampaigns signed for {scope:?} expected 200, got {status} {body}"
    );
    body["campaignSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListCampaigns returned no list: {body}"))
        .iter()
        .map(|summary| {
            (
                summary["id"].as_str().unwrap_or("<no id>").to_string(),
                summary["arn"].as_str().unwrap_or("<no arn>").to_string(),
            )
        })
        .collect()
}

/// A campaign is filed under the very Region its minted ARN names, whatever the credential
/// scope that created it spelled.
#[tokio::test]
async fn a_campaign_is_filed_under_the_region_its_minted_arn_names() {
    let router = router();
    let instance = "one-region-decision-instance";

    for (index, (case, scope, served)) in scopes().into_iter().enumerate() {
        // The create resolves its instance in the Region the scope is SERVED in, so the
        // instance is onboarded there; the step is idempotent, so rows sharing a served
        // Region pay the onboarding wait once.
        onboard_instance(&router, &served, instance).await;

        // A campaign name identifies a campaign within its instance, so each row mints one
        // of its own.
        let name = format!("one region decision {index}");
        let (id, arn) = create_campaign(&router, &scope, instance, &name, case).await;

        let arn_region = region_of(&arn, case);
        assert_eq!(
            arn_region, served,
            "case {case:?}: expected the minted ARN to be rooted in {served:?}, got {arn:?}"
        );

        // The decision the listing makes: the record is reported by the endpoint of the
        // Region its own ARN names.
        let listed_in_arn_region = listed(&router, &arn_region, case).await;
        assert!(
            listed_in_arn_region.contains(&(id.clone(), arn.clone())),
            "case {case:?}: expected ListCampaigns in {arn_region:?} — the Region {arn:?} names — \
             to report the campaign it belongs to, got {listed_in_arn_region:?}"
        );

        // And the scope that created it reaches that same listing, because both calls make
        // the one decision about the region text they were handed.
        let listed_in_scope = listed(&router, &scope, case).await;
        assert_eq!(
            listed_in_scope, listed_in_arn_region,
            "case {case:?}: expected the scope {scope:?} and the ARN's Region {arn_region:?} to \
             list one and the same set of campaigns"
        );
    }
}

/// `ListCampaigns` resolves its records in the served Region alone: a campaign created
/// under a scope that is no Region of the grammar is reported by the default Region's
/// listing, and not by a listing of some other Region of the partition.
#[tokio::test]
async fn a_served_region_lists_only_its_own_records() {
    let router = router();
    let instance = "served-region-listing-instance";
    let elsewhere = "ca-central-1";
    onboard_instance(&router, DEFAULT_REGION, instance).await;

    let case = "a scope that is no Region of the grammar";
    let (id, arn) = create_campaign(&router, "eu_west_3", instance, "served listing", case).await;

    assert_eq!(
        region_of(&arn, case),
        DEFAULT_REGION,
        "case {case:?}: expected the minted ARN to be rooted in {DEFAULT_REGION}, got {arn:?}"
    );
    let listed_in_default = listed(&router, DEFAULT_REGION, case).await;
    assert!(
        listed_in_default
            .iter()
            .any(|(listed_id, _)| listed_id == &id),
        "case {case:?}: expected {DEFAULT_REGION} to list the campaign it served, got \
         {listed_in_default:?}"
    );
    let listed_elsewhere = listed(&router, elsewhere, case).await;
    assert_eq!(
        listed_elsewhere,
        Vec::<(String, String)>::new(),
        "case {case:?}: expected {elsewhere} to hold no record of a campaign served in \
         {DEFAULT_REGION}, got {listed_elsewhere:?}"
    );
}
