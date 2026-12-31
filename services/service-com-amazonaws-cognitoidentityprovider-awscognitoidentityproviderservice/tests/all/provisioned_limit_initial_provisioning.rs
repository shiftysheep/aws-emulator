// SPDX-License-Identifier: CC0-1.0

//! The INITIAL provisioning of an account-level API rate limit — the first
//! adjustment of a limit no adjustment has moved — driven through the router
//! exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category. The value must be between the default limit and your
//! account-level maximum limit in Service Quotas" (this service's model), so what
//! it serves is decided by the account's RANGE and by the rate the limit already
//! STANDS AT: a limit the account has not adjusted is enforced at the
//! rate its category includes because that is the rate Amazon Cognito enforces
//! until the account provisions more — `LimitType.FreeLimitValue` is "the default
//! (free) limit value … the rate included at no additional cost" and
//! `LimitType.ProvisionedLimitValue` "the rate that Amazon Cognito currently
//! enforces for your account" (the same model) — so the FIRST request of an
//! account is stored and published by the next read for every rate inside the
//! range that MOVES the limit, while a request for the rate the read just
//! published provisions nothing and is refused `InvalidParameterException` from
//! that very first request on.
//! The quota refusal — a rate above the account's Service Quotas ceiling,
//! `ServiceQuotaExceededException` — answers whatever the account has adjusted
//! and leaves the rate in force untouched.
//!
//! What this suite adds to the ones beside it is the FIRST request of an
//! account, on a limit nothing has written: the rows span what the rule
//! generalises over — the limit (every API category this account holds, whose
//! included rates differ), where the first rate asked for sits in the account's
//! range (its floor, the rate the limit includes and already stands at, one step
//! above it, the midpoint and the account's ceiling), the width of that range
//! (the account's own, where the included rate is the only rate it holds, and one
//! a granted Service Quotas increase opened), and how far past the ceiling the
//! refused rate reaches. Every expectation is the rule's, read off the service's
//! catalogue of limits rather than any state of the emulator.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit and the granted Service Quotas increase — is the one
//! `provisioned_limit_reapply.rs` already builds for these operations, and the
//! refusal sentences are the ones `provisioned_limits.rs` words, both reached
//! through the test crate root rather than copied.

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::log_delivery_configuration::{error_code, error_message};
use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, assert_stored, granted_increase, provision, rate_in_force, read_back,
    rendered, router_and_engine, unprovisioned, FAR_PAST_ANY_CEILING, GRANTED_INCREASE,
};
use super::provisioned_limits::above_ceiling_message;

#[tokio::test]
async fn the_rate_a_read_publishes_is_stored_by_the_first_request_for_it() {
    // The apply a client makes when it reconciles a category for the first
    // time: read the limit and ask for the rate the read published. The account
    // has provisioned nothing for the limit, so that request provisions the
    // published rate and is stored — leaving the limit publishing what it
    // published before, since the rate in force has not moved — and only the
    // request after it provisions nothing and is refused. One account per row,
    // each freshly mounted, so the request really is this account's first for the
    // limit.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, _engine) = router_and_engine();
        let case = format!("{} asked for its published rate first", category.name);

        let published = read_back(&router, &case, category.name).await;
        assert_eq!(
            published,
            unprovisioned(category),
            "case {case:?}: a limit no adjustment has moved publishes the rate the category \
             includes, got {published}"
        );
        let current = rate_in_force(&case, &published);

        assert_stored(
            &router,
            &format!("{case} (the published rate, asked for first)"),
            category,
            current,
        )
        .await;
        assert_refused_as_no_op(
            &router,
            &format!("{case} (the published rate, asked for again)"),
            category,
            current,
            &published,
        )
        .await;

        // Neither call moved the rate in force, so the whole limit still reads
        // back where it stood.
        let in_force =
            read_back(&router, &format!("{case} (after the refusal)"), category.name).await;
        assert_eq!(
            in_force, published,
            "case {case:?}: the limit must stand at the rate the read published, got {in_force}"
        );
    }
}

#[tokio::test]
async fn the_quota_refusal_answers_an_account_that_has_adjusted_nothing_and_leaves_the_rate_in_force(
) {
    // A rate above the account's Service Quotas ceiling is the quota refusal on
    // a limit nothing has adjusted just as it is on one an adjustment moved —
    // and it stores nothing, so the rate in force is still the one the read
    // reported. The rows differ along how far past the ceiling the request
    // reaches, and the ceiling is the account's own (no increase granted),
    // which is where a client reconciling a category starts.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, _engine) = router_and_engine();
        let case = format!("{} with nothing adjusted", category.name);
        let ceiling = category.free_rate;

        let published = read_back(&router, &case, category.name).await;
        let current = rate_in_force(&case, &published);

        for (reach, requested) in [
            ("the first rate past the ceiling", ceiling + 1),
            ("ten times the ceiling", ceiling * 10),
            ("a rate no account's quota reaches", FAR_PAST_ANY_CEILING),
        ] {
            let case = format!("{case}, asked for {requested} ({reach}, ceiling {ceiling})");
            let (status, payload) = provision(&router, category.name, requested).await;
            assert_eq!(
                (
                    status,
                    error_code(&payload),
                    error_message(&payload).to_string()
                ),
                (
                    400,
                    "ServiceQuotaExceededException",
                    above_ceiling_message(i64::from(requested), i64::from(ceiling))
                ),
                "case {case:?}: a rate past the account's ceiling needs a quota increase, got \
                 {status} with {payload}"
            );
            let unchanged = read_back(&router, &case, category.name).await;
            assert_eq!(
                unchanged, published,
                "case {case:?}: the refusal must leave the rate in force at {current}, got \
                 {unchanged}"
            );
        }
    }
}

#[tokio::test]
async fn the_first_rate_a_limit_is_adjusted_to_is_stored_wherever_in_the_range_it_sits() {
    // The same rule over every position the first request can ask for: each
    // position inside the account's range is stored by that
    // first request, answered as the whole limit, read back, and refused when it
    // is repeated — the floor of the range, the rate the limit includes and is
    // already enforced at, among them, because the account has provisioned no rate
    // for the limit until that request lands.
    // The rows vary the width of the range as well — the account's own, where
    // the included rate is the only rate the range holds, and one a granted
    // Service Quotas increase opened.
    for increase in [0, GRANTED_INCREASE] {
        for category in cognito_idp::state::API_CATEGORIES {
            let ceiling = category.free_rate + increase;
            let mut rows = vec![(
                "the floor of the range (the included rate)",
                category.free_rate,
            )];
            if increase > 0 {
                rows.push(("one step above the floor", category.free_rate + 1));
                rows.push((
                    "the midpoint of the range",
                    (category.free_rate + ceiling) / 2,
                ));
                rows.push(("the account's ceiling", ceiling));
            }

            for (position, requested) in rows {
                // One account per row, so every row's request is a first one.
                let (router, engine) = router_and_engine();
                if increase > 0 {
                    let granted = granted_increase(&engine, category, ceiling);
                    assert_eq!(
                        granted, ceiling,
                        "case {:?}: the granted increase must be the ceiling in force, got \
                         {granted}",
                        category.name
                    );
                }
                let case = format!(
                    "{} first asked for {requested} ({position}, ceiling {ceiling})",
                    category.name
                );

                // The floor is the rate the limit is already enforced at, so the
                // request that provisions it leaves the published limit unmoved —
                // which is exactly what the read below asserts.
                let stored = rendered(category, requested);
                assert_stored(&router, &case, category, requested).await;
                let reported = read_back(&router, &case, category.name).await;
                assert_eq!(
                    reported, stored,
                    "case {case:?}: the read must render the provisioned limit, got {reported}"
                );

                // And now the account holds that rate as provisioned, so asking for
                // it again provisions nothing.
                assert_refused_as_no_op(
                    &router,
                    &format!("{case}, asked for again"),
                    category,
                    requested,
                    &stored,
                )
                .await;
            }
        }
    }
}
