// SPDX-License-Identifier: CC0-1.0

//! Two rules about what a READER of this registry is handed, driven end to end over the wire.
//!
//! The ADDRESS rule, the parent suite's rule taken to what a request CLAIMS: the authority
//! `Registry$registryUri` and `Repository$repositoryUri` carry is the address THIS EMULATOR is
//! served at — the `host[:port]` of the endpoint this process reports for itself. A `Host`
//! field, an absolute-form target and the `X-Forwarded-*` fields a front end writes are the
//! caller's own claim about where it dialled, and the address a registry publishes is not the
//! caller's to choose: no claim reaches the value, however it is made, because the value
//! is read back by later readers of the same repository. So the rows below span those claims —
//! a port and a host this emulator is not served on, the gallery host AWS serves, the fixed
//! public-registry labels written over another zone, and a host whose first label names a
//! service — and every one of them is published the same address.
//!
//! The ORDER rule: `DescribeRepositories` reports "a list of repository objects" in the order
//! the repositories were CREATED, oldest first, filtered or paged alike — `RepositoryList`
//! carries no ordering of its own in the model, so the catalogue a client reads back is the one
//! it built, element by element. The rows below create repositories in an order that is NOT
//! their name order, so a listing that walked its store's key order instead would fail here,
//! and they take the rule to a `maxResults` walk, to a named subset asked for in reverse, and
//! to a repository deleted and created again — which is a NEW repository, at the end of the
//! order.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::API_REGION;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_image_lifecycle::registry_alias;

/// The `X-Amz-Target` prefix from the crate's `OPERATIONS.md` wire-protocol section.
const TARGET_PREFIX: &str = "SpencerFrontendService";

/// The base this suite's emulator is served at: the data port's own published URL, which is
/// what `OperationContext::endpoint` reports to a handler.
const SERVED_BASE: &str = "https://127.0.0.1:41125";

/// The `host[:port]` half of [`SERVED_BASE`] — the socket every call below is answered at, and
/// the `Host` a caller that dialled it states.
const SERVED_AUTHORITY: &str = "127.0.0.1:41125";

/// The authority this registry PUBLISHES, read from the store the router was built over: the
/// `host:port` of the socket this emulator serves the gallery's registry API on
/// (`state::gallery_socket`), which the first call that published an address opened.
///
/// Read from the store rather than predicted, because the CORE assigns that socket's port — a
/// client cannot know it either, which is why the API hands the whole authority out.
fn published_authority(engine: &Arc<engine::InMemoryEngine>, case: &str) -> String {
    state::service_state(&**engine)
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

/// One emulator carrying only this service, served at [`SERVED_BASE`] — and the engine it keeps
/// its registry in, so the address it PUBLISHES can be read back from the store.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what these cases are about; the credential scope below still
    // routes the request to `ecr-public`.
    router.set_request_authentication(false);
    router.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(SERVED_BASE).expect("the base URL must parse"),
    );
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// One `awsJson1_1` call that must answer 200, carrying the request fields `stated` names —
/// `Host`, the `X-Forwarded-*` fields, or nothing — and the request target `target`.
async fn call_stating(
    router: &MultiServiceRouter,
    case: &str,
    stated: &[(&str, &str)],
    target: &str,
    operation: &str,
    body: Value,
) -> Value {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(target)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECRPUBLIC/20260101/{API_REGION}\
                 /ecr-public/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        );
    for (field, value) in stated {
        request = request.header(*field, *value);
    }
    let request = request
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let answered: Value = serde_json::from_slice(&payload).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: {operation} answered a body that is not JSON ({error}): {:?}",
            String::from_utf8_lossy(&payload)
        )
    });
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {operation}, got {status} with {answered}"
    );
    answered
}

/// The string at `path` of `body` — an object member by name, a list element by index — or a
/// panic naming the case.
fn string_at(case: &str, body: &Value, path: &[&str]) -> String {
    let mut value = body;
    for step in path {
        value = match step.parse::<usize>() {
            Ok(index) => &value[index],
            Err(_) => &value[*step],
        };
    }
    value
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {path:?}, got {body}"))
        .to_string()
}

/// One claim a request can make about the endpoint its caller reached, and where it makes it.
struct Stated {
    case: &'static str,
    /// The fields the request carries beside its target.
    fields: &'static [(&'static str, &'static str)],
    /// The request target: `/` for an origin-form request, or an absolute-form URL whose
    /// authority states an endpoint.
    target: &'static str,
}

/// The claims the table drives, spanning where a request states an endpoint and what it names.
///
/// Every one of them is published the SAME authority ([`published_authority`]): the address a
/// registry publishes is the address it serves its registry API on, so a claim about the
/// endpoint a caller reached — including one naming a host this process really does answer on,
/// on a port it is not served at — reaches none of it.
fn stated_endpoints() -> Vec<Stated> {
    vec![
        Stated {
            case: "no endpoint stated at all",
            fields: &[],
            target: "/",
        },
        Stated {
            case: "a Host on the socket this emulator is served on",
            fields: &[("host", SERVED_AUTHORITY)],
            target: "/",
        },
        Stated {
            case: "a Host naming the loopback interface on another port",
            fields: &[("host", "localhost:42899")],
            target: "/",
        },
        Stated {
            case: "an endpoint carried only on the request target",
            fields: &[],
            target: "https://127.0.0.1:18443/",
        },
        Stated {
            case: "a front end stating the host it was dialled at",
            fields: &[("x-forwarded-host", "gallery.example.test:41815")],
            target: "/",
        },
        Stated {
            case: "a front end stating the host and the port separately",
            fields: &[
                ("x-forwarded-host", "proxy.example.test"),
                // A port the kernel hands out to nobody: this field's value is a bare
                // number, so a port inside the ephemeral range would be a substring of the
                // published authority on the run where the gallery's own socket was assigned
                // it — an assertion decided by the port the host handed this process rather
                // than by what the registry publishes.
                ("x-forwarded-port", "18443"),
                ("host", SERVED_AUTHORITY),
            ],
            target: "/",
        },
        Stated {
            case: "the gallery host AWS serves",
            fields: &[("host", "public.ecr.aws")],
            target: "/",
        },
        Stated {
            case: "the fixed public-registry labels over another zone",
            fields: &[("host", "public.ecr.gallery.example.test")],
            target: "/",
        },
        Stated {
            case: "a host whose first label the front door reads as a service",
            fields: &[("host", "dynamodb.localhost:9999")],
            target: "/",
        },
    ]
}

/// The repository names the tables create, in the order they are created — deliberately NOT
/// their name order, so a listing that walked a name-keyed store would answer them in another
/// order. The forms span what the modelled `RepositoryName`
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` (length 2..205)
/// admits: a flat name, a namespaced one, a name carrying each separator, and the shortest the
/// bound allows. Source: the model, via `smithy_query(query="shape", shape="Repository")`.
const CREATED_IN_ORDER: [&str; 5] = [
    "frontend-repo",
    "backend-repo",
    "team/app_v1",
    "ab",
    "org/team/app.2",
];

/// Every `repositoryName` one `DescribeRepositories` answer carries, in the order it carries
/// them.
fn listed_names(case: &str, answered: &Value) -> Vec<String> {
    answered["repositories"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a page of repositories, got {answered}"))
        .iter()
        .map(|repository| string_at(case, repository, &["repositoryName"]))
        .collect()
}

#[tokio::test]
async fn the_endpoint_a_request_states_never_reaches_a_published_uri() {
    // RULE: every URI this registry publishes is built on the address this emulator SERVES the
    // gallery's registry API on — whatever the request claims about the endpoint it reached, and
    // wherever it makes that claim.
    for stated in stated_endpoints() {
        let (router, engine) = emulator();
        let case = stated.case;

        let registries = call_stating(
            &router,
            case,
            stated.fields,
            stated.target,
            "DescribeRegistries",
            json!({}),
        )
        .await;
        let published_at = published_authority(&engine, case);
        let registry_uri = format!("{published_at}/{}", registry_alias());
        let published = string_at(case, &registries, &["registries", "0", "registryUri"]);
        assert_eq!(
            published, registry_uri,
            "case {case:?}: expected the registry URI on the address this emulator serves the \
             gallery's registry API on, got {published:?}"
        );

        for name in CREATED_IN_ORDER {
            let case = format!("{case}, repository {name}");
            let expected = format!("{registry_uri}/{name}");
            let created = call_stating(
                &router,
                &case,
                stated.fields,
                stated.target,
                "CreateRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let listed = call_stating(
                &router,
                &case,
                stated.fields,
                stated.target,
                "DescribeRepositories",
                json!({"repositoryNames": [name]}),
            )
            .await;
            let deleted = call_stating(
                &router,
                &case,
                stated.fields,
                stated.target,
                "DeleteRepository",
                json!({"repositoryName": name}),
            )
            .await;
            for (operation, published) in [
                (
                    "CreateRepository",
                    string_at(&case, &created, &["repository", "repositoryUri"]),
                ),
                (
                    "DescribeRepositories",
                    string_at(&case, &listed, &["repositories", "0", "repositoryUri"]),
                ),
                (
                    "DeleteRepository",
                    string_at(&case, &deleted, &["repository", "repositoryUri"]),
                ),
            ] {
                assert_eq!(
                    published, expected,
                    "case {case:?}: expected {operation} to publish {expected:?}, got \
                     {published:?}"
                );
                let (authority, _path) = published
                    .split_once('/')
                    .unwrap_or_else(|| panic!("case {case:?}: {published:?} names no path"));
                assert_eq!(
                    authority, published_at,
                    "case {case:?}: expected {operation} to publish the address this emulator \
                     serves the gallery's registry API on, got {authority:?}"
                );
                // A claim about the endpoint a caller reached does not survive into the value:
                // the next reader of the record would be sent there.
                for (field, value) in stated.fields {
                    if *value == published_at {
                        continue;
                    }
                    assert!(
                        !published.contains(value),
                        "case {case:?}: expected {operation} to publish nothing the request's \
                         {field:?} field stated, got {published:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_repository_listing_walks_the_order_the_repositories_were_created() {
    // RULE: `DescribeRepositories` reports the repositories in the order they were created,
    // oldest first — the whole page, every page of a `maxResults` walk, and a named subset
    // alike.
    let (router, _engine) = emulator();
    for name in CREATED_IN_ORDER {
        call_stating(
            &router,
            "creating the catalogue",
            &[],
            "/",
            "CreateRepository",
            json!({"repositoryName": name}),
        )
        .await;
    }
    let expected: Vec<String> = CREATED_IN_ORDER
        .iter()
        .map(|name| (*name).to_string())
        .collect();

    let whole = call_stating(
        &router,
        "the whole page",
        &[],
        "/",
        "DescribeRepositories",
        json!({}),
    )
    .await;
    let listed = listed_names("the whole page", &whole);
    assert_eq!(
        listed, expected,
        "case \"the whole page\": expected the creation order, got {listed:?}"
    );

    // Paged, at page sizes the modelled `maxResults` range 1..1000 admits around the number
    // held: the walk hands back the same sequence, split at different points.
    for page_size in [1_usize, 2, 4, CREATED_IN_ORDER.len(), 1000] {
        let case = format!("maxResults {page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        // One request per repository at the smallest page size, plus the request that finds
        // the walk already finished — so a token that fails to advance ends the loop and the
        // comparison below reports it, rather than spinning here.
        for _ in 0..=CREATED_IN_ORDER.len() {
            let mut request = json!({"maxResults": page_size});
            if let Some(token) = next_token.as_deref() {
                request["nextToken"] = json!(token);
            }
            let answered =
                call_stating(&router, &case, &[], "/", "DescribeRepositories", request).await;
            let page = listed_names(&case, &answered);
            assert!(
                page.len() <= page_size,
                "case {case:?}: expected at most {page_size} elements on a page, got {page:?}"
            );
            walked.extend(page);
            next_token = answered["nextToken"].as_str().map(str::to_string);
            if next_token.is_none() {
                break;
            }
        }
        assert!(
            next_token.is_none(),
            "case {case:?}: expected the walk to end, got the token {next_token:?} after \
             {walked:?}"
        );
        assert_eq!(
            walked, expected,
            "case {case:?}: expected the paginated walk to answer the creation order exactly \
             once, got {walked:?}"
        );
    }

    // A named subset is answered in the order the REQUEST named them — the list is the
    // caller's own vector of names rather than a filter over the catalogue — for the
    // repositories named and no others.
    let requested: Vec<&str> = CREATED_IN_ORDER.iter().rev().copied().take(3).collect();
    let subset = call_stating(
        &router,
        "a named subset",
        &[],
        "/",
        "DescribeRepositories",
        json!({"repositoryNames": requested}),
    )
    .await;
    let listed = listed_names("a named subset", &subset);
    let wanted: Vec<String> = requested.iter().map(|name| (*name).to_string()).collect();
    assert_eq!(
        listed, wanted,
        "case \"a named subset\": expected the named repositories in request order, got \
         {listed:?}"
    );

    // A repository deleted and created again is a NEW repository: the sequence it had is not
    // reused, so it is answered at the END of the order while the rest keep theirs.
    let moved = CREATED_IN_ORDER[0];
    for operation in ["DeleteRepository", "CreateRepository"] {
        call_stating(
            &router,
            "re-creating the first repository",
            &[],
            "/",
            operation,
            json!({"repositoryName": moved}),
        )
        .await;
    }
    let after = call_stating(
        &router,
        "after re-creating the first repository",
        &[],
        "/",
        "DescribeRepositories",
        json!({}),
    )
    .await;
    let listed = listed_names("after re-creating the first repository", &after);
    let mut expected_after: Vec<String> = CREATED_IN_ORDER
        .iter()
        .filter(|name| **name != moved)
        .map(|name| (*name).to_string())
        .collect();
    expected_after.push(moved.to_string());
    assert_eq!(
        listed, expected_after,
        "case \"after re-creating the first repository\": expected the re-created repository \
         last, got {listed:?}"
    );
}
