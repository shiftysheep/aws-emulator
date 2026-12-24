// SPDX-License-Identifier: CC0-1.0

//! A repeated batch is answered with the id the campaign gave the request it STILL has
//! pending under that `clientToken`, whatever a fresh submission of the repeated values
//! would have earned.
//!
//! Both batch operations are documented idempotent, so the token is resolved against the
//! campaign's buffer ahead of every per-request refusal decided on the repeated request's
//! own values: while the request is pending, the campaign keeps it and will still place
//! it, so reporting its submission as a per-request failure would describe a request the
//! store holds. The cases drive real HTTP through the router the production entrypoint
//! serves, over a table spanning what that rule generalises over — which refusal a fresh
//! submission of those values would earn, and which channel the pending request was taken
//! for:
//!
//! * a repeat whose channel the campaign's `channelSubtypeConfig` no longer configures
//!   (de-configured while the campaign is still `Running`, which
//!   `UpdateCampaignChannelSubtypeConfig` serves);
//! * a repeat carrying an `expirationTime` the clock has already passed;
//! * a repeat that is both, and a byte-identical repeat as the baseline;
//! * the same rule on `PutProfileOutboundRequestBatch`, whose `expirationTime` is
//!   optional, so a repeat may carry a passed instant or none at all.
//!
//! Every case carries a FRESH `clientToken` beside the repeat in the same batch, so each
//! also pins the other direction: a submission the campaign holds nothing for still earns
//! the per-request refusal its own values ask for.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State;

use super::common::{
    call, create_campaign_with, drive_lifecycle, instant, router_with_engine, two_channel_config,
    Harness,
};

/// A `channelSubtypeConfig` configuring exactly the channel blocks `members` names, taken
/// from the harness's shared telephony-and-SMS config so this suite cannot word a block
/// differently from the suites beside it.
fn config_for(members: &[&str]) -> Value {
    let whole = two_channel_config();
    let mut config = serde_json::Map::new();
    for member in members {
        let block = whole
            .get(*member)
            .unwrap_or_else(|| panic!("{member:?} is not a block of the shared two-channel config"))
            .clone();
        config.insert((*member).to_string(), block);
    }
    Value::Object(config)
}

/// The `channelSubtypeParameters` a dial request for the channel `member` names carries,
/// with every member that union member's own shape marks `@required` (source:
/// `TelephonyChannelSubtypeParameters`, which requires `destinationPhoneNumber` with
/// `attributes`, and `SmsChannelSubtypeParameters`, which requires
/// `destinationPhoneNumber` with `templateParameters`).
fn parameters_for(member: &str) -> Value {
    match member {
        "telephony" => json!({
            "telephony": {"destinationPhoneNumber": "+15555550100", "attributes": {}}
        }),
        "sms" => json!({
            "sms": {"destinationPhoneNumber": "+15555550101", "templateParameters": {}}
        }),
        other => panic!("{other:?} is not a channelSubtypeParameters member this suite submits"),
    }
}

/// The `ChannelSubtype` value the campaign's configuration and its buffer name the
/// channel `member` by (source: the model's `ChannelSubtype` enum).
fn channel_subtype_of(member: &str) -> &'static str {
    match member {
        "telephony" => "TELEPHONY",
        "sms" => "SMS",
        other => panic!("{other:?} is not a channel block this suite submits"),
    }
}

/// One dial request: `clientToken`, the `expirationTime` `offset_secs` from now, and the
/// parameters of `member`'s channel.
fn dial_request(client_token: &str, member: &str, offset_secs: f64) -> Value {
    json!({
        "clientToken": client_token,
        "expirationTime": instant(offset_secs),
        "channelSubtypeParameters": parameters_for(member),
    })
}

/// One profile outbound request: `clientToken` with the `profileId` the member's modelled
/// `^[a-f0-9]{32}$` pattern admits, and the `expirationTime` `offset_secs` from now when
/// the row carries one at all (the member is optional).
fn profile_request(client_token: &str, offset_secs: Option<f64>) -> Value {
    let mut request = json!({
        "clientToken": client_token,
        "profileId": "0123456789abcdef0123456789abcdef",
    });
    if let Some(offset_secs) = offset_secs {
        request["expirationTime"] = Value::String(instant(offset_secs));
    }
    request
}

/// What one batch answered: `(clientToken, id)` for every successful request and
/// `(clientToken, failureCode, id)` for every failed one. A batch reporting each request
/// on its own is HTTP 200 whatever those reports say.
#[allow(clippy::type_complexity)]
async fn submit(
    router: &Harness,
    region: &str,
    campaign: &str,
    suffix: &str,
    member: &str,
    requests: Vec<Value>,
    case: &str,
) -> (
    Vec<(String, String)>,
    Vec<(String, String, Option<String>)>,
) {
    let mut body = serde_json::Map::new();
    body.insert(member.to_string(), Value::Array(requests));
    let (status, response) = call(
        router,
        region,
        "PUT",
        &format!("/v2/campaigns/{campaign}{suffix}"),
        &Value::Object(body),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a batch reporting each request on its own is still HTTP 200, got \
         {status} {response}"
    );
    let text_at = |entry: &Value, member: &str| -> String {
        entry
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or("<absent>")
            .to_string()
    };
    let entries = |member: &str| -> Vec<Value> {
        response
            .get(member)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let successful = entries("successfulRequests")
        .iter()
        .map(|entry| (text_at(entry, "clientToken"), text_at(entry, "id")))
        .collect();
    let failed = entries("failedRequests")
        .iter()
        .map(|entry| {
            (
                text_at(entry, "clientToken"),
                text_at(entry, "failureCode"),
                entry
                    .get("id")
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
            )
        })
        .collect();
    (successful, failed)
}

/// The id a batch reported for `client_token`, asserting it was reported as taken at all.
fn taken_id(successful: &[(String, String)], client_token: &str, case: &str) -> String {
    successful
        .iter()
        .find(|(token, _)| token == client_token)
        .map(|(_, id)| id.clone())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {client_token:?} reported as taken, got {successful:?}")
        })
}

/// What the campaign's dial buffer holds under `client_token`: the id it was taken
/// under and the `ChannelSubtype` the stored record derives.
fn buffered_dial(
    engine: &engine::InMemoryEngine,
    region: &str,
    campaign: &str,
    client_token: &str,
) -> Option<(String, Option<String>)> {
    engine
        .state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>()
        .lock()
        .campaign(region, campaign)
        .expect("the campaign under test")
        .outbound_requests
        .get(client_token)
        .map(|stored| (stored.id.clone(), stored.channel_subtype().map(str::to_string)))
}

/// The id the campaign's profile buffer holds under `client_token`.
fn buffered_profile(
    engine: &engine::InMemoryEngine,
    region: &str,
    campaign: &str,
    client_token: &str,
) -> Option<String> {
    engine
        .state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>()
        .lock()
        .campaign(region, campaign)
        .expect("the campaign under test")
        .profile_outbound_requests
        .get(client_token)
        .map(|stored| stored.id.clone())
}

/// The dial requests the campaign still has pending, as the store derives it from each
/// record's stored `expirationTime`.
fn pending_dial(engine: &engine::InMemoryEngine, region: &str, campaign: &str) -> usize {
    engine
        .state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>()
        .lock()
        .campaign(region, campaign)
        .expect("the campaign under test")
        .pending_outbound_requests(SystemTime::now())
}

/// One repeated dial batch: the channel the accepted submission was taken for, the
/// channels the campaign is configured for by the time the repeat arrives, and the
/// `expirationTime` offset the repeat carries.
#[derive(Debug, Clone, Copy)]
struct Repeat {
    case: &'static str,
    taken_for: &'static str,
    configured_then: &'static [&'static str],
    repeat_expiration_secs: f64,
}

/// Each row differs along what the rule generalises over: which refusal a FRESH
/// submission of the repeated values would earn (none, a channel the campaign is not
/// configured for, an expiration already passed, both) and which channel the pending
/// request was taken for.
const REPEATS: &[Repeat] = &[
    Repeat {
        case: "a byte-identical repeat",
        taken_for: "telephony",
        configured_then: &["telephony", "sms"],
        repeat_expiration_secs: 3_600.0,
    },
    Repeat {
        case: "a repeat whose telephony channel was de-configured meanwhile",
        taken_for: "telephony",
        configured_then: &["sms"],
        repeat_expiration_secs: 3_600.0,
    },
    Repeat {
        case: "a repeat whose SMS channel was de-configured meanwhile",
        taken_for: "sms",
        configured_then: &["telephony"],
        repeat_expiration_secs: 3_600.0,
    },
    Repeat {
        case: "a repeat carrying an expiration the clock has long passed",
        taken_for: "telephony",
        configured_then: &["telephony", "sms"],
        repeat_expiration_secs: -3_600.0,
    },
    Repeat {
        case: "a repeat carrying an expiration one second behind the clock",
        taken_for: "sms",
        configured_then: &["telephony", "sms"],
        repeat_expiration_secs: -1.0,
    },
    Repeat {
        case: "a repeat both de-configured and carrying a passed expiration",
        taken_for: "sms",
        configured_then: &["telephony"],
        repeat_expiration_secs: -3_600.0,
    },
];

/// While the campaign still has the request pending, a repeat under its `clientToken` is
/// answered with the id that request was given — and a fresh token submitting the same
/// values in the same batch still earns the refusal those values ask for.
#[tokio::test]
async fn a_repeat_is_answered_with_the_id_of_the_request_still_pending() {
    let region = "us-west-2";
    let instance = "repeat-answers-pending-token";
    let (router, engine) = router_with_engine();

    for (row, repeat) in REPEATS.iter().enumerate() {
        let case = format!("{} (row {row})", repeat.case);
        let campaign = create_campaign_with(
            &router,
            region,
            instance,
            &format!("repeat-{row}"),
            json!({"channelSubtypeConfig": two_channel_config()}),
        )
        .await;
        drive_lifecycle(&router, region, &campaign, &["start"], &case).await;

        // The submission the campaign accepts and keeps.
        let (successful, failed) = submit(
            &router,
            region,
            &campaign,
            "/outbound-requests",
            "outboundRequests",
            vec![dial_request("pending", repeat.taken_for, 3_600.0)],
            &case,
        )
        .await;
        assert!(
            failed.is_empty(),
            "case {case:?}: the first submission is for a configured channel inside its \
             expiration, got {successful:?} / {failed:?}"
        );
        let accepted_id = taken_id(&successful, "pending", &case);

        // The campaign's configuration can change under a pending request:
        // `UpdateCampaignChannelSubtypeConfig` declares no invalid-state error, so it is
        // served while the campaign is Running.
        let (status, body) = call(
            &router,
            region,
            "POST",
            &format!("/v2/campaigns/{campaign}/channel-subtype-config"),
            &json!({"channelSubtypeConfig": config_for(repeat.configured_then)}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the channel-subtype config to be written while the \
             campaign is Running, got {status} {body}"
        );

        let (successful, failed) = submit(
            &router,
            region,
            &campaign,
            "/outbound-requests",
            "outboundRequests",
            vec![
                dial_request("pending", repeat.taken_for, repeat.repeat_expiration_secs),
                dial_request("fresh", repeat.taken_for, repeat.repeat_expiration_secs),
            ],
            &case,
        )
        .await;

        assert_eq!(
            taken_id(&successful, "pending", &case),
            accepted_id,
            "case {case:?}: a pending request answers its token with the id it was given, \
             got {successful:?} / {failed:?}"
        );

        // The other direction: the same values under a token the campaign holds nothing
        // for are judged on their own merits.
        let fresh_refused = !repeat.configured_then.contains(&repeat.taken_for)
            || repeat.repeat_expiration_secs <= 0.0;
        if fresh_refused {
            assert_eq!(
                failed,
                vec![("fresh".to_string(), "InvalidInput".to_string(), None)],
                "case {case:?}: a fresh token submitting these values is refused with the \
                 modelled code and no dial id, got {failed:?}"
            );
            assert_eq!(
                successful.len(),
                1,
                "case {case:?}: only the repeat is reported as taken, got {successful:?}"
            );
        } else {
            assert!(
                failed.is_empty(),
                "case {case:?}: these values are dialable, so nothing fails, got \
                 {successful:?} / {failed:?}"
            );
            assert_ne!(
                taken_id(&successful, "fresh", &case),
                accepted_id,
                "case {case:?}: a token the campaign holds nothing for mints its own id, \
                 got {successful:?}"
            );
        }

        // And the repeat stored nothing further: the campaign still holds exactly the
        // request it accepted, under its own id and for the channel it was taken for.
        assert_eq!(
            buffered_dial(&engine, region, &campaign, "pending"),
            Some((
                accepted_id.clone(),
                Some(channel_subtype_of(repeat.taken_for).to_string())
            )),
            "case {case:?}: the repeated request must still be buffered as it was taken"
        );
        let pending = pending_dial(&engine, region, &campaign);
        let expected_pending = if fresh_refused { 1 } else { 2 };
        assert_eq!(
            pending, expected_pending,
            "case {case:?}: expected {expected_pending} pending request(s) in the buffer, \
             got {pending}"
        );
    }
}

/// `PutProfileOutboundRequestBatch` holds to the same rule, over the forms its OPTIONAL
/// `expirationTime` lets a repeat take: the instant the accepted request carried, one the
/// clock has passed, and none at all.
#[tokio::test]
async fn a_repeated_profile_request_is_answered_with_its_pending_id() {
    let region = "eu-west-1";
    let instance = "repeat-answers-pending-profile-token";
    let (router, engine) = router_with_engine();

    // (case, the expiration offset the repeat carries, whether a FRESH token carrying it
    // is dialable)
    let rows: &[(&str, Option<f64>, bool)] = &[
        ("a byte-identical repeat", Some(3_600.0), true),
        ("a repeat carrying no expiration at all", None, true),
        (
            "a repeat carrying an expiration the clock has passed",
            Some(-3_600.0),
            false,
        ),
        (
            "a repeat carrying an expiration one second behind the clock",
            Some(-1.0),
            false,
        ),
    ];

    for (row, (case, offset_secs, fresh_dialable)) in rows.iter().enumerate() {
        let case = format!("{case} (row {row})");
        let campaign = create_campaign_with(
            &router,
            region,
            instance,
            &format!("profile-repeat-{row}"),
            json!({}),
        )
        .await;
        drive_lifecycle(&router, region, &campaign, &["start"], &case).await;

        let (successful, failed) = submit(
            &router,
            region,
            &campaign,
            "/profile-outbound-requests",
            "profileOutboundRequests",
            vec![profile_request("pending", Some(3_600.0))],
            &case,
        )
        .await;
        assert!(
            failed.is_empty(),
            "case {case:?}: the first submission is inside its expiration, got \
             {successful:?} / {failed:?}"
        );
        let accepted_id = taken_id(&successful, "pending", &case);

        let (successful, failed) = submit(
            &router,
            region,
            &campaign,
            "/profile-outbound-requests",
            "profileOutboundRequests",
            vec![
                profile_request("pending", *offset_secs),
                profile_request("fresh", *offset_secs),
            ],
            &case,
        )
        .await;
        assert_eq!(
            taken_id(&successful, "pending", &case),
            accepted_id,
            "case {case:?}: a pending profile request answers its token with the id it was \
             given, got {successful:?} / {failed:?}"
        );
        if *fresh_dialable {
            assert!(
                failed.is_empty(),
                "case {case:?}: these values are placeable, so nothing fails, got \
                 {successful:?} / {failed:?}"
            );
        } else {
            assert_eq!(
                failed,
                vec![("fresh".to_string(), "InvalidInput".to_string(), None)],
                "case {case:?}: a fresh token carrying a passed expiration is refused with \
                 the modelled code and no id, got {failed:?}"
            );
        }
        assert_eq!(
            buffered_profile(&engine, region, &campaign, "pending"),
            Some(accepted_id.clone()),
            "case {case:?}: the repeated profile request must still be buffered under the \
             id it was taken with"
        );
    }
}
