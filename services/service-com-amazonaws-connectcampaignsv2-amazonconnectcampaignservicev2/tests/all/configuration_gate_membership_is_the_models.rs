// SPDX-License-Identifier: CC0-1.0

//! WHICH writers of a campaign's configuration the shared configuration-state gate
//! judges, read back out of `smithy-model/` rather than restated.
//!
//! The rule: an operation that writes a campaign's configuration refuses a campaign the
//! lifecycle moves nothing out of — with HTTP 409 `InvalidCampaignStateException` and
//! nothing written — exactly where that operation's OWN model declares that error, and
//! serves the write in every state the store holds a campaign in where its model does
//! not. The membership of the gate is therefore a fact of the model, not a list anyone
//! writes down: this suite reads each operation's declared errors out of the service's
//! own `smithy-model/` and drives every one of them, so a restatement of that membership
//! anywhere in the crate — a doc naming a subset of the gated writers, a handler that
//! grew or dropped a gate — fails here instead of standing beside the gate disagreeing
//! with it.
//!
//! The census spans EVERY configuration writer of a campaign the model binds, the two
//! halves together, and [`the_configuration_writers_this_census_spans_are_the_models`]
//! holds the table to the model's own route set. A served write is read back through
//! `DescribeCampaign` far enough to show it landed; WHICH value each one stores is each
//! writer's own suite, since this one is about who is judged.

use serde_json::{json, Value};

use super::common::{
    call, campaign_state, campaign_without, create_campaign_with, describe_campaign,
    drive_lifecycle, error_message, error_shape, instant, router, two_channel_config, Harness,
};

/// The error whose declaration decides the membership, as the model names it.
const STATE_ERROR: &str = "InvalidCampaignStateException";

/// One writer of a campaign's configuration: the request the model binds it to, and the
/// body a served call carries. Whether the gate judges it is NOT a field — it is read out
/// of the model by [`declares_the_state_error`].
struct Writer {
    operation: &'static str,
    method: &'static str,
    /// The `{id}`-relative route, query string included, pinned to the model's own
    /// binding by [`each_censused_route_is_the_models`].
    suffix: &'static str,
    /// The request body, built for the case tagged `tag` — which is what keeps a renamed
    /// campaign's new name unique inside its Connect instance.
    body: fn(&str) -> Value,
}

/// Every operation the model binds to a configuration write of a campaign: the four that
/// write a definition member, the five update/delete pairs over its optional
/// configuration blocks, and the rename. The set is held to the model's own routes by
/// [`the_configuration_writers_this_census_spans_are_the_models`].
fn writers() -> Vec<Writer> {
    vec![
        Writer {
            operation: "UpdateCampaignName",
            method: "POST",
            suffix: "/name",
            body: |tag| json!({"name": format!("gate-census-renamed-{tag}")}),
        },
        Writer {
            operation: "UpdateCampaignSource",
            method: "POST",
            suffix: "/source",
            body: |tag| {
                json!({"source": {"customerProfilesSegmentArn":
                    format!("arn:aws:profile:us-west-2:000000000000:segment/{tag}")}})
            },
        },
        Writer {
            operation: "UpdateCampaignSchedule",
            method: "POST",
            // A window that is still open, so a served call leaves the campaign's
            // clock-derived state where it was.
            suffix: "/schedule",
            body: |_| json!({"schedule": {"startTime": instant(60.0), "endTime": instant(7_200.0)}}),
        },
        Writer {
            operation: "UpdateCampaignFlowAssociation",
            method: "POST",
            suffix: "/flow",
            body: |tag| {
                json!({"connectCampaignFlowArn":
                    format!("arn:aws:connect:us-west-2:000000000000:instance/i-1/flow/{tag}")})
            },
        },
        Writer {
            operation: "UpdateCampaignEntryLimits",
            method: "POST",
            suffix: "/entry-limits",
            body: |_| json!({"entryLimitsConfig": {"maxEntryCount": 4, "minEntryInterval": "PT45M"}}),
        },
        Writer {
            operation: "DeleteCampaignEntryLimits",
            method: "DELETE",
            suffix: "/entry-limits",
            body: |_| Value::Null,
        },
        Writer {
            operation: "UpdateCampaignCommunicationLimits",
            method: "POST",
            suffix: "/communication-limits",
            body: |_| json!({"communicationLimitsOverride": communication_limits_override(3)}),
        },
        Writer {
            operation: "DeleteCampaignCommunicationLimits",
            method: "DELETE",
            // The one value `CommunicationLimitsConfigType` declares (source:
            // `smithy_query(query="shape", shape="CommunicationLimitsConfigType")`).
            suffix: "/communication-limits?config=ALL_CHANNEL_SUBTYPES",
            body: |_| Value::Null,
        },
        Writer {
            operation: "UpdateCampaignCommunicationTime",
            method: "POST",
            suffix: "/communication-time",
            body: |_| json!({"communicationTimeConfig": communication_time_config("TUESDAY")}),
        },
        Writer {
            operation: "DeleteCampaignCommunicationTime",
            method: "DELETE",
            // One value of `CommunicationTimeConfigType` (source:
            // `smithy_query(query="shape", shape="CommunicationTimeConfigType")`), the
            // channel the created config below opens hours for.
            suffix: "/communication-time?config=TELEPHONY",
            body: |_| Value::Null,
        },
        Writer {
            operation: "UpdateCampaignChannelSubtypeConfig",
            method: "POST",
            suffix: "/channel-subtype-config",
            // A config dialling a contact flow of its own, so a served replacement is
            // visible as a changed value rather than as the one already stored.
            body: |_| json!({"channelSubtypeConfig": two_channel_config_on_another_flow()}),
        },
        Writer {
            operation: "DeleteCampaignChannelSubtypeConfig",
            method: "DELETE",
            // The campaign keeps its telephony block, so this removal is not the one that
            // would leave it configured for no channel at all.
            suffix: "/channel-subtype-config?channelSubtype=SMS",
            body: |_| Value::Null,
        },
    ]
}

/// [`two_channel_config`] dialling a contact flow of its own.
fn two_channel_config_on_another_flow() -> Value {
    let mut config = two_channel_config();
    config["telephony"]["defaultOutboundConfig"]["connectContactFlowId"] = json!("flow-0002");
    config
}

/// A well-formed `communicationLimitsOverride` capping each recipient at `count`.
fn communication_limits_override(count: u64) -> Value {
    json!({"allChannelSubtypes": {"communicationLimitsList": [
        {"maxCountPerRecipient": count, "frequency": 3, "unit": "DAY"}
    ]}})
}

/// A well-formed `communicationTimeConfig` opening telephony hours on `day`.
fn communication_time_config(day: &str) -> Value {
    json!({
        "localTimeZoneConfig": {"defaultTimeZone": "America/New_York"},
        "telephony": {"openHours": {
            "dailyHours": {day: [{"startTime": "T09:00", "endTime": "T17:00"}]}
        }}
    })
}

/// The configuration every campaign below is created carrying, so each writer has
/// something to replace and each deletion something to remove — and a write that slipped
/// past a refusal would show in `DescribeCampaign`.
fn created_configuration() -> Value {
    json!({
        "channelSubtypeConfig": two_channel_config(),
        "source": {"customerProfilesSegmentArn":
            "arn:aws:profile:us-west-2:000000000000:segment/as-created"},
        "connectCampaignFlowArn":
            "arn:aws:connect:us-west-2:000000000000:instance/i-0/flow/f-0",
        "entryLimitsConfig": {"maxEntryCount": 9, "minEntryInterval": "P1D"},
        "communicationLimitsOverride": communication_limits_override(1),
        "communicationTimeConfig": communication_time_config("MONDAY"),
    })
}

/// The service's own `smithy-model/`, parsed — the one source this suite reads the
/// membership of the gate out of.
///
/// Reachable from the sibling suites, so a case elsewhere that has to say which side of
/// the gate an operation is on reads it off the model through [`declares_the_state_error`]
/// rather than carrying a second list of its own.
pub(crate) fn model() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2.json"
    );
    let text = std::fs::read_to_string(path).expect("the service's Smithy model is readable");
    serde_json::from_str(&text).expect("the service's Smithy model is JSON")
}

/// Whether `operation`'s own model declares the state error — the fact that decides
/// whether the shared gate judges it.
pub(crate) fn declares_the_state_error(model: &Value, operation: &str) -> bool {
    let shape = &model["shapes"][format!("com.amazonaws.connectcampaignsv2#{operation}")];
    assert_eq!(
        shape["type"].as_str(),
        Some("operation"),
        "case {operation:?}: expected the model to declare the operation, got {shape}"
    );
    shape["errors"]
        .as_array()
        .unwrap_or_else(|| panic!("case {operation:?}: expected a declared error list, got {shape}"))
        .iter()
        .any(|error| {
            error["target"]
                .as_str()
                .is_some_and(|target| target.ends_with(STATE_ERROR))
        })
}

/// Assert that the call between `before` and `after` really wrote a configuration member
/// of the campaign: the two projections are compared with the record's own
/// `lastModifiedTime` left out, which every accepted write moves whatever it wrote, so a
/// served call that stored nothing cannot satisfy this.
fn assert_the_write_landed(before: &Value, after: &Value, case: &str) {
    let written = campaign_without(after, "lastModifiedTime");
    let as_created = campaign_without(before, "lastModifiedTime");
    assert_ne!(
        written, as_created,
        "case {case:?}: expected the served write to change a configuration member, got \
         {written}"
    );
}

/// A campaign carrying [`created_configuration`] on `instance`, plus `window` as its run
/// window when given (offsets in seconds from now — a CLOSED window is how a case reaches
/// the terminal state the clock owns rather than one a call wrote), put through `setup`.
async fn configured_campaign(
    router: &Harness,
    region: &str,
    instance: &str,
    name: &str,
    window: Option<(f64, f64)>,
    setup: &[&str],
    case: &str,
) -> String {
    let mut created = created_configuration();
    if let Some((start, end)) = window {
        created["schedule"] = json!({"startTime": instant(start), "endTime": instant(end)});
    }
    let id = create_campaign_with(router, region, instance, name, created).await;
    drive_lifecycle(router, region, &id, setup, case).await;
    id
}

/// The gate judges exactly the configuration writers whose own model declares the state
/// error: each of those refuses a campaign the lifecycle moves nothing out of, with one
/// status, one shape, one reported state and one sentence, and writes nothing; each of
/// the others is served in that same state. Both halves are driven from the same table,
/// with the membership read out of the model rather than carried as data here.
#[tokio::test]
async fn the_gate_judges_exactly_the_writers_whose_own_model_declares_the_state_error() {
    let region = "us-west-2";
    let instance = "configuration-gate-census";
    let router = router();
    let model = model();
    // What the drive OBSERVED, so neither half can be satisfied by never being reached.
    let mut refused: Vec<&str> = Vec::new();
    let mut served: Vec<&str> = Vec::new();

    for writer in writers() {
        let gated = declares_the_state_error(&model, writer.operation);
        let case = format!("{} on a Completed campaign", writer.operation);
        let tag = writer.operation.to_ascii_lowercase();
        // A run window already closed: the terminal state the CLOCK owns, reached
        // without a lifecycle call writing it.
        let id = configured_campaign(
            &router,
            region,
            instance,
            &format!("gate-census-terminal-{tag}"),
            Some((-7_200.0, -3_600.0)),
            &["start"],
            &case,
        )
        .await;
        let reported = campaign_state(&router, region, &id, &case).await;
        assert_eq!(
            reported, "Completed",
            "case {case:?}: expected the closed window to leave the campaign Completed, got \
             {reported:?}"
        );

        let before = describe_campaign(&router, region, &id, &case).await;
        let path = format!("/v2/campaigns/{id}{}", writer.suffix);
        let (status, body) = call(&router, region, writer.method, &path, &(writer.body)(&tag)).await;
        let after = describe_campaign(&router, region, &id, &case).await;

        if gated {
            assert_eq!(
                status, 409,
                "case {case:?}: a writer whose model declares {STATE_ERROR} takes no change in a \
                 terminal state, got {status} {body}"
            );
            assert_eq!(
                error_shape(&body), STATE_ERROR,
                "case {case:?}: expected {STATE_ERROR}, got {}",
                error_shape(&body)
            );
            assert_eq!(
                body["state"].as_str(),
                Some(reported.as_str()),
                "case {case:?}: expected the refusal to report {reported:?}, got {}",
                body["state"]
            );
            let expected = format!("A campaign in state {reported} cannot be reconfigured");
            assert_eq!(
                error_message(&body),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                error_message(&body)
            );
            assert_eq!(
                after, before,
                "case {case:?}: a refusal must write nothing, got {after}"
            );
            refused.push(writer.operation);
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: a writer whose model declares no {STATE_ERROR} is served in every \
                 state, got {status} {body}"
            );
            assert_the_write_landed(&before, &after, &case);
            served.push(writer.operation);
        }
    }

    assert!(
        !refused.is_empty() && !served.is_empty(),
        "case \"the census\": expected both halves to be reached, got refused {refused:?} and \
         served {served:?}"
    );
}

/// The same table against a campaign the lifecycle still moves out of: every
/// configuration writer, gated or not, is served there and its write is read back — so
/// the refusals above are the gate judging the STATE, not an operation refusing its own
/// request.
#[tokio::test]
async fn every_configuration_writer_is_served_a_configurable_campaign() {
    let region = "eu-west-1";
    let instance = "configuration-gate-census-open";
    let router = router();

    for writer in writers() {
        let case = format!("{} on an Initialized campaign", writer.operation);
        let tag = writer.operation.to_ascii_lowercase();
        let id = configured_campaign(
            &router,
            region,
            instance,
            &format!("gate-census-open-{tag}"),
            None,
            &[],
            &case,
        )
        .await;
        let reported = campaign_state(&router, region, &id, &case).await;
        assert_eq!(
            reported, "Initialized",
            "case {case:?}: expected a campaign nothing has started to be Initialized, got \
             {reported:?}"
        );

        let before = describe_campaign(&router, region, &id, &case).await;
        let path = format!("/v2/campaigns/{id}{}", writer.suffix);
        let (status, body) = call(&router, region, writer.method, &path, &(writer.body)(&tag)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the write to be served, got {status} {body}"
        );
        let after = describe_campaign(&router, region, &id, &case).await;
        assert_the_write_landed(&before, &after, &case);
    }
}

/// The table above claims to span EVERY configuration writer of a campaign; this is what
/// holds it to that. The set is read back out of `smithy-model/`: every operation the
/// model binds to a POST or DELETE under the `/v2/campaigns/{id}` label, less the
/// lifecycle actions, which move the campaign's state rather than configure it and are
/// censused by `campaign_lifecycle_is_one_rule.rs`. An operation the model gains on that
/// label — or one this table quietly drops — fails here instead of going unjudged.
#[test]
fn the_configuration_writers_this_census_spans_are_the_models() {
    // The lifecycle actions, by the `{id}`-relative routes the model binds them to.
    let lifecycle = ["/start", "/stop", "/pause", "/resume"];
    let model = model();
    let shapes = model["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("the model declares shapes, got {}", model["shapes"]));

    let mut modeled: Vec<&str> = shapes
        .iter()
        .filter(|(_, shape)| shape["type"].as_str() == Some("operation"))
        .filter(|(_, shape)| {
            let http = &shape["traits"]["smithy.api#http"];
            let writes = matches!(http["method"].as_str(), Some("POST" | "DELETE"));
            writes
                && http["uri"].as_str().is_some_and(|uri| {
                    uri.strip_prefix("/v2/campaigns/{id}")
                        .is_some_and(|suffix| {
                            suffix.starts_with('/') && !lifecycle.contains(&suffix)
                        })
                })
        })
        .map(|(id, _)| {
            id.rsplit('#')
                .next()
                .unwrap_or_else(|| panic!("a shape id names a shape, got {id}"))
        })
        .collect();
    modeled.sort_unstable();

    let mut censused: Vec<&str> = writers().iter().map(|writer| writer.operation).collect();
    censused.sort_unstable();
    assert_eq!(
        censused, modeled,
        "case \"the configuration writers of a campaign\": expected the census to span \
         {modeled:?}, got {censused:?}"
    );
}

/// Each row's route is the model's too: the method and the `{id}`-relative path the
/// census drives are what the model binds that operation to, so no row can reach its
/// answer through a path the service does not serve.
#[test]
fn each_censused_route_is_the_models() {
    let model = model();

    for writer in writers() {
        let http = &model["shapes"][format!("com.amazonaws.connectcampaignsv2#{}", writer.operation)]
            ["traits"]["smithy.api#http"];
        // A row's suffix may carry the operation's query string; the route it is compared
        // against is the path before it.
        let path_only = writer.suffix.split('?').next().unwrap_or(writer.suffix);
        let expected_uri = format!("/v2/campaigns/{{id}}{path_only}");
        assert_eq!(
            (http["method"].as_str(), http["uri"].as_str()),
            (Some(writer.method), Some(expected_uri.as_str())),
            "case {:?}: expected the row to drive the route the model binds, got {http}",
            writer.operation
        );
    }
}
