// SPDX-License-Identifier: CC0-1.0

//! The LEGAL TERM document a published model's agreement offer is accepted under, and the
//! address THIS EMULATOR serves that document at.
//!
//! `LegalTerm$url` is "URL to the legal term document"
//! (`smithy_query(query="shape",shape="LegalTerm")`), so it is an address a client
//! DEREFERENCES rather than text it displays: a client that shows or archives the contract
//! before calling `CreateFoundationModelAgreement` fetches it. AWS serves that document off
//! the marketplace's own document host, which this emulator neither owns nor is reached on,
//! so the one thing the member can carry here is an address THIS PROCESS ANSWERS ON — the
//! same rule every other address this tree publishes for a client to fetch follows
//! (`service_common::data_plane_addressing`). An address published on anything else is one a
//! client can render but never fetch, and the agreement-acceptance walk then fails at the
//! document rather than at the offer.
//!
//! So the offer carries the PATH of the document ([`legal_term_document_path`]) and never an
//! absolute URL: the authority is read off the answering request at the moment of the read
//! ([`announced_document_base`]) and stamped on where the offers are reported, and
//! `crate::service` answers a fetch of that path with the document itself
//! ([`legal_term_document`]).
//!
//! A fetch of that address carries NO credential of its own — it is opened by whatever
//! browser, probe or test holds it, which is how such a document is served — so it reaches
//! `crate::service::override_routing_error` ahead of anything that could resolve a caller, and
//! the ADDRESS is what stands in for the read that handed it out. An address a caller could
//! have derived stands in for nothing, since the plane's layout is in this source, so the path
//! carries one further segment: the authenticator this process's own secret produces over the
//! document it names ([`document_authenticator`]). The route reads it back under that same
//! secret BEFORE anything is served ([`addresses_legal_term_document`]), so a path a caller
//! assembled and one another process minted are refused alike.
//!
//! The secret is drawn from the system's randomness the first time an address is published,
//! held only in memory and never reported, so it cannot be read out of a response, a log or
//! this source; it is the one `service_common::page_tokens` keeps for a value a service hands
//! out and takes back, which is also what authenticates this service's pagination cursors
//! (`crate::state::pagination_tokens`).
//!
//! ONE document for the whole class, because the term is published for the KIND of offer
//! rather than per model: every offer this control plane publishes is made on the standard
//! contract, so one address is published and one document is served there.

use ::std::sync::LazyLock;

use ::service_common::data_plane_addressing::{first_segment, EMULATOR_PATH_NAMESPACE};
use ::service_common::page_tokens::PageTokenKey;

/// The segment that names this service's legal-term document plane, behind the reserved
/// namespace segment every plane this emulator serves at its own front door is addressed
/// under (`service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`):
/// `/_aws/bedrock-agreement-legal-term/{document}`.
///
/// Shared by the path an offer carries and by the route that answers there, so the address
/// this service publishes is the address it serves.
pub const AGREEMENT_LEGAL_TERM_PLANE_SEGMENT: &str = "bedrock-agreement-legal-term";

/// The last path segment of the document: WHICH document is served there, named after the
/// contract it is — the standard contract for AWS Marketplace, in the revision every offer
/// made without a custom licence of its own is governed by.
const LEGAL_TERM_DOCUMENT_FILE: &str = "standard-contract-for-aws-marketplace-2022-07-14";

/// The media type the document is served as: a web page, from this emulator's own origin,
/// as every other document this tree serves at its front door is.
pub const LEGAL_TERM_DOCUMENT_MEDIA_TYPE: &str = "text/html; charset=utf-8";

/// The published title of the document, which is the contract an offer is accepted under.
const LEGAL_TERM_DOCUMENT_TITLE: &str = "Standard Contract for AWS Marketplace";

/// The revision of that contract this control plane publishes offers under, as the document
/// states it.
const LEGAL_TERM_DOCUMENT_REVISION: &str = "2022-07-14";

/// The secret this process mints the authenticator of the published address under.
static ADDRESS_KEY: LazyLock<PageTokenKey> = LazyLock::new(PageTokenKey::new);

/// The authenticator the published address carries, over the document it names.
///
/// Rendered as hexadecimal, which is one URL path segment carrying no character a URL
/// encodes, through the `hex` crate rather than a second rendering written out here.
fn document_authenticator() -> String {
    ::hex::encode(ADDRESS_KEY.mint(LEGAL_TERM_DOCUMENT_FILE))
}

/// Whether `candidate` is the authenticator this process minted for the document.
///
/// Verified with the constant-time comparison `service_common::page_tokens` makes, so a
/// refusal tells a caller nothing about how close its value was; a value that is not
/// hexadecimal at all and one this process did not mint are refused alike.
fn authenticates(candidate: &str) -> bool {
    ::hex::decode(candidate)
        .ok()
        .and_then(|minted| ADDRESS_KEY.cursor_of(&minted))
        .is_some_and(|minted_for| minted_for == LEGAL_TERM_DOCUMENT_FILE)
}

/// The request path the legal-term document is served at, which is what an offer CARRIES for
/// `LegalTerm$url` until a read announces it on the authority that read arrived on.
///
/// It carries the authenticator this process minted for the document ([`document_authenticator`]),
/// because a fetch of it presents no credential of its own: an address assembled out of the
/// plane's layout is one this service never handed out.
#[must_use]
pub fn legal_term_document_path() -> String {
    format!(
        "/{EMULATOR_PATH_NAMESPACE}/{AGREEMENT_LEGAL_TERM_PLANE_SEGMENT}/{}/{LEGAL_TERM_DOCUMENT_FILE}",
        document_authenticator()
    )
}

/// Where a client reaches a document this service stores the path `path` for: the address
/// THIS emulator answers requests at (`endpoint_base`) followed by that document's own path.
///
/// A stored value that is not a path at all is published content rather than an address and
/// is reported exactly as stored, so one reading serves both.
#[must_use]
pub fn announced_document(path: &str, endpoint_base: &str) -> String {
    match path.starts_with('/') {
        true => format!("{}{path}", endpoint_base.trim_end_matches('/')),
        false => path.to_string(),
    }
}

/// The base URL — scheme and authority, no path — the documents this service publishes are
/// ANNOUNCED on, for the request `ctx` is answering: the address this emulator answers a
/// fetch of them at, by the one reading the tree states for every plane served at the front
/// door (`service_common::data_plane_addressing::announced_emulator_base`) — the authority
/// the answering request arrived on, and the endpoint this process is served at for a request
/// that states none a fetch can lead back here by.
#[must_use]
pub fn announced_document_base(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    ::service_common::data_plane_addressing::announced_emulator_base(
        ctx.parts(),
        ctx.endpoint().as_str(),
    )
}

/// Whether `uri` addresses the legal-term document this service publishes: exactly the path
/// [`legal_term_document_path`] mints, carrying the authenticator this process minted for the
/// document, and nothing below it — a document is one page, not a path space.
///
/// The authenticator is checked HERE, before anything is served, so an address a caller
/// assembled out of this plane's layout addresses nothing at all.
#[must_use]
pub fn addresses_legal_term_document(uri: &str) -> bool {
    let path = uri.split(['?', '#']).next().unwrap_or(uri);
    let path = match path.split_once("://") {
        Some((_scheme, authority_and_path)) => authority_and_path
            .find('/')
            .map_or("/", |at| &authority_and_path[at..]),
        None => path,
    };
    let Some((namespace, rest)) = first_segment(path) else {
        return false;
    };
    if namespace != EMULATOR_PATH_NAMESPACE {
        return false;
    }
    let Some((plane, rest)) = first_segment(rest) else {
        return false;
    };
    if plane != AGREEMENT_LEGAL_TERM_PLANE_SEGMENT {
        return false;
    }
    let Some((candidate, rest)) = first_segment(rest) else {
        return false;
    };
    first_segment(rest).is_some_and(|(file, below)| {
        file == LEGAL_TERM_DOCUMENT_FILE && below == "/" && authenticates(candidate)
    })
}

/// The document served at that address: the legal term an agreement offer of a published
/// model is accepted under, as a page.
///
/// It states what the term IS — the contract an acceptance binds the account to, and the
/// revision of it this control plane publishes offers under — so a client that follows
/// `LegalTerm$url` reads the document the offer named rather than a placeholder.
///
/// Published data, rendered from the two published facts above: nothing a request carries
/// reaches it, so every fetch of the address reads the same document.
#[must_use]
pub fn legal_term_document() -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
         <title>{LEGAL_TERM_DOCUMENT_TITLE}</title></head>\n<body>\n\
         <h1>{LEGAL_TERM_DOCUMENT_TITLE}</h1>\n\
         <p>Revision {LEGAL_TERM_DOCUMENT_REVISION}.</p>\n\
         <p>This is the legal term an agreement offer of a foundation model published by a \
         third-party provider is made on. Accepting such an offer binds the account to this \
         contract for its use of that model.</p>\n\
         </body>\n</html>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the address an offer publishes for its legal term resolves back to the document
    /// this service serves, and nothing else does — including a path of this plane's own shape
    /// whose authenticator this process did not mint.
    ///
    /// The rows span the forms a request target takes (origin form, absolute form, a query
    /// string, a fragment) and the near misses that are not this document (another plane, the
    /// plane with no document named, a path below the document, another file of the plane, a
    /// path with no authenticator at all, one carrying a forged authenticator, one carrying the
    /// document's own name there, and a path outside the reserved namespace).
    #[test]
    fn only_the_published_document_path_addresses_the_document() {
        let path = legal_term_document_path();
        let minted = document_authenticator();
        let forged = minted.replacen(['0', 'a'], "1", 1);
        let rows: &[(&str, String, bool)] = &[
            ("the published path in origin form", path.clone(), true),
            (
                "the published path in absolute form",
                format!("https://127.0.0.1:9297{path}"),
                true,
            ),
            (
                "the published path with a query string",
                format!("{path}?download=1"),
                true,
            ),
            (
                "the published path with a fragment",
                format!("{path}#terms"),
                true,
            ),
            (
                "another plane of the reserved namespace",
                format!("/{EMULATOR_PATH_NAMESPACE}/another-plane/{minted}/{LEGAL_TERM_DOCUMENT_FILE}"),
                false,
            ),
            (
                "the plane with no document named",
                format!("/{EMULATOR_PATH_NAMESPACE}/{AGREEMENT_LEGAL_TERM_PLANE_SEGMENT}"),
                false,
            ),
            ("a path below the document", format!("{path}/appendix"), false),
            (
                "another file of the plane",
                format!("/{EMULATOR_PATH_NAMESPACE}/{AGREEMENT_LEGAL_TERM_PLANE_SEGMENT}/{minted}/other"),
                false,
            ),
            (
                "the plane with no authenticator at all",
                format!("/{EMULATOR_PATH_NAMESPACE}/{AGREEMENT_LEGAL_TERM_PLANE_SEGMENT}/{LEGAL_TERM_DOCUMENT_FILE}"),
                false,
            ),
            (
                "an authenticator this process did not mint",
                format!("/{EMULATOR_PATH_NAMESPACE}/{AGREEMENT_LEGAL_TERM_PLANE_SEGMENT}/{forged}/{LEGAL_TERM_DOCUMENT_FILE}"),
                false,
            ),
            (
                "the document's own name where the authenticator belongs",
                format!(
                    "/{EMULATOR_PATH_NAMESPACE}/{AGREEMENT_LEGAL_TERM_PLANE_SEGMENT}/\
                     {LEGAL_TERM_DOCUMENT_FILE}/{LEGAL_TERM_DOCUMENT_FILE}"
                ),
                false,
            ),
            (
                "the same spelling outside the reserved namespace",
                format!("/{AGREEMENT_LEGAL_TERM_PLANE_SEGMENT}/{minted}/{LEGAL_TERM_DOCUMENT_FILE}"),
                false,
            ),
            ("a modelled control-plane route", "/foundation-models".to_string(), false),
        ];
        for (case, uri, expected) in rows {
            let addressed = addresses_legal_term_document(uri);
            assert_eq!(
                addressed, *expected,
                "case {case:?} ({uri:?}): expected {expected:?}, got {addressed:?}"
            );
        }
    }

    /// RULE: a stored PATH is announced on the authority the answering request arrived on,
    /// and a stored value that is no path at all is reported as stored.
    ///
    /// The rows span the forms a base takes (with and without a trailing separator, a name
    /// and a literal, another port) and a stored value that is already an absolute address.
    #[test]
    fn a_stored_path_is_announced_on_the_answering_endpoint() {
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a loopback literal base",
                "/a/document",
                "https://127.0.0.1:9297",
                "https://127.0.0.1:9297/a/document",
            ),
            (
                "a base with a trailing separator",
                "/a/document",
                "https://127.0.0.1:9297/",
                "https://127.0.0.1:9297/a/document",
            ),
            (
                "a base naming a host and another port",
                "/a/document",
                "https://localhost:38377",
                "https://localhost:38377/a/document",
            ),
            (
                "a stored value that is not a path",
                "support@example.invalid",
                "https://127.0.0.1:9297",
                "support@example.invalid",
            ),
        ];
        for (case, stored, base, expected) in rows {
            let announced = announced_document(stored, base);
            assert_eq!(
                &announced, expected,
                "case {case:?}: expected {expected:?}, got {announced:?}"
            );
        }
    }
}
