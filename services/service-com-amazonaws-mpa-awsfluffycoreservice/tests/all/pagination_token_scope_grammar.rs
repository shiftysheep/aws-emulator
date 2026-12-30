// SPDX-License-Identifier: CC0-1.0

//! How a `NextToken` of this service is SPLIT back into the listing it names and the key
//! it resumes after.
//!
//! The rule under test: a token is read back by the listing reading it, which matches the
//! WHOLE rendered scope it would mint itself as a prefix and takes everything past it as
//! the key — the separator between the two halves is written, never scanned for. So a
//! separator that a scope carries (a listing scoped to one resource formats that
//! resource's ARN into its scope) and a separator that a key carries (a listing whose
//! ordering key is an ARN renders that ARN as the key) are no part of the grammar: both
//! halves travel whole, and a token is refused only when the scope of the listing reading
//! it is not the token's prefix, or the text past that scope is not a key that listing
//! renders.
//!
//! The rows span the class the rule generalises over rather than one request: every
//! listing this service's token grammar names — the three whose scope carries no separator
//! and the three that format an ARN into it, each of those driven over two DIFFERENT
//! resources — crossed with the forms a key takes (a creation-order position, a catalog
//! version id, an unqualified and a qualified policy ARN, the empty key, and a key that is
//! nothing but separators). The end-to-end test drives the same rule through every
//! paginated operation, on the tokens those operations really hand out.

use service_com_amazonaws_mpa_awsfluffycoreservice::ops::types::ValidationException;
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::text;
use crate::pagination_token_provenance::{fixtures, Kind, NARROWEST_PAGE};

/// An approval team ARN, the value `Listing::Sessions` scopes itself by — the form
/// `ApprovalTeamArn`'s modelled pattern fixes
/// (`^arn:aws:mpa:[a-z0-9-]+:\d{12}:approval-team/[a-zA-Z0-9_-]+/[a-f0-9-]{36}$`), whose
/// own fields put five separators in front of the one a token writes.
fn team_arn(name: &str) -> String {
    format!("arn:aws:mpa:us-east-1:111122223333:approval-team/{name}/5b2c9bb8-7c1d-4ddc-8f5a-3f2a1d6e7c10")
}

/// The two approval teams the rows below scope `ListSessions` and `ListResourcePolicies`
/// to: the same operation over two resources, which is what a per-resource scope tells
/// apart.
fn grammar_teams() -> Vec<String> {
    vec![team_arn("token-grammar-a"), team_arn("token-grammar-b")]
}

/// The two catalog policies the rows below scope `ListPolicyVersions` to, in the ARN form
/// `UnqualifiedPolicyArn`'s pattern fixes (`state::policy_arn`).
fn grammar_policies() -> Vec<String> {
    vec![
        state::policy_arn("IdentityCenter", "MPAApprovalTeamPolicy1"),
        state::policy_arn("IdentityCenter", "MPAApprovalTeamPolicy2"),
    ]
}

/// Every listing the token grammar names, labelled for an assertion message: the listings
/// scoped to one resource appear twice, over two different resources, since the resource
/// is part of the scope.
fn grammar_rows<'a>(
    teams: &'a [String],
    resources: &'a [String],
    policies: &'a [String],
) -> Vec<Row<'a>> {
    let mut rows = vec![
        Row::new("ListApprovalTeams", state::Listing::ApprovalTeams),
        Row::new("ListIdentitySources", state::Listing::IdentitySources),
        Row::new("ListPolicies", state::Listing::Policies),
    ];
    for arn in teams {
        rows.push(Row::new(
            "ListSessions",
            state::Listing::Sessions {
                approval_team_arn: arn.as_str(),
            },
        ));
    }
    for arn in resources {
        rows.push(Row::new(
            "ListResourcePolicies",
            state::Listing::ResourcePolicies {
                resource_arn: arn.as_str(),
            },
        ));
    }
    for arn in policies {
        rows.push(Row::new(
            "ListPolicyVersions",
            state::Listing::PolicyVersions {
                policy_arn: arn.as_str(),
            },
        ));
    }
    rows
}

/// One listing of the grammar table.
struct Row<'a> {
    operation: &'static str,
    listing: state::Listing<'a>,
}

impl<'a> Row<'a> {
    fn new(operation: &'static str, listing: state::Listing<'a>) -> Self {
        Self { operation, listing }
    }

    /// The listing this row is, for an assertion message.
    fn label(&self) -> String {
        format!("{} ({:?})", self.operation, self.listing)
    }

    /// The `"<scope>:"` every token of this listing starts with.
    fn prefix(&self) -> String {
        state::listing_token(self.listing, "")
    }
}

/// The keys a listing of this service renders into a token, spanning the forms the six
/// listings hand out: a position (`ListApprovalTeams`, `ListIdentitySources`,
/// `ListSessions`, `ListResourcePolicies`), a catalog version id (`ListPolicyVersions`),
/// and a policy ARN (`ListPolicies`) — plus the two edge forms the grammar must still
/// carry whole, an empty key and a key made of nothing but separators.
fn keys() -> Vec<(&'static str, String)> {
    vec![
        ("the first position", "1".to_string()),
        ("a position inside the listing", "7".to_string()),
        (
            "a position past a thirty-two bit count",
            "4294967296".to_string(),
        ),
        (
            "an unqualified policy ARN",
            state::policy_arn("IdentityCenter", "MPAApprovalTeamPolicy1"),
        ),
        (
            "a qualified policy ARN",
            state::policy_version_arn(
                &state::policy_arn("IdentityCenter", "MPAApprovalTeamPolicy1"),
                state::FIRST_POLICY_VERSION,
            ),
        ),
        ("the empty key", String::new()),
        ("a key of nothing but separators", ":::".to_string()),
    ]
}

/// The refusal a token no listing of this service's issued earns, stated once.
fn assert_foreign(case: &str, read: &Result<Option<String>, ValidationException>) {
    match read {
        Err(refusal) => assert_eq!(
            refusal.message,
            state::FOREIGN_NEXT_TOKEN_MESSAGE,
            "case {case:?}: expected the one pagination-token sentence, got {refusal:?}"
        ),
        Ok(key) => panic!("case {case:?}: expected a refusal, got the key {key:?}"),
    }
}

/// Every listing reads its own token by matching the whole scope: the key comes back
/// exactly as it was rendered, however many separators either half carries.
#[test]
fn a_token_is_read_back_by_matching_the_whole_scope() {
    let teams = grammar_teams();
    let policies = grammar_policies();
    let rows = grammar_rows(&teams, &teams, &policies);

    for row in &rows {
        let prefix = row.prefix();
        assert!(
            prefix.ends_with(':'),
            "case {:?}: every token of a listing starts with its scope and the separator, \
             got the prefix {prefix:?}",
            row.label()
        );

        for (form, key) in keys() {
            let case = format!("{} resuming after {form}", row.label());
            let token = state::listing_token(row.listing, &key);
            assert_eq!(
                token,
                format!("{prefix}{key}"),
                "case {case:?}: a token is its listing's scope, the separator, then the key \
                 as rendered"
            );

            let read = state::token_key(row.listing, Some(token.as_str()));
            assert_eq!(
                read.as_ref().ok().cloned().flatten(),
                Some(key.clone()),
                "case {case:?}: the key must come back whole out of {token:?}, got {read:?}"
            );
        }
    }
}

/// A scope that formats an ARN into itself carries separators of its own, so the first
/// separator of such a token ends nothing: reading a token there would name a scope no
/// listing has and hand on a key this service renders no value as.
#[test]
fn the_first_separator_of_a_token_ends_no_scope() {
    let teams = grammar_teams();
    let policies = grammar_policies();
    let rows = grammar_rows(&teams, &teams, &policies);

    let mut scoped_by_an_arn = 0usize;
    for row in &rows {
        let prefix = row.prefix();
        let scope = prefix
            .strip_suffix(':')
            .expect("a prefix ends with the separator");
        if !scope.contains(':') {
            continue;
        }
        scoped_by_an_arn += 1;

        for (form, key) in keys() {
            let case = format!("{} resuming after {form}", row.label());
            let token = state::listing_token(row.listing, &key);
            let (read_scope, read_key) = token
                .split_once(':')
                .expect("a token carries the separator it was written with");
            assert_ne!(
                read_scope, scope,
                "case {case:?}: the text before the first separator of {token:?} must not be \
                 this listing's whole scope, or the row proves nothing"
            );
            assert_ne!(
                read_key, key,
                "case {case:?}: the text after the first separator of {token:?} must not be \
                 the key the listing rendered, or the row proves nothing"
            );
            // The key a numeric listing renders is read back in the type its store is
            // keyed by, so the text after the first separator is not even a candidate.
            assert!(
                read_key.parse::<i32>().is_err() && read_key.parse::<u64>().is_err(),
                "case {case:?}: {read_key:?} must be no key of this listing's type"
            );
        }
    }
    assert_eq!(
        scoped_by_an_arn, 6,
        "the three listings scoped to one resource, each over two resources, must be the \
         rows whose scope carries a separator, got {scoped_by_an_arn}"
    );
}

/// The scope is matched as a WHOLE, so a token is one listing's: no other listing — and
/// not the same listing of another resource — reads a key out of it.
#[test]
fn no_other_listing_reads_a_key_out_of_a_token() {
    let teams = grammar_teams();
    let policies = grammar_policies();
    let rows = grammar_rows(&teams, &teams, &policies);

    for (index, row) in rows.iter().enumerate() {
        for (form, key) in keys() {
            let token = state::listing_token(row.listing, &key);
            for (other_index, other) in rows.iter().enumerate() {
                if other_index == index {
                    continue;
                }
                let case = format!(
                    "{} reading the token {} handed out after {form}",
                    other.label(),
                    row.label()
                );
                assert_foreign(&case, &state::token_key(other.listing, Some(&token)));
            }
        }
    }
}

/// The same rule on the tokens the operations really hand out: every paginated listing
/// answers its own token, whatever its scope carries, and the key past its whole scope is
/// the value it renders — where reading the token at its first separator would hand the
/// key reader text that is no key of this service's at all.
#[tokio::test]
async fn every_listing_answers_the_token_past_its_whole_scope() {
    let (harness, listings) = fixtures().await;

    let mut scoped_by_an_arn = 0usize;
    for listing in &listings {
        let case = listing.label();
        let token_listing = listing.token_listing();
        let prefix = state::listing_token(token_listing, "");
        let (status, first) = listing.page(&harness, NARROWEST_PAGE, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first page returned {status} with {first:?}"
        );
        let token = text(&first, "NextToken");
        assert!(
            !token.is_empty(),
            "case {case:?}: a fixture of several records must hand out a token: {first:?}"
        );

        let key = state::token_key(token_listing, Some(&token))
            .unwrap_or_else(|refusal| panic!("case {case:?}: {token:?} was refused: {refusal:?}"))
            .unwrap_or_else(|| panic!("case {case:?}: {token:?} read back as no key"));
        assert_eq!(
            Some(key.as_str()),
            token.strip_prefix(&prefix),
            "case {case:?}: the key is everything past the whole scope of {token:?}"
        );

        // The key is the value this listing renders: a catalog version id, a catalog
        // policy ARN, or a creation-order position.
        match listing.kind {
            Kind::PolicyVersions => assert!(
                key.parse::<i32>().is_ok(),
                "case {case:?}: a version id is the key, got {key:?} out of {token:?}"
            ),
            Kind::Policies => assert!(
                key.starts_with("arn:") && key.contains(':'),
                "case {case:?}: a policy ARN is the key, got {key:?} out of {token:?}"
            ),
            _ => assert!(
                key.parse::<u64>().is_ok(),
                "case {case:?}: a position is the key, got {key:?} out of {token:?}"
            ),
        }

        if prefix
            .strip_suffix(':')
            .is_some_and(|scope| scope.contains(':'))
        {
            scoped_by_an_arn += 1;
            let read_key = token
                .split_once(':')
                .expect("a token carries its separator")
                .1;
            assert_ne!(
                read_key, key,
                "case {case:?}: reading {token:?} at its first separator must not reach the \
                 key the listing rendered"
            );
            assert!(
                read_key.parse::<i32>().is_err() && read_key.parse::<u64>().is_err(),
                "case {case:?}: reading {token:?} at its first separator yields {read_key:?}, \
                 which is no key of this listing's type"
            );
        }

        // The control: the listing answers the token it handed out, whatever either half
        // of it carries.
        let (status, second) = listing.page(&harness, NARROWEST_PAGE, Some(&token)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: its own token returned {status} with {second:?}"
        );
    }
    assert_eq!(
        scoped_by_an_arn, 6,
        "the three listings scoped to one resource, each driven over two resources, must be \
         the ones whose scope carries a separator, got {scoped_by_an_arn}"
    );
}
