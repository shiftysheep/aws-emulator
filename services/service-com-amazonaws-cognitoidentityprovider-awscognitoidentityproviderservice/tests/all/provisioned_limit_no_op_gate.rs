// SPDX-License-Identifier: CC0-1.0

//! What `UpdateProvisionedLimit` does with a request for the rate a limit
//! ALREADY STANDS AT, driven through the router exactly as an SDK drives it
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category. The value must be between the default limit and your
//! account-level maximum limit in Service Quotas" (this service's model), so a
//! request is refused as a no-op exactly when it asks for the rate the ACCOUNT
//! HAS ALREADY PROVISIONED for the limit — provisioning it again provisions
//! nothing — and every other rate of the range is stored with the limit
//! left reporting what it asked for, the included rate on a limit the account has
//! provisioned nothing for among them.
//!
//! The suite asserts that as a MATRIX, so the whole range of the rule is pinned
//! in one place: the rows are every state the limit can be in before the write
//! (nothing provisioned, and each position of the range above its floor
//! provisioned) crossed with every rate the write can ask for (each position of
//! the range), over every API category this account holds — whose included rates
//! differ. A cell whose requested rate is the rate the account has provisioned is
//! refused and moves nothing; every other cell is stored, answers the limit at
//! the rate it asked for and is read back.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit, the granted Service Quotas increase and the
//! assertions — is the one `provisioned_limit_reapply.rs` already builds for
//! these operations, reached through the test crate root rather than copied.

use serde_json::Value;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, assert_stored, granted_increase, read_back, rendered,
    router_and_engine, unprovisioned, GRANTED_INCREASE,
};

/// What this account has put in force for a limit before the write runs.
#[derive(Debug, Clone, Copy)]
enum Standing {
    /// Nothing: the account has not adjusted this limit at all, so the limit is
    /// enforced at — and reports — the category's default rate, which the
    /// account never asked for.
    Unadjusted,
    /// A rate this account provisioned, which the limit now reports in force.
    Provisioned(i32),
}

impl Standing {
    /// The limit a read reports in this state: the rate the account provisioned
    /// where it set one, and the rate the category includes where it set none.
    fn reported(self, category: &cognito_idp::state::ApiCategory) -> Value {
        match self {
            Self::Unadjusted => unprovisioned(category),
            Self::Provisioned(rate) => rendered(category, rate),
        }
    }

    /// The rate a row WRITES to bring the limit into this state, if any: an
    /// unadjusted limit is the state every account starts in, so no write
    /// brings it about.
    fn written(self) -> Option<i32> {
        match self {
            Self::Unadjusted => None,
            Self::Provisioned(rate) => Some(rate),
        }
    }

    /// The rate the ACCOUNT HOLDS as provisioned in this state — the rate an
    /// adjustment is measured against — and `None` where the account has
    /// provisioned nothing at all: such a limit holds no rate of the account's,
    /// however it is enforced, so the first adjustment of it provisions one
    /// wherever in the range it sits.
    fn provisioned_rate(self) -> Option<i32> {
        match self {
            Self::Unadjusted => None,
            Self::Provisioned(rate) => Some(rate),
        }
    }
}

/// The positions of the account's range for a limit whose default rate is
/// `default_rate` and whose ceiling is `ceiling`, each named by the position it
/// occupies: the two bounds, one step inside the floor and the midpoint.
fn positions(default_rate: i32, ceiling: i32) -> Vec<(&'static str, i32)> {
    vec![
        ("the floor of the range (the default rate)", default_rate),
        ("one step above the floor", default_rate + 1),
        ("the midpoint of the range", (default_rate + ceiling) / 2),
        ("the account's ceiling", ceiling),
    ]
}

#[tokio::test]
async fn a_request_is_refused_exactly_when_it_asks_for_the_rate_the_limit_stands_at() {
    for category in cognito_idp::state::API_CATEGORIES {
        // The account's range is opened by a granted Service Quotas increase —
        // the only thing that moves that ceiling — so that positions strictly
        // inside the range exist for every limit.
        let ceiling = category.free_rate + GRANTED_INCREASE;
        let range = positions(category.free_rate, ceiling);

        let mut standings = vec![Standing::Unadjusted];
        // Every position of the range ABOVE its floor is a rate this account can
        // provision and that MOVES the limit, so every one of them is a standing
        // a row measures the write against. The floor is the rate a fresh limit
        // already stands at — that state is `Unadjusted` itself.
        standings.extend(
            range
                .iter()
                .filter(|(_, rate)| *rate != category.free_rate)
                .map(|(_, rate)| Standing::Provisioned(*rate)),
        );

        for standing in standings {
            for (position, requested) in &range {
                let (router, engine) = router_and_engine();
                let granted = granted_increase(&engine, category, ceiling);
                assert_eq!(
                    granted, ceiling,
                    "case {:?}: the granted increase must be the ceiling in force, got {granted}",
                    category.name
                );

                let case = format!(
                    "{} standing at {standing:?} asked for {requested} ({position}, ceiling \
                     {ceiling})",
                    category.name
                );

                // Bring the limit into the state this row measures the write
                // against: the account provisions that rate over the wire, so
                // the state the write sees is one this API really produced.
                if let Some(rate) = standing.written() {
                    assert_stored(&router, &format!("{case} (standing set up)"), category, rate)
                        .await;
                }

                let standing_reports = standing.reported(category);
                let reported = read_back(&router, &case, category.name).await;
                assert_eq!(
                    reported, standing_reports,
                    "case {case:?}: the limit before the write must report \
                     {standing_reports}, got {reported}"
                );

                // The rule itself: a request is refused exactly when it asks
                // for the rate the account HAS ALREADY PROVISIONED; every other
                // rate of the range is stored and answered as the limit at that
                // rate, the included rate on an unadjusted limit included.
                if standing.provisioned_rate() == Some(*requested) {
                    assert_refused_as_no_op(
                        &router,
                        &format!("{case} (asks for the rate the limit stands at)"),
                        category,
                        *requested,
                        &standing_reports,
                    )
                    .await;
                } else {
                    assert_stored(
                        &router,
                        &format!("{case} (an adjustment of the rate in force)"),
                        category,
                        *requested,
                    )
                    .await;
                }
            }
        }
    }
}

#[tokio::test]
async fn reading_the_limit_never_moves_the_rate_it_reports() {
    // A read does not move the limit: reading it — any number of times — leaves
    // the rate it publishes exactly where it was, so the first write of that rate
    // provisions it after the reads just as it would have before them, and the
    // repeat of it is refused.
    const READS: usize = 3;

    for category in cognito_idp::state::API_CATEGORIES {
        let (router, engine) = router_and_engine();
        let case = format!("{} read {READS} times before the write", category.name);
        // A granted increase opens the range, so there is a rate above the one
        // in force for the row below.
        granted_increase(&engine, category, category.free_rate + GRANTED_INCREASE);
        // The rows below are about the rate the limit stands at, which on an
        // account that has adjusted nothing is the rate the category includes,
        // as the reads below assert.

        let unadjusted = unprovisioned(category);
        for read in 1..=READS {
            let reported = read_back(&router, &format!("{case} (read {read})"), category.name).await;
            assert_eq!(
                reported, unadjusted,
                "case {case:?}: read {read} must report the included rate in force, got {reported}"
            );
        }

        // The reads moved nothing, so the limit still stands at the rate its
        // category includes and the account has provisioned none of it: the FIRST
        // write of that rate provisions it and is stored, and the repeat of it is
        // refused.
        assert_stored(
            &router,
            &format!("{case}, the first write of the rate in force"),
            category,
            category.free_rate,
        )
        .await;
        assert_refused_as_no_op(
            &router,
            &format!("{case}, the rate in force written again"),
            category,
            category.free_rate,
            &unadjusted,
        )
        .await;
        assert_stored(
            &router,
            &format!("{case}, one step above the rate in force"),
            category,
            category.free_rate + 1,
        )
        .await;
        // And the rate the write put in force is refused when it is re-applied.
        assert_refused_as_no_op(
            &router,
            &format!("{case}, the raised rate re-applied"),
            category,
            category.free_rate + 1,
            &rendered(category, category.free_rate + 1),
        )
        .await;
    }
}
