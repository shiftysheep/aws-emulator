// SPDX-License-Identifier: CC0-1.0

//! One page of a listing, and the continuation token that resumes after it.
//!
//! Every paged listing of this service goes through [`page`], so one rule decides what a
//! `NextToken` means: which listing, over which scope, it names a position in
//! ([`Listing`]), how it is written and read ([`encode_page_token`],
//! [`decode_page_token`]), and the refusal a value no listing minted earns
//! ([`PageError`], rendered by [`page_validation_exception`]).
//!
//! A token is authenticated under the secret the STORE drew when it was created, through
//! the workspace's one reading of a page token ([`::service_common::page_tokens`]): what
//! this module adds is the scope a position belongs to ([`Listing::token_prefix`]) and the
//! opaque spelling this service has always written its tokens in (lower-case hexadecimal).

use super::*;

pub use ::service_common::page_tokens::PageTokenKey;

/// One page of a listing: the items on it, and the token that resumes after them.
#[derive(Debug)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_token: Option<String>,
}

/// Why a listing refused its paging arguments.
#[derive(Debug)]
pub enum PageError {
    /// `NextToken` was not a token this listing, over the scope the request named,
    /// handed out.
    InvalidToken(String),
}

/// Which listing, taken over which scope, a continuation token belongs to.
///
/// A token is opaque to a client, but it still names a position in ONE listing taken over
/// ONE scope: its key is an item key of that listing, and it locates an item only among
/// the items that scope reports. A token handed out by another listing, whose keys mean
/// something else, or by the same listing over another scope, where the same key names a
/// position among other items, must therefore be refused rather than resumed from — so
/// the listing AND the values that narrow it are both part of what the token marks
/// ([`Listing::token_prefix`]).
///
/// What narrows a listing is the regional endpoint it was taken at, since every record of
/// this service belongs to one Region, plus the parent record or records the request
/// named, plus any other member that selects WHICH of that parent's records the listing
/// reports at all — a listing MODE that collapses several records down to one of each
/// kind reports a set the other mode's own records sort inside, so a key the collapsed
/// walk handed out names a position with uncollapsed records BELOW it that the other mode
/// owes the caller. A `Filters` member is NOT part of it: a filter is the caller's own
/// predicate on each item, re-stated on every page of the walk it belongs to, and it drops
/// items from a listing without changing the key order of the ones it keeps, so a key
/// still names the same position and a walk that keeps its filters still reports every
/// matching item exactly once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listing<'a> {
    /// `ListApplications`, whose keys are `ApplicationId`s, over one Region.
    Applications { region: &'a str },
    /// `ListComponents`, whose keys are (`ApplicationId`, `ComponentId`) pairs
    /// ([`StoredComponent::page_key`]), over one Region and the one application the
    /// request named, if any.
    Components {
        region: &'a str,
        application_id: Option<&'a str>,
    },
    /// `ListDatabases`, whose keys are (`ApplicationId`, `DatabaseId`) pairs
    /// ([`ApplicationDatabase::page_key`]), over one Region and the application and
    /// component the request named, if any.
    Databases {
        region: &'a str,
        application_id: Option<&'a str>,
        component_id: Option<&'a str>,
    },
    /// `ListOperations`, whose keys are `OperationId`s, over the one application of one
    /// Region the request named.
    Operations {
        region: &'a str,
        application_id: &'a str,
    },
    /// `ListConfigurationCheckOperations`, whose keys are `OperationId`s, over the one
    /// application of one Region the request named AND the listing mode it was taken in.
    ///
    /// `latest_per_check` is the mode the handler selected the records under
    /// ([`RegionState::configuration_check_operations_for`]): `true` collapses the runs of
    /// each `ConfigurationCheckType` down to the most recently started one, `false`
    /// reports every run. The two modes therefore report different record sets over the
    /// same key order, so the mode is part of what a token marks rather than something a
    /// later call may change under it. It is carried as the boolean the handler itself
    /// selected by, so a request that leaves the member to its default and one that spells
    /// that default out are one scope.
    ConfigurationCheckOperations {
        region: &'a str,
        application_id: &'a str,
        latest_per_check: bool,
    },
    /// `ListConfigurationCheckDefinitions`, whose keys are `ConfigurationCheckType`s.
    /// The catalogue is the service's own, which neither a Region nor a record narrows,
    /// so this listing has one scope.
    ConfigurationCheckDefinitions,
    /// `ListOperationEvents`, whose keys are [`OperationEventRecord::page_key`]s, over
    /// the one operation record of one Region the request named.
    OperationEvents {
        region: &'a str,
        operation_id: &'a str,
    },
    /// `ListSubCheckResults`, whose keys are `SubCheckResultId`s, over the one
    /// configuration check operation of one Region the request named.
    SubCheckResults {
        region: &'a str,
        operation_id: &'a str,
    },
    /// `ListSubCheckRuleResults`, whose keys are `RuleResultId`s, over the one sub-check
    /// result of one Region the request named.
    SubCheckRuleResults {
        region: &'a str,
        sub_check_result_id: &'a str,
    },
}

/// How [`Listing::token_prefix`] writes a narrowing value a request did NOT carry — an
/// optional `ApplicationId` or `ComponentId` left out, which widens the listing to every
/// record of its Region. It is distinct from every present value, which is written with
/// its length first, because no id the model admits is empty.
const ABSENT_SCOPE_VALUE: &str = "-";

/// How [`Listing::token_prefix`] writes the listing mode that collapses the runs of each
/// check down to the latest one, and the mode that reports every run
/// ([`Listing::ConfigurationCheckOperations`]). The two are written as the scope values
/// they are rather than as the mode names the model spells, since what the token is bound
/// to is the record set the listing was taken over.
const LATEST_PER_CHECK_SCOPE_VALUE: &str = "latest-per-check";
const ALL_OPERATIONS_SCOPE_VALUE: &str = "all-operations";

impl<'a> Listing<'a> {
    /// Marks a continuation token as this listing KIND's, and at which version it was
    /// issued.
    ///
    /// Long enough on its own that the hex rendering of any token satisfies the model's
    /// `NextToken` pattern (`^.{16,2048}$`, so at least 16 characters), as the
    /// authenticator every token carries ahead of its cursor does too.
    const fn kind_marker(self) -> &'static str {
        match self {
            Self::Applications { .. } => "ssmsap:applications:v1:",
            Self::Components { .. } => "ssmsap:components:v1:",
            Self::Databases { .. } => "ssmsap:databases:v1:",
            Self::Operations { .. } => "ssmsap:operations:v1:",
            Self::ConfigurationCheckOperations { .. } => "ssmsap:check-operations:v1:",
            Self::ConfigurationCheckDefinitions => "ssmsap:check-definitions:v1:",
            Self::OperationEvents { .. } => "ssmsap:operation-events:v1:",
            Self::SubCheckResults { .. } => "ssmsap:sub-check-results:v1:",
            Self::SubCheckRuleResults { .. } => "ssmsap:rule-results:v1:",
        }
    }

    /// The values that narrow what this listing reports, in a fixed order per kind: the
    /// Region the request was signed for and the parent record or records it named, each
    /// `None` when the request carried none.
    fn scope(self) -> Vec<Option<&'a str>> {
        match self {
            Self::Applications { region } => ::std::vec![Some(region)],
            Self::Components {
                region,
                application_id,
            } => ::std::vec![Some(region), application_id],
            Self::Databases {
                region,
                application_id,
                component_id,
            } => ::std::vec![Some(region), application_id, component_id],
            Self::Operations {
                region,
                application_id,
            } => ::std::vec![Some(region), Some(application_id)],
            Self::ConfigurationCheckOperations {
                region,
                application_id,
                latest_per_check,
            } => ::std::vec![
                Some(region),
                Some(application_id),
                Some(if latest_per_check {
                    LATEST_PER_CHECK_SCOPE_VALUE
                } else {
                    ALL_OPERATIONS_SCOPE_VALUE
                }),
            ],
            Self::ConfigurationCheckDefinitions => Vec::new(),
            Self::OperationEvents {
                region,
                operation_id,
            }
            | Self::SubCheckResults {
                region,
                operation_id,
            } => ::std::vec![Some(region), Some(operation_id)],
            Self::SubCheckRuleResults {
                region,
                sub_check_result_id,
            } => ::std::vec![Some(region), Some(sub_check_result_id)],
        }
    }

    /// What every token of this listing, over this scope, carries ahead of its key: the
    /// kind's own marker and then each of its narrowing values ([`Listing::scope`]).
    ///
    /// Each present value is written with its byte length first, so the sequence is
    /// self-delimiting and two different scopes cannot spell the same prefix however
    /// their values read — the Region comes from the request's own credential scope, so
    /// it is a value a caller chooses.
    fn token_prefix(self) -> String {
        let mut prefix = self.kind_marker().to_string();
        for value in self.scope() {
            match value {
                Some(value) => prefix.push_str(&format!("{}:{value}", value.len())),
                None => prefix.push_str(ABSENT_SCOPE_VALUE),
            }
        }
        prefix
    }
}

/// Joins the two parts of a composite listing key; see [`composite_page_key`].
///
/// U+0001 is BELOW every byte the modelled id patterns of this service admit: the lowest
/// character any of them allows is `-` (0x2D), in `ApplicationId` (`^[\w\d\.-]+$`) and
/// `ComponentId` (`^[\w\d-]+$`), and `DatabaseId` (`[\w\d]+$`) allows nothing below a
/// digit.
const PAGE_KEY_SEPARATOR: char = '\u{1}';

/// The key a listing ordered by a PAIR of ids is ordered and paged by: the id of the
/// resource the items belong to, then the id of the item within it.
///
/// The two are joined by [`PAGE_KEY_SEPARATOR`], a byte lower than any the modelled id
/// patterns admit, so ordering these keys as strings is the same as ordering by (outer
/// id, inner id) for every pair of ids the model accepts. A separator a pattern DOES
/// admit would not be: with one, an id another is a prefix of sorts AFTER that longer id
/// whenever the longer one continues with a lower character, and the listing would then
/// report the pairs in neither the order it documents nor the order its sibling listings
/// use. That equality is also what makes a `NextToken` resume at the item the previous
/// page stopped at.
pub fn composite_page_key(outer: &str, inner: &str) -> String {
    format!("{outer}{PAGE_KEY_SEPARATOR}{inner}")
}

/// Take one page out of an id-ordered listing.
///
/// `all` is every item that matches the request, paired with the key it is ordered by.
/// The page holds at most `max_results` items starting at `next_token`, and carries a
/// token only when further items remain — so a caller that follows tokens to exhaustion
/// sees every item exactly once and the paging terminates. `listing` is which listing,
/// over which scope, the token belongs to, so a token one listing issued is not resumed
/// from by another, nor by the same listing over another scope, where its key would name
/// a position among other items and silently drop every item sorting below it. `tokens`
/// is the secret the store this listing was taken from authenticates its tokens under
/// ([`ComAmazonawsSsmsapSsmsapState::page_token_key`]), so a value that store did not mint
/// names no position at all.
pub fn page<T>(
    all: Vec<(String, T)>,
    max_results: Option<i32>,
    next_token: Option<&str>,
    listing: Listing<'_>,
    tokens: PageTokenKey,
) -> Result<Page<T>, PageError> {
    let start = match next_token {
        None => None,
        Some(token) => Some(
            decode_page_token(token, listing, tokens)
                .ok_or_else(|| PageError::InvalidToken(token.to_string()))?,
        ),
    };
    // `MaxResults` carries `@range(1..50)`, so the boundary validator has already
    // refused anything outside it; an absent `MaxResults` takes the largest page the
    // range allows, and the `clamp` keeps that true however the range is read.
    let limit = max_results.unwrap_or(MAX_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE) as usize;

    let mut rest = all
        .into_iter()
        .skip_while(|(key, _)| start.as_deref().is_some_and(|from| key.as_str() < from));
    let items: Vec<T> = rest.by_ref().take(limit).map(|(_, item)| item).collect();
    // The token names the first item NOT on this page, so the next call resumes at it.
    let next_token = rest
        .next()
        .map(|(key, _)| encode_page_token(&key, listing, tokens));
    Ok(Page { items, next_token })
}

/// Render a paging refusal as this service's modelled `ValidationException`, naming
/// the member that was wrong so the caller can fix the request from the text alone.
pub fn page_validation_exception(error: &PageError) -> ValidationException {
    match error {
        PageError::InvalidToken(token) => {
            validation(format!("NextToken {token} is not a valid pagination token"))
        }
    }
}

impl ComAmazonawsSsmsapSsmsapState {
    /// The secret THIS store's continuation tokens are authenticated under.
    ///
    /// Handed back by value (the key is `Copy`), so a listing takes it off the store and
    /// goes on to borrow the records it is about to report in the same call.
    pub fn page_token_key(&self) -> PageTokenKey {
        self.page_tokens
    }
}

/// Encode a listing key as the opaque `NextToken` that listing hands out.
///
/// The key is written behind the listing's own version marker and the scope the listing
/// was taken over, and the two are authenticated under the issuing store's secret
/// ([`PageTokenKey::mint`]) before hex-encoding, so the token is opaque to a client (it is
/// not the resource id it was built from) AND a value this listing over this scope did not
/// hand out is refused rather than resumed from: the authenticator is the part of the token
/// no caller can produce, so what resumes a page is a position this listing itself minted
/// rather than any value shaped like one it minted. It stays a pure
/// function of the key, the scope and the store's secret, so one position has one token and
/// no per-token cursor is held server-side.
///
/// One position has exactly ONE token: `::hex::encode` renders the bytes in lower-case hex
/// and nothing else, so any other rendering of the same bytes is a value no caller was
/// ever handed ([`decode_page_token`] refuses it).
fn encode_page_token(key: &str, listing: Listing<'_>, tokens: PageTokenKey) -> String {
    ::hex::encode(tokens.mint(&format!("{}{key}", listing.token_prefix())))
}

/// The inverse of [`encode_page_token`]; `None` for anything this store, through this
/// listing, over this scope, did not issue.
///
/// Three things make a value one that was handed out, and a token is read by checking each.
/// Its SPELLING: `::hex::decode` reads renderings [`encode_page_token`] never writes — the
/// upper-case and mixed-case digits beside the lower-case ones `::hex::encode` emits — so
/// only the rendering this service writes is kept. Its AUTHENTICATOR, which
/// [`PageTokenKey::cursor_of`] verifies against the cursor it travels with under the secret
/// the store drew: that is what no caller can produce, so a value assembled, mutated or
/// truncated by one carries no cursor at all, and neither does a token another store minted
/// (another emulator process, a restarted one). And its SCOPE: the cursor begins with the
/// marker of this listing over the scope the request named ([`Listing::token_prefix`]), so
/// what is left of it is a key of THESE items, rather than a position among other ones.
fn decode_page_token(token: &str, listing: Listing<'_>, tokens: PageTokenKey) -> Option<String> {
    let bytes = ::hex::decode(token).ok()?;
    if ::hex::encode(&bytes) != token {
        return None;
    }
    let cursor = tokens.cursor_of(&bytes)?;
    cursor
        .strip_prefix(&listing.token_prefix())
        .map(str::to_string)
}
