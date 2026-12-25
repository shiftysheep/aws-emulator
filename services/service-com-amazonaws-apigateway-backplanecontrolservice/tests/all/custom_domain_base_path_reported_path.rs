// SPDX-License-Identifier: CC0-1.0

//! WHAT a call served through a REST CUSTOM DOMAIN NAME reports as its own request path, and
//! WHICH api answered it — read off the wire, on the address the record published, with two
//! apis behind one name.
//!
//! RULE under test, one level above any one record:
//!
//! > `$context.path` is "the request path" — the target the CLIENT SENT to the endpoint that
//! > served it. On the api's own `execute-api` endpoint that target carries the stage ("for a
//! > non-proxy request URL of
//! > `https://{rest-api-id}.execute-api.{region}.amazonaws.com/{stage-name}/root/child`, the
//! > `$context.path` value is `/{stage-name}/root/child`"). On a custom domain name the client
//! > addresses the DOMAIN: which api and which stage serve the request are read out of that
//! > record's own base path mappings, so no client of one ever spells a stage, and the path
//! > such a call reports is the base path the mapping matched plus whatever follows it — with
//! > no stage segment and no query string in it. Which api answers is the MAPPING's to decide,
//! > not the reported path's.
//!
//! Why it matters: `$context.path` reaches clients through mapping templates, proxy events
//! (`requestContext.path`) and access-log formats. A stage segment inserted into it names a
//! path that is not served on the custom domain at all, and it makes a base path spelled like
//! the mapped stage indistinguishable from the stage prefix — so a client that builds links,
//! routes, authorizes or analyses logs from the value routes itself somewhere AWS does not.
//!
//! The rows differ along what the rule generalises over: WHICH mapping answers (the `(none)`
//! spelling that answers every path no base path claims, and two named base paths — one of
//! them spelled exactly like the mapped STAGE, the collision the stage prefix would hide),
//! WHICH api the matched mapping names (two apis behind one domain name), how deep the path
//! under the base path is (nothing, one segment, a nested resource, a parameterised one),
//! whether a query string follows it, and — as the control — the same api reached on its own
//! `execute-api` endpoint, where the target does carry the stage.
//!
//! The sibling `custom_domain_reported_request_path` suite spans the ADDRESSINGS one api is
//! reached by; this one spans the mappings and the apis behind one name, driven end to end
//! over a real socket on the published address.
//!
//! Nothing is staged in a store: both apis, their methods, the domain name and every mapping
//! are created through this service's own API, and each value is read back out of a `MOCK`
//! integration's response template — the one integration type that needs no backend — so a
//! value the serving did not resolve cannot pass.

use serde_json::{json, Value};

use crate::base_path_mapping::create_mapping;
use crate::custom_domain_arrival::{body_of, exchange, plain_get};
use crate::domain_name_collection::created_domain;
use crate::execute_api_data_plane::{deploy, invoke, mock_method, mock_resource};
use crate::regional_custom_domain_front_door::assert_publishes_its_own_address;
use crate::rest_api_lifecycle::{create_api, create_resource, string_member, Gateway};

/// The stage both apis are deployed to — a name no client of the custom domain name spells,
/// which is what makes a reported path carrying it a defect.
const STAGE: &str = "live";

/// The custom domain name both apis are fronted by.
const DOMAIN_NAME: &str = "two-apis.basepath.example.com";

/// The first label of that name, which `$context.domainPrefix` reports.
const DOMAIN_PREFIX: &str = "two-apis";

/// The base paths the record maps: the spelling that answers every path no base path claims
/// ("specify '(none)' if you do not want callers to specify any base path name after the
/// domain name", `BasePathMapping$basePath`), a named one, and one spelled exactly like
/// [`STAGE`].
const UNCLAIMED_BASE_PATH: &str = "(none)";
const NAMED_BASE_PATH: &str = "v2";
const STAGE_NAMED_BASE_PATH: &str = STAGE;

/// How each api names itself in the document its methods answer, so a row's answer says which
/// api the matched mapping sent it to.
const API_A: &str = "A";
const API_B: &str = "B";

/// The response template every method of both apis answers with: the call's own `$context`
/// values, so what a client reads back is what the serving resolved.
fn echo_template(api: &str) -> Value {
    let document = format!(
        "{{\"api\":\"{api}\",\"domainName\":\"$context.domainName\",\
         \"domainPrefix\":\"$context.domainPrefix\",\"path\":\"$context.path\",\
         \"resourcePath\":\"$context.resourcePath\",\"stage\":\"$context.stage\"}}"
    );
    json!({ "application/json": document })
}

/// WHICH api a row's answer has to come from.
#[derive(Clone, Copy, Debug)]
enum Answering {
    /// The api the `(none)` mapping names.
    A,
    /// The api both named base paths name.
    B,
}

/// One request this suite sends to the published address.
struct Row {
    case: &'static str,
    /// The target the client sends to the custom domain name.
    asked_for: &'static str,
    answering: Answering,
    /// The `$context.path` the call has to report: the target as received, query excluded.
    path: &'static str,
    /// The `$context.resourcePath` it has to report: the template the deployment matched.
    resource_path: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "one segment under the (none) mapping",
        asked_for: "/x",
        answering: Answering::A,
        path: "/x",
        resource_path: "/x",
    },
    Row {
        case: "a nested resource under the (none) mapping",
        asked_for: "/x/deeper",
        answering: Answering::A,
        path: "/x/deeper",
        resource_path: "/x/deeper",
    },
    Row {
        case: "a parameterised resource under the (none) mapping",
        asked_for: "/things/7",
        answering: Answering::A,
        path: "/things/7",
        resource_path: "/things/{id}",
    },
    Row {
        case: "a query string under the (none) mapping, which the path does not carry",
        asked_for: "/x?page=2&page=3",
        answering: Answering::A,
        path: "/x",
        resource_path: "/x",
    },
    Row {
        case: "one segment under the named base path, which names the other api",
        asked_for: "/v2/x",
        answering: Answering::B,
        path: "/v2/x",
        resource_path: "/x",
    },
    Row {
        case: "a parameterised resource under the named base path",
        asked_for: "/v2/things/7",
        answering: Answering::B,
        path: "/v2/things/7",
        resource_path: "/things/{id}",
    },
    Row {
        case: "the named base path itself, which is the mapped stage's root",
        asked_for: "/v2",
        answering: Answering::B,
        path: "/v2",
        resource_path: "/",
    },
    Row {
        // The collision a stage segment in the reported path would hide: this target is what
        // the api under the `(none)` mapping would report for `/x` if the stage were prefixed,
        // and it is a DIFFERENT request — one the base path spelled like the stage answers,
        // from the other api.
        case: "a base path spelled exactly like the mapped stage",
        asked_for: "/live/x",
        answering: Answering::B,
        path: "/live/x",
        resource_path: "/x",
    },
];

/// RULE: a call served through a custom domain name reports the target the client sent to that
/// domain — the matched base path included, the stage excluded and the query string excluded —
/// beside the domain name it arrived on and the stage its mapping named, and the api that
/// answers is the one the matched mapping names.
#[tokio::test]
async fn a_call_on_a_custom_domain_reports_the_target_the_client_sent() {
    let gateway = Gateway::new();
    let api_a = deployed(&gateway, "reported-path-api-a", API_A).await;
    let api_b = deployed(&gateway, "reported-path-api-b", API_B).await;

    let created = created_domain(
        &gateway,
        DOMAIN_NAME,
        json!({ "endpointConfiguration": { "types": ["REGIONAL"] } }),
    )
    .await;
    let published = string_member(&created, "regionalDomainName", DOMAIN_NAME);
    assert_publishes_its_own_address(
        &format!("CreateDomainName({DOMAIN_NAME:?})"),
        &gateway,
        DOMAIN_NAME,
        &published,
    );
    // The `(none)` mapping in front of one api and both named base paths in front of the
    // other, so WHICH api answered says which mapping the request matched.
    for (base_path, api) in [
        (UNCLAIMED_BASE_PATH, &api_a),
        (NAMED_BASE_PATH, &api_b),
        (STAGE_NAMED_BASE_PATH, &api_b),
    ] {
        let answer = create_mapping(
            &gateway,
            DOMAIN_NAME,
            json!({ "basePath": base_path, "restApiId": api, "stage": STAGE }),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "setup CreateBasePathMapping({base_path:?}): expected 201, got {} with {:?}",
            answer.status, answer.body
        );
    }

    for row in ROWS {
        let case = row.case;
        let answer = exchange(case, &published, &plain_get(DOMAIN_NAME, row.asked_for)).await;
        assert!(
            answer.starts_with("HTTP/1.1 200"),
            "case {case:?}: expected the mapped stage to serve {:?}, got {answer:?}",
            row.asked_for
        );
        let reported = reported_document(case, body_of(&answer));
        let expected = match row.answering {
            Answering::A => API_A,
            Answering::B => API_B,
        };
        assert_reported(case, &reported, "api", expected);
        assert_reported(case, &reported, "path", row.path);
        assert_reported(case, &reported, "resourcePath", row.resource_path);
        // The stage the matched mapping named still serves the call and is still reported: it
        // is the PATH that carries no stage, not the call.
        assert_reported(case, &reported, "stage", STAGE);
        // And the endpoint the request arrived at is the custom domain name, whose first label
        // is the prefix reported beside it.
        assert_reported(case, &reported, "domainName", DOMAIN_NAME);
        assert_reported(case, &reported, "domainPrefix", DOMAIN_PREFIX);
    }

    // The control: the SAME api on its own `execute-api` endpoint, where the target the client
    // sends does carry the stage — so the rule above is about the endpoint a call reached and
    // not a blanket removal of a segment.
    let case = "the same resource on the api's own execute-api endpoint";
    let answered = invoke(&gateway, &api_a, "GET", &format!("/{STAGE}/x"), &[]).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected the stage to serve its own endpoint, got {} with {:?}",
        answered.status, answered.body
    );
    let reported = reported_document(case, &answered.body);
    assert_reported(case, &reported, "api", API_A);
    assert_reported(case, &reported, "path", &format!("/{STAGE}/x"));
    assert_reported(case, &reported, "resourcePath", "/x");
    assert_reported(case, &reported, "stage", STAGE);
}

/// One api of this suite: a root `GET`, `GET /x`, a nested `GET /x/deeper` and a
/// parameterised `GET /things/{id}`, each behind a `MOCK` integration that echoes the call's
/// own `$context` and names `api`, deployed to [`STAGE`]. Answers the api id.
async fn deployed(gateway: &Gateway, name: &str, api_name: &str) -> String {
    let (api, root) = create_api(gateway, name).await;
    let template = echo_template(api_name);
    mock_method(gateway, &api, &root, "GET", "200", template.clone()).await;
    let x = mock_resource(gateway, &api, &root, "x", "GET", "200", template.clone()).await;
    mock_resource(gateway, &api, &x, "deeper", "GET", "200", template.clone()).await;
    let things = create_resource(gateway, &api, &root, "things").await;
    let things = string_member(&things, "id", "CreateResource(things)");
    mock_resource(gateway, &api, &things, "{id}", "GET", "200", template).await;
    deploy(gateway, &api, STAGE).await;
    api
}

/// The document a row read back, as JSON.
fn reported_document(case: &str, body: &str) -> Value {
    serde_json::from_str(body).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the mapped response to be JSON, got {body:?} ({error})")
    })
}

/// Assert that `reported` carries `expected` under `member`.
fn assert_reported(case: &str, reported: &Value, member: &str, expected: &str) {
    let got = reported.get(member).and_then(Value::as_str);
    assert_eq!(
        got,
        Some(expected),
        "case {case:?}: expected the call to report {member} {expected:?}, got {got:?} in \
         {reported:?}"
    );
}
