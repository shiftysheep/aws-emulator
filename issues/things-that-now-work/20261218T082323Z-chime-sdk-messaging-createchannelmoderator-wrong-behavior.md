Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: c9c84a88dcda64cea3f76792b84b805753e63b36

# An app-instance administrator may add a member but is refused 403 when promoting a moderator, demoting one, or creating a ban — three more handlers that skip the admin gate their siblings apply

_Filed: 2026-12-18T08:23:23Z_
_Operation: CreateChannelModerator | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c9c84a88dcda64cea3f76792b84b805753e63b36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Six handlers in this crate gate a channel action on the caller's role. Six of them OR the family's shared `AppInstanceAdmin` directory into that gate (`DeleteChannel`, `AssociateChannelFlow`, `DisassociateChannelFlow`, `ListSubChannels`, `CreateChannelMembership`, `BatchCreateChannelMembership`); the rest gate on `channel.moderates(...)` alone and never resolve the directory at all.

An existing open issue (`20261214T192427Z-chime-sdk-messaging-updatechannel-wrong-behavior`) names exactly three of the skipping handlers — `UpdateChannel`, `PutChannelExpirationSettings`, `DeleteChannelBan`. THREE MORE are not named by it and have the same gap: `CreateChannelModerator`, `DeleteChannelModerator` and `CreateChannelBan`. None of those three files resolves `crate::state::app_instance_admins` anywhere (grep for `app_instance_admins` across `src/ops` returns no hit in them), so an identity the shared directory records as an administrator of the channel's app instance is answered HTTP 403 `ForbiddenException` with the insufficient-access sentence.

The inconsistency is sharpest inside the crate's own reading of the model. `crate::state::ChannelRecord::moderates`' doc enumerates the moderator capabilities as one list taken from `CreateChannelModerator` — "adding and removing members, moderators and bans" — and the crate admits an administrator for the FIRST item of that list (`membership_write_refusal(caller, administers)`, reached by both membership writers) while refusing the same administrator the SECOND and THIRD items. So in this emulator an administrator may add a member to a channel it administers, and may destroy the whole channel and its message history, but may not promote that member to moderator, demote one, or ban anybody.

The helper and the exact call shape these three paths need already exist in six sibling handlers of this crate, so this is a check a sibling applies and these paths skip — not a feature the crate never attempts.

## Evidence

Side 1 — the three gates that weigh only the moderator role, in files that resolve no admin directory at all:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel_moderator.rs:222-227
```
        // Granting moderation is a MODERATOR's action, and a caller the channel itself bans
        // holds none of a moderator's capabilities while that ban stands
        // ([`crate::state::ChannelRecord::moderates`]).
        if !channel.moderates(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel_moderator.rs:204-209
```
        // Withdrawing moderation is a MODERATOR's action, and a caller the channel itself
        // bans holds none of a moderator's capabilities while that ban stands
        // ([`crate::state::ChannelRecord::moderates`]).
        if !channel.moderates(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel_ban.rs:227-232
```
        // Banning is a MODERATOR's action, and a caller the channel itself bans holds none
        // of a moderator's capabilities while that ban stands
        // ([`crate::state::ChannelRecord::moderates`]).
        if !channel.moderates(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

Side 2 — the same crate, same role gate, with the administrator OR'd in. The membership writer (first item of the very capability list above):

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel_membership.rs:273-284
```
        // Who may add a member: an administrator of the channel's app instance or a
        // moderator of the channel always, a plain member only on an UNRESTRICTED channel —
        // the rule the model states on `CreateChannelRequest`'s `Mode`, decided by the ONE
        // gate the batch add reaches too. The promotion is read under this service's store,
        // keeping the lock order the handler's other shared read already follows.
        let caller_moderates = channel.moderates(&input.chime_bearer);
        let administers = admin_directory
            .lock()
            .administers(&channel.app_instance_arn, &input.chime_bearer);
        if let Some(refusal) = channel.membership_write_refusal(&input.chime_bearer, administers) {
            return Err(forbidden(refusal));
        }
```

and the delete, which states the rule in words:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel.rs:230-242
```
        // Deleting the channel is the channel's own configuration taken to its end, so it
        // is a moderator's action exactly as renaming it (`UpdateChannel`), setting its
        // expiry or lifting one of its bans is — and an administrator of the channel's app
        // instance holds every such action over the channels of the instance it
        // administers. Any other bearer — a plain member, a banned member, an identity with
        // no role on the channel, an identity of another app instance — is refused the
        // modelled 403, and the channel and its messages stay exactly as they were.
        let administers = admin_directory
            .lock()
            .administers(&channel.app_instance_arn, &input.chime_bearer);
        if !administers && !channel.moderates(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

Side 3 — the crate's own statement that the three actions are ONE capability list, in the helper all six gates call:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:1997-2013
```
    /// Whether `caller` holds this channel's MODERATOR capabilities — the gate every action
    /// the model reserves to a moderator is decided by.
    ///
    /// The model lists those capabilities on `CreateChannelModerator` (adding and removing
    /// members, moderators and bans, redacting and listing messages) ...
    pub fn moderates(&self, caller: &str) -> bool {
        !self.is_banned(caller) && self.is_moderator(caller)
    }
```

and the model sentence it is reading (`smithy_query(query="doc", shape="CreateChannelModerator")`): "Creates a new ChannelModerator. A channel moderator can: Add and remove other members of the channel. Add and remove other moderators of the channel. Add and remove user bans for the channel."

The helper and the OR-with-moderator call shape already exist in six sibling handlers: delete_channel.rs:203/237-240, associate_channel_flow.rs:195/233-236, disassociate_channel_flow.rs:194/220-223, list_sub_channels.rs:184/230-233, create_channel_membership.rs:220/279-282, batch_create_channel_membership.rs:214/300-303.

Test coverage: no test pins the current 403 for an administrator on these three. `tests/all/banned_channel_roles.rs:242-290` drives `CreateChannelModerator`/`DeleteChannelModerator`/`CreateChannelBan` only as a moderator and as a BANNED moderator (`moderator_actions()`), and grep for `administer`/`AppInstanceAdmin`/`ADMIN` in that file returns no match; `tests/all/membership_add_roles.rs:229-261` pins the administrator's half only for the membership add. So OR-ing the admin check into these three gates leaves every existing assertion unchanged.

## Steps to Reproduce

1. Record an identity ADMIN as an `AppInstanceAdmin` of app instance `ai1` in the family's shared `AppInstanceAdminDirectory` (as tests/all/membership_add_roles.rs:117 does).
2. Create a channel under `ai1` as CREATOR; ADMIN holds no membership and no moderator record on it.
3. As ADMIN, call `CreateChannelMembership` adding MEMBER to the channel — it is served (the admin branch of `membership_write_refusal`).
4. As ADMIN, call `CreateChannelModerator` promoting that same MEMBER — HTTP 403 `ForbiddenException`, `Code` `Forbidden`, "You do not have sufficient access to perform this action."
5. As ADMIN, call `CreateChannelBan` on MEMBER and `DeleteChannelModerator` on any moderator — both also answer 403.
6. As the same ADMIN, call `DeleteChannel` on that channel — 204, the channel and all its messages are destroyed, which delete_channel.rs:230-236 calls an action "an administrator of the channel's app instance holds".
