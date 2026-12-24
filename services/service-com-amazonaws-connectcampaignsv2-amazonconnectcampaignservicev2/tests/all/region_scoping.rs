// SPDX-License-Identifier: CC0-1.0

//! Regional scoping of every resource this service holds, end to end over the wire.
//!
//! Every case drives real HTTP through the router the production entrypoint serves, so
//! each assertion exercises the restJson1 wire protocol, the modelled constraints and
//! the handler together. The one rule under test: a campaign and a Connect instance
//! configuration belong to the region of the credential scope the request that created
//! them was signed for, so every lookup, listing and write resolves inside that region
//! alone — a resource created through one region's endpoint is absent from another
//! region's listings, its id and its ARN resolve to nothing there, and no call through
//! another region's endpoint changes it.
//!
//! Each case spans a TABLE of region pairs rather than one recorded pair, and the
//! operation tables below cover every implemented operation that addresses a campaign
//! by its `{id}` label, every one that addresses a Connect instance by its
//! `{connectInstanceId}` label — the start of the onboarding job, which CREATES the
//! configuration the others resolve, through its own case rather than through the
//! refusal table — and both tag operations, which address a campaign by ARN. Each
//! table's membership is read back out of `smithy-model/` and asserted there, so an
//! operation the model binds to one of those labels cannot go uncensused.
//!
//! The per-region stores are bounded, and the second rule here is about WHICH bound a
//! refusal reports: the store's region ceiling and a region's own per-resource ceiling
//! are two different things being full, so every bounded write names the one that
//! actually stopped it and never a figure the store has not reached.

use std::collections::BTreeMap;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::{
    EncryptionConfig, IntegrationConfig, LambdaIntegrationConfig,
};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    campaign_arn, region_ceiling_message, CampaignState,
    ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State, InsertRejected,
    IntegrationPutRefused, OnboardingStartRefused, StoredCampaign, MAX_ONBOARDED_INSTANCES,
    MAX_REGIONS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    call, error_code, error_message, onboard_instance, router, router_with_engine, Harness,
};

/// The region pairs every case runs over: `(case, home, other)`, where `home` is the
/// region a resource is created in and `other` the region whose endpoint must not see
/// it. The rows differ along what a region name can differ along — continent, partition
/// geography, and a neighbour whose name differs only in its trailing digit — since the
/// rule is about the credential scope as a whole and not about any one region.
fn region_pairs() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("different continents", "us-east-1", "eu-west-1"),
        ("europe and asia pacific", "eu-central-1", "ap-southeast-2"),
        ("same country, opposite coasts", "us-west-2", "us-east-2"),
        ("names differing in one digit", "us-east-1", "us-east-2"),
    ]
}

/// A minimal telephony `channelSubtypeConfig`: `outboundMode` and
/// `defaultOutboundConfig` are both required by the model.
fn telephony_config() -> Value {
    json!({
        "telephony": {
            "outboundMode": {"agentless": {}},
            "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"}
        }
    })
}

/// Start the onboarding job for `instance` in each of `regions` and wait for each to
/// report SUCCEEDED, so every instance is a campaign target in its region by the time
/// this returns. The wait is on the CONDITION and not on a span of the clock: the shared
/// helper reads the job's reported status again until it has settled, under a deadline
/// generous enough that a loaded host reaches it too.
async fn onboard(router: &Harness, regions: &[&str], instance: &str) {
    for region in regions {
        // Onboarding resolves the `connectInstanceId` against the account's Connect
        // instance registry, which is the account's and not one region's, so one
        // registration serves every region's onboarding call.
        onboard_instance(router, region, instance).await;
    }
}

/// `CreateCampaign` in `region`, asserting it succeeded, and handing back
/// `(id, arn)`.
async fn create_campaign(
    router: &MultiServiceRouter,
    region: &str,
    instance: &str,
    name: &str,
) -> (String, String) {
    let (status, body) = call(
        router,
        region,
        "PUT",
        "/v2/campaigns",
        &json!({
            "name": name,
            "connectInstanceId": instance,
            "channelSubtypeConfig": telephony_config(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {region:?}/{name:?}: CreateCampaign expected 200, got {status} {body}"
    );
    (
        body["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {region:?}/{name:?}: no minted id: {body}"))
            .to_string(),
        body["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {region:?}/{name:?}: no minted arn: {body}"))
            .to_string(),
    )
}

/// The campaign ids `ListCampaigns` reports to a caller signing for `region`, sorted so
/// a mismatch prints deterministically.
async fn listed_ids(router: &MultiServiceRouter, region: &str, case: &str) -> Vec<String> {
    let (status, body) = call(router, region, "POST", "/v2/campaigns-summary", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListCampaigns in {region} expected 200, got {status} {body}"
    );
    let mut ids: Vec<String> = body["campaignSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListCampaigns returned no list: {body}"))
        .iter()
        .map(|summary| {
            summary["id"]
                .as_str()
                .unwrap_or("<no id>")
                .to_string()
        })
        .collect();
    ids.sort();
    ids
}

/// The `state` `GetCampaignState` reports for `id` in `region`, asserting the read
/// succeeded.
async fn campaign_state(
    router: &MultiServiceRouter,
    region: &str,
    id: &str,
    case: &str,
) -> String {
    let (status, body) = call(
        router,
        region,
        "GET",
        &format!("/v2/campaigns/{id}/state"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCampaignState in {region} expected 200, got {status} {body}"
    );
    body["state"].as_str().unwrap_or("<no state>").to_string()
}

/// The `campaign` object `DescribeCampaign` projects for `id` in `region`, asserting the
/// read succeeded.
async fn describe(router: &MultiServiceRouter, region: &str, id: &str, case: &str) -> Value {
    let (status, body) = call(
        router,
        region,
        "GET",
        &format!("/v2/campaigns/{id}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeCampaign in {region} expected 200, got {status} {body}"
    );
    body["campaign"].clone()
}

/// The `{arn}` path label of `/v2/tags/{arn}`, percent-encoded as a single segment.
fn encoded(arn: &str) -> String {
    arn.replace(':', "%3A").replace('/', "%2F")
}

/// Every implemented operation that addresses a campaign by its `{id}` path label, as
/// `(operation, method, path suffix, body)`.
///
/// Both the membership of this table and each row's route are pinned to `smithy-model/`
/// by [`the_campaign_id_operations_this_census_spans_are_the_models`] and
/// [`each_censused_campaign_route_is_the_models`], so an operation the model binds to
/// that label and this table omits fails there instead of going uncensused.
///
/// `DeleteCampaign` comes last: it is the one row whose success would remove the
/// campaign, so a run that wrongly succeeds still leaves the earlier rows' evidence.
fn campaign_operations() -> Vec<(&'static str, &'static str, &'static str, Value)> {
    let entry_limits = json!({"maxEntryCount": 4, "minEntryInterval": "PT45M"});
    let limits = json!({
        "allChannelSubtypes": {
            "communicationLimitsList": [
                {"maxCountPerRecipient": 3, "frequency": 2, "unit": "DAY"}
            ]
        }
    });
    let time_config = json!({
        "localTimeZoneConfig": {"defaultTimeZone": "America/New_York"},
        "telephony": {
            "openHours": {
                "dailyHours": {"MONDAY": [{"startTime": "T09:00", "endTime": "T17:00"}]}
            }
        }
    });
    vec![
        ("DescribeCampaign", "GET", "", Value::Null),
        ("GetCampaignState", "GET", "/state", Value::Null),
        ("StartCampaign", "POST", "/start", Value::Null),
        ("PauseCampaign", "POST", "/pause", Value::Null),
        ("ResumeCampaign", "POST", "/resume", Value::Null),
        ("StopCampaign", "POST", "/stop", Value::Null),
        (
            "UpdateCampaignFlowAssociation",
            "POST",
            "/flow",
            json!({
                "connectCampaignFlowArn":
                    "arn:aws:connect:us-east-1:000000000000:instance/i-1/flow/f-1"
            }),
        ),
        (
            "UpdateCampaignName",
            "POST",
            "/name",
            json!({"name": "renamed-from-another-region"}),
        ),
        (
            "UpdateCampaignSource",
            "POST",
            "/source",
            json!({"source": {
                "customerProfilesSegmentArn":
                    "arn:aws:profile:us-east-1:000000000000:domains/d/segments/s"
            }}),
        ),
        (
            "UpdateCampaignSchedule",
            "POST",
            "/schedule",
            // A window that is still open when the case runs, so a served call leaves
            // the campaign's clock-derived state where it was.
            json!({"schedule": {
                "startTime": "2030-01-01T00:00:00Z",
                "endTime": "2030-01-02T00:00:00Z",
            }}),
        ),
        (
            "UpdateCampaignChannelSubtypeConfig",
            "POST",
            "/channel-subtype-config",
            json!({"channelSubtypeConfig": telephony_config()}),
        ),
        (
            "DeleteCampaignChannelSubtypeConfig",
            "DELETE",
            // The route resolves by its required `channelSubtype` query parameter, whose
            // value comes from the model's own catalog (`CHANNEL_SUBTYPE_VALUES`). A
            // channel the campaign holds no block for is the idempotent removal the
            // model declares, so the call against the region's OWN campaign — created
            // carrying telephony alone — is SERVED, rather than meeting the refusal that
            // keeps a campaign configured for at least one channel.
            "/channel-subtype-config?channelSubtype=SMS",
            Value::Null,
        ),
        (
            "UpdateCampaignEntryLimits",
            "POST",
            "/entry-limits",
            json!({"entryLimitsConfig": entry_limits}),
        ),
        (
            "DeleteCampaignEntryLimits",
            "DELETE",
            "/entry-limits",
            Value::Null,
        ),
        (
            "UpdateCampaignCommunicationLimits",
            "POST",
            "/communication-limits",
            json!({"communicationLimitsOverride": limits}),
        ),
        (
            "UpdateCampaignCommunicationTime",
            "POST",
            "/communication-time",
            json!({"communicationTimeConfig": time_config}),
        ),
        (
            "DeleteCampaignCommunicationLimits",
            "DELETE",
            // The route resolves by its required `config` query parameter, whose value
            // comes from the model's own catalog
            // (`COMMUNICATION_LIMITS_CONFIG_TYPE_VALUES`).
            "/communication-limits?config=ALL_CHANNEL_SUBTYPES",
            Value::Null,
        ),
        (
            "DeleteCampaignCommunicationTime",
            "DELETE",
            // Same shape of route; the value comes from
            // `COMMUNICATION_TIME_CONFIG_TYPE_VALUES`.
            "/communication-time?config=TELEPHONY",
            Value::Null,
        ),
        (
            "PutOutboundRequestBatch",
            "PUT",
            "/outbound-requests",
            json!({"outboundRequests": [{
                "clientToken": "cross-region-token",
                "expirationTime": "2099-01-01T00:00:00Z",
                "channelSubtypeParameters": {
                    "telephony": {"destinationPhoneNumber": "+15555550100", "attributes": {}}
                }
            }]}),
        ),
        (
            "PutProfileOutboundRequestBatch",
            "PUT",
            "/profile-outbound-requests",
            json!({"profileOutboundRequests": [{
                "clientToken": "cross-region-profile-token",
                "profileId": "0123456789abcdef0123456789abcdef"
            }]}),
        ),
        ("DeleteCampaign", "DELETE", "", Value::Null),
    ]
}

/// Every implemented operation that addresses a Connect instance by its
/// `{connectInstanceId}` path label and RESOLVES a configuration that label already
/// names, as `(operation, method, path suffix, body)`.
///
/// `StartInstanceOnboardingJob` addresses an instance by that same label and is not
/// here: it is the call that CREATES the configuration the rows below resolve, so its
/// region scoping is which region it writes rather than a lookup it refuses. It is
/// driven, through that same label, by
/// [`an_instance_configuration_is_reachable_only_where_it_was_onboarded`]. That one
/// exception and the membership of this table are pinned to `smithy-model/` by
/// [`the_connect_instance_operations_this_census_spans_are_the_models`], and each row's
/// route by [`each_censused_instance_route_is_the_models`].
fn instance_operations() -> Vec<(&'static str, &'static str, &'static str, Value)> {
    vec![
        (
            "GetInstanceOnboardingJobStatus",
            "GET",
            "/onboarding",
            Value::Null,
        ),
        ("GetConnectInstanceConfig", "GET", "/config", Value::Null),
        (
            "GetInstanceCommunicationLimits",
            "GET",
            "/communication-limits",
            Value::Null,
        ),
        (
            "PutInstanceCommunicationLimits",
            "PUT",
            "/communication-limits",
            json!({"communicationLimitsConfig": {
                "allChannelSubtypes": {
                    "communicationLimitsList": [
                        {"maxCountPerRecipient": 2, "frequency": 1, "unit": "DAY"}
                    ]
                }
            }}),
        ),
        (
            "ListConnectInstanceIntegrations",
            "GET",
            "/integrations",
            Value::Null,
        ),
        (
            "PutConnectInstanceIntegration",
            "PUT",
            "/integrations",
            json!({"integrationConfig": {"lambda": {
                "functionArn": "arn:aws:lambda:us-east-1:000000000000:function:cross-region"
            }}}),
        ),
        (
            "DeleteConnectInstanceIntegration",
            "POST",
            "/integrations/delete",
            json!({"integrationIdentifier": {"lambda": {
                "functionArn": "arn:aws:lambda:us-east-1:000000000000:function:cross-region"
            }}}),
        ),
        (
            "DeleteInstanceOnboardingJob",
            "DELETE",
            "/onboarding",
            Value::Null,
        ),
        (
            "DeleteConnectInstanceConfig",
            "DELETE",
            "/config",
            Value::Null,
        ),
    ]
}

/// This service's Smithy model, as the census guards below read it: the authority on
/// which operations a path label binds, rather than a list restated here.
fn model() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2.json"
    );
    let text = std::fs::read_to_string(path).expect("the service's Smithy model is readable");
    serde_json::from_str(&text).expect("the service's Smithy model is JSON")
}

/// Every operation `model` binds to `prefix` itself or to a route under it, by short
/// name and sorted — the set a census of that path label has to span.
fn operations_bound_to(model: &Value, prefix: &str) -> Vec<String> {
    let shapes = model["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("the model declares shapes, got {}", model["shapes"]));
    let under = format!("{prefix}/");
    let mut bound: Vec<String> = shapes
        .iter()
        .filter(|(_, shape)| shape["type"].as_str() == Some("operation"))
        .filter(|(_, shape)| {
            shape["traits"]["smithy.api#http"]["uri"]
                .as_str()
                .is_some_and(|uri| uri == prefix || uri.starts_with(&under))
        })
        .map(|(id, _)| {
            id.rsplit('#')
                .next()
                .unwrap_or_else(|| panic!("a shape id names a shape, got {id}"))
                .to_string()
        })
        .collect();
    bound.sort();
    bound
}

/// Each row of a table drives the route the model binds that operation to, under
/// `prefix`: the method and the label-relative suffix are the model's, so no row can
/// reach a refusal through a path the service does not serve.
fn assert_rows_drive_the_modeled_routes(
    rows: &[(&'static str, &'static str, &'static str, Value)],
    prefix: &str,
) {
    let model = model();
    for (operation, method, suffix, _) in rows {
        let http = model["shapes"][format!("com.amazonaws.connectcampaignsv2#{operation}")]
            ["traits"]["smithy.api#http"]
            .clone();
        // A row's suffix may carry the operation's query string; the route it is
        // compared against is the path before it.
        let path_only = suffix.split('?').next().unwrap_or(suffix);
        let expected_uri = format!("{prefix}{path_only}");
        assert_eq!(
            (http["method"].as_str(), http["uri"].as_str()),
            (Some(*method), Some(expected_uri.as_str())),
            "case {operation:?}: expected the row to drive the route the model binds, got {http}"
        );
    }
}

/// [`campaign_operations`] claims to span EVERY operation that addresses a campaign by
/// its `{id}` label; this is what holds it to that. The set is read back out of
/// `smithy-model/`, so an operation the model binds to that label — or one the table
/// quietly drops — fails here instead of leaving its region guard asserted nowhere.
#[test]
fn the_campaign_id_operations_this_census_spans_are_the_models() {
    let modeled = operations_bound_to(&model(), "/v2/campaigns/{id}");
    let mut censused: Vec<String> = campaign_operations()
        .iter()
        .map(|(operation, ..)| (*operation).to_string())
        .collect();
    censused.sort();
    assert_eq!(
        censused, modeled,
        "case \"the operations that address a campaign by its {{id}} label\": expected the \
         census to span {modeled:?}, got {censused:?}"
    );
}

/// The same guard over [`instance_operations`], with the one operation of that label it
/// states an exception for added back: the census is the table plus that exception, and
/// nothing the model binds to the label may fall outside the two.
#[test]
fn the_connect_instance_operations_this_census_spans_are_the_models() {
    let modeled = operations_bound_to(&model(), "/v2/connect-instance/{connectInstanceId}");
    let mut censused: Vec<String> = instance_operations()
        .iter()
        .map(|(operation, ..)| (*operation).to_string())
        .collect();
    // The write the table's lookups resolve, driven by
    // `an_instance_configuration_is_reachable_only_where_it_was_onboarded` rather than
    // as a refusal row — it answers with a region of its own, not a 404.
    censused.push("StartInstanceOnboardingJob".to_string());
    censused.sort();
    assert_eq!(
        censused, modeled,
        "case \"the operations that address a Connect instance by its \
         {{connectInstanceId}} label\": expected the census to span {modeled:?}, got \
         {censused:?}"
    );
}

/// Every campaign row drives the route the model binds it to.
#[test]
fn each_censused_campaign_route_is_the_models() {
    assert_rows_drive_the_modeled_routes(&campaign_operations(), "/v2/campaigns/{id}");
}

/// Every Connect instance row drives the route the model binds it to.
#[test]
fn each_censused_instance_route_is_the_models() {
    assert_rows_drive_the_modeled_routes(
        &instance_operations(),
        "/v2/connect-instance/{connectInstanceId}",
    );
}

/// A campaign created in one region is in that region's page and in no other's, and
/// each region's page is exactly what was created through its own endpoint.
#[tokio::test]
async fn a_campaign_is_listed_only_in_the_region_it_was_created_in() {
    for (case, home, other) in region_pairs() {
        let router = router();
        let instance = "listing-instance";
        onboard(&router, &[home, other], instance).await;

        let (home_id, _) = create_campaign(&router, home, instance, "at-home").await;

        // Before anything is created in `other`, its page is empty: the campaign the
        // home region holds is not a resource that endpoint serves.
        assert_eq!(
            listed_ids(&router, other, case).await,
            Vec::<String>::new(),
            "case {case:?}: expected {other} to list no campaign while only {home} holds one"
        );

        // And once `other` holds one of its own, each page carries exactly its own
        // region's campaign — never the pair of them.
        let (other_id, _) = create_campaign(&router, other, instance, "abroad").await;
        assert_eq!(
            listed_ids(&router, home, case).await,
            vec![home_id.clone()],
            "case {case:?}: expected {home} to list only its own campaign {home_id}"
        );
        assert_eq!(
            listed_ids(&router, other, case).await,
            vec![other_id.clone()],
            "case {case:?}: expected {other} to list only its own campaign {other_id}"
        );
        assert_ne!(
            home_id, other_id,
            "case {case:?}: the store mints one id per campaign, so two campaigns never \
             share one (got {home_id} twice)"
        );
    }
}

/// Every operation that addresses a campaign by id refuses an id another region holds,
/// with HTTP 404 `ResourceNotFoundException`, and leaves that campaign exactly as it
/// was — while the same call against the region's own campaign goes through.
#[tokio::test]
async fn every_campaign_operation_refuses_an_id_from_another_region() {
    for (case, home, other) in region_pairs() {
        let router = router();
        let instance = "cross-region-instance";
        onboard(&router, &[home, other], instance).await;

        let (home_id, _) = create_campaign(&router, home, instance, "at-home").await;
        // A campaign of `other`'s own, so the refusals below are the id failing to
        // resolve in that region and not an empty store answering everything.
        let (other_id, _) = create_campaign(&router, other, instance, "abroad").await;

        let before = describe(&router, home, &home_id, case).await;

        for (operation, method, suffix, body) in campaign_operations() {
            let path = format!("/v2/campaigns/{home_id}{suffix}");
            let (status, response) = call(&router, other, method, &path, &body).await;
            assert_eq!(
                status, 404,
                "case {case:?}: {operation} from {other} on a {home} campaign expected HTTP \
                 404, got {status} {response}"
            );
            assert!(
                error_code(&response).ends_with("ResourceNotFoundException"),
                "case {case:?}: {operation} from {other} expected ResourceNotFoundException, \
                 got {}",
                error_code(&response)
            );

            // The same call, against the campaign that region does hold, is served:
            // the refusal above is about the region the id belongs to and nothing else.
            let own = format!("/v2/campaigns/{other_id}{suffix}");
            let (status, response) = call(&router, other, method, &own, &body).await;
            assert_ne!(
                status, 404,
                "case {case:?}: {operation} from {other} on its OWN campaign {other_id} must \
                 resolve, got {status} {response}"
            );
        }

        // Nothing the other region attempted reached the home region's campaign: it is
        // still described exactly as before, and still in the state the create left it.
        assert_eq!(
            describe(&router, home, &home_id, case).await,
            before,
            "case {case:?}: expected the {home} campaign to be untouched by every call from \
             {other}"
        );
        assert_eq!(
            campaign_state(&router, home, &home_id, case).await,
            "Initialized",
            "case {case:?}: expected the {home} campaign to still be Initialized after every \
             lifecycle call from {other}"
        );
    }
}

/// A Connect instance configuration is reachable only through the endpoint of the
/// region its onboarding job ran in: every instance operation in another region answers
/// as not found, and so does `CreateCampaign`'s onboarding gate.
#[tokio::test]
async fn an_instance_configuration_is_reachable_only_where_it_was_onboarded() {
    for (case, home, other) in region_pairs() {
        let router = router();
        let instance = "onboarded-at-home";
        onboard(&router, &[home], instance).await;

        for (operation, method, suffix, body) in instance_operations() {
            let path = format!("/v2/connect-instance/{instance}{suffix}");
            let (status, response) = call(&router, other, method, &path, &body).await;
            assert_eq!(
                status, 404,
                "case {case:?}: {operation} from {other} on an instance onboarded in {home} \
                 expected HTTP 404, got {status} {response}"
            );
            assert!(
                error_code(&response).ends_with("ResourceNotFoundException"),
                "case {case:?}: {operation} from {other} expected ResourceNotFoundException, \
                 got {}",
                error_code(&response)
            );
        }

        // The same instance id is not a campaign target in the other region either:
        // the gate reads that region's onboarding records, which hold nothing for it.
        let (status, response) = call(
            &router,
            other,
            "PUT",
            "/v2/campaigns",
            &json!({
                "name": "abroad",
                "connectInstanceId": instance,
                "channelSubtypeConfig": telephony_config(),
            }),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: CreateCampaign in {other} for an instance onboarded only in {home} \
             expected HTTP 404, got {status} {response}"
        );

        // And the home region still has the configuration every one of those calls
        // failed to reach: none of them deleted or changed it.
        let (status, response) = call(
            &router,
            home,
            "GET",
            &format!("/v2/connect-instance/{instance}/config"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {home} to still hold the instance configuration, got \
             {status} {response}"
        );

        // `StartInstanceOnboardingJob` addresses an instance by the same label and is
        // the one operation [`instance_operations`] leaves out, because it is the WRITE
        // those lookups resolve: its region scoping is which region it onboards the
        // instance in, not a lookup it refuses. The loop above already read the other
        // region's onboarding record as absent — the home region's start wrote nothing
        // there — and the same start through the other region's endpoint is served and
        // gives THAT region a record of its own, leaving the home region's where it was.
        let (status, response) = call(
            &router,
            other,
            "PUT",
            &format!("/v2/connect-instance/{instance}/onboarding"),
            &json!({"encryptionConfig": {"enabled": false}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartInstanceOnboardingJob in {other} expected HTTP 200, got \
             {status} {response}"
        );
        for region in [home, other] {
            let (status, response) = call(
                &router,
                region,
                "GET",
                &format!("/v2/connect-instance/{instance}/onboarding"),
                &Value::Null,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {region} to hold its own onboarding record once \
                 each region has been started, got {status} {response}"
            );
        }
        let (status, response) = call(
            &router,
            home,
            "GET",
            &format!("/v2/connect-instance/{instance}/config"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the start in {other} to leave {home}'s instance \
             configuration where it was, got {status} {response}"
        );
    }
}

/// A campaign ARN is resolved by the endpoint it is presented to: the tag operations
/// serve it in its own region and answer the not-found code anywhere else.
#[tokio::test]
async fn a_campaign_arn_is_tagged_only_through_its_own_regions_endpoint() {
    for (case, home, other) in region_pairs() {
        let router = router();
        let instance = "tagging-instance";
        onboard(&router, &[home, other], instance).await;
        let (_, arn) = create_campaign(&router, home, instance, "tagged").await;
        let path = format!("/v2/tags/{}", encoded(&arn));

        // (operation, method, body)
        let operations: [(&str, &str, Value); 2] = [
            ("ListTagsForResource", "GET", Value::Null),
            ("TagResource", "POST", json!({"tags": {"owner": "x"}})),
        ];
        for (operation, method, body) in &operations {
            let (status, response) = call(&router, other, method, &path, body).await;
            assert_eq!(
                (status, error_code(&response)),
                (404, "NotFoundException"),
                "case {case:?}: {operation} from {other} on a {home} ARN expected HTTP 404 \
                 NotFoundException, got {status} {response}"
            );
            let (status, response) = call(&router, home, method, &path, body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: {operation} from {home} on its own ARN expected HTTP 200, got \
                 {status} {response}"
            );
        }

        // The refused tag call wrote nothing: the campaign carries only the tag its own
        // region's call put on it.
        let (status, response) = call(&router, home, "GET", &path, &Value::Null).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListTagsForResource in {home} expected HTTP 200, got {status} \
             {response}"
        );
        assert_eq!(
            response["tags"],
            json!({"owner": "x"}),
            "case {case:?}: expected only the tag {home} put, got {response}"
        );
    }
}

/// The per-region stores do not grow without bound: the region of a request is the
/// credential scope its caller chose, so once the store holds [`MAX_REGIONS`] regions
/// a write that would give a further one its first record is refused and stores
/// nothing, while every region already in the store keeps serving.
///
/// What the refusal SAYS is part of the rule: the store's region space is what is full
/// here, so the sentence names that ceiling and not the region's own instance ceiling,
/// which at this point stands at one instance per region.
#[tokio::test]
async fn a_write_past_the_region_ceiling_is_refused_and_stores_nothing() {
    let router = router();
    let instance = "ceiling-instance";

    // Regions are named off the index alone, so the table is the ceiling itself
    // rather than a list of real region names: the rule is about how many scopes the
    // store holds, not which.
    for index in 0..MAX_REGIONS {
        let region = format!("zz-test-{index}");
        router.register_connect_instance(&region, instance);
        let (status, body) = call(
            &router,
            &region,
            "PUT",
            &format!("/v2/connect-instance/{instance}/onboarding"),
            &json!({"encryptionConfig": {"enabled": false}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case \"region {index} of the ceiling\": expected HTTP 200, got {status} {body}"
        );
    }

    let past = format!("zz-test-{MAX_REGIONS}");
    let (status, body) = call(
        &router,
        &past,
        "PUT",
        &format!("/v2/connect-instance/{instance}/onboarding"),
        &json!({"encryptionConfig": {"enabled": false}}),
    )
    .await;
    assert_eq!(
        status, 409,
        "case \"one region past the ceiling\": expected HTTP 409, got {status} {body}"
    );
    assert!(
        error_code(&body).ends_with("ConflictException"),
        "case \"one region past the ceiling\": expected ConflictException, got {}",
        error_code(&body)
    );
    // The sentence names the ceiling that stopped the call. Every region in the store
    // holds ONE instance, so the instance ceiling is nowhere near reached and reporting
    // it here would describe a state the store is not in.
    assert_eq!(
        error_message(&body),
        region_ceiling_sentence(),
        "case \"one region past the ceiling\": expected the region-ceiling sentence, \
         got {body}"
    );
    assert_ne!(
        error_message(&body),
        instance_ceiling_sentence(),
        "case \"one region past the ceiling\": the store holds {MAX_REGIONS} instances, \
         so the instance ceiling is not what stopped the call: {body}"
    );

    // The refusal stored nothing: that region holds no onboarding job at all.
    let (status, body) = call(
        &router,
        &past,
        "GET",
        &format!("/v2/connect-instance/{instance}/onboarding"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        status, 404,
        "case \"the refused region's job\": expected HTTP 404, got {status} {body}"
    );

    // And a region already in the store is untouched by the refusal.
    let (status, body) = call(
        &router,
        "zz-test-0",
        "GET",
        &format!("/v2/connect-instance/{instance}/onboarding"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a region within the ceiling\": expected HTTP 200, got {status} {body}"
    );
}

/// The region-ceiling sentence this service refuses a bounded write with, spelled out
/// HERE rather than taken from the crate, so the assertions pin the wording and not
/// merely the fact that every refusal calls the same helper.
fn region_ceiling_sentence() -> String {
    format!(
        "The maximum number of regions ({MAX_REGIONS}) already hold records of this service; no \
         further region can take its first record"
    )
}

/// The sentence a start call is refused with when the REGION it was signed for already
/// holds its maximum of onboarded instances — the other ceiling of the same write,
/// spelled out here for the same reason.
fn instance_ceiling_sentence() -> String {
    format!(
        "The maximum number of onboarded Connect instances ({MAX_ONBOARDED_INSTANCES}) already \
         exist"
    )
}

/// A `lambda` integration config naming `function`, for a state-level row.
fn lambda_config(function: &str) -> IntegrationConfig {
    IntegrationConfig::Lambda(LambdaIntegrationConfig {
        function_arn: format!("arn:aws:lambda:us-east-1:000000000000:function:{function}"),
    })
}

/// The record `CreateCampaign` stores, with every optional member left out — the
/// smallest campaign a state-level row can offer the store.
fn stored_campaign(region: &str, id: &str) -> StoredCampaign {
    let created_at = SystemTime::now();
    StoredCampaign {
        id: id.to_string(),
        arn: campaign_arn(region, id),
        name: format!("campaign-{id}"),
        connect_instance_id: "ceiling-instance".to_string(),
        channel_subtype_config: None,
        campaign_type: None,
        source: None,
        connect_campaign_flow_arn: None,
        schedule: None,
        entry_limits_config: None,
        communication_time_config: None,
        communication_limits_override: None,
        tags: BTreeMap::new(),
        lifecycle_state: CampaignState::Initialized,
        created_at,
        last_modified_time: created_at,
        outbound_requests: BTreeMap::new(),
        profile_outbound_requests: BTreeMap::new(),
    }
}

/// EVERY bounded write of this store reports the region ceiling as its own refusal: the
/// region space being full is not the region being full of campaigns, of onboarded
/// instances or of instances with integrations, so each write hands back the refusal
/// that names it and writes nothing.
///
/// Driven against the store itself rather than over the wire, because only the
/// onboarding write can reach this ceiling over HTTP: a campaign and an integration both
/// require an instance onboarded in the request's region, and onboarding that instance
/// is itself the write the region ceiling refuses — so an HTTP caller meets the
/// onboarding refusal first. The bound still has to hold for all three, and so does
/// which sentence each reports.
#[test]
fn every_bounded_write_past_the_region_ceiling_reports_the_region_ceiling() {
    let mut store = ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State::default();
    let region = |index: usize| format!("zz-state-{index}");
    let instance = "ceiling-instance";
    let now = SystemTime::now();

    // Each region takes its first record, so the store sits exactly at the ceiling with
    // ONE onboarded instance per region — far below every per-resource ceiling.
    for index in 0..MAX_REGIONS {
        assert!(
            store
                .start_instance_onboarding(
                    &region(index),
                    instance,
                    EncryptionConfig::default(),
                    None,
                    now,
                )
                .is_ok(),
            "case \"region {index} of the ceiling\": expected the write to be taken, got a \
             refusal"
        );
    }
    let past = region(MAX_REGIONS);

    let refused = store
        .start_instance_onboarding(&past, instance, EncryptionConfig::default(), None, now)
        .err();
    assert_eq!(
        refused,
        Some(OnboardingStartRefused::RegionsFull),
        "case \"StartInstanceOnboardingJob past the region ceiling\": expected the \
         region-ceiling refusal, got {refused:?}"
    );
    assert_eq!(
        refused.expect("a refusal").message(),
        region_ceiling_sentence(),
        "case \"StartInstanceOnboardingJob past the region ceiling\": expected the \
         region-ceiling sentence"
    );

    let refused = store
        .put_instance_integration(&past, instance, lambda_config("past-the-ceiling"))
        .err();
    assert_eq!(
        refused,
        Some(IntegrationPutRefused::RegionsFull),
        "case \"PutConnectInstanceIntegration past the region ceiling\": expected the \
         region-ceiling refusal, got {refused:?}"
    );
    assert_eq!(
        refused.expect("a refusal").message(),
        region_ceiling_sentence(),
        "case \"PutConnectInstanceIntegration past the region ceiling\": expected the \
         region-ceiling sentence"
    );

    let refused = store
        .insert_new_campaign(&past, stored_campaign(&past, "000000000001"))
        .err();
    assert_eq!(
        refused,
        Some(InsertRejected::RegionsFull),
        "case \"CreateCampaign past the region ceiling\": expected the region-ceiling \
         refusal, got {refused:?}"
    );

    // Each refusal wrote nothing: the region past the ceiling holds no record of any
    // kind, and the regions within it still hold theirs.
    assert!(
        store.instance_onboarding(&past, instance).is_none(),
        "case \"the refused region\": a refused write stores no onboarding record"
    );
    assert_eq!(
        store.instance_integrations(&past, instance).count(),
        0,
        "case \"the refused region\": a refused put stores no integration"
    );
    assert!(
        store.campaign(&past, "000000000001").is_none(),
        "case \"the refused region\": a refused create stores no campaign"
    );
    assert!(
        store.instance_onboarding(&region(0), instance).is_some(),
        "case \"a region within the ceiling\": expected its record to be untouched by the \
         refusals"
    );
}

/// The other half of the rule, over the wire: a start call refused because the REGION it
/// was signed for already holds its maximum of onboarded instances reports THAT ceiling,
/// while the store is nowhere near the region ceiling — so the two conditions come out
/// as two different sentences from the one handler.
#[tokio::test]
async fn a_start_past_a_regions_instance_ceiling_names_the_instance_ceiling() {
    let (router, engine) = router_with_engine();
    let region = "us-east-1";

    // The region is filled through the store rather than with one HTTP call per
    // instance: what the case is about is the sentence the handler reports once the
    // region is full, not how the records got there.
    {
        let state =
            engine.state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>();
        let mut store = state.lock();
        let now = SystemTime::now();
        for index in 0..MAX_ONBOARDED_INSTANCES {
            let held = format!("held-instance-{index}");
            assert!(
                store
                    .start_instance_onboarding(
                        region,
                        &held,
                        EncryptionConfig::default(),
                        None,
                        now,
                    )
                    .is_ok(),
                "case \"instance {index} of the ceiling\": expected the write to be taken, got \
                 a refusal"
            );
        }
    }

    let beyond = "one-instance-too-many";
    router.register_connect_instance(region, beyond);
    let (status, body) = call(
        &router,
        region,
        "PUT",
        &format!("/v2/connect-instance/{beyond}/onboarding"),
        &json!({"encryptionConfig": {"enabled": false}}),
    )
    .await;
    assert_eq!(
        status, 409,
        "case \"one instance past the region's ceiling\": expected HTTP 409, got {status} {body}"
    );
    assert!(
        error_code(&body).ends_with("ConflictException"),
        "case \"one instance past the region's ceiling\": expected ConflictException, got {}",
        error_code(&body)
    );
    assert_eq!(
        error_message(&body),
        instance_ceiling_sentence(),
        "case \"one instance past the region's ceiling\": expected the instance-ceiling \
         sentence, got {body}"
    );
    assert_ne!(
        error_message(&body),
        region_ceiling_sentence(),
        "case \"one instance past the region's ceiling\": the store holds one region, so the \
         region ceiling is not what stopped the call: {body}"
    );

    // An instance the region already holds a record for is not refused at all: the
    // ceiling blocks a FURTHER instance and nothing else.
    router.register_connect_instance(region, "held-instance-0");
    let (status, body) = call(
        &router,
        region,
        "PUT",
        "/v2/connect-instance/held-instance-0/onboarding",
        &json!({"encryptionConfig": {"enabled": false}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a start for an instance already in the full region\": expected HTTP 200, got \
         {status} {body}"
    );
}

/// The two sentences are the ones the crate composes, and they are different sentences:
/// the figure each names is its own ceiling, so neither refusal can be read as the
/// other.
#[test]
fn the_two_ceilings_are_worded_apart_at_their_single_source() {
    assert_eq!(
        region_ceiling_message(),
        region_ceiling_sentence(),
        "the region-ceiling text drifted from what the wire carries"
    );
    assert_eq!(
        OnboardingStartRefused::RegionsFull.message(),
        region_ceiling_sentence(),
        "the onboarding write's region-ceiling text drifted from what the wire carries"
    );
    assert_eq!(
        OnboardingStartRefused::InstancesFull.message(),
        instance_ceiling_sentence(),
        "the onboarding write's instance-ceiling text drifted from what the wire carries"
    );
    assert_ne!(
        OnboardingStartRefused::RegionsFull.message(),
        OnboardingStartRefused::InstancesFull.message(),
        "two different things being full must read as two different refusals"
    );
    assert_eq!(
        IntegrationPutRefused::RegionsFull.message(),
        region_ceiling_sentence(),
        "the integration put's region-ceiling text drifted from what the wire carries"
    );
    for refused in [
        IntegrationPutRefused::InstanceFull,
        IntegrationPutRefused::StoreFull,
    ] {
        assert_ne!(
            refused.message(),
            region_ceiling_sentence(),
            "case {refused:?}: a refusal of the integration put's own ceilings must not \
             report the region ceiling"
        );
    }
}

/// its own, each instance holds the campaign names its own region created (a name is
/// unique within its instance AND its region), and deleting a campaign in one region
/// leaves the other region's alone.
#[tokio::test]
async fn each_region_holds_its_own_resources_under_the_same_names() {
    for (case, home, other) in region_pairs() {
        let router = router();
        let instance = "shared-instance-id";
        onboard(&router, &[home, other], instance).await;

        // One name, created in both regions: the name conflict `CreateCampaign`
        // refuses is per instance within one region, so neither create is a conflict
        // with the other.
        let (home_id, _) = create_campaign(&router, home, instance, "same-name").await;
        let (other_id, _) = create_campaign(&router, other, instance, "same-name").await;

        for (region, id) in [(home, &home_id), (other, &other_id)] {
            assert_eq!(
                describe(&router, region, id, case).await["name"],
                json!("same-name"),
                "case {case:?}: expected {region} to hold its own campaign named same-name"
            );
        }

        // Deleting one region's campaign is not a delete anywhere else.
        let (status, response) = call(
            &router,
            home,
            "DELETE",
            &format!("/v2/campaigns/{home_id}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteCampaign in {home} expected HTTP 200, got {status} {response}"
        );
        assert_eq!(
            listed_ids(&router, home, case).await,
            Vec::<String>::new(),
            "case {case:?}: expected {home} to list nothing after deleting its campaign"
        );
        assert_eq!(
            listed_ids(&router, other, case).await,
            vec![other_id.clone()],
            "case {case:?}: expected {other} to still hold its own campaign {other_id}"
        );
    }
}
