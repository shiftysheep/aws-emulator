// SPDX-License-Identifier: CC0-1.0

//! The `*NameCondition` filter this service's name-filtered listings share.
//!
//! A listing of this service that takes a name condition takes the SAME decision on it:
//! a request that carried no condition filters nothing; a condition carrying a
//! `ComparisonValue` filters the listing to the names beginning with that value, because
//! `ComparisonOperator` models exactly one value, `BEGINS_WITH`, so the whole condition
//! reduces to a name prefix; and a condition carrying no value cannot be evaluated at
//! all, so the request is refused.
//!
//! The listings differ in it only by the member the condition arrived in — which is what
//! the refusal is worded about — so that member name is this rule's one parameter, for
//! the same reason the documented default is [`super::page_bound`]'s and the marker is
//! [`super::PageTokenCodec`]'s. Wording the refusal as the listing's own modeled error is
//! all that is left to the handler, as it is for a token this listing never issued.
//!
//! It lives beside the store whose index the filter runs over, because `src/ops/` holds
//! one file per operation and this is shared by two of them: a rule stated in each
//! listing instead is a rule that can drift between them.

/// The prefix a listing filters its index by: the `ComparisonValue` the request's name
/// condition carried, or nothing to filter by when it carried no condition.
///
/// Built by [`name_prefix`], which is the ONE statement of what a name condition is
/// worth, and applied with [`NamePrefix::matches`], which is the ONE statement of what it
/// selects.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamePrefix(Option<String>);

impl NamePrefix {
    /// Whether `name` satisfies this condition: every name when the request carried no
    /// condition, and otherwise the names beginning with the value it carried.
    #[must_use]
    pub fn matches(&self, name: &str) -> bool {
        self.0
            .as_deref()
            .is_none_or(|prefix| name.starts_with(prefix))
    }
}

/// A name condition a request carried with no `ComparisonValue`, which no listing can
/// evaluate: the operator it names compares against a value, and there is none.
///
/// The ONE failure reading a name condition can end in, which each listing states as its
/// own modeled `InvalidArgumentException`: the exception is per operation, the decision
/// and its wording are not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConditionWithoutComparisonValue {
    /// The input member the condition arrived in, which the refusal is about.
    member_name: &'static str,
}

impl ConditionWithoutComparisonValue {
    /// The sentence the refusal carries, about the member the condition arrived in.
    #[must_use]
    pub fn message(&self) -> String {
        format!("{} requires a ComparisonValue.", self.member_name)
    }
}

/// What the name condition a request carried filters this listing by: nothing when the
/// request carried no condition, the prefix the condition's `ComparisonValue` names, or
/// [`ConditionWithoutComparisonValue`] for a condition carrying no value.
///
/// `comparison_value` is the condition as the request carried it, reduced to the one
/// member that decides this: `None` for a request carrying no condition at all,
/// `Some(None)` for a condition carrying no `ComparisonValue`, and `Some(Some(value))`
/// for one carrying it. `member_name` is the input member it arrived in, which the one
/// refusal is worded about.
///
/// Every name-filtered listing of this service reads its condition through this and
/// differs only in those two, so a listing states its filter by calling this with its own
/// member rather than by spelling the decision out again.
pub fn name_prefix(
    comparison_value: Option<Option<&str>>,
    member_name: &'static str,
) -> Result<NamePrefix, ConditionWithoutComparisonValue> {
    match comparison_value {
        None => Ok(NamePrefix(None)),
        Some(Some(value)) => Ok(NamePrefix(Some(value.to_string()))),
        Some(None) => Err(ConditionWithoutComparisonValue { member_name }),
    }
}

#[cfg(test)]
mod tests {
    use super::{name_prefix, ConditionWithoutComparisonValue, NamePrefix};

    /// The members a name condition of this service arrives in, from
    /// `smithy_query(query="shape", shape="ListStreamsInput,ListSignalingChannelsInput")`:
    /// the stream listing's and the signaling-channel listing's.
    const MEMBERS: &[&str] = &["StreamNameCondition", "ChannelNameCondition"];

    /// RULE: a request carrying no condition filters nothing, a condition carrying a
    /// `ComparisonValue` filters to the names beginning with it, and a condition carrying
    /// no value is refused — the same three answers in every listing, whichever member
    /// the condition arrived in.
    #[test]
    fn a_condition_is_no_filter_a_prefix_or_a_refusal() {
        for member in MEMBERS.iter().copied() {
            let carried_none = name_prefix(None, member);
            assert_eq!(
                carried_none,
                Ok(NamePrefix(None)),
                "case ({member:?}, no condition): expected nothing to filter by, got \
                 {carried_none:?}"
            );

            for value in ["a", "alpha", "alpha-one", "name_with.punctuation"] {
                let carried_value = name_prefix(Some(Some(value)), member);
                assert_eq!(
                    carried_value,
                    Ok(NamePrefix(Some(value.to_string()))),
                    "case ({member:?}, ComparisonValue {value:?}): expected that prefix, got \
                     {carried_value:?}"
                );
            }

            let carried_no_value = name_prefix(Some(None), member);
            assert_eq!(
                carried_no_value,
                Err(ConditionWithoutComparisonValue {
                    member_name: member
                }),
                "case ({member:?}, a condition with no ComparisonValue): expected a refusal, \
                 got {carried_no_value:?}"
            );
            let message = carried_no_value
                .expect_err("a condition with no ComparisonValue is refused")
                .message();
            assert_eq!(
                message,
                format!("{member} requires a ComparisonValue."),
                "case ({member:?}): expected the refusal to be worded about that member, got \
                 {message:?}"
            );
        }
    }

    /// RULE: the prefix a condition names selects exactly the names beginning with it,
    /// and a listing with nothing to filter by selects every name.
    ///
    /// The rows differ along how a stored name sits against the prefix: equal to it,
    /// extending it, sharing a shorter head, differing at the first byte, and shorter than
    /// the prefix.
    #[test]
    fn a_prefix_selects_exactly_the_names_beginning_with_it() {
        const NAMES: &[&str] = &[
            "alpha",
            "alpha-one",
            "alpha.two",
            "alphabet",
            "beta",
            "al",
            "",
        ];

        let unfiltered = name_prefix(None, MEMBERS[0]).expect("no condition is no refusal");
        for name in NAMES {
            assert!(
                unfiltered.matches(name),
                "case (no condition, {name:?}): expected every name to be selected"
            );
        }

        for prefix in ["alpha", "alpha-", "beta", "", "delta"] {
            let filter =
                name_prefix(Some(Some(prefix)), MEMBERS[1]).expect("a value is no refusal");
            for name in NAMES {
                let selected = filter.matches(name);
                assert_eq!(
                    selected,
                    name.starts_with(prefix),
                    "case (prefix {prefix:?}, {name:?}): expected selected: {}, got {selected}",
                    name.starts_with(prefix)
                );
            }
        }
    }
}
