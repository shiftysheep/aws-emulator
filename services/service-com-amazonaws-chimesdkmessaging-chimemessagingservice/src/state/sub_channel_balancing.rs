// SPDX-License-Identifier: CC0-1.0

//! How many members a sub-channel of an ELASTIC channel is created holding — the
//! `MinimumMembershipPercentage` half of the balance its `ElasticChannelConfiguration`
//! states.
//!
//! The configuration bounds a sub-channel's membership from BOTH ends. From above it is
//! `TargetMembershipsPerSubChannel`, "the maximum number of members allowed in a
//! SubChannel". From below it is a percentage of that same target: "the minimum allowed
//! percentage of TargetMembershipsPerSubChannel users. Ceil of the calculated value is used
//! in balancing members among SubChannels of the elastic channel"
//! (`smithy_query(query="shape", shape="ElasticChannelConfiguration")`). So the floor a
//! sub-channel is balanced to is `ceil(MinimumMembershipPercentage% ×
//! TargetMembershipsPerSubChannel)` members ([`minimum_memberships_per_sub_channel`]), and a
//! channel whose members outgrow its sub-channels does not leave the sub-channel it has just
//! created holding the one member whose arrival created it: members of the fuller
//! sub-channels are MOVED into the new one until it reaches that floor
//! ([`ChannelRecord::balance_into_new_sub_channel`]).
//!
//! Moving is what makes the percentage bear on where members end up at all — two channels
//! configured with the same maximum and target and different percentages hold their members
//! in differently sized sub-channels — and it is the only thing the sentence above can be
//! describing, since the target alone already decides when a sub-channel is full.
//!
//! A member moved this way belongs to the sub-channel it was moved to from then on: every
//! read of its membership reports that placement, and every message operation it makes
//! without naming a sub-channel addresses it ([`ChannelRecord::message_sub_channel`]). No
//! move drops the sub-channel it takes a member from below the same floor, so a channel never
//! balances one sub-channel up by pushing another under the minimum it is balancing to.

use super::{ChannelRecord, ElasticChannelConfiguration};

/// The fewest memberships one sub-channel of an elastic channel is balanced to hold: the
/// CEILING of `MinimumMembershipPercentage` percent of `TargetMembershipsPerSubChannel`, the
/// value the model's own sentence computes.
///
/// The percentage is of the target rather than of the channel, so the floor grows with the
/// target: the same percentage asks for more members of a channel whose sub-channels are
/// bigger. It can never ask for more than a sub-channel may hold, so it is capped at the
/// target itself — the model admits only `1..40` percent
/// (`smithy_query(query="shape", shape="ElasticChannelConfiguration")`), which is always
/// under that cap, and the cap keeps the floor and the target from crossing whatever the
/// stored configuration says.
#[must_use]
pub fn minimum_memberships_per_sub_channel(configuration: &ElasticChannelConfiguration) -> usize {
    let target = usize::try_from(configuration.target_memberships_per_sub_channel).unwrap_or(0);
    let percentage = usize::try_from(configuration.minimum_membership_percentage).unwrap_or(0);
    target
        .saturating_mul(percentage)
        .div_ceil(100)
        .min(target)
}

impl ChannelRecord {
    /// Move members of this channel's other sub-channels into `sub_channel_id`, the one it has
    /// just created, until that sub-channel holds `minimum` of the channel's members — the
    /// member whose arrival created it counted among them, because the caller places that
    /// member there next ([`ChannelRecord::assign_sub_channel`]).
    ///
    /// Each move takes one member from the FULLEST sub-channel that can spare one — a
    /// sub-channel holding more than `minimum` itself, so no move pushes a sub-channel under
    /// the floor it is raising the new one to — ties going to the sub-channel created first,
    /// and the member it takes is the one placed in that sub-channel most recently. When no
    /// sub-channel can spare a member nothing moves: a channel whose members do not yet reach
    /// the minimum keeps them where they are rather than emptying one sub-channel to fill
    /// another.
    pub(super) fn balance_into_new_sub_channel(&mut self, sub_channel_id: &str, minimum: usize) {
        // The arriving member is one of the `minimum` and is written once this returns, so the
        // new sub-channel needs one fewer moved into it.
        let owed = minimum.saturating_sub(1);
        let ids: Vec<String> = self.sub_channels.clone();
        let Some(created) = ids.iter().position(|id| id == sub_channel_id) else {
            return;
        };
        let mut counts: Vec<usize> = ids.iter().map(|id| self.membership_count_in(id)).collect();
        while counts.get(created).is_some_and(|held| *held < owed) {
            let donor = counts
                .iter()
                .enumerate()
                .filter(|&(position, count)| position != created && *count > minimum)
                .max_by_key(|&(position, count)| (*count, std::cmp::Reverse(position)))
                .map(|(position, _)| position);
            let Some(donor_id) = donor.and_then(|position| ids.get(position)).cloned() else {
                return;
            };
            let moved = self
                .memberships
                .iter_mut()
                .rev()
                .find(|membership| membership.sub_channel_id.as_deref() == Some(donor_id.as_str()));
            let Some(moved) = moved else { return };
            moved.sub_channel_id = Some(sub_channel_id.to_string());
            if let Some(count) = donor.and_then(|position| counts.get_mut(position)) {
                *count = count.saturating_sub(1);
            }
            if let Some(count) = counts.get_mut(created) {
                *count = count.saturating_add(1);
            } else {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{minimum_memberships_per_sub_channel, ElasticChannelConfiguration};

    /// The configuration a case computes its floor from.
    fn configuration(target: i32, percentage: i32) -> ElasticChannelConfiguration {
        ElasticChannelConfiguration {
            maximum_sub_channels: 2,
            target_memberships_per_sub_channel: target,
            minimum_membership_percentage: percentage,
        }
    }

    /// RULE: the floor a sub-channel is balanced to is the CEILING of
    /// `MinimumMembershipPercentage` percent of `TargetMembershipsPerSubChannel`, never more
    /// than that target.
    #[test]
    fn the_floor_is_the_ceiling_of_the_percentage_of_the_target() {
        // (case, target, percentage, the floor the model's sentence computes). The
        // percentages span the modelled `range 1..40` — both published bounds, values between
        // them, and one past each bound — and the targets span the modelled `min 2` upwards
        // (`smithy_query(query="shape", shape="ElasticChannelConfiguration")`), with rows
        // whose product does not divide by 100 so the CEILING, rather than a truncation, is
        // what the floor follows.
        let cases: [(&str, i32, i32, usize); 14] = [
            ("the smallest channel at the smallest percentage", 2, 1, 1),
            ("the smallest channel at the largest percentage", 2, 40, 1),
            ("a target of ten at the smallest percentage", 10, 1, 1),
            ("a target of ten at a quarter, which does not divide", 10, 25, 3),
            ("a target of ten at the largest percentage", 10, 40, 4),
            ("a target of three at the largest percentage", 3, 40, 2),
            ("a target of one hundred at the smallest percentage", 100, 1, 1),
            ("a target of one hundred at a tenth", 100, 10, 10),
            ("a target of one hundred at the largest percentage", 100, 40, 40),
            ("a thousand-member target at a third", 1000, 33, 330),
            // Past each published bound: no request reaches the store with one, because the
            // modelled range is validated at the boundary, and the floor stays inside
            // `0..=target` for whatever a stored configuration carries.
            ("a percentage under the published minimum", 10, 0, 0),
            ("a percentage over the published maximum", 10, 41, 5),
            ("a percentage of the whole target", 10, 100, 10),
            ("a percentage past the whole target, capped", 10, 250, 10),
        ];
        for (case, target, percentage, expected) in cases {
            let actual = minimum_memberships_per_sub_channel(&configuration(target, percentage));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected a floor of {expected} members for {percentage}% of a \
                 target of {target}, got {actual}"
            );
            assert!(
                actual <= usize::try_from(target).unwrap_or(0),
                "case {case:?}: a floor of {actual} is past the target of {target} a \
                 sub-channel may hold"
            );
        }
    }
}
