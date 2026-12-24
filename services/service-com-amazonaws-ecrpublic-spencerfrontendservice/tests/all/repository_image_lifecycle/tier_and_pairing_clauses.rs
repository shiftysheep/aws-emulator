// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the two business-rule refusals of the premium-tier operations:
//! the tier a request named, and the member another member's value requires.
//!
//! The rules under test, both of them one rule of this service's refusal envelope — an
//! `InvalidParameterException` states the MEMBER it refused and the value it refused, in the
//! `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'` clause every
//! refused parameter of this API is stated in:
//!
//! 1. An operation that acts only on a premium repository refuses any other tier over the
//!    member that names the tier, quoting the rejected tier from the request and naming the
//!    tier that does support the operation — "You can set the image status only in a
//!    `PREMIUM` repository" and "you can set the state only for a `PREMIUM` repository"
//!    (`smithy_query(query="doc", shape="SetImageStatusRequest", member="repositoryType")`
//!    and its `SetRepositoryState` sibling). So BOTH tier-gated operations are driven here,
//!    because it is the operations the rule generalises over.
//! 2. A member one status requires, and the other forbids, is refused over that member's own
//!    path, quoting the status the request named and ending with what the caller is to do:
//!    `deprecationPeriodDays` "is required when you set status to `DEPRECATED`. Don't
//!    specify it when you set status to `ACTIVE`" (`smithy_query(query="doc",
//!    shape="SetImageStatusRequest", member="deprecationPeriodDays")`).
//!
//! Both are judged BEFORE anything is looked up, which the rows exercise from both sides: a
//! refused request names repositories this registry does not hold and is still told about
//! the parameter, and a request whose pairing is well formed gets PAST validation and is
//! answered the repository-level miss instead.
//!
//! Every call goes through the front door a client uses, and the closing assertions read the
//! registry back through a reporting operation, so a refusal that quietly changed something
//! cannot pass.

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::ops::types::{
    IMAGE_STATUS_VALUES, REPOSITORY_TYPE_VALUES,
};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state as ecr_state;

use crate::harness::error_message;
use crate::repository_image_lifecycle::{ok, refused, service, REGISTRY_ID};

/// The tier the premium-tier operations serve, and the tier they do not — both values the
/// model declares ([`REPOSITORY_TYPE_VALUES`], cross-checked below).
const PREMIUM: &str = ecr_state::PREMIUM_REPOSITORY_TYPE;

/// See [`PREMIUM`].
const FREE: &str = ecr_state::DEFAULT_REPOSITORY_TYPE;

/// The two statuses `SetImageStatus` sets ([`IMAGE_STATUS_VALUES`], cross-checked below).
const DEPRECATED: &str = ecr_state::IMAGE_STATUS_DEPRECATED;

/// See [`DEPRECATED`].
const ACTIVE: &str = ecr_state::IMAGE_STATUS_ACTIVE;

/// The repository this registry holds in the free tier, created over the wire by every case.
const FREE_REPOSITORY: &str = "vendor/free-tool";

/// A name this registry holds in no tier at all.
const UNHELD_REPOSITORY: &str = "vendor/no-such-tool";

/// A 12-digit account id that is not this registry's, which `RegistryId`'s modelled
/// `^[0-9]{12}$` admits as well-formed input.
const OTHER_REGISTRY: &str = "210987654321";

/// The published bounds of `DeprecationPeriodDays` (`range 90..365`), from the model via
/// `smithy_query(query="operation", operation="SetImageStatus")`.
const SHORTEST_PERIOD: i64 = 90;

/// See [`SHORTEST_PERIOD`].
const LONGEST_PERIOD: i64 = 365;

/// What a request that named `tier` for an operation only the premium tier serves is told:
/// the member that named the tier, the tier the request named, what it does not support, and
/// the tier that does.
fn tier_refusal(tier: &str, capability: &str) -> String {
    format!(
        "Invalid parameter at 'repositoryType' failed to satisfy constraint: 'repositoryType \
         '{tier}' does not support {capability}; only '{PREMIUM}' does'"
    )
}

/// What a request whose status REQUIRES a deprecation period but carried none is told.
fn period_required(status: &str) -> String {
    format!(
        "Invalid parameter at 'deprecationPeriodDays' failed to satisfy constraint: \
         'deprecationPeriodDays is required when status is '{status}'. Add \
         deprecationPeriodDays and retry.'"
    )
}

/// What a request whose status takes NO deprecation period but carried one is told.
fn period_not_for(status: &str) -> String {
    format!(
        "Invalid parameter at 'deprecationPeriodDays' failed to satisfy constraint: \
         'deprecationPeriodDays can't be specified when status is '{status}'. Remove \
         deprecationPeriodDays and retry.'"
    )
}

/// What a name no premium repository of `registry` answers to is told.
fn not_found_in(registry: &str, repository: &str) -> String {
    format!(
        "The repository with name '{repository}' does not exist in the registry with id \
         '{registry}'"
    )
}

/// The tiers and statuses these cases name are values the model declares, so the table is
/// the modelled set rather than a list written here.
#[test]
fn the_values_these_cases_name_are_the_modelled_ones() {
    for tier in [FREE, PREMIUM] {
        assert!(
            REPOSITORY_TYPE_VALUES.contains(&tier),
            "case {tier:?}: expected one of {REPOSITORY_TYPE_VALUES:?}, got {tier:?}"
        );
    }
    for status in [ACTIVE, DEPRECATED] {
        assert!(
            IMAGE_STATUS_VALUES.contains(&status),
            "case {status:?}: expected one of {IMAGE_STATUS_VALUES:?}, got {status:?}"
        );
    }
}

#[tokio::test]
async fn a_tier_gated_operation_names_the_member_and_the_tier_it_refused() {
    let router = service();
    ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": FREE_REPOSITORY}),
        "the free repository every row addresses",
    )
    .await;

    // (case, operation, what that operation does, the request body)
    //
    // The rows differ along what the rule generalises over: the OPERATION the tier gates,
    // what the request asked that operation to do, whether the repository it named exists in
    // this registry, in the other tier or in no tier at all, and whether the request named a
    // registry — this one or another account's.
    let rows: &[(&str, &str, &str, Value)] = &[
        (
            "set an image active in the free tier",
            "SetImageStatus",
            "setting image status",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "imageId": {"imageTag": "release"}, "status": ACTIVE}),
        ),
        (
            "deprecate an image of the free tier with the shortest period",
            "SetImageStatus",
            "setting image status",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "imageId": {"imageTag": "release"}, "status": DEPRECATED,
                   "deprecationPeriodDays": SHORTEST_PERIOD}),
        ),
        (
            "deprecate an image of the free tier with no period at all",
            "SetImageStatus",
            "setting image status",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "imageId": {"imageTag": "release"}, "status": DEPRECATED}),
        ),
        (
            "set the status of an image named by digest in a repository no tier holds",
            "SetImageStatus",
            "setting image status",
            json!({"repositoryName": UNHELD_REPOSITORY, "repositoryType": FREE,
                   "imageId": {"imageDigest": format!("sha256:{}", "ab".repeat(32))},
                   "status": ACTIVE}),
        ),
        (
            "set an image status in the free tier of another account's registry",
            "SetImageStatus",
            "setting image status",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "registryId": OTHER_REGISTRY, "imageId": {"imageTag": "release"},
                   "status": ACTIVE}),
        ),
        (
            "set the state of a free repository to draft",
            "SetRepositoryState",
            "setting repository state",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "state": ecr_state::REPOSITORY_STATE_DRAFT}),
        ),
        (
            "set the state of a free repository to available",
            "SetRepositoryState",
            "setting repository state",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "registryId": REGISTRY_ID,
                   "state": ecr_state::REPOSITORY_STATE_AVAILABLE}),
        ),
        (
            "hide a repository no tier of this registry holds",
            "SetRepositoryState",
            "setting repository state",
            json!({"repositoryName": UNHELD_REPOSITORY, "repositoryType": FREE,
                   "state": ecr_state::REPOSITORY_STATE_HIDDEN}),
        ),
    ];

    for (case, operation, capability, body) in rows {
        let refusal = refused(
            &router,
            operation,
            body.clone(),
            "InvalidParameterException",
            case,
        )
        .await;
        let message = error_message(&refusal);
        let expected = tier_refusal(FREE, capability);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // Nothing any refusal touched: the free repository is still there and still holds no
    // image, read back through the operation that reports them.
    let images = ok(
        &router,
        "DescribeImages",
        json!({"repositoryName": FREE_REPOSITORY}),
        "the free repository after the refusals",
    )
    .await;
    let held = images["imageDetails"].as_array().map(Vec::len).unwrap_or(0);
    assert_eq!(
        held, 0,
        "expected the refusals to have changed nothing, got {images}"
    );
}

#[tokio::test]
async fn the_deprecation_period_clause_names_the_member_and_the_status_it_is_paired_with() {
    let router = service();

    // (case, the status the request named, the period it carried, the clause it is told)
    //
    // The rows differ along what the rule generalises over: which half of the pairing was
    // broken, and — for the half that takes a period — each published bound of the modelled
    // range, so the clause is the pairing's and not the range's.
    let rows: &[(&str, &str, Option<i64>, String)] = &[
        (
            "deprecated with no period",
            DEPRECATED,
            None,
            period_required(DEPRECATED),
        ),
        (
            "active with the shortest period",
            ACTIVE,
            Some(SHORTEST_PERIOD),
            period_not_for(ACTIVE),
        ),
        (
            "active with the longest period",
            ACTIVE,
            Some(LONGEST_PERIOD),
            period_not_for(ACTIVE),
        ),
        (
            "active with a period inside the range",
            ACTIVE,
            Some((SHORTEST_PERIOD + LONGEST_PERIOD) / 2),
            period_not_for(ACTIVE),
        ),
    ];

    for (case, status, period, expected) in rows {
        let mut body = json!({
            "repositoryName": UNHELD_REPOSITORY,
            "repositoryType": PREMIUM,
            "imageId": {"imageTag": "release"},
            "status": status,
        });
        if let Some(days) = period {
            body["deprecationPeriodDays"] = json!(days);
        }
        let refusal = refused(
            &router,
            "SetImageStatus",
            body,
            "InvalidParameterException",
            case,
        )
        .await;
        let message = error_message(&refusal);
        assert_eq!(
            &message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The other side of the same rule: a pairing the operation DOES take gets past
    // validation, so what it is answered is the repository-level miss rather than a
    // parameter clause — at each published bound of the range and for the status that takes
    // no period at all.
    let admitted: &[(&str, &str, Option<i64>)] = &[
        ("deprecated at the floor of the range", DEPRECATED, Some(SHORTEST_PERIOD)),
        ("deprecated at the ceiling of the range", DEPRECATED, Some(LONGEST_PERIOD)),
        ("active with no period", ACTIVE, None),
    ];
    for (case, status, period) in admitted {
        let mut body = json!({
            "repositoryName": UNHELD_REPOSITORY,
            "repositoryType": PREMIUM,
            "imageId": {"imageTag": "release"},
            "status": status,
        });
        if let Some(days) = period {
            body["deprecationPeriodDays"] = json!(days);
        }
        let refusal = refused(
            &router,
            "SetImageStatus",
            body,
            "RepositoryNotFoundException",
            case,
        )
        .await;
        let message = error_message(&refusal);
        let expected = not_found_in(REGISTRY_ID, UNHELD_REPOSITORY);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}
