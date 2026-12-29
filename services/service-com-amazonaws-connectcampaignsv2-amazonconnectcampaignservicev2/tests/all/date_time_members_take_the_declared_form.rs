// SPDX-License-Identifier: CC0-1.0

//! The FORM a timestamp member of this model travels in on the JSON wire, driven end to
//! end through one operation of each shape that carries one.
//!
//! Every case drives real HTTP through the router the production entrypoint serves, so
//! each assertion exercises the restJson1 wire protocol, the modelled constraints and
//! the handlers together.
//!
//! The rule under test: a timestamp member whose model declares
//! `@timestampFormat("date-time")` — every timestamp member of this model, since they
//! all target `TimeStamp` (`smithy_query(query="shape", shape="TimeStamp")`) — is READ
//! from and WRITTEN to the wire as an RFC 3339 date-time string, never as the
//! epoch-seconds number the restJson1 protocol defaults to for a member whose schema
//! reports no format. That form is supplied once, for every such member of this service,
//! at the protocol seam `crate::service` installs; this suite drives it through the four
//! request-borne shapes that hold a timestamp:
//!
//! * `Schedule$startTime` / `$endTime`, in both directions — `UpdateCampaignSchedule`
//!   reads the window and `DescribeCampaign` reports it back;
//! * `OutboundRequest$expirationTime`, read by `PutOutboundRequestBatch`;
//! * `ProfileOutboundRequest$expirationTime`, read by `PutProfileOutboundRequestBatch`;
//! * `TaskChannelSubtypeParameters$scheduledTime`, read by `PutOutboundRequestBatch` as
//!   well — it travels inside the `OutboundRequest$channelSubtypeParameters` union that
//!   operation takes, and the record the batch writes keeps it.
//!
//! WHICH members those are is not restated here: [`census`] names every timestamp member
//! of this model beside the operation this suite drives it through — the four shapes a
//! REQUEST carries one in, bulleted above, and the two a campaign projection REPORTS one
//! in, named in the paragraph below — and
//! [`the_timestamp_members_this_suite_names_are_the_models`] reads that membership back
//! out of `smithy-model/` and holds both the census and this header to it — so a model
//! that grows a timestamp member, or a header that tables fewer than the model declares,
//! fails here instead of leaving a member in no census at all.
//!
//! The rows span what the rule generalises over: the rendering a client sends (an
//! instant on the second and instants carrying a fractional group), which member of the
//! shape carries it, which operation reads it, and which projection reports it back —
//! including `Campaign$lastModifiedTime` and `CampaignSummary$lastModifiedTime`,
//! timestamp members of the same model that no request carries and that no hand-written
//! schema ever covered, so the form is shown to come from the one seam and not from the
//! shapes that once declared it themselves.
//!
//! A date-time STRING is what tells the declared form apart from the protocol default:
//! the JSON codec reads a bare number as epoch seconds whatever the member's format, but
//! it parses a STRING with the member's format, so an RFC 3339 string reaches a handler
//! only where the `date-time` form is in force — and a response renders one only there
//! too.

use std::collections::BTreeSet;

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::ChannelSubtypeParameters;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State;
use service_common::date_time_json::{date_time_of, date_time_text};

use super::buffered_requests_keep_what_was_submitted::{running_campaign, take_all};
use super::common::{
    call, create_campaign, describe_campaign, router, router_with_engine, Harness,
};
use super::configuration_gate_membership_is_the_models::model;
use super::counted_rule_censuses_state_their_bullets::header_lines;

/// The region every case here signs for.
const REGION: &str = "ap-southeast-2";

/// The namespace this model's own shapes are qualified with.
const NAMESPACE: &str = "com.amazonaws.connectcampaignsv2#";

/// The timestamp shape of the Smithy prelude, which no model declares and any member may
/// target directly.
const PRELUDE_TIMESTAMP: &str = "smithy.api#Timestamp";

/// This suite's own source, which the census case reads this header's bullets back out of
/// rather than trusting the prose above to have been kept.
const SUITE_SOURCE: &str = include_str!("date_time_members_take_the_declared_form.rs");

/// How far into the future every request of the task case expires: far enough that no row
/// is weighed as expired, which is a rule of its own (`outbound_request_expiration.rs`).
/// 2100-01-01T00:00:00Z.
const TASK_EXPIRES_AT_SECS: i64 = 4_102_444_800;

/// One timestamp member of this model: the `Shape$member` the model spells it as, the
/// operation this suite drives the declared form through for it, and the spelling this
/// suite's own header names it by.
#[derive(Debug, Clone, Copy)]
struct TimestampMember {
    /// `Shape$member`, as [`modelled_timestamp_members`] reads it off the model.
    member: &'static str,
    /// Which operation of this suite reads or reports it.
    driven_by: &'static str,
    /// The text the header names it by — shape-qualified, so no row of the census can be
    /// satisfied by the mention another row stands on.
    header_spelling: &'static str,
}

/// Every timestamp member this model holds, beside the operation this suite drives the
/// declared form through for it.
///
/// The census the header prints, in one place a case can read: its membership is read
/// back out of `smithy-model/` by
/// [`the_timestamp_members_this_suite_names_are_the_models`], so it is this model's list
/// of timestamp members and not a restatement of one.
fn census() -> Vec<TimestampMember> {
    vec![
        TimestampMember {
            member: "Schedule$startTime",
            driven_by: "read by UpdateCampaignSchedule, reported by DescribeCampaign and \
                        ListCampaigns",
            header_spelling: "`Schedule$startTime`",
        },
        TimestampMember {
            member: "Schedule$endTime",
            driven_by: "read by UpdateCampaignSchedule, reported by DescribeCampaign and \
                        ListCampaigns",
            // The header names the window's two members in one bullet, so the row is held
            // to that bullet's whole opening rather than to a member name any shape could
            // carry.
            header_spelling: "`Schedule$startTime` / `$endTime`",
        },
        TimestampMember {
            member: "OutboundRequest$expirationTime",
            driven_by: "read by PutOutboundRequestBatch",
            header_spelling: "`OutboundRequest$expirationTime`",
        },
        TimestampMember {
            member: "ProfileOutboundRequest$expirationTime",
            driven_by: "read by PutProfileOutboundRequestBatch",
            header_spelling: "`ProfileOutboundRequest$expirationTime`",
        },
        TimestampMember {
            member: "TaskChannelSubtypeParameters$scheduledTime",
            driven_by: "read by PutOutboundRequestBatch, inside the channelSubtypeParameters \
                        union",
            header_spelling: "`TaskChannelSubtypeParameters$scheduledTime`",
        },
        TimestampMember {
            member: "Campaign$lastModifiedTime",
            driven_by: "reported by DescribeCampaign, carried by no request",
            header_spelling: "`Campaign$lastModifiedTime`",
        },
        TimestampMember {
            member: "CampaignSummary$lastModifiedTime",
            driven_by: "reported by ListCampaigns, carried by no request",
            header_spelling: "`CampaignSummary$lastModifiedTime`",
        },
    ]
}

/// The instants a row sends, as `(case, seconds since the epoch, nanoseconds)`.
///
/// Each one is well in the future, so no row is about a campaign the clock has completed
/// or a request the buffer has expired; the fractional parts are whole milliseconds,
/// which is the precision this service keeps (`schedule_timestamp_precision.rs` is the
/// rule about the remainder).
fn instants() -> Vec<(&'static str, i64, u32)> {
    vec![
        ("an instant on the second", 4_070_908_800, 0),
        ("an instant carrying milliseconds", 4_070_908_801, 123_000_000),
        ("an instant one millisecond past the second", 4_070_908_802, 1_000_000),
        ("an instant 900 milliseconds past the second", 4_070_995_200, 900_000_000),
    ]
}

/// `secs`.`nanos` as the RFC 3339 text a `date-time` member carries on the wire, through
/// the shared renderer every service of this wire family writes such a member with
/// ([`service_common::date_time_json::date_time_text`]).
fn wire_text(secs: i64, nanos: u32) -> String {
    date_time_text(&DateTime::from_secs_and_nanos(secs, nanos)).expect("a formattable instant")
}

/// The instant `member` of `object` carries, asserting it is on the wire as a date-time
/// STRING — the whole point of the rule — and that the string is one the shared RFC 3339
/// reader accepts ([`service_common::date_time_json::date_time_of`]).
fn date_time_member(object: &Value, member: &str, case: &str) -> DateTime {
    let value = &object[member];
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {member} to be reported as a date-time string, got {value}"
        )
    });
    date_time_of(text).unwrap_or_else(|| {
        panic!("case {case:?}: {member} {text:?} is not an RFC 3339 date-time")
    })
}

/// The `expires_at` the dial buffer of `campaign` holds for the request taken under
/// `client_token`.
fn stored_dial_expiration(
    engine: &engine::InMemoryEngine,
    campaign: &str,
    client_token: &str,
) -> Option<DateTime> {
    engine
        .state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>()
        .lock()
        .campaign(REGION, campaign)
        .expect("the campaign under test")
        .outbound_requests
        .get(client_token)
        .map(|stored| stored.expires_at)
}

/// The `expires_at` the profile buffer of `campaign` holds for the request taken under
/// `client_token` — the outer `None` for a token the buffer does not hold, the inner one
/// for a request that carried no expiration.
fn stored_profile_expiration(
    engine: &engine::InMemoryEngine,
    campaign: &str,
    client_token: &str,
) -> Option<Option<DateTime>> {
    engine
        .state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>()
        .lock()
        .campaign(REGION, campaign)
        .expect("the campaign under test")
        .profile_outbound_requests
        .get(client_token)
        .map(|stored| stored.expires_at)
}

/// The `scheduledTime` the dial buffer of `campaign` holds in the TASK block of the
/// request taken under `client_token` — the outer `None` for a token the buffer does not
/// hold, the inner one for a task block that carried no scheduled time.
///
/// The member sits one level down from the request, inside the
/// `channelSubtypeParameters` union the record keeps whole
/// (`buffered_requests_keep_what_was_submitted.rs` is the rule about keeping it), so this
/// reader opens that union rather than a field beside it.
fn stored_task_scheduled_time(
    engine: &engine::InMemoryEngine,
    campaign: &str,
    client_token: &str,
) -> Option<Option<DateTime>> {
    engine
        .state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>()
        .lock()
        .campaign(REGION, campaign)
        .expect("the campaign under test")
        .outbound_requests
        .get(client_token)
        .map(|stored| match &stored.channel_subtype_parameters {
            ChannelSubtypeParameters::Task(task) => task.scheduled_time,
            other => panic!(
                "expected the record under {client_token:?} to hold a task block, got {other:?}"
            ),
        })
}

/// A campaign's window is read from the wire as a date-time string and reported back as
/// one: `UpdateCampaignSchedule` takes the text and `DescribeCampaign` answers the same
/// instant, in the same form, for every rendering in the table.
#[tokio::test]
async fn a_schedule_window_travels_as_date_time_strings_in_both_directions() {
    let router = router();
    let id = create_campaign(&router, REGION, "date-time-form-instance", "windowed", None).await;

    for (case, secs, nanos) in instants() {
        // The two members carry DIFFERENT instants, so neither assertion can pass on
        // the other's value: the window opens at the row's instant and closes an hour
        // later.
        let start = wire_text(secs, nanos);
        let end = wire_text(secs + 3_600, nanos);
        let (status, body) = call(
            &router,
            REGION,
            "POST",
            &format!("/v2/campaigns/{id}/schedule"),
            &json!({"schedule": {"startTime": start, "endTime": end}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateCampaignSchedule expected 200 for the date-time strings \
             {start:?}/{end:?}, got {status} {body}"
        );

        let campaign = describe_campaign(&router, REGION, &id, case).await;
        let schedule = &campaign["schedule"];
        for (member, expected_secs) in [("startTime", secs), ("endTime", secs + 3_600)] {
            let expected = DateTime::from_secs_and_nanos(expected_secs, nanos);
            let actual = date_time_member(schedule, member, case);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {member} to report {expected:?}, got {actual:?}"
            );
        }
    }
}

/// `OutboundRequest$expirationTime` is read as a date-time string: the batch takes every
/// rendering in the table and the record it writes holds the instant that text names.
#[tokio::test]
async fn a_dial_request_expiration_is_read_as_a_date_time_string() {
    let (router, engine) = router_with_engine();
    let campaign = running_campaign(&router, REGION, "date-time-dial-instance").await;

    let cases = instants();
    let requests: Vec<Value> = cases
        .iter()
        .enumerate()
        .map(|(row, (_, secs, nanos))| {
            json!({
                "clientToken": format!("dial-{row}"),
                "expirationTime": wire_text(*secs, *nanos),
                "channelSubtypeParameters": {"telephony": {
                    "destinationPhoneNumber": "+15555550100",
                    "attributes": {}
                }},
            })
        })
        .collect();
    take_all(
        &router,
        REGION,
        &campaign,
        "outbound-requests",
        "outboundRequests",
        requests,
    )
    .await;

    for (row, (case, secs, nanos)) in cases.iter().enumerate() {
        let token = format!("dial-{row}");
        let expected = DateTime::from_secs_and_nanos(*secs, *nanos);
        let actual = stored_dial_expiration(&engine, &campaign, &token).unwrap_or_else(|| {
            panic!("case {case:?}: expected the dial buffer to hold a record under {token:?}")
        });
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the record to hold the instant the date-time string \
             named, {expected:?}, got {actual:?}"
        );
    }
}

/// `ProfileOutboundRequest$expirationTime` is read the same way, through the other batch
/// operation — and a request that carries none stores none, so the read is of the member
/// the request sent and not of a value the handler supplies.
#[tokio::test]
async fn a_profile_request_expiration_is_read_as_a_date_time_string() {
    let (router, engine) = router_with_engine();
    let campaign = running_campaign(&router, REGION, "date-time-profile-instance").await;

    // `ProfileId`'s @pattern is `^[a-f0-9]{32}$`, so each row names a profile of exactly
    // 32 hex characters.
    let profile_of = |row: usize| -> String { format!("{:0>31}{row:x}", "abcdef0123456789abcdef") };

    let cases = instants();
    let mut requests: Vec<Value> = cases
        .iter()
        .enumerate()
        .map(|(row, (_, secs, nanos))| {
            json!({
                "clientToken": format!("profile-{row}"),
                "profileId": profile_of(row),
                "expirationTime": wire_text(*secs, *nanos),
            })
        })
        .collect();
    // The member is OPTIONAL, so one row leaves it out altogether.
    requests.push(json!({
        "clientToken": "profile-without-expiration",
        "profileId": profile_of(cases.len()),
    }));
    take_all(
        &router,
        REGION,
        &campaign,
        "profile-outbound-requests",
        "profileOutboundRequests",
        requests,
    )
    .await;

    for (row, (case, secs, nanos)) in cases.iter().enumerate() {
        let token = format!("profile-{row}");
        let expected = DateTime::from_secs_and_nanos(*secs, *nanos);
        let actual = stored_profile_expiration(&engine, &campaign, &token).unwrap_or_else(|| {
            panic!("case {case:?}: expected the profile buffer to hold a record under {token:?}")
        });
        assert_eq!(
            actual,
            Some(expected),
            "case {case:?}: expected the record to hold the instant the date-time string \
             named, {expected:?}, got {actual:?}"
        );
    }

    let case = "a profile request carrying no expiration";
    let actual = stored_profile_expiration(&engine, &campaign, "profile-without-expiration")
        .unwrap_or_else(|| panic!("case {case:?}: expected the profile buffer to hold a record"));
    assert_eq!(
        actual, None,
        "case {case:?}: expected the record to hold no expiration, got {actual:?}"
    );
}

/// `TaskChannelSubtypeParameters$scheduledTime` is read as a date-time string by the same
/// batch operation: the member travels inside the `channelSubtypeParameters` union
/// `PutOutboundRequestBatch` takes, and the record the batch writes holds the instant that
/// text names — while a task block carrying no scheduled time stores none, so the read is
/// of the member the request sent and not of a value the handler supplies.
#[tokio::test]
async fn a_task_scheduled_time_is_read_as_a_date_time_string() {
    let (router, engine) = router_with_engine();
    let campaign = running_campaign(&router, REGION, "date-time-task-instance").await;

    // The row's instant is the SCHEDULED one; every request of the batch expires at the
    // same far-future instant, so a failure here is about `scheduledTime` alone.
    let expires_at = wire_text(TASK_EXPIRES_AT_SECS, 0);

    let cases = instants();
    let mut requests: Vec<Value> = cases
        .iter()
        .enumerate()
        .map(|(row, (_, secs, nanos))| {
            json!({
                "clientToken": format!("task-{row}"),
                "expirationTime": expires_at,
                // `TaskChannelSubtypeParameters` marks `taskName` alone @required.
                "channelSubtypeParameters": {"task": {
                    "taskName": format!("Call the customer back, row {row}"),
                    "scheduledTime": wire_text(*secs, *nanos),
                }},
            })
        })
        .collect();
    // The member is OPTIONAL, so one row leaves it out altogether.
    requests.push(json!({
        "clientToken": "task-without-a-scheduled-time",
        "expirationTime": expires_at,
        "channelSubtypeParameters": {"task": {"taskName": "Call the customer back, unscheduled"}},
    }));
    take_all(
        &router,
        REGION,
        &campaign,
        "outbound-requests",
        "outboundRequests",
        requests,
    )
    .await;

    for (row, (case, secs, nanos)) in cases.iter().enumerate() {
        let token = format!("task-{row}");
        let expected = DateTime::from_secs_and_nanos(*secs, *nanos);
        let actual = stored_task_scheduled_time(&engine, &campaign, &token).unwrap_or_else(|| {
            panic!("case {case:?}: expected the dial buffer to hold a record under {token:?}")
        });
        assert_eq!(
            actual,
            Some(expected),
            "case {case:?}: expected the record to hold the instant the date-time string \
             named, {expected:?}, got {actual:?}"
        );
    }

    let case = "a task block carrying no scheduled time";
    let actual = stored_task_scheduled_time(&engine, &campaign, "task-without-a-scheduled-time")
        .unwrap_or_else(|| panic!("case {case:?}: expected the dial buffer to hold a record"));
    assert_eq!(
        actual, None,
        "case {case:?}: expected the record to hold no scheduled time, got {actual:?}"
    );
}

/// EVERY timestamp member a campaign projection carries is reported as a date-time
/// string, through a second writer of the window and a second reader of it: the form
/// comes from the one seam, not from the three shapes that once declared it themselves.
///
/// The members are every timestamp a campaign reports — the two `Schedule` members a
/// `CreateCampaign` body carried, and `lastModifiedTime`, which no request carries and no
/// hand-written schema ever covered — read back through both projections of a campaign
/// (`DescribeCampaign` and the `ListCampaigns` summary).
#[tokio::test]
async fn every_timestamp_member_a_campaign_reports_is_a_date_time_string() {
    let router = router();

    for (case, secs, nanos) in instants() {
        let window = json!({
            "startTime": wire_text(secs, nanos),
            "endTime": wire_text(secs + 7_200, nanos),
        });
        let id = create_campaign(
            &router,
            REGION,
            "date-time-projection-instance",
            &format!("born-at-{secs}-{nanos}"),
            Some(window),
        )
        .await;

        let described = describe_campaign(&router, REGION, &id, case).await;
        let summary = campaign_summary(&router, REGION, &id, case).await;
        for (read, projection) in [("DescribeCampaign", &described), ("ListCampaigns", &summary)] {
            let case = format!("{case}, projected by {read}");
            for (member, expected_secs) in [("startTime", secs), ("endTime", secs + 7_200)] {
                let expected = DateTime::from_secs_and_nanos(expected_secs, nanos);
                let actual = date_time_member(&projection["schedule"], member, &case);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {member} to report {expected:?}, got {actual:?}"
                );
            }
            // The record's own stamp is a timestamp member of the same model, so it
            // takes the same form — and it is one no request carried.
            date_time_member(projection, "lastModifiedTime", &case);
        }
    }
}

/// The `CampaignSummary` `ListCampaigns` projects for `id`.
async fn campaign_summary(router: &Harness, region: &str, id: &str, case: &str) -> Value {
    let (status, body) = call(
        router,
        region,
        "POST",
        "/v2/campaigns-summary",
        &json!({"maxResults": 50}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListCampaigns expected 200, got {status} {body}"
    );
    body["campaignSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListCampaigns returned no list: {body}"))
        .iter()
        .find(|summary| summary["id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("case {case:?}: {id} is not in the listing: {body}"))
        .clone()
}

/// Every `Shape$member` of this service's own `smithy-model/` that carries an instant:
/// a member, or a collection's member slot, whose target is a shape of type `timestamp`
/// — the membership the census above is held to, read rather than restated.
fn modelled_timestamp_members() -> BTreeSet<String> {
    // The crate's one reader of its own model, so this case loads it exactly as the
    // sibling model-pinning suites do.
    let model = model();
    let shapes = model["shapes"]
        .as_object()
        .expect("the model declares shapes");

    // Every shape a member can target and be carrying an instant: each timestamp this
    // model declares of its own, and the prelude's, which a member may target directly
    // and which the model therefore does not list.
    let mut timestamp_shapes: BTreeSet<&str> = BTreeSet::from([PRELUDE_TIMESTAMP]);
    for (shape_id, shape) in shapes {
        if shape["type"] == json!("timestamp") {
            // The premise the whole suite rests on: a timestamp shape of this model
            // declares the form, so targeting one IS carrying a `date-time`.
            assert_eq!(
                shape["traits"]["smithy.api#timestampFormat"],
                json!("date-time"),
                "case {shape_id:?}: expected every timestamp shape of this model to declare \
                 the form this suite drives, got {shape}"
            );
            timestamp_shapes.insert(shape_id);
        }
    }
    // The shape the header's prose names as the one they all target is one of them.
    let own = format!("{NAMESPACE}TimeStamp");
    assert!(
        timestamp_shapes.contains(own.as_str()),
        "case \"TimeStamp\": expected the model to declare the timestamp shape this suite \
         names, got {timestamp_shapes:?}"
    );

    let mut members = BTreeSet::new();
    for (shape_id, shape) in shapes {
        let shape_name = shape_id.strip_prefix(NAMESPACE).unwrap_or(shape_id);
        // A structure's or union's own members...
        if let Some(declared) = shape["members"].as_object() {
            for (member, definition) in declared {
                let name = format!("{shape_name}${member}");
                if let Some(target) = timestamp_target(definition, &timestamp_shapes) {
                    assert_a_prelude_member_declares_the_form(&name, target, definition);
                    members.insert(name);
                }
            }
        }
        // ...and the member slots a collection carries instead, so a list of instants or
        // a map with instants in it is a timestamp member of this model too.
        for slot in ["member", "key", "value"] {
            let name = format!("{shape_name}${slot}");
            if let Some(target) = timestamp_target(&shape[slot], &timestamp_shapes) {
                assert_a_prelude_member_declares_the_form(&name, target, &shape[slot]);
                members.insert(name);
            }
        }
    }
    members
}

/// The timestamp shape `definition` targets, of those `timestamp_shapes` holds, or `None`
/// for a definition that carries no instant.
fn timestamp_target<'a>(
    definition: &'a Value,
    timestamp_shapes: &BTreeSet<&str>,
) -> Option<&'a str> {
    definition["target"]
        .as_str()
        .filter(|target| timestamp_shapes.contains(target))
}

/// A member that reaches past this model's own timestamp shapes to the prelude's takes no
/// declared form from its shape, so it has to declare one itself for the rule to hold of
/// it: this is the check of that, by `Shape$member` name. A member targeting one of the
/// model's own shapes takes the form from there and needs none.
fn assert_a_prelude_member_declares_the_form(name: &str, target: &str, definition: &Value) {
    if target != PRELUDE_TIMESTAMP {
        return;
    }
    assert_eq!(
        definition["traits"]["smithy.api#timestampFormat"],
        json!("date-time"),
        "case {name:?}: a member targeting the prelude's timestamp takes no form from its \
         shape, so it must declare one, got {definition}"
    );
}

/// The census this suite prints and reads is the MODEL's: every member of this model that
/// targets the timestamp shape has a row in [`census`] and a mention in this suite's own
/// header, and no row names a member the model does not declare.
///
/// This is what keeps the header from drifting into an index of fewer members than the
/// model holds: a reader who takes it as that index reads every timestamp member there
/// is, and an author adding one has a row to extend.
#[test]
fn the_timestamp_members_this_suite_names_are_the_models() {
    let modelled = modelled_timestamp_members();
    let named: BTreeSet<String> = census()
        .into_iter()
        .map(|row| row.member.to_string())
        .collect();
    assert_eq!(
        named, modelled,
        "case \"the census membership\": expected this suite to name exactly the timestamp \
         members the model declares, got {named:?} against {modelled:?}"
    );

    // The header is the census a reader actually reads, so each member is held to be
    // named there too, in the spelling its row says the header names it by. The header is
    // taken off the source by the crate's one reader of a module header, the sibling
    // census suite's [`super::counted_rule_censuses_state_their_bullets::header_lines`].
    let header: String = header_lines(SUITE_SOURCE).join("\n");
    for row in census() {
        let TimestampMember {
            member,
            driven_by,
            header_spelling,
        } = row;
        // A spelling the header is held to must name the member it stands for, so no row
        // can be satisfied by a mention of a different member.
        let (_, member_name) = member
            .split_once('$')
            .unwrap_or_else(|| panic!("case {member:?}: a census row names Shape$member"));
        assert!(
            header_spelling.contains(member_name),
            "case {member:?}: expected the spelling this row holds the header to \
             ({header_spelling:?}) to name {member_name:?}"
        );
        assert!(
            header.contains(header_spelling),
            "case {member:?}: expected this suite's header to name the member it drives \
             ({driven_by}), got a header that does not spell it {header_spelling:?}"
        );
    }
}
