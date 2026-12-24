// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS an ECR Public repository is published at carries this gallery's own universal
//! prefix over an address this emulator is reached at, and it is the same for every principal
//! that reads it — never one that moves with who asked.
//!
//! The rule under test: `Registry$registryUri` is "The URI of a public registry. The URI contains
//! a universal prefix and the registry alias" and `Repository$repositoryUri` is "The URI for the
//! repository. You can use this URI for container image `push` and `pull` operations"
//! (`smithy_query(query="shape", shape="Repository")`), so the value is one a client READS FOR
//! ITS LABELS and DIALS: it leads with the fixed `public`.`ecr` labels over the zone and port of
//! an address this process answers that registry API at, followed by the
//! registry's alias and the repository's own name. Which PRINCIPAL asked reaches
//! none of it, and neither does the Region its credential scope names, nor the owning account,
//! which is published in `registryId` instead.
//!
//! Only a cross-service suite can read that part: who a request speaks for lives in
//! IAM's access-key registry and is published by `sts:GetCallerIdentity`, while `ecr-public`
//! composes the address — so an emulator that published a per-caller address would still pass
//! each crate's own tests. A client that creates a repository under one IAM user and hands the
//! URI to a build or a deploy running as ANOTHER is reading all three at once: if the two are
//! published different addresses, the second pushes to, or pulls from, something the first
//! never created.
//!
//! The rows vary what the rule generalises over: the PRINCIPAL (an IAM user allowed to create
//! repositories, a second IAM user allowed only to read them, and the account's own ambient
//! credential), the ENDPOINT each one claims to have addressed (the host an SDK client sends,
//! a loopback socket, a bracketed IPv6 literal, the public-registry authority AWS's own gallery
//! is served at, and no endpoint at all), the OPERATION publishing the URI (the create, the
//! filtered read, the unfiltered page), and the repository-name forms the modelled
//! `RepositoryName` pattern admits. Every principal — and every endpoint claim — is published
//! ONE value: that is this suite's own ground.
//!
//! Which address this process publishes, for each address it can be served at,
//! has its home in the ecr-public crate's own `published_gallery_address` suite, which stands up
//! one emulator per address form. It is read here only as the precondition this suite rests on.
//!
//! The second test reads the same rule as a SHAPE rather than as one authority literal, along
//! the path an identity-based policy takes a repository through: a principal that may only read
//! is refused the create, the same inline policy is widened with the missing `Allow`, and the
//! repository the identical call then makes is read back — by that principal, by the account's
//! own credential, through the named read, the unfiltered page and the delete that echoes the
//! record last. Every one of those answers has to carry an authority that is the universal prefix
//! over a domain this emulator answers on — a name the machine's own resolver answers with the
//! interface the core binds its listeners on — with no account id,
//! no `dkr` label and no Region label, followed by the registry's alias and the repository's own
//! name — and
//! `registryUri + "/" + repositoryName == repositoryUri` with `DescribeRegistries`. Asserting
//! the shape, rather than the one authority this suite's emulator is served at, is what makes
//! the test say "an address a client of this process can reach" rather than "the string this
//! build happens to compose".

use std::net::ToSocketAddrs;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{API_REGION, ARN_NAMESPACE};

// The awsQuery form encoder and the element readers this test crate already owns.
use crate::query_wire::{element, form_encode, opt_element};

/// The `X-Amz-Target` prefix of this service's awsJson1_1 wire, from the ecr-public crate's
/// `OPERATIONS.md` wire-protocol section.
const TARGET_PREFIX: &str = "SpencerFrontendService";

/// The access key id the administrative calls present. Neither STS nor IAM holds a record of
/// it, so it resolves to the account's own ambient identity — the position AWS account root
/// credentials are in, which carries no IAM policy and is not refused.
const ADMIN_KEY: &str = "AKIDECRPUBLICGALLERYADMIN";

/// The authority AWS serves its public gallery at — a host this emulator neither is nor answers
/// for, asserted absent from every published value.
const AWS_GALLERY_HOST: &str = "public.ecr.aws";

/// The two fixed labels an ECR Public registry authority LEADS with, as `Registry$registryUri`'s
/// "universal prefix" spells them: what a client reads to tell a public registry's URI from a
/// private `<account>.dkr.ecr.<region>` one.
const GALLERY_PREFIX_LABELS: [&str; 2] = ["public", "ecr"];

/// A label that belongs to the PRIVATE registry's authority and so to no public one.
const PRIVATE_REGISTRY_LABEL: &str = "dkr";

/// The status and wire error code an authorization refusal carries: the AWS "Common Errors"
/// table's `AccessDeniedException`, which the ecr-public model does not declare because the
/// decision is taken before the operation runs.
const ACCESS_DENIED: (u16, &str) = (400, "AccessDeniedException");

/// The status and wire error code a read of a repository this registry does not hold carries.
const REPOSITORY_NOT_FOUND: (u16, &str) = (400, "RepositoryNotFoundException");

/// The address this suite's emulator is served at.
const SERVED_URL_BASE: &str = "https://127.0.0.1:9297";

/// The `host[:port]` half of [`SERVED_URL_BASE`]: the socket every control-plane call below is
/// answered at, and the `Host` a caller that dialled it states.
const SERVED_ENDPOINT: &str = "127.0.0.1:9297";

/// The authority every URI this suite's emulator publishes leads with is not a constant: it is
/// the `host:port` of the socket the gallery's registry API is served on, which the CORE assigns
/// and which the suite reads back from the store ([`Emulator::published_gallery_authority`]).
/// [`SERVED_ENDPOINT`] is what a caller DIALS, which is a different address.
const _PUBLISHED_AUTHORITY_IS_READ_FROM_THE_STORE: () = ();

/// The grants the creating principal carries: it may create a repository and read one back.
const AUTHOR_GRANTS: &[&str] = &[
    "ecr-public:CreateRepository",
    "ecr-public:DescribeRepositories",
];

/// The grants the reading principal carries: it may only read, so the address it is published
/// cannot have come from a write of its own.
const READER_GRANTS: &[&str] = &["ecr-public:DescribeRepositories"];

/// The repository names the table creates, spanning the forms the modelled `RepositoryName`
/// pattern `^(?:[a-z0-9]+(?:[._-][a-z0-9]+)*/)*[a-z0-9]+(?:[._-][a-z0-9]+)*$` (length 2..205)
/// admits: a name at the shortest the bound allows, a flat one, one carrying each separator,
/// and a namespaced one whose own slash a reader must not mistake for the registry's.
/// Source: the model, via `smithy_query(query="shape", shape="RepositoryName")`.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "nginx", "team.app_v1-2", "project-a/nginx-web-app"];

/// One endpoint a caller CLAIMS it reached this emulator at — the `Host` field, which is
/// where a client writes the address it dialled, or nothing at all — and the authority every
/// URI published to such a call is built on.
struct Addressed {
    case: &'static str,
    host: Option<String>,
    /// The authority published to such a call: the SAME one for every row — the address this
    /// emulator serves the gallery's registry API on — since the address a registry publishes is
    /// a property of where that plane is served, not of what a caller claims.
    published: String,
}

/// The endpoints the readers claim, spanning the forms a client reaches this emulator by.
/// Whatever the claim, every PRINCIPAL reading at one of these rows is published that row's one
/// address: who asked reaches none of it.
fn addressed(published: &str) -> Vec<Addressed> {
    vec![
        Addressed {
            case: "the endpoint host an SDK client sends",
            host: Some(sdk_endpoint_host()),
            published: published.to_string(),
        },
        Addressed {
            case: "a loopback socket a client dialled directly",
            host: Some(SERVED_ENDPOINT.to_string()),
            published: published.to_string(),
        },
        Addressed {
            case: "a bracketed IPv6 loopback literal on a port nothing here bound",
            host: Some("[::1]:38001".to_string()),
            published: published.to_string(),
        },
        Addressed {
            // The authority AWS serves its own gallery at, which a client holding a reference
            // written by hand states: a host this emulator answers nothing at, and a claim
            // either way.
            case: "the public-registry authority AWS serves its gallery at",
            host: Some(AWS_GALLERY_HOST.to_string()),
            published: published.to_string(),
        },
        Addressed {
            case: "no endpoint on the request at all",
            host: None,
            published: published.to_string(),
        },
    ]
}

/// The host an SDK client addresses this service at: the API endpoint, which is a different
/// name from the registry authority a repository is published at.
fn sdk_endpoint_host() -> String {
    format!("api.ecr-public.{API_REGION}.amazonaws.com")
}

/// One emulator: ONE engine carrying ecr-public beside IAM and STS, exactly as
/// `core/router/src/lib.rs` mounts them, so the access keys `iam:CreateAccessKey` writes are
/// the ones STS resolves and the documents `iam:PutUserPolicy` wrote are the ones ecr-public
/// reads.
struct Emulator {
    router: MultiServiceRouter,
    /// The engine the three services share, so the suite can read back the ADDRESS ecr-public
    /// publishes — the socket the core opened for the gallery's registry API, whose port the
    /// core assigns ([`Self::published_gallery_authority`]).
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    /// An emulator served at [`SERVED_URL_BASE`].
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Nothing here signs: the `Authorization` header carries only the credential scope,
        // which is where a service reads the caller's access key id from.
        router.set_request_authentication(false);
        router.set_url_base(
            ::smithy_server_runtime::EndpointUrl::parse(SERVED_URL_BASE)
                .expect("the base URL parses"),
        );
        router.register_service(
            service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// The authority ecr-public PUBLISHES, read from the store the router was built over: the
    /// `host:port` of the socket this emulator serves the gallery's registry API on, which the
    /// first call that publishes an address opened.
    ///
    /// Read from the store rather than predicted, because the CORE assigns that socket's port —
    /// a client cannot know it either, which is why the API hands the whole authority out.
    fn published_gallery_authority(&self, case: &str) -> String {
        service_com_amazonaws_ecrpublic_spencerfrontendservice::state::service_state(&*self.engine)
            .unwrap_or_else(|| panic!("case {case:?}: the ecr-public store is reachable"))
            .lock()
            .gallery_socket
            .as_ref()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the gallery's own socket to have been opened")
            })
            .authority()
            .to_string()
    }

    /// One ecr-public call over awsJson1_1, signed by `access_key_id` and addressed to the
    /// endpoint `host` (or to none at all), which must answer 200.
    async fn ecr_public(
        &self,
        case: &str,
        access_key_id: &str,
        host: Option<&str>,
        operation: &str,
        body: Value,
    ) -> Value {
        let (status, answered) = self
            .ecr_public_attempt(case, access_key_id, host, operation, body)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {operation}, got {status} with {answered}"
        );
        answered
    }

    /// The same call, answering the status beside the body whatever it is: the refusal arm
    /// below reads a 400, and the body of one is the error it carries.
    async fn ecr_public_attempt(
        &self,
        case: &str,
        access_key_id: &str,
        host: Option<&str>,
        operation: &str,
        body: Value,
    ) -> (u16, Value) {
        let mut request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{API_REGION}\
                     /{ARN_NAMESPACE}/aws4_request, SignedHeaders=host;x-amz-target, \
                     Signature=00"
                ),
            );
        if let Some(host) = host {
            request = request.header("host", host);
        }
        let request = request
            .body(Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed ecr-public request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let answered: Value = serde_json::from_slice(&payload).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: {operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        });
        (status, answered)
    }

    /// One awsQuery call against `signing_name`, signed by `access_key_id`.
    async fn query(
        &self,
        access_key_id: &str,
        signing_name: &str,
        version: &str,
        action: &str,
        parameters: &[(&str, String)],
    ) -> (u16, String) {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in parameters {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{API_REGION}/\
                     {signing_name}/aws4_request, SignedHeaders=host, Signature=00"
                ),
            )
            .body(Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).to_string())
    }

    /// One administrative IAM action, which must succeed.
    async fn iam(&self, case: &str, action: &str, parameters: &[(&str, String)]) -> String {
        let (status, body) = self
            .query(ADMIN_KEY, "iam", "2010-05-08", action, parameters)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the fixture {action} must succeed, got {status} {body}"
        );
        body
    }

    /// Create the IAM user `user_name` with exactly `actions` as its one inline policy, mint a
    /// long-term access key for it, and answer that key id — asserting on the way that
    /// `sts:GetCallerIdentity` reports the user the key was minted for, so every row below is
    /// a principal this emulator really resolves rather than an unknown key.
    async fn principal(&self, case: &str, user_name: &str, actions: &[&str]) -> String {
        let created = self
            .iam(case, "CreateUser", &[("UserName", user_name.to_string())])
            .await;
        let user_arn = element(&created, "Arn");
        self.put_inline_policy(case, user_name, actions).await;
        let minted = self
            .iam(
                case,
                "CreateAccessKey",
                &[("UserName", user_name.to_string())],
            )
            .await;
        // The answer carries a minted secret, so a failure names the member rather than
        // quoting the body.
        let access_key_id = opt_element(&minted, "AccessKeyId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateAccessKey must answer an AccessKeyId"));
        let (status, identity) = self
            .query(
                &access_key_id,
                "sts",
                "2011-06-15",
                "GetCallerIdentity",
                &[],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetCallerIdentity, got {status} {identity}"
        );
        let reported = element(&identity, "Arn");
        assert_eq!(
            reported, user_arn,
            "case {case:?}: the minted key must speak for the user it was minted for, got \
             {reported:?}"
        );
        access_key_id
    }

    /// Write (or rewrite) the one inline policy of `user_name` under the same policy name, so a
    /// later put REPLACES what the principal carried rather than adding a second document.
    async fn put_inline_policy(&self, case: &str, user_name: &str, actions: &[&str]) {
        self.iam(
            case,
            "PutUserPolicy",
            &[
                ("UserName", user_name.to_string()),
                ("PolicyName", "scoped".to_string()),
                ("PolicyDocument", inline_policy(actions)),
            ],
        )
        .await;
    }

    /// `Registry$registryUri` as `DescribeRegistries` reports it — the registry-wide half of the
    /// same composition, which a repository's own URI has to extend.
    async fn published_registry_uri(&self, case: &str) -> String {
        let described = self
            .ecr_public(case, ADMIN_KEY, None, "DescribeRegistries", json!({}))
            .await;
        described["registries"][0]["registryUri"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| panic!("case {case:?}: expected a registryUri, got {described}"))
    }

    /// The PRIMARY alias of this account's registry, as `DescribeRegistries` reports it — the
    /// one place the alias is published, and so the segment every published URI must carry.
    async fn primary_registry_alias(&self, case: &str) -> String {
        let described = self
            .ecr_public(case, ADMIN_KEY, None, "DescribeRegistries", json!({}))
            .await;
        let registry = &described["registries"][0];
        registry["aliases"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .find(|alias| alias["primaryRegistryAlias"] == json!(true))
            .and_then(|alias| alias["name"].as_str())
            .map(str::to_string)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected one alias flagged primaryRegistryAlias, got \
                     {described}"
                )
            })
    }
}

/// An identity-based policy whose one statement Allows exactly `actions` on every resource.
fn inline_policy(actions: &[&str]) -> String {
    let listed = actions
        .iter()
        .map(|action| format!("\"{action}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Action\":[{listed}],\"Resource\":\"*\"}}]}}"
    )
}

/// The `repositoryUri` a response carries for a repository, or a panic naming the case.
fn published_uri(case: &str, repository: &Value) -> String {
    repository["repositoryUri"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a repositoryUri, got {repository}"))
        .to_string()
}

/// Assert that `uri` is the value `name` is published at — the authority this gallery is
/// published at, the registry's `alias`, then the repository's own name — and that nothing of
/// WHO asked reached it.
fn assert_published_uri(
    case: &str,
    uri: &str,
    authority: &str,
    alias: &str,
    name: &str,
    access_key_id: &str,
) {
    assert_eq!(
        uri,
        format!("{authority}/{alias}/{name}"),
        "case {case:?}: expected the authority this gallery is published at, \
         the registry's alias and \
         the repository's own name, got {uri:?}"
    );
    let (published, _path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: {uri:?} names no path"));
    // An authority and nothing else: no scheme, no path and no userinfo, because a client writes
    // the value into an image reference. The port stays, being half of the address it dials.
    assert!(
        !published.is_empty() && !published.contains('@') && !published.contains("//"),
        "case {case:?}: expected a bare registry authority, got {published:?}"
    );
    // What the authority is NOT: a host AWS serves, which resolves at the real public gallery
    // rather than anywhere near this process.
    assert!(
        !published.eq_ignore_ascii_case(AWS_GALLERY_HOST),
        "case {case:?}: expected no authority of AWS's own gallery, got {published:?}"
    );
    // And nothing of WHO asked: the Region its credential scope named, the principal it
    // signed as, or the owning account — which is published in `registryId` instead.
    let lowered = uri.to_ascii_lowercase();
    for (label, unwanted) in [
        ("the Region the caller signed for", API_REGION.to_string()),
        (
            "the principal that asked",
            access_key_id.to_ascii_lowercase(),
        ),
        (
            "the owning account",
            engine::EMULATOR_ACCOUNT_ID.to_string(),
        ),
    ] {
        assert!(
            !lowered.contains(&unwanted),
            "case {case:?}: {label} ({unwanted:?}) does not belong in {uri:?}"
        );
    }
}

/// The error code an awsJson response carries, and the empty string for an answer that is no
/// error at all.
fn code_of(body: &Value) -> String {
    // `__type` is often qualified (`com.amazonaws…#Code`); the code is its last segment.
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', '.'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Assert `uri` keeps the SHAPE of the address an ECR Public repository is published at — this
/// gallery's own universal prefix (the fixed `public`.`ecr` labels) over a non-empty domain whose
/// own address is one this emulator answers on, carrying no account id, no `dkr` label and no
/// Region label, and `expected_path` after it.
///
/// Asserted as a shape rather than against the one authority this suite's emulator is served at,
/// because which address answers follows where this process is served while the labels, the
/// absences and the path do not: `Registry$registryUri` "contains a universal prefix and the
/// registry alias", and those two labels are what a client reads to tell a public registry's URI
/// from a private `<account>.dkr.ecr.<region>` one. The domain they stand over is this
/// emulator's, never the one AWS serves its own gallery in, and a resolver on the machine a
/// client runs on answers it with the interface this emulator's listeners are bound on — which
/// is what makes the value both readable and reachable.
fn assert_public_registry_shape(case: &str, uri: &str, expected_path: &str) {
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: {uri:?} carries no registry path"));
    let labels: Vec<&str> = authority.split('.').collect();
    let [public, ecr] = GALLERY_PREFIX_LABELS;
    assert!(
        !authority.is_empty() && !authority.contains('@') && !authority.contains("//"),
        "case {case:?}: expected a bare registry authority, got {authority:?}"
    );
    // The universal prefix a public registry's URI leads with, over a domain of at least one
    // further non-empty label.
    assert!(
        labels.len() > GALLERY_PREFIX_LABELS.len()
            && labels[0].eq_ignore_ascii_case(public)
            && labels[1].eq_ignore_ascii_case(ecr)
            && labels[GALLERY_PREFIX_LABELS.len()..]
                .iter()
                .all(|label| !label.is_empty()),
        "case {case:?}: expected the universal prefix {public}.{ecr} over a non-empty domain, \
         got {authority:?}"
    );
    // And the address those labels stand over is one this emulator answers on: the platform's
    // own resolver — which this process has taught nothing — answers the host with the interface
    // the core binds its listeners on, and the value carries the port a client then connects to.
    let resolved: Vec<std::net::SocketAddr> = authority
        .to_socket_addrs()
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected {authority:?} to resolve, it does not: {error}")
        })
        .collect();
    assert!(
        !resolved.is_empty() && resolved.iter().all(|address| address.ip().is_loopback()),
        "case {case:?}: expected {authority:?} to resolve to the interface this emulator's \
         listeners are bound on, it resolved to {resolved:?}"
    );
    assert!(
        resolved.iter().all(|address| address.port() > 0),
        "case {case:?}: expected the port the registry API is answered on in {authority:?}"
    );
    // What a public registry's authority is NOT: the private registry's `dkr` label, a Region
    // label, the owning account — published in `registryId` instead — or a host AWS serves its
    // own gallery at, which resolves at AWS's infrastructure rather than near this process.
    for (label, unwanted) in [
        ("the private registry's label", PRIVATE_REGISTRY_LABEL.to_string()),
        ("a Region label", API_REGION.to_string()),
        ("the owning account", engine::EMULATOR_ACCOUNT_ID.to_string()),
    ] {
        assert!(
            !authority.to_ascii_lowercase().contains(&unwanted),
            "case {case:?}: {label} ({unwanted:?}) does not belong in {authority:?}"
        );
    }
    assert!(
        !authority.eq_ignore_ascii_case(AWS_GALLERY_HOST),
        "case {case:?}: expected no authority of AWS's own gallery, got {authority:?}"
    );
    assert_eq!(
        path, expected_path,
        "case {case:?}: expected the registry's alias and the repository's own name after the \
         authority, got {path:?}"
    );
}

/// The element of an unfiltered `DescribeRepositories` page that names `name`.
fn listed<'page>(case: &str, page: &'page Value, name: &str) -> &'page Value {
    page["repositories"]
        .as_array()
        .and_then(|repositories| {
            repositories
                .iter()
                .find(|repository| repository["repositoryName"] == json!(name))
        })
        .unwrap_or_else(|| panic!("case {case:?}: expected {name:?} among {page}"))
}

#[tokio::test]
async fn every_principal_is_published_the_same_gallery_address_for_a_repository() {
    let emulator = Emulator::new();
    let alias = emulator.primary_registry_alias("the registry's own alias").await;

    let author = emulator
        .principal("the creating principal", "gallery-author", AUTHOR_GRANTS)
        .await;
    let reader = emulator
        .principal("the reading principal", "gallery-reader", READER_GRANTS)
        .await;

    for name in REPOSITORY_NAMES {
        // The creating principal claims the endpoint an SDK client sends, as a client using
        // the published endpoint does — the API's own host, which is not the registry
        // authority a repository is published at.
        let case = format!("CreateRepository of {name:?}");
        let created = emulator
            .ecr_public(
                &case,
                &author,
                Some(&sdk_endpoint_host()),
                "CreateRepository",
                json!({"repositoryName": name}),
            )
            .await;
        let published = published_uri(&case, &created["repository"]);
        // The create is what opens the gallery's own socket, so the address it published can be
        // read back from the store now.
        let published_at = emulator.published_gallery_authority(&case);
        assert_published_uri(&case, &published, &published_at, &alias, name, &author);

        // Every principal reading at any endpoint is published that same value — both
        // through the reader that names the repository and through the page that does not —
        // and every one of them is published exactly what the create published.
        for reading in addressed(&published_at) {
            // What the FIRST principal of this row read, which every other principal of the
            // same row has to be published as well.
            let mut read_first: Option<String> = None;
            for (principal, access_key_id) in [
                ("the reading IAM user", reader.as_str()),
                ("the creating IAM user", author.as_str()),
                ("the account's own credential", ADMIN_KEY),
            ] {
                let case = format!("{principal} reading {name:?} at {}", reading.case);
                let named = emulator
                    .ecr_public(
                        &case,
                        access_key_id,
                        reading.host.as_deref(),
                        "DescribeRepositories",
                        json!({"repositoryNames": [name]}),
                    )
                    .await;
                let read = published_uri(&case, &named["repositories"][0]);
                assert_published_uri(
                    &case,
                    &read,
                    &reading.published,
                    &alias,
                    name,
                    access_key_id,
                );
                let expected = format!("{}/{alias}/{name}", reading.published);
                assert_eq!(
                    read, expected,
                    "case {case:?}: expected the address this emulator serves the gallery's \
                     registry API on, whoever asked, got {read:?}"
                );

                let page = emulator
                    .ecr_public(
                        &case,
                        access_key_id,
                        reading.host.as_deref(),
                        "DescribeRepositories",
                        json!({}),
                    )
                    .await;
                let paged = published_uri(&case, listed(&case, &page, name));
                assert_eq!(
                    paged, read,
                    "case {case:?}: expected the page to publish the address the named read \
                     published, got {paged:?}"
                );
                // Every principal reading at this endpoint is published ONE value: who asked
                // reaches neither the authority nor the path, and so does nothing of what the
                // request claimed about the endpoint it reached.
                let first = read_first.get_or_insert_with(|| read.clone());
                assert_eq!(
                    &read, first,
                    "case {case:?}: expected the value every principal of this endpoint is \
                     published, got {read:?}"
                );
                assert_eq!(
                    read, published,
                    "case {case:?}: expected the value the create published, got {read:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_granted_creates_repository_is_published_with_the_public_registry_shape() {
    // RULE as a SHAPE, along the path an identity-based policy takes a repository through: an
    // ECR Public URI's authority leads with the two fixed labels over a non-empty domain and
    // carries no account id, no `dkr` label and no Region label, then the registry's alias and
    // the repository's own name — whichever principal created the repository, whichever reads
    // it back, and through every operation that publishes one.
    let emulator = Emulator::new();
    let alias = emulator.primary_registry_alias("the registry's own alias").await;
    // The registry-wide half of the same composition, which every repository's URI extends.
    let registry_case = "the registry's own URI";
    let registry_uri = emulator.published_registry_uri(registry_case).await;
    assert_public_registry_shape(registry_case, &registry_uri, &alias);

    for (index, name) in REPOSITORY_NAMES.iter().enumerate() {
        // One principal per row, so each row's create is really refused before its own grant.
        let user_name = format!("gallery-grantee-{index}");
        let case = format!("{name:?}, created once its principal is granted the create");
        let grantee = emulator.principal(&case, &user_name, READER_GRANTS).await;

        // Nothing answers to the name yet, so the URI read back below belongs to the repository
        // this grant made rather than to one the fixture already held.
        let (status, absent) = emulator
            .ecr_public_attempt(
                &case,
                ADMIN_KEY,
                None,
                "DescribeRepositories",
                json!({"repositoryNames": [name]}),
            )
            .await;
        assert_eq!(
            (status, code_of(&absent).as_str()),
            REPOSITORY_NOT_FOUND,
            "case {case:?}: a name the registry does not hold must be refused, got {status} \
             {absent}"
        );

        // The create is refused while no statement of the principal's policy allows it …
        let create = json!({"repositoryName": name});
        let (status, refused) = emulator
            .ecr_public_attempt(
                &case,
                &grantee,
                Some(&sdk_endpoint_host()),
                "CreateRepository",
                create.clone(),
            )
            .await;
        assert_eq!(
            (status, code_of(&refused).as_str()),
            ACCESS_DENIED,
            "case {case:?}: a create no identity-based policy allows must be refused, got \
             {status} {refused}"
        );

        // … and the IDENTICAL call succeeds once that same inline policy carries it. What the
        // create publishes is the shape, not the socket the call was answered at.
        emulator
            .put_inline_policy(&case, &user_name, AUTHOR_GRANTS)
            .await;
        let created = emulator
            .ecr_public(
                &case,
                &grantee,
                Some(&sdk_endpoint_host()),
                "CreateRepository",
                create,
            )
            .await;
        let published = published_uri(&case, &created["repository"]);
        let path = format!("{alias}/{name}");
        assert_public_registry_shape(&case, &published, &path);
        assert_eq!(
            published,
            format!("{registry_uri}/{name}"),
            "case {case:?}: expected the registry's own URI followed by the repository's name, \
             got {published:?}"
        );

        // Both principals read the same shaped value back, through the read that names the
        // repository and through the page that does not.
        for (reader, access_key_id) in [
            ("the creating principal", grantee.as_str()),
            ("the account's own credential", ADMIN_KEY),
        ] {
            let case = format!("{reader} reading {name:?} back");
            let named = emulator
                .ecr_public(
                    &case,
                    access_key_id,
                    None,
                    "DescribeRepositories",
                    json!({"repositoryNames": [name]}),
                )
                .await;
            let read = published_uri(&case, &named["repositories"][0]);
            assert_public_registry_shape(&case, &read, &path);
            assert_eq!(
                read, published,
                "case {case:?}: expected the value the create published, got {read:?}"
            );

            let page = emulator
                .ecr_public(&case, access_key_id, None, "DescribeRepositories", json!({}))
                .await;
            let paged = published_uri(&case, listed(&case, &page, name));
            assert_public_registry_shape(&case, &paged, &path);
            assert_eq!(
                paged, published,
                "case {case:?}: expected the page to publish the address the create published, \
                 got {paged:?}"
            );
        }

        // The delete is the last reader of the record and must not disagree with it.
        let case = format!("the delete of {name:?}");
        let deleted = emulator
            .ecr_public(
                &case,
                ADMIN_KEY,
                None,
                "DeleteRepository",
                json!({"repositoryName": name}),
            )
            .await;
        let echoed = published_uri(&case, &deleted["repository"]);
        assert_public_registry_shape(&case, &echoed, &path);
        assert_eq!(
            echoed, published,
            "case {case:?}: expected the delete to echo the address the create published, got \
             {echoed:?}"
        );
    }
}
