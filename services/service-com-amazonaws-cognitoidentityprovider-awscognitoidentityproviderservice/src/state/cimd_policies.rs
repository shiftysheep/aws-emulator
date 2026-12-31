// SPDX-License-Identifier: CC0-1.0

//! The Client ID Metadata Document (CIMD) policies of a user pool: the record a
//! create stores, the views every read of one renders, and the id a stored
//! policy is minted under.
//!
//! A policy belongs to one app client of the pool it was created in — "the ID of
//! the app client that you want to associate with the CIMD policy"
//! (`CreateCIMDPolicy.ClientId`) — and holds the URL patterns a client ID
//! metadata document URL is accepted against.

use super::*;

/// The most CIMD policies one user pool holds. This emulator keeps a pool's
/// policies in memory, so the store a caller can grow is bounded; the ceiling is
/// far above anything a fixture builds, and a create past it is refused rather
/// than silently dropped.
pub const MAX_CIMD_POLICIES_PER_POOL: usize = 1_000;

/// How many characters a minted `CIMDPolicyId` carries: `CIMDPolicyIdType` is
/// modelled with length 1..64 and the expression `^[a-z0-9]+$`
/// (`smithy_query(query="shape",shape="CIMDPolicyIdType")`), so the id is a
/// fixed-width run of lowercase hexadecimal — the whole hex of one v4 UUID —
/// which satisfies both.
const CIMD_POLICY_ID_LENGTH: usize = 32;

/// A fresh `CIMDPolicyId`, drawn from the same randomness every other minted
/// value of this service draws on ([`random_token`]), so nothing here is a
/// hand-rolled generator.
pub fn new_cimd_policy_id() -> String {
    random_token(CIMD_POLICY_ID_LENGTH)
}

/// The sentence every CIMD policy lookup that resolves nothing answers.
///
/// A CIMD policy is addressed by the PAIR `UserPoolId` + `CIMDPolicyId`, so the
/// refusal names both, exactly as the lookups of the other resources addressed by
/// a pair word theirs ([`app_client_not_found_in_pool_message`],
/// [`identity_provider_not_found_message`]): the fixed text is `CIMD policy `,
/// ` does not exist in user pool ` and the trailing `.`, and the two variable
/// parts are the `CIMDPolicyId` and the `UserPoolId` the REQUEST carried, never a
/// value read out of the store. One sentence therefore covers an id nothing was
/// ever minted under, one already deleted and one stored in another pool.
pub fn cimd_policy_not_found_message(cimd_policy_id: &str, user_pool_id: &str) -> String {
    format!("CIMD policy {cimd_policy_id} does not exist in user pool {user_pool_id}.")
}

/// The cache duration a CIMD policy holds when the write that stored it carried
/// none: "The value must be between 86,400 seconds (one day) and 31,556,952
/// seconds (one year)" (`CreateCIMDPolicy.CacheDuration`), and a policy created
/// without one caches for the shortest lifetime that member admits — one day,
/// the lower bound of `CacheDurationType`
/// (`smithy_query(query="shape",shape="CacheDurationType")`).
pub const DEFAULT_CIMD_CACHE_DURATION_SECONDS: i32 = 86_400;

/// The sentence a URL pattern that wildcards both the host and the path is
/// refused with.
///
/// The fixed text is `'`, `' is not a valid CIMD policy URL pattern`; the one
/// variable part is the offending pattern, quoted as the REQUEST spelled it.
pub fn invalid_cimd_url_pattern_message(url_pattern: &str) -> String {
    format!("'{url_pattern}' is not a valid CIMD policy URL pattern")
}

/// The first entry of `url_patterns` this service cannot accept as a CIMD policy
/// URL pattern, or `None` when every entry leaves a host a client ID metadata
/// document could be retrieved from.
///
/// Checked by every write that stores URL patterns, before anything is persisted.
pub fn first_invalid_cimd_url_pattern(url_patterns: &[String]) -> Option<&String> {
    url_patterns
        .iter()
        .find(|pattern| !is_valid_cimd_url_pattern(pattern))
}

/// Whether one URL pattern wildcards a part of the URL this service can resolve a
/// client ID metadata document against.
///
/// `URLPatternType` admits the `*` character anywhere in the pattern
/// (`^https://[!$-;=@-\[\]_a-z~]+$`) and "patterns can contain the `*` wildcard
/// character" (`CreateCIMDPolicy.URLPatterns`), so a pattern may wildcard the host
/// it fetches the document FROM, or the path it fetches ON that host — but not
/// both at once: a pattern that leaves both open names no host to retrieve a
/// document from, and is invalid however its wildcards are placed within each
/// part.
fn is_valid_cimd_url_pattern(url_pattern: &str) -> bool {
    // The scheme is fixed by the modelled expression; a pattern that does not
    // carry it never reaches this check.
    let authority_and_path = match url_pattern.strip_prefix("https://") {
        Some(rest) => rest,
        None => return false,
    };
    let (host, path) = match authority_and_path.find('/') {
        Some(slash) => authority_and_path.split_at(slash),
        None => (authority_and_path, ""),
    };

    !(host.contains('*') && path.contains('*'))
}

/// The most client ID metadata document URLs one CIMD policy holds.
///
/// `ClientMetadataURLListType` is modelled with length 0..60
/// (`smithy_query(query="shape",shape="ClientMetadataURLListType")`), and
/// `ListClientMetadataURLs` reports that list, so a policy reports at most 60
/// URLs however many a client presents — the ceiling this store keeps a policy's
/// received URLs under.
pub const MAX_CLIENT_METADATA_URLS_PER_POLICY: usize = 60;

/// The scheme a client ID metadata document URL carries, and the length one may
/// hold: `MetadataURLType` is modelled with length 12..256 and the expression
/// `^https://[^\s]+$`
/// (`smithy_query(query="shape",shape="ClientMetadataURLType",member="URL")`), so
/// a value outside that shape is no such URL at all.
const CLIENT_METADATA_URL_SCHEME: &str = "https://";
/// See [`CLIENT_METADATA_URL_SCHEME`].
const MIN_CLIENT_METADATA_URL_LENGTH: usize = 12;
/// See [`CLIENT_METADATA_URL_SCHEME`].
const MAX_CLIENT_METADATA_URL_LENGTH: usize = 256;

/// Whether `value` is a client ID metadata document URL at all: the shape
/// `MetadataURLType` admits ([`CLIENT_METADATA_URL_SCHEME`]) — an HTTPS URL,
/// carrying no whitespace, inside the modelled length.
///
/// Read of a value a CLIENT presented as its client id, which is where such a
/// URL reaches a user pool, so nothing outside the modelled shape is ever
/// recorded and every URL a policy reports satisfies the member that reports it.
#[must_use]
pub fn is_client_metadata_url(value: &str) -> bool {
    value.len() >= MIN_CLIENT_METADATA_URL_LENGTH
        && value.len() <= MAX_CLIENT_METADATA_URL_LENGTH
        && value.starts_with(CLIENT_METADATA_URL_SCHEME)
        && !value.chars().any(char::is_whitespace)
}

/// Whether the CIMD policy URL pattern `url_pattern` matches the client ID
/// metadata document URL `url`.
///
/// "The HTTPS URL patterns that a client ID metadata document URL must match.
/// Each pattern contains at most one `*` wildcard" (`CIMDPolicyType.URLPatterns`),
/// so a pattern carrying no wildcard matches the one URL it spells, and a pattern
/// carrying one matches a URL that begins and ends with the text around the
/// wildcard. The run the wildcard stands for is at least one character and carries
/// no `/`: it stands WITHIN one component of the URL — inside the authority, or
/// inside one path segment, which is why a pattern may wildcard one of them and not
/// both ([`is_valid_cimd_url_pattern`]) — so a pattern over the host matches no URL
/// that merely carries the host's name further down its path.
/// Where a pattern carries more than the one wildcard the doc admits, the first is
/// the wildcard and the rest is matched as the text it spells.
#[must_use]
pub fn cimd_url_pattern_matches(url_pattern: &str, url: &str) -> bool {
    let Some((before, after)) = url_pattern.split_once('*') else {
        return url_pattern == url;
    };
    if url.len() <= before.len().saturating_add(after.len()) {
        return false;
    }
    if !(url.starts_with(before) && url.ends_with(after)) {
        return false;
    }
    let wildcarded = &url[before.len()..url.len() - after.len()];
    !wildcarded.contains('/')
}

/// One client ID metadata document URL a CIMD policy has received, with the cache
/// state of the document behind it.
#[derive(Debug, Clone)]
pub struct ClientMetadataUrl {
    pub url: String,
    /// When a client metadata document retrieved from this URL was cached —
    /// "the date and time when Amazon Cognito cached the client metadata document
    /// from this URL" (`ClientMetadataURLType.CachedDate`) — and `None` while no
    /// document retrieved from it is held, which is the cache state of a URL that
    /// has been received and whose document has not been retrieved.
    pub cached: Option<SystemTime>,
}

impl ClientMetadataUrl {
    /// The modelled view of this URL, rendered from what is stored.
    ///
    /// The cached document expires `cache_duration` seconds after it was cached:
    /// "the length of time, in seconds, that Amazon Cognito caches a client
    /// metadata document" (`CIMDPolicyType.CacheDuration`) is the duration the
    /// policy this URL was received for holds, so a URL holding no cached
    /// document reports neither date.
    pub fn to_client_metadata_url_type(
        &self,
        cache_duration: i32,
    ) -> crate::ops::types::ClientMetadataURLType {
        let caches_for = Duration::from_secs(u64::try_from(cache_duration).unwrap_or(0));
        crate::ops::types::ClientMetadataURLType {
            url: self.url.clone(),
            cached_date: self.cached.map(to_date_time),
            expiration_date: self
                .cached
                .map(|cached| to_date_time(cached + caches_for)),
        }
    }
}

/// One stored CIMD policy of a user pool: what `CreateCIMDPolicy` persisted and
/// every later read of that policy renders.
#[derive(Debug, Clone)]
pub struct CimdPolicy {
    pub cimd_policy_id: String,
    pub user_pool_id: String,
    /// The app client the policy is associated with. The id is kept even once
    /// that app client is gone, because the policy is still stored and still
    /// reported — only its `ClientId` is then omitted
    /// ([`CimdPolicy::to_cimd_policy_type`]).
    pub client_id: String,
    pub policy_name: String,
    /// The length of time, in seconds, a client metadata document retrieved
    /// through this policy is cached for. Every stored policy has one: a write
    /// that carries no `CacheDuration` leaves the policy caching for
    /// [`DEFAULT_CIMD_CACHE_DURATION_SECONDS`], so every read reports the
    /// effective duration rather than nothing.
    pub cache_duration: i32,
    /// The HTTPS URL patterns a client ID metadata document URL is accepted
    /// against, in the order the write supplied them. `URLPatternListType`
    /// admits 1..5 entries, so a stored policy always holds at least one.
    pub url_patterns: Vec<String>,
    /// The client ID metadata document URLs this policy has RECEIVED, keyed by
    /// the URL itself and so ordered ascending — the stable order
    /// `ListClientMetadataURLs` serves them in and its pagination token indexes
    /// into. A URL enters here when a client presents it as its client id to
    /// this pool's hosted authorization server and the policy holds a pattern it
    /// matches ([`UserPool::receive_client_metadata_url`]); the store is bounded
    /// by [`MAX_CLIENT_METADATA_URLS_PER_POLICY`].
    pub client_metadata_urls: BTreeMap<String, ClientMetadataUrl>,
    pub creation_date: SystemTime,
    pub last_modified_date: SystemTime,
}

impl CimdPolicy {
    /// The modelled view of this policy, rendered from what is stored.
    ///
    /// `client_holds` says whether the pool still holds the app client this
    /// policy names: "Amazon Cognito omits this value when the app client no
    /// longer exists" (`CIMDPolicyType.ClientId`), so the association is
    /// reported exactly while the app client it names is there.
    pub fn to_cimd_policy_type(&self, client_holds: bool) -> crate::ops::types::CIMDPolicyType {
        crate::ops::types::CIMDPolicyType {
            user_pool_id: self.user_pool_id.clone(),
            cimd_policy_id: self.cimd_policy_id.clone(),
            client_id: client_holds.then(|| self.client_id.clone()),
            policy_name: self.policy_name.clone(),
            cache_duration: Some(self.cache_duration),
            url_patterns: Some(self.url_patterns.clone()),
            creation_date: Some(to_date_time(self.creation_date)),
            last_modified_date: Some(to_date_time(self.last_modified_date)),
        }
    }

    /// The summary view a listing renders of this policy: the subset of the
    /// stored record `CIMDPolicySummaryType` declares, so a list and a describe
    /// of one policy agree member for member on every member both carry.
    pub fn to_cimd_policy_summary_type(
        &self,
        client_holds: bool,
    ) -> crate::ops::types::CIMDPolicySummaryType {
        crate::ops::types::CIMDPolicySummaryType {
            cimd_policy_id: self.cimd_policy_id.clone(),
            client_id: client_holds.then(|| self.client_id.clone()),
            policy_name: self.policy_name.clone(),
            cache_duration: Some(self.cache_duration),
            creation_date: Some(to_date_time(self.creation_date)),
            last_modified_date: Some(to_date_time(self.last_modified_date)),
        }
    }
}

impl UserPool {
    /// The modelled view of this pool's CIMD policy `cimd_policy_id`, or `None`
    /// when the pool holds no policy under that id.
    ///
    /// Rendering goes through the pool because whether the policy still reports
    /// its app client is a question about the pool's app clients
    /// ([`CimdPolicy::to_cimd_policy_type`]), so every read of a policy answers
    /// the same way.
    pub fn cimd_policy_view(
        &self,
        cimd_policy_id: &str,
    ) -> Option<crate::ops::types::CIMDPolicyType> {
        let policy = self.cimd_policies.get(cimd_policy_id)?;
        Some(policy.to_cimd_policy_type(self.clients.contains_key(&policy.client_id)))
    }

    /// Whether this pool accepts a client ID metadata document URL as an app
    /// client id at all: a pool that holds at least one CIMD policy does, since
    /// a URL is accepted only when it "matches one of the URL patterns in the
    /// policy" (`CreateCIMDPolicy`), and a pool holding no policy has no pattern
    /// any URL could match.
    pub fn accepts_client_id_metadata_documents(&self) -> bool {
        !self.cimd_policies.is_empty()
    }

    /// Record `presented` as a client ID metadata document URL this pool has
    /// RECEIVED, and answer the ids of the CIMD policies it was received for.
    ///
    /// A client that identifies itself with an HTTPS URL as its client id
    /// presents that URL to this pool's hosted authorization server, and
    /// `ListClientMetadataURLs` lists "the client ID metadata document URLs that
    /// Amazon Cognito has received for a Client ID Metadata Document (CIMD)
    /// policy" — so a presented value that is such a URL
    /// ([`is_client_metadata_url`]) is received for every policy of this pool
    /// holding a pattern it matches ([`cimd_url_pattern_matches`]), which is the
    /// policy that would govern the document behind it, and for no policy at all
    /// when it matches none. A value that is no such URL — every app client id,
    /// since `ClientIdType` admits no `:` or `/` — is received by nothing and
    /// recorded nowhere.
    ///
    /// Receiving a URL records the URL, never a document retrieved from it: the
    /// cache state of a received URL stays empty until a document is held for it
    /// ([`ClientMetadataUrl::cached`]). A URL already received is recorded once —
    /// a second presentation of it reports the same entry — and a policy already
    /// holding as many URLs as it may report
    /// ([`MAX_CLIENT_METADATA_URLS_PER_POLICY`]) receives no further one.
    pub fn receive_client_metadata_url(&mut self, presented: &str) -> Vec<String> {
        if !is_client_metadata_url(presented) {
            return Vec::new();
        }
        let matched: Vec<String> = self
            .cimd_policies
            .iter()
            .filter(|(_, policy)| {
                policy
                    .url_patterns
                    .iter()
                    .any(|pattern| cimd_url_pattern_matches(pattern, presented))
            })
            .map(|(policy_id, _)| policy_id.clone())
            .collect();
        let mut received = Vec::new();
        for policy_id in matched {
            let Some(policy) = self.cimd_policies.get_mut(&policy_id) else {
                continue;
            };
            let holds = policy.client_metadata_urls.contains_key(presented);
            if !holds && policy.client_metadata_urls.len() >= MAX_CLIENT_METADATA_URLS_PER_POLICY {
                continue;
            }
            policy
                .client_metadata_urls
                .entry(presented.to_string())
                .or_insert_with(|| ClientMetadataUrl {
                    url: presented.to_string(),
                    cached: None,
                });
            received.push(policy_id);
        }
        received
    }
}

impl ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// Record a client id `presented` to the hosted authorization server of the
    /// pool `user_pool_id`, where that value is a client ID metadata document URL
    /// ([`UserPool::receive_client_metadata_url`], which is where the reading
    /// lives). A pool this emulator does not hold receives nothing.
    pub fn receive_client_metadata_url(&mut self, user_pool_id: &str, presented: &str) {
        if let Some(pool) = self.pool_mut(user_pool_id) {
            pool.receive_client_metadata_url(presented);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pattern matches the URLs its wildcard stands in for a part of ONE component of, and
    /// the one URL it spells when it carries no wildcard.
    ///
    /// The rows span where the wildcard sits (the host, the path, nowhere), what the
    /// wildcarded run would have to cover (one label, one segment, a run carrying a
    /// separator, nothing at all) and whether the remainder matches, which is what the rule
    /// generalises over.
    #[test]
    fn a_pattern_matches_a_url_its_wildcard_stands_for_one_component_of() {
        let rows: [(&str, &str, &str, bool); 14] = [
            (
                "a host label the wildcard stands for",
                "https://*.example.com/cimd.json",
                "https://one.example.com/cimd.json",
                true,
            ),
            (
                "another label under the same pattern",
                "https://*.example.com/cimd.json",
                "https://two.sub.example.com/cimd.json",
                true,
            ),
            (
                "a run that would cross a path separator",
                "https://*.example.com/cimd.json",
                "https://host.test/a.example.com/cimd.json",
                false,
            ),
            (
                "no label at all where the wildcard stands",
                "https://*.example.com/cimd.json",
                "https://example.com/cimd.json",
                false,
            ),
            (
                "a path that the pattern does not spell",
                "https://*.example.com/cimd.json",
                "https://one.example.com/other.json",
                false,
            ),
            (
                "a path segment the wildcard stands for",
                "https://apps.example.com/clients/*",
                "https://apps.example.com/clients/first.json",
                true,
            ),
            (
                "a segment deeper than the wildcard stands for",
                "https://apps.example.com/clients/*",
                "https://apps.example.com/clients/deeper/first.json",
                false,
            ),
            (
                "nothing at all where the path wildcard stands",
                "https://apps.example.com/clients/*",
                "https://apps.example.com/clients/",
                false,
            ),
            (
                "another host under a path wildcard",
                "https://apps.example.com/clients/*",
                "https://other.example.com/clients/first.json",
                false,
            ),
            (
                "the one URL a pattern carrying no wildcard spells",
                "https://exact.example.com/cimd.json",
                "https://exact.example.com/cimd.json",
                true,
            ),
            (
                "that URL carrying a query of its own",
                "https://exact.example.com/cimd.json",
                "https://exact.example.com/cimd.json?version=2",
                false,
            ),
            (
                "a prefix of the URL the pattern spells",
                "https://exact.example.com/cimd.json",
                "https://exact.example.com/cimd",
                false,
            ),
            (
                "a wildcard over the whole host",
                "https://*/cimd.json",
                "https://anything.example.com/cimd.json",
                true,
            ),
            (
                "a wildcard over the whole host, addressed deeper",
                "https://*/cimd.json",
                "https://anything.example.com/nested/cimd.json",
                false,
            ),
        ];
        for (case, pattern, url, expected) in rows {
            let matched = cimd_url_pattern_matches(pattern, url);
            assert_eq!(
                matched, expected,
                "case {case:?}: pattern {pattern:?} against {url:?}: expected \
                 {expected}, got {matched}"
            );
        }
    }

    /// Only a value `MetadataURLType` admits is a client ID metadata document URL, so every
    /// other presented client id is received by nothing.
    ///
    /// The bounds are the member's own: length 12..256 and the expression
    /// `^https://[^\s]+$` (`smithy_query(query="shape",shape="ClientMetadataURLType",
    /// member="URL")`), tested at each published bound and one past it.
    #[test]
    fn only_a_value_the_modelled_url_admits_is_a_client_metadata_url() {
        let shortest = format!("https://{}", "a".repeat(4));
        let longest = format!("https://{}", "a".repeat(MAX_CLIENT_METADATA_URL_LENGTH - 8));
        let rows: [(&str, String, bool); 8] = [
            (
                "the shortest URL the member admits",
                shortest.clone(),
                true,
            ),
            (
                "one character shorter than that",
                shortest[..shortest.len() - 1].to_string(),
                false,
            ),
            ("the longest URL the member admits", longest.clone(), true),
            (
                "one character longer than that",
                format!("{longest}a"),
                false,
            ),
            (
                "a URL carrying whitespace",
                "https://host.example.com/a b.json".to_string(),
                false,
            ),
            (
                "an address that is not HTTPS",
                "http://host.example.com/cimd.json".to_string(),
                false,
            ),
            (
                "an app client id, which carries no scheme",
                "1example23456789abcdefghij".to_string(),
                false,
            ),
            ("no value at all", String::new(), false),
        ];
        for (case, value, expected) in rows {
            let admitted = is_client_metadata_url(&value);
            assert_eq!(
                admitted, expected,
                "case {case:?}: {value:?} (length {}): expected {expected}, got {admitted}",
                value.len()
            );
        }
    }
}
