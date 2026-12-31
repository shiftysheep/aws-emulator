// SPDX-License-Identifier: CC0-1.0

//! The CUSTOM ERROR RESPONSE a distribution states, over a viewer request whose URI a
//! viewer-request CLOUDFRONT FUNCTION rewrote — end to end over HTTP, with Amazon S3 mounted
//! beside CloudFront as the origin.
//!
//! RULE: the page a `CustomErrorResponse` names is fetched as a VIEWER PATH OF THIS
//! DISTRIBUTION, addressed exactly as the request being answered was addressed — so the
//! replacement is served whatever the request the edge finally made was (a URI a
//! viewer-request function rewrote included) and whichever addressing the viewer reached the
//! edge by. What is keyed on is the status the ORIGIN answered the request the edge actually
//! made with, not the one the viewer asked for.
//!
//! Only a suite that mounts the object store can state it: the error being replaced has to be
//! an ORIGIN's own and the page has to be an object a client really put somewhere, both of
//! which are Amazon S3's to produce here. The status the origin answers for a key it does not
//! hold is read off a CONTROL distribution that states no custom error response at all, so no
//! row here fixes what that status is.
//!
//! The rows span what the rule generalises over: whether a function rewrote the URI at all,
//! what it rewrote it TO (a key the origin holds, so the configuration replaces nothing, and
//! one it does not, so it replaces the error), and the ADDRESSING the viewer reached the edge
//! by (the address the distribution publishes, the reserved data-plane path under this
//! emulator's own endpoint, and the distribution id as the first path segment) — because the
//! page fetch is a request of this distribution like any other and has to be addressed as the
//! viewer's own was.

use std::sync::Arc;

use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::distribution_lifecycle::{awaited_deployment, call, ACCOUNT_ID, API_VERSION};
use crate::edge_custom_error_responses::{entry, FORBIDDEN, NOT_FOUND};
// The Region an S3 origin is addressed in, the managed cache policy a behaviour attaches, the
// cache outcome an origin's own answer carries, and the viewer client itself: one `pub(crate)`
// copy, in the suite that first needed them, rather than a copy per suite.
use crate::edge_origin_response_headers::{view, Viewed, CACHING_OPTIMIZED, MISS, REGION};
use crate::edge_signed_s3_origin::mounted;
use crate::function_lifecycle::Create;
use crate::function_publish::{create_one, publish_function};

/// The bucket every distribution below fetches from.
const BUCKET: &str = "cloudfront-rewritten-error-origin";

/// The path the VIEWER asks for in every row: the function is what decides what the edge then
/// asks the origin for, so no row's answer can come from the path the viewer wrote.
const ASKED_FOR: &str = "/wanted.txt";

/// The key the origin HOLDS, which the "rewritten onto an object the origin holds" row's
/// function names.
const HELD_KEY: &str = "held.txt";
const HELD_BODY: &str = "the object the origin holds";

/// The key the origin holds NOTHING at, which every other row's function names.
const ABSENT_KEY: &str = "absent/gone.txt";

/// The custom error page and its bytes.
const ERROR_PAGE: &str = "errors/forbidden.html";
const ERROR_PAGE_BODY: &str = "<html>the branded error page</html>";

/// The `ResponseCode` the entries replace their status with: the substitution `ResponseCode`
/// documents ("you might want to return a 200 status code (OK) and static website so your
/// customers don't know that your website is down").
const RESPONSE_CODE: u16 = 200;

/// How long the error is held — long enough that nothing of this suite depends on it expiring.
const ERROR_CACHING_TTL: u64 = 300;

/// The runtime every function below declares (`FunctionRuntime`'s later value).
const RUNTIME: &str = "cloudfront-js-2.0";

/// `X-Cache` for an answer CloudFront itself produced, which a custom error response is.
const ERROR: &str = "Error from cloudfront";

/// A member Amazon S3's error document carries, so a row can say the body it received is the
/// ORIGIN's raw error rather than a page.
const ORIGIN_ERROR_ENVELOPE: &str = "<Code>";

/// The host a client that holds nothing but this emulator's own endpoint addresses the edge
/// at, which names no service — the two path-style rows reach the edge there.
const OWN_ENDPOINT: &str = "127.0.0.1:9297";

// ---------------------------------------------------------------------------
// The emulator: CloudFront plus the object store its origin lives in
// ---------------------------------------------------------------------------

/// CloudFront and Amazon S3 over ONE shared engine. A viewer presents no credential, so the
/// origin's own policy is what admits the edge's fetch.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = mounted(&engine, false);
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// The bucket, the object the origin holds, the error page, and the policy that lets the
    /// edge's unsigned fetch read them.
    async fn staged_site(&self) {
        let s3 = service_common::s3_client::s3_client(&self.callback, REGION);
        s3.create_bucket()
            .bucket(BUCKET)
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating {BUCKET} must succeed, got {error:?}"));
        for (key, body, media_type) in [
            (HELD_KEY, HELD_BODY, "text/plain"),
            (ERROR_PAGE, ERROR_PAGE_BODY, "text/html"),
        ] {
            s3.put_object()
                .bucket(BUCKET)
                .key(key)
                .content_type(media_type)
                .body(::aws_sdk_s3::primitives::ByteStream::from(
                    body.as_bytes().to_vec(),
                ))
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("putting {BUCKET}/{key} must succeed, got {error:?}")
                });
        }
        s3.put_public_access_block()
            .bucket(BUCKET)
            .public_access_block_configuration(
                ::aws_sdk_s3::types::PublicAccessBlockConfiguration::builder()
                    .block_public_acls(false)
                    .ignore_public_acls(false)
                    .block_public_policy(false)
                    .restrict_public_buckets(false)
                    .build(),
            )
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("the public access settings of {BUCKET} must be stored, got {error:?}")
            });
        s3.put_bucket_policy()
            .bucket(BUCKET)
            .policy(format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[\
                 {{\"Sid\":\"PublicRead\",\"Effect\":\"Allow\",\"Principal\":\"*\",\
                 \"Action\":\"s3:GetObject\",\"Resource\":\"arn:aws:s3:::{BUCKET}/*\"}}]}}"
            ))
            .send()
            .await
            .unwrap_or_else(|error| panic!("the policy of {BUCKET} must be stored, got {error:?}"));
    }
}

/// Send one VIEWER request through the shared viewer client: no AWS credential, no header
/// beyond the `Host` that resolves the distribution.
async fn viewed(router: &MultiServiceRouter, host: &str, path: &str) -> Viewed {
    view(router, "GET", host, path, &[]).await
}

// ---------------------------------------------------------------------------
// The function the behaviour associates
// ---------------------------------------------------------------------------

/// A viewer-request function that rewrites the URI the viewer asked for onto `key`.
fn rewrites_onto(key: &str) -> String {
    format!(
        "function handler(event) {{\n\
         \x20   var request = event.request;\n\
         \x20   if (request.uri === '{ASKED_FOR}') {{\n\
         \x20       request.uri = '/{key}';\n\
         \x20   }}\n\
         \x20   return request;\n\
         }}\n"
    )
}

/// Create the function `slug` names with `code` and publish it to `LIVE` — "your functions
/// must be published to the LIVE stage to associate them with a cache behavior" — answering
/// its ARN.
async fn published_function(
    router: &MultiServiceRouter,
    case: &'static str,
    slug: &str,
    code: &str,
) -> String {
    let create = Create {
        case,
        name: slug.replace('-', "_"),
        comment: String::new(),
        runtime: RUNTIME,
        code: code.as_bytes().to_vec(),
        associations: Vec::new(),
        tags: Vec::new(),
    };
    let etag = create_one(router, &create).await;
    let published = publish_function(router, &create.name, &etag).await;
    assert_eq!(
        published.status, 200,
        "case {case:?}: the publish must answer HTTP 200, got {} with {}",
        published.status, published.raw
    );
    format!("arn:aws:cloudfront::{ACCOUNT_ID}:function/{}", create.name)
}

/// The `FunctionAssociations` element a behaviour carries for a viewer-request function.
fn association_xml(arn: &str) -> String {
    format!(
        "<FunctionAssociations><Quantity>1</Quantity><Items><FunctionAssociation>\
         <FunctionARN>{arn}</FunctionARN><EventType>viewer-request</EventType>\
         </FunctionAssociation></Items></FunctionAssociations>"
    )
}

/// The `CustomErrorResponses` element naming both statuses a read of an absent key can earn,
/// each replaced by the same page and status.
fn custom_error_responses() -> String {
    format!(
        "<CustomErrorResponses><Quantity>2</Quantity><Items>{}{}</Items></CustomErrorResponses>",
        entry(FORBIDDEN, ERROR_PAGE, RESPONSE_CODE, ERROR_CACHING_TTL),
        entry(NOT_FOUND, ERROR_PAGE, RESPONSE_CODE, ERROR_CACHING_TTL),
    )
}

/// `CreateDistribution` over the bucket's REST endpoint carrying `behavior_members` on its
/// default cache behaviour and `custom_errors` on the configuration; answers the
/// distribution's `(Id, DomainName)` once the clock has deployed it.
async fn deployed(
    router: &MultiServiceRouter,
    caller_reference: &str,
    behavior_members: &str,
    custom_errors: &str,
) -> (String, String) {
    let created = call(
        router,
        "POST",
        &format!("/{API_VERSION}/distribution"),
        Some(&format!(
            "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
             <CallerReference>{caller_reference}</CallerReference>\
             <Origins><Quantity>1</Quantity><Items><Origin>\
             <Id>origin-bucket</Id><DomainName>{BUCKET}.s3.{REGION}.amazonaws.com</DomainName>\
             <S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig>\
             </Origin></Items></Origins>\
             <DefaultCacheBehavior><TargetOriginId>origin-bucket</TargetOriginId>\
             <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
             <AllowedMethods><Quantity>2</Quantity>\
             <Items><Method>GET</Method><Method>HEAD</Method></Items>\
             <CachedMethods><Quantity>2</Quantity>\
             <Items><Method>GET</Method><Method>HEAD</Method></Items></CachedMethods>\
             </AllowedMethods>\
             <CachePolicyId>{CACHING_OPTIMIZED}</CachePolicyId>\
             {behavior_members}\
             </DefaultCacheBehavior>\
             <CacheBehaviors><Quantity>0</Quantity></CacheBehaviors>\
             {custom_errors}\
             <Comment>a custom error page over a rewritten URI</Comment>\
             <Enabled>true</Enabled>\
             </DistributionConfig>"
        )),
        None,
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {caller_reference:?}: CreateDistribution answered {}: {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .find_text("Id")
        .expect("the created distribution reports an id")
        .to_string();
    let domain = created
        .root()
        .find_text("DomainName")
        .expect("the created distribution reports a domain name")
        .to_string();
    awaited_deployment(router, caller_reference, &id).await;
    (id, domain)
}

// ---------------------------------------------------------------------------
// The rows
// ---------------------------------------------------------------------------

/// How a row's viewer reaches the edge.
#[derive(Debug, Clone, Copy)]
enum Addressing {
    /// The address the distribution publishes as its `DomainName`.
    Published,
    /// `/_aws/cloudfront/{id}{path}` on this emulator's own endpoint.
    ReservedPath,
    /// The distribution id as the first path segment, on this emulator's own endpoint.
    FirstSegment,
}

impl Addressing {
    /// The `(host, path)` a viewer of this addressing sends for `path` of the distribution
    /// `id` published at `domain`.
    fn request(self, id: &str, domain: &str, path: &str) -> (String, String) {
        match self {
            Self::Published => (domain.to_string(), path.to_string()),
            Self::ReservedPath => (
                OWN_ENDPOINT.to_string(),
                format!("/_aws/cloudfront/{id}{path}"),
            ),
            Self::FirstSegment => (OWN_ENDPOINT.to_string(), format!("/{id}{path}")),
        }
    }
}

/// What a row expects the viewer to receive.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// The page the configuration names, under its `ResponseCode`.
    Page,
    /// The object the origin holds, under `200`.
    Object,
    /// The error the origin itself answered.
    OriginError,
}

/// One row: what the behaviour's function rewrites the URI to, whether the configuration
/// states custom error responses, how the viewer addressed the edge, and what it receives.
struct Row {
    case: &'static str,
    /// Names this row's distribution, caller reference and function.
    slug: &'static str,
    /// The key the function rewrites the viewer's URI onto, or `None` for a behaviour that
    /// associates no function at all.
    rewrites_onto: Option<&'static str>,
    states_custom_errors: bool,
    addressing: Addressing,
    expected: Expected,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a rewritten URI the origin answers an error for: the page replaces it",
            slug: "rewritten-error-page",
            rewrites_onto: Some(ABSENT_KEY),
            states_custom_errors: true,
            addressing: Addressing::Published,
            expected: Expected::Page,
        },
        Row {
            case: "the same, reached under the reserved data-plane path",
            slug: "rewritten-error-page-reserved",
            rewrites_onto: Some(ABSENT_KEY),
            states_custom_errors: true,
            addressing: Addressing::ReservedPath,
            expected: Expected::Page,
        },
        Row {
            case: "the same, reached with the distribution id as the first path segment",
            slug: "rewritten-error-page-first-segment",
            rewrites_onto: Some(ABSENT_KEY),
            states_custom_errors: true,
            addressing: Addressing::FirstSegment,
            expected: Expected::Page,
        },
        Row {
            case: "a rewritten URI the origin holds an object at: nothing is replaced",
            slug: "rewritten-onto-an-object",
            rewrites_onto: Some(HELD_KEY),
            states_custom_errors: true,
            addressing: Addressing::Published,
            expected: Expected::Object,
        },
        Row {
            case: "no function at all, asking for a path the origin holds nothing at",
            slug: "unrewritten-error-page",
            rewrites_onto: None,
            states_custom_errors: true,
            addressing: Addressing::Published,
            expected: Expected::Page,
        },
        Row {
            case: "a rewritten URI through a configuration that states no custom error response",
            slug: "rewritten-unconfigured",
            rewrites_onto: Some(ABSENT_KEY),
            states_custom_errors: false,
            addressing: Addressing::Published,
            expected: Expected::OriginError,
        },
    ]
}

/// Every row: the configured page replaces the error the origin answered the request the edge
/// really made with, whatever rewrote that request's URI and however the viewer addressed the
/// edge.
#[tokio::test]
async fn the_page_replaces_the_error_of_the_request_the_edge_made() {
    let emulator = Emulator::new();
    emulator.staged_site().await;
    let table = rows();

    // The CONTROL: the same origin, no function and no custom error response at all, which is
    // what reads the status the origin answers for a key it does not hold.
    let (_, control) = deployed(&emulator.router, "rewritten-error-control", "", "").await;
    let raw = viewed(&emulator.router, &control, &format!("/{ABSENT_KEY}")).await;
    assert!(
        raw.body.contains(ORIGIN_ERROR_ENVELOPE),
        "expected the origin's own error document through a distribution that states no custom \
         error response, got {} / {:?}",
        raw.status,
        raw.body
    );
    assert!(
        (FORBIDDEN == raw.status) || (NOT_FOUND == raw.status),
        "expected the origin to answer a read of a key it does not hold with one of the two \
         statuses Amazon S3 documents ({FORBIDDEN}, {NOT_FOUND}), got {}",
        raw.status
    );

    // Every row's resources are staged first, so the propagation each distribution owes runs
    // on the one clock rather than one row's wait after another's.
    let mut staged = Vec::new();
    for row in &table {
        let behavior = match row.rewrites_onto {
            Some(key) => {
                let arn = published_function(
                    &emulator.router,
                    row.case,
                    row.slug,
                    &rewrites_onto(key),
                )
                .await;
                association_xml(&arn)
            }
            None => String::new(),
        };
        let errors = if row.states_custom_errors {
            custom_error_responses()
        } else {
            String::new()
        };
        staged.push(deployed(&emulator.router, row.slug, &behavior, &errors).await);
    }

    for (row, (id, domain)) in table.iter().zip(staged) {
        let case = row.case;
        // A row with no function asks for the absent key itself; every other row asks for the
        // path its function rewrites.
        let asked = match row.rewrites_onto {
            Some(_) => ASKED_FOR.to_string(),
            None => format!("/{ABSENT_KEY}"),
        };
        let (host, path) = row.addressing.request(&id, &domain, &asked);
        let answered = viewed(&emulator.router, &host, &path).await;
        match row.expected {
            Expected::Page => {
                assert_eq!(
                    (answered.status, answered.body.as_str(), answered.x_cache()),
                    (RESPONSE_CODE, ERROR_PAGE_BODY, ERROR),
                    "case {case:?}: expected the configured page under {RESPONSE_CODE} with \
                     X-Cache {ERROR:?}, got {} / {:?} / {:?}",
                    answered.status,
                    answered.body,
                    answered.x_cache()
                );
            }
            Expected::Object => {
                assert_eq!(
                    (answered.status, answered.body.as_str(), answered.x_cache()),
                    (200, HELD_BODY, MISS),
                    "case {case:?}: expected the object the origin holds, got {} / {:?} / {:?}",
                    answered.status,
                    answered.body,
                    answered.x_cache()
                );
            }
            Expected::OriginError => {
                assert_eq!(
                    answered.status, raw.status,
                    "case {case:?}: expected the origin's own {}, got {} / {:?}",
                    raw.status, answered.status, answered.body
                );
                assert!(
                    answered.body.contains(ORIGIN_ERROR_ENVELOPE),
                    "case {case:?}: expected the origin's own error document, got {:?}",
                    answered.body
                );
            }
        }
    }
}
