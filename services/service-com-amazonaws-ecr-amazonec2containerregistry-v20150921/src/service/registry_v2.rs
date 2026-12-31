// SPDX-License-Identifier: CC0-1.0

//! The Docker Registry v2 data plane: the endpoint a `docker pull` (and anything built on
//! containerd) actually talks to.
//!
//! # The rule this module implements
//!
//! Amazon ECR serves the Docker Registry HTTP API V2 on the registry endpoint it publishes
//! for a registry — AWS's own `<account>.dkr.ecr.<region>.amazonaws.com` there, and here the
//! endpoint a caller reached this emulator on, which is what a repository's `repositoryUri`
//! is published at and what `GetAuthorizationToken` reports as its `proxyEndpoint`: a
//! request to `/v2/<name>/manifests/<reference>`
//! carrying the `docker login` credential answers the manifest that repository holds for
//! the reference, one to `/v2/<name>/tags/list` answers the tags it holds, and one to
//! `/v2/<name>/blobs/<digest>` redirects to the address the blob's bytes are fetched from.
//! That endpoint is what a pull IS — the control-plane operations (`BatchGetImage`,
//! `GetDownloadUrlForLayer`) are the API spelling of the same reads — so a registry that
//! does not serve it cannot be pulled from by any Docker-compatible client.
//!
//! The path space is claimed whatever host the request arrived on, because that endpoint is
//! whichever address the client was handed: this emulator serves one registry, and the
//! repository a request names is resolved in it.
//!
//! Those paths name no modelled operation of this service (every operation is `POST /` on
//! awsJson1_1), so the same two seams carry this plane as carry the layer download plane:
//! [`Service::can_handle`](smithy_server_runtime::Service::can_handle) claims the path
//! space, and [`Service::override_routing_error`](smithy_server_runtime::Service::override_routing_error)
//! serves it — which is also BEFORE authentication, because what authorises a registry
//! request is its own Basic credential rather than a SigV4 signature.
//!
//! # What authorises one
//!
//! The credential `GetAuthorizationToken` minted, presented as HTTP Basic authorization:
//! the token decodes to `user:password` "for private registry authentication using `docker
//! login`" (`AuthorizationData$authorizationToken`), so a client sends exactly that pair.
//! BOTH halves have to be the pair this registry issues: the user name is the one it issues a
//! token under ([`presented_credential`]) and the password is checked against the issues this
//! registry recorded (`crate::state::registry_v2`), so a credential this registry never minted,
//! one it minted for a window that has closed, one that pairs its password with another user
//! name, and no credential at all each reach no repository — a private registry's contents stay
//! private, and nothing here is served anonymously.
//!
//! An authenticated request is then the repository's own to refuse: each route beneath a
//! repository name is served by an operation of this service over the same state, so the
//! policy the repository shares itself with decides that operation here exactly as it does
//! through the API ([`authorized_action`]).
//!
//! # What a pull changes
//!
//! A manifest GET is the pull, and ECR records two things about one: the image's
//! `lastRecordedPullTime` and the `AWS/ECR` `RepositoryPullCount` datapoint for the
//! repository (`crate::state::pull_metrics`). The datapoint is published as the pull is
//! served; the pull time is refreshed asynchronously, so it appears on the image only once
//! the clock makes that refresh due (`crate::state::PULL_TIME_RECORDING_DELAY`). A `HEAD` of
//! the same address is a client checking whether the manifest is there — containerd's
//! existence probe — and transfers no image, so it records neither. A blob fetch is part of
//! the pull the manifest already counted, so it records nothing of its own.
//!
//! # What a push changes
//!
//! The same endpoint is what a `docker push` sends a layer to, through the blob upload
//! session the API defines beneath `/v2/<name>/blobs/uploads/` (`registry_v2/blob_push.rs`).
//! That push is served from the SAME layer state as the control plane's own layer upload
//! sequence, so a blob pushed either way is one blob of one repository.
//!
//! # What a delete changes
//!
//! A `DELETE` of a manifest removes the image its reference addresses
//! (`registry_v2/manifest_delete.rs`), from the same image state as `BatchDeleteImage` — so an
//! image removed through either plane is gone from the one repository record every reader
//! reports from, and the repository's other images are untouched.
//!
//! # Its envelope
//!
//! A registry client is not an AWS SDK client: a refusal is the registry API's own error
//! document, `{"errors":[{"code":…,"message":…}]}` with the code and status the Docker
//! Registry HTTP API V2 error-code table states for that condition, and every response
//! carries the API version header a client reads to discover that this endpoint speaks V2.
//! The one refusal that is not that document is the refusal of a request presenting NO
//! credential at all: ECR answers that with its own plain sentence
//! ([`NOT_AUTHORIZED_BODY`]). A credential this registry cannot read as one of its own is a
//! request to CORRECT rather than to authenticate, so it is refused as the bad request it is
//! — and told so in its own words ([`DENIED_MESSAGE`]), which is not the no-credential
//! refusal's — while a credential of its own whose window has closed is challenged again.

use super::*;

/// The PUSH half of this plane, in `service/registry_v2/blob_push.rs`: the blob upload
/// session a `docker push` opens, appends chunks to and closes, served from the same layer
/// state as the control plane's own layer upload sequence.
mod blob_push;

/// The other half of that push, in `service/registry_v2/manifest_push.rs`: the manifest a
/// `docker push` PUTs once every blob it references is in the repository, served from the
/// same image state as the control plane's `PutImage`.
mod manifest_push;

/// The DELETE of a manifest, in `service/registry_v2/manifest_delete.rs`: how a registry client
/// removes one image of a repository, served from the same image state as the control plane's
/// `BatchDeleteImage`.
mod manifest_delete;

/// This service's store, as the registry plane holds it. Declared here rather than in each
/// half of the push, so both halves name one store.
type Store =
    ::engine::ServiceState<crate::state::ComAmazonawsEcrAmazonec2containerregistryV20150921State>;

/// The path space the Docker Registry v2 API is served under — the `/v2/` prefix that API
/// defines its whole surface beneath.
pub(super) const REGISTRY_V2_PATH_PREFIX: &str = "/v2";

/// The header a registry answers every request with to state which version of the registry
/// API it speaks, and its value for this one: "application/vnd.docker.distribution.…"
/// clients read it to decide they are talking to a V2 registry at all.
const API_VERSION_HEADER: &str = "docker-distribution-api-version";

/// See [`API_VERSION_HEADER`].
const API_VERSION: &str = "registry/2.0";

/// The header a registry states the content digest of what it served in, so a client can
/// verify the bytes it received address the content it asked for.
const CONTENT_DIGEST_HEADER: &str = "docker-content-digest";

/// The media type of a registry API document that is not content: the version check's own
/// body and every error document. It is also what a manifest stored under no media type at
/// all is served as — a JSON document whose own schema nothing stated.
const REGISTRY_JSON_CONTENT_TYPE: &str = "application/json";

/// The media type a blob is served under: a layer is opaque bytes to the registry, which is
/// the type the layer download plane serves the same bytes under.
const BLOB_CONTENT_TYPE: &str = crate::state::LAYER_DOWNLOAD_CONTENT_TYPE;

/// The authentication scheme a registry request presents its credential in, lowercased for
/// the case-insensitive comparison an HTTP scheme token takes.
const BASIC_SCHEME: &str = "basic";

/// The service a 401's `WWW-Authenticate` challenge names, as ECR's registry endpoint
/// names itself to a client deciding where to fetch a credential from.
const CHALLENGE_SERVICE: &str = "ecr.amazonaws.com";

/// The most bytes of a presented `Authorization` header this plane decodes.
///
/// The header is a caller's and its value is base64-decoded, so the work one request can
/// set off is bounded before the decode. An authorization token is the base64 of
/// `AWS:<password>`, a few hundred characters, so this is well past any credential this
/// registry mints and far below anything that would cost the host.
const MAX_CREDENTIAL_HEADER_BYTES: usize = 8 * 1024;

/// The most `Accept` media types this plane reads off one request.
///
/// The list is a caller's, and each entry is compared against the schemas the stored
/// manifest can be served in, so its length is bounded rather than taken as given. A
/// registry client offers a handful (the manifest schemas and index types it understands).
const MAX_ACCEPTED_MEDIA_TYPES: usize = 32;

/// The most characters of a media type this plane states in a header. A media type is a
/// short label with a few parameters; a longer value is not one.
const MAX_MEDIA_TYPE_LENGTH: usize = 255;

/// The read methods this plane serves: a `GET` carries the content and a `HEAD` reports on
/// it without the bytes.
const REGISTRY_READ_METHODS: &str = "GET, HEAD";

/// The methods the manifest endpoint serves: the `GET` and `HEAD` a pull reads a manifest
/// with, the `PUT` the push that creates one makes, and the `DELETE` that removes the image it
/// addresses.
const MANIFEST_METHODS: &str = "GET, HEAD, PUT, DELETE";

/// How an `Allow` header separates the methods it states, which is also how this plane reads
/// its own lists of them back.
const METHOD_SEPARATOR: &str = ", ";

/// The methods the endpoint `target` addresses serves, as an `Allow` header states them.
///
/// An endpoint of this API this registry does not serve has no methods of its own: the
/// refusal states the ones this plane serves at all, since there is nothing else to point a
/// client at.
fn served_methods(target: &RegistryV2Target) -> &'static str {
    match target {
        RegistryV2Target::Version
        | RegistryV2Target::Blob { .. }
        | RegistryV2Target::Tags { .. }
        | RegistryV2Target::Unserved => REGISTRY_READ_METHODS,
        // A manifest is READ by a pull, WRITTEN by the push that completes one — the
        // request that creates an image in this registry — and DELETED by the request that
        // removes it.
        RegistryV2Target::Manifest { .. } => MANIFEST_METHODS,
        RegistryV2Target::BlobUploads { .. } => blob_push::UPLOADS_METHODS,
        RegistryV2Target::BlobUploadSession { .. } => blob_push::SESSION_METHODS,
    }
}

/// The repository a request to `target` addresses, as the path spelled its name, and `None`
/// for an endpoint that names no repository at all.
fn addressed_repository_name(target: &RegistryV2Target) -> Option<&str> {
    match target {
        RegistryV2Target::Version | RegistryV2Target::Unserved => None,
        RegistryV2Target::Manifest {
            repository_name, ..
        }
        | RegistryV2Target::Blob {
            repository_name, ..
        }
        | RegistryV2Target::Tags { repository_name }
        | RegistryV2Target::BlobUploads { repository_name }
        | RegistryV2Target::BlobUploadSession {
            repository_name, ..
        } => Some(repository_name),
    }
}

/// The AWS API call a request to `target` with method `method` IS, named by the operation
/// that serves it — which is what the repository's own policy decides the request by
/// ([`EmulatedService::serve_registry_v2`]) — and `None` for a request that addresses no
/// repository, so that no repository's policy is the document for it.
///
/// "This operation is used by the Amazon ECR proxy and is not generally used by customers"
/// (`CompleteLayerUpload`): every route of this plane is served by an operation of this
/// service over the same state, so each one is decided as that operation. The registry-level
/// routes are not among them — the version check addresses the registry, which a repository
/// policy is not the document for, and an endpoint this registry does not serve reaches no
/// repository either.
fn authorized_action(target: &RegistryV2Target, method: &str) -> Option<&'static str> {
    match target {
        RegistryV2Target::Version | RegistryV2Target::Unserved => None,
        // A manifest is READ by the call a pull begins with, WRITTEN by the one that
        // completes a push, and REMOVED by the one that deletes the image it addresses.
        RegistryV2Target::Manifest { .. } => Some(match method {
            "PUT" => "PutImage",
            "DELETE" => "BatchDeleteImage",
            _ => crate::state::registry_pull::BATCH_GET_IMAGE_ACTION,
        }),
        // A blob read is the layer fetch a pull makes once it holds the manifest, which the
        // API answers by handing out that layer's download URL.
        RegistryV2Target::Blob { .. } => {
            Some(crate::state::registry_pull::GET_DOWNLOAD_URL_FOR_LAYER_ACTION)
        }
        // The tag listing enumerates the repository's images, which is what `ListImages`
        // answers from the same index.
        RegistryV2Target::Tags { .. } => Some("ListImages"),
        RegistryV2Target::BlobUploads { .. } => Some("InitiateLayerUpload"),
        RegistryV2Target::BlobUploadSession { .. } => Some(match method {
            "PATCH" => "UploadLayerPart",
            _ => "CompleteLayerUpload",
        }),
    }
}

/// What a request to the registry's `/v2` path space addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RegistryV2Target {
    /// `/v2/` itself: the version check a client makes to discover the API and the
    /// authentication it has to present.
    Version,
    /// `/v2/<name>/manifests/<reference>`: the manifest the repository holds for a tag or
    /// a digest — the document a pull starts from.
    Manifest {
        /// The repository the reference is resolved in.
        repository_name: String,
        /// The tag or digest the manifest is addressed by.
        reference: String,
    },
    /// `/v2/<name>/blobs/<digest>`: one blob of the repository, by its content digest.
    Blob {
        /// The repository the blob is held by.
        repository_name: String,
        /// The digest addressing it.
        digest: String,
    },
    /// `/v2/<name>/tags/list`: every tag the repository holds, which is how a client that
    /// holds no tag enumerates one.
    Tags {
        /// The repository whose tags are listed.
        repository_name: String,
    },
    /// `/v2/<name>/blobs/uploads/`: the endpoint a push opens a blob upload session at.
    BlobUploads {
        /// The repository the blob is pushed into.
        repository_name: String,
    },
    /// `/v2/<name>/blobs/uploads/<session>`: one open blob upload session, which a push
    /// appends the blob's bytes to and then closes.
    BlobUploadSession {
        /// The repository the session was opened against.
        repository_name: String,
        /// The id the session is addressed by, which is the upload id this registry minted
        /// for it.
        upload_id: String,
    },
    /// An endpoint the registry API DEFINES beneath a repository name that this registry
    /// does not serve — a referrers query — or one of the endpoints it does serve,
    /// addressed by a path carrying no repository name or no reference. It is this
    /// registry's to refuse as an unsupported registry operation rather than to leave to
    /// service discovery.
    Unserved,
}

/// Whether this service claims `parts` as a registry request.
///
/// The path has to address an endpoint of the registry API ([`registry_v2_target`]; the `/v2`
/// space is NOT this registry's alone — a REST service of another family publishes `/v2/...`
/// paths of its own), and then one of two things has to hold, each of which says the request
/// is a REGISTRY client's rather than an AWS API client's:
///
/// - it names no service ([`smithy_server_runtime::resolve_route_key`]), which is the
///   `UnknownService` case this claim exists to prevent: a registry client presents no
///   `X-Amz-Target` and no SigV4 scope, so a request addressed to this registry's own
///   endpoint host (whose first label is the account id) or to the emulator's own socket
///   resolves no key at all;
/// - or it presents a BASIC credential at a host that is not an endpoint AWS publishes
///   ([`presents_a_registry_client_credential`]): Basic is how a `docker login` credential
///   travels ("for private registry authentication using `docker login`",
///   `AuthorizationData$authorizationToken`) and no AWS SDK client sends it, while a host
///   under a zone AWS publishes its own endpoints in names the service that answers there
///   and is left to it. That is what makes the address this registry PUBLISHES reachable: a
///   repository's URI and the URL a `docker login` is pointed at are the endpoint this
///   emulator is reached at (`crate::state::registry_address`), and the front door reads the
///   FIRST LABEL of any host as a service name — an operator's own name for this process, or
///   an IPv6 literal's bracket — so without this half a pull at the very address this
///   registry handed out is answered by no service.
///
/// What it does NOT claim is another service's API traffic: that carries a SigV4 scope or an
/// `X-Amz-Target`, never a Basic credential, and a registry-shaped path addressed to an AWS
/// endpoint host of another service is left where it was. A `/v2` path addressed to a host
/// whose first label names ANOTHER emulated service an operator serves locally, with a Basic
/// credential, is claimed here as well as by that service, which the router answers as an
/// ambiguous request — a registry request to such a host reached no registry before either.
pub(super) fn claims_registry_v2(parts: &::http::request::Parts) -> bool {
    registry_v2_target(parts.uri.path()).is_some()
        && (::smithy_server_runtime::resolve_route_key(parts).is_none()
            || presents_a_registry_client_credential(parts))
}

/// Whether `path` addresses an endpoint of the registry API at all — the one question a
/// socket this emulator opened FOR a registry has to answer about a request before forwarding
/// it (`crate::state::registry_socket`): such an address serves that plane and nothing else,
/// and the control plane is reached at the emulator's own endpoint.
///
/// The same reading the front door claims the plane by ([`registry_v2_target`]), so the two
/// addresses of one plane cannot disagree about which paths belong to it.
pub(crate) fn addresses_the_registry_api(path: &str) -> bool {
    registry_v2_target(path).is_some()
}

/// Whether `parts` is a request a REGISTRY client made at an address this emulator may be
/// reached at: an `Authorization` header in the BASIC scheme — the scheme a `docker login`
/// credential travels in, and one no AWS SDK client uses — at a host that is not an endpoint
/// AWS publishes (`service_common::data_plane_addressing::addresses_an_aws_endpoint`, the
/// tree's one reading of that question), since such a host names the AWS service that answers
/// there.
///
/// Only the SCHEME of the credential is read: what it has to BE is decided where the request
/// is served ([`presented_password`], against the issues this registry recorded), so a claim
/// never depends on the store and a credential this registry did not mint is refused with the
/// registry API's own 401 rather than handed to another service. The header is a caller's, so
/// the read is bounded ([`MAX_CREDENTIAL_HEADER_BYTES`]) before anything is split.
fn presents_a_registry_client_credential(parts: &::http::request::Parts) -> bool {
    use ::service_common::data_plane_addressing as addressing;

    let basic = parts
        .headers
        .get(::http::header::AUTHORIZATION)
        .and_then(|presented| {
            (presented.len() <= MAX_CREDENTIAL_HEADER_BYTES)
                .then(|| presented.to_str().ok())
                .flatten()
        })
        .and_then(|presented| presented.split_once(' '))
        .is_some_and(|(scheme, _credential)| scheme.eq_ignore_ascii_case(BASIC_SCHEME));
    if !basic {
        return false;
    }
    addressing::addressed_host(
        &parts.uri.to_string(),
        parts
            .headers
            .get(::http::header::HOST)
            .and_then(|value| value.to_str().ok()),
    )
    .is_none_or(|reached| !addressing::addresses_an_aws_endpoint(&reached))
}

/// What a request path addresses in the registry API, or `None` when the path addresses no
/// endpoint of that API.
///
/// The repository name is everything before the segment naming the endpoint, because a
/// repository name "can be specified with namespace levels" — it carries `/` separators of
/// its own — so the endpoint is read from the END of the path. Every segment is
/// percent-decoded, the way the layer download plane reads one
/// (`crate::state::parse_layer_download_path`).
///
/// The endpoint names are the Docker Registry HTTP API V2's own: `manifests`, `blobs` and
/// `tags`, which this registry serves — the `blobs/uploads` a push goes through among them —
/// plus `referrers`, which it does not. A path naming none of them is no registry endpoint at
/// all, whatever it is.
pub(super) fn registry_v2_target(path: &str) -> Option<RegistryV2Target> {
    let rest = path.strip_prefix(REGISTRY_V2_PATH_PREFIX)?;
    if rest.is_empty() || rest == "/" {
        return Some(RegistryV2Target::Version);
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
    let repository_name = segments.get(..kind_at)?.join("/");
    let tail = segments.get(kind_at + 1..)?;
    let addressed = !repository_name.is_empty();
    let decoded = || ::smithy_server_runtime::percent_decode(&repository_name);
    Some(match (*segments.get(kind_at)?, tail) {
        ("manifests", [reference]) if addressed && !reference.is_empty() => {
            RegistryV2Target::Manifest {
                repository_name: decoded(),
                reference: ::smithy_server_runtime::percent_decode(reference),
            }
        }
        // The uploads endpoint itself, which a client addresses with or without the
        // trailing slash the API spells it with.
        ("blobs", ["uploads"] | ["uploads", ""]) if addressed => RegistryV2Target::BlobUploads {
            repository_name: decoded(),
        },
        ("blobs", ["uploads", session]) if addressed && !session.is_empty() => {
            RegistryV2Target::BlobUploadSession {
                repository_name: decoded(),
                upload_id: ::smithy_server_runtime::percent_decode(session),
            }
        }
        ("blobs", [digest]) if addressed && !digest.is_empty() => RegistryV2Target::Blob {
            repository_name: decoded(),
            digest: ::smithy_server_runtime::percent_decode(digest),
        },
        // The tag listing is the one endpoint the `tags` segment carries.
        ("tags", ["list"]) if addressed => RegistryV2Target::Tags {
            repository_name: decoded(),
        },
        // An endpoint of this API this registry does not serve, and a served one addressed
        // by a path that names no repository or no reference.
        _ => RegistryV2Target::Unserved,
    })
}

/// WHICH registry a `/v2` request addresses and WHICH repository of it, read off the name the
/// path carried and the Region the address it arrived at named.
///
/// A published `Repository$repositoryUri` is an address this emulator answers a registry at
/// followed by that registry's own labels and the repository's name
/// (`crate::state::registry_namespace`), because no address of this emulator can carry those
/// labels — so a client that composed its reference on the value it was handed asks for a path
/// whose FIRST segment names the registry. Where it does, that is the registry the request
/// addresses and the rest of the path is the repository
/// (`crate::state::registry_qualified_path`); the labels have to name this emulator's own
/// account, since a path naming another account's registry names no repository here. Every
/// other path is a repository name of its own — "can be specified with namespace levels" — in
/// the registry the ADDRESS the request arrived at names, which is what a client dialling the
/// address alone addresses.
fn addressed_repository(region: String, repository_name: &str) -> (String, String) {
    match crate::state::registry_qualified_path(repository_name) {
        Some((namespace, repository)) if namespace.registry_id == crate::state::registry_id() => {
            (namespace.region.to_ascii_lowercase(), repository.to_string())
        }
        _ => (region, repository_name.to_string()),
    }
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Serve one request to this registry's Docker Registry v2 endpoint.
    ///
    /// The order is the registry API's own: the method, then the credential — a client that
    /// presents none is challenged before anything about the repository is read, so a
    /// refused request learns nothing about what this registry holds — and only then the
    /// content the path addresses.
    pub(super) fn serve_registry_v2(
        &self,
        req: &RtRequest,
        target: &RegistryV2Target,
    ) -> RtResponse {
        // The registry API names an operation by METHOD AND PATH together, so what a
        // method means is decided per endpoint: the reads carry `GET` and `HEAD`, a session
        // is opened by `POST` and appended to and closed by `PATCH` and `PUT`. A method the
        // addressed endpoint does not serve is a registry operation this registry does not
        // support, and the refusal states the methods that endpoint does serve.
        let served_methods = served_methods(target);
        if !served_methods
            .split(METHOD_SEPARATOR)
            .any(|served| served == req.method())
        {
            // An upload SESSION serves the two requests that carry a push on: appending the
            // blob's next bytes and closing it. Nothing else is registered at that address —
            // upload STATUS (a `GET` of the session) and upload CANCELLATION (a `DELETE` of
            // it) are endpoints the registry API defines and ECR does not implement — so such
            // a request finds no route rather than a method the session declines, and the
            // session is left exactly as it stood with its bytes becoming no blob of the
            // repository.
            if matches!(target, RegistryV2Target::BlobUploadSession { .. }) {
                return not_found();
            }
            return registry_unsupported(served_methods);
        }
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return registry_error(500, "UNKNOWN", "the ecr repository store is unavailable");
        };
        let now = ::std::time::SystemTime::now();
        // Which registry the client addressed, read off the address it DIALLED: the registry
        // whose own socket answers there (`crate::state::registry_socket`, the address every
        // repository of that registry is published at), or the Region a registry host AWS
        // publishes names. For an address serving no one registry — this emulator's own front
        // door — it is the Region the credential presented was issued for, since a `docker
        // login` credential is obtained per registry.
        let addressed = request_authority(req).to_string();
        let dialled = crate::state::dialled_registry_region(&addressed);

        // The credential this registry minted, or the refusal a client that presents
        // something else earns. The expiries the clock has already made due are written
        // down after the presented credential has been read against them: they fall due
        // whether or not anybody presents a credential, so materialising them changes
        // nothing a later caller sees.
        let password = match presented_credential(req) {
            PresentedCredential::Password(password) => password,
            // A request presenting nothing and one presenting a password under a user name
            // this registry issues no token for are both refused the credential they have
            // to come back with: neither carries a `docker login` credential of this
            // registry's at all.
            PresentedCredential::Absent | PresentedCredential::ForeignUser => {
                return unauthorized(req)
            }
            PresentedCredential::Malformed => return malformed_credential(),
        };
        let (principal, region) = {
            let mut store = state.lock();
            let dialled = dialled.or_else(|| store.region_served_at(&addressed));
            // A credential this registry RECORDED is its own, and whether its window is
            // still open is the only question left about it; a password it has no record of
            // is no credential of this registry's at all, which is a different answer.
            let recorded = store.recorded_registry_credential(&password).map(|held| {
                (
                    held.principal_arn.clone(),
                    held.entity_arn.clone(),
                    held.region.clone(),
                    held.has_expired(now),
                )
            });
            store.reclaim_expired_registry_credentials(now);
            match recorded {
                Some((principal, entity, issued_for, false)) => (
                    CredentialPrincipal {
                        arn: principal,
                        entity_arn: entity,
                    },
                    dialled.unwrap_or(issued_for),
                ),
                // Its window has closed, so the client fetches another one.
                Some((_principal, _entity, _issued_for, true)) => return unauthorized(req),
                // No credential of this registry's.
                None => return malformed_credential(),
            }
        };

        // WHETHER the request is served at all is the addressed repository's own question:
        // every route beneath a repository name is served by an operation of this service
        // over the same state ([`authorized_action`]), so a policy the repository shares
        // itself with that explicitly DENIES this principal that operation refuses the
        // request here exactly as it does through the API
        // (`crate::state::registry_pull::denied_on_repository_by_its_policy`) — a registry
        // endpoint that served what the repository's policy denies would be a way around
        // that policy. Decided before this store is locked, because the decision reads the
        // policy the repository shares itself with.
        if let (Some(action), Some(path_name)) = (
            authorized_action(target, req.method()),
            addressed_repository_name(target),
        ) {
            let (region, name) = addressed_repository(region.clone(), path_name);
            if let Some(denied) = crate::state::registry_pull::denied_on_repository_by_its_policy(
                &*self.engine,
                &region,
                &name,
                &principal.pulling(),
                action,
            ) {
                return registry_error(403, "DENIED", &denied);
            }
        }

        match target {
            RegistryV2Target::Version => version_check(),
            RegistryV2Target::Manifest {
                repository_name,
                reference,
            } => {
                let (region, name) = addressed_repository(region, repository_name);
                let addressed = AddressedRepository {
                    region: &region,
                    name: &name,
                };
                // A `PUT` of a manifest is the last request of a `docker push`: it is what
                // creates the image in this registry, and the reads below are what a pull
                // then answers from. A `DELETE` of the same address removes the image it
                // addresses, which is the registry API's own spelling of
                // `BatchDeleteImage`.
                if req.method() == "PUT" {
                    return manifest_push::put_manifest(
                        &self.engine,
                        &state,
                        req,
                        &addressed,
                        repository_name,
                        reference,
                        now,
                    );
                }
                if req.method() == "DELETE" {
                    return manifest_delete::delete_manifest(&state, &addressed, reference);
                }
                self.serve_manifest(&state, req, &addressed, reference, &principal, now)
            }
            RegistryV2Target::Blob {
                repository_name,
                digest,
            } => {
                let (region, name) = addressed_repository(region, repository_name);
                serve_blob(
                    &state,
                    req,
                    &AddressedRepository {
                        region: &region,
                        name: &name,
                    },
                    digest,
                    now,
                )
            }
            RegistryV2Target::Tags { repository_name } => {
                let (region, name) = addressed_repository(region, repository_name);
                serve_tags(
                    &state,
                    req,
                    &AddressedRepository {
                        region: &region,
                        name: &name,
                    },
                )
            }
            RegistryV2Target::BlobUploads { repository_name } => {
                let (region, name) = addressed_repository(region, repository_name);
                blob_push::open_upload_session(
                    &*self.engine,
                    &state,
                    req,
                    &AddressedRepository {
                        region: &region,
                        name: &name,
                    },
                    repository_name,
                )
            }
            RegistryV2Target::BlobUploadSession {
                repository_name,
                upload_id,
            } => {
                let (region, name) = addressed_repository(region, repository_name);
                let repository = AddressedRepository {
                    region: &region,
                    name: &name,
                };
                if req.method() == "PATCH" {
                    blob_push::append_chunk(&state, req, &repository, repository_name, upload_id)
                } else {
                    blob_push::finish_upload(
                        &*self.engine,
                        &state,
                        req,
                        &repository,
                        repository_name,
                        upload_id,
                    )
                }
            }
            RegistryV2Target::Unserved => registry_unsupported(REGISTRY_READ_METHODS),
        }
    }

    /// Serve the manifest `reference` addresses in `repository` — and, for a `GET`,
    /// cache what a pull through cache rule covers and record the pull it is.
    ///
    /// The reference is a digest when it is written as content is addressed
    /// (`<algorithm>:<hex>`) and a tag otherwise, which is how a registry reads the one
    /// path segment that carries either. The document served is the stored manifest, in a
    /// schema the request's `Accept` list admits — the same negotiation `BatchGetImage`
    /// makes for the same stored image (`crate::state::negotiated_manifest`), so the API
    /// and the registry endpoint cannot answer two different documents for one pull.
    ///
    /// WHETHER the pull is served at all is the repository's own question, decided before
    /// this is reached ([`Self::serve_registry_v2`]): a manifest read is `ecr:BatchGetImage`
    /// on that repository, so a policy that explicitly denies this principal that call
    /// refuses the pull.
    ///
    /// A `GET` of a reference under a registered pull through cache rule's prefix is the
    /// pull that CACHES the upstream image, through the one import this registry makes
    /// whichever plane the pull arrives on
    /// (`crate::state::registry_pull::import_covered_image`) — so the first `docker pull`
    /// of a cached path creates the mirrored repository here exactly as `BatchGetImage`
    /// does. A `HEAD` is a client checking whether a manifest is there and caches nothing.
    fn serve_manifest(
        &self,
        state: &::engine::ServiceState<
            crate::state::ComAmazonawsEcrAmazonec2containerregistryV20150921State,
        >,
        req: &RtRequest,
        repository: &AddressedRepository<'_>,
        reference: &str,
        principal: &CredentialPrincipal,
        now: ::std::time::SystemTime,
    ) -> RtResponse {
        let identifier = addressed_image(reference);
        let accepted = accepted_media_types(req);
        let served = {
            // ONE lock over the import and the read it is for, so the document served is the
            // one the import stored: a repository another request pushes to or deletes
            // between the two cannot make this pull answer that it found nothing it had just
            // cached.
            let mut store = state.lock();
            let held = store
                .repository(repository.region, repository.name)
                .is_ok_and(|repo| repo.lookup_image(&identifier).is_ok());
            // A `GET` of a manifest IS the pull, and the first pull of a reference a rule
            // covers is what caches the upstream image. A reference addressing a digest names
            // CONTENT an import has none to match against, so only a tag is cached; a rule
            // that covers nothing here, or one the upstream cannot be reached through, leaves
            // the refusals below to answer. The copy is cached in the registry this pull
            // addresses, which is the Region the endpoint dialled names.
            if !held && req.method() == "GET" {
                crate::state::registry_pull::import_covered_image(
                    &mut store,
                    repository.region,
                    repository.name,
                    identifier.image_tag.as_deref(),
                    now,
                );
            }
            let Ok(repo) = store.repository(repository.region, repository.name) else {
                return name_unknown(repository.name);
            };
            let Ok(image) = repo.lookup_image(&identifier) else {
                return registry_error(404, "MANIFEST_UNKNOWN", MANIFEST_UNKNOWN_MESSAGE);
            };
            let (document, media_type) =
                crate::state::negotiated_manifest(image, accepted.as_deref());
            // The digest of the document SERVED, which is what the content digest header
            // states: for the stored document that is the image's own digest, and for the
            // same image re-spelled in another schema it is that document's digest. The
            // image's identity in the repository is `image.digest` either way, which is
            // what the pull below is recorded against.
            let served_digest = if document == image.manifest {
                image.digest.clone()
            } else {
                crate::state::manifest_digest(&document)
            };
            (document, media_type, image.digest.clone(), served_digest)
        };
        let (document, media_type, image_digest, served_digest) = served;

        // A `GET` of a manifest IS the pull: it is what hands a client the document the
        // rest of the image is fetched from, so it is what ECR records a pull time and a
        // pull count for. A `HEAD` reports on the manifest without transferring it.
        if req.method() == "GET" {
            state.lock().record_image_pull(
                repository.region,
                repository.name,
                &image_digest,
                &principal.named_by(),
                now,
            );
            // Published with no store lock held, into the CloudWatch store rather than
            // this one.
            crate::state::pull_metrics::count_repository_pull(&*self.engine, repository.name);
        }

        let content_type = media_type
            .as_deref()
            .map_or(REGISTRY_JSON_CONTENT_TYPE, honoured_media_type);
        content_response(
            document.as_bytes(),
            content_type,
            &served_digest,
            req.method() == "GET",
        )
    }
}

/// The principal a presented registry credential speaks for.
///
/// Both spellings, because a pull is decided and recorded for the one principal under both:
/// what AWS REPORTS for a call (the session, for a credential a role assumed) and the IAM
/// ENTITY whose documents and exclusions are in force on it
/// (`crate::state::RegistryCredential`).
struct CredentialPrincipal {
    /// What a refusal names, as `sts:GetCallerIdentity` spells it.
    arn: String,
    /// The IAM entity behind it.
    entity_arn: String,
}

impl CredentialPrincipal {
    /// This principal as the pull gate takes one: the entity whose documents decide the
    /// pull, and the session a refusal names where the two differ.
    fn pulling(&self) -> crate::state::registry_pull::PullPrincipal<'_> {
        crate::state::registry_pull::PullPrincipal {
            role_arn: &self.entity_arn,
            session_arn: (self.arn != self.entity_arn).then_some(self.arn.as_str()),
        }
    }

    /// Every spelling this principal is named by, for a list keyed by principal.
    fn named_by(&self) -> Vec<&str> {
        let mut names = vec![self.arn.as_str()];
        if self.entity_arn != self.arn {
            names.push(self.entity_arn.as_str());
        }
        names
    }
}

/// The repository a registry request addresses: the name its path names, in the registry of
/// the Region the request resolved to (the endpoint it dialled, else the Region the
/// credential it presents was issued for).
struct AddressedRepository<'a> {
    /// The Region of the registry holding it.
    region: &'a str,
    /// The repository's name, as the path spells it.
    name: &'a str,
}

/// Serve the blob `digest` addresses in `repository`.
///
/// A blob is in a repository because a layer upload against it was COMPLETED, which is the
/// record this reads (`crate::state::Repo::layer_blobs`) and the same record the layer
/// download plane serves the bytes from.
///
/// A `GET` is answered the way ECR answers one: a `307` naming the address the bytes are
/// fetched FROM, which is the pre-signed download URL this registry mints for exactly that
/// layer (`GetDownloadUrlForLayer`'s `downloadUrl`, the API spelling of the same answer) —
/// so the bytes come off the download plane rather than off the registry host, and both
/// planes hand out one capability per fetch. A `HEAD` is a client asking whether the blob
/// is there — containerd's existence probe — and is answered where it stands, with the
/// length and the digest of what a fetch would bring back.
fn serve_blob(
    state: &::engine::ServiceState<
        crate::state::ComAmazonawsEcrAmazonec2containerregistryV20150921State,
    >,
    req: &RtRequest,
    repository: &AddressedRepository<'_>,
    digest: &str,
    now: ::std::time::SystemTime,
) -> RtResponse {
    let mut store = state.lock();
    let Ok(repo) = store.repository(repository.region, repository.name) else {
        return name_unknown(repository.name);
    };
    // A digest this repository holds no blob under addresses no content here, whether it
    // is a digest of another repository's layer or not a content digest at all.
    let held = repo
        .layer_blobs
        .get(digest)
        .map(|blob| (blob.digest.clone(), blob.content.len()));
    let Some((held_digest, held_length)) = held else {
        return registry_error(
            404,
            BLOB_ABSENT_CODE,
            blob_push::BLOB_UPLOAD_UNKNOWN_MESSAGE,
        );
    };
    // What the blob IS, is stated by the descriptor of the manifest that references it
    // rather than read off its bytes (`crate::state::Repo::layer_media_type`); a blob no
    // stored manifest references is the opaque content a registry takes it for.
    let media_type = repo
        .layer_media_type(digest)
        .unwrap_or_else(|| BLOB_CONTENT_TYPE.to_string());
    if req.method() != "GET" {
        return blob_probe(&held_digest, &media_type, held_length);
    }
    // The capability the redirect leads to: one grant per fetch, exactly as the control
    // plane's own `GetDownloadUrlForLayer` mints one per call, signed over the endpoint
    // this request reached so the holder can follow it back here.
    let Some((token, grant)) =
        store.issue_layer_download_grant(repository.region, repository.name, &held_digest, now)
    else {
        return registry_error(429, "TOOMANYREQUESTS", TOO_MANY_REQUESTS_MESSAGE);
    };
    let download = crate::state::layer_download_url(
        crate::state::honoured_endpoint_host(request_authority(req)),
        repository.region,
        &token,
        &grant,
    );
    drop(store);
    blob_redirect(&download, &held_digest, &media_type)
}

/// What a `HEAD` of a blob reports: that the registry holds it, under the media type the
/// manifests referencing it state and with the length of the bytes a `GET` of the same
/// address would lead to.
fn blob_probe(digest: &str, media_type: &str, length: usize) -> RtResponse {
    let mut response = RtResponse::new(status(200), SdkBody::empty());
    registry_headers(&mut response);
    set_header(&mut response, "content-type", media_type.to_string());
    set_header(&mut response, "content-length", length.to_string());
    set_header(&mut response, CONTENT_DIGEST_HEADER, digest.to_string());
    response
}

/// The redirect a blob `GET` is answered with: the address the bytes are fetched from, the
/// digest of the content it leads to and the media type that content is.
fn blob_redirect(download: &str, digest: &str, media_type: &str) -> RtResponse {
    let mut response = empty_registry_response(307);
    set_header(&mut response, "location", download.to_string());
    set_header(&mut response, CONTENT_DIGEST_HEADER, digest.to_string());
    set_header(&mut response, "content-type", media_type.to_string());
    response
}

/// Serve the tag listing of `repository`.
///
/// `GET /v2/<name>/tags/list` answers `{"name":…,"tags":[…]}` — the repository the request
/// named and every tag it holds, which is the one tag index `ListImages` and
/// `DescribeImages` report from, so the registry endpoint and the API cannot enumerate two
/// different repositories. The tags are in lexical order, as that API states a listing in,
/// which is the order the index itself holds them in.
///
/// The listing is PAGINATED the way the distribution API paginates one: `n` is the most
/// entries a page carries and `last` the tag the page carries on AFTER, so a client walks a
/// repository of any size one page at a time, and a page that does not exhaust the index
/// names the next one in `Link` (`rel="next"`, the relation that API states a continuation
/// under). A request naming no `n` is answered the whole index, which is what a client that
/// asks for no page wants.
///
/// A pure READ: following the same address twice answers the same listing and changes
/// nothing a later caller sees.
fn serve_tags(
    state: &::engine::ServiceState<
        crate::state::ComAmazonawsEcrAmazonec2containerregistryV20150921State,
    >,
    req: &RtRequest,
    repository: &AddressedRepository<'_>,
) -> RtResponse {
    let page = requested_page(req);
    let store = state.lock();
    let Ok(repo) = store.repository(repository.region, repository.name) else {
        return name_unknown(repository.name);
    };
    // The index is ordered, so the page a request asks for is the run of tags after the one
    // it carried on from, cut to the size it asked for.
    let after = page.last.clone().unwrap_or_default();
    let following: Vec<&str> = repo
        .tag_index
        .keys()
        .map(String::as_str)
        .filter(|tag| page.last.is_none() || *tag > after.as_str())
        .collect();
    let size = page.size.unwrap_or(following.len());
    let tags = &following[..size.min(following.len())];
    let listing = ::serde_json::json!({ "name": repository.name, "tags": tags }).to_string();
    // The page the client walks on to, which exists only where this one left tags behind it.
    let next = tags
        .last()
        .filter(|_| following.len() > tags.len())
        .map(|last| next_page_link(req, repository.name, size, last));
    drop(store);
    let mut response = content_listing(listing.as_bytes(), req.method() == "GET");
    if let Some(next) = next {
        set_header(&mut response, "link", next);
    }
    response
}

/// The page of a listing a request asks for.
struct RequestedPage {
    /// `n`, the most entries the page may carry; `None` for a request that asks for the
    /// whole listing.
    size: Option<usize>,
    /// `last`, the entry the page carries on after; `None` for the first page.
    last: Option<String>,
}

/// The page `req` asks for, read off the query parameters the distribution API paginates a
/// listing with.
///
/// Both values are a CALLER's: a size that is not a count this registry pages by is no
/// request for a page at all, and it is capped at the entries one repository holds
/// (`crate::state::MAX_TAGS_PER_REPOSITORY`), so one request cannot ask this registry to
/// render more than it could ever hold.
fn requested_page(req: &RtRequest) -> RequestedPage {
    let query = ::service_common::request_query(req.uri());
    let stated = |name: &str| {
        query.and_then(|query| ::service_common::bound_query_parameter(query, name))
    };
    RequestedPage {
        size: stated("n")
            .and_then(|size| size.parse::<usize>().ok())
            .map(|size| size.min(crate::state::MAX_TAGS_PER_REPOSITORY)),
        last: stated("last").filter(|last| !last.is_empty()),
    }
}

/// The `Link` header a page that left entries behind it names the next one in: the same
/// listing address, asked for with the size this page was and carrying on after the last
/// entry it served.
///
/// The continuation is the TAG itself, which is written in the tag grammar a reference
/// carries (letters, digits and `_.-`) and so needs no escaping to travel in a query; a
/// value the HTTP layer will not take leaves the header off the response altogether
/// ([`set_header`]) rather than announcing a page a client cannot follow.
fn next_page_link(req: &RtRequest, repository_name: &str, size: usize, last: &str) -> String {
    format!(
        "<{}>; rel=\"next\"",
        registry_url(
            req,
            &format!("{REGISTRY_V2_PATH_PREFIX}/{repository_name}/tags/list?n={size}&last={last}")
        )
    )
}

/// One served registry listing: its bytes under the API's own document type, and its length.
/// `with_body` is false for a `HEAD`, which reports what a `GET` would answer without
/// transferring it.
fn content_listing(listing: &[u8], with_body: bool) -> RtResponse {
    let body = if with_body {
        SdkBody::from(listing.to_vec())
    } else {
        SdkBody::empty()
    };
    let mut response = RtResponse::new(status(200), body);
    registry_headers(&mut response);
    set_header(&mut response, "content-type", REGISTRY_JSON_CONTENT_TYPE);
    set_header(&mut response, "content-length", listing.len().to_string());
    response
}

/// `media_type` when it is one this plane may state in a `Content-Type`, and the generic
/// registry JSON type when it is not.
///
/// The value reaches here from a PUSHED manifest — `PutImage` records the media type the
/// caller named, else the one the caller's own document states — so it is checked before it
/// travels into a response header: a media type is a short run of visible ASCII
/// ([`MAX_MEDIA_TYPE_LENGTH`]), and a value carrying anything else is not one, never mind
/// one a header may carry. Checked here rather than at the push, because what the registry
/// RECORDS is what the caller stated and what an API read reports is that record; it is
/// only this plane that states it as a header.
fn honoured_media_type(media_type: &str) -> &str {
    let is_media_type = !media_type.is_empty()
        && media_type.len() <= MAX_MEDIA_TYPE_LENGTH
        && media_type
            .chars()
            .all(|character| character.is_ascii_graphic());
    if is_media_type {
        media_type
    } else {
        REGISTRY_JSON_CONTENT_TYPE
    }
}

/// The image one manifest path segment addresses: a digest when the segment is written the
/// way content is addressed, and a tag otherwise.
fn addressed_image(reference: &str) -> crate::ops::types::ImageIdentifier {
    if crate::state::is_layer_digest(reference) {
        return crate::ops::types::ImageIdentifier {
            image_digest: Some(reference.to_string()),
            image_tag: None,
        };
    }
    crate::ops::types::ImageIdentifier {
        image_digest: None,
        image_tag: Some(reference.to_string()),
    }
}

/// The manifest schemas a request's `Accept` headers admit, as the negotiation this
/// service already makes for a stored image takes them
/// (`crate::state::negotiated_manifest`), or `None` for a request that admits whatever the
/// registry holds.
///
/// A client may send the list as one header or as several, and each entry may carry media
/// type parameters (`;q=0.9`) which name no schema. A wildcard admits every schema, so a
/// list carrying one is the same as naming none.
fn accepted_media_types(req: &RtRequest) -> Option<Vec<String>> {
    let mut accepted: Vec<String> = Vec::new();
    for header in req.headers().get_all("accept") {
        for entry in header.split(',') {
            let media_type = entry.split(';').next().unwrap_or(entry).trim();
            if media_type.is_empty() {
                continue;
            }
            if media_type == "*/*" {
                return None;
            }
            if accepted.len() >= MAX_ACCEPTED_MEDIA_TYPES {
                break;
            }
            accepted.push(media_type.to_string());
        }
    }
    (!accepted.is_empty()).then_some(accepted)
}

/// What the `Authorization` header of a registry request carries.
enum PresentedCredential {
    /// The `docker login` password the request presents, under the user name ECR issues the
    /// authorization token for.
    Password(String),
    /// No credential of this plane's scheme at all — no header, or one in another scheme.
    Absent,
    /// A credential pairing a password with a user name this registry does not issue one for:
    /// whatever the password is, the pair is not a credential of this registry's.
    ForeignUser,
    /// A Basic credential this plane cannot read a `user:password` pair out of: the token
    /// is CORRUPT rather than merely unaccepted.
    Malformed,
}

/// The `docker login` password a request presents, or why it presents none.
///
/// The header is `Basic <base64 of user:password>`, which is the authorization token ECR
/// issues read back: the token IS that base64 (`AuthorizationData$authorizationToken`), so
/// a client that sends the token verbatim and one that decodes it for `docker login` send
/// the same header.
///
/// BOTH halves are checked. The user name has to be the one this registry issues a token under
/// ([`crate::ops::get_authorization_token::AUTHORIZATION_TOKEN_USER`], the `docker login
/// --username AWS` ECR documents), and the password has to be a secret this registry minted
/// (checked where the request is served, against the issues it recorded) — so a credential that
/// pairs a password of this registry's with any other user name authorises nothing: it is not
/// the pair the token decodes to, and honouring it would let a credential reach this registry
/// under a principal it was never issued for.
///
/// A header this plane cannot read a pair out of is told from one that carries no
/// credential at all, because the two are not the same refusal: a token whose payload does
/// not decode is a request to correct, while a request presenting nothing is one to
/// authenticate ([`PresentedCredential`]).
///
/// The decode is bounded ([`MAX_CREDENTIAL_HEADER_BYTES`]) and total: a header longer than
/// any credential this registry mints is read no further.
fn presented_credential(req: &RtRequest) -> PresentedCredential {
    let Some(presented) = req.headers().get(::http::header::AUTHORIZATION.as_str()) else {
        return PresentedCredential::Absent;
    };
    if presented.len() > MAX_CREDENTIAL_HEADER_BYTES {
        return PresentedCredential::Malformed;
    }
    let Some((scheme, credential)) = presented.split_once(' ') else {
        return PresentedCredential::Absent;
    };
    if !scheme.eq_ignore_ascii_case(BASIC_SCHEME) {
        return PresentedCredential::Absent;
    }
    let Ok(decoded) = ::aws_smithy_types::base64::decode(credential.trim()) else {
        return PresentedCredential::Malformed;
    };
    let Ok(pair) = String::from_utf8(decoded) else {
        return PresentedCredential::Malformed;
    };
    match pair.split_once(':') {
        Some((user, _password))
            if user != crate::ops::get_authorization_token::AUTHORIZATION_TOKEN_USER =>
        {
            PresentedCredential::ForeignUser
        }
        Some((_user, password)) if !password.is_empty() => {
            PresentedCredential::Password(password.to_string())
        }
        _ => PresentedCredential::Malformed,
    }
}

/// The version check `/v2/` answers: a 200 whose body is the empty JSON document, which is
/// how a client that has presented a credential learns the endpoint speaks this API.
fn version_check() -> RtResponse {
    let body = "{}";
    let mut response = RtResponse::new(status(200), SdkBody::from(body));
    registry_headers(&mut response);
    response
        .headers_mut()
        .insert("content-type", REGISTRY_JSON_CONTENT_TYPE);
    response
        .headers_mut()
        .insert("content-length", body.len().to_string());
    response
}

/// One served piece of registry content: its bytes under `content_type`, its own content
/// digest, and its length.
///
/// `with_body` is false for a `HEAD`, which reports what a `GET` of the same address would
/// answer — the same headers, including the length of the content — without transferring
/// it.
fn content_response(
    content: &[u8],
    content_type: &str,
    digest: &str,
    with_body: bool,
) -> RtResponse {
    let body = if with_body {
        SdkBody::from(content.to_vec())
    } else {
        SdkBody::empty()
    };
    let mut response = RtResponse::new(status(200), body);
    registry_headers(&mut response);
    response
        .headers_mut()
        .insert("content-type", content_type.to_string());
    response
        .headers_mut()
        .insert("content-length", content.len().to_string());
    response
        .headers_mut()
        .insert(CONTENT_DIGEST_HEADER, digest.to_string());
    response
}

/// The body of a refusal that found no blob under the digest.
///
/// RECORDED: a blob address this registry holds nothing at is refused as an upload it holds
/// nothing for — `BLOB_UPLOAD_UNKNOWN` rather than the distribution spec's `BLOB_UNKNOWN` —
/// which a client reads as "nothing of this content is here, pushed or in flight". The
/// sentence is the one the push half of this plane states for the same fact
/// ([`blob_push::BLOB_UPLOAD_UNKNOWN_MESSAGE`]).
const BLOB_ABSENT_CODE: &str = "BLOB_UPLOAD_UNKNOWN";

/// The body of a refusal that found no manifest for the reference, as ECR words one: a
/// reference the repository answers to no image with names no image of this registry.
const MANIFEST_UNKNOWN_MESSAGE: &str = "Requested image not found";

/// The refusal a request naming a repository this registry does not hold is answered with:
/// the registry API's own code for it, carrying the sentence ECR states for a repository
/// that is not in a registry (`crate::state::repository_not_found_message`, the one wording
/// of that fact in this service) — so a client refused on this plane and one refused through
/// the API are told the same thing about the same repository.
fn name_unknown(repository_name: &str) -> RtResponse {
    registry_error(
        404,
        "NAME_UNKNOWN",
        &crate::state::repository_not_found_message(repository_name),
    )
}

/// The body of a refusal to a registry operation this registry does not serve.
const UNSUPPORTED_MESSAGE: &str = "the operation is unsupported";

/// The body a refusal of a request presenting NO credential carries, as ECR words one.
///
/// RECORDED: an unauthenticated `/v2` request is answered this sentence rather than the
/// registry API's error document.
const NOT_AUTHORIZED_BODY: &str = "Not Authorized\n";

/// The body an address this registry registers no route for answers with, as ECR words one.
const NOT_FOUND_BODY: &str = "404 page not found\n";

/// The media type those bodies are documents of.
const NOT_AUTHORIZED_CONTENT_TYPE: &str = "text/plain; charset=utf-8";

/// The message a refusal of a credential this registry cannot read as one of its own
/// carries.
///
/// RECORDED: a well-formed Basic credential carrying a password this registry never minted
/// is refused with exactly this sentence — fixed text with no variable parts — which is
/// DISTINCT from the body of the no-credential refusal ([`NOT_AUTHORIZED_BODY`]): a client
/// is told the token it presented is not one that authorises it, which is the signal to
/// fetch another through `GetAuthorizationToken` rather than to configure a credential. This
/// registry says only that much, never what is wrong with the token.
const DENIED_MESSAGE: &str = "Your Authorization Token is invalid.";

/// The challenge a request presenting no credential this registry honours is refused with: a
/// `401` naming the scheme and the realm a client fetches a credential from, which is how
/// `docker login` discovers where to authenticate.
fn unauthorized(req: &RtRequest) -> RtResponse {
    let mut response = not_authorized();
    // The realm is the registry endpoint this request reached, because this emulator is
    // what serves it: a client that follows the challenge has to reach the registry it was
    // challenged by. The value is a CALLER's, so only an endpoint this registry may
    // announce itself at survives the one filter every announced address goes through
    // (`crate::state::honoured_endpoint_host`).
    let challenge = format!(
        "Basic realm=\"https://{}/\",service=\"{CHALLENGE_SERVICE}\"",
        crate::state::honoured_endpoint_host(request_authority(req))
    );
    response
        .headers_mut()
        .insert(::http::header::WWW_AUTHENTICATE.as_str(), challenge);
    response
}

/// The refusal of a request whose credential is CORRUPT rather than unaccepted: a token this
/// registry cannot read, or one carrying a password it never minted.
///
/// A `400`, and no challenge: there is nothing to authenticate with that a fresh credential
/// would fix until the one presented is corrected, so a client is told to correct it rather
/// than sent round the refresh loop a `401` starts. The refusal is stated in the registry
/// API's own error document, because the request DID present a credential for this registry
/// to answer about.
fn malformed_credential() -> RtResponse {
    registry_error(400, "DENIED", DENIED_MESSAGE)
}

/// The document ECR refuses a request presenting no credential at all with.
fn not_authorized() -> RtResponse {
    plain_refusal(401, NOT_AUTHORIZED_BODY)
}

/// The answer an address beneath `/v2` that this registry registers NO route for gives.
///
/// RECORDED: a `DELETE` of an upload session — upload cancellation, which ECR does not serve
/// — is answered `404` with a plain-text body rather than with the registry API's error
/// document, which is what tells a client that a route the API defines is one this registry
/// never registered rather than a request it modelled and rejected. The sentence is the one
/// an HTTP server's own default handler writes for a path nothing is registered at.
fn not_found() -> RtResponse {
    plain_refusal(404, NOT_FOUND_BODY)
}

/// One plain-text answer of this plane: its sentence, its length and the registry API
/// version header every answer states.
fn plain_refusal(status_code: u16, body: &'static str) -> RtResponse {
    let mut response = RtResponse::new(status(status_code), SdkBody::from(body));
    registry_headers(&mut response);
    set_header(&mut response, "content-type", NOT_AUTHORIZED_CONTENT_TYPE);
    set_header(&mut response, "content-length", body.len().to_string());
    response
}

/// The refusal a registry operation this registry does not serve is answered with. RFC 9110
/// requires a `405` to state which methods the target does support, so the refusal names
/// them in `Allow` as well — the methods of the endpoint that was addressed
/// ([`served_methods`]).
fn registry_unsupported(allowed_methods: &'static str) -> RtResponse {
    let mut response = registry_error(405, "UNSUPPORTED", UNSUPPORTED_MESSAGE);
    response
        .headers_mut()
        .insert(::http::header::ALLOW.as_str(), allowed_methods);
    response
}

/// One refusal of the registry API, in that API's own envelope.
fn registry_error(status_code: u16, code: &str, message: &str) -> RtResponse {
    let mut response = error_document(status_code, code, message);
    registry_headers(&mut response);
    response
}

/// The `{"errors":[{"code":…,"message":…}]}` document the registry API states a refusal in.
///
/// Every code and message is a constant of this module, never built from the request, and
/// the document is rendered by the JSON serializer this crate already reads manifests with
/// rather than by string concatenation.
fn error_document(status_code: u16, code: &str, message: &str) -> RtResponse {
    let body = ::serde_json::json!({
        "errors": [{ "code": code, "message": message }]
    })
    .to_string();
    let length = body.len().to_string();
    let mut response = RtResponse::new(status(status_code), SdkBody::from(body));
    response
        .headers_mut()
        .insert("content-type", REGISTRY_JSON_CONTENT_TYPE);
    response.headers_mut().insert("content-length", length);
    response
}

/// The address a resource of this plane is published at: an absolute URL on the registry
/// authority the request reached, which is what the registry API's `Location` names — a
/// client that follows the value verbatim rather than joining it against the request's own
/// URL has to reach this registry.
///
/// The authority is a CALLER's, so it goes through the one filter every address this
/// service announces goes through (`crate::state::honoured_endpoint_host`).
fn registry_url(req: &RtRequest, path: &str) -> String {
    format!(
        "https://{}{path}",
        crate::state::honoured_endpoint_host(request_authority(req))
    )
}

/// The headers every answer of this plane carries: the registry API version a client reads
/// to discover the API, stated whether the answer is content or a refusal.
fn registry_headers(response: &mut RtResponse) {
    response
        .headers_mut()
        .insert(API_VERSION_HEADER, API_VERSION);
}

/// The body of a refusal that found this registry holding as much as it may hold at once —
/// in-flight uploads ([`crate::state::MAX_LAYER_UPLOADS`]), repositories, images or tags.
const TOO_MANY_REQUESTS_MESSAGE: &str = "too many requests";

/// One answer of this plane that carries no content: the status, the registry API version
/// header every answer states, and a length of zero.
fn empty_registry_response(status_code: u16) -> RtResponse {
    let mut response = RtResponse::new(status(status_code), SdkBody::empty());
    registry_headers(&mut response);
    set_header(&mut response, "content-length", "0");
    response
}

/// Put `value` on `response` as the header `name`.
///
/// The FALLIBLE insert, never the panicking one: a response of this plane carries values
/// built from what a request named — a repository path, a session id, a digest — and a value
/// the HTTP layer will not take is left OFF the response, so no request can turn a header
/// into an unwound task. The name is a constant of this plane.
fn set_header(response: &mut RtResponse, name: &'static str, value: impl Into<String>) {
    if response
        .headers_mut()
        .try_insert(name, value.into())
        .is_err()
    {
        ::tracing::debug!(
            header = name,
            "a registry response header was not a value the HTTP layer takes, and was left \
             off the response"
        );
    }
}

/// The refusal of a push whose body this server could not read back.
///
/// The router buffers every request before dispatch, so a body it cannot hand back is a
/// failure of this server rather than a caller's malformed push.
fn unreadable_push() -> RtResponse {
    registry_error(500, "UNKNOWN", "the pushed content could not be read")
}

/// Create the repository a push addresses from the `CREATE_ON_PUSH` repository creation
/// template covering its name, and answer the refusal the push earns instead — `None` when
/// there is none to answer, whether the repository was created or no such template covers
/// the name.
///
/// "Repositories created by Amazon ECR on your behalf" is what a creation template is for
/// (`crate::state::creation_template`), and a push to a name this registry holds no
/// repository of is one of the scenarios it names: the blob upload, the manifest that
/// completes the push and the control plane's `InitiateLayerUpload` are all that one push, so
/// they create the repository the same way and from the same template. A name no such
/// template covers stays the "no such repository" the caller is answered with afterwards.
///
/// `operation` names the leg of the push that reached here, for the audit record a creation
/// this registry makes on the account's behalf leaves.
fn created_on_push(
    store: &mut crate::state::ComAmazonawsEcrAmazonec2containerregistryV20150921State,
    repository: &AddressedRepository<'_>,
    operation: &'static str,
) -> Option<RtResponse> {
    use crate::state::creation_template::{create_from_template, TemplatedCreation, CREATE_ON_PUSH};

    match create_from_template(
        store,
        repository.region,
        repository.name,
        CREATE_ON_PUSH,
        ::std::time::SystemTime::now(),
    ) {
        TemplatedCreation::Created => {
            ::tracing::info!(
                target: "emulator::audit",
                audit = true,
                operation = operation,
                outcome = "repository created from a creation template",
                registry_id = %crate::state::registry_id(),
                region = %repository.region,
                "repository created on push"
            );
            None
        }
        // A repository this registry has no room for is no repository: the push is refused
        // for the capacity it met, which is the registry API's own answer to a push this
        // registry cannot take right now.
        TemplatedCreation::AtCapacity => Some(registry_error(
            429,
            "TOOMANYREQUESTS",
            TOO_MANY_REQUESTS_MESSAGE,
        )),
        TemplatedCreation::NotCovered => None,
    }
}

