// SPDX-License-Identifier: CC0-1.0

//! How a request that FOLLOWS one of the presigned LOG DOWNLOAD addresses this service hands
//! out is refused.
//!
//! `GetSystemLogsForJobRun` reports `SystemLogsUrl` ("The URL to download the system logs for
//! the job run") and `GetSystemLogsForSession` reports the same member for a session. Both are
//! OBJECT STORE addresses: the caller follows them with a plain HTTP client or a browser and no
//! `Authorization` header, the credential travelling in the URL's own query instead, and every
//! client of such a URL — the AWS SDKs, the CLI, any S3-style fetcher, a browser-side uploader —
//! reads a refusal of it as an XML `<Error>` document carrying the store's `<Code>` and
//! `<Message>`. A refusal rendered in this service's awsJson envelope is a body such a client
//! cannot classify at all, whatever its code says: a caller then sees a bare 403 with no code
//! and cannot tell a bad signature from an authorization denial.
//!
//! The emulator verifies every signature centrally and a service never checks one itself, so the
//! verdict about the credential a followed URL carries is the authentication layer's, and the one
//! seam handed that verdict is this service's own definition, where `refusal_response` renders
//! it ([`PresignedDownloadRefusalDefinition`] wraps it). Two classes reach that seam, and the
//! store words each with its own fixed sentence
//! (`service_common::object_store_refusal`, where the document and the wording live for every
//! service that publishes such an address):
//!
//! * a signature the layer could not verify under the credential the URL names — one altered
//!   after the address was handed out, and one replayed against another address, because a SigV4
//!   signature covers the path it was minted for — is `SignatureDoesNotMatch`;
//! * every other credential the layer would not admit — a key id it resolves to nothing among
//!   them — is `AccessDenied`, the store's own answer for a fetch it will not serve.
//!
//! Each sentence is FIXED text for its class, interpolating nothing from the request: no refusal
//! reflects a caller's own query back to whoever sent it.
//!
//! The store words two further classes of download refusal — an address presented after the
//! window it states has passed, and a query that attempts the presigned presentation without
//! stating every parameter it requires. Neither reaches this seam: such a request presents no
//! presentation this emulator's verifier reads, so it is authenticated against no operation at
//! all (the model binds none to these paths) and is answered by the routing layer before any
//! refusal is worded. They are therefore left to that layer rather than worded here for a verdict
//! nothing reports.
//!
//! Only an address that stands for a LOG OBJECT is worded this way. The monitoring DASHBOARD
//! address (`GetDashboardUrl`) is a UI endpoint rather than an object of a store, and every
//! other request of this service is an API call, so each keeps this service's own envelope.
//!
//! Nothing here reads a credential, a secret or any state: the request is read for the PATH it
//! addresses and for the method it was followed with.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::service_common::object_store_refusal::{
    refusal, ACCESS_DENIED_CODE, ACCESS_DENIED_MESSAGE, SIGNATURE_MISMATCH_CODE,
    SIGNATURE_MISMATCH_MESSAGE, UNUSABLE_CREDENTIAL_STATUS,
};
use ::smithy_server_runtime::{
    ErasedServiceDefinition, OperationRoutingTable, Refused, ServerHttpProtocol, ServiceIdentity,
    WireProtocol,
};

use super::presigned_downloads::{decoded_segments, FETCH_METHOD};

/// A service definition that answers a refused PRESIGNED LOG DOWNLOAD the way the object store
/// those downloads stand in for does, and everything else exactly as the definition it wraps
/// does.
///
/// Identity, the routing table, the protocol and every other renderer come from that definition
/// untouched — nothing model-derived is restated here. Generic over the wrapped definition
/// rather than over an engine, so this file names no engine type.
pub struct PresignedDownloadRefusalDefinition<D> {
    inner: D,
}

impl<D: ErasedServiceDefinition> PresignedDownloadRefusalDefinition<D> {
    /// Wrap `inner`, answering a refused presigned log download as the object store answers one.
    pub fn wrapping(inner: D) -> Self {
        Self { inner }
    }

    /// The definition this one wraps, for the questions that definition answers in its own right
    /// rather than through [`ErasedServiceDefinition`] — whether the generated routing table can
    /// serve a request at all
    /// (`service_common::query_error_envelope::RequestIdEnvelopeDefinition::routes`), which this
    /// service's routing seam asks before it claims one.
    pub fn inner(&self) -> &D {
        &self.inner
    }
}

/// Whether `req` addresses one of the LOG objects this service hands a presigned download
/// address out for: a job run's system log ([`crate::state::job_run_in_system_logs_path`]) or a
/// session's ([`crate::state::session_in_system_logs_path`]).
///
/// Read from the PATH — through the same percent-decoded view of it the routes that serve those
/// addresses read ([`decoded_segments`]) — and from the method such an address is signed for, so
/// the refusal and the route cannot disagree about which requests belong to the download plane.
/// Nothing of the credential is read here: WHETHER the request is one of these addresses is a
/// question about the address, and whether the caller may have it was already answered by the
/// authentication layer.
fn addresses_a_log_download(req: &RtRequest) -> bool {
    if req.method() != FETCH_METHOD {
        return false;
    }
    let segments = decoded_segments(req.uri());
    crate::state::job_run_in_system_logs_path(&segments).is_some()
        || crate::state::session_in_system_logs_path(&segments).is_some()
}

/// How the object store these downloads stand in for words the credential verdict the
/// authentication layer `reported` — see the module docs for the two classes. The document
/// itself is the store's, held once for every service that publishes such an address
/// (`service_common::object_store_refusal`).
fn credential_refusal(reported: &str) -> RtResponse {
    if reported == SIGNATURE_MISMATCH_CODE {
        return refusal(
            UNUSABLE_CREDENTIAL_STATUS,
            SIGNATURE_MISMATCH_CODE,
            SIGNATURE_MISMATCH_MESSAGE,
        );
    }
    refusal(
        UNUSABLE_CREDENTIAL_STATUS,
        ACCESS_DENIED_CODE,
        ACCESS_DENIED_MESSAGE,
    )
}

impl<D: ErasedServiceDefinition> ErasedServiceDefinition for PresignedDownloadRefusalDefinition<D> {
    fn identity(&self) -> &ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &OperationRoutingTable {
        self.inner.routing_table()
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        self.inner.routing_error_response(req)
    }

    fn framework_error_response(&self, error: ProtocolError, req: &RtRequest) -> RtResponse {
        self.inner.framework_error_response(error, req)
    }

    fn refusal_response(
        &self,
        error: ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        // The ONE refusal this seam words is the authentication one: a caller the emulator's own
        // verifier refused before any route ran, which is what a tampered or replayed download
        // address earns. Everything else — `chosen` included, so a wording this service chose
        // elsewhere is never dropped on the way past — falls through unchanged.
        if let ProtocolError::Unauthenticated { code, .. } = &error {
            if addresses_a_log_download(req) {
                return credential_refusal(code);
            }
        }
        self.inner.refusal_response(error, chosen, req)
    }

    fn wire_protocol(&self, req: &RtRequest) -> WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}
