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
//!    permits, and every action it permits has to name a permission group — group-wide, or a
//!    narrower named group — rather than one single operation of this service. A policy that
//!    permits an action outside the permission groups — one naming an operation the service
//!    binds, or every action there is — is refused with the modelled `ValidationException`
//!    and nothing is stored. The refusal is the service's own
//!    `Invalid designation policy: <reason>` sentence for the failure class, carrying nothing
//!    read off the request, so two policies failing the same way read identically.
//! 3. A designation NAME is unique within its domain, and only within it.
//! 4. The documented prerequisites are enforced against the store: the caller holds a
//!    permission on the domain, the domain is one a resource can be created in, and a
//!    designation nothing created is not found.

use crate::harness::{park_domain_unavailable, Emulator, UNAVAILABLE_DOMAIN_STATUS};
use serde_json::{json, Value};
// The service's own constants, so a drift between them and the values on the wire fails here.
use service_com_amazonaws_datazone_datazone::state::{
    CALLER_USER_PROFILE_ID, DESIGNATION_DELETION_PROTECTION_DEFAULT, DESIGNATION_TYPE_USER_CREATED,
    SERVICE_OPERATION_NAMES,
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

/// One NARROWER permission group of an entity type, named by the group's own name:
/// `<EntityType>::Action::"<Group>"`. A group is admissible whatever it is called — what a
/// designation policy may NOT name is a single operation of the service.
fn named_group(entity_type: &str, name: &str) -> String {
    format!("{entity_type}::Action::\"{name}\"")
}

/// One action naming a single OPERATION of this service, which is a member of a permission
/// group rather than a group: `<EntityType>::Action::"<OperationName>"`.
///
/// SOURCE for the operation names used below: the operations this service's model binds,
/// `smithy_query(query="list_operations")` — the same catalogue the service itself reads
/// (`service_com_amazonaws_datazone_datazone::state::SERVICE_OPERATION_NAMES`).
fn operation_action(entity_type: &str, operation: &str) -> String {
    assert!(
        SERVICE_OPERATION_NAMES.contains(&operation),
        "{operation:?} must be an operation this service binds"
    );
    format!("{entity_type}::Action::\"{operation}\"")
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

/// One `policy` a create carries, and what the service answers it with: `None` for a policy
/// a designation may be created with, otherwise the WHOLE `ValidationException` message the
/// refusal has to carry.
struct PolicyCase {
    label: &'static str,
    policy: String,
    refusal: Option<String>,
}

/// The refusal a policy permitting an action that is not a permission group earns, in full.
/// The reason is FIXED text for the class: it names neither the offending action nor anything
/// else the request carried, so every row of this class expects the same sentence. Spelled
/// out here rather than read off the service, so a change of the wording fails this test.
const NOT_AN_ACTION_GROUP: &str = "Invalid designation policy: Designation policy validation \
                                  error: the specified action is not a valid action group";

/// The refusals of the other classes of designation-policy failure, in the same form: the
/// service's `Invalid designation policy: ` marker, the validator naming itself, and one
/// fixed reason carrying nothing from the request.
const NOT_CEDAR_TEXT: &str =
    "Invalid designation policy: Designation policy validation error: the policy could not be \
     parsed";
const IS_A_TEMPLATE: &str = "Invalid designation policy: Designation policy validation error: \
                             the policy must not be a policy template";
const MUST_PERMIT: &str = "Invalid designation policy: Designation policy validation error: the \
                           policy effect must be permit";
const IS_EMPTY: &str = "Invalid designation policy: Designation policy validation error: the \
                        policy must contain at least one permit statement";

/// The rows differ along WHAT the policy states: how many permission groups it grants and
/// how, whether the groups are named group-wide or by a narrower group's own name, whether it
/// names an action outside the groups (a single operation of the service, however written, or
/// every action there is), whether it permits at all, and whether it is Cedar policy text at
/// all. The rows of one class differ in the policy text and in the action they name, so a
/// reason that interpolated either would fail on them.
///
/// The group names are not all ones a recording happened to use: the rule is about the action
/// naming a GROUP rather than an operation, not about which groups a deployment defines.
fn policy_cases() -> Vec<PolicyCase> {
    vec![
        PolicyCase {
            label: "one permission group",
            policy: format!("permit(principal, action in [{}], resource);", group("Project")),
            refusal: None,
        },
        PolicyCase {
            label: "two permission groups, one statement each",
            policy: format!(
                "permit(principal, action in [{}], resource);\npermit(principal, action in [{}], resource);",
                group("Project"),
                group("DataAgent"),
            ),
            refusal: None,
        },
        PolicyCase {
            label: "a NAMED group of one type beside another type's group-wide action",
            policy: format!(
                "permit(principal, action in [{}], resource);\npermit(principal, action in [{}], resource);",
                named_group("Project", "ManageMembership"),
                group("DataAgent"),
            ),
            refusal: None,
        },
        PolicyCase {
            label: "a named group this emulator was never told about, on its own",
            policy: format!(
                "permit(principal, action == {}, resource);",
                named_group("Glossary", "ManageTerms"),
            ),
            refusal: None,
        },
        PolicyCase {
            label: "a group this emulator was never told about",
            policy: format!("permit(principal, action == {}, resource);", group("Glossary")),
            refusal: None,
        },
        PolicyCase {
            label: "a single operation of a group beside two whole groups",
            policy: format!(
                "permit(principal, action in [{}], resource);\npermit(principal, action in [{}], resource);\npermit(principal, action in [{}], resource);",
                group("Project"),
                group("DataAgent"),
                operation_action("Project", "DeleteProject"),
            ),
            refusal: Some(NOT_AN_ACTION_GROUP.to_string()),
        },
        PolicyCase {
            label: "a single operation on its own",
            policy: format!(
                "permit(principal, action == {}, resource);",
                operation_action("DataAgent", "ListProjectMemberships"),
            ),
            refusal: Some(NOT_AN_ACTION_GROUP.to_string()),
        },
        PolicyCase {
            label: "another single operation, named through a one-element list",
            policy: format!(
                "permit(principal, action in [{}], resource);",
                operation_action("Domain", "DeleteEnvironmentProfile"),
            ),
            refusal: Some(NOT_AN_ACTION_GROUP.to_string()),
        },
        PolicyCase {
            label: "one group and one operation in the SAME statement",
            policy: format!(
                "permit(principal, action in [{}, {}], resource);",
                group("Catalog"),
                operation_action("Catalog", "GetAsset"),
            ),
            refusal: Some(NOT_AN_ACTION_GROUP.to_string()),
        },
        PolicyCase {
            label: "every action there is, unconstrained",
            policy: "permit(principal, action, resource);".to_string(),
            refusal: Some(NOT_AN_ACTION_GROUP.to_string()),
        },
        PolicyCase {
            label: "a statement that forbids rather than permits",
            policy: format!("forbid(principal, action in [{}], resource);", group("Project")),
            refusal: Some(MUST_PERMIT.to_string()),
        },
        PolicyCase {
            label: "a permit beside a forbid",
            policy: format!(
                "permit(principal, action in [{}], resource);\nforbid(principal, action in [{}], resource);",
                group("Project"),
                group("DataAgent"),
            ),
            refusal: Some(MUST_PERMIT.to_string()),
        },
        PolicyCase {
            label: "an IAM policy document, which is not Cedar policy text",
            policy: "{\"Effect\": \"Allow\", \"Action\": \"datazone:*\"}".to_string(),
            refusal: Some(NOT_CEDAR_TEXT.to_string()),
        },
        PolicyCase {
            label: "a permit statement missing its terminating semicolon",
            policy: format!("permit(principal, action in [{}], resource)", group("Project")),
            refusal: Some(NOT_CEDAR_TEXT.to_string()),
        },
        PolicyCase {
            label: "a comment only, so nothing is permitted",
            policy: "// the permissions go here one day".to_string(),
            refusal: Some(IS_EMPTY.to_string()),
        },
        PolicyCase {
            label: "a policy TEMPLATE, whose slot nothing fills",
            policy: format!(
                "permit(principal == ?principal, action in [{}], resource);",
                group("Project"),
            ),
            refusal: Some(IS_A_TEMPLATE.to_string()),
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
        let Some(refusal) = case.refusal.as_deref() else {
            assert_eq!(
                answer.status, 201,
                "case {:?}: expected the designation to be created, got {} {:?}",
                case.label, answer.status, answer.body
            );
            continue;
        };
        // The code, the status AND the message: the refusal reports the policy document was
        // rejected, in the service's own words for the class.
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message").as_str()
            ),
            (400, "ValidationException", refusal),
            "case {:?}: expected 400 ValidationException {refusal:?}, got {} {:?}",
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

/// The `maxResults` range `ListDesignations` declares (`@range` min 10, max 50 on
/// `ListDesignationsMaxResults`, smithy_query query="operation"
/// operation="ListDesignations").
const LIST_MIN_MAX_RESULTS: usize = 10;
const LIST_MAX_MAX_RESULTS: usize = 50;

/// Walk every page of `domain`'s designations at `page_size` and return the summaries in the
/// order they were served, with the pages they arrived in.
async fn walk_designations(dz: &Emulator, domain: &str, page_size: usize) -> (Vec<Value>, usize) {
    let mut served: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let uri = match token.as_deref() {
            Some(resume) => format!(
                "/v2/domains/{domain}/designations?maxResults={page_size}&nextToken={resume}"
            ),
            None => format!("/v2/domains/{domain}/designations?maxResults={page_size}"),
        };
        let page = dz.call("GET", &uri, None).await;
        assert_eq!(
            page.status, 200,
            "case page size {page_size}: expected 200, got {} {:?}",
            page.status, page.body
        );
        let items = page.body["items"].as_array().cloned().unwrap_or_default();
        assert!(
            items.len() <= page_size,
            "case page size {page_size}: a page must hold at most that many designations, got {}",
            items.len()
        );
        served.extend(items);
        pages += 1;
        token = page.body["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
        assert!(
            pages < 20,
            "case page size {page_size}: paging did not terminate, served {} so far",
            served.len()
        );
    }
    (served, pages)
}

#[tokio::test]
async fn designations_are_listed_in_name_order_and_paged() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("designation-listing").await;
    let policy = format!("permit(principal, action in [{}], resource);", group("Project"));

    // More designations than the smallest page the model admits, so the listing has to page.
    // They are created in REVERSE name order, so a listing that answered in creation order
    // (or in id order, which this store mints ascending) would fail the order assertion.
    let names: Vec<String> = ('a'..='l').map(|c| format!("{c} steward")).collect();
    let mut created: std::collections::BTreeMap<String, Value> = std::collections::BTreeMap::new();
    for name in names.iter().rev() {
        let body = json!({
            "name": name,
            "description": format!("the {name} designation"),
            "deletionProtection": false,
            "policy": policy,
        });
        let record = create_designation(&dz, &domain, "a designation to list", body).await;
        created.insert(name.clone(), record);
    }

    // The rows differ along the page size: the smallest the model admits, one in between and
    // the largest, which holds every designation at once.
    for page_size in [LIST_MIN_MAX_RESULTS, 11, LIST_MAX_MAX_RESULTS] {
        let (served, pages) = walk_designations(&dz, &domain, page_size).await;
        let served_names: Vec<&str> = served
            .iter()
            .map(|item| item["name"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            served_names, names,
            "case page size {page_size}: expected every designation once in name order, got \
             {served_names:?}"
        );
        let expected_pages = names.len().div_ceil(page_size);
        assert_eq!(
            pages, expected_pages,
            "case page size {page_size}: expected {expected_pages} page(s), got {pages}"
        );

        // Each summary is the STORED designation projected onto the summary's members: what
        // the create reported, with the last update under the member the summary names it by
        // and without the policy text, which belongs to the reader.
        for item in &served {
            let name = item["name"].as_str().unwrap_or_default();
            let record = &created[name];
            for member in [
                "domainId",
                "id",
                "name",
                "description",
                "designationType",
                "deletionProtection",
                "createdBy",
                "createdAt",
            ] {
                assert_eq!(
                    item.get(member),
                    record.get(member),
                    "case page size {page_size}, {name:?}: expected {member} {:?}, got {:?}",
                    record.get(member),
                    item.get(member)
                );
            }
            assert_eq!(
                item.get("updatedAt"),
                record.get("lastUpdatedAt"),
                "case page size {page_size}, {name:?}: expected updatedAt {:?}, got {:?}",
                record.get("lastUpdatedAt"),
                item.get("updatedAt")
            );
        }
    }

    // A domain holding no designation answers an empty page rather than a miss.
    let empty_domain = dz.available_v2_domain("designation-listing-empty").await;
    let (empty, pages) = walk_designations(&dz, &empty_domain, LIST_MIN_MAX_RESULTS).await;
    assert_eq!(
        (empty.len(), pages),
        (0, 1),
        "a domain with no designations must answer one empty page, got {empty:?}"
    );
}

#[tokio::test]
async fn a_designation_listing_refuses_what_the_model_and_the_store_refuse() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("designation-listing-refusals").await;

    // The rows differ along WHAT makes the listing refusable: a page size outside the
    // modelled range (one under each published bound), a token this service never issued, and
    // a domain this store serves none of.
    let cases: Vec<(&str, String, u16, &str)> = vec![
        (
            "a page size one under the modelled minimum",
            format!(
                "/v2/domains/{domain}/designations?maxResults={}",
                LIST_MIN_MAX_RESULTS - 1
            ),
            400,
            "ValidationException",
        ),
        (
            "a page size one over the modelled maximum",
            format!(
                "/v2/domains/{domain}/designations?maxResults={}",
                LIST_MAX_MAX_RESULTS + 1
            ),
            400,
            "ValidationException",
        ),
        (
            "the modelled minimum itself",
            format!(
                "/v2/domains/{domain}/designations?maxResults={LIST_MIN_MAX_RESULTS}"
            ),
            200,
            "",
        ),
        (
            "the modelled maximum itself",
            format!(
                "/v2/domains/{domain}/designations?maxResults={LIST_MAX_MAX_RESULTS}"
            ),
            200,
            "",
        ),
        (
            "a token this service never issued",
            format!("/v2/domains/{domain}/designations?nextToken=notatoken"),
            400,
            "ValidationException",
        ),
        (
            "a domain this store serves none of",
            "/v2/domains/dzd_unserved0000/designations".to_string(),
            403,
            "AccessDeniedException",
        ),
    ];

    for (label, uri, status, error) in cases {
        let answer = dz.call("GET", &uri, None).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (status, error),
            "case {label:?}: expected {status} {error:?}, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // The unreadable token says only that it cannot be read: nothing of the request, the
    // caller or where the page would have resumed.
    let bad_token = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/designations?nextToken=notatoken"),
            None,
        )
        .await;
    assert_eq!(
        bad_token.s("message"),
        "The token is malformed".to_string(),
        "expected the service's own token sentence, got {:?}",
        bad_token.body
    );
}
