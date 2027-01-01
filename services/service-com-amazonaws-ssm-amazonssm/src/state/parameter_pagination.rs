// SPDX-License-Identifier: CC0-1.0

//! The continuation tokens this service's paginated reads hand out.
//!
//! Parameter Store's reads are where this lives (their own [`PagedRead`] scopes are below),
//! and the mint and decode of an authenticated cursor are written here ONCE
//! ([`scoped_page_token`], [`scoped_page_cursor`]) for every plane of this service that hands
//! one out — the compliance read of [`super::compliance_items`] among them — so two reads
//! cannot disagree about a token's form.
//!
//! A `NextToken` is opaque: the position travels INSIDE the token, and there is no page
//! kept on the side to look it up in. A read that only checks the token's SHAPE therefore
//! honours any value of that shape — a caller that corrupts, truncates or reuses a stale
//! token gets a page it was never offered and silently restarts the scan — while what the
//! API documents for such a value is `InvalidNextToken`.
//!
//! So a token carries an authenticator over its own cursor, computed under a secret this
//! store draws from the system's randomness and never reveals
//! ([`::service_common::page_tokens::PageTokenKey`], the workspace's one reading of that):
//! the cursor stays readable by the read that minted it, and no caller can produce a
//! cursor the key authenticates. The cursor also names WHICH read minted it, so a token a
//! hierarchy read handed out does not resume a metadata describe at the same name.
//!
//! ## A cursor is bound to its QUERY
//!
//! A position means something only under the query conditions the walk was planned from: the
//! same name is at a different place in the sequence once the hierarchy, the filters or the
//! sharing the read asks about change. So the cursor of a parameter read also carries the
//! IDENTITY of the query that minted it ([`query_identity`]), and the read honours a token
//! only while the request repeats that query — a paginating client that moves its filter
//! mid-walk is refused ([`TokenRefusal`]) rather than served one page stitched from two
//! queries, which would duplicate or skip rows with no signal at all.

pub use ::service_common::page_tokens::PageTokenKey;

/// The byte a cursor puts between its fields — the read it was minted for, the query it was
/// minted under and the position it names. A unit separator is in no parameter name (a name
/// carries only `a-zA-Z0-9_.-` and the `/` separator), in no version number and in no query
/// identity (hex), so the fields ahead of the position are split off exactly.
pub const CURSOR_SEPARATOR: char = '\u{1f}';

/// Which paginated read of Parameter Store a token was minted for.
///
/// Each read walks its own sequence — the parameters of a hierarchy, the parameters of a
/// Region, the versions of one parameter — so a position means something different in each
/// and a token is honoured only by the read that issued it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagedRead {
    /// `GetParametersByPath`, which resumes at a parameter name.
    Hierarchy,
    /// `DescribeParameters`, which resumes at a parameter name.
    Metadata,
    /// `GetParameterHistory`, which resumes at a version number.
    History,
}

impl PagedRead {
    /// How this read names itself inside a cursor: the operation's own name, so two reads
    /// never agree on a cursor by accident.
    const fn scope(self) -> &'static str {
        match self {
            Self::Hierarchy => "GetParametersByPath",
            Self::Metadata => "DescribeParameters",
            Self::History => "GetParameterHistory",
        }
    }
}

/// The `NextToken` that resumes `read` under `query` AFTER `resume_after`: the authenticated
/// bytes of the cursor, hex-encoded.
///
/// `resume_after` is the LAST entry the page this token is handed out with served, never the
/// one that was waiting behind it ([`already_served`]); `query` is the identity of the query
/// conditions this page was served under ([`query_identity`]), which the resume is held to.
///
/// The position is not hidden — a continuation token is opaque, not confidential — and
/// nothing about it has to be: what a caller cannot do is produce the authenticator for a
/// position of its own.
pub fn page_token(key: &PageTokenKey, read: PagedRead, query: &str, resume_after: &str) -> String {
    scoped_page_token(
        key,
        read.scope(),
        &format!("{query}{CURSOR_SEPARATOR}{resume_after}"),
    )
}

/// The identity of ONE query: a value that is equal for two requests asking the same
/// question of a paginated read and different for any pair that does not.
///
/// `conditions` are the request members that PLAN the walk — the hierarchy, the filters, the
/// name whose versions are walked — each as the read resolved it. They are digested rather
/// than carried in the clear so a caller-supplied value cannot grow a cursor without bound or
/// carry the separator the cursor's own fields are split on, and each one is written behind
/// its own length so two different condition lists cannot render to one identity.
pub fn query_identity<'a>(conditions: impl IntoIterator<Item = &'a str>) -> String {
    use ::sha2::Digest;

    let mut digest = ::sha2::Sha256::new();
    for condition in conditions {
        digest.update((condition.len() as u64).to_be_bytes());
        digest.update(condition.as_bytes());
    }
    ::hex::encode(digest.finalize())
}

/// The `NextToken` that resumes the read named `scope` AFTER `resume_after`: the
/// authenticated bytes of the cursor, hex-encoded.
///
/// THE ONE mint of an authenticated cursor in this crate, which [`page_token`] and the
/// paginated reads of the other planes of this service (the compliance read,
/// [`super::compliance_items`]) both go through: the separator, the scope and the rendering
/// are written once, so two reads cannot disagree about the form of a token or about what
/// their scopes mean.
pub fn scoped_page_token(key: &PageTokenKey, scope: &str, resume_after: &str) -> String {
    ::hex::encode(key.mint(&format!("{scope}{CURSOR_SEPARATOR}{resume_after}")))
}

/// Whether `position` is one a resume after `resume_after` has already served, so the walk
/// steps over it.
///
/// A page's token names the last entry THAT page served, so the next page continues
/// STRICTLY after it: the walk resumes from the cut the previous page left rather than from
/// a position fixed while that page was served. An entry the store gained between the two
/// calls, at a position after that cut, is therefore reported rather than stepped over,
/// while nothing the previous pages reported is reported twice. `None` resumes nothing, so
/// every position is still waiting — the first page of the read.
///
/// The one reading of what a resume has behind it, shared by the paginated parameter reads,
/// whichever total order each walks: a parameter name for the metadata describe and the
/// hierarchy read, a version number for the version history.
pub fn already_served<T: PartialOrd + ?Sized>(resume_after: Option<&T>, position: &T) -> bool {
    resume_after.is_some_and(|cut| position <= cut)
}

/// How the Parameter Store reads that serve parameter VALUES state a `NextToken` they did
/// not issue: the class's one sentence, naming the value that was offered as a token.
///
/// `InvalidNextToken` models an OPTIONAL `Message`
/// (`smithy_query(query="shape",shape="InvalidNextToken")`), and the hierarchy read
/// ([`PagedRead::Hierarchy`]) and the version history ([`PagedRead::History`]) fill it with
/// this single sentence: fixed text and ONE variable part, the rejected value copied out of
/// the request exactly as it arrived. A client therefore reads WHICH cursor was refused
/// — the diagnostic a bare code cannot carry — and a paginator that corrupted or reused a
/// token can name it in the failure it raises.
///
/// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, units
/// `ssm.get-parameters-by-path-rejects-unissued-next-token`,
/// `ssm.get-parameters-by-path-pagination-token-exactness`,
/// `ssm.get-parameter-history-rejects-unissued-next-token` and
/// `ssm.parameter-history-rejects-an-unissued-token-while-issued-tokens-page-versions-in-order`):
/// each of those reads refuses such a token 400 `InvalidNextToken` beside this sentence,
/// with the request's own token in it.
///
/// The metadata describe ([`PagedRead::Metadata`]) words the same class with NO message
/// member at all ([`crate::state::UNISSUED_NEXT_TOKEN`], its own recorded refusal), so this
/// wording is each read's own rather than the service's: written here once so the two reads
/// that do word it cannot word it differently.
pub fn unissued_next_token_message(token: &str) -> String {
    format!("The following token is invalid: {token}.")
}

/// Why a parameter read will not resume from the `NextToken` it was handed.
///
/// The three are different facts about the value, and the API words them differently
/// ([`next_token_refusal_message`]): one no page of this store ever carried, one another
/// read's page carried, and one a page of THIS read carried under other query conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenRefusal {
    /// A value this store minted no cursor for at all: not hex, too short to carry an
    /// authenticator, or carrying one that does not match the cursor it travels with.
    NotIssued,
    /// A cursor of this store minted for ANOTHER paginated read, so the position it names is
    /// a position in another sequence.
    AnotherRead,
    /// A cursor of THIS read, minted under other query conditions.
    AnotherQuery,
}

/// The position a `NextToken` resumes `read` at under `query`, or why it resumes nothing.
pub fn page_cursor(
    key: &PageTokenKey,
    read: PagedRead,
    query: &str,
    token: &str,
) -> Result<String, TokenRefusal> {
    let Some(cursor) = scoped_page_cursor(key, read.scope(), token) else {
        // Either no cursor of this store at all, or one minted for another read: the two are
        // told apart by whether the key authenticates the value.
        return Err(match ::hex::decode(token)
            .ok()
            .and_then(|bytes| key.cursor_of(&bytes))
        {
            Some(_) => TokenRefusal::AnotherRead,
            None => TokenRefusal::NotIssued,
        });
    };
    // A cursor of a read that binds its query carries the identity ahead of the position; one
    // without that field was minted by a read of another plane of this store.
    let Some((minted_under, position)) = cursor.split_once(CURSOR_SEPARATOR) else {
        return Err(TokenRefusal::AnotherRead);
    };
    if minted_under != query {
        return Err(TokenRefusal::AnotherQuery);
    }
    Ok(position.to_string())
}

/// How a parameter read words `refusal` over the value `token` it was handed: the `Message`
/// of its `InvalidNextToken`, or `None` for a refusal this read states with no message member
/// at all.
///
/// Written once for the three reads, so two of them cannot word one class differently: a
/// token no page of this store carried is each read's own wording (the sentence that names the
/// refused value, [`unissued_next_token_message`], or nothing at all,
/// [`crate::state::UNISSUED_NEXT_TOKEN`]), while a token that came from a page — of another
/// read, or of this one under other conditions — is refused for the QUERY it does not match
/// ([`INCOMPATIBLE_QUERY_CONDITIONS`], [`INCONSISTENT_QUERY_CONDITION`]).
pub fn next_token_refusal_message(
    read: PagedRead,
    refusal: TokenRefusal,
    token: &str,
) -> Option<String> {
    match refusal {
        TokenRefusal::NotIssued => match read {
            PagedRead::Metadata => crate::state::UNISSUED_NEXT_TOKEN,
            PagedRead::Hierarchy | PagedRead::History => {
                Some(unissued_next_token_message(token))
            }
        },
        TokenRefusal::AnotherRead => Some(INCOMPATIBLE_QUERY_CONDITIONS.to_string()),
        TokenRefusal::AnotherQuery => Some(INCONSISTENT_QUERY_CONDITION.to_string()),
    }
}

/// How a parameter read states a `NextToken` that came from a page of ANOTHER read: fixed
/// text with no variable parts, and nothing of the caller's value echoed back.
///
/// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, unit
/// `ssm.get-parameters-by-path-parameter-history-token-rejected`): a token a version history
/// handed out and sent to the hierarchy read is refused 400 `InvalidNextToken` beside this
/// sentence.
pub const INCOMPATIBLE_QUERY_CONDITIONS: &str =
    "NextToken is incompatible with the provided query conditions.";

/// How a parameter read states a `NextToken` of its OWN that was minted under other query
/// conditions: fixed text with no variable parts.
///
/// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, units
/// `ssm.describe-parameters-token-sent-with-another-path-filter-rejected` and
/// `ssm.get-parameters-by-path-token-sent-with-another-path-rejected`): a token minted under
/// one hierarchy and re-sent under another is refused 400 `InvalidNextToken` beside this
/// sentence, and the token still finishes its own walk afterwards — a refusal consumes
/// nothing, the position travelling inside the token rather than being held here.
pub const INCONSISTENT_QUERY_CONDITION: &str = "Query condition is inconsistent with the one \
     that generated this token or the records no longer exist.";

/// The position a `NextToken` resumes the read named `scope` at, or `None` for any value THIS
/// store did not mint for THAT scope — the decode half of [`scoped_page_token`], and the one
/// place a token of this crate is read.
pub fn scoped_page_cursor(key: &PageTokenKey, scope: &str, token: &str) -> Option<String> {
    let cursor = key.cursor_of(&::hex::decode(token).ok()?)?;
    let (minted_for, position) = cursor.split_once(CURSOR_SEPARATOR)?;
    (minted_for == scope).then(|| position.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A position round-trips through the read that minted it under the query that minted
    /// it, and through nothing else: not another read, not another query, not another
    /// store's key, and not a value a caller assembled.
    #[test]
    fn a_position_round_trips_only_through_the_read_that_minted_it() {
        let key = PageTokenKey::new();
        let other_store = PageTokenKey::new();
        let reads = [PagedRead::Hierarchy, PagedRead::Metadata, PagedRead::History];
        let query = query_identity(["/Dev", "false"]);
        let another_query = query_identity(["/Prod", "false"]);
        // The forms a Parameter Store cursor carries: a top-level name, a hierarchy path,
        // a version number, and the empty position.
        for position in ["MyParameter", "Dev/DBServer", "7", ""] {
            for read in reads {
                let token = page_token(&key, read, &query, position);
                assert_eq!(
                    page_cursor(&key, read, &query, &token).as_deref(),
                    Ok(position),
                    "case {read:?} at {position:?}: did not round-trip"
                );
                assert_eq!(
                    page_cursor(&other_store, read, &query, &token),
                    Err(TokenRefusal::NotIssued),
                    "case {read:?} at {position:?}: another store's key must not decode it"
                );
                assert_eq!(
                    page_cursor(&key, read, &another_query, &token),
                    Err(TokenRefusal::AnotherQuery),
                    "case {read:?} at {position:?}: another query must not resume from it"
                );
                for another in reads.iter().filter(|another| **another != read) {
                    assert_eq!(
                        page_cursor(&key, *another, &query, &token),
                        Err(TokenRefusal::AnotherRead),
                        "case {read:?} at {position:?}: {another:?} must not resume from it"
                    );
                }
            }
        }

        // Values of a caller's own making, including the position in the clear and a
        // minted token with one byte changed.
        let minted = page_token(&key, PagedRead::Hierarchy, &query, "Dev/DBServer");
        let mut tampered = minted.clone();
        tampered.replace_range(0..1, if minted.starts_with('a') { "b" } else { "a" });
        for (case, token) in [
            ("empty", String::new()),
            ("prose", "not-a-real-token".to_string()),
            ("the position in the clear", "Dev/DBServer".to_string()),
            ("hex that carries no authenticator", "abcdef".to_string()),
            ("a minted token with a byte changed", tampered),
        ] {
            assert_eq!(
                page_cursor(&key, PagedRead::Hierarchy, &query, &token),
                Err(TokenRefusal::NotIssued),
                "case {case:?}: expected no cursor for {token:?}"
            );
        }

        // A cursor another plane of this store minted carries no query at all, so a
        // parameter read reads it as a position in another read's sequence.
        let elsewhere = scoped_page_token(&key, "ListDocuments", "a-document");
        assert_eq!(
            page_cursor(&key, PagedRead::Hierarchy, &query, &elsewhere),
            Err(TokenRefusal::AnotherRead),
            "case \"another plane's cursor\": expected it to resume no parameter read"
        );
    }

    /// Two requests asking the same question are one query, and any difference in the
    /// conditions that plan the walk is another.
    #[test]
    fn a_query_identity_follows_the_conditions_the_walk_is_planned_from() {
        // (case, the conditions, whether they are the same query as the first row)
        let rows: &[(&str, &[&str], bool)] = &[
            ("the conditions themselves", &["/Dev", "false", "Type"], true),
            (
                "the same conditions again",
                &["/Dev", "false", "Type"],
                true,
            ),
            ("another hierarchy", &["/Prod", "false", "Type"], false),
            ("another flag", &["/Dev", "true", "Type"], false),
            ("another filter", &["/Dev", "false", "KeyId"], false),
            ("one condition fewer", &["/Dev", "false"], false),
            ("one condition more", &["/Dev", "false", "Type", ""], false),
            // Two lists whose concatenations agree are still two queries: each condition
            // is digested behind its own length.
            ("the same text, split elsewhere", &["/De", "vfalse", "Type"], false),
        ];
        let first = query_identity(rows[0].1.iter().copied());
        for (case, conditions, same) in rows {
            let identity = query_identity(conditions.iter().copied());
            assert_eq!(
                identity == first,
                *same,
                "case {case:?}: expected same-query={same}, got {identity:?} against {first:?}"
            );
        }
    }

    /// A resume has the entries up to and including the cut behind it, and everything after
    /// the cut still waiting — in both total orders a parameter read walks.
    #[test]
    fn a_resume_continues_strictly_after_the_entry_its_cut_names() {
        // (case, the cut, the position, whether the position is already served)
        let names: &[(&str, Option<&str>, &str, bool)] = &[
            ("no cut at all", None, "Dev/DBServer", false),
            ("the cut itself", Some("Dev/DBServer"), "Dev/DBServer", true),
            ("before the cut", Some("Dev/DBServer"), "Dev/A", true),
            ("after the cut", Some("Dev/DBServer"), "Dev/E", false),
            ("a deeper name under the cut", Some("Dev"), "Dev/A", false),
        ];
        for (case, cut, position, served) in names {
            assert_eq!(
                already_served(*cut, *position),
                *served,
                "case {case:?}: expected {position:?} after cut {cut:?} to be served={served}"
            );
        }

        // (case, the cut, the version, whether the version is already served)
        let versions: &[(&str, Option<i64>, i64, bool)] = &[
            ("no cut at all", None, 1, false),
            ("the cut itself", Some(2), 2, true),
            ("before the cut", Some(2), 1, true),
            ("after the cut", Some(2), 3, false),
        ];
        for (case, cut, version, served) in versions {
            assert_eq!(
                already_served(cut.as_ref(), version),
                *served,
                "case {case:?}: expected version {version} after cut {cut:?} to be \
                 served={served}"
            );
        }
    }
}
