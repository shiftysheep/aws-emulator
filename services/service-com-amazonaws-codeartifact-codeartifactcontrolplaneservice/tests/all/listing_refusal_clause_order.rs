// SPDX-License-Identifier: CC0-1.0

//! WHICH clause of an offending input opens a `400 ValidationException` message on the
//! operations that LIST a collection, asserted end-to-end over the wire.
//!
//! The rule: where one input broke a `@length` bound AND its `@pattern`, the bound the value
//! broke decides which of the two clauses opens that input's clauses. A value past its CEILING is
//! stated as too long and then as the wrong shape — the ceiling measures the value the expression
//! is then read over — while a value under its FLOOR is stated as the wrong shape first and as
//! too short behind it, there being no value for the expression to be read over until the floor
//! is met. Either way the order follows the KIND of requirement each clause states, never the
//! order the validating walk happened to evaluate the input's traits in, and never the member or
//! the operation the value was carried at.
//!
//! `tests/all/refusal_clause_order_by_requirement_kind.rs` pins that over the operations that
//! WRITE and `tests/all/read_refusal_clause_order.rs` over the ones that read a single resource;
//! this suite pins it over every CodeArtifact LISTING — the paginated collection readers — because
//! a listing reaches the same shared pre-handler walk by a route of its own (most of them bind
//! `POST` with every input in the query string), and a client that logs or branches on the FIRST
//! violation of a listing is told the name uses illegal characters when it is simply too long.
//! The rows are driven over both of the shapes a listing identifies its collection by, so the
//! order cannot be a property of one member: `domain` at the eight listings that take one, and
//! `repositoryPrefix` at the account-wide repository listing, which takes no domain at all.
//!
//! Every row drives a real `restJson1` request through the `MultiServiceRouter` the production
//! emulator serves with, so what is pinned is the status, the error code and the `message` a
//! CodeArtifact client reads.

use serde_json::json;

use crate::harness::{
    assert_constraint_refusal, call, emulator, length_at_most, pattern_requirement,
    stated_over_bound_and_expression, validation_clause, LengthBound, ACCOUNT_ID_MAX,
    ACCOUNT_ID_PATTERN, CONSTRAINT_REFUSAL, DOMAIN_NAME_MAX, DOMAIN_NAME_MIN,
    DOMAIN_NAME_PATTERN, REPOSITORY_NAME_MAX, REPOSITORY_NAME_MIN, REPOSITORY_NAME_PATTERN,
};
use crate::resource_tags::encode_query;

// The status and error code every row here must answer, the constraints the rows break and the
// clause wording are the harness's ([`crate::harness`]), shared with this suite's sibling
// `tests/all/read_refusal_clause_order.rs` so the two cannot drift apart on the rule they both
// pin. Source for this suite's operations: `smithy_query(query="operation",
// operation="ListAllowedRepositoriesForGroup,ListAssociatedPackages,ListPackageGroups,
// ListPackageVersionAssets,ListPackageVersionDependencies,ListPackageVersions,ListPackages,
// ListRepositories,ListSubPackageGroups")` — each lists `ValidationException`,
// `errorKind=client`, `@httpError 400`.

/// One listing: its wire name, the method and path it is served at, and the inputs it requires
/// BESIDE `domain`, each carrying a legal value so the only input a row breaks is the one it is
/// about.
///
/// Source: `smithy_query(query="operation", operation="ListAllowedRepositoriesForGroup,
/// ListAssociatedPackages,ListPackageGroups,ListPackageVersionAssets,
/// ListPackageVersionDependencies,ListPackageVersions,ListPackages,ListSubPackageGroups")` — the
/// two package-group readers bind `GET` and the rest `POST`, every input travelling in the query
/// string (`domain` as `domain`, `domainOwner` as `domain-owner`, `packageVersion` as `version`).
const DOMAIN_LISTINGS: [(&str, &str, &str, &str); 8] = [
    (
        "ListAllowedRepositoriesForGroup",
        "GET",
        "/v1/package-group-allowed-repositories",
        "package-group=%2Fnpm%2F*&originRestrictionType=EXTERNAL_UPSTREAM",
    ),
    (
        "ListAssociatedPackages",
        "GET",
        "/v1/list-associated-packages",
        "package-group=%2Fnpm%2F*",
    ),
    ("ListPackageGroups", "POST", "/v1/package-groups", ""),
    (
        "ListPackageVersionAssets",
        "POST",
        "/v1/package/version/assets",
        "repository=ok-repo&format=npm&package=ok-package&version=1.0.0",
    ),
    (
        "ListPackageVersionDependencies",
        "POST",
        "/v1/package/version/dependencies",
        "repository=ok-repo&format=npm&package=ok-package&version=1.0.0",
    ),
    (
        "ListPackageVersions",
        "POST",
        "/v1/package/versions",
        "repository=ok-repo&format=npm&package=ok-package",
    ),
    (
        "ListPackages",
        "POST",
        "/v1/packages",
        "repository=ok-repo",
    ),
    (
        "ListSubPackageGroups",
        "POST",
        "/v1/package-groups/sub-groups",
        "package-group=%2Fnpm%2F*",
    ),
];

/// The request one domain-scoped listing takes, carrying `domain` and — when a row breaks it —
/// `domainOwner`.
fn listing_request(path: &str, required: &str, domain: &str, owner: Option<&str>) -> String {
    let mut uri = format!("{path}?domain={}", encode_query(domain));
    if !required.is_empty() {
        uri.push('&');
        uri.push_str(required);
    }
    if let Some(owner) = owner {
        uri.push_str(&format!("&domain-owner={}", encode_query(owner)));
    }
    uri
}

/// The body a listing's request carries: none for the two served at `GET`, an empty object for
/// the rest, whose inputs all travel in the query string.
fn listing_body(method: &str) -> Option<serde_json::Value> {
    (method != "GET").then(|| json!({}))
}

/// The `domain` values the rule is repeated over, each breaking a `@length` bound AND the
/// expression: the rows differ along WHICH bound is broken (the ceiling and the floor), by HOW
/// MUCH (one character past the ceiling and four times past it), and by HOW the expression is
/// broken beside it (a length no expression admitting 50 characters can match, an upper-case
/// letter, a trailing hyphen, a leading digit).
///
/// Returns `(case, the value, the bound it broke)`.
fn offending_domains() -> Vec<(&'static str, String, LengthBound)> {
    vec![
        (
            "one character past the ceiling",
            format!("d{}e", "x".repeat(DOMAIN_NAME_MAX - 1)),
            LengthBound::Ceiling(DOMAIN_NAME_MAX),
        ),
        (
            "past the ceiling and carrying an upper-case letter",
            format!("d{}E", "x".repeat(DOMAIN_NAME_MAX - 1)),
            LengthBound::Ceiling(DOMAIN_NAME_MAX),
        ),
        (
            "four times past the ceiling",
            format!("d{}e", "x".repeat(4 * DOMAIN_NAME_MAX - 2)),
            LengthBound::Ceiling(DOMAIN_NAME_MAX),
        ),
        (
            "past the ceiling and ending in a hyphen",
            format!("d{}-", "x".repeat(DOMAIN_NAME_MAX - 1)),
            LengthBound::Ceiling(DOMAIN_NAME_MAX),
        ),
        (
            "one lower-case character under the floor",
            "q".to_string(),
            LengthBound::Floor(DOMAIN_NAME_MIN),
        ),
        (
            "one digit under the floor",
            "7".to_string(),
            LengthBound::Floor(DOMAIN_NAME_MIN),
        ),
    ]
}

/// THE RULE at `domain`, over every listing that takes one: the ceiling opens that input's
/// clauses with the expression behind it, and the expression opens them with the floor behind it.
///
/// Every one of the eight domain-scoped listings is driven against every value of
/// [`offending_domains`] — the whole cross-product rather than one diagonal of it — which is what
/// makes the assertion one about the rule rather than about one recorded request.
#[tokio::test]
async fn the_bound_a_listings_domain_broke_decides_which_clause_opens_its_refusal() {
    let router = emulator();
    let values = offending_domains();

    for (operation, method, path, required) in &DOMAIN_LISTINGS {
        for (shape, domain, bound) in &values {
            let label = format!("{operation}, a domain {shape}");
            let answer = call(
                &router,
                method,
                &listing_request(path, required, domain, None),
                listing_body(method),
            )
            .await;
            assert_constraint_refusal(
                &label,
                &stated_over_bound_and_expression(domain, "domain", *bound, DOMAIN_NAME_PATTERN),
                &answer,
            );
        }
    }
}

/// THE SAME RULE at the listing that takes NO domain: `ListRepositories` selects the account's
/// repositories by `repositoryPrefix`, a different shape with a different ceiling — so what the
/// rows show is that the opening clause is decided by the bound the value broke and not by the
/// member, the shape or the bound's value.
///
/// Rows differ along which bound is broken (the ceiling and the floor), by how much (one
/// character past the ceiling and far past it) and along how the expression is broken beside it
/// (a length no expression admitting 100 characters can match, a character the class excludes,
/// and a leading separator the first position does not admit).
#[tokio::test]
async fn the_bound_a_repository_prefix_broke_decides_which_clause_opens_its_refusal() {
    let router = emulator();

    let values = [
        (
            "one character past the ceiling",
            format!("R{}", "a".repeat(REPOSITORY_NAME_MAX)),
            LengthBound::Ceiling(REPOSITORY_NAME_MAX),
        ),
        (
            "past the ceiling and carrying a character the class excludes",
            format!("R{}#", "a".repeat(REPOSITORY_NAME_MAX - 1)),
            LengthBound::Ceiling(REPOSITORY_NAME_MAX),
        ),
        (
            "three times past the ceiling",
            format!("R{}", "a".repeat(3 * REPOSITORY_NAME_MAX)),
            LengthBound::Ceiling(REPOSITORY_NAME_MAX),
        ),
        (
            "one character under the floor",
            "s".to_string(),
            LengthBound::Floor(REPOSITORY_NAME_MIN),
        ),
        (
            "a separator under the floor, which the first position does not admit",
            ".".to_string(),
            LengthBound::Floor(REPOSITORY_NAME_MIN),
        ),
    ];

    for (shape, prefix, bound) in &values {
        let label = format!("ListRepositories, a repositoryPrefix {shape}");
        let answer = call(
            &router,
            "POST",
            &format!("/v1/repositories?repository-prefix={}", encode_query(prefix)),
            Some(json!({})),
        )
        .await;
        assert_constraint_refusal(
            &label,
            &stated_over_bound_and_expression(
                prefix,
                "repositoryPrefix",
                *bound,
                REPOSITORY_NAME_PATTERN,
            ),
            &answer,
        );
    }
}

/// TWO inputs of one listing broken together, each past its own CEILING: every member's clauses
/// keep that member's own bound-then-expression order inside one counted envelope over all four.
///
/// Asserted by the POSITION of each clause rather than on the whole message, because the order
/// BETWEEN members is the validating walk's and is no part of this rule.
#[tokio::test]
async fn each_listing_input_keeps_its_own_clause_order_in_one_envelope() {
    let router = emulator();

    let domain = format!("d{}e", "x".repeat(DOMAIN_NAME_MAX - 1));
    let owner = "1".repeat(ACCOUNT_ID_MAX + 1);

    for (operation, method, path, required) in &DOMAIN_LISTINGS {
        let answer = call(
            &router,
            method,
            &listing_request(path, required, &domain, Some(&owner)),
            listing_body(method),
        )
        .await;
        assert_eq!(
            (answer.status, answer.code()),
            (CONSTRAINT_REFUSAL.0, CONSTRAINT_REFUSAL.1.to_string()),
            "case {operation:?}: expected {CONSTRAINT_REFUSAL:?}, got {} {:?} ({:?})",
            answer.status,
            answer.code(),
            answer.body
        );
        let message = answer.message();

        let ordered = [
            (
                "domain",
                validation_clause(&domain, "domain", &length_at_most(DOMAIN_NAME_MAX)),
                validation_clause(
                    &domain,
                    "domain",
                    &pattern_requirement(DOMAIN_NAME_PATTERN),
                ),
            ),
            (
                "domainOwner",
                validation_clause(&owner, "domainOwner", &length_at_most(ACCOUNT_ID_MAX)),
                validation_clause(
                    &owner,
                    "domainOwner",
                    &pattern_requirement(ACCOUNT_ID_PATTERN),
                ),
            ),
        ];
        for (member, bound, pattern) in &ordered {
            let label = format!("{operation}, the {member} clauses");
            match (message.find(bound.as_str()), message.find(pattern.as_str())) {
                (Some(bound_at), Some(pattern_at)) => assert!(
                    bound_at < pattern_at,
                    "case {label:?}: expected {bound:?} before {pattern:?}, got {message:?}"
                ),
                _ => panic!(
                    "case {label:?}: expected both {bound:?} and {pattern:?}, got {message:?}"
                ),
            }
        }

        // One counted envelope over all four clauses: every requirement the request broke is
        // stated once, whichever member carried it.
        assert!(
            message.starts_with("4 validation errors detected: "),
            "case {operation:?}: expected one counted envelope over four clauses, got \
             {message:?}"
        );
    }
}
