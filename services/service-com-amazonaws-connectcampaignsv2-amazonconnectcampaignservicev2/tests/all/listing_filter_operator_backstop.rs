// SPDX-License-Identifier: CC0-1.0

//! The HANDLER half of the enum-catalog rule for the one scalar enum member
//! `ListCampaigns` carries of its own: the `operator` of its instance filter.
//!
//! Over the wire the request boundary answers an off-catalog value first — the member
//! targets a modelled enum — so every wire case of that rule
//! (`enum_catalog_is_one_rule.rs`) is answered before `handle` is ever entered. This
//! suite drives `ListCampaigns::handle` DIRECTLY, with no boundary walk in front of it,
//! which is the only layer at which the handler's own check is visible: an operator the
//! model's `InstanceIdFilterOperator` catalog does not hold is the modelled
//! `ValidationException` (HTTP 400) naming the member and its value set, and the value is
//! weighed BEFORE the instance the filter names is resolved, so the refusal is about the
//! operator whether or not that instance is one Campaigns can be used with. The
//! complement is asserted beside it: every operator the catalog DOES hold reaches the
//! instance gate and, for an instance the account holds, is served as the equality
//! filter it is.
//!
//! Without this the one rule has no case at all at the handler layer for this member: a
//! `handle` that stopped weighing the operator would keep every wire suite green while
//! treating any operator as the one the catalog holds.

use std::sync::Arc;

use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::list_campaigns::{
    ListCampaigns, ListCampaignsError, ListCampaignsErrorModeled,
};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::{
    CampaignFilters, InstanceIdFilter, ListCampaignsInput, ListCampaignsOutput,
    INSTANCE_ID_FILTER_OPERATOR_VALUES,
};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::scaffolded::Scaffolded;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::INSTANCE_NOT_ONBOARDED_MESSAGE;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::EmulatedService;
use smithy_server_runtime::{
    EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, OperationError, Service,
};

use super::common::{authorization, create_campaign, router_with_engine, Harness};
use super::enum_catalog_is_one_rule::{expected_message, off_catalog};

/// The region every case signs for; nothing in this rule is region-dependent, so one is
/// enough.
const REGION: &str = "us-west-2";

/// The member path a refusal of the filter's operator names, as
/// `smithy_query(query="operation", operation="ListCampaigns")` reports the request's
/// members: the filter structure, then the member inside it.
const OPERATOR_MEMBER: &str = "filters.instanceIdFilter.operator";

/// A well-formed `InstanceId` (its `^[-_.a-zA-Z0-9]+$`) that no Connect registry holds,
/// so a filter naming it resolves to nothing — which is what makes it the case for
/// "weighed before the instance is resolved".
const UNHELD_INSTANCE: &str = "no-such-connect-instance";

/// One emulator, plus everything a case needs to enter `ListCampaigns::handle` itself:
/// the engine the operation is constructed from, the service whose identity the request
/// context carries, the metadata a call signed for [`REGION`] arrives with, and the
/// instance and campaign a SERVED filtered listing reports.
struct Listing {
    harness: Harness,
    engine: Arc<engine::InMemoryEngine>,
    service: EmulatedService<engine::InMemoryEngine>,
    parts: http::request::Parts,
    /// An instance onboarded to Campaigns in [`REGION`] — the other half of instance
    /// usability a filtered listing asks about.
    instance: String,
    /// The one campaign of [`Self::instance`], minted through `CreateCampaign`.
    campaign: String,
}

impl Listing {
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

    /// `ListCampaigns::handle` with `filter` as the request's whole `filters` member, and
    /// with no filter at all when it is `None` — the handler layer on its own.
    async fn list(
        &self,
        filter: Option<InstanceIdFilter>,
    ) -> Result<ListCampaignsOutput, ListCampaignsError> {
        ListCampaigns::new(Arc::clone(&self.engine))
            .handle(
                ListCampaignsInput {
                    filters: filter.map(|instance_id_filter| CampaignFilters {
                        instance_id_filter: Some(instance_id_filter),
                    }),
                    ..Default::default()
                },
                &self.ctx(),
            )
            .await
    }

    /// [`Self::list`] filtered by `instance` with `operator`, asserting it was REFUSED,
    /// and answering the refusal's status, wire code and message.
    async fn refused(&self, case: &str, instance: &str, operator: &str) -> (u16, String, String) {
        match self
            .list(Some(InstanceIdFilter {
                value: instance.to_string(),
                operator: operator.to_string(),
            }))
            .await
        {
            Ok(output) => panic!("case {case:?}: expected a refusal, got {output:?}"),
            Err(error) => {
                let message = match &error {
                    Scaffolded::Modeled(ListCampaignsErrorModeled::ValidationException(
                        refusal,
                    )) => refusal.message.clone(),
                    other => {
                        panic!("case {case:?}: expected a ValidationException, got {other:?}")
                    }
                };
                (
                    error.http_status(),
                    error.shape_name().to_string(),
                    message,
                )
            }
        }
    }
}

/// The request metadata a call signed for `region` carries: the SigV4 credential scope
/// is where this service reads the region a listing is scoped by
/// (`crate::state::request_region`).
fn signed_request_parts_in(region: &str) -> http::request::Parts {
    let (parts, ()) = http::Request::builder()
        .method("POST")
        .uri("/v2/campaigns-summary")
        .header("authorization", authorization(region))
        .body(())
        .expect("a well-formed request")
        .into_parts();
    parts
}

/// The campaign ids a page reports, in the order it reported them.
fn summary_ids(output: &ListCampaignsOutput) -> Vec<String> {
    output
        .campaign_summary_list
        .iter()
        .flatten()
        .map(|summary| summary.id.clone())
        .collect()
}

/// The handler weighs the filter's operator against the model's catalog itself: every
/// way a value can miss that catalog is the one validation sentence naming the member and
/// its value set, at HTTP 400 under the modelled `ValidationException`, whether the
/// instance the filter names is one the account holds or one nothing answers to — the
/// value is weighed before that instance is resolved — and the refusal writes nothing.
#[tokio::test]
async fn the_handler_refuses_an_operator_its_catalog_leaves_out() {
    let listing = Listing::new("listing-operator-backstop").await;
    let targets = [
        ("an instance onboarded to Campaigns", listing.instance.clone()),
        ("an instance nothing answers to", UNHELD_INSTANCE.to_string()),
    ];

    for (how, operator) in off_catalog(INSTANCE_ID_FILTER_OPERATOR_VALUES) {
        for (named, instance) in &targets {
            let case = format!("the operator as {how}, filtering by {named}");
            let (status, code, message) = listing.refused(&case, instance, &operator).await;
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
                expected_message(OPERATOR_MEMBER, INSTANCE_ID_FILTER_OPERATOR_VALUES),
                "case {case:?}: the refusal was worded {message:?}"
            );
        }
    }

    // Not one of those refusals touched the store: the instance's one campaign is still
    // the whole of the region's listing.
    let case = "the listing after every refusal";
    let served = listing
        .list(None)
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: expected a page, got {error:?}"));
    assert_eq!(
        summary_ids(&served),
        vec![listing.campaign.clone()],
        "case {case:?}: expected only the fixture campaign, got {served:?}"
    );
}

/// Every operator the catalog DOES hold passes the handler's check and reaches the
/// instance the filter names, so the check refuses only what the catalog leaves out: for
/// an instance onboarded to Campaigns the page is that instance's campaigns, and for one
/// nothing answers to the refusal is the instance's, not the operator's — which is what
/// orders the two.
#[tokio::test]
async fn every_operator_the_catalog_holds_reaches_the_instance_the_filter_names() {
    let listing = Listing::new("listing-operator-served").await;

    for operator in INSTANCE_ID_FILTER_OPERATOR_VALUES {
        let case = format!("the declared operator {operator:?} on an onboarded instance");
        let served = listing
            .list(Some(InstanceIdFilter {
                value: listing.instance.clone(),
                operator: (*operator).to_string(),
            }))
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: expected a page, got {error:?}"));
        assert_eq!(
            summary_ids(&served),
            vec![listing.campaign.clone()],
            "case {case:?}: expected the instance's one campaign, got {served:?}"
        );

        let case = format!("the declared operator {operator:?} on an instance nothing answers to");
        let (status, code, message) = listing.refused(&case, UNHELD_INSTANCE, operator).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {message:?}"
        );
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: the refusal carried the wire code {code:?}"
        );
        assert_eq!(
            message, INSTANCE_NOT_ONBOARDED_MESSAGE,
            "case {case:?}: the refusal was worded {message:?}"
        );
    }
}
