// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHO may remove somebody ELSE's membership from a channel.
//!
//! RULE under test: removing a member is one of the actions this service reserves to a
//! channel's moderators, and an identity the family's shared `AppInstanceAdmin` directory
//! records as an administrator of the channel's OWN app instance holds every such action over
//! every channel of that instance — the rule the identity model states on
//! `CreateAppInstanceAdmin` (the promoted entity performs "`ChannelModerator` actions across
//! all channels in the `AppInstance`") — so one role carries BOTH halves of "adding and
//! removing members": the caller admitted to `CreateChannelMembership` by the administrator
//! branch is admitted to `DeleteChannelMembership` as well, whatever the channel's `Mode` and
//! whichever identity kind was promoted. Every other bearer removing somebody else's
//! membership is refused the modelled 403 `ForbiddenException` carrying this service's
//! insufficient-access sentence, and the refused call leaves the roster alone.
//!
//! `membership_add_roles.rs` pins the ADD half of that one capability and
//! `removed_channel_membership.rs` pins what the readers answer once a membership is gone;
//! this suite pins the REMOVAL gate itself, and drives the add and the removal as the same
//! bearer so a service that admits a role for one half and refuses it the other cannot pass.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — so nothing here can pass by reading a handler's Rust types,
//! and every verdict is read back from the persisted roster through
//! `ListChannelMemberships` and `DescribeChannelMembership`. The table spans what the rule
//! generalises over: both `ChannelMode` values, both identity kinds the model lets be
//! promoted (`AppInstanceUser` and `AppInstanceBot`), and every other standing a caller can
//! have (the channel's moderator, an identity promoted over ANOTHER app instance only, a
//! plain member of the channel, and an identity with no role on it).

// ONE bearer-aware harness per test binary: this suite drives `channel_membership.rs`'s
// `Emulator` rather than copying it.
use crate::channel_membership::{
    listed_members, Emulator, APP_INSTANCE, BOT, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};

/// A second app instance, so a row can ask what a promotion over ANOTHER instance reaches.
const OTHER_APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai2";
/// An `AppInstanceUser` of [`APP_INSTANCE`] with no membership and no moderator record on any
/// channel — the identity the admitted rows promote over the channel's app instance.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/grace";
/// An identity of [`APP_INSTANCE`] promoted over [`OTHER_APP_INSTANCE`] only, so the one thing
/// that separates it from [`ADMIN`] is WHICH app instance its promotion names.
const FOREIGN_ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/heidi";

/// The identity whose membership every row removes: a numbered identity of [`APP_INSTANCE`]
/// the shared harness registers, and no row's own bearer — a member removing itself is the
/// self-leave branch `removed_channel_membership.rs` pins, not this gate.
fn removal_target() -> String {
    format!("{APP_INSTANCE}/user/member7")
}

/// One row: the channel's mode, the bearer the removal is made as, the app instance (if any)
/// the bearer was promoted over before the call, and whether the removal is the bearer's to
/// take.
struct Case {
    label: &'static str,
    mode: &'static str,
    caller: &'static str,
    /// The app instance the caller administers when the row starts, as Chime SDK Identity
    /// would have recorded it; `None` for a caller that administers nothing.
    administers: Option<&'static str>,
    admitted: bool,
}

/// Drive one row: build the channel, remove the target as the row's bearer, and assert the
/// wire answer and the persisted roster agree with the row.
async fn assert_case(case: &Case) {
    let emulator = Emulator::new();
    emulator.publish_app_instance(OTHER_APP_INSTANCE);
    for identity in [ADMIN, FOREIGN_ADMIN] {
        emulator.publish_identity(identity);
    }
    if let Some(app_instance) = case.administers {
        emulator.record_administrator(app_instance, case.caller);
    }

    let target = removal_target();
    let channel = emulator
        .channel(case.label, "removal-roles", case.mode, "PUBLIC")
        .await;
    // `MEMBER` holds a plain membership of the channel, so the row whose bearer is a plain
    // member has one to call with; `target` is the membership the row removes.
    for seeded_member in [MEMBER, target.as_str()] {
        let seeded = emulator
            .add_member(CREATOR, &channel, seeded_member, "DEFAULT")
            .await;
        assert_eq!(
            seeded.status, 201,
            "case {:?}: seeding the membership of {seeded_member} must answer 201, got {} {:?}",
            case.label, seeded.status, seeded.body
        );
    }

    let reply = emulator
        .remove_member(case.caller, &channel, &target)
        .await;
    let roster = listed_members(&emulator.list_memberships(CREATOR, &channel, None).await);
    let described = emulator
        .describe_membership(CREATOR, &channel, &target)
        .await;

    if case.admitted {
        assert_eq!(
            reply.status, 204,
            "case {:?}: expected HTTP 204, got {} {:?}",
            case.label, reply.status, reply.body
        );
        assert!(
            !roster.contains(&target),
            "case {:?}: expected the roster without {target}, got {roster:?}",
            case.label
        );
        // A membership the channel no longer holds is refused as ACCESS, the way
        // `removed_channel_membership.rs` pins — so the removal reached the store rather
        // than only the response.
        assert_eq!(
            described.status, 403,
            "case {:?}: expected the removed membership to read back 403, got {} {:?}",
            case.label, described.status, described.body
        );

        // The SAME bearer holds the other half of the one capability: it adds the member back
        // and removes it again, so no role is admitted the add and refused the removal.
        let added_again = emulator
            .add_member(case.caller, &channel, &target, "DEFAULT")
            .await;
        assert_eq!(
            added_again.status, 201,
            "case {:?}: expected the admitted bearer's re-add to answer HTTP 201, got {} {:?}",
            case.label, added_again.status, added_again.body
        );
        let removed_again = emulator
            .remove_member(case.caller, &channel, &target)
            .await;
        assert_eq!(
            removed_again.status, 204,
            "case {:?}: expected the repeated removal to answer HTTP 204, got {} {:?}",
            case.label, removed_again.status, removed_again.body
        );
        let roster_again =
            listed_members(&emulator.list_memberships(CREATOR, &channel, None).await);
        assert!(
            !roster_again.contains(&target),
            "case {:?}: expected the roster without {target} after the repeated removal, got \
             {roster_again:?}",
            case.label
        );
    } else {
        assert_eq!(
            (reply.status, reply.error_code(), reply.error_message()),
            (403, "ForbiddenException", INSUFFICIENT_ACCESS),
            "case {:?}: expected HTTP 403 ForbiddenException {INSUFFICIENT_ACCESS:?}, got {} {:?}",
            case.label,
            reply.status,
            reply.body
        );
        assert!(
            roster.contains(&target),
            "case {:?}: the refused removal must leave the roster alone, and it reports \
             {roster:?} without {target}",
            case.label
        );
        assert_eq!(
            described.status, 200,
            "case {:?}: the membership the refused removal left standing must still read back \
             200, got {} {:?}",
            case.label, described.status, described.body
        );
    }
}

/// RULE: an administrator of the channel's app instance — whichever identity kind was
/// promoted — removes a member of any channel of that instance, whatever the channel's `Mode`,
/// holding no membership and no moderator record on the channel itself.
#[tokio::test]
async fn an_app_instance_administrator_removes_members_from_either_mode() {
    for case in [
        Case {
            label: "unrestricted, removed by an AppInstanceUser administering the app instance",
            mode: "UNRESTRICTED",
            caller: ADMIN,
            administers: Some(APP_INSTANCE),
            admitted: true,
        },
        Case {
            label: "restricted, removed by an AppInstanceUser administering the app instance",
            mode: "RESTRICTED",
            caller: ADMIN,
            administers: Some(APP_INSTANCE),
            admitted: true,
        },
        Case {
            label: "unrestricted, removed by an AppInstanceBot administering the app instance",
            mode: "UNRESTRICTED",
            caller: BOT,
            administers: Some(APP_INSTANCE),
            admitted: true,
        },
        Case {
            label: "restricted, removed by an AppInstanceBot administering the app instance",
            mode: "RESTRICTED",
            caller: BOT,
            administers: Some(APP_INSTANCE),
            admitted: true,
        },
    ] {
        assert_case(&case).await;
    }
}

/// RULE: the channel's own moderator keeps the removal, which is the role the model names on
/// `CreateChannelModerator`, and the administrator branch changes nothing about it.
#[tokio::test]
async fn a_channel_moderator_keeps_the_removal_in_either_mode() {
    for case in [
        Case {
            label: "unrestricted, removed by the channel's creator-moderator",
            mode: "UNRESTRICTED",
            caller: CREATOR,
            administers: None,
            admitted: true,
        },
        Case {
            label: "restricted, removed by the channel's creator-moderator",
            mode: "RESTRICTED",
            caller: CREATOR,
            administers: None,
            admitted: true,
        },
    ] {
        assert_case(&case).await;
    }
}

/// RULE: no other standing carries the removal — a promotion over ANOTHER app instance, a
/// plain membership of the channel (which on an UNRESTRICTED channel does carry the ADD) and
/// no role at all are each refused the modelled 403, whatever the channel's `Mode`.
#[tokio::test]
async fn no_other_bearer_removes_another_identitys_membership() {
    for case in [
        Case {
            label: "unrestricted, removed by an administrator of another app instance",
            mode: "UNRESTRICTED",
            caller: FOREIGN_ADMIN,
            administers: Some(OTHER_APP_INSTANCE),
            admitted: false,
        },
        Case {
            label: "restricted, removed by an administrator of another app instance",
            mode: "RESTRICTED",
            caller: FOREIGN_ADMIN,
            administers: Some(OTHER_APP_INSTANCE),
            admitted: false,
        },
        Case {
            label: "unrestricted, removed by a plain member of the channel",
            mode: "UNRESTRICTED",
            caller: MEMBER,
            administers: None,
            admitted: false,
        },
        Case {
            label: "restricted, removed by a plain member of the channel",
            mode: "RESTRICTED",
            caller: MEMBER,
            administers: None,
            admitted: false,
        },
        Case {
            label: "unrestricted, removed by an identity with no role on the channel",
            mode: "UNRESTRICTED",
            caller: OUTSIDER,
            administers: None,
            admitted: false,
        },
        Case {
            label: "restricted, removed by an identity with no role on the channel",
            mode: "RESTRICTED",
            caller: OUTSIDER,
            administers: None,
            admitted: false,
        },
    ] {
        assert_case(&case).await;
    }
}
