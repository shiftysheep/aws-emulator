// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for DataZone designations.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router, with only the response body as evidence — and reuses the `Emulator` harness
//! from [`crate::harness`], so nothing here reaches into `crate::state` and a handler
//! answering from a hardcoded value would fail.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. `CreateDesignation` mints a designation under a persisted, available domain and stores
//!    the whole record, so `GetDesignation` reports exactly what was stored: the policy text
//!    verbatim, the `USER_CREATED` type, the creating user and the protection the request
//!    asked for (or the default the model declares for a request that asks nothing).
//! 2. A designation policy grants PERMISSION GROUPS: it has to be Cedar policy text that
//!    permits, and every action it permits has to be a permission group's group-wide
//!    `AllActions` action. A policy that permits an action outside the permission groups — a
//!    single operation, or every action there is — is refused with the modelled
//!    `ValidationException` and nothing is stored.
//! 3. A designation NAME is unique within its domain, and only within it.
//! 4. The documented prerequisites are enforced against the store: the caller holds a
//!    permission on the domain, the domain is one a resource can be created in, and a
//!    designation nothing created is not found.

use crate::harness::{park_domain_unavailable, Emulator, UNAVAILABLE_DOMAIN_STATUS};
use serde_json::{json, Value};
// The service's own constants, so a drift between them and the values on the wire fails here.
use service_com_amazonaws_datazone_datazone::state::{
    CALLER_USER_PROFILE_ID, DESIGNATION_DELETION_PROTECTION_DEFAULT, DESIGNATION_TYPE_USER_CREATED,
};

/// `DesignationId`'s modelled pattern, `^[a-zA-Z0-9_-]{1,36}$` (smithy_query
/// shape="DesignationId").
fn is_designation_id(id: &str) -> bool {
    (1..=36).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// One permission group's group-wide action, as a designation policy names it:
/// `<PermissionGroup>::Action::"AllActions"`.
fn group(name: &str) -> String {
    format!("{name}::Action::\"AllActions\"")
}

/// One `CreateDesignation` request body.
struct DesignationCase {
    label: &'static str,
    body: Value,
}

/// The cases span what the create generalises over: a name at both modelled bounds and both
/// character classes, a description present, absent and at its maximum length, deletion
/// protection stated both ways and left to the model's default, and a policy that grants one
/// group, several groups in one statement and several statements each granting one.
///
/// SOURCE for every bound and class named below: `smithy_query(query="operation",
/// operation="CreateDesignation")` and `smithy_query(query="shape",
/// shape="DesignationName,Description,CedarDesignationPolicy")`.
fn designation_cases() -> Vec<DesignationCase> {
    vec![
        DesignationCase {
            label: "the shortest name the model admits and one permission group",
            // `DesignationName` is 1..64 of `^[\w -]+$`; this is the minimum length.
            body: json!({
                "name": "d",
                "policy": format!("permit(principal, action in [{}], resource);", group("Project")),
            }),
        },
        DesignationCase {
            label: "a 64-character name, a 2048-character description, protection off",
            body: json!({
                "name": "n".repeat(64),
                // `Description` is ..2048; this is the maximum.
                "description": "d".repeat(2048),
                "deletionProtection": false,
                "policy": format!(
                    "permit(principal, action in [{}], resource);\npermit(principal, action in [{}], resource);",
                    group("Project"),
                    group("DataAgent"),
                ),
            }),
        },
        DesignationCase {
            label: "protection stated on, several groups in one statement",
            body: json!({
                "name": "Catalog steward-1",
                "description": "a designation whose holders steward the catalog",
                "deletionProtection": true,
                "policy": format!(
                    "permit(principal, action in [{}, {}, {}], resource);",
                    group("Project"),
                    group("Catalog"),
                    group("DataAgent"),
                ),
            }),
        },
        DesignationCase {
            label: "a group named with == and a condition clause",
            body: json!({
                "name": "conditional reader",
                "policy": format!(
                    "permit(principal, action == {}, resource) when {{ true }};",
                    group("Domain"),
                ),
            }),
        },
    ]
}

/// Create one designation, which must be admitted.
async fn create_designation(dz: &Emulator, domain: &str, label: &str, body: Value) -> Value {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/designations"),
            Some(body),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {label:?}: creating the designation: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.body
}

#[tokio::test]
async fn a_created_designation_is_stored_and_read_back() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("designations").await;

    let mut minted: Vec<String> = Vec::new();
    for case in designation_cases() {
        let created = create_designation(&dz, &domain, case.label, case.body.clone()).await;
        let id = created["id"].as_str().unwrap_or_default().to_string();

        // The id is the service's own, minted to the shape the model declares, and no two
        // designations share one.
        assert!(
            is_designation_id(&id),
            "case {:?}: expected a minted DesignationId, got {id:?}",
            case.label
        );
        assert!(
            !minted.contains(&id),
            "case {:?}: expected an unused id, got the already-minted {id:?}",
            case.label
        );
        minted.push(id.clone());

        // The members the service supplies: the domain addressed, the type of a designation a
        // caller created, and the DataZone user this emulator attributes the call to.
        for (member, expected) in [
            ("domainId", domain.as_str()),
            ("designationType", DESIGNATION_TYPE_USER_CREATED),
            ("createdBy", CALLER_USER_PROFILE_ID),
        ] {
            assert_eq!(
                created[member].as_str(),
                Some(expected),
                "case {:?}: expected {member} {expected:?}, got {:?}",
                case.label,
                created[member]
            );
        }
        // Nothing has updated the designation yet, so its last update IS its creation.
        assert!(
            created.get("createdAt").is_some(),
            "case {:?}: expected a createdAt, got {created:?}",
            case.label
        );
        assert_eq!(
            created.get("lastUpdatedAt"),
            created.get("createdAt"),
            "case {:?}: expected the creation reported as the last update, got {:?}",
            case.label,
            created.get("lastUpdatedAt")
        );

        // What the request stated is reported back unchanged — the policy text verbatim —
        // and a request that stated nothing about deletion protection gets the member the
        // model defaults it to.
        for member in ["name", "description", "policy"] {
            assert_eq!(
                created.get(member),
                case.body.get(member),
                "case {:?}: expected {member} {:?}, got {:?}",
                case.label,
                case.body.get(member),
                created.get(member)
            );
        }
        let expected_protection = case
            .body
            .get("deletionProtection")
            .and_then(Value::as_bool)
            .unwrap_or(DESIGNATION_DELETION_PROTECTION_DEFAULT);
        assert_eq!(
            created["deletionProtection"].as_bool(),
            Some(expected_protection),
            "case {:?}: expected deletionProtection {expected_protection:?}, got {:?}",
            case.label,
            created.get("deletionProtection")
        );

        // The create was PERSISTED: the designation's own reader answers the same record.
        let read_back = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/designations/{id}"),
                None,
            )
            .await;
        assert_eq!(
            read_back.status, 200,
            "case {:?}: reading the designation back: expected 200, got {} {:?}",
            case.label, read_back.status, read_back.body
        );
        assert_eq!(
            read_back.body, created,
            "case {:?}: GetDesignation must report the created record {created:?}, got {:?}",
            case.label, read_back.body
        );
    }
}

/// One `policy` a create carries, and whether a designation may be created with it.
struct PolicyCase {
    label: &'static str,
    policy: String,
    admitted: bool,
}

/// The rows differ along WHAT the policy states: how many permission groups it grants and
/// how, whether it names an action outside the groups (a single operation of one, or every
/// action there is), whether it permits at all, and whether it is Cedar policy text at all.
///
/// The group names are not all ones a recording happened to use: the rule is about the
/// group-wide action, not about which groups a deployment defines.
fn policy_cases() -> Vec<PolicyCase> {
    vec![
        PolicyCase {
            label: "one permission group",
            policy: format!("permit(principal, action in [{}], resource);", group("Project")),
            admitted: true,
        },
        PolicyCase {
            label: "two permission groups, one statement each",
            policy: format!(
                "permit(principal, action in [{}], resource);\npermit(principal, action in [{}], resource);",
                group("Project"),
                group("DataAgent"),
            ),
            admitted: true,
        },
        PolicyCase {
            label: "a group this emulator was never told about",
            policy: format!("permit(principal, action == {}, resource);", group("Glossary")),
            admitted: true,
        },
        PolicyCase {
            label: "a single operation of a group beside two whole groups",
            policy: format!(
                "permit(principal, action in [{}], resource);\npermit(principal, action in [{}], resource);\npermit(principal, action in [Project::Action::\"DeleteProject\"], resource);",
                group("Project"),
                group("DataAgent"),
            ),
            admitted: false,
        },
        PolicyCase {
            label: "a single operation on its own",
            policy: "permit(principal, action == DataAgent::Action::\"InvokeAgent\", resource);"
                .to_string(),
            admitted: false,
        },
        PolicyCase {
            label: "one group and one operation in the SAME statement",
            policy: format!(
                "permit(principal, action in [{}, Catalog::Action::\"GetAsset\"], resource);",
                group("Catalog"),
            ),
            admitted: false,
        },
        PolicyCase {
            label: "every action there is, unconstrained",
            policy: "permit(principal, action, resource);".to_string(),
            admitted: false,
        },
        PolicyCase {
            label: "a statement that forbids rather than permits",
            policy: format!("forbid(principal, action in [{}], resource);", group("Project")),
            admitted: false,
        },
        PolicyCase {
            label: "a permit beside a forbid",
            policy: format!(
                "permit(principal, action in [{}], resource);\nforbid(principal, action in [{}], resource);",
                group("Project"),
                group("DataAgent"),
            ),
            admitted: false,
        },
        PolicyCase {
            label: "an IAM policy document, which is not Cedar policy text",
            policy: "{\"Effect\": \"Allow\", \"Action\": \"datazone:*\"}".to_string(),
            admitted: false,
        },
        PolicyCase {
            label: "a comment only, so nothing is permitted",
            policy: "// the permissions go here one day".to_string(),
            admitted: false,
        },
        PolicyCase {
            label: "a policy TEMPLATE, whose slot nothing fills",
            policy: format!(
                "permit(principal == ?principal, action in [{}], resource);",
                group("Project"),
            ),
            admitted: false,
        },
    ]
}

#[tokio::test]
async fn a_designation_policy_may_grant_only_permission_groups() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("designation-policies").await;

    for (index, case) in policy_cases().into_iter().enumerate() {
        // Every case uses a name of its own, so a refusal cannot be mistaken for the name
        // conflict a second create under one name would earn.
        let name = format!("policy case {index}");
        let answer = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/designations"),
                Some(json!({ "name": name, "policy": case.policy })),
            )
            .await;
        if case.admitted {
            assert_eq!(
                answer.status, 201,
                "case {:?}: expected the designation to be created, got {} {:?}",
                case.label, answer.status, answer.body
            );
            continue;
        }
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {:?}: expected 400 ValidationException, got {} {:?}",
            case.label,
            answer.status,
            answer.body
        );
        // A refused create stored NOTHING: the name it asked for is free, so a create of a
        // designation under that very name is admitted rather than refused as a conflict.
        let after = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/designations"),
                Some(json!({
                    "name": name,
                    "policy": format!("permit(principal, action in [{}], resource);", group("Project")),
                })),
            )
            .await;
        assert_eq!(
            after.status, 201,
            "case {:?}: a refused create must store nothing, got {} {:?}",
            case.label, after.status, after.body
        );
    }
}

#[tokio::test]
async fn a_designation_name_is_unique_within_its_domain() {
    let dz = Emulator::new();
    let here = dz.available_v2_domain("designation-names-here").await;
    let there = dz.available_v2_domain("designation-names-there").await;
    let policy = format!("permit(principal, action in [{}], resource);", group("Project"));
    let body = json!({ "name": "Analytics steward", "policy": policy });

    let first = create_designation(&dz, &here, "the first holder", body.clone()).await;
    let held_by = first["id"].as_str().unwrap_or_default().to_string();

    // The same name in the same domain collides with the designation that holds it, and the
    // refusal names THAT designation.
    let clash = dz
        .call(
            "POST",
            &format!("/v2/domains/{here}/designations"),
            Some(body.clone()),
        )
        .await;
    assert_eq!(
        (clash.status, clash.error_code.as_str(), clash.s("message")),
        (
            409,
            "ConflictException",
            format!("Conflict with designation {held_by}")
        ),
        "expected the create to collide with {held_by:?}, got {} {:?}",
        clash.status,
        clash.body
    );

    // The uniqueness is per DOMAIN: the same name in another domain is a different
    // designation, with an id of its own.
    let elsewhere = create_designation(&dz, &there, "another domain", body).await;
    assert_ne!(
        elsewhere["id"].as_str(),
        Some(held_by.as_str()),
        "expected a designation of its own in {there:?}, got {elsewhere:?}"
    );
    assert_eq!(
        elsewhere["domainId"].as_str(),
        Some(there.as_str()),
        "expected the designation reported under {there:?}, got {elsewhere:?}"
    );
}

/// One refused `CreateDesignation` or `GetDesignation`, and what it is refused with.
struct RefusalCase {
    label: &'static str,
    /// Whether the call is made against the domain this store serves (`true`) or against one
    /// it serves no domain for.
    served_domain: bool,
    method: &'static str,
    /// The path under the domain, as the model binds it.
    path: &'static str,
    body: Option<Value>,
    status: u16,
    error: &'static str,
}

#[tokio::test]
async fn a_designation_request_the_store_refuses_is_refused_as_modelled() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("designation-refusals").await;
    let policy = format!("permit(principal, action in [{}], resource);", group("Project"));

    // The rows differ along WHAT makes the request refusable: the domain is not served, and
    // the designation is not stored.
    let cases = vec![
        RefusalCase {
            label: "a create against a domain this store serves none of",
            served_domain: false,
            method: "POST",
            path: "designations",
            body: Some(json!({ "name": "nowhere", "policy": policy })),
            status: 403,
            error: "AccessDeniedException",
        },
        RefusalCase {
            label: "a read against a domain this store serves none of",
            served_domain: false,
            method: "GET",
            path: "designations/abcdefghij",
            body: None,
            status: 403,
            error: "AccessDeniedException",
        },
        RefusalCase {
            label: "a read of a designation nothing created",
            served_domain: true,
            method: "GET",
            path: "designations/abcdefghij",
            body: None,
            status: 404,
            error: "ResourceNotFoundException",
        },
    ];

    // A domain this store serves no domain for: the identifier satisfies `DomainId`'s
    // modelled pattern and names nothing.
    let unserved = "dzd_unserved0000";
    for case in cases {
        let addressed = if case.served_domain {
            domain.as_str()
        } else {
            unserved
        };
        let answer = dz
            .call(
                case.method,
                &format!("/v2/domains/{addressed}/{}", case.path),
                case.body.clone(),
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (case.status, case.error),
            "case {:?}: expected {} {}, got {} {:?}",
            case.label,
            case.status,
            case.error,
            answer.status,
            answer.body
        );
    }

    // The miss names the KIND only, never the identifier the caller sent.
    let missed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/designations/abcdefghij"),
            None,
        )
        .await;
    assert_eq!(
        missed.s("message"),
        "Designation not found".to_string(),
        "expected the kind's own not-found sentence, got {:?}",
        missed.body
    );
}

#[tokio::test]
async fn a_domain_that_is_not_available_takes_no_designation() {
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_v2_domain("designation-unavailable-domain").await;
    park_domain_unavailable(&engine, &domain);

    let refused = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/designations"),
            Some(json!({
                "name": "while deleting",
                "policy": format!("permit(principal, action in [{}], resource);", group("Project")),
            })),
        )
        .await;
    assert_eq!(
        (refused.status, refused.error_code.as_str()),
        (409, "ConflictException"),
        "a {UNAVAILABLE_DOMAIN_STATUS} domain must refuse a designation, got {} {:?}",
        refused.status,
        refused.body
    );
}
