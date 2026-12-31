// SPDX-License-Identifier: CC0-1.0

//! The outbound signing material a workload identity provider publishes: the JWT signing
//! keys IAM mints WITH the provider, the two addresses it publishes them at, and the
//! documents this emulator serves there.
//!
//! "IAM creates one JSON Web Token (JWT) outbound signer for each supported signing
//! algorithm along with the provider" (`CreateWorkloadIdentityProvider`), and what a create
//! or a read reports of each is "which algorithm each key signs under, and since when"
//! (`WorkloadIdentityJwtOutboundSignerDetail`). The keys behind those reports are REAL key
//! pairs, taken from the workspace's one JOSE signing seam
//! ([`::service_common::jws_signing`]), because both addresses the provider publishes are
//! SERVED out of exactly them: a relying party that dereferences either one is led to the
//! public half of the keys the reported signers name, rather than to an address that resolves
//! to nothing.
//!
//! Each address is what its member says it is, so what it serves is what a holder of that
//! member goes there for. `BundleEndpointUrl` is a trust bundle endpoint, so it serves the
//! SPIFFE trust bundle of the trust domain — the JWK Set of that domain's authorities, each
//! naming the kind of SVID it verifies. `OidcIssuerUri` is "the OpenID Connect (OIDC)
//! discovery root for the provider's JSON Web Key Set (JWKS)", so the root publishes the two
//! documents a discovery root publishes: the discovery document that names the root and the
//! location of its key set, and that key set.
//!
//! Signing material belongs to a provider that HAS a trust domain. `BundleEndpointUrl` is
//! "the SPIFFE trust bundle endpoint for the provider's trust domain" and `OidcIssuerUri`
//! "matches the `iss` claim of the JWT SPIFFE Verifiable Identity Document (SVID) credentials
//! that the provider issues" (`WorkloadIdentityOutboundSigners`), so a provider that roots no
//! identifier at a domain — one whose scheme "renders the path alone, with neither the
//! `spiffe://` prefix nor the domain" (`workloadIdentityProviderSchemeType`) — issues no such
//! credential, is minted no signing material and reports no `OutboundSigners` member at all.

#[allow(unused_imports)]
use super::*;
use crate::ops::types::{
    WorkloadIdentityJwtOutboundSignerDetail, WorkloadIdentityJwtSignerConfiguration,
    WorkloadIdentityOutboundSigners,
};

/// The JWT outbound signers IAM creates WITH a provider that has a trust domain: "IAM creates
/// one JSON Web Token (JWT) outbound signer for each supported signing algorithm along with
/// the provider" (`CreateWorkloadIdentityProvider`).
///
/// Each row is the pair one signer reports — the JWS algorithm its key signs under, which
/// "matches both the `alg` header of the credentials this key issues and the `alg` of its JWKS
/// entry" (`WorkloadIdentityJwtOutboundSignerDetail$SigningAlgorithm`), and the algorithm of
/// the key itself (`WorkloadIdentityJwtSignerConfiguration$KeyAlgorithm`, documented "for
/// example `ECC_NIST_P384`").
///
/// WHICH algorithms are supported is the set this emulator's IAM signs a JWT under, which is
/// the set its own issuer admits ([`JWT_SIGNING_ALGORITHMS`], taken from
/// `GetWebIdentityTokenRequest$SigningAlgorithm` in the STS model: "valid values are RS256
/// (RSA with SHA-256) and ES384 (ECDSA using P-384 curve with SHA-384)"), named here through
/// the signing seam's own constants so a published entry and the key behind it cannot
/// disagree. The key algorithm names that key's family and width as the member's
/// `^[A-Z0-9_]+$` form spells it: the modulus width the seam generates an RSA key at, and the
/// NIST curve `ES384` is defined over (RFC 7518 §3.4, "ECDSA using P-384 and SHA-384").
pub const WORKLOAD_IDENTITY_JWT_SIGNERS: &[WorkloadIdentityJwtSigner] = &[
    WorkloadIdentityJwtSigner {
        signing_algorithm: ::service_common::jws_signing::RS256,
        key_algorithm: "RSA_2048",
    },
    WorkloadIdentityJwtSigner {
        signing_algorithm: ::service_common::jws_signing::ES384,
        key_algorithm: "ECC_NIST_P384",
    },
];

/// One supported JWT signing algorithm, as [`WORKLOAD_IDENTITY_JWT_SIGNERS`] records it.
#[derive(Debug, Clone, Copy)]
pub struct WorkloadIdentityJwtSigner {
    /// The JWS `alg` the key signs under.
    pub signing_algorithm: &'static str,
    /// The algorithm of the key itself.
    pub key_algorithm: &'static str,
}

/// The JWT signing keys ONE provider holds: a real key pair per row of
/// [`WORKLOAD_IDENTITY_JWT_SIGNERS`], minted with the provider and never regenerated, so a
/// relying party that fetched the provider's published keys keeps finding the key that signed
/// the credentials it holds.
///
/// There is no partial value: a provider holds a key for every supported algorithm or none at
/// all, so nothing can report a signer whose key the provider does not publish.
#[derive(Debug, Clone)]
pub struct WorkloadIdentityOutboundSigningKeys {
    /// Each supported algorithm beside the key minted for it, in the order
    /// [`WORKLOAD_IDENTITY_JWT_SIGNERS`] declares them — which is the order the signers are
    /// reported and the keys are published in.
    keys: Vec<(
        &'static WorkloadIdentityJwtSigner,
        ::service_common::jws_signing::SigningKey,
    )>,
}

impl WorkloadIdentityOutboundSigningKeys {
    /// One freshly generated key pair per supported signing algorithm, or `None` when the
    /// signing seam could not produce one for any of them — in which case the caller mints no
    /// provider at all, rather than one advertising signers it holds no key for.
    ///
    /// Generating a key pair is CPU-bound work measured in milliseconds, so the CALLER runs
    /// this on the blocking pool with NO state guard held, as every key-minting operation of
    /// this crate does. It runs once per provider, at the create that mints it.
    #[must_use]
    pub fn generate() -> Option<Self> {
        let keys = WORKLOAD_IDENTITY_JWT_SIGNERS
            .iter()
            .map(|signer| {
                let key = ::service_common::jws_signing::SigningKey::generate(
                    signer.signing_algorithm,
                )?;
                Some((signer, key))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self { keys })
    }

    /// The `OutboundSigners` block a create or a read of the provider reports: the JWT signers
    /// these keys are, each "signing from the moment the provider exists, with no propagation
    /// wait" (`$StartSigningTime`) — so `start_signing_time` is the instant the provider was
    /// created — and the two addresses the keys are published at, under `issuer_uri`.
    ///
    /// `Jwt` is a LIST with one entry per supported algorithm, as
    /// `workloadIdentityJwtOutboundSignerListType` (@length 0..10) and the member's own
    /// documentation have it. The X.509 list is reported EMPTY rather than omitted, because
    /// "a format with no signer reports an empty list" (`WorkloadIdentityOutboundSigners`) and
    /// nothing attaches a certificate authority to a provider yet.
    #[must_use]
    pub fn reported(
        &self,
        start_signing_time: ::aws_smithy_types::DateTime,
        issuer_uri: &str,
    ) -> WorkloadIdentityOutboundSigners {
        WorkloadIdentityOutboundSigners {
            x509: Some(Vec::new()),
            jwt: Some(
                self.keys
                    .iter()
                    .map(|(signer, _)| WorkloadIdentityJwtOutboundSignerDetail {
                        signing_algorithm: Some(signer.signing_algorithm.to_string()),
                        configuration: Some(WorkloadIdentityJwtSignerConfiguration {
                            key_algorithm: signer.key_algorithm.to_string(),
                        }),
                        start_signing_time: Some(start_signing_time),
                    })
                    .collect(),
            ),
            bundle_endpoint_url: Some(workload_identity_bundle_endpoint_url(issuer_uri)),
            oidc_issuer_uri: Some(issuer_uri.to_string()),
        }
    }

    /// The PUBLIC half of every key these signers sign under, as the JSON Web Key Set (RFC
    /// 7517 §5) rendered by the workspace's one key-set writer.
    ///
    /// This is the key set published under the provider's OIDC discovery root, which is what
    /// makes that root "the OpenID Connect (OIDC) discovery root for the provider's JSON Web
    /// Key Set (JWKS)" (`$OidcIssuerUri`), and it is the set that root's discovery document
    /// names as its `jwks_uri` ([`openid_configuration`]).
    #[must_use]
    pub fn published_key_set(&self) -> ::serde_json::Value {
        ::service_common::jws_signing::key_set(self.keys.iter().map(|(_, key)| key))
    }

    /// The trust bundle of the provider's trust domain, served at the address it reports as
    /// its `BundleEndpointUrl`.
    ///
    /// A SPIFFE trust bundle is "a JSON Web Key (JWK) Set, as defined in RFC 7517" carrying
    /// `spiffe_refresh_hint`, "how often, in seconds, to get the trust bundle again", and
    /// `keys`, "the public keys for the trust domain", where "a key with a `use` value of
    /// `jwt-svid` verifies JWT-SVIDs, and its `kid` member matches the `kid` header of the
    /// JWT-SVIDs that it signs" (`TrustBundleEntry$Bundle`, the security-token service's
    /// model, citing the SPIFFE Trust Domain and Bundle standard). So the authorities of this
    /// provider's trust domain are exactly the keys its reported JWT signers name, each stating
    /// the kind of SVID it verifies ([`SPIFFE_JWT_AUTHORITY_KEY_USE`]), and a provider no
    /// certificate authority is attached to contributes no `x509-svid` authority to it.
    #[must_use]
    pub fn published_trust_bundle(&self) -> ::serde_json::Value {
        let mut bundle = self.published_key_set();
        if let Some(members) = bundle.as_object_mut() {
            members.insert(
                "spiffe_refresh_hint".to_string(),
                ::serde_json::Value::from(SPIFFE_BUNDLE_REFRESH_HINT_SECONDS),
            );
        }
        let entries = bundle
            .get_mut("keys")
            .and_then(::serde_json::Value::as_array_mut);
        for entry in entries.into_iter().flatten() {
            if let Some(members) = entry.as_object_mut() {
                members.insert(
                    "use".to_string(),
                    ::serde_json::Value::String(SPIFFE_JWT_AUTHORITY_KEY_USE.to_string()),
                );
            }
        }
        bundle
    }

    /// The JWS algorithms these signers sign under, in the order they are reported in — what
    /// the provider's discovery document announces as the algorithms a credential of its own
    /// is signed with ([`openid_configuration`]).
    #[must_use]
    pub fn published_signing_algorithms(&self) -> Vec<&'static str> {
        self.keys
            .iter()
            .map(|(signer, _)| signer.signing_algorithm)
            .collect()
    }
}

/// The `use` a SPIFFE trust bundle's JWT authorities carry: an entry of a bundle states the
/// kind of SVID it verifies rather than the bare `sig` of an ordinary key set, which is what
/// lets a workload tell a JWT authority of the trust domain from an X.509 one.
const SPIFFE_JWT_AUTHORITY_KEY_USE: &str = "jwt-svid";

/// How often a workload is told to fetch the trust bundle again, in seconds: the
/// `spiffe_refresh_hint` of the bundle document.
///
/// The keys IAM mints with a provider are the ones it "rotates on its own schedule"
/// (`WorkloadIdentityJwtOutboundSignerDetail`), so a holder of the bundle has to come back for
/// the authorities of the domain rather than cache them forever. Five minutes is this
/// emulator's own figure — the standard fixes no value and IAM publishes none — short enough
/// that a workload picks up a changed set promptly and long enough not to make a fetch per
/// credential.
const SPIFFE_BUNDLE_REFRESH_HINT_SECONDS: u32 = 300;

/// A document a workload identity provider publishes under its own issuer root, which this
/// service serves on an anonymous `GET` (`crate::service`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkloadIdentityProviderDocument {
    /// The SPIFFE trust bundle of the provider's trust domain, published at the address the
    /// provider reports as its `BundleEndpointUrl`.
    TrustBundle,
    /// The provider's JSON Web Key Set, published under the discovery root the provider
    /// reports as its `OidcIssuerUri`.
    KeySet,
    /// The OpenID Connect discovery document of that root, which is what makes the root a
    /// discovery root: a relying party reads the issuer and the location of the key set out
    /// of it before it verifies a credential the provider issued. It is the one discovery
    /// document this service renders ([`openid_configuration`]), with the algorithms the
    /// provider's own signers name.
    Discovery,
}

/// The provider id and the document `uri` addresses, and `None` for every other path.
///
/// A provider publishes its documents under its own issuer root, which is this emulator's
/// endpoint followed by the provider's resource type and its id
/// ([`workload_identity_oidc_issuer_uri`]) — so the paths read here are
/// `/workload-identity-provider/<ProviderId>/bundle`,
/// `/workload-identity-provider/<ProviderId>/.well-known/openid-configuration` and
/// `/workload-identity-provider/<ProviderId>/.well-known/jwks.json`. Only the FORM is read:
/// WHICH provider holds that id is decided by the store when the document is served.
///
/// The locator may carry a query or a fragment, and an absolute request target carries a
/// scheme and authority before the path; both are dropped by the shared reading of a request
/// path ([`::service_common::openid_discovery::request_path`]).
#[must_use]
pub fn workload_identity_provider_document_route(
    uri: &str,
) -> Option<(&str, WorkloadIdentityProviderDocument)> {
    let under = ::service_common::openid_discovery::request_path(uri)?
        .strip_prefix('/')?
        .strip_prefix(WORKLOAD_IDENTITY_PROVIDER_RESOURCE_TYPE)?
        .strip_prefix('/')?;
    let (provider_id, tail) = under.split_once('/')?;
    if provider_id.is_empty() {
        return None;
    }
    let document = match tail {
        WORKLOAD_IDENTITY_BUNDLE_PATH_SEGMENT => WorkloadIdentityProviderDocument::TrustBundle,
        ::service_common::openid_discovery::JWKS_DOCUMENT_PATH => {
            WorkloadIdentityProviderDocument::KeySet
        }
        ::service_common::openid_discovery::OPENID_CONFIGURATION_DOCUMENT_PATH => {
            WorkloadIdentityProviderDocument::Discovery
        }
        _ => return None,
    };
    Some((provider_id, document))
}

/// The provider's issuer URI: "it matches the `iss` claim of the JWT SPIFFE Verifiable
/// Identity Document (SVID) credentials that the provider issues, and it is the OpenID
/// Connect (OIDC) discovery root for the provider's JSON Web Key Set (JWKS)"
/// (`WorkloadIdentityOutboundSigners$OidcIssuerUri`).
///
/// An address of THIS emulator, rooted at the base the request that is being answered reached
/// it at ([`workload_identity_published_base`]), under the provider's own id — which is what a
/// caller resolving the JWKS has to be able to reach. The id rather than the name, because the
/// id "does not change for the life of the provider" (`$ProviderId`).
#[must_use]
pub fn workload_identity_oidc_issuer_uri(base: &str, provider_id: &str) -> String {
    format!(
        "{}/{WORKLOAD_IDENTITY_PROVIDER_RESOURCE_TYPE}/{provider_id}",
        base.trim_end_matches('/')
    )
}

/// The provider's "SPIFFE trust bundle endpoint for the provider's trust domain"
/// (`WorkloadIdentityOutboundSigners$BundleEndpointUrl`): the bundle published under the
/// provider's own issuer root ([`workload_identity_oidc_issuer_uri`]), so it too is an address
/// of this emulator — and the one this service answers the bundle at
/// ([`workload_identity_provider_document_route`]).
#[must_use]
pub fn workload_identity_bundle_endpoint_url(issuer_uri: &str) -> String {
    format!("{issuer_uri}/{WORKLOAD_IDENTITY_BUNDLE_PATH_SEGMENT}")
}

/// The BASE URL the addresses a provider publishes are rooted at, for the request being
/// answered: `scheme://host[:port]`, with the provider's own path appended to it
/// ([`workload_identity_oidc_issuer_uri`]).
///
/// Both published addresses exist to be DEREFERENCED — a relying party resolves the discovery
/// root to find the key set behind the `iss` claim of a credential it holds, a workload fetches
/// the trust bundle of the domain — so the base is composed out of the two shared readings an
/// address of this emulator is published under, and never out of this process's own socket
/// alone:
///
/// * WHICH address of this process to name is the reading for an address handed to a caller to
///   follow LATER ([`::service_common::data_plane_addressing::announced_bound_emulator_authority`]):
///   the endpoint this request reached this emulator at leads — what a forwarding front end
///   states the client dialled it at, then what the request states about itself, each taken only
///   where this process answers on that host — and the address this process reports for itself
///   (`ctx.endpoint()`) stands behind them. A base frozen at the port this process reports would
///   send a holder of the `iss` to an address it cannot reach whenever it reached this emulator
///   through another of its front doors.
/// * HOW to spell it is the reading for an address a client DIALS with a client of its own
///   ([`::service_common::data_plane_addressing::announced_dialable_authority`]): what follows one
///   of these addresses is an OIDC or SPIFFE client, which resolves the host and presents it in
///   the TLS `server_name` extension, so the loopback interface is published under the name RFC
///   6761 reserves for it rather than as an address literal — the same socket, by the spelling
///   every resolver answers and this process's certificate names — with the port it was reached
///   at. Every other authority is published as reached.
#[must_use]
pub fn workload_identity_published_base(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    let reached = ::service_common::data_plane_addressing::announced_bound_emulator_authority(
        ctx.parts(),
        ctx.endpoint().as_str(),
    );
    format!(
        "{scheme}://{authority}",
        scheme = ::service_common::data_plane_addressing::ANNOUNCED_SCHEME,
        authority =
            ::service_common::data_plane_addressing::announced_dialable_authority(&reached),
    )
}

/// The segment [`workload_identity_bundle_endpoint_url`] publishes the trust bundle under,
/// which is the resource this emulator serves that bundle at: the bundle sits BESIDE the
/// issuer's discovery root rather than at it, so the two addresses a provider reports are
/// distinct.
const WORKLOAD_IDENTITY_BUNDLE_PATH_SEGMENT: &str = "bundle";

/// The sentence a fetch of a provider document at an address no provider of this account
/// publishes is answered with, beside the 404 it is answered as. These documents are not
/// modelled operations, so the refusal is not one of IAM's API errors: it is the plain JSON
/// an anonymous fetch of a document that is not published gets.
pub const WORKLOAD_IDENTITY_PROVIDER_DOCUMENT_NOT_PUBLISHED: &str =
    "No workload identity provider publishes a document at this address.";

impl ComAmazonawsIamAwsidentitymanagementv20100508State {
    /// The provider `provider_id` publishes `document`, or `None` when this account holds no
    /// provider under that id or that provider publishes nothing — which is every provider
    /// with no trust domain, since those are minted no signing material.
    ///
    /// The provider is resolved by its ID rather than its name, because the id is what the
    /// published addresses carry ([`workload_identity_oidc_issuer_uri`]). `issuer` is the
    /// discovery root the fetch was made under, which the discovery document states back as
    /// its own `issuer` (see [`openid_configuration`]) — `None`
    /// for a fetch that addressed no host at all, which named no root and so is published no
    /// discovery document, while the key set and the trust bundle, which state no root, are
    /// published to it all the same.
    ///
    /// A READ: nothing is written whichever way it answers, and only the PUBLIC half of a key
    /// is in what it answers with.
    #[must_use]
    pub fn workload_identity_provider_document(
        &self,
        provider_id: &str,
        document: WorkloadIdentityProviderDocument,
        issuer: Option<&str>,
    ) -> Option<::serde_json::Value> {
        let keys = self
            .workload_identity_providers
            .values()
            .find(|provider| provider.provider_id == provider_id)?
            .outbound_signing_keys
            .as_ref()?;
        // Every document is about the keys the provider signs under: the key set under its
        // discovery root publishes them, the trust bundle of its trust domain states the same
        // keys as the authorities that verify the credentials the domain issues, and the
        // discovery document names where that key set is and which algorithms it covers.
        Some(match document {
            WorkloadIdentityProviderDocument::TrustBundle => keys.published_trust_bundle(),
            WorkloadIdentityProviderDocument::KeySet => keys.published_key_set(),
            WorkloadIdentityProviderDocument::Discovery => {
                openid_configuration(issuer?, &keys.published_signing_algorithms())
            }
        })
    }
}
