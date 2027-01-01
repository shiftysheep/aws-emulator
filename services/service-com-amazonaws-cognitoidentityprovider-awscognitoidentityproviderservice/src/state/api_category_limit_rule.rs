// SPDX-License-Identifier: CC0-1.0

//! The rule an adjustment of an account's API request-rate limit follows, as
//! the state transition `UpdateProvisionedLimit` makes states it.
//!
//! THE RULE: `UpdateProvisionedLimit` "sets the provisioned limit for a specific
//! API category. The value must be between the default limit and your
//! account-level maximum limit in Service Quotas" (this service's model), so a
//! rate from the rate the category includes at no additional cost up to the
//! account's Service Quotas ceiling for that limit is PROVISIONED, and the
//! account then holds it. The one request inside that range the service does not
//! carry out is a REPEAT of the rate the account itself provisioned: it
//! provisions nothing, and is answered on that relation. Which rate the account
//! HOLDS is not the same as the rate the limit is enforced at — a limit no
//! adjustment has moved is enforced at the rate its category includes while the
//! account holds no rate for it at all — so the FIRST adjustment of such a limit
//! is carried out at any rate the range holds, the included rate included, and
//! only a request repeating a rate an earlier adjustment stored provisions
//! nothing. A rate outside the range is refused on the bound it missed and
//! stores nothing.
//!
//! The rows span what the rule generalises over: every API category the account
//! holds a limit for (whose included rates differ), the width of the account's
//! range (its own, where the included rate is both bounds at once, and one a
//! granted Service Quotas increase opened), where in that range the requested
//! rate sits, and how far outside it a refused rate reaches. The suites in
//! `tests/all/` drive the same rule over the wire; this one pins it on the
//! transition, where the difference between the rate in force and the rate the
//! account holds is decided.

use super::*;

/// A rate no account's Service Quotas ceiling reaches, as a client asking for
/// an absurd rate sends it.
const FAR_PAST_ANY_CEILING: i32 = 2_000_000_000;

/// How far above a category's included rate a granted Service Quotas increase
/// raises the account's ceiling in the rows that open the range.
const GRANTED_INCREASE: i32 = 500;

/// A limit as a test compares it: the class and attributes its definition
/// carries, the rate in force and the rate it includes. `LimitType` is a wire
/// shape with no equality of its own, so the members are compared rather than
/// the struct.
type LimitSnapshot = (String, Vec<(String, String)>, i32, i32);

/// A fresh account, holding no provisioned rate for any limit.
fn account() -> ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::default()
}

/// What `limit` reports, member for member.
fn snapshot(limit: &LimitType) -> LimitSnapshot {
    let mut attributes: Vec<(String, String)> = limit
        .limit_definition
        .attributes
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    attributes.sort();
    (
        limit.limit_definition.limit_class.clone(),
        attributes,
        limit.provisioned_limit_value,
        limit.free_limit_value,
    )
}

/// What every reader of `category`'s limit reports while it is provisioned at
/// `rate`: the definition that identifies it, that rate in force, and the rate
/// the category includes.
fn expected(category: &ApiCategory, rate: i32) -> LimitSnapshot {
    (
        API_CATEGORY_LIMIT_CLASS.to_string(),
        vec![(
            API_CATEGORY_ATTRIBUTE.to_string(),
            category.name.to_string(),
        )],
        rate,
        category.free_rate,
    )
}

/// The answer of one adjustment, with its limit reduced to the members a test
/// compares.
fn answered(
    result: Result<LimitType, RateRefusal>,
) -> Result<LimitSnapshot, RateRefusal> {
    result.map(|limit| snapshot(&limit))
}

/// The two widths of range an account's limit can have: its own, where the
/// included rate is both bounds at once, and one a granted Service Quotas
/// increase opened.
fn range_widths(category: &ApiCategory) -> [(&'static str, i32); 2] {
    [
        ("no increase granted", category.free_rate),
        (
            "a granted increase above the included rate",
            category.free_rate + GRANTED_INCREASE,
        ),
    ]
}

#[test]
fn the_first_adjustment_of_a_limit_is_carried_out_at_the_rate_it_is_already_enforced_at() {
    // The round trip a client reconciling a configuration runs: read the limit,
    // then ask for the rate the read reported. On a limit the account has
    // adjusted nothing the rate reported in force is the rate the category
    // includes while the account holds no rate at all, so that request
    // PROVISIONS the rate and is carried out — the limit publishing exactly what
    // it published before. Only the request after it repeats a rate the account
    // provisioned.
    for category in API_CATEGORIES {
        for (width, ceiling) in range_widths(category) {
            let case = format!("{} with {width}", category.name);
            let mut state = account();
            if ceiling > category.free_rate {
                state.raise_api_category_quota_ceiling(category, ceiling);
            }
            assert_eq!(
                state.api_category_quota_ceiling(category),
                ceiling,
                "case {case:?}: expected the ceiling {ceiling}, got {}",
                state.api_category_quota_ceiling(category)
            );

            // Nothing provisioned: the limit is enforced at the rate the
            // category includes, and the account holds no rate of its own.
            assert_eq!(
                state.provisioned_api_rate(category),
                None,
                "case {case:?}: expected no rate held, got {:?}",
                state.provisioned_api_rate(category)
            );
            let published = state.api_category_limit(category);
            assert_eq!(
                snapshot(&published),
                expected(category, category.free_rate),
                "case {case:?}: expected the limit enforced at the rate it includes, got {:?}",
                snapshot(&published)
            );

            // The first adjustment at that very rate is carried out.
            let answer = answered(
                state.set_api_category_limit(category, published.provisioned_limit_value),
            );
            assert_eq!(
                answer,
                Ok(expected(category, category.free_rate)),
                "case {case:?}: expected the rate in force to be provisioned, got {answer:?}"
            );
            assert_eq!(
                state.provisioned_api_rate(category),
                Some(category.free_rate),
                "case {case:?}: expected the account to hold the rate it asked for, got {:?}",
                state.provisioned_api_rate(category)
            );

            // And the repeat of it provisions nothing, however often it is sent,
            // leaving the limit where it stands.
            for attempt in 1..=3 {
                let repeated = answered(state.set_api_category_limit(category, category.free_rate));
                assert_eq!(
                    repeated,
                    Err(RateRefusal::SameAsProvisioned),
                    "case {case:?}: repeat {attempt} of the rate the account holds provisions \
                     nothing, got {repeated:?}"
                );
                assert_eq!(
                    snapshot(&state.api_category_limit(category)),
                    expected(category, category.free_rate),
                    "case {case:?}: repeat {attempt} must leave the limit where it stood, got {:?}",
                    snapshot(&state.api_category_limit(category))
                );
            }
        }
    }
}

#[test]
fn every_rate_the_opened_range_holds_is_provisioned_and_only_its_own_repeat_is_not() {
    // The same rule at every position of a range a granted Service Quotas
    // increase opened: each rate is provisioned where the account does not hold
    // it, the repeat of it provisions nothing, and the next position provisions
    // again — so the one request that is not carried out follows the rate the
    // account holds rather than any fixed value.
    for category in API_CATEGORIES {
        let mut state = account();
        let ceiling = category.free_rate + GRANTED_INCREASE;
        state.raise_api_category_quota_ceiling(category, ceiling);

        for (position, requested) in [
            (
                "the floor of the range (the included rate)",
                category.free_rate,
            ),
            ("one step above the floor", category.free_rate + 1),
            (
                "the midpoint of the range",
                (category.free_rate + ceiling) / 2,
            ),
            ("the account's ceiling", ceiling),
            ("back down to the floor", category.free_rate),
        ] {
            let case = format!("{} asked for {requested} ({position})", category.name);
            let answer = answered(state.set_api_category_limit(category, requested));
            assert_eq!(
                answer,
                Ok(expected(category, requested)),
                "case {case:?}: expected the rate to be provisioned, got {answer:?}"
            );
            let repeated = answered(state.set_api_category_limit(category, requested));
            assert_eq!(
                repeated,
                Err(RateRefusal::SameAsProvisioned),
                "case {case:?}: the repeat of the rate the account now holds provisions nothing, \
                 got {repeated:?}"
            );
            assert_eq!(
                snapshot(&state.api_category_limit(category)),
                expected(category, requested),
                "case {case:?}: expected the limit to stand at {requested}, got {:?}",
                snapshot(&state.api_category_limit(category))
            );
        }
    }
}

#[test]
fn a_rate_outside_the_range_is_refused_on_the_bound_it_missed_and_provisions_nothing() {
    // The control: the rates the range does NOT hold, measured on both widths of
    // range against a rate this account really provisioned. Each names the bound
    // it missed, and none of them moves what the account holds.
    for category in API_CATEGORIES {
        for (width, ceiling) in range_widths(category) {
            let mut state = account();
            if ceiling > category.free_rate {
                state.raise_api_category_quota_ceiling(category, ceiling);
            }
            let held = category.free_rate;
            let stored = answered(state.set_api_category_limit(category, held));
            assert_eq!(
                stored,
                Ok(expected(category, held)),
                "case {}: the rate the refusals are measured against must be provisioned first, \
                 got {stored:?}",
                category.name
            );

            let under_the_floor = [
                ("one step under the included rate", category.free_rate - 1),
                ("no rate at all", 0),
                ("the lowest modelled rate", i32::MIN),
            ];
            for (position, requested) in under_the_floor {
                let case = format!(
                    "{} with {width} asked for {requested} ({position})",
                    category.name
                );
                let answer = answered(state.set_api_category_limit(category, requested));
                assert_eq!(
                    answer,
                    Err(RateRefusal::BelowFreeRate {
                        requested,
                        free_rate: category.free_rate,
                    }),
                    "case {case:?}: expected the floor it missed, got {answer:?}"
                );
                assert_eq!(
                    state.provisioned_api_rate(category),
                    Some(held),
                    "case {case:?}: a refused adjustment provisions nothing, got {:?}",
                    state.provisioned_api_rate(category)
                );
            }

            let past_the_ceiling = [
                ("the first rate past the ceiling", ceiling + 1),
                ("ten times the ceiling", ceiling.saturating_mul(10)),
                ("a rate no account's quota reaches", FAR_PAST_ANY_CEILING),
            ];
            for (position, requested) in past_the_ceiling {
                let case = format!(
                    "{} with {width} asked for {requested} ({position})",
                    category.name
                );
                let answer = answered(state.set_api_category_limit(category, requested));
                assert_eq!(
                    answer,
                    Err(RateRefusal::AboveQuotaCeiling { requested, ceiling }),
                    "case {case:?}: expected the ceiling it passed, got {answer:?}"
                );
                assert_eq!(
                    state.provisioned_api_rate(category),
                    Some(held),
                    "case {case:?}: a refused adjustment provisions nothing, got {:?}",
                    state.provisioned_api_rate(category)
                );
            }
        }
    }
}

#[test]
fn each_refusal_states_the_relation_or_the_bound_it_names() {
    // The sentences the refusals carry: the two bound refusals name the rate
    // that was asked for and the bound it missed, while the repeat of a
    // provisioned rate states that relation and interpolates nothing at all, so
    // it reads the same for every limit and every rate.
    let rows: Vec<(&str, RateRefusal, String)> = vec![
        (
            "a rate under the floor",
            RateRefusal::BelowFreeRate {
                requested: 10,
                free_rate: 25,
            },
            "Requested value 10 is below the free limit of 25".to_string(),
        ),
        (
            "a rate past the ceiling",
            RateRefusal::AboveQuotaCeiling {
                requested: 2_000,
                ceiling: 620,
            },
            "Requested value 2000 exceeds Service Quota ceiling of 620".to_string(),
        ),
        (
            "a repeat of the rate the account holds",
            RateRefusal::SameAsProvisioned,
            // The sentence names no category, no rate and no bound, and ends
            // without a full stop.
            "Requested value is the same as the current provisioned limit".to_string(),
        ),
    ];

    for (case, refusal, wording) in rows {
        let message = refusal.message();
        assert_eq!(
            message, wording,
            "case {case:?}: expected {wording:?}, got {message:?}"
        );
    }
}
