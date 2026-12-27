// SPDX-License-Identifier: CC0-1.0

//! The HANDLER half of the enum-catalog rule for the scalar enum member a campaign's
//! communication-limits override carries: its `instanceLimitsHandling`.
//!
//! Over the wire the request boundary answers an off-catalog value first — the member
//! targets a modelled enum — so every wire case of that rule
//! (`enum_catalog_is_one_rule.rs`) is answered before `handle` is ever entered. This
//! suite drives the two operations that WRITE that override, `CreateCampaign` and
//! `UpdateCampaignCommunicationLimits`, DIRECTLY, with no boundary walk in front of
//! them, which is the only layer at which each handler's own check is visible: a handling
//! value the model's `InstanceLimitsHandling` catalog does not hold is the modelled
//! `ValidationException` (HTTP 400) naming the member and its value set, and the value is
//! weighed BEFORE the campaign the request names is resolved, so the refusal is about the
//! handling whether or not that campaign exists.
//!
//! The complement is asserted beside it: every value the catalog DOES hold is written and
//! read back through `DescribeCampaign`, and a config carrying no handling at all is
//! nothing to weigh.
//!
//! Without this the one rule has no case at all at the handler layer for this member: a
//! `handle` that stopped weighing it would keep every wire suite green while storing
//! whatever arrived, which `DescribeCampaign` would then project.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::create_campaign::{
    CreateCampaign, CreateCampaignErrorModeled,
};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::{
    CommunicationLimitsConfig, CreateCampaignInput, UpdateCampaignCommunicationLimitsInput,
    INSTANCE_LIMITS_HANDLING_VALUES,
};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::update_campaign_communication_limits::{
    UpdateCampaignCommunicationLimits, UpdateCampaignCommunicationLimitsErrorModeled,
};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::scaffolded::Scaffolded;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::EmulatedService;
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError, Service,
};

use super::common::{
    authorization, call, create_campaign, describe_campaign, router_with_engine, Harness,
};
use super::enum_catalog_is_one_rule::{expected_message, off_catalog};

/// The region every case signs for; nothing in this rule is region-dependent, so one is
/// enough.
const REGION: &str = "us-west-2";

/// The member path a refusal of the override's handling names, as
/// `smithy_query(query="operation", operation="UpdateCampaignCommunicationLimits")`
/// reports the request's members: the config structure, then the member inside it.
const HANDLING_MEMBER: &str = "communicationLimitsOverride.instanceLimitsHandling";

/// A well-formed `CampaignId` (its `^[-:/a-zA-Z0-9]+$`) that no region holds, so a
/// request naming it resolves to nothing — which is what makes it the case for "weighed
/// before the campaign is resolved".
const UNHELD_CAMPAIGN: &str = "no-such-campaign";

/// One emulator, plus everything a case needs to enter a handler itself: the engine the
/// operations are constructed from, the service whose identity the request context
/// carries, the metadata a call signed for [`REGION`] arrives with, and the onboarded
/// instance and campaign the writes are driven against.
struct Writers {
    harness: Harness,
    engine: Arc<engine::InMemoryEngine>,
    service: EmulatedService<engine::InMemoryEngine>,
    parts: http::request::Parts,
    /// An instance onboarded to Campaigns in [`REGION`] — what a create mints against.
    instance: String,
    /// The one campaign of [`Self::instance`], minted through `CreateCampaign`.
    campaign: String,
}

impl Writers {
    /// An onboarded instance holding exactly one campaign, built through the operations
    /// that OWN those records rather than by writing them into the store.
    async fn new(instance: &str) -> Self {
        let (harness, engine) = router_with_engine();
        let campaign = create_campaign(&harness, REGION, instance, instance, None).await;
        Self {
            service: EmulatedService::new(Arc::clone(&engine)),
            harness,
            engine,
            parts: signed_request_parts_in(REGION),
            instance: instance.to_string(),
            campaign,
        }
    }

    /// The request metadata the handler reads its region from, carried by the context
    /// the framework would hand it.
    fn ctx(&self) -> OperationContext<'_> {
        OperationContext::new(
            &self.parts,
            self.service.definition().identity(),
            EmbeddedEmulator::from_router(MultiServiceRouter::clone(&self.harness)),
        )
    }

    /// `UpdateCampaignCommunicationLimits::handle` replacing `campaign`'s override with a
    /// config carrying `handling`, and carrying no handling at all when it is `None` —
    /// the handler layer on its own. Answers the refusal's status, wire code and message,
    /// or `None` when the call was served.
    async fn update(
        &self,
        case: &str,
        campaign: &str,
        handling: Option<&str>,
    ) -> Option<(u16, String, String)> {
        let outcome = UpdateCampaignCommunicationLimits::new(Arc::clone(&self.engine))
            .handle(
                UpdateCampaignCommunicationLimitsInput {
                    id: campaign.to_string(),
                    communication_limits_override: CommunicationLimitsConfig {
                        all_channel_subtypes: None,
                        instance_limits_handling: handling.map(str::to_string),
                    },
                },
                &self.ctx(),
            )
            .await;
        match outcome {
            Ok(_) => None,
            Err(error) => {
                let message = match &error {
                    Scaffolded::Modeled(
                        UpdateCampaignCommunicationLimitsErrorModeled::ValidationException(refusal),
                    ) => refusal.message.clone(),
                    other => {
                        panic!("case {case:?}: expected a ValidationException, got {other:?}")
                    }
                };
                Some((error.http_status(), error.shape_name().to_string(), message))
            }
        }
    }

    /// `CreateCampaign::handle` minting `name` on this fixture's instance with an
    /// override carrying `handling`, and carrying no handling at all when it is `None`.
    /// Answers the refusal's status, wire code and message, or `None` when the call was
    /// served.
    async fn create(
        &self,
        case: &str,
        name: &str,
        handling: Option<&str>,
    ) -> Option<(u16, String, String)> {
        let outcome = CreateCampaign::new(Arc::clone(&self.engine))
            .handle(
                CreateCampaignInput {
                    name: name.to_string(),
                    connect_instance_id: self.instance.clone(),
                    communication_limits_override: Some(CommunicationLimitsConfig {
                        all_channel_subtypes: None,
                        instance_limits_handling: handling.map(str::to_string),
                    }),
                    ..Default::default()
                },
                &self.ctx(),
            )
            .await;
        match outcome {
            Ok(_) => None,
            Err(error) => {
                let message = match &error {
                    Scaffolded::Modeled(CreateCampaignErrorModeled::ValidationException(
                        refusal,
                    )) => refusal.message.clone(),
                    other => {
                        panic!("case {case:?}: expected a ValidationException, got {other:?}")
                    }
                };
                Some((error.http_status(), error.shape_name().to_string(), message))
            }
        }
    }

    /// What `DescribeCampaign` projects for a campaign's `communicationLimitsOverride`.
    async fn projected_override(&self, campaign: &str, case: &str) -> Value {
        describe_campaign(&self.harness, REGION, campaign, case).await
            ["communicationLimitsOverride"]
            .clone()
    }
}

/// The request metadata a call signed for `region` carries: the SigV4 credential scope
/// is where this service reads the region a write is scoped by
/// (`crate::state::request_region`).
fn signed_request_parts_in(region: &str) -> http::request::Parts {
    let (parts, ()) = http::Request::builder()
        .method("POST")
        .uri("/v2/campaigns")
        .header("authorization", authorization(region))
        .body(())
        .expect("a well-formed request")
        .into_parts();
    parts
}

/// Assert one refusal is the one sentence this rule is worded with.
fn assert_one_sentence(case: &str, refusal: Option<(u16, String, String)>) {
    let Some((status, code, message)) = refusal else {
        panic!("case {case:?}: expected a refusal, got a served call");
    };
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {message:?}"
    );
    assert_eq!(
        code, "ValidationException",
        "case {case:?}: the refusal carried the wire code {code:?}"
    );
    assert_eq!(
        message,
        expected_message(HANDLING_MEMBER, INSTANCE_LIMITS_HANDLING_VALUES),
        "case {case:?}: the refusal was worded {message:?}"
    );
}

/// The communication-limits update weighs the override's handling against the model's
/// catalog itself: every way a value can miss that catalog is the one validation sentence
/// naming the member and its value set, at HTTP 400 under the modelled
/// `ValidationException`, whether the campaign the request names is the one the store
/// holds or one nothing answers to — the value is weighed before that campaign is
/// resolved — and the refusal writes nothing.
#[tokio::test]
async fn the_update_refuses_a_handling_its_catalog_leaves_out() {
    let writers = Writers::new("limits-handling-update").await;
    let targets = [
        ("the campaign the store holds", writers.campaign.clone()),
        ("a campaign nothing answers to", UNHELD_CAMPAIGN.to_string()),
    ];

    for (how, handling) in off_catalog(INSTANCE_LIMITS_HANDLING_VALUES) {
        for (named, campaign) in &targets {
            let case = format!("the handling as {how}, updating {named}");
            let refusal = writers.update(&case, campaign, Some(&handling)).await;
            assert_one_sentence(&case, refusal);
        }
    }

    // Not one of those refusals touched the record: the campaign still overrides no
    // limit at all, which is what it was born holding.
    let case = "the campaign after every refused update";
    let projected = writers.projected_override(&writers.campaign, case).await;
    assert_eq!(
        projected,
        Value::Null,
        "case {case:?}: expected the campaign to still override nothing, got {projected}"
    );
}

/// The campaign create keeps the same contract for the same member of the same config:
/// an off-catalog handling is the one sentence, and the create mints nothing.
#[tokio::test]
async fn the_create_refuses_a_handling_its_catalog_leaves_out() {
    let writers = Writers::new("limits-handling-create").await;

    for (index, (how, handling)) in off_catalog(INSTANCE_LIMITS_HANDLING_VALUES)
        .into_iter()
        .enumerate()
    {
        // A name of its own per row, so a refusal can never be about the name a
        // previous row already took.
        let name = format!("limits-handling-create-{index}");
        let case = format!("the handling as {how}, creating a campaign");
        let refusal = writers.create(&case, &name, Some(&handling)).await;
        assert_one_sentence(&case, refusal);
    }

    // Not one of those refusals minted a campaign: the fixture's is still the whole of
    // the region's listing.
    let case = "the campaigns after every refused create";
    let (status, listed) = call(
        &writers.harness,
        REGION,
        "POST",
        "/v2/campaigns-summary",
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListCampaigns expected 200, got {status} {listed}"
    );
    let ids: Vec<&str> = listed["campaignSummaryList"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary["id"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        ids,
        vec![writers.campaign.as_str()],
        "case {case:?}: expected only the fixture campaign, got {ids:?}"
    );
}

/// Every value the catalog DOES hold passes both handlers' checks and is WRITTEN, so the
/// check refuses only what the catalog leaves out: the update replaces the campaign's
/// override with it and `DescribeCampaign` projects it back, and a config carrying no
/// handling at all is nothing to weigh, which the record represents as no override.
///
/// Driven over every entry of `INSTANCE_LIMITS_HANDLING_VALUES`, the catalog the handlers
/// hold the value against, so a value no refusal case cited is covered too.
#[tokio::test]
async fn every_handling_the_catalog_holds_is_written_and_read_back() {
    let writers = Writers::new("limits-handling-served").await;

    for handling in INSTANCE_LIMITS_HANDLING_VALUES {
        let case = format!("the declared handling {handling:?} through the update");
        let refusal = writers
            .update(&case, &writers.campaign, Some(handling))
            .await;
        assert!(
            refusal.is_none(),
            "case {case:?}: expected the declared value to be served, got {refusal:?}"
        );
        let projected = writers.projected_override(&writers.campaign, &case).await;
        assert_eq!(
            projected,
            json!({"instanceLimitsHandling": handling}),
            "case {case:?}: expected the override to be read back, got {projected}"
        );

        let case = format!("the declared handling {handling:?} through the create");
        let name = format!("limits-handling-served-{handling}");
        let refusal = writers.create(&case, &name, Some(handling)).await;
        assert!(
            refusal.is_none(),
            "case {case:?}: expected the declared value to be served, got {refusal:?}"
        );
    }

    // A config carrying no handling at all overrides nothing, so there is nothing to
    // weigh and nothing left on the record.
    let case = "an override carrying no handling at all";
    let refusal = writers.update(case, &writers.campaign, None).await;
    assert!(
        refusal.is_none(),
        "case {case:?}: expected a config overriding nothing to be served, got {refusal:?}"
    );
    let projected = writers.projected_override(&writers.campaign, case).await;
    assert_eq!(
        projected,
        Value::Null,
        "case {case:?}: expected the campaign to override nothing, got {projected}"
    );
}
