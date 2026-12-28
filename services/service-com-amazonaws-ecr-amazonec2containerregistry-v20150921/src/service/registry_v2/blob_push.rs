// SPDX-License-Identifier: CC0-1.0

//! The PUSH half of the Docker Registry v2 data plane: the blob upload a `docker push` (and
//! anything built on containerd) makes before it puts a manifest.
//!
//! # The rule this module implements
//!
//! The registry API uploads a blob through a SESSION: a `POST /v2/<name>/blobs/uploads/`
//! opens one and is answered `202 Accepted` naming it — the `Location` the session is
//! addressed at, the `Docker-Upload-UUID` it is identified by, the byte `Range` it will take
//! next and the smallest non-final chunk it accepts (`OCI-Chunk-Min-Length`) — a `PATCH` of
//! that location appends the next consecutive run of the blob's bytes and is answered the
//! `Range` the session now holds, and a `PUT` of it carrying `?digest=<digest>` closes the
//! session, registering the assembled bytes under the digest the registry computed over
//! them. A client that sends both the bytes and their digest in the opening `POST` pushes
//! the whole blob in that one request.
//!
//! That is the same push as the control plane's `InitiateLayerUpload` / `UploadLayerPart` /
//! `CompleteLayerUpload` sequence, and it is served from the same state
//! (`crate::state::open_layer_upload`, `crate::state::LayerUpload::receive_part`,
//! `crate::state::register_layer_blob`): one table of in-flight uploads and one record of
//! the blobs a repository holds. So a blob pushed through this plane is the blob
//! `BatchCheckLayerAvailability` reports as available, the blob
//! `GetDownloadUrlForLayer` hands out, and the blob a `GET`/`HEAD` of
//! `/v2/<name>/blobs/<digest>` serves — indistinguishable from one pushed through the API.
//!
//! # What it refuses
//!
//! A layer is CONTENT-ADDRESSED, so the digest decides: the registry digests the bytes it
//! assembled and a claim that is not that digest stores nothing. A chunk that does not
//! carry on from where the session stands would leave a gap in the blob, so it is refused
//! as a range this upload cannot take rather than stitched into the wrong place, and the
//! session is left exactly as the last accepted chunk left it. ECR holds a chunked upload to
//! a part-size floor of its own, absent from the distribution spec: every part but the LAST
//! must carry at least 5 MiB (`crate::state::MIN_NON_FINAL_LAYER_PART_BYTES`), which is
//! asked when the session is closed, since a part is only known to be non-final once another
//! follows it. Each refusal is the registry API's own error document, with the code and
//! status that API's error-code table states for the condition.

use super::*;

/// The header a registry names the upload session it opened in, which a client reads to
/// identify the session it is appending to.
const UPLOAD_UUID_HEADER: &str = "docker-upload-uuid";

/// The header a registry states the smallest non-final chunk a session accepts in, so a
/// client chunking a large blob knows what size to send.
const CHUNK_MIN_LENGTH_HEADER: &str = "oci-chunk-min-length";

/// The methods an upload session serves: a `PATCH` appends the next run of the blob's bytes
/// and a `PUT` closes the session.
pub(super) const SESSION_METHODS: &str = "PATCH, PUT";

/// The method the uploads endpoint serves: a `POST` opens a session (or pushes a whole blob
/// when it carries the digest of what it sends).
pub(super) const UPLOADS_METHODS: &str = "POST";

/// The body of a refusal naming an upload session this registry does not hold.
pub(super) const BLOB_UPLOAD_UNKNOWN_MESSAGE: &str = "blob upload unknown to registry";

/// The body of a refusal of a chunk this upload cannot take.
const BLOB_UPLOAD_INVALID_MESSAGE: &str = "blob upload invalid";

/// The code a refusal whose claimed digest is not the digest of the content the registry
/// received carries.
///
/// RECORDED: a close that claims a digest the assembled bytes are not is refused
/// `BLOB_UPLOAD_INVALID` rather than the distribution spec's `DIGEST_INVALID` — the session
/// received the bytes it was sent and the CLAIM about them is what does not hold, which is
/// an upload this registry will not take.
const DIGEST_CLAIM_CODE: &str = "BLOB_UPLOAD_INVALID";

/// The body of such a refusal: the sentence the SAME refusal carries on the control plane's
/// own `CompleteLayerUpload` (`crate::state::LAYER_DIGEST_MISMATCH_MESSAGE`).
const DIGEST_INVALID_MESSAGE: &str = crate::state::LAYER_DIGEST_MISMATCH_MESSAGE;

/// Open a blob upload session against `repository`, or take the whole blob when the request
/// carries the digest of what it is sending.
///
/// `path_name` is the repository as the REQUEST spelled it, which is what the session's
/// address is published under: a client appends to the location it was handed, so that
/// location has to resolve back to this same repository.
pub(super) fn open_upload_session<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &Store,
    req: &RtRequest,
    repository: &AddressedRepository<'_>,
    path_name: &str,
) -> RtResponse {
    // One request carrying both the digest and the bytes is the whole blob in a single
    // push, which is the other thing the registry API's uploads endpoint serves.
    if let Some(claimed) = claimed_digest(req) {
        let Some(content) = req.body().bytes() else {
            return unreadable_push();
        };
        return store_pushed_blob(engine, state, req, repository, path_name, &claimed, content);
    }
    let mut store = state.lock();
    if store
        .repository(repository.region, repository.name)
        .is_err()
    {
        if let Some(refusal) = created_on_push(&mut store, repository, BLOB_UPLOAD_OPERATION) {
            return refusal;
        }
    }
    if store
        .repository(repository.region, repository.name)
        .is_err()
    {
        return name_unknown(repository.name);
    }
    // The one open this registry makes whichever plane the push arrives on, which mints the
    // id the session is addressed by and is bounded by how many in-flight uploads this
    // registry holds at once.
    let Some(upload_id) = store.open_layer_upload(
        repository.region,
        repository.name,
        ::std::time::SystemTime::now(),
    ) else {
        return registry_error(429, "TOOMANYREQUESTS", TOO_MANY_REQUESTS_MESSAGE);
    };
    drop(store);

    let mut response = empty_registry_response(202);
    set_header(
        &mut response,
        "location",
        session_url(req, path_name, &upload_id),
    );
    set_header(&mut response, UPLOAD_UUID_HEADER, upload_id);
    // The byte range the session will take NEXT, which is what a chunking client reads to
    // size its first `Content-Range`: from the blob's first byte to the largest chunk this
    // registry accepts, which is the part size it publishes for either plane
    // (`InitiateLayerUpload`'s `partSize`).
    set_header(&mut response, "range", acceptable_range());
    // The smallest non-final chunk the session accepts, which is the floor ECR holds every
    // part but the last of a chunked upload to
    // (`crate::state::MIN_NON_FINAL_LAYER_PART_BYTES`) — what a chunking client has to know
    // to size the chunks it is about to send.
    set_header(
        &mut response,
        CHUNK_MIN_LENGTH_HEADER,
        crate::state::MIN_NON_FINAL_LAYER_PART_BYTES.to_string(),
    );
    response
}

/// The leg of a push this module serves, as the audit record of a repository created on
/// push names it ([`created_on_push`]).
const BLOB_UPLOAD_OPERATION: &str = "RegistryBlobUpload";

/// Append the bytes this request carries to the session `upload_id`.
///
/// The chunk starts where the session's received bytes end: a `Content-Range` naming any
/// other start would leave a gap in the blob or overwrite bytes already received, so it is
/// refused and the session is left as it was. A request that declares no range appends at
/// the position the session stands, which is what a client streaming one chunk after
/// another means.
pub(super) fn append_chunk(
    state: &Store,
    req: &RtRequest,
    repository: &AddressedRepository<'_>,
    path_name: &str,
    upload_id: &str,
) -> RtResponse {
    let Some(content) = req.body().bytes() else {
        return unreadable_push();
    };
    let mut store = state.lock();
    if !store.has_byte_budget_for(content.len()) {
        return registry_error(413, "BLOB_UPLOAD_INVALID", BLOB_UPLOAD_INVALID_MESSAGE);
    }
    let Some(upload) = store.upload_mut(repository.region, repository.name, upload_id) else {
        return registry_error(404, "BLOB_UPLOAD_UNKNOWN", BLOB_UPLOAD_UNKNOWN_MESSAGE);
    };
    let carried = i64::try_from(content.len()).unwrap_or(i64::MAX);
    // The range the client DECLARED for this chunk, which is what the registry holds it to:
    // where it says the chunk starts, and how many bytes it says the chunk spans. A request
    // that declares none appends at the position the session stands, which is what a client
    // streaming one chunk after another means.
    let (first, last) = declared_chunk_range(req).unwrap_or_else(|| {
        let first = upload.next_part_first_byte();
        (first, first.saturating_add(carried).saturating_sub(1))
    });
    // Where the session STANDS, which is where the chunk had to begin: read before the
    // chunk is offered, so a refusal names the offset a resuming client continues from.
    let expected_first = upload.next_part_first_byte();
    let received = match upload.receive_part(first, last, content) {
        Ok(received) => received,
        Err(rejection) => return refused_chunk(rejection, first, last, expected_first, content),
    };
    drop(store);

    let mut response = empty_registry_response(201);
    set_header(
        &mut response,
        "location",
        session_url(req, path_name, upload_id),
    );
    set_header(&mut response, UPLOAD_UUID_HEADER, upload_id.to_string());
    // What the session HOLDS, which is where a client's next chunk carries on from.
    set_header(&mut response, "range", received_range(received));
    response
}

/// Close the session `upload_id`: the last bytes, if the request carries any, and the
/// digest of the whole blob.
///
/// The digest is what makes the blob: the registry digests the bytes it assembled and
/// stores them only when the claim is that digest, so a mismatch leaves the session open
/// with its bytes in place for a client to close again.
pub(super) fn finish_upload<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &Store,
    req: &RtRequest,
    repository: &AddressedRepository<'_>,
    path_name: &str,
    upload_id: &str,
) -> RtResponse {
    let Some(claimed) = claimed_digest(req) else {
        return registry_error(400, "DIGEST_INVALID", DIGEST_INVALID_MESSAGE);
    };
    let Some(content) = req.body().bytes() else {
        return unreadable_push();
    };
    let mut store = state.lock();
    if !store.has_byte_budget_for(content.len()) {
        return registry_error(413, "BLOB_UPLOAD_INVALID", BLOB_UPLOAD_INVALID_MESSAGE);
    }
    let Some(upload) = store.upload_mut(repository.region, repository.name, upload_id) else {
        return registry_error(404, "BLOB_UPLOAD_UNKNOWN", BLOB_UPLOAD_UNKNOWN_MESSAGE);
    };
    // A client may send the blob's last chunk on the request that closes the session, so
    // those bytes join the session's own before the digest is taken over the whole of it.
    if !content.is_empty() {
        let carried = i64::try_from(content.len()).unwrap_or(i64::MAX);
        let first = upload.next_part_first_byte();
        let last = first.saturating_add(carried).saturating_sub(1);
        if let Err(rejection) = upload.receive_part(first, last, content) {
            return refused_chunk(rejection, first, last, first, content);
        }
    }
    // Only the LAST part of an upload may be short: a session whose earlier parts are
    // smaller than the floor assembles no blob, so its bytes stay where they are and the
    // digest it claimed addresses nothing in the repository
    // (`crate::state::MIN_NON_FINAL_LAYER_PART_BYTES`).
    if upload.has_undersized_non_final_part() {
        return registry_error(
            400,
            "BLOB_UPLOAD_INVALID",
            crate::state::LAYER_PART_TOO_SMALL_MESSAGE,
        );
    }
    let assembled = ::std::mem::take(&mut upload.received_bytes);
    // A session that received nothing carries no blob to close: there is nothing for the
    // claimed digest to address.
    if assembled.is_empty() {
        return registry_error(400, "BLOB_UPLOAD_INVALID", BLOB_UPLOAD_INVALID_MESSAGE);
    }
    // The digest the registry computed over the bytes it received. A claim that is not that
    // digest stores nothing, and the session keeps its bytes so the client can close it
    // again.
    let digest = crate::state::content_digest(&assembled);
    if claimed != digest {
        if let Some(upload) = store.upload_mut(repository.region, repository.name, upload_id) {
            upload.received_bytes = assembled;
        }
        return registry_error(400, DIGEST_CLAIM_CODE, DIGEST_INVALID_MESSAGE);
    }
    let registered = match store.register_layer_blob(
        repository.region,
        repository.name,
        &digest,
        assembled,
    ) {
        Ok(registered) => registered,
        Err(_fault) => return name_unknown(repository.name),
    };
    // The session is closed whichever way the registration went: its bytes have been
    // accounted for, so its id addresses nothing afterwards.
    store.uploads.remove(upload_id);
    drop(store);
    wrap_stored_object(engine, state, registered, repository, &digest);
    answered_registration(registered, req, repository, path_name, &digest)
}

/// Store a blob a client pushed in ONE request, under the digest it claimed for it.
///
/// The digest is taken over the bytes BEFORE the store is reached, so the hashing of a whole
/// blob happens outside the lock every other request of this service waits on, and the bytes
/// are copied into the store only once the registry has decided to keep them.
fn store_pushed_blob<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &Store,
    req: &RtRequest,
    repository: &AddressedRepository<'_>,
    path_name: &str,
    claimed: &str,
    content: &[u8],
) -> RtResponse {
    if content.is_empty() {
        return registry_error(400, "BLOB_UPLOAD_INVALID", BLOB_UPLOAD_INVALID_MESSAGE);
    }
    let digest = crate::state::content_digest(content);
    if claimed != digest {
        return registry_error(400, DIGEST_CLAIM_CODE, DIGEST_INVALID_MESSAGE);
    }
    let mut store = state.lock();
    if store
        .repository(repository.region, repository.name)
        .is_err()
    {
        if let Some(refusal) = created_on_push(&mut store, repository, BLOB_UPLOAD_OPERATION) {
            return refusal;
        }
    }
    if !store.has_byte_budget_for(content.len()) {
        return registry_error(413, "BLOB_UPLOAD_INVALID", BLOB_UPLOAD_INVALID_MESSAGE);
    }
    let registered = match store.register_layer_blob(
        repository.region,
        repository.name,
        &digest,
        content.to_vec(),
    ) {
        Ok(registered) => registered,
        Err(_fault) => return name_unknown(repository.name),
    };
    drop(store);
    wrap_stored_object(engine, state, registered, repository, &digest);
    answered_registration(registered, req, repository, path_name, &digest)
}

/// Wrap the object a push of this plane stored under a data key drawn from the key its
/// repository's contents are encrypted under, exactly as the control plane's completion does
/// (`crate::state::layer_data_key`): one data key per object STORED, so a blob the repository
/// already held draws none.
///
/// The call leaves no record in the account's event history, because this plane records none
/// of its requests there: a push arriving here is authenticated by a registry credential
/// rather than signed as an API call, so there is no caller identity for such a record to
/// name. The control plane's completion, which is a signed API call, is where the call this
/// service made for a caller is recorded.
fn wrap_stored_object<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &Store,
    registered: crate::state::BlobRegistration,
    repository: &AddressedRepository<'_>,
    digest: &str,
) {
    if registered != crate::state::BlobRegistration::Registered {
        return;
    }
    crate::state::layer_data_key::wrap_stored_object(
        engine,
        state,
        repository.region,
        repository.name,
        digest,
    );
}

/// What a client is answered once the registry has taken its blob.
///
/// A blob the repository ALREADY holds is the same answer as one this push registered: a
/// layer is content-addressed, so the bytes the repository holds under that digest are
/// these bytes, and a client re-pushing a layer has the blob it asked for either way.
fn answered_registration(
    registered: crate::state::BlobRegistration,
    req: &RtRequest,
    repository: &AddressedRepository<'_>,
    path_name: &str,
    digest: &str,
) -> RtResponse {
    if registered == crate::state::BlobRegistration::RepositoryFull {
        // This registry has no room to record another blob for the repository. Nothing was
        // stored, which is what the refusal has to say.
        return registry_error(429, "TOOMANYREQUESTS", TOO_MANY_REQUESTS_MESSAGE);
    }
    ::tracing::info!(
        target: "emulator::audit",
        audit = true,
        operation = "RegistryBlobUpload",
        outcome = "registered",
        registry_id = %crate::state::registry_id(),
        region = %repository.region,
        digest = %digest,
        "registry blob pushed"
    );
    let mut response = empty_registry_response(201);
    set_header(
        &mut response,
        "location",
        registry_url(
            req,
            &format!("{REGISTRY_V2_PATH_PREFIX}/{path_name}/blobs/{digest}"),
        ),
    );
    set_header(&mut response, CONTENT_DIGEST_HEADER, digest.to_string());
    response
}

/// The refusal a chunk this upload could not take is answered with.
///
/// Each message is the one the SAME refusal carries on the control plane's own layer upload
/// sequence (`crate::state::layer_part_size_mismatch_message`,
/// `crate::state::layer_part_not_consecutive_message`), because it is one rule about one
/// upload: a client told where its chunk had to begin reads the same two offsets whichever
/// plane it pushes on.
fn refused_chunk(
    rejection: crate::state::LayerPartRejection,
    first: i64,
    last: i64,
    expected_first: i64,
    content: &[u8],
) -> RtResponse {
    match rejection {
        // The declared range spans a different number of bytes than the request carried, so
        // the length it states is not the length of its content.
        crate::state::LayerPartRejection::PartSizeMismatch => registry_error(
            400,
            "SIZE_INVALID",
            &crate::state::layer_part_size_mismatch_message(first, last, content.len()),
        ),
        // The chunk does not carry on from where the session stands: a range this upload
        // cannot take, which is what a 416 says.
        crate::state::LayerPartRejection::NonConsecutivePart => registry_error(
            416,
            "BLOB_UPLOAD_INVALID",
            &crate::state::layer_part_not_consecutive_message(first, expected_first),
        ),
        // Past the bytes one upload may accumulate: the request is well formed and this
        // registry will not hold that much.
        crate::state::LayerPartRejection::UploadTooLarge => {
            registry_error(413, "BLOB_UPLOAD_INVALID", BLOB_UPLOAD_INVALID_MESSAGE)
        }
    }
}

/// The digest a request claims for the content it is sending, read off its `digest` query
/// parameter — the registry API's own spelling — or `None` when it claims none this
/// registry addresses content by.
///
/// A value that is not a content digest at all claims nothing: what a push stores is
/// addressed by the digest the registry COMPUTES, and a claim is only ever compared against
/// that.
fn claimed_digest(req: &RtRequest) -> Option<String> {
    let query = ::service_common::request_query(req.uri())?;
    let claimed = ::service_common::bound_query_parameter(query, "digest")?;
    crate::state::is_layer_digest(&claimed).then_some(claimed)
}

/// The range a chunked upload DECLARES for the content it carries, read off the
/// `Content-Range: <first>-<last>` a client appending a chunk sends: the byte position the
/// chunk starts at and the one it ends at.
///
/// A header is caller-controlled text, so anything else declares nothing and the chunk is
/// taken where the session stands. What the declaration IS checked against — that it spans
/// exactly the bytes the request carried, and starts where the session stands — belongs to
/// the upload itself (`crate::state::LayerUpload::receive_part`).
fn declared_chunk_range(req: &RtRequest) -> Option<(i64, i64)> {
    let declared = req.headers().get("content-range")?;
    let (first, last) = declared.trim().split_once('-')?;
    Some((
        first.trim().parse::<i64>().ok()?,
        last.trim().parse::<i64>().ok()?,
    ))
}

/// The byte range a freshly opened session will take: `bytes=0-<part size>`, the largest
/// chunk this registry accepts counted from the blob's first byte — the one figure it
/// publishes for either plane ([`crate::state::REPORTED_LAYER_PART_SIZE`]).
fn acceptable_range() -> String {
    format!("bytes=0-{}", crate::state::REPORTED_LAYER_PART_SIZE)
}

/// The bytes a session HOLDS, as the registry states them to a client resuming a chunked
/// push: the closed range from the blob's first byte to `last`, which is the offset the next
/// chunk carries on from.
fn received_range(last: i64) -> String {
    format!("0-{last}")
}

/// The address an opened session is published at, beneath the repository as the request
/// spelled it: an absolute URL on the registry authority the request reached, which is what
/// a client that appends to the value verbatim has to be handed ([`registry_url`]).
fn session_url(req: &RtRequest, path_name: &str, upload_id: &str) -> String {
    registry_url(
        req,
        &format!("{REGISTRY_V2_PATH_PREFIX}/{path_name}/blobs/uploads/{upload_id}"),
    )
}

