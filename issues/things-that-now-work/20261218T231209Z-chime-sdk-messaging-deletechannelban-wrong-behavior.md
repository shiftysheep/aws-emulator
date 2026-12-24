Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 5756bef271c3f6ab0e545ab4779b91dba06dd5b2

# Admit an app-instance administrator to DeleteChannelBan, as DeleteChannel's own comment states

_Filed: 2026-12-18T23:12:09Z_
_Operation: DeleteChannelBan | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `5756bef271c3f6ab0e545ab4779b91dba06dd5b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteChannelBan` gates the write on `channel.moderates(&input.chime_bearer)` alone and never consults the family's shared `AppInstanceAdmin` directory (`crate::state::app_instance_admins` appears nowhere in `src/ops/delete_channel_ban.rs`). Two comments in this crate contradict each other about who may lift a ban: `delete_channel_ban.rs`'s own header calls it "a moderator's action", while `delete_channel.rs` says an administrator of the channel's app instance holds "lifting one of its bans" and backs that claim with a real directory read. One of the two has to go; today the code follows the narrower one, so an app-instance administrator can delete the whole channel but cannot lift a single ban on it.

## Evidence

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel.rs:230-242:
```
        // Deleting the channel is the channel's own configuration taken to its end, so it
        // is a moderator's action exactly as renaming it (`UpdateChannel`), setting its
        // expiry or lifting one of its bans is — and an administrator of the channel's app
        // instance holds every such action over the channels of the instance it
        // administers.
        let administers = admin_directory
            .lock()
            .administers(&channel.app_instance_arn, &input.chime_bearer);
        if !administers && !channel.moderates(&input.chime_bearer) {
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel_ban.rs:205-210:
```
        // Deleting a ban is a MODERATOR's action, and a caller the channel itself bans
        // holds none of a moderator's capabilities while that ban stands — least of all the
        // one that would lift its own ban ([`crate::state::ChannelRecord::moderates`]).
        if !channel.moderates(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```
and its module header, services/.../src/ops/delete_channel_ban.rs:5-8: "Removing a ban is a moderator's action, one of the capabilities the model lists on `CreateChannelModerator`."

Test coverage: `tests/all/banned_channel_roles.rs:664` (`a_banned_identity_cannot_delete_its_own_ban`) pins only that a BANNED identity cannot lift its own ban — a verdict `moderates()` already reaches for an administrator-that-is-banned only if the admin branch is written to exclude bans the way `membership_write_refusal` does; no test pins "an unbanned administrator is refused".

## Steps to Reproduce

1. CreateChannel under app-instance A with bearer CREATOR, then CreateChannelBan on member M as CREATOR.
2. Record ADMIN in the shared AppInstanceAdminDirectory as an administrator of app-instance A.
3. DELETE /channels/{arn}/bans/{M} with x-amz-chime-bearer: ADMIN.
4. Observe HTTP 403 ForbiddenException, while DeleteChannel by the same ADMIN on the same channel is accepted (delete_channel.rs:237-242).
