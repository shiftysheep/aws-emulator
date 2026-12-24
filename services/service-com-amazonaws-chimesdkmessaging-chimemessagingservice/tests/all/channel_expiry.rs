// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DELETION a channel's `ExpirationSettings` owe.
//!
//! RULE under test: expiration settings are not a label on a channel — they are the interval
//! after which the service deletes it ("the period in days after which the system
//! automatically deletes a channel",
//! `smithy_query(query="doc", shape="ExpirationSettings", member="ExpirationDays")`), counted
//! from the instant the channel's `ExpirationCriterion` names. So once that interval has
//! elapsed the channel is gone: `DescribeChannel` refuses it exactly as it refuses a channel
//! `DeleteChannel` took away, `ListChannels` no longer pages it, and the ARN is withdrawn for
//! the family's shared tagging routes. A channel still inside its interval, and one carrying
//! no settings at all, is held however old it is.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — and the table spans what the rule generalises over: both
//! `ExpirationCriterion` wire values, `ExpirationDays` at each modelled bound and between
//! them, whether the settings were written by `CreateChannel` or by
//! `PutChannelExpirationSettings`, whether the channel has a last message at all, and each
//! side of the interval.
//!
//! The intervals are measured in DAYS, so no case waits for one: the stored channel's own
//! timestamps are placed in the past (nothing in the API moves them), which is the same
//! store the service would hold had the channel really been created that long ago.

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::state::{
    ComAmazonawsChimesdkmessagingChimemessagingserviceState, DELETION_WINDOW_MILLIS,
    MILLIS_PER_EXPIRATION_DAY,
};

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator`/`Reply` and `channel_messaging.rs`'s `@httpLabel`
// encoder rather than copying either.
use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, CREATOR};
use crate::channel_messaging::encode;

/// `ExpirationDays`' modelled bounds, from
/// `smithy_query(query="shape", shape="ExpirationSettings")` (`range 1..5475`).
const EXPIRATION_DAYS_MIN: i64 = 1;
const EXPIRATION_DAYS_MAX: i64 = 5475;
/// Every value `ExpirationCriterion` accepts on the wire, from
/// `smithy_query(query="shape", shape="ExpirationCriterion")`.
const CREATED_TIMESTAMP: &str = "CREATED_TIMESTAMP";
const LAST_MESSAGE_TIMESTAMP: &str = "LAST_MESSAGE_TIMESTAMP";

/// One hour, the unit the deletion window is stated in: "a background process deletes expired
/// channels within 6 hours of expiration"
/// (`smithy_query(query="doc", shape="PutChannelExpirationSettings")`), so
/// [`DELETION_WINDOW_MILLIS`] is six of these.
const MILLIS_PER_HOUR: i64 = 60 * 60 * 1_000;

/// The wire `ExpirationSettings` for `days` on `criterion`.
fn settings(days: i64, criterion: &str) -> Value {
    json!({ "ExpirationDays": days, "ExpirationCriterion": criterion })
}

/// `CreateChannel` as [`CREATOR`], with the expiration settings and tags the row names,
/// answering the minted ARN.
async fn create_channel(
    emulator: &Emulator,
    case: &str,
    token: &str,
    expiration: Option<&Value>,
    tags: &[(&str, &str)],
) -> String {
    let mut request = json!({
        "AppInstanceArn": APP_INSTANCE,
        "Name": token,
        // PUBLIC, so the channel is one `ListChannels` pages for any caller of the app
        // instance: what the rule is about is whether the channel is still THERE.
        "Privacy": "PUBLIC",
        "ClientRequestToken": token,
    });
    if let Some(expiration) = expiration {
        request["ExpirationSettings"] = expiration.clone();
    }
    if !tags.is_empty() {
        request["Tags"] = Value::Array(
            tags.iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect(),
        );
    }
    let reply = emulator
        .call(CREATOR, "POST", "/channels", Some(&request))
        .await;
    assert_eq!(
        reply.status, 201,
        "case {case:?}: CreateChannel must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateChannel must return a ChannelArn"))
        .to_string()
}

/// `PutChannelExpirationSettings` as [`CREATOR`].
async fn put_expiration_settings(
    emulator: &Emulator,
    channel_arn: &str,
    expiration: Option<&Value>,
) -> Reply {
    let body = match expiration {
        Some(expiration) => json!({ "ExpirationSettings": expiration }),
        None => json!({}),
    };
    emulator
        .call(
            CREATOR,
            "PUT",
            &format!("/channels/{}/expiration-settings", encode(channel_arn)),
            Some(&body),
        )
        .await
}

/// `SendChannelMessage` of one PERSISTENT message, which is what sets the channel's
/// `LastMessageTimestamp`.
async fn send_message(emulator: &Emulator, case: &str, channel_arn: &str, token: &str) {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/messages", encode(channel_arn)),
            Some(&json!({
                "Content": "hello",
                "Type": "STANDARD",
                "Persistence": "PERSISTENT",
                "ClientRequestToken": token,
            })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "case {case:?}: SendChannelMessage must answer 201, got {} {:?}",
        reply.status, reply.body
    );
}

/// `DescribeChannel` as [`CREATOR`].
async fn describe_channel(emulator: &Emulator, channel_arn: &str) -> Reply {
    emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{}", encode(channel_arn)),
            None,
        )
        .await
}

/// Whether `ListChannels` still pages `channel_arn` for the app instance it belongs to.
async fn listed(emulator: &Emulator, case: &str, channel_arn: &str) -> bool {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels?app-instance-arn={}", encode(APP_INSTANCE)),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListChannels must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["Channels"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListChannels must answer a Channels list"))
        .iter()
        .any(|summary| summary["ChannelArn"].as_str() == Some(channel_arn))
}

/// Move the stored channel's own instants `created_days_back` and `last_message_days_back`
/// days into the past — the store the service would hold had the channel been created, and
/// its last message sent, that long ago.
///
/// This is the only way a case can drive an interval the model states in DAYS: no operation
/// of the API writes a channel's `CreatedTimestamp` or `LastMessageTimestamp`, and a test
/// must not wait for a clock.
fn age_channel(
    emulator: &Emulator,
    case: &str,
    channel_arn: &str,
    created_days_back: i64,
    last_message_days_back: i64,
) {
    age_channel_millis(
        emulator,
        case,
        channel_arn,
        created_days_back * MILLIS_PER_EXPIRATION_DAY,
        last_message_days_back * MILLIS_PER_EXPIRATION_DAY,
    );
}

/// [`age_channel`] in MILLISECONDS, for the rows that have to land inside a window measured
/// in hours rather than days.
fn age_channel_millis(
    emulator: &Emulator,
    case: &str,
    channel_arn: &str,
    created_back_millis: i64,
    last_message_back_millis: i64,
) {
    let store = emulator
        .engine()
        .state::<ComAmazonawsChimesdkmessagingChimemessagingserviceState>();
    let mut store = store.lock();
    let channel = store
        .channels
        .get_mut(channel_arn)
        .unwrap_or_else(|| panic!("case {case:?}: the channel under test must be stored"));
    channel.created_millis -= created_back_millis;
    // The channel's `LastMessageTimestamp` is the instant of the newest message it holds,
    // so a channel's last message is moved back by moving the messages themselves.
    for message in &mut channel.messages {
        message.created_millis -= last_message_back_millis;
    }
}

/// One row of the expiry table.
#[derive(Debug)]
struct Case {
    label: &'static str,
    /// A per-row suffix, so each row's channel and idempotency token are its own.
    id: &'static str,
    /// The settings the row configures, and `None` for a channel given none.
    settings: Option<(i64, &'static str)>,
    /// Whether the settings are written by `CreateChannel` rather than by
    /// `PutChannelExpirationSettings`.
    at_create: bool,
    /// Whether the channel is sent one persistent message, so it has a
    /// `LastMessageTimestamp`.
    with_message: bool,
    /// How many days back the channel's `CreatedTimestamp` is placed.
    created_days_back: i64,
    /// How many days back its `LastMessageTimestamp` is placed.
    last_message_days_back: i64,
    /// Whether the service must still hold the channel afterwards.
    expected_held: bool,
}

/// RULE: a channel is deleted once the interval its `ExpirationSettings` configure has
/// elapsed, counted from the instant its `ExpirationCriterion` names — its
/// `CreatedTimestamp`, or the `LastMessageTimestamp` of its last persistent message, falling
/// back to its creation when it has none — so from that instant on `DescribeChannel` refuses
/// it as a channel scope the caller cannot reach and `ListChannels` no longer pages it; a
/// channel still inside its interval, and one carrying no settings, is held however old it
/// is.
#[tokio::test]
async fn a_channel_is_deleted_once_its_configured_interval_has_elapsed() {
    let cases = [
        Case {
            label: "no expiration settings at all, on a very old channel",
            id: "none",
            settings: None,
            at_create: false,
            with_message: true,
            created_days_back: 10_000,
            last_message_days_back: 9_000,
            expected_held: true,
        },
        Case {
            label: "the modelled minimum day count on the creation instant, one day past it",
            id: "min-past",
            settings: Some((EXPIRATION_DAYS_MIN, CREATED_TIMESTAMP)),
            at_create: false,
            with_message: false,
            created_days_back: EXPIRATION_DAYS_MIN + 1,
            last_message_days_back: 0,
            expected_held: false,
        },
        Case {
            label: "the modelled minimum day count on the creation instant, inside it",
            id: "min-inside",
            settings: Some((EXPIRATION_DAYS_MIN, CREATED_TIMESTAMP)),
            at_create: false,
            with_message: false,
            created_days_back: 0,
            last_message_days_back: 0,
            expected_held: true,
        },
        Case {
            label: "the modelled maximum day count on the creation instant, one day past it",
            id: "max-past",
            settings: Some((EXPIRATION_DAYS_MAX, CREATED_TIMESTAMP)),
            at_create: false,
            with_message: false,
            created_days_back: EXPIRATION_DAYS_MAX + 1,
            last_message_days_back: 0,
            expected_held: false,
        },
        Case {
            label: "the modelled maximum day count on the creation instant, one day inside it",
            id: "max-inside",
            settings: Some((EXPIRATION_DAYS_MAX, CREATED_TIMESTAMP)),
            at_create: false,
            with_message: false,
            created_days_back: EXPIRATION_DAYS_MAX - 1,
            last_message_days_back: 0,
            expected_held: true,
        },
        Case {
            label: "a day count between the bounds written by the create, one day past it",
            id: "create-past",
            settings: Some((90, CREATED_TIMESTAMP)),
            at_create: true,
            with_message: false,
            created_days_back: 91,
            last_message_days_back: 0,
            expected_held: false,
        },
        Case {
            label: "a day count between the bounds written by the create, one day inside it",
            id: "create-inside",
            settings: Some((90, CREATED_TIMESTAMP)),
            at_create: true,
            with_message: false,
            created_days_back: 89,
            last_message_days_back: 0,
            expected_held: true,
        },
        Case {
            label: "the last-message criterion, a message one day past the interval",
            id: "msg-past",
            settings: Some((30, LAST_MESSAGE_TIMESTAMP)),
            at_create: false,
            with_message: true,
            created_days_back: 100,
            last_message_days_back: 31,
            expected_held: false,
        },
        Case {
            label: "the last-message criterion, a recent message on a far older channel",
            id: "msg-recent",
            settings: Some((30, LAST_MESSAGE_TIMESTAMP)),
            at_create: false,
            with_message: true,
            created_days_back: 100,
            last_message_days_back: 1,
            expected_held: true,
        },
        Case {
            label: "the last-message criterion on a channel that has no message, one day past \
                    the interval from its creation",
            id: "msg-none",
            settings: Some((EXPIRATION_DAYS_MIN, LAST_MESSAGE_TIMESTAMP)),
            at_create: true,
            with_message: false,
            created_days_back: EXPIRATION_DAYS_MIN + 1,
            last_message_days_back: 0,
            expected_held: false,
        },
    ];

    let emulator = Emulator::new();
    for case in &cases {
        let wire = case
            .settings
            .map(|(days, criterion)| settings(days, criterion));
        let at_create = if case.at_create { wire.as_ref() } else { None };
        let channel_arn = create_channel(&emulator, case.label, case.id, at_create, &[]).await;
        if case.with_message {
            send_message(&emulator, case.label, &channel_arn, case.id).await;
        }
        if !case.at_create {
            let reply = put_expiration_settings(&emulator, &channel_arn, wire.as_ref()).await;
            assert_eq!(
                reply.status, 200,
                "case {:?}: PutChannelExpirationSettings must answer 200, got {} {:?}",
                case.label, reply.status, reply.body
            );
        }
        // Inside its interval the channel is still served, whichever row this is: what each
        // row then changes is only how long ago the criterion's instant was.
        let before = describe_channel(&emulator, &channel_arn).await;
        assert_eq!(
            before.status, 200,
            "case {:?}: the channel must be served before its interval elapses, got {} {:?}",
            case.label, before.status, before.body
        );

        age_channel(
            &emulator,
            case.label,
            &channel_arn,
            case.created_days_back,
            case.last_message_days_back,
        );

        let described = describe_channel(&emulator, &channel_arn).await;
        let expected_status = if case.expected_held { 200 } else { 403 };
        assert_eq!(
            described.status, expected_status,
            "case {:?} ({:?}, created {} days back, last message {} days back): expected \
             DescribeChannel to answer {expected_status}, got {} {:?}",
            case.label,
            case.settings,
            case.created_days_back,
            case.last_message_days_back,
            described.status,
            described.body
        );
        if !case.expected_held {
            // A channel the service no longer holds is a channel scope the caller cannot
            // reach — the one refusal this service answers for an ARN it holds nothing
            // under, exactly as after a `DeleteChannel`.
            assert_eq!(
                described.error_code(),
                "ForbiddenException",
                "case {:?}: an expired channel owes the modelled 403, body {:?}",
                case.label,
                described.body
            );
        }
        let still_listed = listed(&emulator, case.label, &channel_arn).await;
        assert_eq!(
            still_listed, case.expected_held,
            "case {:?}: expected ListChannels to page the channel: {}, got {still_listed}",
            case.label, case.expected_held
        );
    }
}

/// RULE: the interval in force is the one the LATEST accepted write left — "the system honors
/// the new settings" — so a longer interval written over a shorter one keeps a channel the
/// shorter one would have deleted, and a shorter one written over a longer one deletes a
/// channel the longer one would have kept.
#[tokio::test]
async fn the_interval_in_force_is_the_one_the_latest_write_left() {
    // Each row: the settings the create carries, the settings put over them, how many days
    // back the creation instant is then placed, and whether the channel survives it.
    let cases = [
        (
            "a longer interval put over a shorter one",
            (EXPIRATION_DAYS_MIN, CREATED_TIMESTAMP),
            Some((EXPIRATION_DAYS_MAX, CREATED_TIMESTAMP)),
            EXPIRATION_DAYS_MIN + 1,
            true,
        ),
        (
            "a shorter interval put over a longer one",
            (EXPIRATION_DAYS_MAX, CREATED_TIMESTAMP),
            Some((EXPIRATION_DAYS_MIN, CREATED_TIMESTAMP)),
            EXPIRATION_DAYS_MIN + 1,
            false,
        ),
        (
            "the settings removed altogether",
            (EXPIRATION_DAYS_MIN, CREATED_TIMESTAMP),
            None,
            EXPIRATION_DAYS_MIN + 1,
            true,
        ),
    ];

    let emulator = Emulator::new();
    for (index, (label, created_with, put, created_days_back, expected_held)) in
        cases.iter().enumerate()
    {
        let token = format!("replace-{index}");
        let channel_arn = create_channel(
            &emulator,
            label,
            &token,
            Some(&settings(created_with.0, created_with.1)),
            &[],
        )
        .await;
        let wire = put.map(|(days, criterion)| settings(days, criterion));
        let reply = put_expiration_settings(&emulator, &channel_arn, wire.as_ref()).await;
        assert_eq!(
            reply.status, 200,
            "case {label:?}: PutChannelExpirationSettings must answer 200, got {} {:?}",
            reply.status, reply.body
        );

        age_channel(&emulator, label, &channel_arn, *created_days_back, 0);

        let described = describe_channel(&emulator, &channel_arn).await;
        let expected_status = if *expected_held { 200 } else { 403 };
        assert_eq!(
            described.status, expected_status,
            "case {label:?} (created {created_days_back} days back): expected DescribeChannel \
             to answer {expected_status}, got {} {:?}",
            described.status, described.body
        );
    }
}

/// RULE: the deletion an elapsed interval owes is the deletion `DeleteChannel` performs, so it
/// takes the channel's sub-resources with it and WITHDRAWS the ARN for the family's shared
/// tagging routes — a sibling serving those routes must not report a channel the service has
/// deleted as a live, untagged one.
#[tokio::test]
async fn an_expired_channel_leaves_no_resource_behind_for_the_shared_tagging_routes() {
    let emulator = Emulator::new();
    let case = "a tagged channel whose interval has elapsed";
    let channel_arn = create_channel(
        &emulator,
        case,
        "withdrawn",
        Some(&settings(EXPIRATION_DAYS_MIN, CREATED_TIMESTAMP)),
        &[("env", "dev")],
    )
    .await;
    send_message(&emulator, case, &channel_arn, "withdrawn-message").await;

    // While the channel is live its tags are served.
    let listed_tags = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/tags?arn={}", encode(&channel_arn)),
            None,
        )
        .await;
    assert_eq!(
        listed_tags.status, 200,
        "case {case:?}: a live channel's tags must be served, got {} {:?}",
        listed_tags.status, listed_tags.body
    );

    age_channel(&emulator, case, &channel_arn, EXPIRATION_DAYS_MIN + 1, 0);

    // The messages went with the channel: the channel scope itself is no longer reachable,
    // which is what every sub-resource of it is read through.
    let messages = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{}/messages", encode(&channel_arn)),
            None,
        )
        .await;
    assert_eq!(
        messages.status, 403,
        "case {case:?}: ListChannelMessages must refuse an expired channel, got {} {:?}",
        messages.status, messages.body
    );

    let after = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/tags?arn={}", encode(&channel_arn)),
            None,
        )
        .await;
    assert_eq!(
        (after.status, after.body.get("Code").and_then(Value::as_str)),
        (400, Some("NotFound")),
        "case {case:?}: a tagging call naming an expired channel owes this service's refusal \
         for an ARN it holds no resource under, got {} {:?}",
        after.status,
        after.body
    );
    assert_eq!(
        after.body.get("Message").and_then(Value::as_str),
        Some(format!("resource {channel_arn} does not exist").as_str()),
        "case {case:?}: the refusal must name the ARN it is about, got {:?}",
        after.body
    );
}

/// One row of the deletion-window table.
#[derive(Debug)]
struct WindowCase {
    label: &'static str,
    /// A per-row suffix, so each row's channel and idempotency token are its own.
    id: &'static str,
    /// The interval the row configures, in days, and the criterion it is counted from.
    days: i64,
    criterion: &'static str,
    /// How far past its due instant the channel is placed.
    past_due_millis: i64,
    /// Whether the service must still hold the channel afterwards.
    expected_held: bool,
}

/// RULE: a resource whose automatic deletion the service performs with a background process
/// within a documented window after it falls due stays PRESENT and operable for that whole
/// window — reads serve it as the active resource it still is, and writes to it, the one
/// resetting its expiry included, are honoured — and it is removed only from the far end of
/// that window on.
///
/// Here that is "a background process deletes expired channels within 6 hours of expiration.
/// Actual deletion times may vary" plus "expired channels that have not yet been deleted
/// appear as active, and you can update their expiration settings"
/// (`smithy_query(query="doc", shape="PutChannelExpirationSettings")`).
#[tokio::test]
async fn an_expired_channel_appears_as_active_until_the_deletion_window_closes() {
    // Each row places the channel a stated distance past its due instant: inside the window
    // the channel is still served, from its far end on it is gone. Both `ExpirationCriterion`
    // values and the modelled `range 1..5475`'s bounds are spanned.
    let cases = [
        WindowCase {
            label: "at the due instant itself",
            id: "window-at-due",
            days: EXPIRATION_DAYS_MIN,
            criterion: CREATED_TIMESTAMP,
            past_due_millis: 0,
            expected_held: true,
        },
        WindowCase {
            label: "one hour into the deletion window",
            id: "window-one-hour-in",
            days: 90,
            criterion: CREATED_TIMESTAMP,
            past_due_millis: MILLIS_PER_HOUR,
            expected_held: true,
        },
        WindowCase {
            label: "one hour before the deletion window closes",
            id: "window-nearly-closed",
            days: EXPIRATION_DAYS_MAX,
            criterion: CREATED_TIMESTAMP,
            past_due_millis: DELETION_WINDOW_MILLIS - MILLIS_PER_HOUR,
            expected_held: true,
        },
        WindowCase {
            label: "one hour into the deletion window, on the last-message criterion",
            id: "window-message-in",
            days: 30,
            criterion: LAST_MESSAGE_TIMESTAMP,
            past_due_millis: MILLIS_PER_HOUR,
            expected_held: true,
        },
        WindowCase {
            label: "at the far end of the deletion window",
            id: "window-closed",
            days: EXPIRATION_DAYS_MIN,
            criterion: CREATED_TIMESTAMP,
            past_due_millis: DELETION_WINDOW_MILLIS,
            expected_held: false,
        },
        WindowCase {
            label: "one hour past the deletion window",
            id: "window-past",
            days: 90,
            criterion: CREATED_TIMESTAMP,
            past_due_millis: DELETION_WINDOW_MILLIS + MILLIS_PER_HOUR,
            expected_held: false,
        },
        WindowCase {
            label: "one hour past the deletion window, on the last-message criterion",
            id: "window-message-past",
            days: 30,
            criterion: LAST_MESSAGE_TIMESTAMP,
            past_due_millis: DELETION_WINDOW_MILLIS + MILLIS_PER_HOUR,
            expected_held: false,
        },
    ];

    let emulator = Emulator::new();
    for case in &cases {
        let wire = settings(case.days, case.criterion);
        let channel_arn =
            create_channel(&emulator, case.label, case.id, Some(&wire), &[]).await;
        let on_last_message = case.criterion == LAST_MESSAGE_TIMESTAMP;
        if on_last_message {
            send_message(&emulator, case.label, &channel_arn, case.id).await;
        }

        // Place the instant the criterion names exactly `past_due_millis` past the point at
        // which the configured interval ran out.
        let back = case.days * MILLIS_PER_EXPIRATION_DAY + case.past_due_millis;
        let (created_back, message_back) = if on_last_message {
            // The creation instant goes back at least as far as the message it holds.
            (back + MILLIS_PER_EXPIRATION_DAY, back)
        } else {
            (back, 0)
        };
        age_channel_millis(&emulator, case.label, &channel_arn, created_back, message_back);

        let described = describe_channel(&emulator, &channel_arn).await;
        let expected_status = if case.expected_held { 200 } else { 403 };
        assert_eq!(
            described.status, expected_status,
            "case {:?} ({} days on {}, {} ms past due): expected DescribeChannel to answer \
             {expected_status}, got {} {:?}",
            case.label,
            case.days,
            case.criterion,
            case.past_due_millis,
            described.status,
            described.body
        );
        let still_listed = listed(&emulator, case.label, &channel_arn).await;
        assert_eq!(
            still_listed, case.expected_held,
            "case {:?}: expected ListChannels to page the channel: {}, got {still_listed}",
            case.label, case.expected_held
        );

        if case.expected_held {
            // "Appear as active": the expired channel is served with the very settings that
            // made it expire, like any other channel of the app instance.
            assert_eq!(
                described.body["Channel"]["ExpirationSettings"], wire,
                "case {:?}: an expired channel inside its window must still report its \
                 settings, got {:?}",
                case.label, described.body
            );
        }

        // And the put the documentation calls out: honoured inside the window, refused once
        // the channel is gone.
        let put = put_expiration_settings(&emulator, &channel_arn, Some(&wire)).await;
        assert_eq!(
            put.status, expected_status,
            "case {:?}: expected PutChannelExpirationSettings to answer {expected_status}, \
             got {} {:?}",
            case.label, put.status, put.body
        );
        if !case.expected_held {
            assert_eq!(
                put.error_code(),
                "ForbiddenException",
                "case {:?}: a channel the window has already removed owes the modelled 403, \
                 body {:?}",
                case.label,
                put.body
            );
        }
    }
}

/// RULE: the settings written to an already-expired resource inside its deletion window are
/// the ones in force from then on — "the system honors the new settings" — so a write that
/// moves the due instant out, or removes the expiry altogether, RETAINS a resource the
/// previous settings would have had deleted, while one that leaves the resource expired
/// leaves its pending deletion where it was.
#[tokio::test]
async fn an_expired_channel_that_is_not_yet_deleted_honors_the_new_expiration_settings() {
    // Each row: the settings put over the channel once it is already expired but still inside
    // its window, and whether the channel survives the window of the OLD settings closing.
    let cases = [
        (
            "a longer interval put over an elapsed one",
            "recover-longer",
            Some((EXPIRATION_DAYS_MAX, CREATED_TIMESTAMP)),
            true,
        ),
        (
            "an interval counted from the last message put over an elapsed one",
            "recover-criterion",
            Some((EXPIRATION_DAYS_MAX, LAST_MESSAGE_TIMESTAMP)),
            true,
        ),
        (
            "the settings removed altogether",
            "recover-cleared",
            None,
            true,
        ),
        (
            "the same elapsed interval written again",
            "recover-same",
            Some((EXPIRATION_DAYS_MIN, CREATED_TIMESTAMP)),
            false,
        ),
    ];

    let emulator = Emulator::new();
    for (label, id, put, expected_held) in cases {
        let created_with = settings(EXPIRATION_DAYS_MIN, CREATED_TIMESTAMP);
        let channel_arn =
            create_channel(&emulator, label, id, Some(&created_with), &[]).await;
        // One hour past the due instant: expired, and inside the documented window.
        age_channel_millis(
            &emulator,
            label,
            &channel_arn,
            EXPIRATION_DAYS_MIN * MILLIS_PER_EXPIRATION_DAY + MILLIS_PER_HOUR,
            0,
        );

        let wire = put.map(|(days, criterion)| settings(days, criterion));
        let reply = put_expiration_settings(&emulator, &channel_arn, wire.as_ref()).await;
        assert_eq!(
            reply.status, 200,
            "case {label:?}: PutChannelExpirationSettings must be honoured on an expired \
             channel that has not been deleted, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.body.get("ExpirationSettings"),
            wire.as_ref(),
            "case {label:?}: the put must echo the settings now in force, got {:?}",
            reply.body
        );

        // Move the channel past the far end of the window the OLD settings' due instant
        // opened: what decides its fate from here is only the settings the put left.
        age_channel_millis(&emulator, label, &channel_arn, DELETION_WINDOW_MILLIS, 0);

        let described = describe_channel(&emulator, &channel_arn).await;
        let expected_status = if expected_held { 200 } else { 403 };
        assert_eq!(
            described.status, expected_status,
            "case {label:?}: expected DescribeChannel to answer {expected_status} once the \
             old settings' window closed, got {} {:?}",
            described.status, described.body
        );
        if expected_held {
            assert_eq!(
                described.body["Channel"]["ExpirationSettings"],
                wire.clone().unwrap_or(Value::Null),
                "case {label:?}: the retained channel must report the settings the put left, \
                 got {:?}",
                described.body
            );
        }
    }
}
