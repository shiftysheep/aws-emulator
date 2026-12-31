// SPDX-License-Identifier: CC0-1.0

//! The WIRE FORM of the web-function response envelope: the one shape
//! `CreateWebFunction`, `GetWebFunction` and `ListWebFunctions` assemble from the stored
//! record, member for member.
//!
//! RULE, for every instant: a member whose model declares `@timestampFormat("date-time")`
//! is a JSON STRING in RFC 3339 date-time form, never the epoch-seconds number the
//! `restJson1` protocol defaults to. Every timestamp of this model targets one shape that
//! declares it (source: `smithy_query(query="shape", shape="DateTime")`), so the rule holds
//! for a function's `createdAt`/`updatedAt`, a revision's `createdAt` and an endpoint's two,
//! wherever they are reported.
//!
//! RULE, for a function's two instants: a function that has been created and never updated
//! reports `updatedAt` EQUAL to `createdAt` — a create is one write, so there is one instant
//! to report for both.
//!
//! RULE, for the state a create reports: the state and `stateReason` are the ones the
//! function this create resolves to is IN — `Active` ("the function is ready to use") with
//! the reason that matches it — rather than a transient state nothing is waiting on.
//!
//! RULE, for a revision's identity: a `revisionId` is minted in this API's own family,
//! `rev-` and a short alphanumeric suffix, and the `revisionArn` is derived from that same
//! value, so the id a response reports and the id its ARN ends in are one.
//!
//! RULE, for an endpoint's published address: `domainName` is "the domain name assigned to the
//! endpoint" (source: `smithy_query(query="shape", shape="DomainName")`), which a client reads
//! off the endpoint and DIALS — so it is the one address this emulator answers that endpoint
//! at, the `host:port` of its own listener.
//!
//! Everything is read off the wire, and the rows span what each rule generalises over: which
//! of the three operations reports the envelope, whether the create carries a revision, an
//! endpoint or neither, the endpoint and auth types, and the form of the function's name.

use std::collections::BTreeSet;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};

use service_com_amazonaws_lambdaweb_lambdaweb::state::{
    is_a_published_endpoint_domain, FUNCTION_ACTIVE_REASON, REVISION_ID_PREFIX,
};

use super::web_function_lifecycle::{build_config, role_arn, Emulator, Reply};

/// The Region every call here signs with.
const REGION: &str = "us-east-1";

/// One create under test: the function it mints and what the request asks for beside it.
struct CreateCase {
    case: &'static str,
    function: &'static str,
    /// Whether the request carries a `revisionConfig`, and so whether the answer reports a
    /// `revision` summary of its own.
    with_revision: bool,
    /// The `endpointConfig` the request carries, and `None` for a create that asks for no
    /// endpoint: `(endpointName, endpointType, authType)`.
    endpoint: Option<(&'static str, &'static str, &'static str)>,
}

/// The table: the three shapes a create of this API takes, over the endpoint and auth types
/// and the forms a function name is written in.
const CREATES: [CreateCase; 5] = [
    CreateCase {
        case: "a function alone",
        function: "wire-bare",
        with_revision: false,
        endpoint: None,
    },
    CreateCase {
        case: "a function with its initial revision",
        function: "wire_with_revision",
        with_revision: true,
        endpoint: None,
    },
    CreateCase {
        case: "a function with a home-region endpoint",
        function: "wire-home-region",
        with_revision: true,
        endpoint: Some(("prod", "HomeRegion", "IamAuth")),
    },
    CreateCase {
        case: "a function with an application-managed endpoint",
        function: "WireApplicationManaged",
        with_revision: true,
        endpoint: Some(("edge", "HomeRegion", "ApplicationManaged")),
    },
    CreateCase {
        case: "a function whose endpoint name carries an underscore",
        function: "wire-underscored",
        with_revision: true,
        endpoint: Some(("my_endpoint", "HomeRegion", "IamAuth")),
    },
];

/// The request body one row sends.
fn create_body(row: &CreateCase) -> Value {
    let mut body = json!({ "functionName": row.function });
    if row.with_revision {
        body["revisionConfig"] = json!({
            "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
            "serviceConfig": { "executionRoleArn": role_arn(row.function) },
        });
    }
    if let Some((endpoint_name, endpoint_type, auth_type)) = row.endpoint {
        body["endpointConfig"] = json!({
            "endpointName": endpoint_name,
            "endpointType": endpoint_type,
            "authType": auth_type,
        });
    }
    body
}

/// The instant `member` of `object` names, asserting that it is carried as a date-time
/// STRING and not as the epoch-seconds number the protocol defaults to.
fn date_time(object: &Value, member: &str, case: &str) -> DateTime {
    let value = object
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} member, got {object:?}"));
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {member} as an RFC 3339 date-time string, got {value:?}"
        )
    });
    assert!(
        text.ends_with('Z'),
        "case {case:?}: expected {member} in UTC, got {text:?}"
    );
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: expected {member} to parse as a date-time, got {text:?}: {error}")
    })
}

/// Whether `value` is an identifier of the family this API mints a revision under: the
/// prefix and a non-empty suffix of lowercase letters and digits alone.
fn is_a_revision_id(value: &str) -> bool {
    let Some(suffix) = value.strip_prefix(REVISION_ID_PREFIX) else {
        return false;
    };
    !suffix.is_empty()
        && suffix
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
}

/// Every member of a function-shaped object that carries an instant, asserted to be a
/// date-time string — and `updatedAt` asserted EQUAL to `createdAt`, which is what a
/// function that has been created and never updated reports.
fn assert_function_instants(object: &Value, case: &str) {
    let created_at = date_time(object, "createdAt", case);
    let updated_at = date_time(object, "updatedAt", case);
    assert_eq!(
        created_at, updated_at,
        "case {case:?}: a never-updated function reports updatedAt equal to createdAt, got \
         {object:?}"
    );
}

/// RULE: every instant the web-function envelope carries is an RFC 3339 date-time string on
/// every operation that reports one; a never-updated function's `updatedAt` is its
/// `createdAt`; a create reports the settled state and the reason that matches it; a
/// revision's id is of this API's own family and its ARN is derived from that same id; and
/// an endpoint's `domainName` is an address this emulator answers it at.
#[tokio::test]
async fn the_web_function_envelope_carries_the_modelled_wire_forms() {
    let emulator = Emulator::new();
    let mut created_names: BTreeSet<String> = BTreeSet::new();
    let mut revision_ids: BTreeSet<String> = BTreeSet::new();

    for row in &CREATES {
        let case = row.case;
        let created = emulator
            .send("PUT", "/web-functions", REGION, Some(create_body(row)))
            .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: CreateWebFunction expected 202, got {} with {:?}",
            created.status, created.body
        );
        created_names.insert(row.function.to_string());

        // The function's own two instants, and the state the create settled.
        assert_function_instants(&created.body, case);
        assert_eq!(
            created.string("state").as_deref(),
            Some("Active"),
            "case {case:?}: expected the settled state, got {:?}",
            created.body
        );
        assert_eq!(
            created.string("stateReason").as_deref(),
            Some(FUNCTION_ACTIVE_REASON),
            "case {case:?}: expected the reason that matches the state, got {:?}",
            created.body
        );

        // The initial revision: its instant, the family its id is minted in, and the ARN
        // derived from that id.
        let revision = created.field("revision").cloned();
        assert_eq!(
            revision.is_some(),
            row.with_revision,
            "case {case:?}: expected a revision summary {}, got {:?}",
            row.with_revision,
            created.body
        );
        let mut initial_revision_id = None;
        if let Some(revision) = &revision {
            date_time(revision, "createdAt", case);
            let revision_id = revision
                .get("revisionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                is_a_revision_id(&revision_id),
                "case {case:?}: expected a {REVISION_ID_PREFIX} identifier, got {revision_id:?}"
            );
            assert!(
                revision_ids.insert(revision_id.clone()),
                "case {case:?}: every revision carries an id of its own, got {revision_id:?} \
                 among {revision_ids:?}"
            );
            let revision_arn = revision
                .get("revisionArn")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                revision_arn.ends_with(&format!("/revision/{revision_id}")),
                "case {case:?}: expected the ARN to be derived from the id {revision_id:?}, got \
                 {revision_arn:?}"
            );
            initial_revision_id = Some(revision_id);
        }

        // The initial endpoint: its two instants, the name it publishes, and the revision
        // it serves — which is the one the same answer reports.
        let endpoint = created.field("endpoint").cloned();
        assert_eq!(
            endpoint.is_some(),
            row.endpoint.is_some(),
            "case {case:?}: expected an endpoint summary {}, got {:?}",
            row.endpoint.is_some(),
            created.body
        );
        if let Some(endpoint) = &endpoint {
            date_time(endpoint, "createdAt", case);
            date_time(endpoint, "updatedAt", case);
            let domain_name = endpoint
                .get("domainName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                is_a_published_endpoint_domain(&domain_name),
                "case {case:?}: expected a domainName of the modelled form this emulator \
                 answers the endpoint under, got {domain_name:?}"
            );
            let served = endpoint
                .get("revisionWeights")
                .and_then(Value::as_array)
                .and_then(|weights| weights.first())
                .and_then(|weight| weight.get("revisionId"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                Some(&served),
                initial_revision_id.as_ref(),
                "case {case:?}: the endpoint serves the revision this create reports, got \
                 {endpoint:?}"
            );
        }

        // The READ of the same function reports the same envelope, in the same forms.
        let read = emulator
            .send(
                "GET",
                &format!("/web-functions/{}", row.function),
                REGION,
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetWebFunction expected 200, got {} with {:?}",
            read.status, read.body
        );
        assert_function_instants(&read.body, case);
        assert_eq!(
            read.field("createdAt"),
            created.field("createdAt"),
            "case {case:?}: the read reports the instant the create fixed, got {:?}",
            read.body
        );
    }

    // The LISTING reports one summary per stored function, each carrying its instants in the
    // same form — the member a client reads the element by.
    let listed = emulator
        .send("POST", "/web-functions", REGION, Some(json!({})))
        .await;
    assert_eq!(
        listed.status, 200,
        "ListWebFunctions expected 200, got {} with {:?}",
        listed.status, listed.body
    );
    let functions = listed
        .field("functions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        functions
            .iter()
            .filter_map(|summary| summary.get("functionName"))
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect::<BTreeSet<String>>(),
        created_names,
        "the listing reports every created function, got {:?}",
        listed.body
    );
    for summary in &functions {
        let case = summary
            .get("functionName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_function_instants(summary, &case);
        assert_eq!(
            summary.get("state").and_then(Value::as_str),
            Some("Active"),
            "case {case:?}: the listing reports the settled state, got {summary:?}"
        );
    }
}

/// RULE: the forms above are the stored record's, not the create response's — so a reader
/// that comes back later reports the same instants, the same revision id and the same
/// published name, in the same forms.
///
/// The rows are the readers of each resource: the endpoint read, the revision read and the
/// two listings beside them.
#[tokio::test]
async fn every_reader_reports_the_stored_record_in_the_same_forms() {
    let emulator = Emulator::new();
    let function = "wire-readers";
    let created = emulator
        .send(
            "PUT",
            "/web-functions",
            REGION,
            Some(json!({
                "functionName": function,
                "revisionConfig": {
                    "buildConfig": build_config("nodejs24.x", "demo-bucket", "app.zip", None),
                    "serviceConfig": { "executionRoleArn": role_arn(function) },
                },
                "endpointConfig": {
                    "endpointName": "prod",
                    "endpointType": "HomeRegion",
                    "authType": "IamAuth",
                },
            })),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "CreateWebFunction expected 202, got {} with {:?}",
        created.status, created.body
    );
    let revision_id = created
        .field("revision")
        .and_then(|revision| revision.get("revisionId"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let domain_name = created
        .field("endpoint")
        .and_then(|endpoint| endpoint.get("domainName"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // (case, the request the reader makes, where in its answer the object sits)
    //
    // `ListWebFunctionEndpoints` is not among them: it is still a scaffold in this
    // emulator (it answers `501`), and implementing it belongs to its own issue.
    let readers: [(&str, &str, &str, Option<&str>); 3] = [
        (
            "the endpoint read",
            "GET",
            "/web-functions/wire-readers/endpoints/prod",
            None,
        ),
        (
            "the revision read",
            "GET",
            "/web-functions/wire-readers/revisions/",
            None,
        ),
        (
            "the revision listing",
            "POST",
            "/web-functions/wire-readers/list-revisions",
            Some("revisions"),
        ),
    ];
    for (case, method, path, collection) in readers {
        let path = match case {
            "the revision read" => format!("{path}{revision_id}"),
            _ => path.to_string(),
        };
        let body = match method {
            "POST" => Some(json!({})),
            _ => None,
        };
        let reply: Reply = emulator.send(method, &path, REGION, body).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200, got {} with {:?}",
            reply.status, reply.body
        );
        let object = match collection {
            Some(name) => reply
                .field(name)
                .and_then(Value::as_array)
                .and_then(|entries| entries.first())
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: expected one entry, got {:?}", reply.body)),
            None => reply.body.clone(),
        };
        date_time(&object, "createdAt", case);
        if object.get("updatedAt").is_some() {
            date_time(&object, "updatedAt", case);
        }
        if let Some(reported) = object.get("revisionId").and_then(Value::as_str) {
            assert_eq!(
                reported, revision_id,
                "case {case:?}: expected the stored revision id, got {object:?}"
            );
        }
        if let Some(reported) = object.get("domainName").and_then(Value::as_str) {
            assert_eq!(
                reported, domain_name,
                "case {case:?}: expected the stored published name, got {object:?}"
            );
        }
    }
}
