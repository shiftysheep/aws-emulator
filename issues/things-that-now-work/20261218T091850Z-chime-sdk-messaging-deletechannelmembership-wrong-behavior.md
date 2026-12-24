Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: e9369f2c49f9d268e208d6a1fac1957ace52a75c

# An app-instance administrator may ADD a member to a channel but is refused 403 when REMOVING one — the fourth handler that skips the admin gate its own sibling applies

_Filed: 2026-12-18T09:18:50Z_
_Operation: DeleteChannelMembership | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e9369f2c49f9d268e208d6a1fac1957ace52a75c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteChannelMembership` gates the removal of somebody else's membership on `channel.moderates(&input.chime_bearer)` alone. The file never resolves the family's shared `AppInstanceAdmin` directory: grep for `app_instance_admins` across `src/ops` returns no hit in `delete_channel_membership.rs`. So an identity the shared directory records as an administrator of the channel's app instance is answered HTTP 403 `ForbiddenException` with the insufficient-access sentence when it tries to remove a member.

Its own sibling — the handler for the matching ADD, `CreateChannelMembership` — resolves that directory and ORs the result into the gate via `membership_write_refusal(caller, administers)`, as does `BatchCreateChannelMembership`. The crate's `ChannelRecord::moderates` doc reads the model's capability list as ONE list ("adding and removing members, moderators and bans"), and this crate admits the administrator for the FIRST half of "adding and removing members" and refuses it the second half, in two handlers that write the very same `memberships` vector through the same record.

The result: in this emulator an administrator may add MEMBER to a channel it administers, and may call `DeleteChannel` and destroy the whole channel and its entire message history, but may not remove that one member from it.

Two existing open issues name other handlers in the same family — `20261214T192427Z-chime-sdk-messaging-updatechannel-wrong-behavior` (UpdateChannel, PutChannelExpirationSettings, DeleteChannelBan) and `20261218T082323Z-chime-sdk-messaging-createchannelmoderator-wrong-behavior` (CreateChannelModerator, DeleteChannelModerator, CreateChannelBan). Neither names `DeleteChannelMembership`, and it has exactly the same gap.

## Evidence

Side 1 — the gate that weighs only the moderator role, in a file that resolves no admin directory at all:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel_membership.rs:216-226
```
        // A member leaves on their own account; anyone else removing a member has to
        // moderate the channel — which a caller the channel bans does not
        // ([`crate::state::ChannelRecord::moderates`]).
        if input.member_arn != input.chime_bearer && !channel.moderates(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
        if !channel.remove_membership(&input.member_arn) {
            // Nor is a membership this channel does not hold a resource this operation can
            // report absent: it models no `NotFoundException` either.
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

Side 2 — its sibling, writing the same `memberships` vector, with the administrator OR'd in:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel_membership.rs:273-284
```
        // Who may add a member: an administrator of the channel's app instance or a
        // moderator of the channel always, a plain member only on an UNRESTRICTED channel —
        // the rule the model states on `CreateChannelRequest`'s `Mode`, decided by the ONE
        // gate the batch add reaches too. ...
        let caller_moderates = channel.moderates(&input.chime_bearer);
        let administers = admin_directory
            .lock()
            .administers(&channel.app_instance_arn, &input.chime_bearer);
        if let Some(refusal) = channel.membership_write_refusal(&input.chime_bearer, administers) {
            return Err(forbidden(refusal));
        }
```

Side 3 — the crate's own statement that adding and removing members are ONE capability, in the helper this gate calls:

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

and the crate's statement that the administrator holds the channel-level actions:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel.rs:230-242
```
        // ... and an administrator of the channel's app
        // instance holds every such action over the channels of the instance it
        // administers. ...
        let administers = admin_directory
            .lock()
            .administers(&channel.app_instance_arn, &input.chime_bearer);
        if !administers && !channel.moderates(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

The helper and the OR-with-moderator call shape already exist in sibling handlers of this crate: create_channel_membership.rs:220/279-282, batch_create_channel_membership.rs:214/300-303, delete_channel.rs:203/237-240, associate_channel_flow.rs:195/233-236, disassociate_channel_flow.rs:194/220-223, list_sub_channels.rs:184/230-233.

Test coverage: no test pins the current 403 for an administrator on this operation. `tests/all/membership_add_roles.rs:224-316` drives the administrator's half only for the membership ADD (`an_app_instance_administrator_adds_members_to_either_mode`), and grep for `administer`/`AppInstanceAdmin` in `tests/all/removed_channel_membership.rs` returns no match. So OR-ing the admin check into this gate leaves every existing assertion unchanged.

## Steps to Reproduce

1. Record an identity ADMIN as an `AppInstanceAdmin` of app instance `ai1` in the family's shared `AppInstanceAdminDirectory` (as tests/all/membership_add_roles.rs:116-128 does).
2. Create a channel under `ai1` as CREATOR; ADMIN holds no membership and no moderator record on it.
3. As ADMIN, call `CreateChannelMembership` adding MEMBER to the channel — HTTP 201, served through the admin branch of `membership_write_refusal`.
4. As ADMIN, call `DeleteChannelMembership` on that same MEMBER of that same channel — HTTP 403 `ForbiddenException`, `Code` `Forbidden`, "You do not have sufficient access to perform this action."; MEMBER is still in the roster that `ListChannelMemberships` reports.
5. As the same ADMIN, call `DeleteChannel` on that channel — 204, the channel, the membership and every message are destroyed.
