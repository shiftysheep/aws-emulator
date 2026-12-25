// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what an EDIT of a stored channel message is held to.
//!
//! RULE under test: `UpdateChannelMessage` replaces only `Content`, `Metadata` and
//! `ContentType` and leaves every other stored member of the message where it is
//! (`smithy_query(query="operation", operation="UpdateChannelMessage")` declares no
//! `MessageAttributes` and no `Target` member), so every retention bound is applied to the
//! footprint of the record AS IT WOULD BE STORED — the request's members together with the
//! members the message keeps — and the channel's retention bounds are re-applied after the
//! write, exactly as they are for the send that appends a message and the channel-flow
//! callback that rewrites one.
//!
//! RULE under test, second: a write this service REPORTS as applied leaves the record it
//! wrote in the channel — re-applying a retention budget makes room by dropping the oldest
//! OTHER messages, never the record the request just committed — so an accepted
//! `UpdateChannelMessage` is always followed by a `GetChannelMessage` that answers the
//! edited message, whatever position that message holds in the channel's retention order.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the
//! wire in, restJson1 response out — and the tables span what the rule generalises over:
//! how much of the per-message footprint the edited message already keeps (none, some, so
//! much that the largest body no longer fits), which retained member carries it
//! (`MessageAttributes`, `Target`), how large the edit's own body is, and a whole
//! channel's worth of edits against one edit.

use serde_json::{json, Map, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::state::{
    ComAmazonawsChimesdkmessagingChimemessagingserviceState, MAX_MESSAGE_ATTRIBUTE_VALUES,
    MAX_MESSAGE_BYTES, MAX_MESSAGE_BYTES_PER_CHANNEL,
};

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator`/`Reply` and `channel_messaging.rs`'s `@httpLabel`
// encoder rather than copying either.
use crate::channel_membership::{Emulator, Reply, CREATOR, MEMBER};
use crate::channel_messaging::encode;

/// How many UTF-8 BYTES of `Content` a message of `Type` `STANDARD` may carry: Amazon
/// Chime SDK Messaging's published channel-message body limit.
///
/// Stated here independently of the service's own constant, on purpose, for the reason
/// `channel_messaging.rs` states it: the number is what the service owes its callers, so a
/// suite that read it from the implementation could not tell a changed ceiling from an
/// unchanged one.
const MAX_STANDARD_MESSAGE_CONTENT_BYTES: usize = 4096;

/// How many bytes each `MessageAttributes` value a case stores carries:
/// `MessageAttributeStringValue`'s modelled maximum
/// (`smithy_query(query="shape", shape="MessageAttributeStringValue")`: `len 1..512`).
/// `Content` is capped by its type's own ceiling, so the bulk of a large message has to
/// ride on the member the model bounds by count rather than by total size.
const PADDING_VALUE_BYTES: usize = 512;

/// How many padding values a message has to keep for the largest `STANDARD` body to no
/// longer fit beside them inside [`MAX_MESSAGE_BYTES`].
///
/// Counted in the caller's OWN bytes, which is a lower bound on what the store charges the
/// record, so a record holding this many values plus that body is past the per-message
/// budget however the store accounts for the storage each value occupies.
fn crowding_values() -> usize {
    (MAX_MESSAGE_BYTES - MAX_STANDARD_MESSAGE_CONTENT_BYTES) / PADDING_VALUE_BYTES + 1
}

/// `MessageAttributes` carrying `values` padding values of [`PADDING_VALUE_BYTES`] bytes,
/// spread over as many entries as the per-entry value cap needs.
fn padding_attributes(values: usize) -> Value {
    let mut attributes = Map::new();
    let mut remaining = values;
    let mut entry = 0;
    while remaining > 0 {
        let in_this_entry = remaining.min(MAX_MESSAGE_ATTRIBUTE_VALUES);
        attributes.insert(
            format!("pad{entry}"),
            json!({ "StringValues": vec!["p".repeat(PADDING_VALUE_BYTES); in_this_entry] }),
        );
        remaining -= in_this_entry;
        entry += 1;
    }
    Value::Object(attributes)
}

/// `POST /channels/{ChannelArn}/messages` as [`CREATOR`], returning the whole reply.
async fn send(emulator: &Emulator, channel: &str, token: &str, request: Value) -> Reply {
    let mut body = json!({
        "Type": "STANDARD",
        "Persistence": "PERSISTENT",
        "ClientRequestToken": token,
    });
    let object = body.as_object_mut().expect("the send body is an object");
    for (name, value) in request.as_object().expect("the request overlay is an object") {
        object.insert(name.clone(), value.clone());
    }
    emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/messages", encode(channel)),
            Some(&body),
        )
        .await
}

/// The `Metadata` and `ContentType` every edit below carries, named so a case can account
/// for the bytes they ADD to the message they are written onto.
const EDIT_METADATA: &str = "edited";
const EDIT_CONTENT_TYPE: &str = "text/plain";

/// `PUT /channels/{ChannelArn}/messages/{MessageId}` (`UpdateChannelMessage`) as
/// [`CREATOR`].
async fn edit(emulator: &Emulator, channel: &str, message_id: &str, content: &str) -> Reply {
    emulator
        .call(
            CREATOR,
            "PUT",
            &format!(
                "/channels/{}/messages/{}",
                encode(channel),
                encode(message_id)
            ),
            Some(&json!({
                "Content": content,
                "Metadata": EDIT_METADATA,
                "ContentType": EDIT_CONTENT_TYPE,
            })),
        )
        .await
}

/// Every message the channel still holds, oldest first, read through as many pages of
/// `ListChannelMessages` as it takes.
async fn kept_contents(emulator: &Emulator, channel: &str) -> Vec<String> {
    let mut contents = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let next = token
            .as_deref()
            .map(|token| format!("&next-token={}", encode(token)))
            .unwrap_or_default();
        let reply = emulator
            .call(
                CREATOR,
                "GET",
                &format!(
                    "/channels/{}/messages?sort-order=ASCENDING&max-results=50{next}",
                    encode(channel)
                ),
                None,
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "ListChannelMessages must answer 200 while draining the channel, got {} {:?}",
            reply.status, reply.body
        );
        for summary in reply.body["ChannelMessages"]
            .as_array()
            .expect("ChannelMessages must be a list")
        {
            contents.push(
                summary["Content"]
                    .as_str()
                    .expect("every summary carries its Content")
                    .to_string(),
            );
        }
        match reply.body.get("NextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => return contents,
        }
    }
}

/// One row of the per-message footprint table: what the edited message KEEPS, how large
/// the edit's own body is, and the HTTP status the edit owes.
#[derive(Debug)]
struct EditCase {
    label: &'static str,
    /// How many padding values of [`PADDING_VALUE_BYTES`] bytes the message is SENT with —
    /// `MessageAttributes` an edit carries no member for, so the message keeps them.
    retained_values: usize,
    /// Whether the message is sent with a `Target`, which an edit likewise keeps.
    targeted: bool,
    /// How many bytes of `Content` the edit carries.
    edit_content_bytes: usize,
    expected_status: u16,
}

/// RULE: the per-message retention budget an edit is refused on is the footprint of the
/// record the edit WOULD STORE — the request's `Content`, `Metadata` and `ContentType`
/// together with the `MessageAttributes` and `Target` the message keeps, because
/// `UpdateChannelMessage` carries no member for either — so an edit whose body no longer
/// fits beside what the message keeps is refused with HTTP 400 `BadRequestException` and
/// nothing is written, while the same message takes a body that does fit, and an accepted
/// edit leaves the kept members untouched.
#[tokio::test]
async fn an_edit_is_measured_against_the_footprint_the_edited_message_keeps() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("edit-footprint", "edit-footprint-chan", "UNRESTRICTED", "PUBLIC")
        .await;
    // The identity the targeted rows address belongs to the channel, because a target "must be
    // a member of the channel" (`smithy_query(query="doc", shape="SendChannelMessageRequest",
    // member="Target")`) — what these rows are about is the footprint the message keeps, so
    // every send they make has to be one the channel would accept.
    let added = emulator
        .add_member(CREATOR, &channel, MEMBER, "DEFAULT")
        .await;
    assert_eq!(
        added.status, 201,
        "seeding member {MEMBER} must answer 201, got {} {:?}",
        added.status, added.body
    );

    let crowding = crowding_values();
    let cases = [
        EditCase {
            label: "a message keeping nothing, edited with the largest STANDARD body",
            retained_values: 0,
            targeted: false,
            edit_content_bytes: MAX_STANDARD_MESSAGE_CONTENT_BYTES,
            expected_status: 200,
        },
        EditCase {
            label: "a message keeping a Target, edited with the largest STANDARD body",
            retained_values: 0,
            targeted: true,
            edit_content_bytes: MAX_STANDARD_MESSAGE_CONTENT_BYTES,
            expected_status: 200,
        },
        EditCase {
            label: "a message keeping attributes that leave room, edited with the largest \
                    STANDARD body",
            retained_values: MAX_MESSAGE_ATTRIBUTE_VALUES / 2,
            targeted: false,
            edit_content_bytes: MAX_STANDARD_MESSAGE_CONTENT_BYTES,
            expected_status: 200,
        },
        EditCase {
            label: "a message keeping attributes that leave less room than the largest \
                    STANDARD body, edited with that body",
            retained_values: crowding,
            targeted: false,
            edit_content_bytes: MAX_STANDARD_MESSAGE_CONTENT_BYTES,
            expected_status: 400,
        },
        EditCase {
            label: "a message keeping those same attributes and a Target, edited with the \
                    largest STANDARD body",
            retained_values: crowding,
            targeted: true,
            edit_content_bytes: MAX_STANDARD_MESSAGE_CONTENT_BYTES,
            expected_status: 400,
        },
        EditCase {
            label: "a message keeping those same attributes, edited with a body that fits \
                    beside them",
            retained_values: crowding,
            targeted: false,
            edit_content_bytes: 4,
            expected_status: 200,
        },
    ];


    for (index, case) in cases.iter().enumerate() {
        let sent_content = format!("sent-{index}");
        let mut request = json!({ "Content": sent_content, "Metadata": "as sent" });
        let overlay = request.as_object_mut().expect("the overlay is an object");
        if case.retained_values > 0 {
            overlay.insert(
                "MessageAttributes".to_string(),
                padding_attributes(case.retained_values),
            );
        }
        if case.targeted {
            overlay.insert("Target".to_string(), json!([{ "MemberArn": MEMBER }]));
        }
        let sent = send(
            &emulator,
            &channel,
            &format!("edit-footprint-{index}"),
            request,
        )
        .await;
        assert_eq!(
            sent.status, 201,
            "case {:?}: the message the edit is tried on must be accepted, got {} {:?}",
            case.label, sent.status, sent.body
        );
        let message_id = sent.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: the send must return a MessageId", case.label))
            .to_string();

        let new_content = "e".repeat(case.edit_content_bytes);
        let edited = edit(&emulator, &channel, &message_id, &new_content).await;
        assert_eq!(
            edited.status, case.expected_status,
            "case {:?} ({} retained values, {} body bytes): expected HTTP {}, got {} {:?}",
            case.label,
            case.retained_values,
            case.edit_content_bytes,
            case.expected_status,
            edited.status,
            edited.body
        );

        let read_back = emulator.get_message(CREATOR, &channel, &message_id).await;
        assert_eq!(
            read_back.status, 200,
            "case {:?}: the message must still be readable after the edit, got {} {:?}",
            case.label, read_back.status, read_back.body
        );
        let message = &read_back.body["ChannelMessage"];
        if case.expected_status == 400 {
            assert_eq!(
                edited.error_code(),
                "BadRequestException",
                "case {:?}: a refused edit owes BadRequestException, body {:?}",
                case.label,
                edited.body
            );
            assert_eq!(
                message["Content"].as_str(),
                Some(sent_content.as_str()),
                "case {:?}: nothing may be written for a refused edit, stored Content is {:?}",
                case.label,
                message["Content"]
            );
            assert_eq!(
                message["Metadata"].as_str(),
                Some("as sent"),
                "case {:?}: nothing may be written for a refused edit, stored Metadata is {:?}",
                case.label,
                message["Metadata"]
            );
        } else {
            assert_eq!(
                message["Content"].as_str().map(str::len),
                Some(new_content.len()),
                "case {:?}: the edited Content must be readable back whole, got {:?} bytes",
                case.label,
                message["Content"].as_str().map(str::len)
            );
            assert_eq!(
                message["Metadata"].as_str(),
                Some("edited"),
                "case {:?}: the edited Metadata must be readable back, got {:?}",
                case.label,
                message["Metadata"]
            );
        }
        // Whatever the edit answered, the members the edit carries no value for are the
        // ones the message was sent with.
        let kept_values: usize = message["MessageAttributes"]
            .as_object()
            .map(|attributes| {
                attributes
                    .values()
                    .map(|value| {
                        value["StringValues"]
                            .as_array()
                            .map_or(0, |values| values.len())
                    })
                    .sum()
            })
            .unwrap_or(0);
        assert_eq!(
            kept_values, case.retained_values,
            "case {:?}: the message must keep the attributes it was sent with, kept \
             {kept_values} values",
            case.label
        );
        let kept_target = message["Target"][0]["MemberArn"].as_str();
        assert_eq!(
            kept_target,
            case.targeted.then_some(MEMBER),
            "case {:?}: the message must keep the Target it was sent with, kept {:?}",
            case.label,
            kept_target
        );
    }
}

/// RULE: an edit GROWS what a channel retains, so the channel's retention bounds are
/// re-applied after it — the OLDEST messages are dropped until the channel is inside
/// `MAX_MESSAGE_BYTES_PER_CHANNEL` — exactly as they are after the send that appends a
/// message: a run of edits cannot leave a channel retaining more than the budget.
#[tokio::test]
async fn editing_messages_cannot_grow_a_channel_past_its_retention_budget() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("edit-budget", "edit-budget-chan", "UNRESTRICTED", "PUBLIC")
        .await;

    // Enough one-byte messages that growing each to the largest STANDARD body takes the
    // channel past the whole per-channel budget, while the sends themselves are far inside
    // it — so what has to evict here is the EDITING, not the sending.
    let sends = (MAX_MESSAGE_BYTES_PER_CHANNEL / MAX_STANDARD_MESSAGE_CONTENT_BYTES) + 8;
    let mut message_ids = Vec::with_capacity(sends);
    for n in 0..sends {
        let reply = send(
            &emulator,
            &channel,
            &format!("edit-budget-{n}"),
            json!({ "Content": "m" }),
        )
        .await;
        assert_eq!(
            reply.status, 201,
            "case one-byte message {n} of {sends}: SendChannelMessage must answer 201, got {} {:?}",
            reply.status, reply.body
        );
        message_ids.push(
            reply.body["MessageId"]
                .as_str()
                .unwrap_or_else(|| panic!("case message {n}: the send must return a MessageId"))
                .to_string(),
        );
    }
    let before = kept_contents(&emulator, &channel).await;
    assert_eq!(
        before.len(),
        sends,
        "case {sends} one-byte sends: nothing may be evicted while the channel is far \
         inside its byte budget, kept {}",
        before.len()
    );

    // Each edit is accepted on its own (one body at the STANDARD ceiling is far inside the
    // per-message budget), and the messages are edited oldest first — the end the eviction
    // takes from, which it reaches only once the budget is full, by which time those
    // messages have long been edited.
    for (n, message_id) in message_ids.iter().enumerate() {
        let content = format!(
            "{n:08}{}",
            "x".repeat(MAX_STANDARD_MESSAGE_CONTENT_BYTES - 8)
        );
        let reply = edit(&emulator, &channel, message_id, &content).await;
        assert_eq!(
            reply.status, 200,
            "case edit {n} of {sends} to a {MAX_STANDARD_MESSAGE_CONTENT_BYTES}-byte body: \
             UpdateChannelMessage must answer 200, got {} {:?}",
            reply.status, reply.body
        );
    }

    let kept = kept_contents(&emulator, &channel).await;
    // Every message the channel still holds was edited to a body of
    // `MAX_STANDARD_MESSAGE_CONTENT_BYTES` bytes, so the count is a LOWER bound on the
    // caller-supplied bytes the channel retains, stated in the unit the budget is stated
    // in.
    let kept_bytes = kept.len() * MAX_STANDARD_MESSAGE_CONTENT_BYTES;
    assert!(
        kept_bytes <= MAX_MESSAGE_BYTES_PER_CHANNEL,
        "case {sends} edits to {MAX_STANDARD_MESSAGE_CONTENT_BYTES}-byte bodies: the channel \
         must keep at most {MAX_MESSAGE_BYTES_PER_CHANNEL} caller-supplied bytes, kept {} \
         messages carrying at least {kept_bytes}",
        kept.len()
    );
    assert!(
        kept.len() < sends,
        "case {sends} edits to {MAX_STANDARD_MESSAGE_CONTENT_BYTES}-byte bodies: the oldest \
         messages must have been evicted, kept {}",
        kept.len()
    );
    assert_eq!(
        kept.last().map(|content| &content[..8]),
        Some(&*format!("{:08}", sends - 1)),
        "case {sends} edits: the most recently edited message must be kept, newest starts {:?}",
        kept.last().map(|content| &content[..8])
    );

    let evicted = emulator
        .get_message(CREATOR, &channel, &message_ids[0])
        .await;
    assert_eq!(
        evicted.status, 403,
        "case the evicted oldest message: GetChannelMessage must refuse a message the channel \
         no longer holds, got {} {:?}",
        evicted.status, evicted.body
    );
}

/// How many bytes of `Content` each message a channel is FILLED with carries — just inside
/// the largest `STANDARD` body, so the edit under test grows the message it is applied to.
const FILLER_CONTENT_BYTES: usize = 4000;

/// How many padding values of [`PADDING_VALUE_BYTES`] bytes each filler carries, so one
/// filler fills a large share of [`MAX_MESSAGE_BYTES_PER_CHANNEL`] while the record it
/// stores — the padding plus the largest `STANDARD` body an edit can put on it — stays
/// inside [`MAX_MESSAGE_BYTES`]. Filling a channel with few large messages rather than many
/// small ones is what keeps these cases fast.
const FILLER_PADDING_VALUES: usize = 96;

/// What an edit under test ADDS to the footprint of the message it is applied to: the body
/// grows from [`FILLER_CONTENT_BYTES`] to the largest `STANDARD` body, and the `Metadata`
/// and `ContentType` [`edit`] carries are written onto a message sent with neither.
const EDIT_GROWTH_BYTES: usize = MAX_STANDARD_MESSAGE_CONTENT_BYTES - FILLER_CONTENT_BYTES
    + EDIT_METADATA.len()
    + EDIT_CONTENT_TYPE.len();

/// An upper bound on what one record's own `MessageId` can cost a channel's retained
/// footprint: `MessageId`'s modelled maximum
/// (`smithy_query(query="shape", shape="MessageId")`: `len 1..128`). A case sizes the last
/// messages of a fill against this bound so no send of its own can tip the channel past its
/// budget, whatever shape of id the service mints.
const MESSAGE_ID_MAX_BYTES: usize = 128;

/// The caller-supplied bytes `channel_arn` retains right now — the quantity
/// [`MAX_MESSAGE_BYTES_PER_CHANNEL`] budgets.
///
/// No operation of the API reports it, so a case that has to fill a channel to the BRINK of
/// that budget without tipping it over reads the store for its SETUP, the way
/// `channel_expiry.rs` writes the store to drive an interval stated in days. Every
/// assertion these cases make is still made over the wire.
fn retained_bytes(emulator: &Emulator, case: &str, channel_arn: &str) -> usize {
    let store = emulator
        .engine()
        .state::<ComAmazonawsChimesdkmessagingChimemessagingserviceState>();
    let store = store.lock();
    store
        .channels
        .get(channel_arn)
        .unwrap_or_else(|| panic!("case {case:?}: the channel under test must be stored"))
        .stored_bytes()
}

/// One message of a fill: the id the send minted for it, the `Content` it was sent with,
/// and the `ClientRequestToken` and request body that produced it — so a case can replay
/// that very send.
#[derive(Debug, Clone)]
struct Filler {
    message_id: String,
    content: String,
    token: String,
    request: Value,
}

/// Fill `channel` until its retained footprint is within [`EDIT_GROWTH_BYTES`] of
/// [`MAX_MESSAGE_BYTES_PER_CHANNEL`] — close enough that ONE edit takes it past the budget —
/// without any send of the fill itself evicting anything, answering the messages it stored
/// OLDEST FIRST.
///
/// The bulk is stored as large messages (a `STANDARD` body plus [`FILLER_PADDING_VALUES`]
/// padding values), each sent only while the channel's remaining room exceeds what any one
/// record can cost; the last of them carry a body sized to land the channel just inside the
/// budget, so a single edit of any message the channel holds tips it over.
async fn fill_to_the_brink(emulator: &Emulator, case: &str, channel: &str) -> Vec<Filler> {
    let mut stored: Vec<Filler> = Vec::new();
    loop {
        // Each send of the fill consumes at least its own body, so the budget is reached in
        // far fewer than this many: a bound, so a changed accounting can only fail the case
        // rather than loop forever.
        assert!(
            stored.len() < MAX_MESSAGE_BYTES_PER_CHANNEL / MAX_STANDARD_MESSAGE_CONTENT_BYTES,
            "case {case:?}: the fill must reach the channel's byte budget, stored {} messages",
            stored.len()
        );
        let headroom =
            MAX_MESSAGE_BYTES_PER_CHANNEL.saturating_sub(retained_bytes(emulator, case, channel));
        if headroom < EDIT_GROWTH_BYTES {
            return stored;
        }
        let token = format!("{case}-fill-{}", stored.len());
        // A large filler is stored only while the channel has room for the largest record
        // this service accepts; closer in, the body is sized to what is left, against the
        // largest a `MessageId` can cost on top of it.
        let padded = headroom > MAX_MESSAGE_BYTES + MESSAGE_ID_MAX_BYTES;
        let content_bytes = if padded {
            FILLER_CONTENT_BYTES
        } else {
            headroom
                .saturating_sub(MESSAGE_ID_MAX_BYTES + EDIT_GROWTH_BYTES - 1)
                .clamp(1, MAX_STANDARD_MESSAGE_CONTENT_BYTES)
        };
        let content = format!(
            "{:04}{}",
            stored.len(),
            "f".repeat(content_bytes.saturating_sub(4))
        );
        let mut request = json!({ "Content": content });
        if padded {
            request
                .as_object_mut()
                .expect("the overlay is an object")
                .insert(
                    "MessageAttributes".to_string(),
                    padding_attributes(FILLER_PADDING_VALUES),
                );
        }
        let reply = send(emulator, channel, &token, request.clone()).await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: filler {} of the fill must be accepted, got {} {:?}",
            stored.len(),
            reply.status,
            reply.body
        );
        stored.push(Filler {
            message_id: reply.body["MessageId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: the send must return a MessageId"))
                .to_string(),
            content,
            token,
            request,
        });
    }
}

/// One row of the survival table: WHERE in the channel's retention order the edited message
/// sits when the edit takes the channel past its byte budget.
struct SurvivalCase {
    label: &'static str,
    /// A per-row suffix, so each row's channel and idempotency tokens are its own.
    id: &'static str,
    /// Which stored message the row edits, counted from the OLDEST, as a function of how
    /// many messages the fill took.
    target: fn(usize) -> usize,
}

/// RULE: a write the service REPORTS as applied leaves the record it wrote in the channel —
/// re-applying a retention budget makes room by dropping the oldest OTHER messages, never
/// the record the request just committed — so an accepted `UpdateChannelMessage` is always
/// followed by a `GetChannelMessage` that answers the edited message, whatever position that
/// message holds in the channel's retention order and however full the channel was.
#[tokio::test]
async fn an_accepted_edit_keeps_the_message_it_edited_however_full_the_channel_is() {
    let cases = [
        SurvivalCase {
            label: "the channel's OLDEST message, the first candidate an eviction reaches",
            id: "oldest",
            target: |_| 0,
        },
        SurvivalCase {
            label: "the message right after the oldest",
            id: "second",
            target: |_| 1,
        },
        SurvivalCase {
            label: "a message in the middle of the channel",
            id: "middle",
            target: |stored| stored / 2,
        },
        SurvivalCase {
            label: "the channel's NEWEST message",
            id: "newest",
            target: |stored| stored - 1,
        },
    ];

    for case in cases {
        let emulator = Emulator::new();
        let channel = emulator
            .channel(
                &format!("edit-survives-{}", case.id),
                &format!("edit-survives-{}-chan", case.id),
                "UNRESTRICTED",
                "PUBLIC",
            )
            .await;
        let stored = fill_to_the_brink(&emulator, case.id, &channel).await;
        assert!(
            stored.len() > 2,
            "case {:?}: the fill must store more than the message under test and its \
             eviction candidate, stored {}",
            case.label,
            stored.len()
        );
        let target_index = (case.target)(stored.len());
        let target = stored[target_index].clone();
        // The oldest message the eviction may take: the channel's oldest, or the one after
        // it where the row edits the oldest itself.
        let candidate = stored[usize::from(target_index == 0)].clone();
        let before = kept_contents(&emulator, &channel).await;
        assert_eq!(
            before.len(),
            stored.len(),
            "case {:?}: nothing may be evicted while the fill stays inside the budget, kept {}",
            case.label,
            before.len()
        );

        let new_content = "e".repeat(MAX_STANDARD_MESSAGE_CONTENT_BYTES);
        let edited = edit(&emulator, &channel, &target.message_id, &new_content).await;
        assert_eq!(
            edited.status, 200,
            "case {:?}: UpdateChannelMessage must answer 200, got {} {:?}",
            case.label, edited.status, edited.body
        );
        assert_eq!(
            edited.body["MessageId"].as_str(),
            Some(target.message_id.as_str()),
            "case {:?}: the edit must answer for the message it was addressed to, got {:?}",
            case.label,
            edited.body["MessageId"]
        );

        // What the 200 above claims: the edited message is there to be read, carrying what
        // the edit wrote.
        let read_back = emulator
            .get_message(CREATOR, &channel, &target.message_id)
            .await;
        assert_eq!(
            read_back.status, 200,
            "case {:?}: the edited message must still be readable, got {} {:?}",
            case.label, read_back.status, read_back.body
        );
        let message = &read_back.body["ChannelMessage"];
        assert_eq!(
            message["Content"].as_str(),
            Some(new_content.as_str()),
            "case {:?}: the edited Content must be readable back whole, got {:?} bytes",
            case.label,
            message["Content"].as_str().map(str::len)
        );
        assert_eq!(
            message["Metadata"].as_str(),
            Some(EDIT_METADATA),
            "case {:?}: the edited Metadata must be readable back, got {:?}",
            case.label,
            message["Metadata"]
        );
        assert!(
            message["LastEditedTimestamp"].is_number(),
            "case {:?}: an edited message carries a LastEditedTimestamp, got {:?}",
            case.label,
            message["LastEditedTimestamp"]
        );

        // The edit grew the channel past its budget, so the budget did evict — the oldest
        // message that is not the one the edit just wrote.
        let kept = kept_contents(&emulator, &channel).await;
        assert_eq!(
            kept.len(),
            before.len() - 1,
            "case {:?}: the edit must evict exactly the one message its growth needs room \
             for, kept {} of {}",
            case.label,
            kept.len(),
            before.len()
        );
        assert!(
            kept.iter().any(|content| content == &new_content),
            "case {:?}: ListChannelMessages must still report the edited message, kept {:?}",
            case.label,
            kept.iter().map(|content| &content[..4]).collect::<Vec<_>>()
        );
        assert!(
            !kept.iter().any(|content| content == &candidate.content),
            "case {:?}: the oldest OTHER message is what the eviction owes, kept {:?}",
            case.label,
            kept.iter().map(|content| &content[..4]).collect::<Vec<_>>()
        );
        let gone = emulator
            .get_message(CREATOR, &channel, &candidate.message_id)
            .await;
        assert_eq!(
            gone.status, 403,
            "case {:?}: GetChannelMessage must refuse the evicted message, got {} {:?}",
            case.label, gone.status, gone.body
        );

        // The send that produced the edited message is still remembered by the token that
        // produced it, because that record goes only where its message goes: a replay of it
        // answers with the message the edit left in the channel.
        let replay = send(&emulator, &channel, &target.token, target.request.clone()).await;
        assert_eq!(
            replay.status, 201,
            "case {:?}: replaying the send that produced the edited message must answer 201, \
             got {} {:?}",
            case.label, replay.status, replay.body
        );
        assert_eq!(
            replay.body["MessageId"].as_str(),
            Some(target.message_id.as_str()),
            "case {:?}: the replay must answer with the message the first send appended, got \
             {:?}",
            case.label,
            replay.body["MessageId"]
        );
    }
}
