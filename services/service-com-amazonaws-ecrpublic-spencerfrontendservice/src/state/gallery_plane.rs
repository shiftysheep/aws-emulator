// SPDX-License-Identifier: CC0-1.0

//! The gallery's OCI DISTRIBUTION v2 data plane: what a `docker pull` of a public repository
//! asks for, and the token endpoint it fetches its credential from.
//!
//! # Why this plane exists at all
//!
//! `Registry$registryUri` is "The URI of a public registry. The URI contains a universal prefix
//! and the registry alias" and `Repository$repositoryUri` is "The URI for the repository. You
//! can use this URI for container image `push` and `pull` operations". A client that reads
//! either does ONE thing with it: it splits the authority out, dials it, and speaks the registry
//! API against it — `GET /v2/` to discover the API and the authentication it has to present, the
//! token exchange the `401` challenge names, then
//! `GET /v2/<alias>/<name>/manifests/<reference>` for the manifest,
//! `GET /v2/<alias>/<name>/blobs/<digest>` for each blob that manifest references and
//! `GET /v2/<alias>/<name>/tags/list` for the tags. Without those routes the published URI
//! names an address that answers nothing, and every push, pull, tag listing and manifest check
//! of this service is unobservable through the value the API itself hands out.
//!
//! WHERE it is served is the address this registry PUBLISHES
//! (`crate::state::gallery_socket`): a socket of the gallery's own, opened by the core, whose
//! `host:port` is what `registryUri` and every `repositoryUri` lead with. Each request that
//! arrives there is answered HERE, from this service's own stored state — the socket is the
//! address and this module is the answer.
//!
//! # How a client authenticates
//!
//! A public registry's API takes a BEARER token. A request that presents none is answered `401`
//! with the `Www-Authenticate: Bearer realm=…,service=…` challenge that says where to fetch
//! one; the client fetches it from that realm and presents it on every later request. Two kinds
//! are minted (`crate::state::gallery_credentials`):
//!
//! * an ANONYMOUS token, for a client that presented no credential at all — that is what makes
//!   a public repository anonymously pullable, and it is why a repository policy cannot make one
//!   unpullable;
//! * a token minted against the `docker login` credential `GetAuthorizationToken` issued,
//!   presented to the token endpoint as HTTP Basic authorization
//!   (`AuthorizationData$authorizationToken` decodes to `user:password` "for public registry
//!   authentication using `docker login`"). Only such a token authorizes a WRITE.
//!
//! A credential this registry never issued, and one whose window has closed, are refused the
//! same way, so a client learns nothing from the difference.
//!
//! # What it answers from
//!
//! Everything this plane answers is the registry's own stored state: the manifest bytes
//! `PutImage` persisted, the tag index it maintains, and the blob bytes a completed layer upload
//! put into the repository (`crate::state::StoredLayer`). A reference is resolved exactly as the
//! control plane resolves one — by digest or by tag, through
//! `StoredRepository::resolve_identifier` — so the two planes can never disagree about which
//! image a tag names, and the registry ALIAS the path leads with has to be this registry's own.
//! Nothing here writes to a repository: a pull is a read, and the only state this plane creates
//! is the bearer token the token endpoint mints.

use crate::ops::types::ImageIdentifier;
use crate::state::ComAmazonawsEcrpublicSpencerfrontendserviceState as GalleryState;

/// The answer one request to this plane gets: an HTTP response carrying its whole body, which
/// the address serving the request then writes back — the socket this gallery is published on
/// ([`super::gallery_socket`]) and the emulator's own front door
/// (`crate::service::registry_v2`) each frame it in their own transport's response type.
type Answer = ::http::Response<Vec<u8>>;

/// This service's store, as this plane reads it.
type Store = ::engine::ServiceState<GalleryState>;

/// The path space the OCI Distribution v2 API is served under — the `/v2/` prefix that API
/// defines its whole surface beneath.
const REGISTRY_V2_PATH_PREFIX: &str = "/v2";

/// The path this gallery's token endpoint is served at — the realm a `401` challenge names, and
/// where a client exchanges a `docker login` credential (or nothing at all) for a bearer token.
pub(crate) const TOKEN_PATH: &str = "/token";

/// The header a registry answers every request with to state which version of the registry API
/// it speaks, and its value for this one: clients read it to decide they are talking to a v2
/// registry at all.
const API_VERSION_HEADER: &str = "docker-distribution-api-version";

/// See [`API_VERSION_HEADER`].
const API_VERSION: &str = "registry/2.0";

/// The header a registry states the content digest of what it served in, so a client can verify
/// the bytes it received address the content it asked for.
const CONTENT_DIGEST_HEADER: &str = "docker-content-digest";

/// The media type of a registry API document that is not content: the version check's own body,
/// the token endpoint's answer and every error document. It is also what a manifest stored under
/// no media type at all is served as — a JSON document whose own schema nothing stated.
const REGISTRY_JSON_CONTENT_TYPE: &str = "application/json";

/// The media type a blob is served under: a layer is opaque bytes to the registry.
const BLOB_CONTENT_TYPE: &str = "application/octet-stream";

/// The authentication scheme a registry client presents its bearer token in, lowercased for the
/// case-insensitive comparison an HTTP scheme token takes.
const BEARER_SCHEME: &str = "bearer";

/// The scheme a `docker login` credential is presented to the TOKEN endpoint in.
const BASIC_SCHEME: &str = "basic";

/// The most bytes of a presented `Authorization` header this plane reads.
///
/// The header is a caller's and its value is base64-decoded, so the work one request can set off
/// is bounded before the decode. An authorization token is the base64 of `AWS:<password>`, a few
/// hundred characters, so this is well past any credential this registry mints and far below
/// anything that would cost the host.
const MAX_CREDENTIAL_HEADER_BYTES: usize = 8 * 1024;

/// How many bytes of randomness one minted bearer token carries.
///
/// A bearer token is a CREDENTIAL, so it is drawn from the operating system's randomness and
/// never derived from anything about the request.
const TOKEN_BYTES: usize = 32;

/// What a request to this gallery's data plane addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GalleryV2Target {
    /// `/v2/` itself: the version check a client makes to discover the API and the
    /// authentication it has to present.
    Version,
    /// The token endpoint: where a client exchanges a credential — or nothing at all — for the
    /// bearer token the rest of this plane takes.
    Token,
    /// `/v2/<alias>/<name>/manifests/<reference>`: the manifest the repository holds for a tag
    /// or a digest — the document a pull starts from.
    Manifest {
        /// The registry alias the path leads with, which says WHICH public registry it names.
        alias: String,
        /// The repository the reference is resolved in.
        repository_name: String,
        /// The tag or digest the manifest is addressed by.
        reference: String,
    },
    /// `/v2/<alias>/<name>/blobs/<digest>`: one blob of the repository, by its content digest.
    Blob {
        /// The registry alias the path leads with.
        alias: String,
        /// The repository the blob is held by.
        repository_name: String,
        /// The digest addressing it.
        digest: String,
    },
    /// `/v2/<alias>/<name>/tags/list`: the tags the repository currently carries.
    Tags {
        /// The registry alias the path leads with.
        alias: String,
        /// The repository whose tags are listed.
        repository_name: String,
    },
    /// `/v2/<alias>/<name>/blobs/uploads/`: the endpoint a push opens a blob upload session at.
    BlobUploads {
        /// The registry alias the path leads with.
        alias: String,
        /// The repository the blob is pushed into.
        repository_name: String,
    },
    /// `/v2/<alias>/<name>/blobs/uploads/<session>`: one open blob upload session, which a push
    /// appends the blob's bytes to and then closes.
    BlobUploadSession {
        /// The registry alias the path leads with.
        alias: String,
        /// The repository the session was opened against.
        repository_name: String,
        /// The id the session is addressed by, which is the upload id this registry minted.
        upload_id: String,
    },
    /// An endpoint the registry API DEFINES beneath a repository name that this gallery does not
    /// serve — a referrers query — or one it does serve addressed by a path carrying no alias,
    /// no repository name or no reference.
    Unserved,
}

/// What a request path addresses in this gallery's data plane, or `None` when the path addresses
/// no endpoint of it.
///
/// The repository name is everything between the registry alias and the segment naming the
/// endpoint, because a repository name "can be specified with namespace levels" — it carries `/`
/// separators of its own — so the endpoint is read from the END of the path and the alias from
/// its start. Every segment is percent-decoded, the way every other path this service reads is
/// (`::smithy_server_runtime::percent_decode`).
///
/// The endpoint names are the registry API's own: `manifests`, `blobs` and `tags`, which this
/// gallery serves, plus `referrers` and the `blobs/uploads` of a push, which it does not. A path
/// naming none of them is no registry endpoint at all, whatever it is.
pub(crate) fn gallery_v2_target(path: &str) -> Option<GalleryV2Target> {
    if path == TOKEN_PATH || path == format!("{TOKEN_PATH}/") {
        return Some(GalleryV2Target::Token);
    }
    let rest = path.strip_prefix(REGISTRY_V2_PATH_PREFIX)?;
    if rest.is_empty() || rest == "/" {
        return Some(GalleryV2Target::Version);
    }
    let rest = rest.strip_prefix('/')?;
    let segments: Vec<&str> = rest.split('/').collect();
    let names_an_endpoint = |segment: &&str| {
        matches!(
            *segment,
            "manifests" | "blobs" | "tags" | "referrers" | "uploads"
        )
    };
    let last_named = segments.iter().rposition(names_an_endpoint)?;
    // `uploads` is an endpoint BENEATH `blobs`, so a path naming it there is read from the
    // `blobs` segment that carries it: the repository name ends before THAT one.
    let kind_at = match (
        segments.get(last_named),
        last_named.checked_sub(1).and_then(|at| segments.get(at)),
    ) {
        (Some(&"uploads"), Some(&"blobs")) => last_named.saturating_sub(1),
        _ => last_named,
    };
    // The alias leads the path and the repository name is what follows it, up to the endpoint
    // segment: a reference composed on a published `repositoryUri` spells exactly that.
    let (alias, repository_name) = match segments.get(..kind_at)? {
        [] | [_] => (String::new(), String::new()),
        [alias, name @ ..] => (
            ::smithy_server_runtime::percent_decode(alias),
            ::smithy_server_runtime::percent_decode(&name.join("/")),
        ),
    };
    let tail = segments.get(kind_at + 1..)?;
    let addressed = !alias.is_empty() && !repository_name.is_empty();
    Some(match (*segments.get(kind_at)?, tail) {
        ("manifests", [reference]) if addressed && !reference.is_empty() => {
            GalleryV2Target::Manifest {
                alias,
                repository_name,
                reference: ::smithy_server_runtime::percent_decode(reference),
            }
        }
        ("blobs", ["uploads"] | ["uploads", ""]) if addressed => GalleryV2Target::BlobUploads {
            alias,
            repository_name,
        },
        ("blobs", ["uploads", session]) if addressed && !session.is_empty() => {
            GalleryV2Target::BlobUploadSession {
                alias,
                repository_name,
                upload_id: ::smithy_server_runtime::percent_decode(session),
            }
        }
        ("blobs", [digest]) if addressed && !digest.is_empty() && *digest != "uploads" => {
            GalleryV2Target::Blob {
                alias,
                repository_name,
                digest: ::smithy_server_runtime::percent_decode(digest),
            }
        }
        ("tags", ["list"]) if addressed => GalleryV2Target::Tags {
            alias,
            repository_name,
        },
        // An endpoint of this API this gallery does not serve, and a served one addressed by a
        // path that names no alias, no repository or no reference.
        _ => GalleryV2Target::Unserved,
    })
}

/// Whether `path` addresses an endpoint of this plane at all — the one question the socket this
/// gallery is published on has to answer about a request before serving it: that address serves
/// this plane and nothing else, and the control plane is reached at the emulator's own endpoint.
pub(crate) fn addresses_the_gallery_api(path: &str) -> bool {
    gallery_v2_target(path).is_some()
}

/// The methods this plane serves at all: a `GET` carries the content and a `HEAD` reports on it
/// without the bytes, which is what a pull and a manifest check make.
const REGISTRY_READ_METHODS: [&str; 2] = ["GET", "HEAD"];

/// Whether `method` is one this plane serves.
fn is_a_read(method: &::http::Method) -> bool {
    REGISTRY_READ_METHODS.contains(&method.as_str())
}

/// The `Authorization` header a request presents, split into its scheme and its credential, and
/// `None` for a request presenting none or one this plane will not read.
///
/// The header is a caller's, so the read is BOUNDED ([`MAX_CREDENTIAL_HEADER_BYTES`]) before
/// anything is split or decoded.
fn presented_credential(headers: &::http::HeaderMap) -> Option<(&str, &str)> {
    let presented = headers.get(::http::header::AUTHORIZATION)?;
    if presented.len() > MAX_CREDENTIAL_HEADER_BYTES {
        return None;
    }
    presented.to_str().ok()?.split_once(' ')
}

/// The BEARER token a request presents, and `None` for a request presenting none.
fn presented_bearer(headers: &::http::HeaderMap) -> Option<&str> {
    let (scheme, credential) = presented_credential(headers)?;
    scheme
        .eq_ignore_ascii_case(BEARER_SCHEME)
        .then_some(credential.trim())
        .filter(|token| !token.is_empty())
}

/// The `docker login` pair a request presents to the token endpoint, read out of the Basic
/// credential the registry API carries one in.
///
/// `AuthorizationData$authorizationToken` is the base64 of `user:password`, and a registry client
/// presents that very pair as Basic authorization — so the value decodes to `<user>:<password>`
/// and the password is everything after the FIRST colon, a password being free to carry one.
/// `None` for a request presenting no Basic credential at all, and `Some(None)` for one whose
/// Basic value is not a `user:password` pair, which authenticates nothing.
#[allow(clippy::option_option)]
fn presented_login(headers: &::http::HeaderMap) -> Option<Option<(String, String)>> {
    let (scheme, credential) = presented_credential(headers)?;
    if !scheme.eq_ignore_ascii_case(BASIC_SCHEME) {
        return None;
    }
    let decoded = ::aws_smithy_types::base64::decode(credential.trim())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok());
    Some(
        decoded
            .and_then(|pair| {
                pair.split_once(':')
                    .map(|(user, password)| (user.to_string(), password.to_string()))
            })
            .filter(|(_user, password)| !password.is_empty()),
    )
}

/// Answer one request to this gallery's data plane from the registry's own stored state.
///
/// The order is the registry API's own: the method, then the credential — a client that presents
/// none is challenged before anything about the repository is read, so a refused request learns
/// nothing about what this registry holds — and only then the content the path addresses.
///
/// `encrypted` says whether the connection the request arrived on was negotiated with TLS, which
/// is the scheme the `401` challenge names its realm under: a client fetches its token from the
/// same address, over the same scheme, it is already talking to this gallery on.
pub(crate) fn answer(
    store: &Store,
    parts: &::http::request::Parts,
    body: &[u8],
    encrypted: bool,
) -> Answer {
    let Some(target) = gallery_v2_target(parts.uri.path()) else {
        return registry_error(404, "UNSUPPORTED", "the operation is unsupported at this endpoint");
    };
    let now = ::std::time::SystemTime::now();
    if let GalleryV2Target::Token = target {
        return serve_token(store, parts, encrypted, now);
    }
    if !is_a_read(&parts.method) && !is_a_write(&parts.method) {
        return registry_error(405, "UNSUPPORTED", "the operation is unsupported at this endpoint");
    }
    // The credential, before anything about the repository is read. The tokens the clock has
    // already expired are dropped first: they fall due whether or not anybody presents one, so
    // materialising that changes nothing a later caller sees.
    let presented = presented_bearer(&parts.headers).map(ToString::to_string);
    let honoured = {
        let mut held = store.lock();
        held.reclaim_expired_gallery_tokens(now);
        presented
            .as_deref()
            .and_then(|token| held.honoured_gallery_token(token, now))
            .map(|token| (token.may_push(), token.presented_a_login))
    };
    let Some((may_push, presented_a_login)) = honoured else {
        return unauthorized(parts, encrypted);
    };
    // A PUSH is a change to a repository of this account, so it takes a token minted against the
    // `docker login` credential `GetAuthorizationToken` issued; the token a public registry mints
    // for a client it does not recognise reads and nothing more. WHICH refusal it meets follows
    // from what that client presented: one that presented a login has authenticated as far as
    // this plane is concerned, so it is DENIED, while one that presented none is CHALLENGED to
    // authenticate — there is a credential it could go and fetch.
    if is_a_write(&parts.method) && !may_push {
        return match presented_a_login {
            true => registry_error(
                PUSH_DENIED_STATUS,
                "DENIED",
                "requested access to the resource is denied",
            ),
            // Still the registry API's `DENIED` — what this client lacks is the standing to
            // push, not a well-formed credential — but answered as the CHALLENGE it is: there
            // is a credential this client could go and fetch, and the field says where.
            false => challenged(
                parts,
                encrypted,
                401,
                "DENIED",
                "requested access to the resource is denied",
            ),
        };
    }

    let body_wanted = parts.method == ::http::Method::GET;
    match target {
        GalleryV2Target::Version => version_check(),
        GalleryV2Target::Manifest {
            alias,
            repository_name,
            reference,
        } => match is_a_write(&parts.method) {
            true => put_manifest(store, &alias, &repository_name, &reference, body, now),
            false => serve_manifest(store, &alias, &repository_name, &reference, body_wanted),
        },
        GalleryV2Target::Blob {
            alias,
            repository_name,
            digest,
        } => serve_blob(store, &alias, &repository_name, &digest, body_wanted),
        GalleryV2Target::Tags {
            alias,
            repository_name,
        } => serve_tags(store, &alias, &repository_name),
        GalleryV2Target::BlobUploads {
            alias,
            repository_name,
        } => match parts.method == ::http::Method::POST {
            true => open_upload(store, &alias, &repository_name, now),
            false => registry_error(
                405,
                "UNSUPPORTED",
                "the operation is unsupported at this endpoint",
            ),
        },
        GalleryV2Target::BlobUploadSession {
            alias,
            repository_name,
            upload_id,
        } => serve_upload_session(store, parts, &alias, &repository_name, &upload_id, body),
        // Answered above, before the credential is read.
        GalleryV2Target::Token => {
            registry_error(500, "UNKNOWN", "the token endpoint was not served")
        }
        GalleryV2Target::Unserved => {
            registry_error(404, "UNSUPPORTED", "the operation is unsupported at this endpoint")
        }
    }
}

/// The methods a PUSH makes: the session a blob is uploaded through is opened with `POST`,
/// appended to with `PATCH` and closed with `PUT`, and a manifest is created with `PUT`.
const REGISTRY_WRITE_METHODS: [&str; 3] = ["POST", "PATCH", "PUT"];

/// The status this registry answers a push that its credential does not authorize: the registry
/// API's `DENIED` error, which ECR Public answers as a client fault rather than as a challenge —
/// the credential WAS read and the token WAS honoured, so there is nothing for the client to go
/// and fetch; what it lacks is the standing to push.
const PUSH_DENIED_STATUS: u16 = 400;

/// Whether `method` is one a push makes.
fn is_a_write(method: &::http::Method) -> bool {
    REGISTRY_WRITE_METHODS.contains(&method.as_str())
}

/// Open a blob upload SESSION against the repository: the endpoint a push starts at.
///
/// The session is the very kind of upload `InitiateLayerUpload` opens — the same record, under
/// an id minted by the same minter ([`super::new_upload_id`]) — so a blob uploaded through the
/// registry API and one uploaded through the control plane enter the repository the same way.
/// The answer is the `202` the registry API defines for an opened session, naming the session's
/// own address, which is what the client appends the blob's bytes to.
fn open_upload(
    store: &Store,
    alias: &str,
    repository_name: &str,
    now: ::std::time::SystemTime,
) -> Answer {
    let mut held = store.lock();
    if !held.is_this_registry(alias) || !held.repositories.contains_key(repository_name) {
        return registry_error(404, "NAME_UNKNOWN", "repository name not known to registry");
    }
    // The same ceiling the control plane's own upload endpoint is held to: an upload is a record
    // this process keeps until it is completed, and a client chooses how many it opens.
    if held.uploads.len() >= super::MAX_LAYER_UPLOADS {
        return registry_error(429, "TOOMANYREQUESTS", "too many open uploads");
    }
    let upload_id = super::new_upload_id();
    held.uploads.insert(
        upload_id.clone(),
        super::LayerUpload {
            repository_name: repository_name.to_string(),
            repository_type: super::DEFAULT_REPOSITORY_TYPE.to_string(),
            part_size: super::REPORTED_LAYER_PART_SIZE,
            started_at: now,
            received: Vec::new(),
        },
    );
    drop(held);
    session_accepted(alias, repository_name, &upload_id, None)
}

/// Serve one request to an open blob upload session: the `PATCH` that appends the blob's bytes
/// and the `PUT` that closes it.
///
/// `PUT` carries the digest the client claims for the blob in its `digest` query parameter, and
/// may carry the last of the bytes with it. The blob enters the repository only when the digest
/// this registry computes over what arrived matches that claim — the same rule
/// `CompleteLayerUpload` applies to the digests a completion names — so no content is stored
/// under a digest that does not address it.
fn serve_upload_session(
    store: &Store,
    parts: &::http::request::Parts,
    alias: &str,
    repository_name: &str,
    upload_id: &str,
    body: &[u8],
) -> Answer {
    let closing = parts.method == ::http::Method::PUT;
    if !closing && parts.method != ::http::Method::PATCH {
        return registry_error(405, "UNSUPPORTED", "the operation is unsupported at this endpoint");
    }
    let mut held = store.lock();
    if !held.is_this_registry(alias) {
        return registry_error(404, "NAME_UNKNOWN", "repository name not known to registry");
    }
    // What this process holds in flight across every open upload, the ceiling the control
    // plane's own part endpoint is held to, read before a byte of this body is accepted.
    let in_flight = held.in_flight_layer_bytes();
    let Some(upload) = held.uploads.get_mut(upload_id) else {
        return registry_error(404, "BLOB_UPLOAD_UNKNOWN", "blob upload unknown to registry");
    };
    if upload.repository_name != repository_name {
        return registry_error(404, "BLOB_UPLOAD_UNKNOWN", "blob upload unknown to registry");
    }
    if upload.received.len() + body.len() > super::MAX_LAYER_UPLOAD_BYTES
        || in_flight + body.len() > super::MAX_IN_FLIGHT_LAYER_BYTES
    {
        return registry_error(413, "BLOB_UPLOAD_INVALID", "the layer is larger than this registry accepts");
    }
    upload.received.extend_from_slice(body);
    let received = upload.received.len();
    let digest = super::layer_digest(&upload.received);
    if !closing {
        let last_byte = received.checked_sub(1);
        drop(held);
        return session_accepted(alias, repository_name, upload_id, last_byte);
    }

    // The digest the client claims for the blob it just finished sending.
    let claimed = parts
        .uri
        .query()
        .unwrap_or_default()
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _value)| *name == "digest")
        .map(|(_name, value)| ::smithy_server_runtime::percent_decode(value));
    let Some(claimed) = claimed else {
        return registry_error(400, "DIGEST_INVALID", "the upload must state the blob's digest");
    };
    if super::canonical_layer_digest(&claimed) != digest {
        return registry_error(
            400,
            "DIGEST_INVALID",
            "provided digest did not match uploaded content",
        );
    }
    let Some(upload) = held.uploads.remove(upload_id) else {
        return registry_error(404, "BLOB_UPLOAD_UNKNOWN", "blob upload unknown to registry");
    };
    // What this registry already RETAINS in completed layers, the second ceiling the
    // control plane's own completion is held to (`super::layer_storage`), read before this
    // blob is stored.
    let retained_in_registry = held.retained_layer_bytes();
    let Some(repository) = held.repositories.get_mut(repository_name) else {
        return registry_error(404, "NAME_UNKNOWN", "repository name not known to registry");
    };
    if repository.layers.len() >= super::MAX_LAYERS_PER_REPOSITORY
        && !repository.layers.contains_key(&digest)
    {
        return registry_error(429, "TOOMANYREQUESTS", "too many layers in this repository");
    }
    // The bytes this blob would retain, charged against both scopes the content is bounded
    // on: a blob that would carry either past its ceiling is not stored, and a registry that
    // will not take it says so rather than growing without limit.
    if !repository.layers.contains_key(&digest)
        && super::layer_storage_ceiling_reached(
            repository.retained_layer_bytes(),
            retained_in_registry,
            upload.received.len(),
        )
        .is_some()
    {
        return registry_error(
            413,
            "BLOB_UPLOAD_INVALID",
            "the layer is larger than this registry accepts",
        );
    }
    repository
        .layers
        .insert(digest.clone(), super::StoredLayer { bytes: upload.received });
    // A blob the registry has just counted is content a stored manifest may reference without
    // stating its size, so the sizes this repository reports are recomputed now that its layer
    // set has changed — exactly as `CompleteLayerUpload` recomputes them.
    repository.refresh_image_sizes();
    drop(held);

    let location = format!("/v2/{alias}/{repository_name}/blobs/{digest}");
    let mut response = content_response(201, Vec::new(), REGISTRY_JSON_CONTENT_TYPE, 0);
    insert_field(&mut response, ::http::header::LOCATION.as_str(), &location);
    insert_field(&mut response, CONTENT_DIGEST_HEADER, &digest);
    response
}

/// The `202` an open session answers: where the session lives, the id addressing it, and — for a
/// session that has already received bytes — the range of what arrived.
fn session_accepted(
    alias: &str,
    repository_name: &str,
    upload_id: &str,
    last_byte: Option<usize>,
) -> Answer {
    let location = format!("/v2/{alias}/{repository_name}/blobs/uploads/{upload_id}");
    let mut response = content_response(202, Vec::new(), REGISTRY_JSON_CONTENT_TYPE, 0);
    insert_field(&mut response, ::http::header::LOCATION.as_str(), &location);
    insert_field(&mut response, UPLOAD_ID_HEADER, upload_id);
    if let Some(last_byte) = last_byte {
        insert_field(&mut response, ::http::header::RANGE.as_str(), &format!("0-{last_byte}"));
    }
    response
}

/// Store the manifest a push PUTs, which is what creates the image in this registry.
///
/// The same rules the control plane's own `PutImage` applies, read from the same shared
/// readings: the document has to BE a manifest of the schema its media type names
/// ([`super::manifest_schema_violation`]), every blob it references has to be in the repository
/// already ([`super::manifest_blob_digests`]) and so does every child manifest an index names
/// ([`super::ManifestContent::List`]) — a manifest is committed over content the registry
/// already holds. The reference the path carries is the tag the manifest is stored under, or the
/// digest it has to hash to.
fn put_manifest(
    store: &Store,
    alias: &str,
    repository_name: &str,
    reference: &str,
    body: &[u8],
    now: ::std::time::SystemTime,
) -> Answer {
    let Ok(manifest) = String::from_utf8(body.to_vec()) else {
        return registry_error(400, "MANIFEST_INVALID", "manifest invalid");
    };
    let digest = super::manifest_digest(&manifest);
    let Ok(document) = ::serde_json::from_str::<::serde_json::Value>(&manifest) else {
        return registry_error(400, "MANIFEST_INVALID", "manifest invalid");
    };
    let media_type = parts_media_type(&document);
    if super::manifest_schema_violation("ImageManifest", media_type.as_deref(), &document).is_some()
    {
        return registry_error(400, "MANIFEST_INVALID", "manifest invalid");
    }
    let Some(referenced_blobs) = super::manifest_blob_digests(&document) else {
        return registry_error(400, "MANIFEST_INVALID", "manifest invalid");
    };
    let references = super::manifest_content_of(&document);
    let subject_manifest_digest = super::manifest_subject_digest(&document);
    // A reference carrying a digest is a claim about the bytes that arrived.
    if reference.contains(':') && super::canonical_layer_digest(reference) != digest {
        return registry_error(400, "DIGEST_INVALID", "provided digest did not match uploaded content");
    }
    let tag = match reference.contains(':') {
        true => None,
        false => Some(reference.to_string()),
    };
    if tag.as_deref().is_some_and(|tag| !super::image_tag::admits(tag)) {
        return registry_error(400, "TAG_INVALID", "manifest tag did not match URI");
    }

    let mut held = store.lock();
    if !held.is_this_registry(alias) {
        return registry_error(404, "NAME_UNKNOWN", "repository name not known to registry");
    }
    let Some(repository) = held.repositories.get_mut(repository_name) else {
        return registry_error(404, "NAME_UNKNOWN", "repository name not known to registry");
    };
    let missing_blob = referenced_blobs
        .iter()
        .any(|named| !repository.layers.contains_key(&super::canonical_layer_digest(named)));
    if missing_blob {
        return registry_error(400, "BLOB_UNKNOWN", "blob unknown to registry");
    }
    if let super::ManifestContent::List(children) = &references {
        let missing_child = children
            .iter()
            .any(|child| !repository.images.contains_key(&super::canonical_layer_digest(child)));
        if missing_child {
            return registry_error(404, "MANIFEST_UNKNOWN", "manifest unknown");
        }
    }
    if !repository.images.contains_key(&digest)
        && repository.images.len() >= super::MAX_IMAGES_PER_REPOSITORY
    {
        return registry_error(429, "TOOMANYREQUESTS", "too many images in this repository");
    }
    if let Some(tag) = tag.as_deref() {
        if !repository.tag_index.contains_key(tag)
            && repository.tag_index.len() >= super::MAX_IMAGE_TAGS_PER_REPOSITORY
        {
            return registry_error(429, "TOOMANYREQUESTS", "too many tags in this repository");
        }
        // A tag names exactly one manifest, so pushing it onto this one moves it off whatever it
        // named before — the same move `PutImage` makes.
        let moved = repository.tag_index.insert(
            tag.to_string(),
            super::StoredTag {
                digest: digest.clone(),
                created_at: now,
            },
        );
        if let Some(previous) = moved {
            if previous.digest != digest {
                if let Some(image) = repository.images.get_mut(&previous.digest) {
                    image.tags.remove(tag);
                }
            }
        }
    }
    let stored = repository
        .images
        .entry(digest.clone())
        .or_insert_with(|| super::StoredImage {
            digest: digest.clone(),
            manifest,
            references,
            size_in_bytes: None,
            manifest_media_type: media_type,
            artifact_media_type: parts_media_type(document.get("config").unwrap_or(&::serde_json::Value::Null)),
            subject_manifest_digest,
            pushed_at: now,
            tags: ::std::collections::BTreeSet::new(),
            // A push makes no statement about an image's status: only `SetImageStatus` sets one.
            status: None,
            scheduled_deletion_at: None,
        });
    if let Some(tag) = tag.as_deref() {
        stored.tags.insert(tag.to_string());
    }
    repository.refresh_image_sizes();
    drop(held);

    let location = format!("/v2/{alias}/{repository_name}/manifests/{digest}");
    let mut response = content_response(201, Vec::new(), REGISTRY_JSON_CONTENT_TYPE, 0);
    insert_field(&mut response, ::http::header::LOCATION.as_str(), &location);
    insert_field(&mut response, CONTENT_DIGEST_HEADER, &digest);
    response
}

/// The `mediaType` a manifest document (or one of its descriptors) declares.
fn parts_media_type(document: &::serde_json::Value) -> Option<String> {
    document
        .get("mediaType")
        .and_then(::serde_json::Value::as_str)
        .map(ToString::to_string)
}

/// Set one response field, ignoring a value HTTP cannot carry — every value here is this
/// module's own, so that cannot arise from a request.
fn insert_field(response: &mut Answer, name: &str, value: &str) {
    if let (Ok(name), Ok(value)) = (
        ::http::header::HeaderName::try_from(name),
        ::http::HeaderValue::from_str(value),
    ) {
        response.headers_mut().insert(name, value);
    }
}

/// The header a registry states the id of an open blob upload session in.
const UPLOAD_ID_HEADER: &str = "docker-upload-uuid";

/// Mint the bearer token the rest of this plane takes, for the credential the request presented
/// — or for none at all, which is the anonymous pull a public registry serves.
///
/// The endpoint does not validate the PASSWORD: it answers a token to anyone, because a public
/// registry's token endpoint is what an anonymous pull goes through. What the password decides is
/// what the token may DO. A Basic credential this registry issued
/// (`crate::state::gallery_credentials`) mints a token that speaks for the principal it was
/// issued to, and so authorizes a write; a password this registry never issued — a corrupted one
/// among them — and no credential at all both mint the ANONYMOUS token, which reads. The barrier
/// a corrupted password meets is therefore the push itself, not the exchange.
///
/// The USER half is a different question and IS read: a public registry publishes one login user,
/// so a Basic pair naming another names no login of this registry and is refused.
///
/// Minting a credential is what this endpoint IS, so it is the one request of this plane that
/// writes: the token it hands back is recorded, by its content digest, so the rest of the plane
/// can recognise it.
fn serve_token(
    store: &Store,
    parts: &::http::request::Parts,
    encrypted: bool,
    now: ::std::time::SystemTime,
) -> Answer {
    if !is_a_read(&parts.method) {
        return registry_error(405, "UNSUPPORTED", "the operation is unsupported at this endpoint");
    }
    let principal = match presented_login(&parts.headers) {
        // No credential at all: the anonymous token a public registry mints for anyone.
        None => None,
        Some(presented) => {            // The USER half IS read: a public registry's login is published under one user
            // (`crate::ops::get_authorization_token::AUTHORIZATION_TOKEN_USER`, the documented
            // `docker login --username AWS`), so a pair naming anybody else is no credential of
            // this registry at all and is refused rather than exchanged. The PASSWORD is not
            // validated here — see this function's docs for what it decides.
            let named_the_login_user = presented.as_ref().is_some_and(|(user, _password)| {
                user == crate::ops::get_authorization_token::AUTHORIZATION_TOKEN_USER
            });
            if !named_the_login_user {
                return unauthorized(parts, encrypted);
            }
            presented.and_then(|(_user, password)| {
                let mut held = store.lock();
                held.reclaim_expired_gallery_credentials(now);
                held.honoured_gallery_credential(&password, now)
                    .map(|credential| credential.principal_arn.clone())
            })
        }
    };
    let Some(token) = minted_token() else {
        return registry_error(500, "UNKNOWN", "a bearer token could not be minted");
    };
    let lifetime = crate::state::gallery_credentials::GALLERY_TOKEN_LIFETIME;
    {
        let mut held = store.lock();
        // What the clock has already expired is dropped on THIS path too, before anything is
        // minted: a client that does nothing but fetch tokens is the one client that reaches no
        // other endpoint, so nothing else would ever reclaim for it.
        held.reclaim_expired_gallery_tokens(now);
        // And what is still live is bounded, the way every other record this plane creates is:
        // a client chooses how many tokens it fetches, so past the ceiling the registry answers
        // that it is serving as many as it can rather than growing the ledger.
        if held.gallery_tokens.len() >= crate::state::gallery_credentials::MAX_GALLERY_TOKENS {
            return registry_error(429, "TOOMANYREQUESTS", "too many tokens have been issued");
        }
        held.record_gallery_token(
            &token,
            now,
            now + lifetime,
            principal.as_deref(),
            presented_login(&parts.headers).is_some(),
        );
    }
    // Issuing a registry credential is the security-relevant event of this request, so it is
    // attributable in the emulator's log: the principal it was issued to (none, for an anonymous
    // pull), its window, and the outcome. The token itself is never logged.
    ::tracing::info!(
        audit = true,
        principal = principal.as_deref().unwrap_or("anonymous"),
        expires_in_seconds = lifetime.as_secs(),
        outcome = "issued",
        "issued a public gallery bearer token"
    );
    // The document a registry token endpoint answers with: the token under both the name the
    // registry API gives it and the OAuth2 name a client may read instead, the window it is good
    // for, and the instant it was issued.
    let body = ::serde_json::json!({
        "token": token,
        "access_token": token,
        "expires_in": lifetime.as_secs(),
        "issued_at": crate::state::as_timestamp(now)
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_default(),
    });
    json_document(200, &body.to_string())
}

/// The `401` challenge a client with no credential answers by fetching a token: the registry
/// API's `UNAUTHORIZED`, beside the realm that says where to fetch one ([`challenged`]).
fn unauthorized(parts: &::http::request::Parts, encrypted: bool) -> Answer {
    challenged(parts, encrypted, 401, "UNAUTHORIZED", "authentication required")
}

/// One answer carrying the `Www-Authenticate` challenge: the status and the registry API error
/// code it states, beside the realm a client fetches a credential from.
///
/// The realm is this gallery's token endpoint at the very address the request was addressed to,
/// so a client that dialled the published `repositoryUri` fetches its token from an address it
/// can reach; the service is the gallery's own host, as the registry names itself to a client
/// deciding where to fetch a credential from.
fn challenged(
    parts: &::http::request::Parts,
    encrypted: bool,
    status: u16,
    code: &str,
    message: &str,
) -> Answer {
    use ::service_common::data_plane_addressing as addressing;

    let authority = addressing::addressed_authority(
        &parts.uri.to_string(),
        parts
            .headers
            .get(::http::header::HOST)
            .and_then(|value| value.to_str().ok()),
    )
    .unwrap_or_default()
    .to_string();
    let host = addressing::host_only(&authority).to_string();
    let scheme = match encrypted {
        true => "https",
        false => "http",
    };
    let realm = format!("{scheme}://{authority}{TOKEN_PATH}/");
    let mut response = registry_error(status, code, message);
    if let Ok(challenge) =
        ::http::HeaderValue::from_str(&format!("Bearer realm=\"{realm}\",service=\"{host}\""))
    {
        response
            .headers_mut()
            .insert(::http::header::WWW_AUTHENTICATE, challenge);
    }
    response
}

/// The manifest the repository holds for `reference`, resolved exactly as the control plane
/// resolves an `ImageIdentifier`.
///
/// The bytes are the document `PutImage` persisted, served under the media type it was pushed
/// with and beside the digest this registry stored it under, so a client can verify what it
/// received. A `HEAD` answers the same headers with no body, which is what a manifest check asks
/// for.
fn serve_manifest(
    store: &Store,
    alias: &str,
    repository_name: &str,
    reference: &str,
    body_wanted: bool,
) -> Answer {
    let held = store.lock();
    if !held.is_this_registry(alias) {
        return registry_error(404, "NAME_UNKNOWN", "repository name not known to registry");
    }
    let Some(repository) = held.repositories.get(repository_name) else {
        return registry_error(404, "NAME_UNKNOWN", "repository name not known to registry");
    };
    // A reference is a tag or a digest, exactly as an `ImageIdentifier` is, and it is resolved
    // through the same reading so the two planes cannot disagree.
    let identifier = match reference.contains(':') {
        true => ImageIdentifier {
            image_digest: Some(crate::state::canonical_layer_digest(reference)),
            image_tag: None,
        },
        false => ImageIdentifier {
            image_digest: None,
            image_tag: Some(reference.to_string()),
        },
    };
    let Ok(image) = repository.resolve_identifier(&identifier) else {
        return registry_error(404, "MANIFEST_UNKNOWN", "manifest unknown");
    };
    let media_type = image
        .manifest_media_type
        .clone()
        .unwrap_or_else(|| REGISTRY_JSON_CONTENT_TYPE.to_string());
    let digest = image.digest.clone();
    let manifest = image.manifest.clone().into_bytes();
    drop(held);

    let length = manifest.len();
    let body = match body_wanted {
        true => manifest,
        false => Vec::new(),
    };
    let mut response = content_response(200, body, &media_type, length);
    if let Ok(value) = ::http::HeaderValue::from_str(&digest) {
        response.headers_mut().insert(CONTENT_DIGEST_HEADER, value);
    }
    response
}

/// One blob of the repository, by the digest addressing it: the bytes a completed layer upload
/// put there (`crate::state::StoredLayer`).
fn serve_blob(
    store: &Store,
    alias: &str,
    repository_name: &str,
    digest: &str,
    body_wanted: bool,
) -> Answer {
    let addressed = crate::state::canonical_layer_digest(digest);
    let held = store.lock();
    if !held.is_this_registry(alias) {
        return registry_error(404, "NAME_UNKNOWN", "repository name not known to registry");
    }
    let bytes = held
        .repositories
        .get(repository_name)
        .and_then(|repository| repository.layers.get(&addressed))
        .map(|layer| layer.bytes.clone());
    drop(held);

    let Some(bytes) = bytes else {
        return registry_error(404, "BLOB_UNKNOWN", "blob unknown to registry");
    };
    let length = bytes.len();
    let body = match body_wanted {
        true => bytes,
        false => Vec::new(),
    };
    let mut response = content_response(200, body, BLOB_CONTENT_TYPE, length);
    if let Ok(value) = ::http::HeaderValue::from_str(&addressed) {
        response.headers_mut().insert(CONTENT_DIGEST_HEADER, value);
    }
    response
}

/// The tags the repository currently carries, as the registry API's tag listing reports them:
/// the repository's own name — the alias-scoped path a client asked for — and the tags in the
/// order this registry keys them.
fn serve_tags(store: &Store, alias: &str, repository_name: &str) -> Answer {
    let held = store.lock();
    if !held.is_this_registry(alias) {
        return registry_error(404, "NAME_UNKNOWN", "repository name not known to registry");
    }
    let Some(repository) = held.repositories.get(repository_name) else {
        return registry_error(404, "NAME_UNKNOWN", "repository name not known to registry");
    };
    let tags: Vec<String> = repository.tag_index.keys().cloned().collect();
    drop(held);

    let body = ::serde_json::json!({
        "name": format!("{alias}/{repository_name}"),
        "tags": tags,
    });
    json_document(200, &body.to_string())
}

/// A fresh bearer token: [`TOKEN_BYTES`] bytes of the operating system's randomness, hex encoded,
/// and `None` when that randomness could not be read — in which case no token is handed out
/// rather than a value this plane made up.
fn minted_token() -> Option<String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    ::getrandom::fill(&mut bytes).ok()?;
    Some(::hex::encode(bytes))
}

/// The version check `/v2/` answers: a `200` whose body is the empty JSON document, which is what
/// a client reads to decide this endpoint speaks the v2 API.
fn version_check() -> Answer {
    json_document(200, "{}")
}

/// One JSON document this plane answers with, under the media type a registry API document
/// carries.
fn json_document(status: u16, body: &str) -> Answer {
    let length = body.len();
    content_response(
        status,
        body.as_bytes().to_vec(),
        REGISTRY_JSON_CONTENT_TYPE,
        length,
    )
}

/// One CONTENT answer: the bytes, what they ARE, and how many of them there are — the length of
/// the content itself even when the body is empty, which is what a `HEAD` reports.
fn content_response(status: u16, body: Vec<u8>, media_type: &str, length: usize) -> Answer {
    ::http::Response::builder()
        .status(status)
        .header(::http::header::CONTENT_TYPE, media_type)
        .header(::http::header::CONTENT_LENGTH, length.to_string())
        .header(API_VERSION_HEADER, API_VERSION)
        .body(body.clone())
        // Every argument is this module's own, so the builder cannot fail; answer a bare status
        // rather than panicking if it ever does.
        .unwrap_or_else(|_| {
            let mut response = ::http::Response::new(body);
            *response.status_mut() = ::http::StatusCode::INTERNAL_SERVER_ERROR;
            response
        })
}

/// One ERROR document, in the form the registry API defines: a list of errors, each with the code
/// from that API's own table and a message.
fn registry_error(status: u16, code: &str, message: &str) -> Answer {
    let body = ::serde_json::json!({
        "errors": [{"code": code, "message": message}],
    })
    .to_string();
    json_document(status, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path reads as the endpoint it addresses, for every endpoint this plane serves and for
    /// the paths that address none.
    ///
    /// The rows differ along what the reading generalises over: which endpoint the path names,
    /// how many segments the repository name carries, whether the reference is a tag or a
    /// digest, the trailing-slash spellings of the version check and the token endpoint, and the
    /// paths that name an endpoint of the API this gallery does not serve.
    #[test]
    fn a_path_reads_as_the_endpoint_it_addresses() {
        let rows: Vec<(&str, &str, Option<GalleryV2Target>)> = vec![
            ("the version check", "/v2/", Some(GalleryV2Target::Version)),
            (
                "the version check with no trailing slash",
                "/v2",
                Some(GalleryV2Target::Version),
            ),
            ("the token endpoint", "/token", Some(GalleryV2Target::Token)),
            (
                "the token endpoint with a trailing slash",
                "/token/",
                Some(GalleryV2Target::Token),
            ),
            (
                "a manifest by tag",
                "/v2/n7v9k4n5/app/manifests/latest",
                Some(GalleryV2Target::Manifest {
                    alias: "n7v9k4n5".to_string(),
                    repository_name: "app".to_string(),
                    reference: "latest".to_string(),
                }),
            ),
            (
                "a manifest by digest under a namespaced name",
                "/v2/n7v9k4n5/team/app/manifests/sha256:abc",
                Some(GalleryV2Target::Manifest {
                    alias: "n7v9k4n5".to_string(),
                    repository_name: "team/app".to_string(),
                    reference: "sha256:abc".to_string(),
                }),
            ),
            (
                "a blob",
                "/v2/n7v9k4n5/app/blobs/sha256:abc",
                Some(GalleryV2Target::Blob {
                    alias: "n7v9k4n5".to_string(),
                    repository_name: "app".to_string(),
                    digest: "sha256:abc".to_string(),
                }),
            ),
            (
                "a tag listing",
                "/v2/n7v9k4n5/app/tags/list",
                Some(GalleryV2Target::Tags {
                    alias: "n7v9k4n5".to_string(),
                    repository_name: "app".to_string(),
                }),
            ),
            (
                "the endpoint a push opens an upload session at",
                "/v2/n7v9k4n5/app/blobs/uploads/",
                Some(GalleryV2Target::BlobUploads {
                    alias: "n7v9k4n5".to_string(),
                    repository_name: "app".to_string(),
                }),
            ),
            (
                "one open upload session",
                "/v2/n7v9k4n5/app/blobs/uploads/0e5e1c62-6a0b-4d8e-9f21-1b7f0b1f2a3c",
                Some(GalleryV2Target::BlobUploadSession {
                    alias: "n7v9k4n5".to_string(),
                    repository_name: "app".to_string(),
                    upload_id: "0e5e1c62-6a0b-4d8e-9f21-1b7f0b1f2a3c".to_string(),
                }),
            ),
            (
                "a referrers query, which this gallery does not serve",
                "/v2/n7v9k4n5/app/referrers/sha256:abc",
                Some(GalleryV2Target::Unserved),
            ),
            (
                "a manifest path carrying no repository name",
                "/v2/n7v9k4n5/manifests/latest",
                Some(GalleryV2Target::Unserved),
            ),
            ("a path of another plane", "/healthz", None),
            ("the control plane's own root", "/", None),
        ];
        for (case, path, expected) in rows {
            let read = gallery_v2_target(path);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?} for {path:?}, got {read:?}"
            );
            assert_eq!(
                addresses_the_gallery_api(path),
                expected.is_some(),
                "case {case:?}: expected the plane's own reading of {path:?} to agree"
            );
        }
    }

    /// A presented credential is read as the scheme the registry API carries it in, and a value
    /// past the header ceiling is read as none at all.
    #[test]
    fn a_presented_credential_is_read_by_its_scheme() {
        let bearer = |value: &str| {
            let mut headers = ::http::HeaderMap::new();
            headers.insert(
                ::http::header::AUTHORIZATION,
                ::http::HeaderValue::from_str(value).expect("a header value"),
            );
            presented_bearer(&headers).map(ToString::to_string)
        };
        let rows = [
            ("a bearer token", "Bearer abc123", Some("abc123")),
            ("the scheme in another case", "bearer abc123", Some("abc123")),
            ("a basic credential", "Basic QVdTOnA=", None),
            ("no scheme at all", "abc123", None),
            ("an empty token", "Bearer ", None),
        ];
        for (case, presented, expected) in rows {
            let read = bearer(presented);
            assert_eq!(
                read.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
        let oversized = format!("Bearer {}", "a".repeat(MAX_CREDENTIAL_HEADER_BYTES));
        assert_eq!(
            bearer(&oversized),
            None,
            "expected a credential past the header ceiling to be read as none"
        );
    }

    /// A `docker login` pair is read out of the Basic credential it is carried in.
    #[test]
    fn a_login_password_is_read_out_of_the_basic_pair() {
        let login = |value: &str| {
            let mut headers = ::http::HeaderMap::new();
            headers.insert(
                ::http::header::AUTHORIZATION,
                ::http::HeaderValue::from_str(value).expect("a header value"),
            );
            presented_login(&headers)
        };
        let pair = ::aws_smithy_types::base64::encode("AWS:the-password");
        assert_eq!(
            login(&format!("Basic {pair}")),
            Some(Some(("AWS".to_string(), "the-password".to_string()))),
            "expected both halves of the pair"
        );
        // A password is free to carry a colon of its own: only the first one splits the pair.
        let colons = ::aws_smithy_types::base64::encode("AWS:a:b");
        assert_eq!(
            login(&format!("Basic {colons}")),
            Some(Some(("AWS".to_string(), "a:b".to_string()))),
            "expected everything after the first colon to be the password"
        );
        assert_eq!(
            login("Basic not-base64!!"),
            Some(None),
            "expected a Basic value that is no pair to authenticate nothing"
        );
        assert_eq!(
            login("Bearer abc"),
            None,
            "expected a bearer token not to be read as a login credential"
        );
    }
}
