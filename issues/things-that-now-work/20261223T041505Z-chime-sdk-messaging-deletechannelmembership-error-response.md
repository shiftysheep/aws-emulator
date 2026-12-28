Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: eaa87ba573878299d924be4b1df7ac35176d7eca

# A member leaving a channel it is BANNED from is refused with the generic access sentence, bypassing the crate's one own-membership refusal

_Filed: 2026-12-23T04:15:05Z_
_Operation: DeleteChannelMembership | Class: error-response_

> _Note: this issue was identified against the code base at commit `eaa87ba573878299d924be4b1df7ac35176d7eca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteChannelMembership` lets a member remove its own membership without passing any role gate — correct, since "Leave the channel" is a member capability. But that self-removal path never consults `ChannelRecord::own_membership_refusal`, the function this crate declares as the ONE statement of why a write of the caller's OWN membership is refused. The sibling write of the caller's own membership, `UpdateChannelReadMarker`, does call it.

The consequence: a caller the channel BANS has already had its membership taken away by `ban_out`, so `remove_membership` answers `false` and the handler returns the generic insufficient-access sentence — the same answer an identity that was never in the channel gets. `own_membership_refusal` exists precisely to distinguish those two and answers `BANNED_MESSAGE` ("App instance user is banned from Channel.") for the first, which is what `UpdateChannelReadMarker` serves for the identical caller on the identical channel. Two writes of the same record therefore word the same fact two different ways, which is exactly what the helper's doc says one function is there to prevent.

## Evidence

The helper and its "one function" claim — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2169-2183`:

```
    /// The `Message` a write of `caller`'s OWN membership of this channel is refused with,
    /// or `None` when the caller holds one to write.
    ///
    /// A fact kept on a membership exists only where the membership does, so a caller BANNED
    /// from the channel — out of it altogether, whatever the channel's privacy — and one
    /// that does not belong to the channel at all are the two ways such a write has nothing
    /// of its own to change. Both are the modelled `ForbiddenException` (HTTP 403, `Code`
    /// `Forbidden`), each worded the way this service words that refusal
    pub fn own_membership_refusal(&self, caller: &str) -> Option<&'static str> {
        if self.is_banned(caller) {
            return Some(BANNED_MESSAGE);
        }
        (!self.is_member(caller)).then_some(INSUFFICIENT_ACCESS_MESSAGE)
    }
```

The sibling write of the caller's own membership calls it — `src/ops/update_channel_read_marker.rs:191-193`:

```
        if let Some(refusal) = channel.own_membership_refusal(&input.chime_bearer) {
            return Err(forbidden(refusal));
        }
```

The self-removal path does not — `src/ops/delete_channel_membership.rs:234-246`:

```
        if input.member_arn != input.chime_bearer {
            let administers = admin_directory
                .lock()
                .administers(&channel.app_instance_arn, &input.chime_bearer);
            if let Some(refusal) = channel.moderation_refusal(&input.chime_bearer, administers) {
                return Err(forbidden(refusal));
            }
        }
        if !channel.remove_membership(&input.member_arn) {
            // Nor is a membership this channel does not hold a resource this operation can
            // report absent: it models no `NotFoundException` either.
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

A ban is what empties that membership — `src/state.rs:2121-2124`:

```
    pub fn ban_out(&mut self, member_arn: &str) {
        self.remove_membership(member_arn);
        self.remove_moderator(member_arn);
    }
```

Test coverage: `tests/all/banned_channel_roles.rs:276-290` tables the operations a banned identity is refused on (CreateChannelModerator, DeleteChannelModerator, …) and `tests/all/channel_read_marker.rs` covers the read-marker refusals, but no case pins the sentence DeleteChannelMembership serves a banned caller removing itself.

## Steps to Reproduce

1. CreateChannel, then CreateChannelMembership adding MEMBER.
2. CreateChannelBan on MEMBER as the channel's creator — the ban removes the membership (ban_out).
3. Call UpdateChannelReadMarker as MEMBER: HTTP 403 with Message "App instance user is banned from Channel."
4. Call DELETE /channels/{ChannelArn}/memberships/{MemberArn} as MEMBER with MemberArn == x-amz-chime-bearer: HTTP 403 but with the generic insufficient-access sentence instead, so the same banned caller is told two different things about the same membership.
