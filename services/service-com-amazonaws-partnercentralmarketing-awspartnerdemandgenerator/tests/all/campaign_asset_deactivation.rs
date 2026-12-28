// SPDX-License-Identifier: CC0-1.0

//! Stopping a campaign asset, over this service's own `rpcv2Cbor` wire.
//!
//! Every assertion here goes through `MultiServiceRouter::dispatch`, so it exercises the
//! same path a real SDK client takes: routing, deserialization, boundary constraint
//! validation, the handler, and error rendering.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * a stop moves the asset it names to `INACTIVE` and leaves the record in place, so the
//!   asset is still readable afterwards and can be started again;
//! * it is safe to repeat: a second stop reports the same thing and writes nothing, under
//!   either form of the campaign identifier;
//! * an asset whose activation PUBLISHED something that is linked to — a document, a banner,
//!   a landing page — is refused with `ConflictException` /
//!   `ASSET_NOT_DEACTIVATABLE` until the campaign has completed, and nothing is written for
//!   the refusal; once the campaign has completed, every category stops;
//! * the stop is authorized on the campaign that holds the asset, so an asset reached
//!   through another campaign, through the other catalog or through a campaign that does
//!   not exist is absent.
//!
//! The catalog is the fixture for which categories a campaign can hold an asset of: the
//! rows are its templates and their blueprints, read off `state::catalog()` rather than
//! restated here.

use std::collections::BTreeSet;
use std::time::SystemTime;

use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::ops::types::{
    BatchCreateCampaignAssetOutput, DeactivateCampaignAssetInput, DeactivateCampaignAssetOutput,
    CAMPAIGN_ASSET_STATE_REASON_VALUES, CAMPAIGN_ASSET_STATE_VALUES,
    DEACTIVATE_CAMPAIGN_ASSET_INPUT_SCHEMA,
};
use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::state;

use super::campaign_assets::{batch_create, read_asset};
use super::campaign_lifecycle::{
    assert_envelope, assert_refusal, close_run_window, create_input, created_id, effective_templates,
    expected_arn, read_campaign, Answer, Emulator, CATALOG, OTHER_CATALOG,
};

/// `CampaignAssetState` of an asset that is not live, which is where a stop leaves one.
const INACTIVE: &str = "INACTIVE";

/// `CampaignAssetState` of a live asset — where a completed activation leaves one, and
/// what this suite writes into the store to have an asset to stop.
const ACTIVE: &str = "ACTIVE";

/// `CampaignState` of a campaign with at least one live asset, and of one with none:
/// derived from the assets on every read, which is how a stop is visible on the campaign.
const CAMPAIGN_ACTIVE: &str = "ACTIVE";
const CAMPAIGN_DRAFT: &str = "DRAFT";

/// `ConflictException$Reason` for a stop that has to wait for the campaign to complete, as
/// `DeactivateCampaignAsset` names it.
const ASSET_NOT_DEACTIVATABLE: &str = "ASSET_NOT_DEACTIVATABLE";

/// The asset categories whose activation arms something that happens later, so a stop
/// withdraws it at any point in the campaign's run window.
///
/// Written out here rather than asked of the implementation, from the operation's own
/// documentation (`smithy_query(query="doc",shape="DeactivateCampaignAsset")`): "an email's
/// scheduled send is withdrawn, a social post is removed before it publishes", while "a
/// document, a banner or a landing page is **refused** with `ASSET_NOT_DEACTIVATABLE` until
/// the campaign has completed". Every other member of `CampaignAssetTemplateType` therefore
/// waits.
const WITHDRAWN_AT_ANY_TIME: [&str; 2] = ["EMAIL", "SOCIAL_POST"];

/// A `CampaignId` of the modelled form that nothing minted.
const UNMINTED_CAMPAIGN_ID: &str = "camp-0000000000001";

/// A `CampaignAssetId` of the modelled form that nothing minted.
const UNMINTED_ASSET_ID: &str = "ast-0000000000001";

/// `DeactivateCampaignAsset` for one asset of one campaign.
async fn deactivate(emulator: &Emulator, catalog: &str, identifier: &str, asset_id: &str) -> Answer {
    emulator
        .call(
            "DeactivateCampaignAsset",
            DEACTIVATE_CAMPAIGN_ASSET_INPUT_SCHEMA,
            &DeactivateCampaignAssetInput {
                catalog: catalog.to_string(),
                campaign_identifier: identifier.to_string(),
                campaign_asset_identifier: asset_id.to_string(),
            },
        )
        .await
}

/// Instantiate one blueprint of the campaign's bound template and answer the asset's id.
async fn instantiate(
    emulator: &Emulator,
    case: &str,
    campaign_id: &str,
    blueprint_id: &str,
) -> String {
    let answered = batch_create(
        emulator,
        CATALOG,
        campaign_id,
        &[blueprint_id.to_string()],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: BatchCreateCampaignAsset expected 200, got {} with body {}",
        answered.status,
        answered.render()
    );
    answered
        .output::<BatchCreateCampaignAssetOutput>(case)
        .successful
        .unwrap_or_default()
        .first()
        .map(|result| result.id.clone())
        .unwrap_or_else(|| panic!("case {case:?}: no asset was instantiated for {blueprint_id}"))
}

/// Assert `answered` is the stop of `asset_id`, reporting it as no longer live.
fn assert_stopped(case: &str, answered: &Answer, asset_id: &str) {
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected 200, got {} with body {}",
        answered.status,
        answered.render()
    );
    assert_envelope(case, answered);
    let output = answered.output::<DeactivateCampaignAssetOutput>(case);
    assert_eq!(
        (output.id.as_str(), output.state.as_str()),
        (asset_id, INACTIVE),
        "case {case:?}: expected the stopped asset reported as {INACTIVE}, got {output:?}"
    );
    assert!(
        output
            .last_activation_status
            .as_deref()
            .is_none_or(attempt_status),
        "case {case:?}: LastActivationStatus must be a value the model declares, got {output:?}"
    );
    assert!(
        output
            .state_reason
            .as_deref()
            .is_none_or(|reason| CAMPAIGN_ASSET_STATE_REASON_VALUES.contains(&reason)),
        "case {case:?}: StateReason must be a value the model declares, got {output:?}"
    );
}

/// Whether `status` is a value the modelled `AttemptStatus` declares.
fn attempt_status(status: &str) -> bool {
    service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::ops::types::ATTEMPT_STATUS_VALUES
        .contains(&status)
}

/// Leave one stored asset live, as a completed activation would — this slice has no
/// activation of its own, and `CampaignAssetState` is the only input to the rules under
/// test here, so an asset the store holds as `ACTIVE` is exactly what one would be.
fn set_live(emulator: &Emulator, case: &str, campaign_id: &str, asset_id: &str) {
    let store =
        state::service_state(&*emulator.engine).expect("the service's store is mounted here");
    let mut guard = store.lock();
    let campaign = guard
        .campaign_mut(CATALOG, campaign_id)
        .unwrap_or_else(|| panic!("case {case:?}: campaign {campaign_id} is not in the store"));
    let asset = campaign
        .assets
        .iter_mut()
        .find(|asset| asset.id == asset_id)
        .unwrap_or_else(|| panic!("case {case:?}: asset {asset_id} is not in the store"));
    asset.state = ACTIVE.to_string();
}

/// The state and the last-changed instant the STORE holds for one asset, or `None` when it
/// holds no such asset — what a call persisted, read beside what it reported.
fn stored_asset(
    emulator: &Emulator,
    campaign_id: &str,
    asset_id: &str,
) -> Option<(String, SystemTime)> {
    let store =
        state::service_state(&*emulator.engine).expect("the service's store is mounted here");
    let guard = store.lock();
    guard
        .campaign(CATALOG, campaign_id)
        .and_then(|campaign| campaign.asset(asset_id))
        .map(|asset| (asset.state.clone(), asset.updated_at))
}

/// The state the store holds for one asset, failing the case when it holds none.
fn stored_state(emulator: &Emulator, case: &str, campaign_id: &str, asset_id: &str) -> String {
    stored_asset(emulator, campaign_id, asset_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store no longer holds asset {asset_id}"))
        .0
}

/// RULE: a stop leaves the asset it names not live and still stored, waits for the campaign
/// to complete where the asset published something that is linked to, and is safe to repeat.
#[tokio::test]
async fn a_stop_leaves_the_asset_inactive_and_still_stored() {
    let emulator = Emulator::new();
    for state_value in [INACTIVE, ACTIVE] {
        assert!(
            CAMPAIGN_ASSET_STATE_VALUES.contains(&state_value),
            "{state_value:?} is not a value the modelled CampaignAssetState declares \
             ({CAMPAIGN_ASSET_STATE_VALUES:?})"
        );
    }
    // The rows are the catalog's own: every blueprint of every template a partner can see,
    // so they differ along the asset CATEGORY the rule turns on. Each row is then driven
    // through the other two things the rule generalises over — the asset's state when the
    // stop arrives, and whether the campaign's run window has closed.
    let mut categories: BTreeSet<&str> = BTreeSet::new();
    for template in effective_templates() {
        for blueprint in template.asset_templates {
            let case = format!("{} of {}", blueprint.id, template.id);
            let case = case.as_str();
            categories.insert(blueprint.asset_type);
            let withdrawable = WITHDRAWN_AT_ANY_TIME.contains(&blueprint.asset_type);

            let campaign_id = created_id(&emulator, case, &create_input(case, template.id)).await;
            let asset_id = instantiate(&emulator, case, &campaign_id, blueprint.id).await;
            let refused_message = format!(
                "Campaign asset {asset_id} cannot be deactivated until campaign {campaign_id} \
                 has completed. Update it and activate it again to change what it published."
            );

            // An asset that is not live, on a campaign that can still activate it: the stop
            // either confirms it is not live, or waits for the campaign to complete.
            let answered = deactivate(&emulator, CATALOG, &campaign_id, &asset_id).await;
            if withdrawable {
                assert_stopped(case, &answered, &asset_id);
            } else {
                assert_refusal(case, &answered, 409, "ConflictException", &refused_message);
                assert!(
                    answered.mentions(ASSET_NOT_DEACTIVATABLE),
                    "case {case:?}: expected the reason {ASSET_NOT_DEACTIVATABLE}, got {}",
                    answered.render()
                );
            }
            // "Does not delete the asset record": the asset is still readable either way.
            assert_eq!(
                read_asset(&emulator, case, &campaign_id, &asset_id)
                    .await
                    .state,
                INACTIVE,
                "case {case:?}: the asset stays stored and not live"
            );

            // A live asset, on a campaign that can still activate it.
            set_live(&emulator, case, &campaign_id, &asset_id);
            assert_eq!(
                read_campaign(&emulator, case, &campaign_id).await.state,
                CAMPAIGN_ACTIVE,
                "case {case:?}: a campaign with a live asset reports itself as live"
            );
            let answered = deactivate(&emulator, CATALOG, &campaign_id, &asset_id).await;
            if withdrawable {
                assert_stopped(case, &answered, &asset_id);
                assert_eq!(
                    stored_state(&emulator, case, &campaign_id, &asset_id),
                    INACTIVE,
                    "case {case:?}: the stop is persisted, not only reported"
                );
                assert_eq!(
                    read_campaign(&emulator, case, &campaign_id).await.state,
                    CAMPAIGN_DRAFT,
                    "case {case:?}: a campaign whose last live asset was stopped is no longer live"
                );

                // "Safe to repeat": the same answer, under the ARN form of the identifier,
                // and nothing written for the repeat.
                let before = stored_asset(&emulator, &campaign_id, &asset_id);
                let again = deactivate(
                    &emulator,
                    CATALOG,
                    &expected_arn(CATALOG, &campaign_id),
                    &asset_id,
                )
                .await;
                assert_stopped(case, &again, &asset_id);
                assert_eq!(
                    stored_asset(&emulator, &campaign_id, &asset_id),
                    before,
                    "case {case:?}: a repeat of a stop leaves the record exactly as it stands"
                );
            } else {
                assert_refusal(case, &answered, 409, "ConflictException", &refused_message);
                assert_eq!(
                    stored_state(&emulator, case, &campaign_id, &asset_id),
                    ACTIVE,
                    "case {case:?}: a refused stop writes nothing"
                );
            }

            // Once the campaign has completed, every category stops: "a completed campaign
            // can't activate anything again", so the removal is allowed and permanent.
            set_live(&emulator, case, &campaign_id, &asset_id);
            close_run_window(&emulator, &campaign_id);
            let answered = deactivate(&emulator, CATALOG, &campaign_id, &asset_id).await;
            assert_stopped(case, &answered, &asset_id);
            assert_eq!(
                stored_state(&emulator, case, &campaign_id, &asset_id),
                INACTIVE,
                "case {case:?}: the stop of a completed campaign's asset is persisted"
            );
            assert_eq!(
                read_asset(&emulator, case, &campaign_id, &asset_id)
                    .await
                    .state,
                INACTIVE,
                "case {case:?}: the asset record survives the removal of what it published"
            );
        }
    }

    // The rows above covered an asset of every category the catalog lets a campaign hold,
    // and both sides of the rule.
    assert!(
        categories
            .iter()
            .any(|category| WITHDRAWN_AT_ANY_TIME.contains(category))
            && categories
                .iter()
                .any(|category| !WITHDRAWN_AT_ANY_TIME.contains(category)),
        "the catalog must offer an asset that is withdrawn at any time and one that waits \
         for the campaign, got {categories:?}"
    );
}

/// RULE: an asset "lives under a campaign", so a stop is authorized on the campaign the
/// request names — one reached through any other campaign, or through a campaign that does
/// not exist, is absent.
#[tokio::test]
async fn a_stop_is_authorized_on_the_campaign_that_holds_the_asset() {
    let emulator = Emulator::new();
    let template = effective_templates()[0];
    let blueprint = template.asset_templates[0];
    let owner = created_id(&emulator, "the owning campaign", &create_input("owner", template.id))
        .await;
    let other = created_id(&emulator, "another campaign", &create_input("other", template.id)).await;
    let asset_id = instantiate(&emulator, "the owning campaign", &owner, blueprint.id).await;
    let deleted = created_id(&emulator, "a campaign to delete", &create_input("deleted", template.id))
        .await;
    assert_eq!(
        emulator.delete(CATALOG, &deleted).await.status,
        200,
        "the campaign is deleted before it is named"
    );

    // Every way of naming a campaign that holds nothing of this store.
    for (case, catalog, identifier) in [
        ("an id nothing minted", CATALOG, UNMINTED_CAMPAIGN_ID.to_string()),
        ("the owning campaign in the other catalog", OTHER_CATALOG, owner.clone()),
        (
            "an ARN read in the other catalog",
            CATALOG,
            expected_arn(OTHER_CATALOG, &owner),
        ),
        ("a campaign that was deleted", CATALOG, deleted.clone()),
    ] {
        assert_refusal(
            case,
            &deactivate(&emulator, catalog, &identifier, &asset_id).await,
            404,
            "ResourceNotFoundException",
            &format!("Campaign {identifier} does not exist."),
        );
    }

    // And every way of naming an asset the campaign does not hold.
    for (case, identifier, asset) in [
        ("an asset id nothing minted", owner.clone(), UNMINTED_ASSET_ID.to_string()),
        ("an asset of another campaign", other.clone(), asset_id.clone()),
    ] {
        assert_refusal(
            case,
            &deactivate(&emulator, CATALOG, &identifier, &asset).await,
            404,
            "ResourceNotFoundException",
            &format!("Campaign asset {asset} does not exist."),
        );
    }

    // Nothing of the refused calls reached the asset the owning campaign does hold.
    assert_eq!(
        stored_state(&emulator, "the owning campaign", &owner, &asset_id),
        INACTIVE,
        "a refused stop leaves the asset it never reached alone"
    );
}
