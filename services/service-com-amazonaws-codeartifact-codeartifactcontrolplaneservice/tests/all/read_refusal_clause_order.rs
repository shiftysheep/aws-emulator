// SPDX-License-Identifier: CC0-1.0

//! WHICH clause of an offending input opens a `400 ValidationException` message on the
//! operations that only REPORT, asserted end-to-end over the wire.
//!
//! The rule: where one input broke a `@length` bound AND its `@pattern`, the bound the value
//! broke decides which of the two clauses opens that input's clauses. A value past its CEILING is
//! stated as too long and then as the wrong shape — the ceiling measures the value the expression
//! is then read over — while a value under its FLOOR is stated as the wrong shape first and as
//! too short behind it, there being no value for the expression to be read over until the floor
//! is met. Either way the order follows the KIND of requirement each clause states, never the
//! order the validating walk happened to evaluate the input's traits in.
//!
//! `tests/all/refusal_clause_order_by_requirement_kind.rs` pins that over the operations that
//! WRITE; this suite pins it over the operations that only report — every CodeArtifact read that
//! takes a `domain`, and the `domainOwner` beside it — because a read reaches the same shared
//! pre-handler walk by a different route, and a client that logs or branches on the FIRST
//! violation of a read is told the wrong thing when the order drifts. The recorded divergence
//! this suite was written for is one row of the ceiling table below.
//!
//! Every row drives a real `restJson1` request through the `MultiServiceRouter` the production
//! emulator serves with, so what is pinned is the status, the error code and the `message` a
//! CodeArtifact client reads.

use crate::harness::{
    call, emulator, length_at_least, length_at_most, pattern_requirement, validation_clause,
    validation_envelope, Answer,
};
use crate::resource_tags::encode_query;

/// The status and error code every row here must answer. Source:
/// `smithy_query(query="operation", operation="GetAssociatedPackageGroup,DescribeDomain,
/// DescribePackage,DescribePackageGroup,DescribePackageVersion,GetDomainPermissionsPolicy,
/// GetPackageVersionReadme,DescribeRepository,GetRepositoryPermissionsPolicy")` — each lists
/// `ValidationException`, `errorKind=client`, `@httpError 400`.
const INVALID: (u16, &str) = (400, "ValidationException");

// The declared constraints the rows below break, as a clause must state them. Source:
// `smithy_query(query="shape", shape="DomainName,AccountId")` — `DomainName` @length 2..50
// @pattern `^[a-z][a-z0-9\-]{0,48}[a-z0-9]$`, `AccountId` @length 12..12 @pattern
// `^[0-9]{12}$`. A clause quotes the expression without the whole-value anchors.
const DOMAIN_NAME_PATTERN: &str = r"[a-z][a-z0-9\-]{0,48}[a-z0-9]";
const DOMAIN_NAME_MIN: usize = 2;
const DOMAIN_NAME_MAX: usize = 50;
const ACCOUNT_ID_PATTERN: &str = r"[0-9]{12}";
const ACCOUNT_ID_MIN: usize = 12;
const ACCOUNT_ID_MAX: usize = 12;

/// The nine READ operations the rule is asserted over: the modelled path each is served at, and
/// the members it requires BESIDE `domain`, every one of them carrying a legal value so the only
/// input a row breaks is the one it is about. Source: `smithy_query(query="operation",
/// operation="GetAssociatedPackageGroup,DescribeDomain,DescribePackage,DescribePackageGroup,
/// DescribePackageVersion,GetDomainPermissionsPolicy,GetPackageVersionReadme,DescribeRepository,
/// GetRepositoryPermissionsPolicy")` — every one binds `GET` and carries `domain` as the
/// `domain` query parameter and `domainOwner` as `domain-owner`.
const READS: [(&str, &str, &str); 9] = [
    (
        "GetAssociatedPackageGroup",
        "/v1/get-associated-package-group",
        "format=npm&package=ok-package",
    ),
    ("DescribeDomain", "/v1/domain", ""),
    (
        "DescribePackage",
        "/v1/package",
        "repository=ok-repo&format=npm&package=ok-package",
    ),
    (
        "DescribePackageGroup",
        "/v1/package-group",
        "package-group=%2Fnpm%2F*",
    ),
    (
        "DescribePackageVersion",
        "/v1/package/version",
        "repository=ok-repo&format=npm&package=ok-package&version=1.0.0",
    ),
    (
        "GetDomainPermissionsPolicy",
        "/v1/domain/permissions/policy",
        "",
    ),
    (
        "GetPackageVersionReadme",
        "/v1/package/version/readme",
        "repository=ok-repo&format=npm&package=ok-package&version=1.0.0",
    ),
    ("DescribeRepository", "/v1/repository", "repository=ok-repo"),
    (
        "GetRepositoryPermissionsPolicy",
        "/v1/repository/permissions/policy",
        "repository=ok-repo",
    ),
];

/// The request one read takes, carrying `domain` and — when a row breaks it — `domainOwner`.
fn read_request(path: &str, required: &str, domain: &str, owner: Option<&str>) -> String {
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

/// WHICH `@length` bound a value broke, which is what decides the order of its clauses.
#[derive(Debug, Clone, Copy)]
enum Bound {
    /// Past the ceiling: the bound clause opens, the expression follows it.
    Ceiling(usize),
    /// Under the floor: the expression opens, the bound clause follows it.
    Floor(usize),
}

/// The message the rule requires of a `value` at `member` that broke `bound` and the expression
/// `pattern`: the two clauses in the order that bound puts them in, inside one counted envelope.
fn stated(value: &str, member: &str, bound: Bound, pattern: &str) -> String {
    let expression = validation_clause(value, member, &pattern_requirement(pattern));
    let clauses = match bound {
        Bound::Ceiling(max) => vec![
            validation_clause(value, member, &length_at_most(max)),
            expression,
        ],
        Bound::Floor(min) => vec![
            expression,
            validation_clause(value, member, &length_at_least(min)),
        ],
    };
    validation_envelope(&clauses)
}

/// Assert one row: the status, the error code and the whole message, naming the case and the
/// actual answer on every failure.
fn assert_case(label: &str, expected: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, answer.code()),
        (INVALID.0, INVALID.1.to_string()),
        "case {label:?}: expected {INVALID:?}, got {} {:?} ({:?})",
        answer.status,
        answer.code(),
        answer.body
    );
    assert_eq!(
        answer.message(),
        expected,
        "case {label:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// The `domain` values the rule is repeated over, each breaking a `@length` bound AND the
/// expression: the rows differ along WHICH bound is broken (the ceiling and the floor), by HOW
/// MUCH (one character past the ceiling and four times past it), and by HOW the expression is
/// broken beside it (a length no expression admitting 50 characters can match, an upper-case
/// letter, a trailing hyphen, a leading digit).
///
/// Returns `(case, the value, the bound it broke)`.
fn offending_domains() -> Vec<(&'static str, String, Bound)> {
    vec![
        (
            "one character past the ceiling",
            format!("d{}e", "x".repeat(DOMAIN_NAME_MAX - 1)),
            Bound::Ceiling(DOMAIN_NAME_MAX),
        ),
        (
            "past the ceiling and carrying an upper-case letter",
            format!("d{}E", "x".repeat(DOMAIN_NAME_MAX - 1)),
            Bound::Ceiling(DOMAIN_NAME_MAX),
        ),
        (
            "four times past the ceiling",
            format!("d{}e", "x".repeat(4 * DOMAIN_NAME_MAX - 2)),
            Bound::Ceiling(DOMAIN_NAME_MAX),
        ),
        (
            "past the ceiling and ending in a hyphen",
            format!("d{}-", "x".repeat(DOMAIN_NAME_MAX - 1)),
            Bound::Ceiling(DOMAIN_NAME_MAX),
        ),
        (
            "one lower-case character under the floor",
            "q".to_string(),
            Bound::Floor(DOMAIN_NAME_MIN),
        ),
        (
            "one upper-case character under the floor",
            "Q".to_string(),
            Bound::Floor(DOMAIN_NAME_MIN),
        ),
        (
            "one digit under the floor",
            "7".to_string(),
            Bound::Floor(DOMAIN_NAME_MIN),
        ),
    ]
}

/// THE RULE at `domain`, over every read that takes one: the ceiling opens that input's clauses
/// with the expression behind it, and the expression opens them with the floor behind it.
///
/// Every one of the nine reads is driven against every value of [`offending_domains`] — the whole
/// cross-product rather than one diagonal of it — which is what makes the assertion one about the
/// rule rather than about one recorded request.
#[tokio::test]
async fn the_bound_a_reads_domain_broke_decides_which_clause_opens_its_refusal() {
    let router = emulator();
    let values = offending_domains();

    for (operation, path, required) in &READS {
        for (shape, domain, bound) in &values {
            let label = format!("{operation}, a domain {shape}");
            let answer = call(
                &router,
                "GET",
                &read_request(path, required, domain, None),
                None,
            )
            .await;
            assert_case(
                &label,
                &stated(domain, "domain", *bound, DOMAIN_NAME_PATTERN),
                &answer,
            );
        }
    }
}

/// THE SAME RULE at a DIFFERENT member of the same reads: `domainOwner`, whose shape admits
/// exactly twelve digits, so a value one character off either bound breaks that bound and the
/// expression together.
///
/// Every read is driven against BOTH bounds, with `domain` itself legal — so what the rows show
/// is that the opening clause is decided by the bound the value broke, not by the member the walk
/// reported it at.
#[tokio::test]
async fn the_bound_a_reads_domain_owner_broke_decides_which_clause_opens_its_refusal() {
    let router = emulator();

    // Thirteen digits is one past `AccountId`'s ceiling and eleven one under its floor; neither
    // length can satisfy an expression that admits exactly twelve digits.
    let values = [
        (
            "one digit past the ceiling",
            "1".repeat(ACCOUNT_ID_MAX + 1),
            Bound::Ceiling(ACCOUNT_ID_MAX),
        ),
        (
            "one digit under the floor",
            "1".repeat(ACCOUNT_ID_MIN - 1),
            Bound::Floor(ACCOUNT_ID_MIN),
        ),
    ];

    for (operation, path, required) in &READS {
        for (shape, owner, bound) in &values {
            let label = format!("{operation}, a domainOwner {shape}");
            let answer = call(
                &router,
                "GET",
                &read_request(path, required, "ok-domain", Some(owner)),
                None,
            )
            .await;
            assert_case(
                &label,
                &stated(owner, "domainOwner", *bound, ACCOUNT_ID_PATTERN),
                &answer,
            );
        }
    }
}

/// BOTH members broken in ONE request, each past its own CEILING: every member's clauses keep
/// that member's own bound-then-expression order inside one counted envelope over all four.
///
/// Asserted by the POSITION of each clause rather than on the whole message, because the order
/// BETWEEN members is the validating walk's and is no part of this rule.
#[tokio::test]
async fn each_read_input_keeps_its_own_clause_order_in_one_envelope() {
    let router = emulator();

    let domain = format!("d{}e", "x".repeat(DOMAIN_NAME_MAX - 1));
    let owner = "1".repeat(ACCOUNT_ID_MAX + 1);

    for (operation, path, required) in &READS {
        let answer = call(
            &router,
            "GET",
            &read_request(path, required, &domain, Some(&owner)),
            None,
        )
        .await;
        assert_eq!(
            (answer.status, answer.code()),
            (INVALID.0, INVALID.1.to_string()),
            "case {operation:?}: expected {INVALID:?}, got {} {:?} ({:?})",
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
