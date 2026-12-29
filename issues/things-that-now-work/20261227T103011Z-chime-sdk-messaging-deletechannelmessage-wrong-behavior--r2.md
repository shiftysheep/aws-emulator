Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: aadef5e3e82e3e3742e749266ba823db4002b0b9

# The retention-bound census in state.rs names the wrong writers: it says this slice implements no message delete, that DeleteChannel is the only way a channel leaves the store, that CreateChannelMembership is the only way a membership is added, and that DeleteChannelModerator is the only way a moderator leaves — four claims the same file contradicts

_Filed: 2026-12-27T10:30:11Z_
_Operation: DeleteChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `aadef5e3e82e3e3742e749266ba823db4002b0b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Each of this crate's own storage bounds carries a doc comment that enumerates WHICH operations write the collection it bounds, and that enumeration is the rationale for the bound ("the only way … and that reclamation is the CALLER's option — so without a cap of its own the map grows"). Four of those enumerations are stale: the very same file states the opposite, naming writers the census leaves out.

1. `MAX_MESSAGES_PER_CHANNEL` says "this slice implements no message delete". `DeleteChannelMessage` is implemented and removes the record (`ops/delete_channel_message.rs:244`), `ChannelFlowCallback` with `DeleteResource` removes one (`ops/channel_flow_callback.rs:366`), and the removal helper's own doc in `state.rs` enumerates both.

2. `MAX_STORED_CHANNELS` says "`DeleteChannel` the only way to remove one, and that reclamation is the CALLER's option" — repeated verbatim in `ops/create_channel.rs:389`. The expiry sweep removes channels with no caller asking, which `state/channel_expiry.rs` says in so many words.

3. `MAX_MEMBERSHIPS_PER_CHANNEL` says "`CreateChannelMembership` is the only way to add one". `ChannelRecord::add_membership`'s own doc says it is reached by the single-member add, by each member of a BATCH add and by each member a CREATE seeds; `BatchCreateChannelMembership` and `CreateChannel` both call it.

4. `MAX_MODERATORS_PER_CHANNEL` says "`DeleteChannelModerator` is the only way one leaves". `ChannelRecord::remove_moderator`'s own doc says it is reached by `DeleteChannelModerator` AND by the ban (`ban_out`), which `CreateChannelBan` invokes.

No response changes, but each stale census is the only place in the crate that tells a maintainer who writes the bounded collection — exactly what a maintainer reasoning about eviction, capacity refusals or reclamation reads first — and each one now points at a writer set the code no longer has. (The same comment block on `MAX_MESSAGES_PER_CHANNEL` already carries a separately-filed stale claim about the 404; the four claims above are about WHO writes, not what the reader answers.)

## Evidence

Claim 1 — `src/state.rs:304-311`:
```
/// How many messages one channel keeps.
///
/// `SendChannelMessage` appends one record per request and this slice implements no
/// message delete, so the Vec needs a bound of its own: past this many the OLDEST
/// message is dropped, …
pub const MAX_MESSAGES_PER_CHANNEL: usize = 1024;
```
contradicted in the same file, `src/state.rs:2053-2063`:
```
    /// Take the message `message_id` names out of this channel, answering whether the
    /// channel held one.
    …
    /// see. One function, so every way a message leaves a channel — an administrator's
    /// delete, a channel flow's denial — leaves the channel in the same state.
    pub fn remove_message(&mut self, message_id: &str) -> bool {
```
and reached by the handler, `src/ops/delete_channel_message.rs:244`:
```
        if !channel.remove_message_in(sub_channel_id.as_deref(), &input.message_id) {
```
and by `src/ops/channel_flow_callback.rs:366`:
```
            channel.remove_message_in(sub_channel_id.as_deref(), &callback.message_id);
```

Claim 2 — `src/state.rs:255-261`:
```
/// How many channels this emulator stores at once.
///
/// `CreateChannel` is the only way to add one and `DeleteChannel` the only way to remove
/// one, and that reclamation is the CALLER's option — so without a cap of its own the
/// map grows with the request stream.
```
repeated at `src/ops/create_channel.rs:389-391`:
```
        // `DeleteChannel` is the only way a channel leaves the store and calling it is
        // the caller's option, so the store carries a cap of its own; past it this is a
```
contradicted by `src/state/channel_expiry.rs:22-28`:
```
//! The deletion itself is owed by the CLOCK — no caller asks for it and no caller can be
//! waited on to ask — so it is MATERIALISED whenever a request reaches this service's store
//! ([`delete_expired_channels`]), which is this emulator's background process.
```
and by the code that performs it, `src/state/channel_expiry.rs:145-147`:
```
        for arn in &expired {
            self.channels.remove(arn);
        }
```

Claim 3 — `src/state.rs:285-293`:
```
/// How many memberships one channel keeps.
///
/// `CreateChannelMembership` is the only way to add one and `DeleteChannelMembership` /
/// `CreateChannelBan` the only ways to remove one …
pub const MAX_MEMBERSHIPS_PER_CHANNEL: usize = 256;
```
contradicted by `src/state.rs:1900-1905`:
```
    /// Record `member_arn`'s membership of this channel, answering the SUB-CHANNEL the
    /// membership belongs to.
    ///
    /// ONE membership write, reached by the single-member add, by each member of a BATCH
    /// add and by each member a CREATE seeds, …
```
and by the two other callers: `src/ops/batch_create_channel_membership.rs:337` (`None => channel.add_membership(`) and `src/ops/create_channel.rs:503-504` (`channel\n                .add_membership(`).

Claim 4 — `src/state.rs:299-302`:
```
/// How many moderators one channel keeps, for the same reason and with the same refusal
/// as [`MAX_MEMBERSHIPS_PER_CHANNEL`] — `DeleteChannelModerator` is the only way one
/// leaves.
pub const MAX_MODERATORS_PER_CHANNEL: usize = 64;
```
contradicted by `src/state.rs:2115-2122`:
```
    /// Drop `moderator_arn`'s moderation of this channel, answering whether this channel
    /// held a record of it.
    ///
    /// ONE moderation write, reached by the withdrawal a moderator asks for
    /// (`DeleteChannelModerator`) and by the BAN that takes an identity out of the channel
    /// altogether ([`Self::ban_out`]), …
```
and by `src/state.rs:2153-2156`, which `src/ops/create_channel_ban.rs:285` calls:
```
    pub fn ban_out(&mut self, member_arn: &str) {
        self.remove_membership(member_arn);
        self.remove_moderator(member_arn);
    }
```

Test coverage that must stay unchanged (these are doc statements, so no response moves): `tests/all/channel_message_withdrawal.rs` and `tests/all/absent_channel_message.rs` (message removal), `tests/all/channel_expiry.rs` plus the `src/state/channel_expiry.rs:181-466` unit tests (clock-owed channel deletion), `tests/all/batch_channel_membership.rs` and `tests/all/seeded_channel_participants.rs` (the batch and create membership writes), `tests/all/banned_channel_roles.rs` and `tests/all/ban_lifting_authority.rs` (the ban taking moderation away).

## Steps to Reproduce

1. Open `src/state.rs` at the `MAX_MESSAGES_PER_CHANNEL` doc (lines 304-311) and read "this slice implements no message delete".
2. Open `src/ops/delete_channel_message.rs:244` and `src/ops/channel_flow_callback.rs:366`: both call `ChannelRecord::remove_message_in`, and that helper's doc at `src/state.rs:2053-2063` enumerates "every way a message leaves a channel — an administrator's delete, a channel flow's denial".
3. Open `src/state.rs:255-261` and `src/ops/create_channel.rs:389-391`: both say `DeleteChannel` is the only way a channel leaves the store and that the reclamation is the caller's option. Then open `src/state/channel_expiry.rs:22-28` and `:145-147`: the expiry sweep removes channels with no caller involved.
4. Open `src/state.rs:285-293` ("`CreateChannelMembership` is the only way to add one") and compare with `src/state.rs:1900-1905`, which names three callers of `add_membership`; confirm the other two at `src/ops/batch_create_channel_membership.rs:337` and `src/ops/create_channel.rs:503`.
5. Open `src/state.rs:299-302` ("`DeleteChannelModerator` is the only way one leaves") and compare with `src/state.rs:2115-2122` and `ban_out` at `src/state.rs:2153-2156`, called from `src/ops/create_channel_ban.rs:285`.
