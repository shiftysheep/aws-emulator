// SPDX-License-Identifier: CC0-1.0

//! The ISSUER this service publishes for the OpenID Connect tokens it mints: the URL a
//! minted token names in its `iss` claim, the two documents published under it, and the
//! readings that recognise a value claiming that issuer and a `Logins` entry keyed by it.
//!
//! A token of this service is issued by the FEDERATED PROVIDER this service is, and that
//! provider is KNOWN BY one documented name ([`super::COGNITO_IDENTITY_LOGIN_PROVIDER`], the
//! host of [`super::OIDC_TOKEN_ISSUER`]): the `Logins` entry a minted token is redeemed under
//! ("if the token is for cognito-identity.amazonaws.com, it will be passed through to Security
//! Token Service", `GetCredentialsForIdentityInput$Logins`), the service principal a role's
//! trust policy grants the assume to, the condition-key prefix that policy is written against,
//! and the `Provider` the Security Token Service reports for the session it vends. That name
//! is fixed text in every environment, and none of it is an address.
//!
//! The `iss` claim of a minted token names that same one issuer ([`minting_issuer`]): it is the
//! value the service states in every environment, so a relying party, an IAM OpenID Connect
//! provider and a trust policy configured from the documentation all read the issuer they were
//! configured with, and the Security Token Service reports a session's provider as the host of
//! the very issuer the token it exchanged announces. No part of it comes from the address the
//! minting request was dialled at: a token minted at one endpoint and presented at another is
//! the same statement, and a mint reached at two addresses does not announce two issuers.
//!
//! A verifier DEREFERENCES that claim: it reads `iss`, fetches
//! `<iss>/.well-known/openid-configuration`, reads the `jwks_uri` that document announces and
//! checks the signature against the key the token's `kid` names there (OpenID Connect Discovery
//! 1.0 §4, RFC 7515 §5.2). Those two documents are SERVED at the well-known paths directly under
//! the documented host, and under any address of this emulator a client dialled as well, so that
//! dereference completes here. The document a request is answered STATES the prefix it was
//! retrieved under as its own issuer ([`issuer_addressed_at`]), which is what a relying party
//! that bootstraps from the document checks before it reads anything else.
//!
//! One consequence reaches the `Logins` map: a client configured with this emulator's endpoint
//! names this service by that address, and a client configured from AWS's own documentation —
//! and every client that takes the host off a token minted here — names it by the documented
//! host. Both spellings name this one issuer and this
//! one provider ([`is_published_token_issuer`], [`names_cognito_identity_provider`]) — ONE
//! reading decides which addresses are this emulator's ([`names_an_emulator_endpoint`], the
//! shared composition the request-side reading is itself made of) — and the service PRINCIPAL
//! stays what it is: the name a role's trust policy grants the assume to and the condition-key
//! prefix that policy is written against are the service's own name rather than an address of
//! this process, and neither is built from this.
//!
//! An in-process reading over the request and the keys this process holds: it opens no
//! listener, dials nothing and reads nothing off the host.

use super::{COGNITO_IDENTITY_LOGIN_PROVIDER, OIDC_TOKEN_ISSUER};

/// The scheme a published issuer URL carries: "The URL must begin with `https://`"
/// (`iam:CreateOpenIDConnectProvider$Url`, the form every OpenID Connect issuer URL takes).
const ISSUER_URL_SCHEME: &str = "https://";

/// The issuer this service publishes at `authority`: that address as a bare issuer URL.
#[must_use]
pub fn issuer_at(authority: &str) -> String {
    format!("{ISSUER_URL_SCHEME}{authority}")
}

/// The issuer EVERY mint of this service announces in the `iss` claim of the token it vends:
/// the issuer AWS documents for this service ([`OIDC_TOKEN_ISSUER`]), fixed text in every
/// environment.
///
/// A token of this service is issued by the one federated provider this service is, and that
/// provider is known by one documented name wherever it is reached, so the issuer its tokens
/// state does not vary with the address the minting request was dialled at: the `Provider` the
/// Security Token Service reports for a session exchanged from such a token is the host of this
/// very issuer, the role trust policy that accepts it names that same host as its federated
/// principal, and a relying party configured from the documentation checks `iss` against it.
/// An issuer read off the endpoint a mint happened to be reached at matches none of them, and
/// the one federation would announce as many issuers as there are addresses the pool is called
/// at.
///
/// The claim stays dereferenceable because this emulator SERVES the issuer's two documents
/// under the documented host as well as under any address of its own a client dialled
/// ([`issuer_addressed_at`], [`openid_configuration`]), so a holder that resolves this host to
/// this emulator reads the discovery document and the key set the token's `kid` names there.
#[must_use]
pub fn minting_issuer() -> String {
    OIDC_TOKEN_ISSUER.to_string()
}

/// The issuer a request SENT TO `authority` dereferences this service's documents under: that
/// address as a bare issuer URL, which is the very prefix such a request fetched a document
/// at.
///
/// A provider's discovery document has to STATE the prefix it was retrieved under as its own
/// `issuer` — "the `issuer` value returned MUST be identical to the issuer URL that was used
/// as the prefix to `/.well-known/openid-configuration` to retrieve the configuration
/// information" (RFC 8414 §3.3, OpenID Connect Discovery 1.0 §4.3) — and the key set it
/// announces is rooted at that same prefix, which is how a relying party that bootstraps from
/// the document validates the issuer and then reaches its keys. A request that addressed no
/// host of this emulator's own names no such prefix and is answered under the issuer AWS
/// documents for this service.
#[must_use]
pub fn issuer_addressed_at(authority: Option<&str>) -> String {
    match authority.filter(|authority| names_an_emulator_endpoint(authority)) {
        Some(authority) => issuer_at(authority),
        None => OIDC_TOKEN_ISSUER.to_string(),
    }
}

/// Whether `issuer` is an issuer THIS service publishes: the issuer AWS documents for this
/// service, which every mint announces ([`minting_issuer`]), and an address of this emulator a
/// client configured with this endpoint spells the same issuer as — each a bare issuer URL.
///
/// Both spellings name one issuer, so a value claiming either is read as a value of this
/// service's own mint wherever a presented token is judged
/// (`super::minted_token_claims`). The reading is only ever used to REFUSE such a value or to
/// read the window it claims, never to grant anything: what a token this service issued IS is
/// decided by the issuance registry.
///
/// An address of this emulator is the only host form admitted beside the documented one
/// ([`::service_common::data_plane_addressing::issuer_at_an_emulator_address`]), so a token of
/// a real OpenID Connect provider — whose issuer is a name that resolves to that provider — is
/// never read as one of this service's.
#[must_use]
pub fn is_published_token_issuer(issuer: &str) -> bool {
    issuer.trim().trim_end_matches('/') == OIDC_TOKEN_ISSUER
        || ::service_common::data_plane_addressing::issuer_at_an_emulator_address(issuer)
}

/// Whether `provider_name` is the `Logins` provider name of THIS service: the documented one
/// ([`COGNITO_IDENTITY_LOGIN_PROVIDER`]), which is the host of the issuer AWS documents for
/// this service and so the host of every token this service mints, and the address of this
/// emulator a client configured with this endpoint names it by (see the module docs).
///
/// An entry keyed by this name carries a token this service minted, which every reading of a
/// presented map tells apart from an identity provider's own credential. The name is the
/// issuer's HOST: the full issuer URL is no provider name, so an entry keyed by it is read as
/// the Cognito token under another provider's name that it is.
#[must_use]
pub fn names_cognito_identity_provider(provider_name: &str) -> bool {
    provider_name == COGNITO_IDENTITY_LOGIN_PROVIDER || names_an_emulator_endpoint(provider_name)
}

/// Whether `authority` is an ADDRESS of this emulator — `host[:port]` and nothing else — as
/// opposed to a name that resolves to a provider somewhere.
///
/// The ONE reading this module publishes documents under and recognises a spelling of its own
/// issuer by. It is the workspace's shared
/// reading ([`::service_common::data_plane_addressing::names_an_emulator_address`], the
/// composition the request-side reading of the emulator's own endpoint is itself made of), so
/// this service writes no second rule for which host is this process's: a value SHAPED like a
/// host that NAMES no service. A name of AWS's own resolves to the service it names, and the
/// issuer of any real OpenID Connect provider is a name of that provider, so neither is read as
/// an address of this emulator; what is left is the loopback and IP-literal addresses a client
/// on this machine dials this process at.
///
/// A locator is no address: the full issuer URL, and anything carrying a path, a query or a
/// fragment, is not a `host[:port]` and names this service's provider in no way.
fn names_an_emulator_endpoint(authority: &str) -> bool {
    ::service_common::data_plane_addressing::names_an_emulator_address(authority)
}

/// The claims every token this service mints carries, named in the discovery document so a
/// relying party knows what to read out of one: the registered claims
/// (`super::open_id_token` writes exactly these) in the one order the document states them in,
/// and the principal-tags claim a token minted for a tagged exchange states beside them
/// ([`super::session_tags::PRINCIPAL_TAGS_CLAIM`]).
const PUBLISHED_CLAIMS: [&str; 7] = [
    "amr",
    "aud",
    "exp",
    "iat",
    "iss",
    "sub",
    super::session_tags::PRINCIPAL_TAGS_CLAIM,
];

/// The OpenID Connect discovery document `issuer` publishes: who the issuer is, where its key
/// set is, which algorithm its tokens are signed under and which claims they carry.
///
/// Every value is a function of the issuer and of what this service signs with, so the
/// document a relying party reads and the token it then verifies cannot disagree. It names no
/// authorization, token, revocation or userinfo endpoint, because this issuer serves none of
/// them: a token of it is minted by `GetOpenIdToken` and
/// `GetOpenIdTokenForDeveloperIdentity`, and what the document exists for is to let a holder
/// of such a token find the key set.
#[must_use]
pub fn openid_configuration(issuer: &str) -> ::serde_json::Value {
    ::serde_json::json!({
        "issuer": issuer,
        "jwks_uri": ::service_common::openid_discovery::jwks_uri(issuer),
        "id_token_signing_alg_values_supported": [super::token_signing::TOKEN_SIGNING_ALGORITHM],
        "response_types_supported": ["id_token"],
        "subject_types_supported": ["public"],
        "claims_supported": PUBLISHED_CLAIMS,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the issuer AWS documents for this service is this service's PROVIDER NAME — so the
    /// host it carries is the `Logins` provider name a minted token is redeemed under, the
    /// service principal a role's trust policy grants the assume to, and the provider the
    /// Security Token Service reports for the session — and it is read back as this service's
    /// own.
    #[test]
    fn the_documented_issuer_is_this_services_provider_name() {
        assert_eq!(
            OIDC_TOKEN_ISSUER, "https://cognito-identity.amazonaws.com",
            "expected the issuer AWS documents for this service, got {OIDC_TOKEN_ISSUER:?}"
        );
        assert!(
            is_published_token_issuer(OIDC_TOKEN_ISSUER),
            "the issuer every mint names is one this service publishes, got \
             {OIDC_TOKEN_ISSUER:?}"
        );
        let host_of = OIDC_TOKEN_ISSUER
            .split_once("://")
            .map(|(_, authority)| authority)
            .unwrap_or_default();
        assert_eq!(
            host_of, COGNITO_IDENTITY_LOGIN_PROVIDER,
            "expected the issuer's host to be the provider name a token is redeemed under, got \
             {host_of:?}"
        );
        assert!(
            names_cognito_identity_provider(host_of),
            "case \"the documented issuer's host\": expected it to name this service, got \
             {host_of:?}"
        );
    }

    /// RULE: a value naming this service's issuer — in either spelling — is read as this
    /// service's own, and a value naming any other issuer is not.
    ///
    /// The rows differ along the forms an `iss` claim can take: both spellings of this issuer,
    /// the issuers of real providers, and values that are no bare issuer URL at all.
    #[test]
    fn only_this_services_own_issuer_is_recognised() {
        for (case, issuer, expected) in [
            ("the documented issuer", OIDC_TOKEN_ISSUER, true),
            (
                "the documented issuer with a trailing slash",
                "https://cognito-identity.amazonaws.com/",
                true,
            ),
            (
                "the issuer served on this emulator",
                "https://127.0.0.1:41701",
                true,
            ),
            ("the same, over plain http", "http://localhost:9297", true),
            (
                "a name under the loopback zone",
                "https://localhost.localdomain:9297",
                true,
            ),
            (
                "a user pool's issuer",
                "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_abc",
                false,
            ),
            ("a public provider's issuer", "https://accounts.google.com", false),
            (
                "a path under this emulator's endpoint",
                "https://127.0.0.1:41701/some-issuer",
                false,
            ),
            ("the host on its own", "127.0.0.1:41701", false),
            ("no issuer at all", "", false),
        ] {
            let actual = is_published_token_issuer(issuer);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual} for {issuer:?}"
            );
        }
    }

    /// RULE: the `Logins` provider name of this service is the documented one and the host of
    /// the issuer a token was minted under, and nothing else — a provider's own name, and the
    /// full issuer URL, are no name of this service's.
    #[test]
    fn only_this_services_own_provider_name_is_recognised() {
        for (case, provider_name, expected) in [
            ("the documented provider name", COGNITO_IDENTITY_LOGIN_PROVIDER, true),
            ("this emulator's endpoint", "127.0.0.1:41701", true),
            ("an IPv6 endpoint", "[::1]:9297", true),
            ("a name under the loopback zone", "localhost.localdomain:9297", true),
            ("the full issuer URL", "https://127.0.0.1:41701", false),
            ("a public provider", "graph.facebook.com", false),
            (
                "a user pool",
                "cognito-idp.us-west-2.amazonaws.com/us-west-2_abc",
                false,
            ),
            ("a developer provider", "login.example.backend", false),
            ("no provider at all", "", false),
        ] {
            let actual = names_cognito_identity_provider(provider_name);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual} for {provider_name:?}"
            );
        }
    }

    /// RULE: the discovery document names the issuer it was published for, locates that
    /// issuer's key set under it, and names the algorithm this service signs with.
    #[test]
    fn the_discovery_document_names_the_issuer_and_its_key_set() {
        for (case, issuer) in [
            ("the served issuer", "https://127.0.0.1:41701"),
            ("the documented issuer", OIDC_TOKEN_ISSUER),
        ] {
            let document = openid_configuration(issuer);
            assert_eq!(
                document["issuer"].as_str(),
                Some(issuer),
                "case {case:?}: the document states the issuer it was fetched under, got \
                 {document}"
            );
            assert_eq!(
                document["jwks_uri"].as_str(),
                Some(format!("{issuer}/.well-known/jwks.json").as_str()),
                "case {case:?}: the key set sits under the issuer, got {document}"
            );
            assert_eq!(
                document["id_token_signing_alg_values_supported"][0].as_str(),
                Some(super::super::token_signing::TOKEN_SIGNING_ALGORITHM),
                "case {case:?}: the document names the algorithm this issuer signs with, got \
                 {document}"
            );
        }
    }

    /// RULE: the issuer a document request is answered under is the address THAT request
    /// addressed, and the documented issuer for a request that addressed no address of this
    /// emulator's own.
    #[test]
    fn a_document_states_the_prefix_it_was_fetched_under() {
        for (case, addressed, expected) in [
            ("loopback", Some("127.0.0.1:9297"), "https://127.0.0.1:9297"),
            ("an IPv6 literal", Some("[::1]:9297"), "https://[::1]:9297"),
            (
                "a name under the loopback zone",
                Some("localhost.localdomain:9297"),
                "https://localhost.localdomain:9297",
            ),
            (
                "a host naming a service",
                Some("cognito-identity.us-east-1.amazonaws.com"),
                OIDC_TOKEN_ISSUER,
            ),
            ("no authority at all", None, OIDC_TOKEN_ISSUER),
        ] {
            let actual = issuer_addressed_at(addressed);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the issuer every mint announces is the one this service is documented under —
    /// fixed text, a bare issuer URL whose host is the provider name a minted token is matched
    /// by, carrying no address of this process — and it is read back as this service's own.
    #[test]
    fn a_mint_announces_the_documented_issuer() {
        let announced = minting_issuer();
        assert_eq!(
            announced, OIDC_TOKEN_ISSUER,
            "case \"the issuer a mint announces\": expected the documented \
             {OIDC_TOKEN_ISSUER:?}, got {announced:?}"
        );
        assert!(
            is_published_token_issuer(&announced),
            "case \"the issuer a mint announces\": it is one this service publishes, got \
             {announced:?}"
        );
        // A bare issuer URL: the two separators of its scheme and nothing more, so no pool,
        // identity or request target reaches it.
        assert_eq!(
            announced.matches('/').count(),
            2,
            "case \"the issuer a mint announces\": expected a bare origin, got {announced:?}"
        );
        let host_of = announced
            .split_once("://")
            .map(|(_, authority)| authority.to_string())
            .unwrap_or_default();
        assert_eq!(
            host_of, COGNITO_IDENTITY_LOGIN_PROVIDER,
            "case \"the issuer a mint announces\": expected the host every consumer matches a \
             token by, got {host_of:?}"
        );
        // Nothing of the process this mint runs in: the addresses a client on this machine
        // dials this emulator at are no part of the claim, whichever of them a mint is reached
        // at.
        for address in [
            "127.0.0.1",
            "[::1]",
            "localhost",
            "localhost.localdomain",
            "0.0.0.0",
        ] {
            assert!(
                !announced.contains(address),
                "case {address:?}: no address of this process belongs in the announced issuer, \
                 got {announced:?}"
            );
        }
    }

    /// RULE: the issuer a mint is handed is the ONE thing the `iss` claim carries — nothing of
    /// the pool, the identity, what authenticated it or the window the issue states reaches it,
    /// and what the claim names is always an issuer this service publishes.
    ///
    /// The rows differ along everything a claim could wrongly be derived from: the pool (and so
    /// the Region a pool's id names, which is the Region whose key signs the token), the
    /// identity, what authenticated it, and the window the issue states — crossed with the two
    /// issuers a mint announces (an address of this emulator, and the documented issuer a mint
    /// reached at no such address announces).
    #[test]
    fn a_mint_states_the_issuer_it_was_handed_and_nothing_of_the_request() {
        let issued_at = ::std::time::SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1);
        // (the case, the pool, the identity, what authenticated it, the window in seconds)
        let rows: &[(&str, &str, &str, &[&str], u64)] = &[
            (
                "a guest identity of an east-coast pool",
                "us-east-1:11111111-1111-1111-1111-111111111111",
                "us-east-1:22222222-2222-2222-2222-222222222222",
                &[],
                900,
            ),
            (
                "a federated identity of a west-coast pool",
                "us-west-2:33333333-3333-3333-3333-333333333333",
                "us-west-2:44444444-4444-4444-4444-444444444444",
                &["graph.facebook.com"],
                1,
            ),
            (
                "a developer-authenticated identity of a European pool",
                "eu-central-1:55555555-5555-5555-5555-555555555555",
                "eu-central-1:66666666-6666-6666-6666-666666666666",
                &["login.example.backend"],
                86_400,
            ),
        ];
        for (case, identity_pool_id, identity_id, authenticated_by, window) in rows {
            for announced_issuer in ["https://127.0.0.1:41701", OIDC_TOKEN_ISSUER] {
                let case = format!("{case} announcing {announced_issuer}");
                let authenticated_by: Vec<String> =
                    authenticated_by.iter().map(|name| (*name).to_string()).collect();
                let token = super::super::open_id_token(
                    announced_issuer,
                    identity_pool_id,
                    identity_id,
                    &authenticated_by,
                    &[],
                    issued_at,
                    issued_at + ::std::time::Duration::from_secs(*window),
                )
                .unwrap_or_else(|| panic!("case {case:?}: this service signs the token it mints"));
                let read = ::service_common::jwt::read_unsecured(&token)
                    .unwrap_or_else(|defect| panic!("case {case:?}: the token reads: {defect:?}"));
                let announced = read.claim_str("iss").unwrap_or_default();
                assert_eq!(
                    announced, announced_issuer,
                    "case {case:?}: expected the issuer the mint was handed \
                     {announced_issuer:?}, got {announced:?}"
                );
                assert!(
                    is_published_token_issuer(announced),
                    "case {case:?}: the issuer a mint announces is one this service publishes, \
                     got {announced:?}"
                );
            }
        }
    }
}
