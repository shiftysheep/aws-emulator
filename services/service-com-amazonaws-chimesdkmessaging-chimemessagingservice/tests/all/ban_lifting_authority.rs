// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for lifting a channel's ban (`DeleteChannelBan`), along the dimensions the
//! moderator-authority table holds fixed.
//!
//! RULE under test: lifting a ban is one of the capabilities the model lists on
//! `CreateChannelModerator`, and the identity model states on `CreateAppInstanceAdmin` that a
//! promoted entity performs "`ChannelModerator` actions across all channels in the
//! `AppInstance`", so an identity the family's shared `AppInstanceAdmin` directory records as
//! an administrator of a channel's app instance lifts that channel's bans as a moderator of it
//! does. That authority is held over the APP INSTANCE rather than written on the channel, so
//! neither the channel's own configuration nor any record it keeps for the promoted identity —
//! a ban on that identity included — withdraws it, and the lift removes the ban it addressed
//! and no other.
//!
//! WHO holds that authority is `channel_moderation_authority.rs`'s table, over every action the
//! moderator role carries and every standing a caller can have; this suite drives the dimensions
//! that table holds fixed, for the one action whose target is a ban: the channel's `Mode` and
//! `Privacy`, who created the ban being lifted (the channel's creator, another moderator of it,
//! the administrator itself) and the record the channel holds for the caller (none, a
//! membership, a moderation, and a ban on the caller itself). It stands its world up through
//! that file's [`harness`] and drives the lift and the ban listing through its [`lift_ban`] and
//! [`listed_bans`], so nothing here is a second copy of either.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and every
//! verdict is read back out of the persisted ban set, so nothing here can pass by reading a
//! handler's Rust types. Each row keeps a second ban it never names, so a lift is asserted to
//! remove the ban it addressed alone, and reads the reinstatement back through the
//! `CreateChannelMembership` the model says a lifted ban is what allows.

use crate::channel_membership::{Emulator, BOT, CREATOR, MEMBER};
use crate::channel_moderation_authority::{harness, listed_bans, lift_ban, member, ADMIN};

/// The record the CHANNEL holds for the caller of the lift.
#[derive(Clone, Copy, Debug)]
enum Standing {
    /// The channel holds nothing for the caller at all.
    NoRole,
    /// The caller is a plain member of the channel.
    Member,
    /// The caller moderates the channel as well as administering its app instance.
    Moderator,
    /// The channel BANS the caller, so the ban the row lifts is the caller's own.
    Banned,
}

/// Who created the ban a row lifts.
#[derive(Clone, Copy, Debug)]
enum BanAuthor {
    /// The channel's creator, its first moderator.
    Creator,
    /// Another moderator of the channel.
    OtherModerator,
    /// The administrator that then lifts it.
    TheAdministrator,
}

/// One lift: the channel it is made on, the bearer it is made as and how the ban it addresses
/// came to stand.
struct Row {
    case: &'static str,
    mode: &'static str,
    privacy: &'static str,
    administrator: &'static str,
    standing: Standing,
    author: BanAuthor,
}

/// Every row the table drives, spanning the channel's `Mode` and `Privacy`, the record the
/// channel holds for the caller, who created the ban, and both identity kinds the identity
/// model lets be promoted.
const ROWS: [Row; 8] = [
    Row {
        case: "an administrator with no role on an UNRESTRICTED PUBLIC channel",
        mode: "UNRESTRICTED",
        privacy: "PUBLIC",
        administrator: ADMIN,
        standing: Standing::NoRole,
        author: BanAuthor::Creator,
    },
    Row {
        case: "an administrator with no role on a RESTRICTED PRIVATE channel",
        mode: "RESTRICTED",
        privacy: "PRIVATE",
        administrator: ADMIN,
        standing: Standing::NoRole,
        author: BanAuthor::Creator,
    },
    Row {
        case: "an administrator that is a plain member of an UNRESTRICTED PRIVATE channel",
        mode: "UNRESTRICTED",
        privacy: "PRIVATE",
        administrator: ADMIN,
        standing: Standing::Member,
        author: BanAuthor::Creator,
    },
    Row {
        case: "an administrator that also moderates a RESTRICTED PUBLIC channel",
        mode: "RESTRICTED",
        privacy: "PUBLIC",
        administrator: ADMIN,
        standing: Standing::Moderator,
        author: BanAuthor::Creator,
    },
    Row {
        case: "an administrator the channel itself bans, lifting its own ban",
        mode: "UNRESTRICTED",
        privacy: "PUBLIC",
        administrator: ADMIN,
        standing: Standing::Banned,
        author: BanAuthor::Creator,
    },
    Row {
        case: "an administrator lifting a ban another moderator of the channel created",
        mode: "UNRESTRICTED",
        privacy: "PRIVATE",
        administrator: ADMIN,
        standing: Standing::NoRole,
        author: BanAuthor::OtherModerator,
    },
    Row {
        case: "an administrator lifting the ban it created itself",
        mode: "RESTRICTED",
        privacy: "PRIVATE",
        administrator: ADMIN,
        standing: Standing::NoRole,
        author: BanAuthor::TheAdministrator,
    },
    Row {
        case: "an AppInstanceBot administrator lifting a ban on an UNRESTRICTED PUBLIC channel",
        mode: "UNRESTRICTED",
        privacy: "PUBLIC",
        administrator: BOT,
        standing: Standing::NoRole,
        author: BanAuthor::Creator,
    },
];

/// The identity the rows ban and then reinstate, one of the numbered identities the shared
/// harness registers.
fn ban_target() -> String {
    member(20)
}

/// A member the rows promote, so a row can lift a ban ANOTHER moderator created.
fn second_moderator() -> String {
    member(21)
}

/// Create the channel one row acts on and ban on it, answering the channel's ARN beside the
/// member whose ban the row lifts.
///
/// Every row's channel also carries a ban the row never names ([`MEMBER`]'s, created FIRST), so
/// the lift can be asserted to remove the ban it addressed and no other.
async fn seeded_channel(emulator: &Emulator, row: &Row, index: usize) -> (String, String) {
    let case = row.case;
    let channel = emulator
        .channel(case, &format!("ban-authority-{index}"), row.mode, row.privacy)
        .await;
    let mut members = vec![MEMBER.to_string(), ban_target(), second_moderator()];
    if !matches!(row.standing, Standing::NoRole) {
        members.push(row.administrator.to_string());
    }
    for member_arn in &members {
        let added = emulator
            .add_member(CREATOR, &channel, member_arn, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "case {case:?}: seeding the membership of {member_arn} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }
    let mut moderators = vec![second_moderator()];
    if matches!(row.standing, Standing::Moderator) {
        moderators.push(row.administrator.to_string());
    }
    for moderator in &moderators {
        let granted = emulator.add_moderator(CREATOR, &channel, moderator).await;
        assert_eq!(
            granted.status, 201,
            "case {case:?}: seeding the moderation of {moderator} must answer 201, got {} {:?}",
            granted.status, granted.body
        );
    }

    let untouched = emulator.ban(CREATOR, &channel, MEMBER).await;
    assert_eq!(
        untouched.status, 201,
        "case {case:?}: seeding the ban the row leaves alone must answer 201, got {} {:?}",
        untouched.status, untouched.body
    );
    let banned_member = match row.standing {
        Standing::Banned => row.administrator.to_string(),
        _ => ban_target(),
    };
    let author = match row.author {
        BanAuthor::Creator => CREATOR.to_string(),
        BanAuthor::OtherModerator => second_moderator(),
        BanAuthor::TheAdministrator => row.administrator.to_string(),
    };
    let ban = emulator.ban(&author, &channel, &banned_member).await;
    assert_eq!(
        ban.status, 201,
        "case {case:?}: seeding the ban to lift must answer 201, got {} {:?}",
        ban.status, ban.body
    );
    (channel, banned_member)
}

/// RULE: an administrator of the channel's app instance lifts that channel's bans whatever the
/// channel is and whatever it records for the administrator — any `Mode` and `Privacy`, a ban
/// created by anyone who could create it, and even a ban the channel holds on the administrator
/// itself — the lift removes the ban it addressed and no other, and the member it reinstated can
/// be added back, which is what the model says a lifted ban is for.
#[tokio::test]
async fn an_administrator_lifts_a_ban_whatever_the_channel_records_for_it() {
    let emulator = harness();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (channel, banned_member) = seeded_channel(&emulator, row, index).await;
        let mut before = listed_bans(&emulator, case, &channel).await;
        before.sort();
        let mut expected_before = vec![MEMBER.to_string(), banned_member.clone()];
        expected_before.sort();
        assert_eq!(
            before, expected_before,
            "case {case:?}: expected the seeded bans {expected_before:?}, got {before:?}"
        );

        let lifted = lift_ban(&emulator, row.administrator, &channel, &banned_member).await;
        assert_eq!(
            lifted.status, 204,
            "case {case:?}: DeleteChannelBan must answer 204, got {} {:?}",
            lifted.status, lifted.body
        );
        let after = listed_bans(&emulator, case, &channel).await;
        assert_eq!(
            after,
            vec![MEMBER.to_string()],
            "case {case:?}: expected only the ban on {banned_member} to be lifted, got {after:?}"
        );

        // The model states that undoing a ban is `DeleteChannelBan` followed by
        // `CreateChannelMembership`, so the lift is read back through the add it unblocks.
        let added = emulator
            .add_member(CREATOR, &channel, &banned_member, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "case {case:?}: the reinstated {banned_member} must be addable again, got {} {:?}",
            added.status, added.body
        );
    }
}
