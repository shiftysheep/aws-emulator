// SPDX-License-Identifier: CC0-1.0

//! The FORM this service names a refused input's error shape in, driven over HTTP through the
//! same router the emulator serves with.
//!
//! RULE under test: `restJson1` carries a failure's error shape in the `x-amzn-errortype`
//! response header, and every HTTP 400 `ValidationException` this control plane answers names
//! that shape in the QUALIFIED form — the shape's name, a `:`, then the locator of the
//! namespace that declares the shape — rather than in the bare name an SDK resolves out of it.
//! The body is untouched: it states the refusal in the shape's own modelled members.
//!
//! The rows differ along what the rule generalises over: WHICH layer refused the request (the
//! boundary that judges the model's own constraints, and a handler's own quota check), WHICH
//! constraint it was refused over (a map's cardinality, a numeric range, an identifier's
//! pattern, the per-resource user-tag quota), WHERE the refused value sat (a body member, a
//! nested member, a path label) and WHICH operation answered.
//!
//! The second half pins the SCOPE: an answer that is not a refused input keeps the header its
//! renderer wrote — a 404, a 409 and a success — so the qualified value is carried by the
//! validation shape alone.

use serde_json::{json, Value};

use crate::resource_policy::tag_resource;
use crate::vpclattice_service_slice::{message_of, Answer, Lattice};

/// The whole value `x-amzn-errortype` carries on a refused input: the shape's name, the
/// separator, and the locator of the namespace that declares the shape — this model's own
/// namespace, which its Smithy shape id carries
/// (`smithy_query(query="service_info")` -> `com.amazonaws.vpclattice#MercuryControlPlane`).
const QUALIFIED_VALIDATION_ERROR_TYPE: &str =
    "ValidationException:http://internal.amazon.com/coral/com.amazonaws.vpclattice/";

/// The shape an SDK resolves out of that value — the text before the separator — which is the
/// error the model declares for every operation of this service (`@httpError 400`).
const VALIDATION_SHAPE: &str = "ValidationException";

/// How many of the caller's own tags one resource may be left carrying, which the handlers
/// apply underneath the modelled ceiling (`user_tag_quota.rs` pins that rule itself).
const USER_TAG_MAX: usize = 50;

/// The modelled `TagMap` ceiling (`smithy_query(query="shape",shape="TagMap")`: `len ..200`),
/// which the boundary refuses a larger map with.
const TAG_MAP_MAX: usize = 200;

/// A VPC identifier of the form `CreateTargetGroup` requires, so a row refused over something
/// else is not also refused over this member.
const A_VPC: &str = "vpc-01234567890abcdef";

/// A tag map holding `count` keys of the caller's own.
fn tags(count: usize) -> Value {
    let map: serde_json::Map<String, Value> = (0..count)
        .map(|index| (format!("key-{index:03}"), json!("v")))
        .collect();
    Value::Object(map)
}

/// One request this service refuses as a 400 `ValidationException`, and which layer refuses it.
struct Refused {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
}

/// Every assertion a refused input owes: the status the model gives the shape, the whole
/// header value, the shape an SDK resolves out of it, and a body that carries the locator
/// nowhere.
fn assert_refused_input(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected the 400 the validation shape carries, got {} / {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_type.as_deref(),
        Some(QUALIFIED_VALIDATION_ERROR_TYPE),
        "case {case:?}: expected the qualified error type, got {:?} / {}",
        answer.error_type,
        answer.body
    );
    assert_eq!(
        answer.error_code.as_deref(),
        Some(VALIDATION_SHAPE),
        "case {case:?}: expected an SDK to resolve the validation shape, got {:?}",
        answer.error_code
    );
    // The locator belongs to the header: it qualifies the shape for a client that reads the
    // whole value, and no member of the body carries it.
    assert!(
        !answer.body.to_string().contains("internal.amazon.com"),
        "case {case:?}: the body must carry no locator, got {}",
        answer.body
    );
    assert!(
        !message_of(case, answer).is_empty(),
        "case {case:?}: the refusal must state a message, got {}",
        answer.body
    );
}

#[tokio::test]
async fn every_refused_input_names_the_validation_shape_in_the_qualified_form() {
    let lattice = Lattice::new();
    // A resource of this service to address the tag call at, created with the whole quota
    // already on it so one more key of the caller's own is past it.
    let held = lattice
        .create_service_network(json!({
            "name": "error-type-form",
            "tags": tags(USER_TAG_MAX),
        }))
        .await;
    assert_eq!(
        held.status, 201,
        "the fixture service network must be created, got {} / {}",
        held.status, held.body
    );
    let held_arn = held.str_field("arn");

    let rows: Vec<Refused> = vec![
        Refused {
            case: "CreateAccessLogSubscription past the modelled tag-map ceiling",
            method: "POST",
            path: "/accesslogsubscriptions".to_string(),
            body: Some(json!({
                "resourceIdentifier": format!("sn-{}", "0".repeat(17)),
                "destinationArn": "arn:aws:s3:::error-type-form",
                "tags": tags(TAG_MAP_MAX + 1),
            })),
        },
        Refused {
            case: "CreateAccessLogSubscription past the user-tag quota",
            method: "POST",
            path: "/accesslogsubscriptions".to_string(),
            body: Some(json!({
                "resourceIdentifier": format!("sn-{}", "0".repeat(17)),
                "destinationArn": "arn:aws:s3:::error-type-form",
                "tags": tags(USER_TAG_MAX + 1),
            })),
        },
        Refused {
            case: "CreateServiceNetwork past the modelled tag-map ceiling",
            method: "POST",
            path: "/servicenetworks".to_string(),
            body: Some(json!({
                "name": "error-type-form-ceiling",
                "tags": tags(TAG_MAP_MAX + 1),
            })),
        },
        Refused {
            case: "CreateRule with a priority below the modelled range",
            method: "POST",
            path: format!(
                "/services/svc-{}/listeners/listener-{}/rules",
                "0".repeat(17),
                "0".repeat(17)
            ),
            body: Some(json!({
                "name": "error-type-form-rule",
                "priority": 0,
                "match": { "httpMatch": { "pathMatch": { "match": { "exact": "/a" } } } },
                "action": { "forward": { "targetGroups": [{ "targetGroupIdentifier": format!("tg-{}", "0".repeat(17)) }] } },
            })),
        },
        Refused {
            case: "CreateTargetGroup with a nested member outside its modelled range",
            method: "POST",
            path: "/targetgroups".to_string(),
            body: Some(json!({
                "name": "error-type-form-tg",
                "type": "IP",
                "config": {
                    "protocol": "HTTP",
                    "vpcIdentifier": A_VPC,
                    "healthCheck": { "enabled": true, "healthCheckIntervalSeconds": 0 },
                },
            })),
        },
        Refused {
            case: "GetServiceNetwork with a path label outside its modelled pattern",
            method: "GET",
            path: "/servicenetworks/not-an-identifier".to_string(),
            body: None,
        },
    ];

    for row in rows {
        let answer = lattice.call(row.method, &row.path, row.body).await;
        assert_refused_input(row.case, &answer);
    }

    // The tag call, whose refusal is the handler's own quota read over the set the write would
    // leave: the same form, at an operation whose resource is addressed by a path label.
    let refused = tag_resource(
        &lattice,
        &held_arn,
        &[("key-over".to_string(), "v".to_string())],
    )
    .await;
    assert_refused_input("TagResource past the user-tag quota", &refused);
}

#[tokio::test]
async fn an_answer_that_is_not_a_refused_input_keeps_the_header_its_renderer_wrote() {
    let lattice = Lattice::new();
    let created = lattice
        .create_service_network(json!({ "name": "error-type-form-scope" }))
        .await;
    assert_eq!(
        (created.status, created.error_type.as_deref()),
        (201, None),
        "case a created resource: expected a 201 naming no error shape, got {} / {}",
        created.status,
        created.body
    );

    // A resource nothing holds: the modelled 404, whose shape is named bare.
    let absent = lattice
        .get_service_network(&format!("sn-{}", "0".repeat(17)))
        .await;
    assert_eq!(
        (absent.status, absent.error_type.as_deref()),
        (404, Some("ResourceNotFoundException")),
        "case a resource nothing holds: expected the bare not-found shape, got {} / {}",
        absent.status,
        absent.body
    );

    // The name the first create took: the modelled 409, whose shape is named bare too, and
    // whose body states the conflict in that shape's own modelled members.
    let duplicate = lattice
        .create_service_network(json!({ "name": "error-type-form-scope" }))
        .await;
    assert_eq!(
        (duplicate.status, duplicate.error_type.as_deref()),
        (409, Some("ConflictException")),
        "case a name already in the account: expected the bare conflict shape, got {} / {}",
        duplicate.status,
        duplicate.body
    );
    assert!(
        duplicate.body.get("resourceType").is_some(),
        "case a name already in the account: the body keeps the shape's modelled members, got \
         {}",
        duplicate.body
    );
}
