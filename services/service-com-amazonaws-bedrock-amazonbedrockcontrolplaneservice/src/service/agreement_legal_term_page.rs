// SPDX-License-Identifier: CC0-1.0

//! The ROUTE that answers at the address an agreement offer publishes for its LEGAL TERM.
//!
//! `LegalTerm$url` is an address a client dereferences — a client that shows or archives the
//! contract before calling `CreateFoundationModelAgreement` fetches it — so this emulator
//! publishes it on its own endpoint ([`crate::state::legal_term_document_path`]); this module
//! is the other half of that address: the claim that says a fetch of it is this service's to
//! answer, and the answer itself.
//!
//! The fetch carries no credential and names no modelled operation: the document is opened by
//! whatever browser, probe or test holds the address, exactly as AWS serves the contract off
//! the marketplace's own document host. So the claim is on the PATH this service itself
//! minted, and the answer is a web page rather than a modelled API envelope. That path is a
//! CAPABILITY rather than a shape: it carries the authenticator this process minted for the
//! document ([`crate::state::addresses_legal_term_document`] verifies it before anything is
//! served), so an address a caller assembled out of this plane's layout is claimed by nobody
//! and answered by nothing. Nothing account-specific is behind it either — the contract is
//! published for the KIND of offer, and every caller that can list the offers is handed its
//! address.

use aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
use smithy_server_runtime::http;

/// Whether `parts` addresses the legal-term document, for a request that resolved no routing
/// key of its own: a `GET` (or the `HEAD` that asks only what is there) of exactly the path
/// [`crate::state::legal_term_document_path`] mints, authenticator and all.
pub fn claimed(parts: &http::request::Parts) -> bool {
    if parts.method != http::Method::GET && parts.method != http::Method::HEAD {
        return false;
    }
    crate::state::addresses_legal_term_document(&parts.uri.to_string())
}

/// The document a fetch of `req` serves, or `None` when `req` addresses no document of this
/// service — which leaves the request to the answer it would otherwise get.
///
/// The authenticator the address carries is verified first
/// ([`crate::state::addresses_legal_term_document`]), so only an address this service published
/// is answered at all; everything else leaves this seam as it found it.
///
/// A READ of published data: the document restates the term every offer of this control plane
/// is made on, so fetching it changes nothing a later caller sees.
pub fn answer(req: &aws_smithy_runtime_api::http::Request) -> Option<RtResponse> {
    let body_wanted = match req.method() {
        "GET" => true,
        "HEAD" => false,
        _ => return None,
    };
    if !crate::state::addresses_legal_term_document(req.uri()) {
        return None;
    }
    let document = crate::state::legal_term_document().into_bytes();
    let length = document.len();
    let body = if body_wanted { document } else { Vec::new() };
    let mut response = RtResponse::new(
        StatusCode::try_from(200).ok()?,
        ::aws_smithy_types::body::SdkBody::from(body),
    );
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        crate::state::LEGAL_TERM_DOCUMENT_MEDIA_TYPE.to_string(),
    );
    // The size of the document itself, which is what a `HEAD` of it reports with no body.
    headers.insert("content-length", length.to_string());
    // Served from this emulator's own origin, so the type it announces is the only type it
    // may be treated as.
    headers.insert("x-content-type-options", "nosniff");
    Some(response)
}
