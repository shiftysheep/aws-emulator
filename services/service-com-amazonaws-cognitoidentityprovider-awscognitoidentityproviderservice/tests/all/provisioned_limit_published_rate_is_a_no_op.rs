// SPDX-License-Identifier: CC0-1.0

//! Asking `UpdateProvisionedLimit` for exactly the rate `GetProvisionedLimit`
//! publishes, driven through the router exactly as an SDK drives it (`POST /`
//! with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! > THE RULE: a request whose `RequestedLimitValue` equals the rate a read of
//! > the SAME `LimitDefinition` publishes as its `ProvisionedLimitValue` — "the
//! > rate that Amazon Cognito currently enforces for your account" (`LimitType`
//! > in this service's model) — provisions nothing ONCE THE ACCOUNT HAS
//! > PROVISIONED that rate, so it is then refused HTTP 400
//! > `InvalidParameterException` with the one sentence that states that relation,
//! > and the limit a later read publishes is byte for byte the one the earlier
//! > read published. On an account that has provisioned nothing the published rate
//! > is the rate the limit's category includes at no additional cost and the
//! > account holds no rate of its own, so the first such request PROVISIONS that
//! > rate and is stored — leaving the published limit just as unmoved.
//!
//! The rows span what the rule generalises over: WHAT put the limit at the rate
//! it publishes (nothing at all, an adjustment up, and an adjustment up followed
//! by one back down to the included rate), the limit itself (every API category
//! this account holds, whose included rates differ), and the width of the
//! account's range (its own, where the included rate is both bounds at once, and
//! one a granted Service Quotas increase opened). The control in every row is the
//! neighbouring rate inside the range, which MOVES the limit and is stored — so
//! the rule is not satisfied by an operation that refuses everything.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit and the granted Service Quotas increase — is the one
//! `provisioned_limit_reapply.rs` already builds for these operations, and the
//! refusal sentence is the one `provisioned_limits.rs` words, both reached
//! through the test crate root rather than copied.

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, assert_stored, granted_increase, rate_in_force, read_back, rendered,
    router_and_engine, GRANTED_INCREASE,
};

/// What brought the limit to the rate the row sends back.
#[derive(Debug, Clone, Copy)]
enum Standing {
    /// Nothing: the account has made no call for this limit at all.
    Untouched,
    /// One adjustment, to a rate above the one the category includes.
    Raised,
    /// Two adjustments: up, and then back down to the rate the category
    /// includes, so the limit publishes what an untouched one publishes.
    RaisedThenReleased,
}

#[tokio::test]
async fn the_rate_a_read_publishes_is_refused_and_leaves_the_limit_exactly_as_it_published_it() {
    for standing in [
        Standing::Untouched,
        Standing::Raised,
        Standing::RaisedThenReleased,
    ] {
        for category in cognito_idp::state::API_CATEGORIES {
            // One account per row, freshly mounted, so the row's standing is the
            // whole history of the limit. A granted Service Quotas increase is
            // the only thing that opens the account's range above the rate a
            // category includes, so it is what lets a row adjust the limit at all
            // and what gives every row a neighbouring rate for its control.
            let (router, engine) = router_and_engine();
            let case = format!("{} {standing:?}", category.name);
            let ceiling =
                granted_increase(&engine, category, category.free_rate + GRANTED_INCREASE);
            let raised = (category.free_rate + ceiling) / 2;

            match standing {
                Standing::Untouched => {}
                Standing::Raised => {
                    assert_stored(&router, &format!("{case} (raised)"), category, raised).await;
                }
                Standing::RaisedThenReleased => {
                    assert_stored(&router, &format!("{case} (raised)"), category, raised).await;
                    assert_stored(
                        &router,
                        &format!("{case} (released)"),
                        category,
                        category.free_rate,
                    )
                    .await;
                }
            }

            // The read a caller reconciling its configuration takes the value
            // from, and the request built out of that very value. An account that
            // has provisioned that rate is refused it; one that has provisioned
            // nothing provisions it with this very request.
            let published = read_back(&router, &case, category.name).await;
            let in_force = rate_in_force(&case, &published);
            match standing {
                Standing::Untouched => {
                    assert_stored(
                        &router,
                        &format!("{case} (the published rate {in_force} sent back)"),
                        category,
                        in_force,
                    )
                    .await;
                }
                Standing::Raised | Standing::RaisedThenReleased => {
                    assert_refused_as_no_op(
                        &router,
                        &format!("{case} (the published rate {in_force} sent back)"),
                        category,
                        in_force,
                        &published,
                    )
                    .await;
                }
            }

            // The limit is exactly what the earlier read published, member for
            // member: neither answer moved the rate in force.
            let after = read_back(&router, &format!("{case} (afterwards)"), category.name).await;
            assert_eq!(
                after, published,
                "case {case:?}: the refusal must leave the limit publishing {published}, got \
                 {after}"
            );

            // The control: the neighbouring rate inside the account's range is an
            // adjustment, so it is stored — and from then on IT is the rate the
            // refusal answers.
            let neighbour = if in_force < ceiling {
                in_force + 1
            } else {
                in_force - 1
            };
            assert_stored(
                &router,
                &format!("{case} (adjusted to {neighbour}, beside the rate in force)"),
                category,
                neighbour,
            )
            .await;
            assert_refused_as_no_op(
                &router,
                &format!("{case} (the adjusted rate {neighbour} sent back)"),
                category,
                neighbour,
                &rendered(category, neighbour),
            )
            .await;
        }
    }
}

#[tokio::test]
async fn an_account_with_no_headroom_can_provision_that_one_rate_once() {
    // The narrowest account there is: no Service Quotas increase has been
    // granted, so the account's ceiling for the limit IS the rate its category
    // includes — the one rate the range holds, and the rate the limit already
    // publishes. The first request inside the range therefore provisions that
    // rate, and every request after it asks for the rate the account now holds
    // and is refused, which is the state the recorded account was in.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, _engine) = router_and_engine();
        let case = format!("{} on an account with no increase granted", category.name);

        let published = read_back(&router, &case, category.name).await;
        let in_force = rate_in_force(&case, &published);
        assert_eq!(
            in_force, category.free_rate,
            "case {case:?}: such a limit publishes the rate its category includes, got {published}"
        );
        assert_stored(
            &router,
            &format!("{case} (the first request)"),
            category,
            in_force,
        )
        .await;
        for attempt in ["the request after it", "the request after that"] {
            assert_refused_as_no_op(
                &router,
                &format!("{case} ({attempt})"),
                category,
                in_force,
                &published,
            )
            .await;
        }
    }
}
