// SPDX-License-Identifier: CC0-1.0

//! How a request that FOLLOWS one of the presigned download URLs this service hands out is
//! refused: the envelope every such refusal travels in, and which class an unusable presigned
//! credential belongs to.
//!
//! `GetFunction` reports `Code$Location` ("A presigned URL that you can use to download the
//! deployment package") and `GetLayerVersion` reports `Content$Location` ("A link to the layer
//! archive in Amazon S3 that is valid for 10 minutes"). Both are OBJECT STORE addresses: the
//! caller follows them with no `Authorization` header, the credential travelling in the URL's
//! own query instead, and every client of such a URL — the AWS SDKs, the CLI, any S3-style
//! fetcher — reads a refusal of it as an XML `<Error>` document carrying the store's `<Code>`
//! and `<Message>`. A refusal rendered in this service's restJson1 envelope is a body such a
//! client cannot classify at all, whatever its code says.
//!
//! The emulator verifies every signature centrally and a service never checks one itself, so
//! the verdict about the credential a followed URL carries is the authentication layer's, and
//! the one seam handed that verdict is this service's own definition, where `refusal_response`
//! renders it ([`super::function_url_refusal`] wraps it). That layer reaches ONE verdict for
//! every credential it will not admit except a signature that does not verify, so WHICH class
//! the object store words the refusal in is read from the URL's own query beside it:
//!
//! * a query that ATTEMPTS the query presentation without stating every parameter that
//!   presentation requires has asked for query-string authorization it did not supply —
//!   `AuthorizationQueryParametersError`, the one class of the three AWS answers at HTTP 400,
//!   because the request is malformed rather than unauthorized;
//! * a signature the layer could not verify under the credential it names — one altered after
//!   it was issued, and one replayed against another object, because a SigV4 signature covers
//!   the path it was minted for — `SignatureDoesNotMatch`;
//! * a URL presented after the window it states has passed, and one presenting no credential
//!   at all — `AccessDenied`, each with the store's own sentence for it.
//!
//! Each sentence is FIXED text for its class, interpolating nothing from the request: the
//! parameter list is the one the query presentation requires, not the ones this request left
//! out, and no refusal reflects a caller's own query back to whoever sent it.
//!
//! Nothing here reads a credential, a secret or any state: the request is read for the PATH it
//! addresses and for which parameters its own query states, through `service_common`'s one
//! reading of a SigV4 query presentation — the same reading the rest of this workspace judges
//! a presigned URL's form by. The `<Error>` document itself and the sentence each class is
//! worded with are the STORE's rather than this service's, so they live in
//! `service_common::object_store_refusal` for every service that publishes such an address.

use ::std::time::SystemTime;

use ::service_common::object_store_refusal::{
    refusal, ACCESS_DENIED_CODE, ACCESS_DENIED_MESSAGE, MALFORMED_QUERY_CODE,
    MALFORMED_QUERY_MESSAGE, MALFORMED_QUERY_STATUS, REQUEST_EXPIRED_MESSAGE,
    SIGNATURE_MISMATCH_CODE, SIGNATURE_MISMATCH_MESSAGE, UNUSABLE_CREDENTIAL_STATUS,
};

use super::*;

/// Whether `req` addresses an object in one of the download stores this service publishes its
/// presigned URLs into, by the same reading of the path that claims such a request for the
/// download plane ([`super::addresses_download_object`]) — so the plane that serves an object
/// and the refusal that turns a caller away from it cannot disagree about which requests
/// belong to it.
pub(super) fn addresses_a_download_object(req: &RtRequest) -> bool {
    crate::state::addresses_download_store(service_common::request_path(req.uri()))
}

/// How the object store these downloads stand in for words the credential verdict the
/// authentication layer `reported` about `req` — see the module docs for the three classes. The
/// document itself is the store's, held once for every service that publishes such an address
/// ([`refusal`]).
pub(super) fn credential_refusal(req: &RtRequest, reported: &str) -> RtResponse {
    let query = req.uri().split_once('?').map_or("", |(_, query)| query);
    if attempts_query_authorization(query) && !states_every_query_parameter(query) {
        return refusal(
            MALFORMED_QUERY_STATUS,
            MALFORMED_QUERY_CODE,
            MALFORMED_QUERY_MESSAGE,
        );
    }
    if reported == SIGNATURE_MISMATCH_CODE {
        return refusal(
            UNUSABLE_CREDENTIAL_STATUS,
            SIGNATURE_MISMATCH_CODE,
            SIGNATURE_MISMATCH_MESSAGE,
        );
    }
    // A URL whose own window has passed states every parameter and carries a signature that
    // verifies; what it no longer has is a window containing this instant.
    if attempts_query_authorization(query)
        && !::service_common::sigv4_presentation::presigned_window_holds(query, SystemTime::now())
    {
        return refusal(
            UNUSABLE_CREDENTIAL_STATUS,
            ACCESS_DENIED_CODE,
            REQUEST_EXPIRED_MESSAGE,
        );
    }
    refusal(
        UNUSABLE_CREDENTIAL_STATUS,
        ACCESS_DENIED_CODE,
        ACCESS_DENIED_MESSAGE,
    )
}

/// ONE refusal of a download request, in the `<Error>` document an object store answers with:
/// its `<Code>` and its `<Message>`, under `application/xml`.
///
/// The document is the STORE's, held once for every service that publishes such an address
/// ([`refusal`]); this is the name the download plane of this service reaches it by. Every code
/// and sentence this module and that plane pass is a constant written out beside the class it
/// words — never built from the request — and each is still output-encoded on the way into the
/// document.
pub(super) fn object_error(status: u16, code: &str, message: &str) -> RtResponse {
    refusal(status, code, message)
}

/// Every query parameter version 4 query-string authorization is made of, as
/// `service_common`'s one reading of that presentation names them — the credential scope
/// itself spelled here, which that module reads through its own reader of a presigned
/// credential (`service_common::presigned_url_credential`) rather than publishing a name for.
const QUERY_AUTHORIZATION_PARAMETERS: [&str; 6] = [
    ::service_common::sigv4_presentation::PRESIGNED_ALGORITHM,
    PRESIGNED_CREDENTIAL,
    ::service_common::sigv4_presentation::PRESIGNED_SIGNATURE,
    ::service_common::sigv4_presentation::PRESIGNED_DATE,
    ::service_common::sigv4_presentation::PRESIGNED_SIGNED_HEADERS,
    ::service_common::sigv4_presentation::PRESIGNED_EXPIRES,
];

/// The query field a presigned request states its credential SCOPE in (AWS General Reference,
/// *Authenticating requests: using query parameters*).
const PRESIGNED_CREDENTIAL: &str = "X-Amz-Credential";

/// Whether `query` ATTEMPTS query-string authorization: it states at least one of the
/// parameters that presentation is made of.
///
/// A request stating none of them asked for no query authorization at all — it followed the
/// address with no credential — so it is not one that supplied an incomplete presentation.
fn attempts_query_authorization(query: &str) -> bool {
    QUERY_AUTHORIZATION_PARAMETERS
        .iter()
        .any(|parameter| stated(query, parameter))
}

/// Whether `query` states EVERY parameter that presentation requires. A parameter present with
/// no value states nothing, exactly as it does for the rest of this workspace's reading of a
/// presigned URL.
fn states_every_query_parameter(query: &str) -> bool {
    QUERY_AUTHORIZATION_PARAMETERS
        .iter()
        .all(|parameter| stated(query, parameter))
}

/// Whether `query` carries `parameter` with a value, read through this workspace's one reader
/// of a raw query string.
fn stated(query: &str, parameter: &str) -> bool {
    ::service_common::query_parameter(query, parameter).is_some_and(|value| !value.is_empty())
}
