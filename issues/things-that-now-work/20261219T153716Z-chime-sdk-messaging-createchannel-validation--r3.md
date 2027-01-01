Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: a21b051c1de14de3855045ef93d9836f72d1a3fc

# CreateChannel writes the ChimeBearer into the membership and moderator sets without the registration check every other participant write applies

_Filed: 2026-12-19T15:37:16Z_
_Operation: CreateChannel | Class: validation_

> _Note: this issue was identified against the code base at commit `a21b051c1de14de3855045ef93d9836f72d1a3fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateChannel` writes THREE participant records: the creator (the `x-amz-chime-bearer` identity) as the channel's first moderator, the creator as the channel's first member, and then every `MemberArns` / `ModeratorArns` entry. It runs the crate's one participant-registration gate (`crate::state::unregistered_member_refusal`) over `MemberArns` and `ModeratorArns` only — the creator is never passed through it.

The only check the bearer receives is `crate::state::input_arn_refusal` with `ArnMember::Bearer`, which tests the ARN GRAMMAR alone (`names_app_instance_identity`), not whether the family's shared identity directory holds a registration for it.

Consequence: a `CreateChannel` whose `x-amz-chime-bearer` is a well-formed app-instance identity ARN that the identity directory holds no entry for is SERVED (201) and mints a channel whose membership set and moderator set both hold a record for an identity that does not exist — exactly the "ghost member" / "ghost moderator" that `unregistered_member_refusal`'s own documentation says must never be written. Those records are then projected by `ListChannelMemberships`, `DescribeChannelMembership`, `ListChannelModerators`, `DescribeChannelModerator`, `ListChannelsModeratedByAppInstanceUser` and `DescribeChannel`'s `CreatedBy` (each as an `Identity` with `Name` absent, since `identity_of` invents nothing), and the ghost moderator record is what every `channel.moderates(..)` gate in the crate is decided against — so the phantom bearer can go on to `UpdateChannel`, `CreateChannelBan`, `DeleteChannel`, `PutChannelExpirationSettings` and `AssociateChannelFlow` on that channel.

The sibling writers all refuse the same identity: adding that very ARN afterwards through `CreateChannelMembership`, `BatchCreateChannelMembership`, `CreateChannelModerator` or `CreateChannelBan` is refused 403 `Forbidden` / "An invalid app instance user ARN was supplied for the input parameter." So the same identity is a member of the channel it created and un-addable to any channel.

## Evidence

The rule, stated by the helper itself — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2840-2848:

    /// One function, so every writer of a channel's PARTICIPANT sets decides it the same way —
    /// the single-member add, the batch add, the members and moderators a create SEEDS, the
    /// moderator add and the ban: ...
    /// ... so a moderator record or a ban nothing backs would be projected by
    /// the moderator and ban reads — and, for a moderator, consulted by every rule that asks
    /// whether a caller moderates the channel — exactly as a ghost member would be.

and src/state.rs:2834-2838:

    /// ... the directory holds no entry for names no identity
    /// at all, and there is nothing to make a member of a channel: it is refused rather than
    /// written into the roster, where every later read — the membership listing, the per-member
    /// reads, the membership counts and the send and privacy rules — would be computed against a
    /// member that does not exist.

The gate as CreateChannel applies it — src/ops/create_channel.rs:403-417 (note the iterator: `member_arns` chained with `moderator_arns`, and nothing else):

            let names = names.lock();
            for participant_arn in input
                .member_arns
                .iter()
                .flatten()
                .chain(input.moderator_arns.iter().flatten())
            {
                if let Some(refusal) =
                    crate::state::unregistered_member_refusal(&names, participant_arn)
                {
                    return Err(membership_refused(refusal));
                }
            }

The creator written into BOTH sets without passing that gate — src/ops/create_channel.rs:423-428:

        let creator = input.chime_bearer.clone();
        let mut moderators = vec![crate::state::ChannelModeratorRecord {
            moderator_arn: input.chime_bearer.clone(),
            created_by_arn: creator.clone(),
            created_millis: now,
        }];

and src/ops/create_channel.rs:488-501:

        for member_arn in
            std::iter::once(creator.clone()).chain(input.member_arns.into_iter().flatten())
        {
            let minted_sub_channel_id = store.mint_resource_id(&arn);
            channel
                .add_membership(&member_arn, "DEFAULT", &creator, now, minted_sub_channel_id)
                .map_err(membership_refused)?;
        }

The only check the bearer does get is grammar-only — src/state.rs:1338-1340:

        ArnMember::Bearer(bearer) => bearer
            .is_none_or(|arn| !names_app_instance_identity(arn))
            .then_some(InputArnRefusal::UnauthorizedClient(INVALID_BEARER_MESSAGE)),

and `names_app_instance_identity` reads the ARN shape only (src/state.rs:1175), never the directory; registration is `names.holds(..)` in src/state.rs:2850-2855.

A sibling writer that DOES apply it to the identity it writes — src/ops/create_channel_membership.rs:293-296, src/ops/create_channel_moderator.rs:234-238, src/ops/create_channel_ban.rs:238-240.

Test coverage: the existing suites state the rule but never exercise an unregistered BEARER — every row creates as `CREATOR`, which the harness registers. tests/all/seeded_channel_participants.rs:5-10:

    //! RULE under test: an ARN a `CreateChannel` would write into one of the channel's
    //! participant sets — `MemberArns` and `ModeratorArns` alike — has to name an
    //! `AppInstanceUser` or `AppInstanceBot` the family's identity directory holds; a create
    //! naming one that does not is refused with the modelled `ForbiddenException` ...

and tests/all/channel_membership.rs:135 registers the creator up front:

        publish_identities(&emulator.engine, &[CREATOR, MEMBER, OUTSIDER, BOT]);

so no existing test pins the current behaviour of an unregistered bearer. tests/all/unregistered_channel_members.rs and tests/all/unregistered_channel_moderators.rs cover the two seeded lists only.

## Steps to Reproduce

1. Publish an app instance `arn:aws:chime:us-east-1:111122223333:app-instance/ai1` in the family's shared directory, but register NO app instance identity under `arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/phantom-1`.
2. `POST /channels` with header `x-amz-chime-bearer: arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/phantom-1` and body `{"AppInstanceArn":"arn:aws:chime:us-east-1:111122223333:app-instance/ai1","Name":"c1","ClientRequestToken":"tok-1"}`.
3. Observe HTTP 201 and a `ChannelArn`: the create is served even though the bearer names no identity the directory holds.
4. `GET /channels/{ChannelArn}/memberships` as the same bearer — the phantom identity is reported as a DEFAULT member (`Member.Arn` set, `Member.Name` absent).
5. `GET /channels/{ChannelArn}/moderators` as the same bearer — the phantom identity is reported as a moderator, and `GET /channels/{ChannelArn}` reports it as `CreatedBy`.
6. `POST /channels/{ChannelArn}/memberships` with `{"MemberArn":"arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/phantom-1","Type":"DEFAULT"}` — refused 403 `Forbidden` / "An invalid app instance user ARN was supplied for the input parameter.", contradicting the membership the create already wrote for that same ARN.
7. Compare with the same create whose `MemberArns` carries the phantom ARN instead: refused 403 and no channel minted (tests/all/seeded_channel_participants.rs).
