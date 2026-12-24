// SPDX-License-Identifier: CC0-1.0

//! WHAT an account holds for a limit before it adjusts anything, and what its
//! FIRST request for that limit answers, driven through the router exactly as an
//! SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category. The value must be between the default limit and your
//! account-level maximum limit in Service Quotas" (this service's model), and the
//! rate a request is measured against is the rate the ACCOUNT has PROVISIONED.
//! A limit nothing has adjusted is enforced at the rate its category
//! includes, which `LimitType` reports both as "the default (free) limit value …
//! the rate included at no additional cost" and as "the rate that Amazon Cognito
//! currently enforces for your account" (this service's model) — but the account
//! holds no rate of its OWN for it, so its first request for the rate a read
//! publishes is the first provisioning of that limit and is STORED, and every
//! request for that rate after it provisions nothing and is REFUSED, with the
//! limit publishing exactly what it published before.
//! That holds for EVERY category: no limit of this service is one whose first
//! request for the published rate is refused.
//!
//! What this suite adds to the ones beside it is that it drives the FIRST request
//! of a fresh account for every API category this account holds, each from its
//! own mounted emulator, with the catalogue of categories written out here rather
//! than read off the service so the rows assert the rule instead of restating the
//! code. The control, which keeps the rule from being satisfied by storing
//! everything, is the repeat each row is refused, plus the sibling suites' bound
//! refusals.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit and the granted increase — is the one
//! `provisioned_limit_reapply.rs` already builds for these operations, reached
//! through the test crate root rather than copied.

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, assert_stored, granted_increase, rate_in_force, read_back, rendered,
    router_and_engine, unprovisioned, GRANTED_INCREASE,
};

/// The API categories this account holds a request-rate limit for, written out
/// here rather than read off the service so that the rows assert the rule
/// instead of restating the code. The catalogue they are checked against is
/// `cognito_idp::state::API_CATEGORIES`, whose drift from a second copy
/// `provisioned_limits.rs` detects; the two the model's prose names
/// (`UserAuthentication`, `UserFederation`, `UserCreation`) are among them, and
/// so are the categories it does not name.
const CATEGORIES: &[&str] = &[
    "UserAuthentication",
    "UserFederation",
    "UserCreation",
    "UserRead",
    "UserUpdate",
    "UserAccountRecovery",
    "UserResourceRead",
];

/// The catalogue entry for `name`, which every reader of a limit renders it
/// from.
fn category(name: &str) -> &'static cognito_idp::state::ApiCategory {
    cognito_idp::state::API_CATEGORIES
        .iter()
        .find(|candidate| candidate.name == name)
        .unwrap_or_else(|| panic!("case {name:?}: the service must publish this limit"))
}

#[tokio::test]
async fn the_first_request_for_the_published_rate_is_stored_for_every_limit() {
    for name in CATEGORIES {
        // One account per row, each freshly mounted, so the request really is
        // this account's first for the limit.
        let (router, _engine) = router_and_engine();
        let category = category(name);
        let case = format!("{name} asked for the rate it publishes as its first request");
        // The read: the limit publishes the rate its category includes, as the
        // rate included at no additional cost and as the rate in force.
        let published = read_back(&router, &case, name).await;
        assert_eq!(
            published,
            unprovisioned(category),
            "case {case:?}: a limit no adjustment has moved publishes the rate its category \
             includes, got {published}"
        );
        let current = rate_in_force(&case, &published);

        // The account holds no rate of its own for the limit, so its FIRST request
        // for that rate provisions it and is stored; from then on the account holds
        // exactly that rate, so every request for it provisions nothing and is
        // refused, leaving the limit standing exactly where the read found it, with
        // every member it published before.
        assert_stored(&router, &format!("{case} (asked for first)"), category, current).await;
        for attempt in ["asked for again", "asked for once more"] {
            assert_refused_as_no_op(
                &router,
                &format!("{case} ({attempt})"),
                category,
                current,
                &published,
            )
            .await;
        }

        let after = read_back(&router, &format!("{case} (afterwards)"), name).await;
        assert_eq!(
            after, published,
            "case {case:?}: the limit must stand at {current}, got {after}"
        );
    }
}

#[tokio::test]
async fn every_limit_takes_an_adjustment_to_a_rate_it_has_not_provisioned() {
    // The other half of the rule: a rate of the range the account has NOT
    // provisioned moves the limit, and is stored, read back and then refused when it
    // is repeated. A granted Service Quotas increase — the only thing that moves
    // the account's ceiling — is what opens a range holding such a rate.
    for name in CATEGORIES {
        let (router, engine) = router_and_engine();
        let category = category(name);
        let ceiling = granted_increase(&engine, category, category.free_rate + GRANTED_INCREASE);
        let requested = (category.free_rate + ceiling) / 2;
        let case = format!("{name} adjusted to {requested} (ceiling {ceiling})");

        assert_stored(&router, &case, category, requested).await;
        assert_refused_as_no_op(
            &router,
            &format!("{case}, repeated"),
            category,
            requested,
            &rendered(category, requested),
        )
        .await;
    }
}
