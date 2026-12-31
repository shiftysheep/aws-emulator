// SPDX-License-Identifier: CC0-1.0

//! WHAT `UpdateProvisionedLimit` answers a request built from the value a read
//! PUBLISHED, driven through the router exactly as an SDK drives it (`POST /`
//! with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category. The value must be between the default limit and your
//! account-level maximum limit in Service Quotas" (this service's model), so a
//! request whose `RequestedLimitValue` equals the rate `GetProvisionedLimit`
//! publishes as the limit's `ProvisionedLimitValue` — "the rate that Amazon
//! Cognito currently enforces for your account" (`LimitType` in the same model) —
//! is refused `InvalidParameterException` ONCE THE ACCOUNT HAS PROVISIONED that
//! rate, because the request then provisions nothing; the limit keeps publishing
//! exactly what it published before the refusal. While the account has provisioned
//! nothing for the limit it holds no rate of its own, so the first such request
//! provisions the published rate and is stored.
//!
//! What this suite adds to the ones beside it is that the answer FOLLOWS the
//! published value: every row reads the limit over the wire and sends that very
//! value back rather than naming an integer of its own, so a gate decided on a
//! rate the service does not publish, or one that keeps refusing a rate an
//! adjustment has since moved, answers these rows differently.
//!
//! The rows span what the rule generalises over: the limit (every API category
//! this account holds, whose published rates differ), where the published rate
//! came from (the rate the category includes, on an account that has adjusted
//! nothing, and each of three rates a later adjustment put in force), and how
//! many times the published value is sent back. The control, which keeps the rule
//! from being satisfied by refusing everything, is in every row: a rate the limit
//! does not stand at is stored and read back.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit and the granted Service Quotas increase — is the one
//! `provisioned_limit_reapply.rs` already builds for these operations, reached
//! through the test crate root rather than copied.

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, assert_stored, granted_increase, rate_in_force, read_back, rendered,
    router_and_engine, unprovisioned, GRANTED_INCREASE,
};

/// How many times the published value is sent back: more than once, so the
/// refusal is asserted beyond the first attempt — none of which moves the limit,
/// so the state the next attempt is decided against is the same one.
const ATTEMPTS: usize = 3;

#[tokio::test]
async fn the_published_rate_is_stored_once_on_an_account_that_has_adjusted_nothing() {
    // The flow of a reconciler, a console apply or an IaC convergence loop that
    // has made no call of its own yet: read the limit, then ask for exactly the
    // rate the read published. The account holds no rate of its own for the limit,
    // so the FIRST such request provisions the rate the category includes and is
    // stored — the limit publishing exactly what it published before — while every
    // request after it provisions nothing and is refused, as often as it is sent.
    // One account per row, each freshly mounted.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, _engine) = router_and_engine();
        let case = format!("{} on an account no write has touched", category.name);

        let published = read_back(&router, &case, category.name).await;
        assert_eq!(
            published,
            unprovisioned(category),
            "case {case:?}: a limit nothing has adjusted publishes the rate the category \
             includes, got {published}"
        );
        let in_force = rate_in_force(&case, &published);

        assert_stored(&router, &format!("{case} (apply 1 of {ATTEMPTS})"), category, in_force)
            .await;
        for attempt in 2..=ATTEMPTS {
            assert_refused_as_no_op(
                &router,
                &format!("{case} (apply {attempt} of {ATTEMPTS})"),
                category,
                in_force,
                &published,
            )
            .await;
        }
    }
}

#[tokio::test]
async fn the_gate_follows_the_published_rate_as_adjustments_move_it() {
    // The same rule measured against every rate the published value can take:
    // each step reads the limit, is refused the rate the read published — which the
    // account has provisioned by then — and then moves the limit to the next rate,
    // which the step after it sends back instead. The rate a step moves the limit to
    // is the control: it is inside the account's range and the account has not
    // provisioned it, so it is stored with the whole limit at that rate, which is what
    // keeps the refusals above about the published value rather than about one fixed
    // rate.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, engine) = router_and_engine();
        // A granted Service Quotas increase is the only thing that opens room
        // above the rate the category includes, so it is what gives these rows
        // a rate to move the limit to.
        let ceiling = granted_increase(&engine, category, category.free_rate + GRANTED_INCREASE);

        // The account holds no rate of its own for this limit yet, and the limit
        // stands at the rate its category includes
        // (`the_published_rate_is_stored_once_on_an_account_that_has_adjusted_nothing`
        // is that leg's own row). Each step below reads the limit, is refused the
        // rate the read published, and then moves the limit on — so the account's
        // first apply of the published rate is made here before the steps run,
        // which provisions that rate without moving the limit.
        let first = format!("{} standing at its published rate", category.name);
        let published = read_back(&router, &first, category.name).await;
        let included = rate_in_force(&first, &published);
        assert_eq!(
            included, category.free_rate,
            "case {first:?}: a limit nothing has adjusted stands at the rate it includes, got \
             {included}"
        );
        assert_stored(
            &router,
            &format!("{first} (the account's first apply of it)"),
            category,
            included,
        )
        .await;

        // Where each step moves the limit after sending the published rate back:
        // one step above the rate the category includes, the midpoint of the
        // account's range, the account's ceiling, and back down to the included
        // rate.
        let moves = [
            ("one step above the included rate", category.free_rate + 1),
            ("the midpoint of the range", (category.free_rate + ceiling) / 2),
            ("the account's ceiling", ceiling),
            ("back down to the included rate", category.free_rate),
        ];

        for (position, next) in moves {
            let case = format!(
                "{} published, then moved to {next} ({position}, ceiling {ceiling})",
                category.name
            );

            // The rate in force is read off the service rather than tracked
            // here, so the request is built from the very value a client sees.
            let published = read_back(&router, &case, category.name).await;
            let in_force = rate_in_force(&case, &published);
            assert_eq!(
                published,
                rendered(category, in_force),
                "case {case:?}: the read must publish the whole limit at the rate in force, got \
                 {published}"
            );
            assert_refused_as_no_op(
                &router,
                &format!("{case} (the published rate sent back)"),
                category,
                in_force,
                &published,
            )
            .await;
            assert_ne!(
                in_force, next,
                "case {case:?}: the rate this step moves the limit to must not be the one \
                 already in force, got {in_force}"
            );

            // The control: a rate the account has NOT provisioned moves the limit, so
            // it is stored and published afterwards.
            assert_stored(&router, &format!("{case} (the adjustment)"), category, next).await;
        }
    }
}
