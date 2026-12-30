// SPDX-License-Identifier: CC0-1.0

//! What a user pool publishes about itself under its token issuer: the OpenID
//! Connect discovery document, and the paths the two documents a relying party
//! bootstraps from are published at.
//!
//! A pool's `iss` claim is the base its documents are served under
//! ([`UserPool::issuer`]), and those documents are served at every address this emulator
//! answers on, so a document is rendered under
//! the base the request being answered dereferenced it at
//! ([`UserPool::document_base_addressed_at`]) — the `issuer` it states included. The
//! documents here and the routes that serve them read the same paths: a locator this pool
//! announces and the route that answers it cannot drift.

use super::*;

/// The path under a pool's issuer its JSON Web Key Set is published at: the
/// location the `iss` claim of a token leads a verifier to (Amazon Cognito
/// Developer Guide, "Verifying a JSON web token") — the one path every OIDC issuer this
/// emulator serves publishes it at ([`::service_common::openid_discovery`]).
pub const JWKS_DOCUMENT_PATH: &str = ::service_common::openid_discovery::JWKS_DOCUMENT_PATH;

/// The path under a pool's issuer its OpenID Connect discovery document is
/// published at: the well-known location RFC 8414 §3 defines, which every OIDC
/// client and relying party reads a provider's endpoints from — from the same
/// module, for the same reason.
pub const OPENID_CONFIGURATION_DOCUMENT_PATH: &str =
    ::service_common::openid_discovery::OPENID_CONFIGURATION_DOCUMENT_PATH;

/// The `response_type` values a user pool's authorization endpoint accepts.
const RESPONSE_TYPES_SUPPORTED: [&str; 2] = ["code", "token"];

/// The subject identifier type a user pool issues: one `sub` per user, the same
/// for every relying party (OpenID Connect Core §8).
const SUBJECT_TYPES_SUPPORTED: [&str; 1] = ["public"];

/// The scopes a user pool's hosted endpoints grant.
const SCOPES_SUPPORTED: [&str; 4] = ["openid", "email", "phone", "profile"];

/// How a confidential app client authenticates at the token endpoint: with its
/// client secret, in the `Authorization` header or in the request body
/// (OpenID Connect Core §9).
const TOKEN_ENDPOINT_AUTH_METHODS_SUPPORTED: [&str; 2] =
    ["client_secret_basic", "client_secret_post"];

/// The metadata parameter an authorization server advertises support for client
/// ID metadata documents under: a client that identifies itself with an HTTPS
/// URL as its client id reads it before presenting one ("OAuth Client ID
/// Metadata Document", the authorization-server metadata parameter it defines).
const CLIENT_ID_METADATA_DOCUMENT_SUPPORTED: &str = "client_id_metadata_document_supported";

impl UserPool {
    /// Where this pool's HOSTED authorization server is reached, for a document published
    /// under `document_base`: the address this emulator serves its OAuth2 and managed-login
    /// endpoints for this pool's domain on, or `None` for a pool that holds no domain and
    /// therefore hosts none.
    ///
    /// A pool's managed login pages and its OAuth2 endpoints are served on the domain
    /// `CreateUserPoolDomain` created — "a user pool domain hosts managed login, an
    /// authorization server and web server for authentication in your application" (that
    /// operation's own doc) — and the CUSTOM domain is the one in force where the pool holds
    /// both, as it is for the relying party its passkeys name
    /// ([`UserPool::relying_party_id`]).
    ///
    /// On AWS the domain is the HOST that server answers on
    /// (`<domain>.auth.<region>.amazoncognito.com`), and each endpoint of it is a PATH under
    /// the ROOT of that host: `/oauth2/authorize`, `/oauth2/token`, `/oauth2/userInfo`,
    /// `/oauth2/revoke` and `/logout`, with the domain name nowhere in the path. A client
    /// that follows this document builds exactly those paths and supplies no prefix of its
    /// own, so the base is an ORIGIN — and it is the origin of THIS emulator, the one the
    /// document naming it was published under
    /// ([`UserPool::document_base_addressed_at`]): a URL this service hands a caller to fetch
    /// later has to lead back to the emulator that caller reached, and a name under the pool's
    /// own domain is not an address this emulator answers at. WHICH
    /// pool's server a request there is for is read from the request itself — the domain its
    /// `Host` carries, else the app client it names (`crate::service::oauth2`), which is
    /// where those paths are answered.
    pub fn hosted_ui_base(&self, document_base: &str) -> Option<String> {
        self.custom_domain.as_ref().or(self.domain.as_ref())?;
        Some(match document_base.rsplit_once('/') {
            Some((origin, _pool_id)) => origin.to_string(),
            None => document_base.to_string(),
        })
    }

    /// Where this pool's hosted authorization server is PUBLISHED, for a reader that has to
    /// NAME the provider this pool is rather than dial it: `https://` followed by the host
    /// Amazon Cognito serves that server on ([`UserPool::hosted_ui_domain_name`]), or `None`
    /// for a pool that holds no domain and hosts no such server.
    ///
    /// [`UserPool::hosted_ui_base`] is the sibling reading for a locator a CLIENT will fetch
    /// or follow, which has to lead back to this emulator. This one is the pool's own
    /// published address: a service that stores another service's provider and REPORTS its
    /// endpoints identifies the provider by them, so what it reports is the authority that
    /// provider publishes, not the one this emulator happens to be reached at.
    pub fn published_hosted_ui_base(&self) -> Option<String> {
        Some(format!("https://{}", self.hosted_ui_domain_name()?))
    }

    /// Where THIS EMULATOR SERVES this pool's hosted authorization server: the ORIGIN its
    /// managed login pages and OAuth2 endpoints answer under — this pool's own hosted-UI
    /// labels over a zone this emulator answers in, on the port it is served at
    /// ([`super::hosted_ui_served_authority`]) — or `None` for a pool that hosts no such
    /// server — one holding no domain — and for one whose documents are served at no endpoint
    /// of this emulator at all, which is an emulator served on no port.
    ///
    /// The reading for a locator a client is HANDED AND FOLLOWS: a service other than this one
    /// that redirects a browser to this pool's sign-in sends it to an address, and the client
    /// resolves and dials exactly what it was handed — so the host carries the DOMAIN's own
    /// leading labels, as the host Amazon Cognito serves that server on does, over the zone
    /// this emulator is reached in rather than the one Amazon Cognito publishes, which resolves
    /// nowhere near this process. WHICH pool a request there is for is read from the request
    /// itself: the domain its `Host` carries in those labels, else the app client it names
    /// (`crate::service::hosted_ui`).
    ///
    /// [`UserPool::published_hosted_ui_base`] is the sibling reading for a value that merely
    /// NAMES the provider this pool is, which carries the authority Amazon Cognito publishes
    /// that server on.
    pub fn served_hosted_ui_base(&self) -> Option<String> {
        // Only an endpoint of THIS emulator is an address to send a client to; a pool that
        // publishes its documents on the host AWS's documented form names has none.
        self.issuer_endpoint.as_ref()?;
        let origin = self.hosted_ui_base(&self.served_document_base())?;
        let served = ::service_common::data_plane_addressing::url_authority(&origin);
        Some(format!(
            "https://{}",
            super::hosted_ui_served_authority(&self.hosted_ui_domain_labels()?, served)
        ))
    }

    /// The labels this pool's hosted authorization server is identified by in the HOST that
    /// serves it — `<prefix>.auth.<region>` for an Amazon Cognito prefix domain
    /// ([`super::cognito_prefix_domain_labels`]) and the fully-qualified name itself for a
    /// custom domain — or `None` for a pool that holds no domain and hosts no such server.
    ///
    /// The pool's own published host without the zone it sits in
    /// ([`UserPool::hosted_ui_domain_name`], whose CUSTOM domain leads for the same reason it
    /// does there), so the labels this emulator writes in front of a zone of its own
    /// ([`super::hosted_ui_served_authority`]) are the very labels Amazon Cognito's own form
    /// writes in front of [`super::HOSTED_UI_DNS_ZONE`].
    pub fn hosted_ui_domain_labels(&self) -> Option<String> {
        let name = self.hosted_ui_domain_name()?;
        let zone = format!(".{}", super::HOSTED_UI_DNS_ZONE);
        Some(match name.strip_suffix(&zone) {
            Some(labels) => labels.to_string(),
            None => name,
        })
    }

    /// This pool's OpenID Connect discovery document, as served at
    /// `/.well-known/openid-configuration` under `document_base` — the base the request being
    /// answered dereferenced it at ([`UserPool::document_base_addressed_at`]).
    ///
    /// The `issuer` it names is THAT base, so the document states the very URL it was fetched
    /// from: "the `issuer` value returned MUST be identical to the issuer URL that was used as
    /// the prefix to `/.well-known/openid-configuration` to retrieve the configuration
    /// information" (RFC 8414 §3.3, OpenID Connect Discovery 1.0 §4.3), which is the first
    /// thing every relying party checks before it reads anything else of the document. The key
    /// set the document points it at is the one that verifies the tokens this pool mints, and
    /// the signing algorithm it advertises is read from the token signer itself, so the
    /// document cannot announce an algorithm the pool does not sign with. A token's own `iss`
    /// claim names the base this pool's documents are served under ([`UserPool::issuer`]) and
    /// the pool answers for the documented spelling of its issuer as well
    /// ([`UserPool::publishes_issuer`]), so a party configured from this document
    /// still resolves the tokens to this pool.
    ///
    /// Every LOCATOR in it is an address this emulator answers on, because a relying party
    /// fetches each of them: the key set beside the document itself, and the four endpoints a
    /// CLIENT drives — the authorization, token, user-info and revocation endpoints — which
    /// are served by the pool's hosted authorization server, so the document names them
    /// under the domain that server is reached on ([`UserPool::hosted_ui_base`]). A pool
    /// that holds no domain hosts no such server, and names them under the base this document
    /// is served at as the locators it has.
    ///
    /// A pure read: it renders stored state and changes nothing.
    pub fn openid_configuration(&self, document_base: &str) -> serde_json::Value {
        let served = document_base.trim_end_matches('/');
        self.openid_configuration_hosted_at(served, self.hosted_ui_base(served))
    }

    /// The same document with the hosted authorization server's endpoints named on the
    /// authority that server is PUBLISHED at ([`UserPool::published_hosted_ui_base`]) — what
    /// this pool announces about itself AS A PROVIDER.
    ///
    /// The reading for a service that stores this pool as the identity provider of one of its
    /// own resources and REPORTS the provider's endpoints back: those values identify the
    /// provider, so they carry the provider's own authority. [`UserPool::openid_configuration`]
    /// is the reading for the document a relying party FETCHES and then drives, whose locators
    /// lead back to this emulator.
    ///
    /// A pool that hosts no authorization server publishes no such authority, so its endpoints
    /// stand exactly as the served document names them.
    ///
    /// A pure read, as its sibling is.
    pub fn published_openid_configuration(&self, document_base: &str) -> serde_json::Value {
        let served = document_base.trim_end_matches('/');
        self.openid_configuration_hosted_at(
            served,
            self.published_hosted_ui_base()
                .or_else(|| self.hosted_ui_base(served)),
        )
    }

    /// The document with its hosted endpoints rooted at `hosted`, and the endpoints of a pool
    /// hosting no authorization server (`hosted` is `None`) rooted at the base the document
    /// itself is served under: the one rendering both readings above share.
    fn openid_configuration_hosted_at(
        &self,
        document_base: &str,
        hosted: Option<String>,
    ) -> serde_json::Value {
        let served = document_base.trim_end_matches('/');
        let endpoint = |hosted_path: &str, served_path: &str| match hosted.as_deref() {
            Some(base) => format!("{base}{hosted_path}"),
            None => format!("{served}{served_path}"),
        };
        let mut document = serde_json::json!({
            "authorization_endpoint": endpoint("/oauth2/authorize", "/authorize"),
            "end_session_endpoint": endpoint("/logout", "/logout"),
            "id_token_signing_alg_values_supported": [
                super::tokens::TOKEN_SIGNING_ALGORITHM,
            ],
            "issuer": served,
            "jwks_uri": ::service_common::openid_discovery::jwks_uri(served),
            "response_types_supported": RESPONSE_TYPES_SUPPORTED,
            "revocation_endpoint": endpoint("/oauth2/revoke", "/revoke"),
            "scopes_supported": SCOPES_SUPPORTED,
            "subject_types_supported": SUBJECT_TYPES_SUPPORTED,
            "token_endpoint": endpoint("/oauth2/token", "/token"),
            "token_endpoint_auth_methods_supported": TOKEN_ENDPOINT_AUTH_METHODS_SUPPORTED,
            "userinfo_endpoint": endpoint("/oauth2/userInfo", "/userInfo"),
        });
        // A client ID metadata document URL is accepted only while a CIMD policy
        // of this pool holds a pattern it can match
        // ([`UserPool::accepts_client_id_metadata_documents`]), so the document
        // advertises the capability exactly while the pool holds one: a client
        // that reads it otherwise would present a URL as its client id that
        // nothing here could resolve.
        if self.accepts_client_id_metadata_documents() {
            if let Some(members) = document.as_object_mut() {
                members.insert(
                    CLIENT_ID_METADATA_DOCUMENT_SUPPORTED.to_string(),
                    serde_json::Value::Bool(true),
                );
            }
        }
        document
    }
}

/// The sentence a request for a well-known document of a pool this emulator does
/// not hold is refused with: the user-pool endpoint reports that the pool the
/// request path named does not exist, and names that pool id.
#[must_use]
pub fn user_pool_not_found_message(user_pool_id: &str) -> String {
    format!("User pool {user_pool_id} does not exist.")
}
