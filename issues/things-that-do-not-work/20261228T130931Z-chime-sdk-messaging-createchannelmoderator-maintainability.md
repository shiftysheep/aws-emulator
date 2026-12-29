Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 832ef0fd983a6117785bfd5b6106a916f80cda95

# The moderator-record write (set semantics + per-channel cap + record construction) is implemented twice, in create_channel.rs and create_channel_moderator.rs

_Filed: 2026-12-28T13:09:31Z_
_Operation: CreateChannelModerator | Class: maintainability_

> _Note: this issue was identified against the code base at commit `832ef0fd983a6117785bfd5b6106a916f80cda95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate deliberately factors the analogous MEMBERSHIP write into one function so the three paths that add a member cannot drift: `ChannelRecord::add_membership`'s doc opens with "ONE membership write, reached by the single-member add, by each member of a BATCH add and by each member a CREATE seeds", and `CreateChannel`, `CreateChannelMembership` and `BatchCreateChannelMembership` all call it.

The MODERATOR write got no such function. The identical rule — skip when the channel already holds the moderator (set semantics), refuse with `ResourceLimitExceededException` and the same sentence past `MAX_MODERATORS_PER_CHANNEL`, otherwise push a `ChannelModeratorRecord { moderator_arn, created_by_arn, created_millis }` — is written out twice: once in `create_channel.rs` for the `ModeratorArns` a create seeds, and once in `create_channel_moderator.rs` for the single promotion. The two copies can drift: the create's copy counts against the in-flight `moderators` vector while the promotion's counts `channel.moderators`, and the refusal message is spelled out separately in each.

No behaviour change is being asked for: a single `ChannelRecord::add_moderator(&mut self, moderator_arn, created_by_arn, now) -> Result<(), ...>` beside `add_membership` would leave both responses and every existing test byte-identical.

## Evidence

The pattern the crate declares for the sibling write — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:1900-1909`:
```
    /// Record `member_arn`'s membership of this channel, answering the SUB-CHANNEL the
    /// membership belongs to.
    ///
    /// ONE membership write, reached by the single-member add, by each member of a BATCH
    /// add and by each member a CREATE seeds, so a member added any of those ways lands in
    /// the same [`Self::memberships`] set
```

Copy 1 — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel.rs:432-451`:
```
        // `ModeratorArns` are the moderators the channel starts with, so each becomes the
        // same record `CreateChannelModerator` would have created ...
        for moderator_arn in input.moderator_arns.into_iter().flatten() {
            if moderators.iter().any(|m| m.moderator_arn == moderator_arn) {
                continue;
            }
            if moderators.len() >= crate::state::MAX_MODERATORS_PER_CHANNEL {
                return Err(resource_limit_exceeded(format!(
                    "this emulator holds at most {} moderators per channel",
                    crate::state::MAX_MODERATORS_PER_CHANNEL
                )));
            }
            moderators.push(crate::state::ChannelModeratorRecord {
                moderator_arn,
                created_by_arn: creator.clone(),
                created_millis: now,
            });
        }
```

Copy 2 — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel_moderator.rs:267-291`:
```
        // Moderation is a SET: adding a moderator the channel already has answers with
        // the record it already holds rather than writing a second one.
        if channel.moderator(&input.channel_moderator_arn).is_none() {
            if channel.moderators.len() >= crate::state::MAX_MODERATORS_PER_CHANNEL {
                return Err(
                    CreateChannelModeratorErrorModeled::ResourceLimitExceededException(
                        ResourceLimitExceededException {
                            code: Some("ResourceLimitExceeded".to_string()),
                            message: Some(format!(
                                "this emulator holds at most {} moderators per channel",
                                crate::state::MAX_MODERATORS_PER_CHANNEL
                            )),
                        },
                    )
                    .into(),
                );
            }
            channel
                .moderators
                .push(crate::state::ChannelModeratorRecord {
                    moderator_arn: input.channel_moderator_arn.clone(),
                    created_by_arn: input.chime_bearer.clone(),
                    created_millis: now,
                });
        }
```

Tests that cover both copies and must stay unchanged:
* `tests/all/seeded_channel_participants.rs:163` — `async fn a_create_holds_member_arns_and_moderator_arns_to_the_same_registration_rule()`
* `tests/all/unregistered_channel_moderators.rs:448` — `async fn a_create_refuses_a_seeded_moderator_no_identity_was_registered_for()`
* `tests/all/unregistered_channel_moderators.rs:224` — `async fn the_moderator_add_refuses_a_moderator_no_identity_was_registered_for()`
* `tests/all/channel_membership.rs:1060` — `async fn moderation_is_granted_by_a_moderator_and_carries_its_capabilities()`
* `tests/all/banned_channel_roles.rs:539` — `async fn a_banned_moderator_holds_no_moderator_capability()`

## Steps to Reproduce

1. Open `src/ops/create_channel.rs:432-451` and `src/ops/create_channel_moderator.rs:267-291` side by side: both implement set-skip, the `MAX_MODERATORS_PER_CHANNEL` cap with the same sentence, and the same `ChannelModeratorRecord` construction.
2. Grep the crate for `ChannelModeratorRecord {` — it is constructed in exactly those two handlers and nowhere in `src/state.rs`, unlike `ChannelMembershipRecord`, which only `ChannelRecord::add_membership` constructs.
3. Compare with `src/state.rs:1900-1979`, whose doc declares the membership write as the ONE write reached by the single add, the batch add and the create's seeding.
4. Extract a `ChannelRecord::add_moderator` beside `add_membership` and have both handlers call it; re-run `tests/all/seeded_channel_participants.rs`, `tests/all/unregistered_channel_moderators.rs`, `tests/all/channel_membership.rs` and `tests/all/banned_channel_roles.rs` — every response and assertion must be unchanged.
