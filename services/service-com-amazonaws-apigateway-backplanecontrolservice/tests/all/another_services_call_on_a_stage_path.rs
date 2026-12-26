// SPDX-License-Identifier: CC0-1.0

//! A request built for ANOTHER service, arriving at this emulator's own endpoint on a path
//! whose first segment spells one of this account's deployed stages.
//!
//! The `execute-api` data plane resolves a request that carries the invoke path ALONE — no
//! api id in the host, none in the path — by reading the STAGE out of the path's first
//! segment: a client on the machine this emulator runs on resolves
//! `{api-id}.execute-api.{region}.amazonaws.com` nowhere, so that is the only part of such a
//! request naming a deployed stage. But every service of this emulator is reached at that one
//! endpoint, where no host names a service, so a stage called `v1` makes that segment the
//! first segment of AWS Data Exchange's whole modelled path space (`POST /v1/data-sets`),
//! `2015-03-31` makes it Lambda's (`POST /2015-03-31/functions`), and so on: claiming on the
//! segment alone takes those services' traffic, the router then finds two claimants for it and
//! answers `500 AmbiguousService` — a code no AWS model carries — instead of letting either
//! service serve.
//!
//! The rule this suite pins: where the api or the stage is read out of a bare path segment,
//! the request is also held to the signing name its OWN SigV4 credential scope names — the
//! first signal the emulator's front door resolves a service from. A scope naming another
//! service is that service's request whatever this account's stages are called; no credential
//! at all, and a scope naming this endpoint's own two signing names (`apigateway` for the
//! control plane, `execute-api` for this data plane, which is what an `AWS_IAM` caller signs
//! for), are this plane's exactly as before.
//!
//! Only this service is mounted here, so a request it does not claim is answered by the
//! ROUTER — `404 UnknownService` — which is what says the claim was declined rather than the
//! answer reworded. In the whole emulator the service that request was built for claims it and
//! serves it.
//!
//! The addressings that NAME an api are untouched and are a row of their own: on the api's own
//! `execute-api` endpoint host the request addressed this plane whatever its credential says,
//! and a mis-scoped credential there is a refusal this plane words itself
//! (`src/service/invoke/sigv4_authentication.rs`), not a request it declines to claim.

use serde_json::Value;

use crate::execute_api_data_plane::{deploy, invoke_on_host, json_template, mock_resource};
use crate::rest_api_lifecycle::{create_api, Gateway};

/// The Region every request here is scoped to, as the harness's own calls are.
const REGION: &str = "us-east-1";

/// The address a client on this machine reaches the emulator at: an IP literal, which names
/// no service at all — the host every one of these requests arrives on, and the only host a
/// stage-only addressing is read for.
const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// The body the deployed `MOCK` method answers, so a served request is told apart from a
/// refused one by what came back and not only by its status.
const SERVED_BODY: &str = "{\"served\":\"by the stage\"}";

/// A SigV4 `Authorization` header whose credential scope names `signing_name`. The signature
/// is not inspected (the harness runs the router with request authentication off) — what a
/// case varies is the SERVICE the scope names.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// The presigned carriage of that same scope: `X-Amz-Credential` in the query string, whose
/// `/` separators arrive percent-encoded.
fn presigned_query(signing_name: &str) -> String {
    format!(
        "?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIDEXAMPLE%2F20260101%2F{REGION}\
         %2F{signing_name}%2Faws4_request&X-Amz-SignedHeaders=host&X-Amz-Signature=0123456789"
    )
}

/// How the request carries the credential scope it names a service with.
#[derive(Clone, Copy, Debug)]
enum Carriage {
    /// No credential at all — the unsigned invoke, which is most of this plane's traffic.
    None,
    /// The `Authorization` header a signed SDK request carries.
    Header(&'static str),
    /// A presigned URL's `X-Amz-Credential` query parameter.
    Presigned(&'static str),
}

/// One case: what the request says it is for, and whether THIS service must serve it.
#[derive(Clone, Copy, Debug)]
struct Case {
    name: &'static str,
    carriage: Carriage,
    served: bool,
}

/// The signing names a scope is varied over: this endpoint's own two, and the endpoints of
/// other services whose modelled path space begins with a segment a stage can be named after
/// — `dataexchange` (`POST /v1/data-sets`), `lambda` (`POST /2015-03-31/functions`), `logs`
/// and `s3`, read from each service's own `OPERATIONS.md` route table.
const CASES: &[Case] = &[
    Case {
        name: "no credential at all, as a browser or curl sends it",
        carriage: Carriage::None,
        served: true,
    },
    Case {
        name: "this data plane's own signing name, as an AWS_IAM caller signs for",
        carriage: Carriage::Header("execute-api"),
        served: true,
    },
    Case {
        name: "the same signing name in upper case, as a key is normalised",
        carriage: Carriage::Header("EXECUTE-API"),
        served: true,
    },
    Case {
        name: "this service's own control plane",
        carriage: Carriage::Header("apigateway"),
        served: true,
    },
    Case {
        name: "presigned for this data plane",
        carriage: Carriage::Presigned("execute-api"),
        served: true,
    },
    Case {
        name: "the issue's own call: built for the data exchange endpoint",
        carriage: Carriage::Header("dataexchange"),
        served: false,
    },
    Case {
        name: "presigned for the data exchange endpoint",
        carriage: Carriage::Presigned("dataexchange"),
        served: false,
    },
    Case {
        name: "built for the lambda endpoint",
        carriage: Carriage::Header("lambda"),
        served: false,
    },
    Case {
        name: "built for the logs endpoint",
        carriage: Carriage::Header("logs"),
        served: false,
    },
    Case {
        name: "built for the s3 endpoint",
        carriage: Carriage::Header("s3"),
        served: false,
    },
];

/// One address the deployed stage is reached at: the stage's name, and the verb and path the
/// client sends to the emulator's own endpoint.
struct Addressing {
    stage: &'static str,
    verb: &'static str,
    path: &'static str,
}

/// The addresses every case is driven at: a stage named for the first segment of another
/// service's path space, reached both at a resource path that service also binds and at the
/// stage's own root, plus a stage whose name spells a date the way Lambda's path space opens.
const ADDRESSINGS: &[Addressing] = &[
    Addressing {
        stage: "v1",
        verb: "POST",
        path: "/v1/data-sets",
    },
    Addressing {
        stage: "v1",
        verb: "GET",
        path: "/v1",
    },
    Addressing {
        stage: "2015-03-31",
        verb: "POST",
        path: "/2015-03-31/data-sets",
    },
];

/// An api with a `MOCK` method on its root and on a `data-sets` child, deployed to each stage
/// the addressings above name. Answers the api id.
async fn deployed_api(gateway: &Gateway) -> String {
    let (api, root) = create_api(gateway, "stage-path-collision").await;
    crate::execute_api_data_plane::mock_method(
        gateway,
        &api,
        &root,
        "GET",
        "200",
        json_template(SERVED_BODY),
    )
    .await;
    mock_resource(
        gateway,
        &api,
        &root,
        "data-sets",
        "POST",
        "200",
        json_template(SERVED_BODY),
    )
    .await;
    for stage in ["v1", "2015-03-31"] {
        deploy(gateway, &api, stage).await;
    }
    api
}

/// The `__type` of an error envelope the ROUTER answered, or `None` for a body that is not
/// one — which is how a declined claim is told from an answer this service worded.
fn router_error(body: &str) -> Option<String> {
    serde_json::from_str::<Value>(body)
        .ok()?
        .get("__type")?
        .as_str()
        .map(str::to_owned)
}

/// RULE: a request whose SigV4 credential scope names another service is that service's, so
/// the stage-only addressing — the one that reads a deployed stage out of the path's first
/// segment — does not claim it, however this account's stages are named. A request naming no
/// service, or naming one of this endpoint's own two signing names, is served exactly as
/// before.
#[tokio::test]
async fn another_services_credential_scope_is_not_served_as_a_stage() {
    let gateway = Gateway::new();
    let _api = deployed_api(&gateway).await;

    for addressing in ADDRESSINGS {
        for case in CASES {
            let (path, headers) = match case.carriage {
                Carriage::None => (addressing.path.to_string(), Vec::new()),
                Carriage::Header(signing_name) => (
                    addressing.path.to_string(),
                    vec![("authorization", authorization(signing_name))],
                ),
                Carriage::Presigned(signing_name) => (
                    format!("{}{}", addressing.path, presigned_query(signing_name)),
                    Vec::new(),
                ),
            };
            let borrowed: Vec<(&str, &str)> = headers
                .iter()
                .map(|(name, value)| (*name, value.as_str()))
                .collect();
            let answered = invoke_on_host(
                &gateway,
                EMULATOR_HOST,
                addressing.verb,
                &path,
                &borrowed,
            )
            .await;
            let case_name = format!(
                "{} {} on stage {:?}, {}",
                addressing.verb, addressing.path, addressing.stage, case.name
            );
            if case.served {
                assert_eq!(
                    answered.status, 200,
                    "case {case_name:?}: expected the stage to serve it with 200, got {} \
                     with {:?}",
                    answered.status, answered.body
                );
                assert_eq!(
                    answered.body, SERVED_BODY,
                    "case {case_name:?}: expected the deployed method's body {SERVED_BODY:?}, \
                     got {:?}",
                    answered.body
                );
            } else {
                assert_eq!(
                    answered.status, 404,
                    "case {case_name:?}: expected this service to claim nothing, leaving the \
                     router to answer 404, got {} with {:?}",
                    answered.status, answered.body
                );
                assert_eq!(
                    router_error(&answered.body).as_deref(),
                    Some("UnknownService"),
                    "case {case_name:?}: expected the router's own UnknownService envelope, \
                     got {:?}",
                    answered.body
                );
            }
        }
    }
}

/// RULE: the narrowing is of the addressings that read a bare path segment only — on an
/// address that NAMES one api, the request addressed this plane whatever service its
/// credential scope names, and this plane answers it.
#[tokio::test]
async fn an_api_named_by_the_address_is_served_whatever_the_scope_names() {
    let gateway = Gateway::new();
    let api = deployed_api(&gateway).await;
    let scoped = authorization("dataexchange");
    let headers: &[(&str, &str)] = &[("authorization", scoped.as_str())];

    // The api's own `execute-api` endpoint host, and this emulator's rewriting of that host
    // into the reserved path namespace — the two addressings a client is handed, both of which
    // name the api before anything of the path is read.
    let cases: &[(&str, String, String)] = &[
        (
            "the api's own endpoint host",
            format!("{api}.execute-api.{REGION}.amazonaws.com"),
            "/v1/data-sets".to_string(),
        ),
        (
            "the reserved rewriting of that host",
            EMULATOR_HOST.to_string(),
            format!("/_aws/execute-api/{api}/v1/data-sets"),
        ),
    ];
    for (case, host, path) in cases {
        let answered = invoke_on_host(&gateway, host, "POST", path, headers).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected the stage to serve the request its address names the api \
             of, got {} with {:?}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.body, SERVED_BODY,
            "case {case:?}: expected the deployed method's body {SERVED_BODY:?}, got {:?}",
            answered.body
        );
    }
}
