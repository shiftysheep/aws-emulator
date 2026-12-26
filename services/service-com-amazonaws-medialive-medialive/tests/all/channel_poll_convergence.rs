// SPDX-License-Identifier: CC0-1.0

//! What a POLLING client of this service converges on: every read it can poll
//! reports the state the clock already owes, so a bounded poll terminates.
//!
//! The rule, one sentence: a reporting operation of this service brings the
//! store up to the calling instant before it reports, so a transient channel
//! state the clock has made due (`CREATING` -> `IDLE`, `DELETING` -> `DELETED`)
//! and every list derived from it (an input's `AttachedChannels`, "A list of
//! channel IDs that that input is attached to", and the `InputState` that list
//! implies) are reported as settled by WHICHEVER read the client polls — no
//! mutating call is needed to advance the channel, and no reader is the only one
//! that advances it.
//!
//! That is what makes the ordinary create-then-replace sequence over one input
//! terminate: a channel takes an input, a second channel naming that input is
//! refused (`crate::input_attachment_lifecycle` is the suite about THAT
//! refusal's status, code and wording), the holder is deleted, the input is
//! released, and the refused request is accepted. Each leg of it is a poll on a
//! read, and a read that reported a stale store would leave the client polling
//! for a state it can never see.
//!
//! Each row therefore polls ONE read and nothing else: between the call that
//! starts a transition and the first read that could materialise it, no other
//! request reaches the store, and the call that started it ran BEFORE the
//! transition was due — so if the polled read did not settle, the row's poll
//! could not terminate. The store is then checked through the state seam
//! (`service_state_in`), which settles nothing, so a row distinguishes a store
//! the polled read brought up to date from a projection that merely looked
//! right.
//!
//! Every call is driven the way a client drives it, through the crate's shared
//! [`crate::wire`] harness. Nothing here sleeps for a span or asserts on elapsed
//! time: each wait is a poll on the CONDITION with a deadline generous enough
//! that a loaded host cannot fail it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::{
    input_already_attached_message, service_state_in, CHANNEL_NOT_STOPPED_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{attachable_input, channel_encoder_settings};
use crate::wire::{call, error_code, error_message, medialive, Medialive, DEFAULT_REGION};

/// How long a poll waits for a state the clock owes before giving up. Generous
/// on purpose: the span is the service's own, and nothing here asserts on how
/// fast the host runs.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The channel states this suite names (`smithy_query(query="shape",
/// shape="ChannelState")`): the two transient ones a create and a delete start
/// the channel in, and the terminal ones the clock owes them.
const CREATING: &str = "CREATING";
const IDLE: &str = "IDLE";
const DELETING: &str = "DELETING";
const DELETED: &str = "DELETED";

/// The `InputState` an input that no channel attaches any more is in
/// (`smithy_query(query="shape", shape="InputState")`).
const DETACHED: &str = "DETACHED";

/// What a polled read reports once the transition the clock owed has happened:
/// the channel in a `State`, or — for the collection listing of a channel whose
/// delete has settled — no channel at all.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Settled {
    /// The read reports the channel, in this `State`.
    State(String),
    /// The read no longer reports the channel: the account's listing carries
    /// what it currently holds, and a settled tombstone is not one of them.
    Gone,
}

/// The read answering a channel in `state`.
fn in_state(state: &str) -> Settled {
    Settled::State(state.to_string())
}

/// A read that reports a CHANNEL's `State`, which a client polls to learn that a
/// transition has completed.
#[derive(Debug, Clone, Copy)]
enum ChannelRead {
    /// `DescribeChannel` — GET /prod/channels/{ChannelId}, output member
    /// `State`.
    Describe,
    /// `ListChannels` — GET /prod/channels, output member `Channels`, each entry
    /// carrying the same `State`.
    List,
}

impl ChannelRead {
    /// The operation's name, as the model spells it — the case label of every
    /// assertion below.
    fn name(self) -> &'static str {
        match self {
            Self::Describe => "DescribeChannel",
            Self::List => "ListChannels",
        }
    }

    /// What this read converges on once the delete of a channel has settled: the
    /// single-resource describe keeps reporting the tombstone in the terminal
    /// `DELETED` state (which is what an SDK waiter polls for), while the
    /// collection listing reports the channels the account currently holds and
    /// so stops reporting it.
    fn settled_delete(self) -> Settled {
        match self {
            Self::Describe => in_state(DELETED),
            Self::List => Settled::Gone,
        }
    }

    /// What this read reports for `channel_id` right now.
    async fn reported_state(
        self,
        router: &MultiServiceRouter,
        case: &str,
        channel_id: &str,
    ) -> Settled {
        let projection = match self {
            Self::Describe => {
                let (status, body) =
                    call(router, "GET", &format!("/prod/channels/{channel_id}"), None).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: DescribeChannel({channel_id}): expected 200, got {status}: {body}"
                );
                body
            }
            Self::List => {
                let (status, body) = call(router, "GET", "/prod/channels", None).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: ListChannels: expected 200, got {status}: {body}"
                );
                let Some(listed) = body["channels"].as_array().and_then(|channels| {
                    channels
                        .iter()
                        .find(|channel| channel["id"] == json!(channel_id))
                        .cloned()
                }) else {
                    return Settled::Gone;
                };
                listed
            }
        };
        Settled::State(
            projection["state"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    }

    /// The channel `channel_id` once this read answers `expected` — a poll on the
    /// condition, driven by this read ALONE.
    async fn polled_until(
        self,
        router: &MultiServiceRouter,
        case: &str,
        channel_id: &str,
        expected: &Settled,
    ) {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let reported = self.reported_state(router, case, channel_id).await;
            if &reported == expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: polling {} alone never answered {expected:?} for channel \
                 {channel_id}, it still answers {reported:?}",
                self.name()
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// A read that reports an INPUT, and with it the `AttachedChannels` list derived
/// from the channels that attach it.
#[derive(Debug, Clone, Copy)]
enum InputRead {
    /// `DescribeInput` — GET /prod/inputs/{InputId}, output members
    /// `AttachedChannels` and `State`.
    Describe,
    /// `ListInputs` — GET /prod/inputs, output member `Inputs`, each entry
    /// carrying the same two members.
    List,
}

impl InputRead {
    /// The operation's name, as the model spells it.
    fn name(self) -> &'static str {
        match self {
            Self::Describe => "DescribeInput",
            Self::List => "ListInputs",
        }
    }

    /// The input `input_id` as this read reports it.
    async fn reported(self, router: &MultiServiceRouter, case: &str, input_id: &str) -> Value {
        match self {
            Self::Describe => {
                let (status, body) =
                    call(router, "GET", &format!("/prod/inputs/{input_id}"), None).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: DescribeInput({input_id}): expected 200, got {status}: {body}"
                );
                body
            }
            Self::List => {
                let (status, body) = call(router, "GET", "/prod/inputs", None).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: ListInputs: expected 200, got {status}: {body}"
                );
                body["inputs"]
                    .as_array()
                    .and_then(|inputs| {
                        inputs
                            .iter()
                            .find(|input| input["id"] == json!(input_id))
                            .cloned()
                    })
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: ListInputs reported no input {input_id}: {body}")
                    })
            }
        }
    }

    /// The input `input_id` once this read reports its `AttachedChannels` as
    /// `expected` — a poll on the condition, driven by this read ALONE.
    async fn polled_until_attached(
        self,
        router: &MultiServiceRouter,
        case: &str,
        input_id: &str,
        expected: &Value,
    ) -> Value {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let reported = self.reported(router, case, input_id).await;
            if &reported["attachedChannels"] == expected {
                return reported;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: polling {} alone never reported input {input_id} attached to \
                 {expected}, it still reports {}",
                self.name(),
                reported["attachedChannels"]
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// The `State` the STORE holds channel `channel_id` in, read through the state
/// seam, which settles nothing — so this is the record as the last operation
/// left it, not as a reader would settle it.
fn stored_state(emulator: &Medialive, case: &str, channel_id: &str) -> String {
    let partition = service_state_in(&*emulator.engine, DEFAULT_REGION)
        .unwrap_or_else(|| panic!("case {case:?}: the medialive store"));
    let store = partition.lock();
    store
        .channels
        .get(channel_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds no channel {channel_id}"))
        .state
        .clone()
}

/// One `InputAttachments` entry naming `input_id`.
fn attachment(name: &str, input_id: &str) -> Value {
    json!({ "inputAttachmentName": name, "inputId": input_id })
}

/// The `CreateChannel` body this suite's channels are created from: one named
/// channel attaching `input_id` through one entry.
fn channel_body(name: &str, input_id: &str) -> Value {
    json!({
        "name": name,
        "encoderSettings": channel_encoder_settings(),
        "inputAttachments": [attachment("feed", input_id)],
    })
}

/// `CreateChannel` with `body`, answering the status and the response.
async fn create_channel(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", "/prod/channels", Some(body)).await
}

/// One channel attaching a new input of this account, answering the input's id
/// and the channel's id — the channel as its create left it, in the transient
/// state the clock owes `IDLE`.
async fn channel_on_a_new_input(emulator: &Medialive, case: &str, name: &str) -> (String, String) {
    let input_id = attachable_input(emulator, &format!("{name}-feed")).await;
    let (status, created) = create_channel(emulator, channel_body(name, &input_id)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateChannel({name}): expected 201, got {status}: {created}"
    );
    assert_eq!(
        created["channel"]["state"],
        json!(CREATING),
        "case {case:?}: expected the accepted create to report {CREATING}, got {:?}",
        created["channel"]["state"]
    );
    let channel_id = created["channel"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    (input_id, channel_id)
}

/// Rule: a read reports the channel state the clock has already made due, so a
/// client polling ANY read that carries a channel's `State` sees what that read
/// owes a settled channel and stops polling — whichever read it chose, and for
/// either transient state a channel passes through.
///
/// The rows span what the rule generalises over: the read being polled
/// (a single-resource describe and the collection listing, which carry the same
/// member) and the transition being waited on (the one a create starts and the
/// one a delete starts). Each row polls its read alone, and then checks the
/// STORE through the seam: the polled read is the only call that could have
/// materialised the transition, because the call that started it ran before the
/// transition was due.
///
/// What a settled DELETE owes differs by read, and the row says which
/// ([`ChannelRead::settled_delete`]): the describe keeps reporting the tombstone
/// in the terminal `DELETED` state, the listing reports the channels the account
/// currently holds and so stops reporting it. Either way the poll terminates and
/// the STORE is in `DELETED`.
#[tokio::test]
async fn each_polled_channel_read_reports_the_state_the_clock_owes() {
    for read in [ChannelRead::Describe, ChannelRead::List] {
        let case = read.name();
        let emulator = medialive();
        let (_input_id, channel_id) = channel_on_a_new_input(&emulator, case, "holder").await;

        // The create's transition: polling this read alone has to reach IDLE,
        // and leave the STORE in it.
        read.polled_until(&emulator, case, &channel_id, &in_state(IDLE))
            .await;
        let stored = stored_state(&emulator, case, &channel_id);
        assert_eq!(
            stored, IDLE,
            "case {case:?}: expected polling {case} to have settled the stored channel into \
             {IDLE}, the store holds {stored:?}"
        );

        // The delete's transition, the same way: the accepted delete reports the
        // transient state, and polling this read alone reaches the terminal one.
        let (status, deleting) = call(
            &emulator,
            "DELETE",
            &format!("/prod/channels/{channel_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteChannel: expected 200, got {status}: {deleting}"
        );
        assert_eq!(
            deleting["state"],
            json!(DELETING),
            "case {case:?}: expected the accepted delete to report {DELETING}, got {:?}",
            deleting["state"]
        );
        read.polled_until(&emulator, case, &channel_id, &read.settled_delete())
            .await;
        let stored = stored_state(&emulator, case, &channel_id);
        assert_eq!(
            stored, DELETED,
            "case {case:?}: expected polling {case} to have settled the stored channel into \
             {DELETED}, the store holds {stored:?}"
        );
    }
}

/// Rule (the same one, through the derived list): an input's `AttachedChannels`
/// is derived from the channels that currently attach it, and a read reports it
/// against the store brought up to the calling instant — so the whole
/// create / refuse / delete / release / recreate sequence over ONE input
/// terminates: the delete of the holder is accepted as soon as the holder has
/// settled, the input is then reported free by whichever input read the client
/// polls, and the request that was refused while the input was held is accepted
/// unchanged.
///
/// The rows span the read being polled (the single-resource describe and the
/// collection listing, which carry the same `AttachedChannels` member). The
/// teardown leg is driven the way a client drives it — the delete retried while
/// it is refused for the channel's state — so a channel that never left its
/// transient state would show up as a delete that is never accepted.
#[tokio::test]
async fn each_polled_input_read_reports_the_release_a_deleted_channel_owes() {
    for read in [InputRead::Describe, InputRead::List] {
        let case = read.name();
        let emulator = medialive();
        let (input_id, holder_id) = channel_on_a_new_input(&emulator, case, "holder").await;

        // While the input is held, the identical request for a second channel on
        // it is refused, and creates nothing.
        let second = channel_body("second", &input_id);
        let (status, refusal) = create_channel(&emulator, second.clone()).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the second create on the held input to be refused with \
             409, got {status}: {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            "ConflictException",
            "case {case:?}: expected the modelled ConflictException, got {refusal}"
        );
        assert_eq!(
            error_message(&refusal),
            input_already_attached_message(&input_id),
            "case {case:?}: expected the message {:?}, got {:?}",
            input_already_attached_message(&input_id),
            error_message(&refusal)
        );
        let held = read.reported(&emulator, case, &input_id).await;
        assert_eq!(
            held["attachedChannels"],
            json!([holder_id]),
            "case {case:?}: expected the refused create to leave the input held by its one \
             channel, got {:?}",
            held["attachedChannels"]
        );

        // Teardown, as a client writes it: the delete is retried while the
        // channel's state refuses it, and is accepted once the channel has
        // settled. A channel stuck in its transient state would never accept it.
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let (status, answered) = call(
                &emulator,
                "DELETE",
                &format!("/prod/channels/{holder_id}"),
                None,
            )
            .await;
            if status == 200 {
                assert_eq!(
                    answered["state"],
                    json!(DELETING),
                    "case {case:?}: expected the accepted delete to report {DELETING}, got {:?}",
                    answered["state"]
                );
                break;
            }
            assert_eq!(
                status, 409,
                "case {case:?}: expected the delete of an unsettled channel to be refused with \
                 409, got {status}: {answered}"
            );
            assert_eq!(
                error_message(&answered),
                CHANNEL_NOT_STOPPED_MESSAGE,
                "case {case:?}: expected the message {CHANNEL_NOT_STOPPED_MESSAGE:?}, got {:?}",
                error_message(&answered)
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: DeleteChannel({holder_id}) was never accepted"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        // The release leg: polling this input read alone reports the input free
        // — a channel whose delete has been ACCEPTED is no longer one of the
        // channels the input is currently attached to, so the release does not
        // wait for the delete to finish.
        let released = read
            .polled_until_attached(&emulator, case, &input_id, &json!([]))
            .await;
        assert_eq!(
            released["state"],
            json!(DETACHED),
            "case {case:?}: expected the freed input to be reported {DETACHED}, got {:?}",
            released["state"]
        );
        let stored = stored_state(&emulator, case, &holder_id);
        assert!(
            stored == DELETING || stored == DELETED,
            "case {case:?}: expected the released input's holder to be in an accepted delete \
             ({DELETING} or {DELETED}), the store holds {stored:?}"
        );

        // And polling that same read alone carries the holder the rest of the
        // way: a reader brings the store up to the calling instant, so the
        // terminal state is reached without any further mutating call.
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            read.reported(&emulator, case, &input_id).await;
            let stored = stored_state(&emulator, case, &holder_id);
            if stored == DELETED {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: polling {case} alone never settled the stored holder into \
                 {DELETED}, the store holds {stored:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        // The recreate leg: the body refused above is accepted unchanged, and the
        // same read reports the input held by the new channel alone.
        let (status, recreated) = create_channel(&emulator, second).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected the refused body to be accepted once the input was freed, \
             got {status}: {recreated}"
        );
        let recreated_id = recreated["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        read.polled_until_attached(&emulator, case, &input_id, &json!([recreated_id]))
            .await;
    }
}
