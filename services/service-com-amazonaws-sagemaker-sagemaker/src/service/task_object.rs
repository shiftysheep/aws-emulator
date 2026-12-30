// SPDX-License-Identifier: CC0-1.0

//! Serves the ADDRESSES a rendered worker UI template hands a worker for the Amazon S3 objects
//! its task references, at the path [`crate::state::granted_object_path`] minted for each.
//!
//! A worker cannot be handed an `s3://` URI: the object behind one is private, so a worker UI
//! template pipes it through the filter that turns it into an address the worker's browser
//! fetches ([`crate::state::GRANT_READ_ACCESS_FILTER`]). `RenderUiTemplate` mints one such
//! address per object the template asks for ([`crate::state::GrantedObjectRead`]) and this
//! module serves it.
//!
//! # The role the grant records is WHO the fetch reads as
//!
//! `RenderUiTemplateInput$RoleArn` is "the Amazon Resource Name (ARN) that has access to the S3
//! objects that are used by the template", so a fetch of one of these addresses is a read made
//! AS that role — and the authorities in force decide it, in both halves an encrypted object
//! has ([`crate::state::granted_read_refusal`]): the object itself, against the bucket's own
//! policy and the grant in force on the role, and the KMS key it is sealed under, whose
//! `kms:Decrypt` is KMS's own decision. A read they withhold is answered `403 AccessDenied` —
//! the answer such a read gets from the object store itself — and serves no bytes.
//!
//! * a `GET` carrying a token no live grant holds is `403`, with a one-line reason and NOTHING
//!   about any object — including the fetch of an address whose window the clock has closed;
//! * a `GET` the role may not make is `403 AccessDenied`, in the envelope the object store
//!   answers a refused read in;
//! * a `GET` of an object the store holds nothing at is `404 NoSuchKey`, which is that store's
//!   own answer about it;
//! * a `GET` the role may make is the object's OWN bytes, served from this emulator's Amazon S3
//!   under the media type that store reports for it.
//!
//! The model binds no operation to that path — an address a worker's browser fetches is not an
//! API call, it is what the rendered content points at — so it is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table.
//!
//! Nothing is written here: the grant is read, the object is read, and what a later caller sees
//! is unchanged by the fetch.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use super::published_address::{
    answer, answer_bytes, decoded_segments, query_field, FETCH_METHOD, PLAIN_MEDIA_TYPE,
};

/// What a fetch carrying no live grant is answered with: the one-line reason, and nothing about
/// any object — a fetch this surface did not authenticate learns nothing from it, including
/// whether the address ever named an object.
const NOT_GRANTED: &str =
    "this address serves an object only to the holder of a live grant: render the worker UI \
     template again for a fresh address\n";

/// The media type an error this plane answers is carried in: the object store's own envelope is
/// XML, and this address stands in for one of its objects.
const ERROR_MEDIA_TYPE: &str = "application/xml";

/// The media type an object of unreported type is served under, as the object store's own
/// default for one.
const DEFAULT_OBJECT_MEDIA_TYPE: &str = "binary/octet-stream";

/// The object store's error code for a read its authorities withhold — relayed as that store
/// answers one, since this address serves one of its objects: Amazon S3 answers a read no
/// authority allows with `AccessDenied` under HTTP 403, carrying the sentence the authority that
/// withheld it worded ([`crate::state::granted_read_refusal`]).
const ACCESS_DENIED_CODE: &str = "AccessDenied";

/// The code and the message that store answers about a key it holds no object at.
const NO_SUCH_KEY_CODE: &str = "NoSuchKey";
const NO_SUCH_KEY_MESSAGE: &str = "The specified key does not exist.";

/// The Smithy auth scheme an empty override is spelled with: see [`ErasedOperation::auth_schemes`]
/// below.
const ANONYMOUS: &[&str] = &[];

/// Serves the granted-object addresses of this service.
///
/// Owns the shared engine, as an operation does: what it serves is the grant the render
/// recorded and the object that grant names, so a fetch and the render cannot disagree about
/// either.
pub struct TaskObjectRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> TaskObjectRoute<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// Whether this route serves `req`, which is what the service's `can_handle` and
    /// `override_operation` seams both ask.
    pub fn claims(&self, method: &str, uri: &str) -> bool {
        addressed_object(method, uri).is_some()
    }

    /// Serve one fetch of a granted address.
    async fn serve(&self, req: &RtRequest, ctx: &OperationContext<'_>) -> RtResponse {
        let Some(addressed) = addressed_object(req.method(), req.uri()) else {
            return answer(403, PLAIN_MEDIA_TYPE, NOT_GRANTED);
        };
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return answer(403, PLAIN_MEDIA_TYPE, NOT_GRANTED);
        };
        let now = std::time::SystemTime::now();
        // WHICH object this address serves and WHO it is read as, settled BEFORE anything is
        // read: the token the address carries is the credential this surface verifies for
        // itself, and a fetch carrying none, one no grant holds, or one whose window the clock
        // has closed is answered the reason and nothing else. The grant is COPIED out and the
        // guard released, so no store of this service is held across the awaited reads below.
        let granted = state
            .lock()
            .granted_object_read(&addressed.token, now)
            .cloned();
        let Some(granted) = granted else {
            return answer(403, PLAIN_MEDIA_TYPE, NOT_GRANTED);
        };
        // The grant is what says which object is served: an address whose path names another
        // object than the one its token was granted for is granted nothing. So the path names
        // the object for a reader's sake, and the token decides.
        let Some(location) = granted.location().filter(|location| {
            location.bucket == addressed.bucket && location.key == addressed.key
        }) else {
            return answer(403, PLAIN_MEDIA_TYPE, NOT_GRANTED);
        };
        // The read's own authorization, decided by the services that hold the documents (see
        // the module docs). Only what was ANSWERED refuses it, and what the holder is told is
        // the sentence the authority that withheld the read worded — naming the session the
        // read was made under, the action it asked for and the resource it asked for — relayed
        // in the envelope the object store answers a refused read in.
        if let Some(refusal) =
            crate::state::granted_read_refusal(&*self.engine, ctx, &granted, &location).await
        {
            return answer(
                403,
                ERROR_MEDIA_TYPE,
                &store_error(ACCESS_DENIED_CODE, &refusal),
            );
        }
        // The bytes are the OBJECT's own, read from the service that holds it over the
        // emulator's own in-process callback — never composed here.
        let client = crate::state::s3_client(ctx, &granted.region);
        let read = client
            .get_object()
            .bucket(&location.bucket)
            .key(&location.key)
            .send()
            .await;
        let Ok(object) = read else {
            return answer(
                404,
                ERROR_MEDIA_TYPE,
                &store_error(NO_SUCH_KEY_CODE, NO_SUCH_KEY_MESSAGE),
            );
        };
        let media_type = object
            .content_type()
            .unwrap_or(DEFAULT_OBJECT_MEDIA_TYPE)
            .to_string();
        let Ok(bytes) = object.body.collect().await else {
            return answer(
                404,
                ERROR_MEDIA_TYPE,
                &store_error(NO_SUCH_KEY_CODE, NO_SUCH_KEY_MESSAGE),
            );
        };
        answer_bytes(200, &media_type, bytes.to_vec())
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for TaskObjectRoute<Eng> {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(self.serve(req, ctx))
    }

    /// Who may reach this address: whoever holds a live grant for the object it names. The
    /// address is fetched by a worker's browser, which presents no SigV4 credential of its own,
    /// so the framework evaluates none — this route verifies the grant itself and serves
    /// nothing but the reason without one (see [`Self::serve`]).
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        Some(ANONYMOUS)
    }
}

/// The envelope the object store answers a refused or absent read in, around the code and the
/// sentence it answered.
fn store_error(code: &str, message: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Error><Code>{code}</Code>\
         <Message>{message}</Message></Error>"
    )
}

/// What one granted address names: the object its path names, and the grant token its query
/// carries.
struct AddressedObject {
    bucket: String,
    key: String,
    token: String,
}

/// The object and the grant token the address `uri` carries on a `GET` of this plane, or `None`
/// when the request is not one this route serves.
///
/// The path is read the way the mint wrote it — its segments percent-decoded — so the bucket
/// and the key resolved here are the ones the object is held under whatever characters they
/// carry, and a key with `/` in it is the segments after the bucket joined back up. The token
/// is read out of the query field the mint put it in
/// ([`crate::state::PRESIGNED_SESSION_TOKEN_FIELD`]), decoded the same way.
fn addressed_object(method: &str, uri: &str) -> Option<AddressedObject> {
    if method != FETCH_METHOD {
        return None;
    }
    let segments = decoded_segments(uri);
    let [namespace, plane, task_object, bucket, key @ ..] = segments.as_slice() else {
        return None;
    };
    if namespace != ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
        || plane != crate::state::PRESIGNED_SESSION_PLANE
        || task_object != crate::state::TASK_OBJECT_PLANE_SEGMENT
        || key.is_empty()
    {
        return None;
    }
    Some(AddressedObject {
        bucket: bucket.clone(),
        key: key.join("/"),
        token: query_field(uri, crate::state::PRESIGNED_SESSION_TOKEN_FIELD).unwrap_or_default(),
    })
}
