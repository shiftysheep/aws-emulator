// SPDX-License-Identifier: CC0-1.0

//! The AUTHENTICATION the service's on-disk model declares, asserted against the model
//! file itself.
//!
//! A model refresh rewrites `smithy-model/com-amazonaws-sagemaker-sagemaker.json`
//! wholesale, and the wire-signing requirement of every operation is read off that file:
//! the service shape's auth scheme, and whatever an operation declares to override it. A
//! refresh that dropped the scheme, or marked an operation as needing no credentials,
//! would silently stop the emulator from requiring a signature on it.
//!
//! So this suite pins the set three ways: the service's declared scheme, the operations that
//! waive it (none of the operations the service binds does, whatever a refresh makes that
//! set), and — because a scheme list that is non-empty but names a WEAKER scheme passes both
//! of those while still letting a caller in without an AWS signature — the scheme every
//! operation RESOLVES to, operation override and service default together. It reads the
//! shipped model rather than restating it, so a later refresh that changes the set fails here
//! and is reviewed deliberately instead of landing unnoticed.
//!
//! It is also the only READABLE record of this model's authentication: the shipped JSON is
//! one line of several megabytes, which a reader pages through rather than greps, so a
//! review of a refresh reads the scheme off the assertions below and off their outcome
//! rather than off the file.

use std::collections::BTreeSet;

use serde_json::Value;

/// The model as shipped, read from the crate's own source tree at run time — the file
/// `build.rs` renders the service from. Read rather than embedded, so the test binary does
/// not carry a second copy of it.
fn model_json() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-sagemaker-sagemaker.json"
    );
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("case {path}: the shipped model reads, got {error}"))
}

/// The trait id of the signing scheme AWS services authenticate with, and the one
/// `smithy_query(query="service_info")` reports for this service (`authSchemes: [sigv4]`).
const SIGV4_TRAIT: &str = "aws.auth#sigv4";

/// The trait an operation carries to say a caller may reach it WITHOUT credentials, and
/// the trait that names an explicit scheme list — an empty list waives signing too.
const OPTIONAL_AUTH_TRAIT: &str = "smithy.api#optionalAuth";
const AUTH_TRAIT: &str = "smithy.api#auth";

/// Every trait that, carried by a shape, puts an authentication scheme on that shape's
/// candidate list: the Smithy specification's own authentication traits
/// (`httpBasicAuth`, `httpDigestAuth`, `httpBearerAuth`, `httpApiKeyAuth`, `noAuth`) beside
/// the two AWS signing ones. A service that swapped sigv4 for one of these, or an operation
/// that named one in its own `@auth` list, would be weakening the scheme rather than removing
/// it, which is what the resolved-scheme rule below is for.
const AUTH_SCHEME_TRAITS: &[&str] = &[
    "aws.auth#sigv4",
    "aws.auth#sigv4a",
    "smithy.api#httpApiKeyAuth",
    "smithy.api#httpBasicAuth",
    "smithy.api#httpBearerAuth",
    "smithy.api#httpDigestAuth",
    "smithy.api#noAuth",
];

/// The model as shipped, parsed. Shared with the suites that read other parts of the shipped
/// model, so the crate has ONE way to reach it.
pub(crate) fn model() -> Value {
    serde_json::from_str(&model_json()).expect("the shipped model is JSON")
}

/// The model's shape map.
fn shapes() -> serde_json::Map<String, Value> {
    let model = model();
    model["shapes"]
        .as_object()
        .expect("the model declares a shape map")
        .clone()
}

/// The scheme ids a `smithy.api#auth` list on `traits` names, if it carries one at all.
fn declared_scheme_list(traits: Option<&serde_json::Map<String, Value>>) -> Option<BTreeSet<String>> {
    let list = traits?.get(AUTH_TRAIT)?;
    let schemes = list
        .as_array()
        .unwrap_or_else(|| panic!("case {AUTH_TRAIT}: the trait is a list, got {list}"));
    Some(
        schemes
            .iter()
            .map(|scheme| scheme.as_str().unwrap_or_default().to_string())
            .collect(),
    )
}

/// The one service shape the model declares, as `(id, shape)`.
fn service_shape(shapes: &serde_json::Map<String, Value>) -> (String, Value) {
    let services: Vec<(&String, &Value)> = shapes
        .iter()
        .filter(|(_, shape)| shape["type"] == "service")
        .collect();
    assert_eq!(
        services.len(),
        1,
        "case service-shape-count: expected exactly one service shape, got {:?}",
        services.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>()
    );
    (services[0].0.clone(), services[0].1.clone())
}

/// RULE: the service shape declares the sigv4 scheme, and names a non-empty scheme list
/// wherever it names one at all — so every request this emulator serves is one the
/// framework requires a signature for.
#[test]
fn the_service_shape_declares_its_signing_scheme() {
    let shapes = shapes();
    let (id, service) = service_shape(&shapes);
    let traits = service["traits"]
        .as_object()
        .unwrap_or_else(|| panic!("case {id}: the service shape must carry traits"));
    assert!(
        traits.contains_key(SIGV4_TRAIT),
        "case {id}: the service must declare {SIGV4_TRAIT}, got the traits {:?}",
        traits.keys().collect::<Vec<_>>()
    );
    assert!(
        !traits.contains_key(OPTIONAL_AUTH_TRAIT),
        "case {id}: the service must not waive authentication, got the traits {:?}",
        traits.keys().collect::<Vec<_>>()
    );
    if let Some(auth) = traits.get(AUTH_TRAIT) {
        let schemes = auth
            .as_array()
            .unwrap_or_else(|| panic!("case {id}: {AUTH_TRAIT} is a list, got {auth}"));
        assert!(
            !schemes.is_empty(),
            "case {id}: an empty {AUTH_TRAIT} list would waive signing, got {auth}"
        );
    }
}

/// RULE: no operation of this service overrides the service's scheme with one that needs
/// no credentials — neither by carrying `@optionalAuth` nor by declaring an empty `@auth`
/// list. The set of waiving operations is pinned EMPTY, so a refresh that adds one is
/// reviewed rather than silently served unsigned.
#[test]
fn no_operation_waives_the_services_signing_scheme() {
    let shapes = shapes();
    let operations: Vec<(&String, &Value)> = shapes
        .iter()
        .filter(|(_, shape)| shape["type"] == "operation")
        .collect();
    assert!(
        !operations.is_empty(),
        "case operation-count: the model must declare operations to check"
    );

    let waiving: Vec<&str> = operations
        .iter()
        .filter(|(_, shape)| {
            let Some(traits) = shape.get("traits").and_then(Value::as_object) else {
                return false;
            };
            traits.contains_key(OPTIONAL_AUTH_TRAIT)
                || traits
                    .get(AUTH_TRAIT)
                    .and_then(Value::as_array)
                    .is_some_and(|schemes| schemes.is_empty())
        })
        .map(|(id, _)| id.as_str())
        .collect();
    assert!(
        waiving.is_empty(),
        "case waiving-operations: no operation may waive the service's signing scheme, \
         got {waiving:?}"
    );
}

/// RULE: every operation the model declares RESOLVES to the one scheme the service declares —
/// `aws.auth#sigv4` and nothing else — whether it inherits the service's candidate list or
/// overrides it with an `@auth` list of its own. The two rules above catch a scheme that is
/// removed or waived; this one catches a scheme that is SWAPPED, which a non-empty `@auth`
/// list naming anonymous access or a password scheme does while passing both of them. Every
/// operation the refreshed model declares is a row.
#[test]
fn every_operation_resolves_to_the_services_signing_scheme() {
    let shapes = shapes();
    let sigv4: BTreeSet<String> = [SIGV4_TRAIT.to_string()].into_iter().collect();

    let (service_id, service) = service_shape(&shapes);
    let service_traits = service["traits"]
        .as_object()
        .unwrap_or_else(|| panic!("case {service_id}: the service shape must carry traits"))
        .clone();

    // What the service puts on the candidate list: its own `@auth` list where it names one,
    // otherwise the authentication-scheme traits it carries.
    let service_schemes = declared_scheme_list(Some(&service_traits)).unwrap_or_else(|| {
        AUTH_SCHEME_TRAITS
            .iter()
            .filter(|scheme| service_traits.contains_key(**scheme))
            .map(|scheme| (*scheme).to_string())
            .collect()
    });
    assert_eq!(
        service_schemes, sigv4,
        "case {service_id}: the service must resolve to {sigv4:?}, got {service_schemes:?} \
         from the traits {:?}",
        service_traits.keys().collect::<Vec<_>>()
    );

    let operations: Vec<(&String, &Value)> = shapes
        .iter()
        .filter(|(_, shape)| shape["type"] == "operation")
        .collect();
    assert!(
        !operations.is_empty(),
        "case operation-count: the model must declare operations to check"
    );

    for (id, operation) in operations {
        let traits = operation.get("traits").and_then(Value::as_object);
        assert!(
            traits.is_none_or(|carried| !carried.contains_key(OPTIONAL_AUTH_TRAIT)),
            "case {id}: the operation must not waive authentication, got the traits {:?}",
            traits.map(|carried| carried.keys().collect::<Vec<_>>())
        );
        let resolved = declared_scheme_list(traits).unwrap_or_else(|| service_schemes.clone());
        assert_eq!(
            resolved, sigv4,
            "case {id}: the operation must resolve to {sigv4:?}, got {resolved:?}"
        );
    }
}
