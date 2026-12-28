// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the mutable half of the DataZone project-profile resource:
//! `UpdateProjectProfile`, the uniqueness of a profile NAME inside its domain, and what a
//! delete leaves behind.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router, with only the response body as evidence — and reuses the `Emulator` harness
//! from [`crate::harness`], so a handler answering from a hardcoded value would fail here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. `UpdateProjectProfile` is a PATCH of the STORED record: a member the request carries
//!    replaces the stored value, a member it omits leaves the stored value untouched, and
//!    `GetProjectProfile` then reports exactly what the update answered — so a profile that
//!    was withdrawn reads back withdrawn.
//! 2. A project profile NAME identifies one profile inside its domain: a create re-using
//!    the name of a profile the domain already holds, and a rename onto one, are refused
//!    with the modelled `ConflictException` naming the profile that holds the name, and
//!    nothing is stored or changed. The namespace is the DOMAIN, so the same name in
//!    another domain is admitted.
//! 3. A deleted profile is gone: the read settles on the modelled
//!    `ResourceNotFoundException` and the listing no longer reports it.
//! 4. Every answer that reports a project profile attributes it to no user: `createdBy` is
//!    the empty string on the create, the read, the update and the listing alike.

use crate::harness::Emulator;
use serde_json::{json, Value};
// The service's own constants, so a drift between them and the values on the wire fails
// here.
use service_com_amazonaws_datazone_datazone::state::{
    PROJECT_PROFILE_CREATED_BY, PROJECT_PROFILE_STATUS_DISABLED, PROJECT_PROFILE_STATUS_ENABLED,
};

/// The members an `UpdateProjectProfile` request may carry that are compared value for
/// value against what the stored profile reports, under the name the OUTPUT declares them
/// by (SOURCE: `smithy_query(query="operation", operation="UpdateProjectProfile")`).
/// `environmentConfigurations` and `domainUnitIdentifier` are asserted by the tests that
/// own them, since the first is stored with ids this service mints and the second is
/// reported under a different member name.
const PATCHED_MEMBERS: &[&str] = &[
    "name",
    "description",
    "status",
    "projectResourceTags",
    "projectResourceTagsDescription",
    "allowCustomProjectResourceTags",
];

/// The `CreateProjectProfile` body every update case starts from: every member an update
/// may replace is already stored, so a case that omits one proves the stored value
/// SURVIVES rather than that it was never there.
fn baseline(name: &str) -> Value {
    json!({
        "name": name,
        "description": "profile before update",
        "status": PROJECT_PROFILE_STATUS_ENABLED,
        "projectResourceTags": [
            { "key": "cost-center", "value": "finance", "isValueEditable": true }
        ],
        "projectResourceTagsDescription": "the tags before the update",
        "allowCustomProjectResourceTags": false,
    })
}

/// One `UpdateProjectProfile` request body.
struct PatchCase {
    label: &'static str,
    patch: Value,
}

/// The cases span what the rule generalises over: which members the PATCH names — none at
/// all, each mutable member on its own, both `Status` members, a tag list emptied and a tag
/// list at the modelled maximum of 25, the boolean both ways, and every member at once.
///
/// SOURCE for the member set, the enum members and the list bound:
/// `smithy_query(query="operation", operation="UpdateProjectProfile")` and
/// `smithy_query(query="shape", shape="Status,ProjectResourceTagParameters")`.
fn patch_cases() -> Vec<PatchCase> {
    vec![
        PatchCase {
            label: "a patch that names nothing, which changes nothing",
            patch: json!({}),
        },
        PatchCase {
            label: "the description alone",
            patch: json!({ "description": "profile after update" }),
        },
        PatchCase {
            label: "an empty description, which is a value like any other",
            patch: json!({ "description": "" }),
        },
        PatchCase {
            label: "status DISABLED, the member a profile is withdrawn with",
            patch: json!({ "status": PROJECT_PROFILE_STATUS_DISABLED }),
        },
        PatchCase {
            label: "status ENABLED, restated on a profile that already carries it",
            patch: json!({ "status": PROJECT_PROFILE_STATUS_ENABLED }),
        },
        PatchCase {
            label: "a rename onto a name nothing else holds",
            // `ProjectProfileName` is 1..64 of `^[\w -]+$`; this is the minimum length.
            patch: json!({ "name": "r" }),
        },
        PatchCase {
            label: "a rename to the longest name the model admits",
            patch: json!({ "name": "u".repeat(64) }),
        },
        PatchCase {
            label: "the resource tags replaced by an empty list",
            patch: json!({ "projectResourceTags": [] }),
        },
        PatchCase {
            label: "the resource tags replaced by the modelled maximum of 25",
            patch: json!({ "projectResourceTags": resource_tags(25) }),
        },
        PatchCase {
            label: "custom project resource tags allowed",
            patch: json!({ "allowCustomProjectResourceTags": true }),
        },
        PatchCase {
            label: "the tag description alone",
            patch: json!({ "projectResourceTagsDescription": "the tags after the update" }),
        },
        PatchCase {
            label: "every member an update may name, at once",
            patch: json!({
                "name": "everything at once",
                "description": "profile after update",
                "status": PROJECT_PROFILE_STATUS_DISABLED,
                "projectResourceTags": resource_tags(2),
                "projectResourceTagsDescription": "every member replaced",
                "allowCustomProjectResourceTags": true,
            }),
        },
    ]
}

/// `count` distinct resource tag parameters.
fn resource_tags(count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| {
            json!({
                "key": format!("key-{index}"),
                "value": format!("value-{index}"),
                "isValueEditable": false,
            })
        })
        .collect()
}

/// Create one project profile, which must be admitted, answering the created body.
async fn create_profile(dz: &Emulator, domain: &str, label: &str, body: Value) -> Value {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/project-profiles"),
            Some(body),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {label:?}: creating the profile: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.body
}

/// Read one profile back, which must be answered.
async fn read_profile(dz: &Emulator, domain: &str, profile: &str, label: &str) -> Value {
    let got = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/project-profiles/{profile}"),
            None,
        )
        .await;
    assert_eq!(
        got.status, 200,
        "case {label:?}: reading the profile back: expected 200, got {} {:?}",
        got.status, got.body
    );
    got.body
}

/// The profiles one domain holds, by id, as `ListProjectProfiles` reports them.
async fn listed_ids(dz: &Emulator, domain: &str, query: &str) -> Vec<String> {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/project-profiles{query}"),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the profiles of {domain:?}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item["id"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[tokio::test]
async fn an_update_replaces_the_members_it_names_and_leaves_the_rest_stored() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-updates").await;

    for (index, case) in patch_cases().into_iter().enumerate() {
        // One fresh profile per case, so a case asserts only its own patch; the name is
        // unique because a profile name identifies one profile inside its domain.
        let created = create_profile(
            &dz,
            &domain,
            case.label,
            baseline(&format!("baseline {index}")),
        )
        .await;
        let id = created["id"].as_str().unwrap_or_default().to_string();

        let updated = dz
            .call(
                "PATCH",
                &format!("/v2/domains/{domain}/project-profiles/{id}"),
                Some(case.patch.clone()),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: updating the profile: expected 200, got {} {:?}",
            case.label, updated.status, updated.body
        );

        // A member the patch names carries the value it named; a member it omits carries
        // the value the create stored.
        for member in PATCHED_MEMBERS {
            let expected = case.patch.get(member).or_else(|| created.get(member));
            assert_eq!(
                updated.body.get(member),
                expected,
                "case {:?}: expected {member} {expected:?}, got {:?}",
                case.label,
                updated.body.get(member)
            );
        }
        // The identity of the resource is not something an update rewrites, and neither is
        // the instant it was created.
        for member in ["id", "domainId", "domainUnitId", "createdAt"] {
            assert_eq!(
                updated.body.get(member),
                created.get(member),
                "case {:?}: an update must not rewrite {member}, got {:?}",
                case.label,
                updated.body.get(member)
            );
        }
        // A project profile is attributed to no user, on the update as on the create.
        assert_eq!(
            updated.body.get("createdBy").and_then(Value::as_str),
            Some(PROJECT_PROFILE_CREATED_BY),
            "case {:?}: expected an empty createdBy, got {:?}",
            case.label,
            updated.body.get("createdBy")
        );
        assert!(
            updated.body.get("lastUpdatedAt").is_some(),
            "case {:?}: expected a lastUpdatedAt, got {:?}",
            case.label,
            updated.body
        );

        // The update was PERSISTED: the profile's own reader answers the updated record,
        // member for member.
        let read_back = read_profile(&dz, &domain, &id, case.label).await;
        assert_eq!(
            read_back, updated.body,
            "case {:?}: GetProjectProfile must report the updated record {:?}, got \
             {read_back:?}",
            case.label, updated.body
        );
    }
}

#[tokio::test]
async fn an_update_restates_the_environment_configurations_and_the_domain_unit() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-update-children").await;
    let root_unit = dz
        .call("GET", &format!("/v2/domains/{domain}"), None)
        .await
        .s("rootDomainUnitId");
    let blueprint = {
        let listed = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/environment-blueprints"),
                None,
            )
            .await;
        listed.body["items"][0]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("a domain holds managed blueprints, got {:?}", listed.body))
            .to_string()
    };
    let unit = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/domain-units"),
            Some(json!({ "name": "analytics", "parentDomainUnitIdentifier": root_unit })),
        )
        .await;
    assert_eq!(
        unit.status, 201,
        "creating the domain unit: expected 201, got {} {:?}",
        unit.status, unit.body
    );
    let unit_id = unit.s("id");

    let created = create_profile(&dz, &domain, "children", baseline("with children")).await;
    let id = created["id"].as_str().unwrap_or_default().to_string();
    assert_eq!(
        created.get("environmentConfigurations"),
        None,
        "a create that named no environment configuration stores none, got {created:?}"
    );

    // The configurations the patch states REPLACE whatever the profile carried, each
    // stored under the id the request named or one this service minted for it, and the
    // domain unit the patch names is the unit the profile then belongs to.
    let updated = dz
        .call(
            "PATCH",
            &format!("/v2/domains/{domain}/project-profiles/{id}"),
            Some(json!({
                "domainUnitIdentifier": unit_id,
                "environmentConfigurations": [
                    { "name": "lake", "environmentBlueprintId": blueprint },
                    {
                        "name": "warehouse",
                        "id": "cfg-warehouse",
                        "environmentBlueprintId": blueprint,
                        "deploymentMode": "ON_DEMAND",
                    },
                ],
            })),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "updating the configurations: expected 200, got {} {:?}",
        updated.status, updated.body
    );
    assert_eq!(
        updated.body.get("domainUnitId").and_then(Value::as_str),
        Some(unit_id.as_str()),
        "expected the named domain unit {unit_id:?}, got {:?}",
        updated.body.get("domainUnitId")
    );
    let configurations = updated.body["environmentConfigurations"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let reported: Vec<(&str, bool)> = configurations
        .iter()
        .map(|configuration| {
            (
                configuration["name"].as_str().unwrap_or_default(),
                configuration["id"]
                    .as_str()
                    .is_some_and(|id| (1..=36).contains(&id.len())),
            )
        })
        .collect();
    assert_eq!(
        reported,
        vec![("lake", true), ("warehouse", true)],
        "expected both configurations stored with an id each, got {configurations:?}"
    );
    assert_eq!(
        configurations[1]["id"].as_str(),
        Some("cfg-warehouse"),
        "expected the configuration id the request stated, got {:?}",
        configurations[1]["id"]
    );

    let read_back = read_profile(&dz, &domain, &id, "children").await;
    assert_eq!(
        read_back, updated.body,
        "GetProjectProfile must report the updated record {:?}, got {read_back:?}",
        updated.body
    );

    // A second patch that names no configurations leaves the stored ones alone.
    let again = dz
        .call(
            "PATCH",
            &format!("/v2/domains/{domain}/project-profiles/{id}"),
            Some(json!({ "description": "configurations untouched" })),
        )
        .await;
    assert_eq!(
        again.body.get("environmentConfigurations"),
        updated.body.get("environmentConfigurations"),
        "a patch naming no configurations must leave the stored ones, got {:?}",
        again.body.get("environmentConfigurations")
    );
}

#[tokio::test]
async fn a_project_profile_name_identifies_one_profile_inside_its_domain() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-name-conflict").await;
    let elsewhere = dz.available_v2_domain("profile-name-conflict-other").await;

    // The rows differ along the NAME's shape, spanning `ProjectProfileName`'s character
    // class and both its length bounds (`^[\w -]+$`, 1..64).
    let names = vec![
        "p".to_string(),
        "n".repeat(64),
        "Analytics profile-1".to_string(),
        "0123456789".to_string(),
        "a_b c".to_string(),
    ];
    for name in &names {
        let held = create_profile(&dz, &domain, name, json!({ "name": name })).await;
        let held_id = held["id"].as_str().unwrap_or_default().to_string();

        // A second create under the same name collides with the profile that HOLDS it, and
        // the refusal names that profile — read off the store, not off the request.
        let refused = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/project-profiles"),
                Some(json!({ "name": name, "description": "the retry of a create" })),
            )
            .await;
        assert_eq!(
            (
                refused.status,
                refused.error_code.as_str(),
                refused.s("message")
            ),
            (
                409,
                "ConflictException",
                format!("Conflict with projectProfile {held_id}")
            ),
            "case {name:?}: expected the name conflict, got {} {:?}",
            refused.status,
            refused.body
        );

        // The refused create stored NOTHING: exactly one profile answers that name, the
        // one that was there first.
        let under_name = listed_ids(&dz, &domain, &format!("?name={}", encode(name))).await;
        assert_eq!(
            under_name,
            vec![held_id.clone()],
            "case {name:?}: expected only the profile that holds the name"
        );

        // The namespace is the DOMAIN: another domain admits the same name.
        let twin = create_profile(&dz, &elsewhere, name, json!({ "name": name })).await;
        assert_ne!(
            twin["id"].as_str(),
            Some(held_id.as_str()),
            "case {name:?}: the other domain must mint a profile of its own, got {twin:?}"
        );
    }
}

/// Percent-encode a query value, so a name carrying a space survives the URI.
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

#[tokio::test]
async fn a_rename_onto_a_name_another_profile_holds_is_refused_and_changes_nothing() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-rename-conflict").await;

    let first = create_profile(&dz, &domain, "rename", baseline("alpha")).await;
    let second = create_profile(&dz, &domain, "rename", baseline("beta")).await;
    let first_id = first["id"].as_str().unwrap_or_default().to_string();
    let second_id = second["id"].as_str().unwrap_or_default().to_string();

    let refused = dz
        .call(
            "PATCH",
            &format!("/v2/domains/{domain}/project-profiles/{second_id}"),
            Some(json!({ "name": "alpha", "description": "refused rename" })),
        )
        .await;
    assert_eq!(
        (
            refused.status,
            refused.error_code.as_str(),
            refused.s("message")
        ),
        (
            409,
            "ConflictException",
            format!("Conflict with projectProfile {first_id}")
        ),
        "expected the rename to be refused, got {} {:?}",
        refused.status,
        refused.body
    );
    // The refused rename wrote nothing at all — not even the description it carried beside
    // the name.
    let unchanged = read_profile(&dz, &domain, &second_id, "rename").await;
    assert_eq!(
        unchanged, second,
        "a refused rename must change nothing, got {unchanged:?}"
    );

    // A profile does not collide with ITSELF: restating its own name is an update like any
    // other.
    let same_name = dz
        .call(
            "PATCH",
            &format!("/v2/domains/{domain}/project-profiles/{second_id}"),
            Some(json!({ "name": "beta", "description": "renamed onto its own name" })),
        )
        .await;
    assert_eq!(
        (
            same_name.status,
            same_name.body.get("name").and_then(Value::as_str),
            same_name.body.get("description").and_then(Value::as_str)
        ),
        (200, Some("beta"), Some("renamed onto its own name")),
        "expected a profile to keep its own name, got {} {:?}",
        same_name.status,
        same_name.body
    );
}

#[tokio::test]
async fn a_deleted_project_profile_stops_being_readable() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-deletion").await;

    let kept = create_profile(&dz, &domain, "deletion", json!({ "name": "kept" })).await;
    let doomed = create_profile(&dz, &domain, "deletion", json!({ "name": "doomed" })).await;
    let kept_id = kept["id"].as_str().unwrap_or_default().to_string();
    let doomed_id = doomed["id"].as_str().unwrap_or_default().to_string();

    let deleted = dz
        .call(
            "DELETE",
            &format!("/v2/domains/{domain}/project-profiles/{doomed_id}"),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 204,
        "deleting the profile: expected 204, got {} {:?}",
        deleted.status, deleted.body
    );

    // The read settles on the modelled miss, and a repeated delete reports the same miss:
    // the profile is gone, not merely hidden from one caller.
    for (label, method) in [("the read", "GET"), ("the repeated delete", "DELETE")] {
        let gone = dz
            .call(
                method,
                &format!("/v2/domains/{domain}/project-profiles/{doomed_id}"),
                None,
            )
            .await;
        assert_eq!(
            (gone.status, gone.error_code.as_str(), gone.s("message")),
            (
                404,
                "ResourceNotFoundException",
                "Project Profile not found".to_string()
            ),
            "case {label:?}: expected the deleted profile to be gone, got {} {:?}",
            gone.status,
            gone.body
        );
    }
    // Only the addressed profile went: the listing still reports the other one.
    assert_eq!(
        listed_ids(&dz, &domain, "").await,
        vec![kept_id.clone()],
        "expected only the profile that was not deleted"
    );
    // And the name the deleted profile held is free again.
    let reused = create_profile(&dz, &domain, "deletion", json!({ "name": "doomed" })).await;
    assert_ne!(
        reused["id"].as_str(),
        Some(doomed_id.as_str()),
        "expected a profile of its own under the freed name, got {reused:?}"
    );
}

/// One refused `UpdateProjectProfile`, and what it is refused with.
struct RefusalCase {
    label: &'static str,
    /// Whether the call addresses the domain this store serves (`true`) or one it serves no
    /// domain for.
    served_domain: bool,
    /// Whether the call addresses the stored profile (`true`) or an id nothing created.
    stored_profile: bool,
    patch: Value,
    status: u16,
    error: &'static str,
}

#[tokio::test]
async fn an_update_the_store_refuses_is_refused_as_modelled_and_changes_nothing() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("profile-update-refusals").await;
    let created = create_profile(&dz, &domain, "refusals", baseline("refusals")).await;
    let id = created["id"].as_str().unwrap_or_default().to_string();

    // The rows differ along WHAT makes the update refusable: the domain is not served, the
    // profile is not stored, a member of an enum SHAPE carries a value the model does not
    // declare, and the domain unit named is not one the domain holds.
    let cases = vec![
        RefusalCase {
            label: "an update against a domain this store serves none of",
            served_domain: false,
            stored_profile: true,
            patch: json!({ "description": "nowhere" }),
            status: 403,
            error: "AccessDeniedException",
        },
        RefusalCase {
            label: "an update of a profile nothing created",
            served_domain: true,
            stored_profile: false,
            patch: json!({ "description": "no such profile" }),
            status: 404,
            error: "ResourceNotFoundException",
        },
        RefusalCase {
            label: "an update whose status is no member of the Status enum",
            served_domain: true,
            stored_profile: true,
            patch: json!({ "status": "PAUSED" }),
            status: 400,
            error: "ValidationException",
        },
        RefusalCase {
            label: "an update whose deploymentMode is no member of the DeploymentMode enum",
            served_domain: true,
            stored_profile: true,
            patch: json!({
                "environmentConfigurations": [{
                    "name": "lake",
                    "environmentBlueprintId": "blueprint-1",
                    "deploymentMode": "ON_WEEKENDS",
                }],
            }),
            status: 400,
            error: "ValidationException",
        },
        RefusalCase {
            label: "an update naming a domain unit the domain does not hold",
            served_domain: true,
            stored_profile: true,
            patch: json!({ "domainUnitIdentifier": "no-such-unit" }),
            status: 403,
            error: "AccessDeniedException",
        },
        RefusalCase {
            label: "an update whose name is outside the modelled character class",
            served_domain: true,
            stored_profile: true,
            // `ProjectProfileName` is `^[\w -]+$`, which admits no slash.
            patch: json!({ "name": "bad/name" }),
            status: 400,
            error: "ValidationException",
        },
    ];

    // A domain this store serves no domain for: the identifier satisfies `DomainId`'s
    // modelled pattern and names nothing.
    let unserved = "dzd_unserved0000";
    for case in cases {
        let addressed_domain = if case.served_domain {
            domain.as_str()
        } else {
            unserved
        };
        let addressed_profile = if case.stored_profile {
            id.as_str()
        } else {
            "abcdefghij"
        };
        let answer = dz
            .call(
                "PATCH",
                &format!(
                    "/v2/domains/{addressed_domain}/project-profiles/{addressed_profile}"
                ),
                Some(case.patch.clone()),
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

    // Nothing any refused update described was stored: the profile reads back exactly as
    // it was created.
    let unchanged = read_profile(&dz, &domain, &id, "refusals").await;
    assert_eq!(
        unchanged, created,
        "a refused update must change nothing, got {unchanged:?}"
    );
}

/// One row of the cross-domain table: the domain the request addresses the profile under,
/// and the domain that actually holds the addressed profile id.
struct ScopeCase {
    label: &'static str,
    /// Index, into the table's domains, of the domain the URI names.
    addressed: usize,
    /// Index of the domain whose profile id the URI names.
    owner: usize,
    status: u16,
    /// The modelled error the refusal carries, or the empty string on an admitted update.
    error: &'static str,
}

/// RULE: a project profile is a resource OF the domain it was created in, so an update is
/// addressed by the PAIR (domain, profile id) — a profile id some other domain holds names
/// nothing under this one, and an update admitted under one domain touches no other
/// domain's record. The profile id travels in the URI, so the pairing is the only thing
/// that distinguishes these rows.
#[tokio::test]
async fn an_update_is_addressed_by_the_domain_that_holds_the_profile() {
    let dz = Emulator::new();
    // Two served domains, each holding a profile under the SAME name — admitted, because a
    // profile name identifies one profile inside its own domain, not across the store.
    let domains = [
        dz.available_v2_domain("profile-scope-first").await,
        dz.available_v2_domain("profile-scope-second").await,
    ];
    let created = [
        create_profile(&dz, &domains[0], "cross-domain scope", baseline("shared name")).await,
        create_profile(&dz, &domains[1], "cross-domain scope", baseline("shared name")).await,
    ];
    let ids = [
        created[0]["id"].as_str().unwrap_or_default().to_string(),
        created[1]["id"].as_str().unwrap_or_default().to_string(),
    ];
    assert_ne!(
        ids[0], ids[1],
        "two profiles must carry ids of their own, got {ids:?}"
    );

    // The rows differ along WHICH domain the profile is addressed under: its own, which
    // serves it, and the other, which holds no profile under that id at all.
    let cases = [
        ScopeCase {
            label: "the first domain's profile under its own domain",
            addressed: 0,
            owner: 0,
            status: 200,
            error: "",
        },
        ScopeCase {
            label: "the second domain's profile under its own domain",
            addressed: 1,
            owner: 1,
            status: 200,
            error: "",
        },
        ScopeCase {
            label: "the first domain's profile under the second domain",
            addressed: 1,
            owner: 0,
            status: 404,
            error: "ResourceNotFoundException",
        },
        ScopeCase {
            label: "the second domain's profile under the first domain",
            addressed: 0,
            owner: 1,
            status: 404,
            error: "ResourceNotFoundException",
        },
    ];

    for case in &cases {
        // An admitted row describes the domain it is stored under; a refused row describes
        // a value that must never reach any stored record.
        let description = if case.status == 200 {
            format!("stored under domain {}", case.owner)
        } else {
            "must never be stored".to_string()
        };
        let answer = dz
            .call(
                "PATCH",
                &format!(
                    "/v2/domains/{}/project-profiles/{}",
                    domains[case.addressed], ids[case.owner]
                ),
                Some(json!({ "description": description })),
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (case.status, case.error),
            "case {:?}: expected {} {:?}, got {} {:?}",
            case.label,
            case.status,
            case.error,
            answer.status,
            answer.body
        );
        if case.status != 200 {
            assert_eq!(
                answer.s("message"),
                "Project Profile not found".to_string(),
                "case {:?}: expected the modelled miss message, got {:?}",
                case.label,
                answer.body
            );
        }
    }

    // Each domain still reports its OWN record: the description the update admitted under
    // that domain stored, under that domain's id, and nothing a cross-domain update
    // described.
    for (index, domain) in domains.iter().enumerate() {
        let got = read_profile(&dz, domain, &ids[index], "cross-domain reads").await;
        let expected = format!("stored under domain {index}");
        assert_eq!(
            got.get("description").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {domain:?}: expected description {expected:?}, got {:?}",
            got.get("description")
        );
        assert_eq!(
            got.get("domainId").and_then(Value::as_str),
            Some(domain.as_str()),
            "case {domain:?}: expected the profile to report its own domain, got {:?}",
            got.get("domainId")
        );
        assert_eq!(
            got.get("id").and_then(Value::as_str),
            Some(ids[index].as_str()),
            "case {domain:?}: expected the addressed profile, got {:?}",
            got.get("id")
        );
    }
}
