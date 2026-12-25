// SPDX-License-Identifier: CC0-1.0

//! What a stored policy `Principal` naming an IAM entity of this account READS BACK AS once
//! that entity is no longer held at the ARN the statement was written with.
//!
//! "If you delete the principal entity, the principal ID in the policy is no longer valid" (IAM
//! User Guide, *Principals*). The value a policy reports for an entity ARN therefore FOLLOWS the
//! entity rather than being frozen at the text a caller submitted:
//!
//! * while the account holds no entity at that ARN, the value is that entity's own unique id — a
//!   role's `RoleId`, a user's `UserId` — which names the entity that is gone and nothing else,
//!   so a client reading the document can see the grant addresses nobody;
//! * once the account holds an entity at that ARN again, the value is the ARN once more.
//!
//! RECORDED behaviour (the behavioral corpus `simparity-behavioral-aws-v1`, the trust-policy
//! principal fixtures): the trust policy of a role that named a deleted role reads back that
//! role's `RoleId`, and a role created again AT THE SAME ARN relinks the stored principal back to
//! the ARN — which is why this is stated as a rendering that follows the entity rather than as a
//! one-way rewrite of the document.
//!
//! The rule is about the ENTITY's lifecycle rather than about saving a policy, which is why it
//! lives here rather than beside [`super::trust_policy`]: its two writers are the calls that take
//! an entity away from an ARN (`DeleteRole`, `DeleteUser`, `DeleteServiceLinkedRole`, and the
//! `UpdateUser` rename, which moves a user to another ARN) and the calls that put one there
//! (`CreateRole`, `CreateUser`, `AcquireRole`, `CreateServiceLinkedRole`, and the provision on
//! demand `UpdateRoleDescription` makes). `DeleteGroup` is not one of them: a group is not a
//! principal a policy may name.
//!
//! Where the account HOLDS a stored principal is the trust policy of each of its roles
//! ([`Role::assume_role_policy_document`](crate::ops::types::Role::assume_role_policy_document)),
//! so that is what both directions walk; the readers of a role report the stored text and need no
//! knowledge of this rule.
//!
//! The record also carries WHEN the entity went, because that is what a service resolving a
//! TEMPORARY CREDENTIAL of that entity is decided by: the account stops holding the identity at
//! the instant of the delete, and a credential minted for it stops resolving once that deletion
//! has propagated to the services that resolve one
//! ([`CREDENTIAL_WITHDRAWAL_PROPAGATION_SECONDS`],
//! [`ComAmazonawsIamAwsidentitymanagementv20100508State::entity_withdrawal_is_in_force`]).

use super::*;

/// What the account remembers about an IAM entity it no longer holds at an ARN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletedEntityRecord {
    /// The unique id the account held the entity under (`Role$RoleId`, `User$UserId`) — what a
    /// stored `Principal` naming its ARN reads back as while the account holds no entity
    /// there.
    pub unique_id: String,
    /// The instant the account stopped holding it, as the call that took it away read the
    /// clock: what the propagation of that deletion to a credential's resolution is measured
    /// from ([`ComAmazonawsIamAwsidentitymanagementv20100508State::entity_withdrawal_is_in_force`]).
    pub withdrawn_at: ::aws_smithy_types::DateTime,
}

/// How long after an IAM identity is deleted a temporary credential minted for it stops
/// RESOLVING for the services that resolve one.
///
/// Deleting the identity is immediate in the account's own records — the entity reads back as
/// gone and no new session of it is vended — but a credential already issued for it keeps
/// resolving for a short while: the recorded behaviour (the behavioral corpus
/// `simparity-behavioral-aws-v1`, the role-lifecycle fixtures) is that the call made
/// immediately after the delete still resolves to the session's own identity, while the
/// refusal is observed by a caller that waits for it. AWS publishes no duration for that
/// propagation, so the span is the emulator's own, read through the same clock rule every
/// span this service owes uses: short enough for a caller to poll through, and long enough
/// that a caller calling again straight away still sees the credential resolve.
pub const CREDENTIAL_WITHDRAWAL_PROPAGATION_SECONDS: i64 = 3;

/// The most ARNs of DELETED entities one account remembers a unique id for
/// ([`ComAmazonawsIamAwsidentitymanagementv20100508State::deleted_entity_unique_ids`]).
///
/// A ceiling of this emulator's own rather than one AWS states: an entity created at an ARN takes
/// that ARN's entry away, so the map only grows with the distinct ARNs an account has deleted and
/// not created again, and this keeps a caller that deletes entity after entity under distinct
/// names from growing it without a bound. Well above the roles and users one account may hold at
/// once, so no realistic sequence of deletes reaches it.
pub const MAX_DELETED_ENTITY_IDS: usize = 5_000;

impl ComAmazonawsIamAwsidentitymanagementv20100508State {
    /// Record that the entity at `arn` is GONE and that the account held it under `unique_id`:
    /// every stored `Principal` naming that ARN is written as the unique id, and the id is
    /// remembered under the ARN — beside the instant it went — so an entity created there
    /// again can take the ARN back ([`Self::relink_recreated_entity`]) and a service resolving
    /// a credential minted for it can tell how long ago the account stopped holding it
    /// ([`Self::entity_withdrawal_is_in_force`]).
    ///
    /// The id is passed IN rather than looked up because by the time this runs the entity is
    /// gone, and nothing could resolve it again; `withdrawn_at` is the instant the call that
    /// took it away read the emulator's clock ([`super::clock_now`]), which is what the
    /// propagation of the going is measured from.
    pub fn record_deleted_entity(
        &mut self,
        arn: &str,
        unique_id: &str,
        withdrawn_at: ::aws_smithy_types::DateTime,
    ) {
        self.rewrite_trust_policy_principals(arn, unique_id);
        // Past the ceiling an entry gives way — the one under the LEXICOGRAPHICALLY FIRST ARN,
        // because that is the order this map is keyed in and the record carries no instant to
        // order by; an ARN whose entry has gone reads back as the ARN it was written as, which
        // is what a document naming an entity this account never held does. The entry being
        // recorded is always recorded.
        while !self.deleted_entities.contains_key(arn)
            && self.deleted_entities.len() >= MAX_DELETED_ENTITY_IDS
        {
            let Some(first) = self.deleted_entities.keys().next().cloned() else {
                break;
            };
            self.deleted_entities.remove(&first);
        }
        self.deleted_entities.insert(
            arn.to_string(),
            DeletedEntityRecord {
                unique_id: unique_id.to_string(),
                withdrawn_at,
            },
        );
    }

    /// Record that the account holds an entity at `arn` AGAIN: every stored `Principal` that was
    /// written as the deleted entity's unique id takes the ARN back, and the id is forgotten.
    ///
    /// The other direction of [`Self::record_deleted_entity`]. Does nothing for an ARN the
    /// account remembers no deleted entity at, which is every create of an entity at a fresh
    /// ARN.
    pub fn relink_recreated_entity(&mut self, arn: &str) {
        let Some(record) = self.deleted_entities.remove(arn) else {
            return;
        };
        self.rewrite_trust_policy_principals(&record.unique_id, arn);
    }

    /// Whether the account's WITHDRAWAL of the entity it held at `arn` under `unique_id` is in
    /// force at `now`, so a temporary credential minted for that entity resolves to nobody.
    ///
    /// Deleting an IAM identity takes the principal away from every credential minted for it,
    /// but not at the instant of the call: the deletion reaches the services that RESOLVE such
    /// a credential one propagation span later
    /// ([`CREDENTIAL_WITHDRAWAL_PROPAGATION_SECONDS`]), so a credential presented before that
    /// instant still resolves to the identity its mint recorded and one presented after it
    /// resolves to nobody at all.
    ///
    /// `unique_id` is the id the MINT read for the identity, or `None` for a mint that read
    /// none: the span is the one this account's own record of the going measures, so it is
    /// read only where that record is about the same entity the credential was minted for. An
    /// ARN this account remembers no going at — one it never held an entity at, or one whose
    /// record it has given up — carries no instant to measure from, and an entity that went
    /// under ANOTHER id went before the one the credential names, so in both the withdrawal
    /// stands at once.
    #[must_use]
    pub fn entity_withdrawal_is_in_force(
        &self,
        arn: &str,
        unique_id: Option<&str>,
        now: ::aws_smithy_types::DateTime,
    ) -> bool {
        let Some(record) = self
            .deleted_entities
            .get(arn)
            .filter(|record| unique_id.is_none_or(|minted| minted == record.unique_id))
        else {
            return true;
        };
        record
            .withdrawn_at
            .secs()
            .saturating_add(CREDENTIAL_WITHDRAWAL_PROPAGATION_SECONDS)
            <= now.secs()
    }

    /// Write every ACCOUNT principal of every role's trust policy whose value is `from` as `to`:
    /// the one walk both directions of the rule above are made by.
    ///
    /// A document that does not carry the value at all is left alone, so a rewrite costs nothing
    /// for the roles it does not concern and cannot perturb their stored text.
    fn rewrite_trust_policy_principals(&mut self, from: &str, to: &str) {
        for role in self.roles.values_mut() {
            let Some(document) = role.assume_role_policy_document.as_deref() else {
                continue;
            };
            if !document.contains(from) {
                continue;
            }
            role.assume_role_policy_document =
                Some(trust_policy_principal_written_as(document, from, to));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant the records below were written at: one reading, so every row asks about the
    /// same going.
    fn went_at() -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_secs(1_700_000_000)
    }

    /// RULE: the record of a deleted entity is bounded, and recording one past the ceiling keeps
    /// the entry being recorded while giving up one that was already held.
    #[test]
    fn the_record_of_deleted_entities_is_bounded() {
        let mut account = ComAmazonawsIamAwsidentitymanagementv20100508State::default();
        // One past the ceiling, so the last record has to displace an earlier one.
        for index in 0..=MAX_DELETED_ENTITY_IDS {
            let arn = format!("arn:aws:iam::000000000000:role/gone-{index:06}");
            account.record_deleted_entity(&arn, &format!("AROAGONE{index:012}"), went_at());
        }
        let held = account.deleted_entities.len();
        assert_eq!(
            held, MAX_DELETED_ENTITY_IDS,
            "case \"one record past the ceiling\": expected the map held to \
             {MAX_DELETED_ENTITY_IDS} entries, got {held}"
        );
        let last = format!(
            "arn:aws:iam::000000000000:role/gone-{MAX_DELETED_ENTITY_IDS:06}"
        );
        assert!(
            account.deleted_entities.contains_key(&last),
            "case \"one record past the ceiling\": the entry being recorded must be kept"
        );
    }

    /// The ARN and the id one account's record below is about.
    const GONE_ARN: &str = "arn:aws:iam::000000000000:role/gone";
    const GONE_ID: &str = "AROAGONE000000000001";

    /// RULE: the withdrawal of a deleted identity reaches a credential minted for it one
    /// propagation span after the delete — not at the instant of it — and it stands at once for
    /// an ARN this account remembers no going at or one whose entity went under another id.
    ///
    /// The rows span what the span generalises over: how far past the going the credential is
    /// presented (at it, inside the span, at its end and well past it), which id the mint read
    /// (the one that went, another, and none at all) and whether the account remembers a going
    /// at the ARN at all.
    #[test]
    fn a_deleted_identitys_withdrawal_reaches_a_credential_one_span_later() {
        let mut account = ComAmazonawsIamAwsidentitymanagementv20100508State::default();
        account.record_deleted_entity(GONE_ARN, GONE_ID, went_at());
        let went = went_at().secs();
        let span = CREDENTIAL_WITHDRAWAL_PROPAGATION_SECONDS;

        // (the case, the ARN asked about, the id the mint read, the instant the credential is
        // presented at, whether the withdrawal is in force then)
        let rows: &[(&str, &str, Option<&str>, i64, bool)] = &[
            ("the call that immediately follows the delete", GONE_ARN, Some(GONE_ID), went, false),
            ("one second into the span", GONE_ARN, Some(GONE_ID), went + 1, false),
            ("the last instant before the span is up", GONE_ARN, Some(GONE_ID), went + span - 1, false),
            ("the instant the span is up", GONE_ARN, Some(GONE_ID), went + span, true),
            ("well past the span", GONE_ARN, Some(GONE_ID), went + span + 3_600, true),
            ("a mint that read no id at all", GONE_ARN, None, went, false),
            ("an entity that went under another id", GONE_ARN, Some("AROAOTHER00000000002"), went, true),
            (
                "an ARN this account remembers no going at",
                "arn:aws:iam::000000000000:role/never-held",
                Some(GONE_ID),
                went + span + 3_600,
                true,
            ),
        ];

        for (case, arn, unique_id, at, expected) in rows {
            let in_force = account.entity_withdrawal_is_in_force(
                arn,
                *unique_id,
                ::aws_smithy_types::DateTime::from_secs(*at),
            );
            assert_eq!(
                in_force, *expected,
                "case {case:?}: expected the withdrawal in force == {expected}, got {in_force}"
            );
        }
    }

    /// RULE: an entity created again at the ARN takes the record away, so nothing is left to
    /// measure a span from and a credential of the entity that went is withdrawn at once.
    #[test]
    fn creating_an_entity_at_the_arn_again_takes_the_record_away() {
        let mut account = ComAmazonawsIamAwsidentitymanagementv20100508State::default();
        account.record_deleted_entity(GONE_ARN, GONE_ID, went_at());
        account.relink_recreated_entity(GONE_ARN);
        assert!(
            account.entity_withdrawal_is_in_force(GONE_ARN, Some(GONE_ID), went_at()),
            "case \"an entity created again at the ARN\": expected the withdrawal of the entity \
             that went to stand at once, got it held open"
        );
    }
}
