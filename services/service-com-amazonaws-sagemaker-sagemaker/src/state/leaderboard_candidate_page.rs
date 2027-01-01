// SPDX-License-Identifier: CC0-1.0

//! The PAGE TOKEN of the leaderboard-candidate listing: the token `ListCandidates` issues,
//! what it is bound to, and the two sentences a token it cannot resume from is refused with.
//!
//! Its own slice rather than the shared walk ([`crate::state::pagination`]) because this
//! listing's token carries CONTEXT: "use the same `Filters`, `SortBy`, `SortMetric`, and
//! `SortOrder` as in the previous request. Otherwise, `ListCandidates` returns a
//! `ValidationException` error" (`ListCandidates$NextToken`). A boundary alone cannot tell a
//! continuation of one ranking from the same boundary presented under another ranking, so the
//! token binds the leaderboard, the sort and the filters that produced it and the listing
//! refuses a token presented under a different context.
//!
//! The two refusals are different facts and carry different sentences:
//!
//! * a token this operation never issued — one whose own integrity check does not hold, so
//!   nothing about the page it claims is known — is refused with
//!   [`LEADERBOARD_CANDIDATE_TOKEN_UNSUPPORTED`];
//! * a token it DID issue, presented for another leaderboard, sort or filter set, or for a
//!   boundary the leaderboard's candidates no longer hold, is refused with
//!   [`LEADERBOARD_CANDIDATE_TOKEN_CONTEXT`], which tells the caller to restart the walk.

use super::*;

/// What this listing refuses a `NextToken` it never issued with: the token does not carry a
/// page of this operation's at all, so there is no version of it to read.
///
/// Fixed text in full, with no variable part: it echoes neither the token nor the leaderboard.
pub const LEADERBOARD_CANDIDATE_TOKEN_UNSUPPORTED: &str = "Unsupported NextToken version.";

/// What this listing refuses a `NextToken` of its OWN with when the request it arrives on asks
/// for another ranking than the one that issued it — another leaderboard, sort or filter set —
/// or names a boundary the current set no longer holds: the walk it belongs to cannot be
/// continued from here, so the caller is told to start a new one.
///
/// Fixed text in full, with no variable part, for the same reason as above.
pub const LEADERBOARD_CANDIDATE_TOKEN_CONTEXT: &str =
    "NextToken does not match the request's leaderboard, sort or filters; restart listing \
     without a token.";

/// The version this operation's tokens are issued under, the first field of every one of
/// them, so a token of another format is recognised as one this operation cannot read.
const TOKEN_VERSION: &str = "1";

/// What the ranking a page was cut out of is: the leaderboard, the sort and the filters the
/// request that issued the token named, with this listing's documented defaults already
/// resolved — so a second request that leaves `SortOrder` out continues a walk started by one
/// that asked for the default explicitly, and any difference that REORDERS or RESELECTS the
/// candidates is a different context.
#[derive(Debug, Clone, Copy)]
pub struct LeaderboardCandidateRanking<'request> {
    /// The ARN of the leaderboard whose candidates are being listed.
    pub leaderboard_arn: &'request str,
    /// The effective `SortBy`, empty where the request named none.
    pub sort_by: &'request str,
    /// The effective `SortMetric` as `(CriterionName, MetricName)`, empty where the request
    /// named none.
    pub sort_metric: (&'request str, &'request str),
    /// The effective `SortOrder`, the listing's documented default included.
    pub sort_order: &'request str,
    /// The effective `Filters` as `(DatasetArn, EvalCriteriaArn)`, each empty where the
    /// request named none.
    pub filters: (&'request str, &'request str),
}

impl LeaderboardCandidateRanking<'_> {
    /// This ranking as the opaque field a token carries it in: the digest of its members,
    /// rendered unambiguously so no two different rankings render alike.
    fn digest(&self) -> String {
        let rendered = ::serde_json::json!([
            self.leaderboard_arn,
            self.sort_by,
            self.sort_metric.0,
            self.sort_metric.1,
            self.sort_order,
            self.filters.0,
            self.filters.1,
        ])
        .to_string();
        digest_of(&rendered)
    }
}

/// One page of `ranked` — the candidate ids of one ranking, in order — and the token that
/// resumes after it, `None` for the last page so a paginating client stops.
///
/// `next_token`, where the request carries one, must be a token this listing issued for THIS
/// ranking: anything else is refused with the sentence that states which of the two facts
/// holds ([`LEADERBOARD_CANDIDATE_TOKEN_UNSUPPORTED`],
/// [`LEADERBOARD_CANDIDATE_TOKEN_CONTEXT`]).
///
/// The page carries `max_results` entries where the request names one and `default_page_size`
/// where it does not, bounded in both cases by the service's own ceiling
/// ([`MAX_PAGE_SIZE`]), exactly as the shared walk bounds every other listing here.
pub fn leaderboard_candidate_page(
    ranked: &[&str],
    max_results: Option<i32>,
    next_token: Option<&str>,
    default_page_size: i32,
    ranking: &LeaderboardCandidateRanking<'_>,
) -> Result<(Vec<String>, Option<String>), &'static str> {
    let context = ranking.digest();
    let start = match next_token {
        None => 0,
        Some(token) => {
            let (issued_for, boundary) = read_leaderboard_candidate_page_token(token)
                .ok_or(LEADERBOARD_CANDIDATE_TOKEN_UNSUPPORTED)?;
            if issued_for != context {
                return Err(LEADERBOARD_CANDIDATE_TOKEN_CONTEXT);
            }
            let resumed_after = ranked
                .iter()
                .position(|held| *held == boundary)
                .ok_or(LEADERBOARD_CANDIDATE_TOKEN_CONTEXT)?;
            resumed_after + 1
        }
    };
    let page_size = max_results
        .unwrap_or(default_page_size)
        .clamp(1, MAX_PAGE_SIZE)
        .unsigned_abs() as usize;
    let end = start.saturating_add(page_size).min(ranked.len());
    let page: Vec<String> = ranked[start..end]
        .iter()
        .map(|candidate| (*candidate).to_string())
        .collect();
    let next_token = match page.last() {
        // A token only where a further page exists, so a paginating client stops.
        Some(last) if end < ranked.len() => {
            Some(leaderboard_candidate_page_token(&context, last))
        }
        _ => None,
    };
    Ok((page, next_token))
}

/// The token that resumes the ranking `context` identifies after the candidate `boundary`.
///
/// Opaque to the caller — the hex of the fields above — and carrying a check value over them,
/// which is what lets the listing tell a token of its own, presented under another ranking,
/// from one it never issued at all.
fn leaderboard_candidate_page_token(context: &str, boundary: &str) -> String {
    let issued = format!("{TOKEN_VERSION}:{context}:{boundary}");
    let check = digest_of(&issued);
    hex::encode(format!("{issued}:{check}"))
}

/// The ranking digest and the boundary `token` carries, or `None` when it is not a token this
/// listing issued: not its encoding, not its version, or not matching its own check value.
fn read_leaderboard_candidate_page_token(token: &str) -> Option<(String, String)> {
    let decoded = String::from_utf8(hex::decode(token).ok()?).ok()?;
    let mut fields = decoded.splitn(4, ':');
    let version = fields.next()?;
    let context = fields.next()?;
    let boundary = fields.next()?;
    let check = fields.next()?;
    if version != TOKEN_VERSION {
        return None;
    }
    let issued = format!("{version}:{context}:{boundary}");
    if check != digest_of(&issued) {
        return None;
    }
    Some((context.to_string(), boundary.to_string()))
}

/// The opaque fixed-width reading of `rendered` a token carries: the leading bytes of its
/// digest, under the one scheme this service reads an opaque value off a digest with
/// ([`truncated_digest`]).
fn digest_of(rendered: &str) -> String {
    truncated_digest(&[rendered.as_bytes()], TOKEN_DIGEST_BYTES)
}

/// How many bytes of a digest a token's ranking and check fields are read off: enough that
/// two different rankings do not render alike, and short enough to keep the token compact.
const TOKEN_DIGEST_BYTES: usize = 8;

#[cfg(test)]
mod tests {
    use super::*;

    /// The candidates one ranking holds, enough of them to exceed the page sizes below.
    const RANKED: [&str; 4] = ["d", "c", "b", "a"];

    /// The ranking every case starts from.
    const RANKING: LeaderboardCandidateRanking<'static> = LeaderboardCandidateRanking {
        leaderboard_arn: "arn:aws:sagemaker:us-west-2:000000000000:leaderboard/board",
        sort_by: "METRIC",
        sort_metric: ("accuracy", "exact_match"),
        sort_order: "DESCENDING",
        filters: ("", ""),
    };

    /// RULE: a token resumes exactly after the candidate the page stopped at, so walking from
    /// the first page reports every candidate once and in order, whatever page size the
    /// caller asked for.
    #[test]
    fn walking_the_token_reports_every_candidate_once() {
        // Rows differ along the page size asked for and the default the listing applies.
        for (case, max_results, default_page_size) in [
            ("no MaxResults, a default under the set", None, 2),
            ("no MaxResults, a default over the set", None, 100),
            ("MaxResults of one", Some(1), 20),
            ("MaxResults over the ceiling", Some(100), 20),
        ] {
            let mut seen: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let (page, next) = leaderboard_candidate_page(
                    &RANKED,
                    max_results,
                    token.as_deref(),
                    default_page_size,
                    &RANKING,
                )
                .unwrap_or_else(|refused| {
                    panic!("case {case:?}: expected a page, got {refused:?}")
                });
                assert!(
                    page.len() <= max_results.unwrap_or(default_page_size).max(1) as usize,
                    "case {case:?}: a page must not exceed the size asked for, got {page:?}"
                );
                seen.extend(page);
                match next {
                    None => break,
                    Some(next) => token = Some(next),
                }
            }
            assert_eq!(
                seen,
                RANKED.map(str::to_string).to_vec(),
                "case {case:?}: expected the whole ranking in order, got {seen:?}"
            );
        }
    }

    /// RULE: a token this listing never issued is refused as one whose version it cannot
    /// read, while a token of its own presented for another ranking — or for a boundary the
    /// ranking no longer holds — is refused as one that does not match the request.
    #[test]
    fn a_token_that_cannot_be_resumed_from_is_refused_with_the_fact_that_holds() {
        let issued = leaderboard_candidate_page_token(&RANKING.digest(), "d");
        let tampered = {
            let mut digits: Vec<char> = issued.chars().collect();
            digits[0] = if digits[0] == 'a' { 'b' } else { 'a' };
            digits.into_iter().collect::<String>()
        };
        // Rows differ along WHY the token cannot be resumed from: never issued (in each form
        // that arrives), issued for another ranking (one member at a time), and issued for a
        // boundary the ranking no longer holds.
        let other_leaderboard = LeaderboardCandidateRanking {
            leaderboard_arn: "arn:aws:sagemaker:us-west-2:000000000000:leaderboard/other",
            ..RANKING
        };
        let other_order = LeaderboardCandidateRanking {
            sort_order: "ASCENDING",
            ..RANKING
        };
        let other_sort = LeaderboardCandidateRanking {
            sort_by: "CREATION_TIME",
            ..RANKING
        };
        let other_metric = LeaderboardCandidateRanking {
            sort_metric: ("accuracy", "f1"),
            ..RANKING
        };
        let other_filters = LeaderboardCandidateRanking {
            filters: ("", "arn:aws:sagemaker:us-west-2:000000000000:hub-content/h/JsonDoc/c"),
            ..RANKING
        };
        let cases: &[(&str, &str, &LeaderboardCandidateRanking<'_>, &[&str], &str)] = &[
            (
                "a token that is not this listing's encoding",
                "not-a-token",
                &RANKING,
                &RANKED,
                LEADERBOARD_CANDIDATE_TOKEN_UNSUPPORTED,
            ),
            (
                "an empty token",
                "",
                &RANKING,
                &RANKED,
                LEADERBOARD_CANDIDATE_TOKEN_UNSUPPORTED,
            ),
            (
                "the bare boundary the other listings page by",
                &hex::encode("d"),
                &RANKING,
                &RANKED,
                LEADERBOARD_CANDIDATE_TOKEN_UNSUPPORTED,
            ),
            (
                "a token of this listing's with a digit changed",
                &tampered,
                &RANKING,
                &RANKED,
                LEADERBOARD_CANDIDATE_TOKEN_UNSUPPORTED,
            ),
            (
                "issued for another leaderboard",
                &issued,
                &other_leaderboard,
                &RANKED,
                LEADERBOARD_CANDIDATE_TOKEN_CONTEXT,
            ),
            (
                "issued for the other sort order",
                &issued,
                &other_order,
                &RANKED,
                LEADERBOARD_CANDIDATE_TOKEN_CONTEXT,
            ),
            (
                "issued for another SortBy",
                &issued,
                &other_sort,
                &RANKED,
                LEADERBOARD_CANDIDATE_TOKEN_CONTEXT,
            ),
            (
                "issued for another SortMetric",
                &issued,
                &other_metric,
                &RANKED,
                LEADERBOARD_CANDIDATE_TOKEN_CONTEXT,
            ),
            (
                "issued for another filter set",
                &issued,
                &other_filters,
                &RANKED,
                LEADERBOARD_CANDIDATE_TOKEN_CONTEXT,
            ),
            (
                "issued for a boundary the ranking no longer holds",
                &issued,
                &RANKING,
                &["c", "b", "a"],
                LEADERBOARD_CANDIDATE_TOKEN_CONTEXT,
            ),
        ];
        for (case, token, ranking, ranked, expected) in cases {
            let held = leaderboard_candidate_page(ranked, Some(1), Some(token), 20, ranking);
            assert_eq!(
                held.map(|(page, _)| page),
                Err(*expected),
                "case {case:?}: expected that refusal"
            );
        }
        // The same token under the SAME ranking continues the walk rather than being refused.
        let (page, _) = leaderboard_candidate_page(&RANKED, Some(1), Some(&issued), 20, &RANKING)
            .expect("case \"the same ranking\": the token continues the walk");
        assert_eq!(
            page,
            vec!["c".to_string()],
            "case \"the same ranking\": expected the page after the boundary, got {page:?}"
        );
    }
}
