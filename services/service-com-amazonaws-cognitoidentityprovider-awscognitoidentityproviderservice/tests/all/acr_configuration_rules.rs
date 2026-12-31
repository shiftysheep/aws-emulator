// SPDX-License-Identifier: CC0-1.0

//! The authentication context class reference (ACR) configuration of a user pool:
//! which configurations a pool may be written with, and what the pool then
//! REPORTS — over the wire (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! Three rules, all about the same member:
//!
//! * one NAME names one level. "The name must be unique across all levels in the
//!   user pool, including default names"
//!   (`smithy_query(query="shape",shape="AcrLevelConfigType")`), so a pool write
//!   whose stored configuration would carry one name twice — including a level
//!   named with the name another level holds by DEFAULT — is refused 400
//!   `InvalidParameterException` with [`DUPLICATE_VALUES`], and nothing is
//!   written;
//! * naming the levels is a FEATURE PLAN feature. A write that names a level
//!   anything other than that level's own default name asks for step-up
//!   authentication, which the cheapest plan does not serve: configuring it on a
//!   pool already on that plan is refused `FeatureUnavailableInTierException`,
//!   and MOVING a pool to that plan while naming the levels is refused
//!   `TierChangeNotAllowedException` — the refusal of the plan change it
//!   attempted — both with the sentence that names the feature to disable, and
//!   the pool keeps its plan and its names;
//! * the level a sign-in MET is reported in the `acr` claim of the tokens that
//!   sign-in mints: "Amazon Cognito reports the name of the level that a user
//!   meets in the `acr` token claim"
//!   (`smithy_query(query="shape",shape="AcrConfigurationType")`), so a pool that
//!   renamed the level a password sign-in meets has that name reach the access
//!   token.
//!
//! The rows span what each rule generalises over, so no row is the rule: WHICH
//! levels collide and whether the name they collide on is a custom one or a
//! level's own default, the OPERATION the configuration arrives through (the
//! pool's create and its update), the PLAN the write names, and the TOKEN the
//! claim is read off.
//!
//! Which configurations carry a duplicate at all, and which ones name the levels
//! beyond their defaults, are the pure rules of `src/state/acr_levels.rs`.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_wire::{call, error_code, ok, router, REFUSED};
use crate::group_role_claims::claims_of;

/// The sentence a configuration carrying one name on two levels is refused with.
const DUPLICATE_VALUES: &str = "AcrConfiguration values must be unique across all levels.";

/// The feature a tier refusal names for a pool that names its own ACR levels.
const STEP_UP_FEATURE: &str = "Step-Up Authentication";

/// The feature a tier refusal names for a pool whose sign-in policy admits a
/// first factor other than the password.
const PASSWORDLESS_FEATURE: &str = "Passwordless Sign-In";

/// The cheapest feature plan, which serves neither of those features.
const LITE: &str = "LITE";

/// The plan a pool that names no plan is created on, which serves both.
const ESSENTIALS: &str = "ESSENTIALS";

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The sentence a write asking for `feature` on `tier` is refused with.
fn features_need_disabling(tier: &str, feature: &str) -> String {
    format!("The following features need to be disabled for the {tier} pricing tier configured: {feature}")
}

/// The `AcrConfiguration` member naming `overrides`, keyed as `AcrLevelKeyType`
/// spells the levels (`^Level[1-4]$`).
fn configuration(overrides: &[(&str, &str)]) -> Value {
    let mut levels = Map::new();
    for (level, name) in overrides {
        levels.insert((*level).to_string(), json!({ "AcrValue": name }));
    }
    Value::Object(levels)
}

/// How many pools this store holds.
async fn pool_count(router: &MultiServiceRouter) -> usize {
    let listed = ok(router, "ListUserPools", &json!({ "MaxResults": 60 })).await;
    listed["UserPools"].as_array().map_or(0, Vec::len)
}

/// The `AcrConfiguration` `user_pool_id` reports.
async fn reported_configuration(router: &MultiServiceRouter, user_pool_id: &str) -> Value {
    let described = ok(
        router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    described["UserPool"]["AcrConfiguration"].clone()
}

#[tokio::test]
async fn one_acr_name_names_one_level_whichever_write_carries_it() {
    let router = router();

    // The rows differ along which levels collide and what they collide on: a
    // level named with the FIRST level's default, with the LAST level's default,
    // two levels named the same, and a level named with its OWN default (which
    // collides with nothing).
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a level named with another level's default name",
            configuration(&[("Level2", "urn:cognito:loa:1")]),
            false,
        ),
        (
            "the last level named with the first level's default name",
            configuration(&[("Level4", "urn:cognito:loa:1")]),
            false,
        ),
        (
            "two levels named the same",
            configuration(&[
                ("Level1", "urn:example:acr:same"),
                ("Level3", "urn:example:acr:same"),
            ]),
            false,
        ),
        (
            "a level named with its own default name",
            configuration(&[("Level2", "urn:cognito:loa:2")]),
            true,
        ),
        (
            "a level named something no other level holds",
            configuration(&[("Level2", "urn:example:acr:two")]),
            true,
        ),
        (
            "every level named something of its own",
            configuration(&[
                ("Level1", "urn:example:acr:1"),
                ("Level2", "urn:example:acr:2"),
                ("Level3", "urn:example:acr:3"),
                ("Level4", "urn:example:acr:4"),
            ]),
            true,
        ),
    ];

    for (index, (case, requested, admitted)) in rows.into_iter().enumerate() {
        // The CREATE carries it.
        let before = pool_count(&router).await;
        let answered = call(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": format!("acr-unique-{index}"),
                "AcrConfiguration": requested.clone(),
            }),
        )
        .await;
        if admitted {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: a configuration no level collides in is served, got {} with {}",
                answered.status, answered.payload
            );
        } else {
            assert_eq!(
                (
                    answered.status,
                    error_code(&answered.payload),
                    error_message(&answered.payload)
                ),
                (REFUSED, "InvalidParameterException", DUPLICATE_VALUES),
                "case {case:?}: expected the uniqueness refusal, got {} with {}",
                answered.status,
                answered.payload
            );
            assert_eq!(
                pool_count(&router).await,
                before,
                "case {case:?}: a refused create must store no pool"
            );
        }

        // The UPDATE carries it, on a pool whose names are its own.
        let held = configuration(&[("Level1", "urn:example:acr:held")]);
        let created = ok(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": format!("acr-unique-update-{index}"),
                "AcrConfiguration": held.clone(),
            }),
        )
        .await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {created}"))
            .to_string();
        let standing = reported_configuration(&router, &user_pool_id).await;
        let answered = call(
            &router,
            "UpdateUserPool",
            &json!({ "UserPoolId": &user_pool_id, "AcrConfiguration": requested.clone() }),
        )
        .await;
        if admitted {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: the update must be served, got {} with {}",
                answered.status, answered.payload
            );
            assert_ne!(
                reported_configuration(&router, &user_pool_id).await,
                standing,
                "case {case:?}: the served update must replace the pool's names"
            );
        } else {
            assert_eq!(
                (
                    answered.status,
                    error_code(&answered.payload),
                    error_message(&answered.payload)
                ),
                (REFUSED, "InvalidParameterException", DUPLICATE_VALUES),
                "case {case:?}: expected the uniqueness refusal, got {} with {}",
                answered.status,
                answered.payload
            );
            assert_eq!(
                reported_configuration(&router, &user_pool_id).await,
                standing,
                "case {case:?}: a refused update must leave the pool's names standing"
            );
        }
    }
}

#[tokio::test]
async fn naming_the_acr_levels_needs_the_feature_plan_that_serves_step_up_authentication() {
    let router = router();
    let named = configuration(&[("Level1", "urn:example:acr:lowest")]);
    let step_up = features_need_disabling(LITE, STEP_UP_FEATURE);

    // A pool on the plan that does NOT serve the feature, created without it.
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "acr-tier-lite-pool", "UserPoolTier": LITE }),
    )
    .await;
    let lite_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let defaults = reported_configuration(&router, &lite_pool_id).await;

    // Naming the levels ON that pool is refused as the feature its plan does not
    // serve, and the pool keeps the names it had.
    let answered = call(
        &router,
        "UpdateUserPool",
        &json!({ "UserPoolId": &lite_pool_id, "AcrConfiguration": named.clone() }),
    )
    .await;
    assert_eq!(
        (
            answered.status,
            error_code(&answered.payload),
            error_message(&answered.payload)
        ),
        (
            REFUSED,
            "FeatureUnavailableInTierException",
            step_up.as_str()
        ),
        "case \"ACR names on a pool already on the cheapest plan\": expected the tier refusal, \
         got {} with {}",
        answered.status,
        answered.payload
    );
    assert_eq!(
        reported_configuration(&router, &lite_pool_id).await,
        defaults,
        "case \"a refused update\": the pool must keep its ACR names"
    );

    // A CREATE that configures the two together is refused the same way, and no
    // plan of a pool is changed by it.
    let answered = call(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "acr-tier-lite",
            "UserPoolTier": LITE,
            "AcrConfiguration": named.clone(),
        }),
    )
    .await;
    assert_eq!(
        (
            answered.status,
            error_code(&answered.payload),
            error_message(&answered.payload)
        ),
        (
            REFUSED,
            "FeatureUnavailableInTierException",
            step_up.as_str()
        ),
        "case \"a create carrying the cheapest plan and ACR names\": expected the tier refusal, \
         got {} with {}",
        answered.status,
        answered.payload
    );

    // A pool on the plan that serves the feature takes the configuration.
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "acr-tier-essentials",
            "UserPoolTier": ESSENTIALS,
            "AcrConfiguration": named.clone(),
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let standing = reported_configuration(&router, &user_pool_id).await;

    // MOVING that pool to the plan that does not serve the feature is refused as
    // the plan change it attempted — "this exception is thrown when you've
    // attempted to change your feature plan but the operation isn't permitted"
    // (`smithy_query(query="operation",operation="UpdateUserPool")`) — carrying
    // the same sentence, and the pool keeps its plan and its names.
    let answered = call(
        &router,
        "UpdateUserPool",
        &json!({
            "UserPoolId": &user_pool_id,
            "UserPoolTier": LITE,
            "AcrConfiguration": named.clone(),
        }),
    )
    .await;
    assert_eq!(
        (
            answered.status,
            error_code(&answered.payload),
            error_message(&answered.payload)
        ),
        (REFUSED, "TierChangeNotAllowedException", step_up.as_str()),
        "case \"a move to the cheapest plan carrying ACR names\": expected the plan-change \
         refusal, got {} with {}",
        answered.status,
        answered.payload
    );
    let described = ok(
        &router,
        "DescribeUserPool",
        &json!({ "UserPoolId": &user_pool_id }),
    )
    .await;
    assert_eq!(
        described["UserPool"]["UserPoolTier"],
        json!(ESSENTIALS),
        "case \"a refused plan change\": the pool must keep its plan, got {described}"
    );
    assert_eq!(
        described["UserPool"]["AcrConfiguration"], standing,
        "case \"a refused plan change\": the pool must keep its ACR names, got {described}"
    );

    // The same configuration on the plan that serves it is served, and so is a
    // move to the cheapest plan that names no level at all: what the gate reads
    // is what the configuration asks for.
    let answered = call(
        &router,
        "UpdateUserPool",
        &json!({
            "UserPoolId": &user_pool_id,
            "UserPoolTier": ESSENTIALS,
            "AcrConfiguration": named,
        }),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case \"the same configuration on the plan that serves it\": must be served, got {} with \
         {}",
        answered.status, answered.payload
    );
    let answered = call(
        &router,
        "UpdateUserPool",
        &json!({ "UserPoolId": &user_pool_id, "UserPoolTier": LITE }),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case \"a move to the cheapest plan naming no level\": must be served, got {} with {}",
        answered.status, answered.payload
    );
}

/// RULE (the sibling half of the plan boundary): a pool whose `SignInPolicy`
/// admits a first authentication factor other than the password asks for
/// PASSWORDLESS sign-in, so a tier refusal names that feature rather than the
/// app client's choice-based flow — and WHICH refusal it is follows what the
/// request asked for: a write that configures the feature is refused
/// `FeatureUnavailableInTierException`, while a request that only asks to CHANGE
/// THE PLAN of a pool whose own configuration asks for the feature is refused
/// `TierChangeNotAllowedException`, which "is thrown when you've attempted to
/// change your feature plan but the operation isn't permitted"
/// (`smithy_query(query="operation",operation="UpdateUserPool")`), carrying the
/// same sentence. The factors and the plans that serve them are spanned by the
/// `pool_plan_and_csv_header` and `app_client_and_pool_configuration` tables.
#[tokio::test]
async fn a_passwordless_first_factor_on_the_cheapest_plan_names_that_feature() {
    let router = router();
    let passwordless = json!({
        "SignInPolicy": { "AllowedFirstAuthFactors": ["PASSWORD", "EMAIL_OTP"] },
    });
    let expected = features_need_disabling(LITE, PASSWORDLESS_FEATURE);

    // The write that CONFIGURES the feature on a plan that does not serve it.
    let answered = call(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "passwordless-lite",
            "UserPoolTier": LITE,
            "Policies": passwordless.clone(),
        }),
    )
    .await;
    assert_eq!(
        (
            answered.status,
            error_code(&answered.payload),
            error_message(&answered.payload)
        ),
        (
            REFUSED,
            "FeatureUnavailableInTierException",
            expected.as_str()
        ),
        "case \"a create carrying the plan and the factor together\": expected the tier refusal \
         naming the passwordless feature, got {} with {}",
        answered.status,
        answered.payload
    );

    // The request that only asks to change the PLAN of a pool whose own policy
    // asks for the feature: the pool keeps its plan and its policy.
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "passwordless-downgrade",
            "UserPoolTier": ESSENTIALS,
            "Policies": passwordless,
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let answered = call(
        &router,
        "UpdateUserPool",
        &json!({ "UserPoolId": &user_pool_id, "UserPoolTier": LITE }),
    )
    .await;
    assert_eq!(
        (
            answered.status,
            error_code(&answered.payload),
            error_message(&answered.payload)
        ),
        (
            REFUSED,
            "TierChangeNotAllowedException",
            expected.as_str()
        ),
        "case \"a downgrade of a pool that allows a passwordless factor\": expected the plan-change \
         refusal, got {} with {}",
        answered.status,
        answered.payload
    );
    let described = ok(
        &router,
        "DescribeUserPool",
        &json!({ "UserPoolId": &user_pool_id }),
    )
    .await;
    assert_eq!(
        described["UserPool"]["UserPoolTier"],
        json!(ESSENTIALS),
        "case \"a refused downgrade\": the pool must keep its plan, got {described}"
    );
    assert_eq!(
        described["UserPool"]["Policies"]["SignInPolicy"]["AllowedFirstAuthFactors"],
        json!(["PASSWORD", "EMAIL_OTP"]),
        "case \"a refused downgrade\": the pool must keep its policy, got {described}"
    );
}

#[tokio::test]
async fn the_level_a_password_sign_in_meets_reaches_the_acr_claim_of_its_tokens() {
    let router = router();

    // The rows differ along whether the pool renamed the level a single-factor
    // sign-in meets, and along the name it renamed it to.
    let rows = [
        ("the service's own default name", None, "urn:cognito:loa:1"),
        (
            "a custom name of the pool's",
            Some("urn:example:assurance:password-only"),
            "urn:example:assurance:password-only",
        ),
    ];

    for (index, (case, renamed, expected)) in rows.into_iter().enumerate() {
        let mut body = json!({ "PoolName": format!("acr-claim-{index}") });
        if let Some(renamed) = renamed {
            body["AcrConfiguration"] = configuration(&[("Level1", renamed)]);
        }
        let created = ok(&router, "CreateUserPool", &body).await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {created}"))
            .to_string();
        let client = ok(
            &router,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": &user_pool_id,
                "ClientName": "acr-claim-client",
                "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH"],
            }),
        )
        .await;
        let client_id = client["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted client id, got {client}"))
            .to_string();
        ok(
            &router,
            "AdminCreateUser",
            &json!({ "UserPoolId": &user_pool_id, "Username": "ada" }),
        )
        .await;
        ok(
            &router,
            "AdminSetUserPassword",
            &json!({
                "UserPoolId": &user_pool_id,
                "Username": "ada",
                "Password": "Str0ng-Passw0rd!",
                "Permanent": true,
            }),
        )
        .await;
        let signed_in = ok(
            &router,
            "InitiateAuth",
            &json!({
                "ClientId": &client_id,
                "AuthFlow": "USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": "ada", "PASSWORD": "Str0ng-Passw0rd!" },
            }),
        )
        .await;
        let result = &signed_in["AuthenticationResult"];

        // Both tokens of the sign-in report the level it met, under the name the
        // pool reports that level by.
        for token_member in ["AccessToken", "IdToken"] {
            let token = result[token_member].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: the sign-in mints an {token_member}, got {result}")
            });
            let claims = claims_of(token);
            assert_eq!(
                claims.get("acr").and_then(Value::as_str),
                Some(expected),
                "case {case:?}: expected the {token_member} to report {expected:?} as its acr \
                 claim, got {claims}"
            );
        }
    }
}
