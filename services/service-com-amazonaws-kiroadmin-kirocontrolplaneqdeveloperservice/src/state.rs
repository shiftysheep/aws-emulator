// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice service.
//!
//! One resource is persisted here so far: the **profile**, the parent of every
//! user, group, assignment, credit pool and usage limit this service addresses.
//! Its record, the status transitions the clock owes it, and the projections the
//! profile operations answer with live in [`profiles`], so create, list, update
//! and delete cannot drift from each other.
//!
//! The helpers every handler shares — the region a request was signed for and the
//! opaque pagination-token codec every `@paginated` listing of this service hands
//! back — live here rather than in any one `ops/` file.

mod profiles;

pub use profiles::{
    account_already_has_a_profile, client_token_reused, create_request_digest,
    field_validation_failed, invalid_next_token, profile_arn, profile_not_found,
    profile_not_settled, CreateToken, GroupRecord, ProfileRecord, UserRecord,
    CLIENT_TOKEN_LIFETIME, MAX_CREATE_TOKENS, MAX_PROFILES_PER_ACCOUNT, PROFILE_ID_CHARACTERS,
    PROFILE_STATUS_ACTIVE, PROFILE_STATUS_CREATING, PROFILE_STATUS_DELETING,
    PROFILE_STATUS_UPDATING, PROVISIONING_SPAN, SUBSCRIPTION_START_TYPE_JUST_IN_TIME,
};

use std::collections::{BTreeMap, HashMap};

use service_common::page_tokens::PageTokenKey;

/// This service's ARN namespace for a profile: `ProfileArn`'s pattern
/// (`^arn:[-.a-z0-9]{1,63}:(codewhisperer|transform):…`) admits only
/// `codewhisperer` or `transform` as the service segment, and a profile is a
/// Kiro (CodeWhisperer) resource.
pub const ARN_SERVICE: &str = "codewhisperer";

/// The region an ARN carries when the request's credential scope names none.
pub const DEFAULT_REGION: &str = "us-east-1";

/// What a handler says when the shared store cannot be reached at all. The
/// wording is the model's own for `InternalServerException`.
pub const STORE_UNAVAILABLE: &str = "An unexpected error occurred while processing the request.";

/// `maxResults`' modelled ceiling, shared by every `@paginated` listing of this
/// service (`smithy_query operation=ListProfiles`: range 1..100). It is also the
/// page size a listing that names no `maxResults` uses.
pub const MAX_RESULTS_CEILING: i32 = 100;

/// Per-service state for com-amazonaws-kiroadmin-kirocontrolplaneqdeveloperservice. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsKiroadminKirocontrolplaneqdeveloperserviceState {
    /// Every profile the account holds, keyed by its `profileArn`. A `BTreeMap`
    /// so `ListProfiles` reports one stable order and a `nextToken` resumes
    /// after a key rather than into a snapshot of the store.
    pub profiles: BTreeMap<String, ProfileRecord>,
    /// The profile each `CreateProfile` client token created, so a retry of that
    /// request answers with the profile the first one created rather than
    /// creating a second ([`CreateToken`]).
    pub create_tokens: HashMap<String, CreateToken>,
    /// The monotonic counter a minted profile id derives from, so two creates in
    /// one process cannot mint the same id.
    pub next_profile_seq: u64,
    /// The secret THIS store's pagination tokens are authenticated under; see
    /// [`encode_page_token`].
    pub page_token_key: PageTokenKey,
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsKiroadminKirocontrolplaneqdeveloperserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsKiroadminKirocontrolplaneqdeveloperserviceState>)
}

/// The region this request was signed for, defaulting to [`DEFAULT_REGION`].
///
/// `ProfileArn`'s pattern admits only `[-.a-z0-9]{1,63}` in the region segment,
/// so a credential scope outside that grammar is not stamped into an ARN.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| {
            !region.is_empty()
                && region.len() <= 63
                && region
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.')
        })
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// Render the store key a page ended on as the opaque `nextToken` a listing
/// hands back: the cursor behind the authenticator THIS store holds the secret
/// for, so no caller can name a position this service never offered.
///
/// `Base64EncodedPaginationToken`'s pattern is base64 with its padding, which is
/// exactly what the workspace's one rendering of an authenticated cursor
/// ([`service_common::page_tokens::page_token`]) produces; the result stays
/// inside the modelled length (1..2048) for every key this store holds.
#[must_use]
pub fn encode_page_token(token_key: &PageTokenKey, cursor: &str) -> String {
    ::service_common::page_tokens::page_token(token_key, cursor)
}

/// The store key a `nextToken` carries, or `None` for any token THIS store did
/// not mint — one that is not base64, one too short to carry an authenticator,
/// one whose authenticator does not match the cursor it travels with, and one
/// whose cursor is not UTF-8 — which a listing refuses with its own modelled
/// `ValidationException`.
///
/// A token naming a key the store no longer holds is still a token this store
/// minted, and resumes after that key: a profile deleted between two pages must
/// not break the page after it.
#[must_use]
pub fn decode_page_token(token_key: &PageTokenKey, token: &str) -> Option<String> {
    ::service_common::page_tokens::page_cursor(token_key, token)
}

/// How many entries one page of a listing holds: the caller's `maxResults`, or
/// [`MAX_RESULTS_CEILING`] when the caller names none, clamped into the modelled
/// range.
///
/// The boundary walk already refuses a `maxResults` outside the modelled range
/// before a handler runs, so the clamp is defensive: it keeps the page size a
/// bound on the work one request can ask for whatever reaches it.
#[must_use]
pub fn page_size(requested: Option<i32>) -> usize {
    requested
        .unwrap_or(MAX_RESULTS_CEILING)
        .clamp(1, MAX_RESULTS_CEILING) as usize
}
