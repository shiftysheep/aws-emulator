// SPDX-License-Identifier: CC0-1.0

//! Whether the caller's DESIGNATION in a project lets it change that project's own record,
//! end to end over the wire.
//!
//! THE RULE under test: a project-scoped mutation is decided by the caller's designation in
//! that project ON TOP OF the IAM decision taken in front of the service — a project's own
//! record, its attributes and its existence, is the project OWNER's to change — so a caller
//! that holds an identity-based allow for the action but holds no owner designation in the
//! project it addresses is refused `AccessDeniedException` (HTTP 403, the status this model
//! gives that shape, `smithy_query(query="operation", operation="UpdateProject")`) carrying
//! `User is not permitted to perform operation: <OperationName>`, and the project is left
//! exactly as it was.
//!
//! The rows span what the rule generalises over: whether the domain holds a DataZone user
//! profile for the caller at all, which `UserDesignation` the project holds for it
//! (`smithy_query(query="shape", shape="UserDesignation")`: PROJECT_OWNER |
//! PROJECT_CONTRIBUTOR | PROJECT_CATALOG_VIEWER | PROJECT_CATALOG_CONSUMER |
//! PROJECT_CATALOG_STEWARD), and which `UserIdentifier` spelling the membership names the
//! caller by — its user profile id or the ARN of the principal behind its session. Two tests
//! carry the rule beyond the patch: that the delete of a project is decided the same way, and
//! that the refusal is the DESIGNATION layer rather than IAM's (the same session's
//! `GetProject` on the same project, under the same policy, is admitted).
//!
//! DataZone, IAM and the token service are mounted on ONE engine, as the router mounts them:
//! the role and its inline policy are IAM's records, the session is the token service's, and
//! the designation is DataZone's own project state. Every fixture and every assertion goes
//! over the wire.

use serde_json::json;

use crate::domain_execution_role::{datazone_trust, seed_role};
use crate::harness::{Answer, Emulator};
use crate::identity_policy_authorization::{
    assumed_session, document, domain_arn, statement, Session, ACCESS_DENIED,
    ACCESS_DENIED_STATUS, DOMAIN_EXECUTION_ROLE,
};

/// The description every project of this suite is created with, so a refused patch is seen to
/// have changed nothing and a served one is seen to have changed exactly this.
const BEFORE: &str = "the description the owner wrote";

/// The description every patch below asks for.
const AFTER: &str = "the description the caller asked for";

/// The whole `message` a request denied inside a domain carries: fixed text plus the
/// operation name of the request, written out here rather than taken from the crate the
/// service words it with, so this suite pins the wording.
fn not_permitted(operation: &str) -> String {
    format!("User is not permitted to perform operation: {operation}")
}

/// How a membership names the caller: the two `UserIdentifier` spellings of one DataZone user
/// a client may record it under.
#[derive(Clone, Copy, Debug)]
enum Spelling {
    /// The `UserProfileId` the domain reported when the profile was created.
    UserProfileId,
    /// The ARN of the IAM role the caller's session was opened for.
    RoleArn,
}

/// One case: what the domain and the project hold about the caller, and whether its patch is
/// served.
struct Case {
    label: &'static str,
    /// Whether the domain holds a user profile for the caller's role at all.
    profile: bool,
    /// The designation the project holds for the caller, and how the membership names it.
    designation: Option<(&'static str, Spelling)>,
    served: bool,
}

/// Every row the rule is asserted over.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a session the domain holds no user profile for",
            profile: false,
            designation: None,
            served: false,
        },
        Case {
            label: "a session whose profile holds no designation in the project",
            profile: true,
            designation: None,
            served: false,
        },
        Case {
            label: "a session designated PROJECT_CONTRIBUTOR",
            profile: true,
            designation: Some(("PROJECT_CONTRIBUTOR", Spelling::UserProfileId)),
            served: false,
        },
        Case {
            label: "a session designated PROJECT_CATALOG_VIEWER",
            profile: true,
            designation: Some(("PROJECT_CATALOG_VIEWER", Spelling::UserProfileId)),
            served: false,
        },
        Case {
            label: "a session designated PROJECT_CATALOG_CONSUMER",
            profile: true,
            designation: Some(("PROJECT_CATALOG_CONSUMER", Spelling::UserProfileId)),
            served: false,
        },
        Case {
            label: "a session designated PROJECT_CATALOG_STEWARD",
            profile: true,
            designation: Some(("PROJECT_CATALOG_STEWARD", Spelling::UserProfileId)),
            served: false,
        },
        Case {
            label: "a session designated PROJECT_OWNER, named by its user profile id",
            profile: true,
            designation: Some(("PROJECT_OWNER", Spelling::UserProfileId)),
            served: true,
        },
        Case {
            label: "a session designated PROJECT_OWNER, named by its role's ARN",
            profile: true,
            designation: Some(("PROJECT_OWNER", Spelling::RoleArn)),
            served: true,
        },
    ]
}

/// The policy every session of this suite carries: an allow of exactly the three actions its
/// calls name, on the domain they address — so IAM admits every one of them and the only
/// layer left to refuse a call is the project designation.
fn policy(domain: &str) -> String {
    let addressed = domain_arn(domain);
    document(json!([
        statement("Allow", "datazone:GetProject", &addressed),
        statement("Allow", "datazone:UpdateProject", &addressed),
        statement("Allow", "datazone:DeleteProject", &addressed),
    ]))
}

/// The ARN of the IAM role `role`, the identity behind a session of it.
fn role_arn(role: &str) -> String {
    ::engine::emulator_arn("iam", "", &format!("role/{role}"))
}

/// Create the user profile the domain holds for the role behind `session`, the way a client
/// registers an IAM principal as a DataZone user, and answer the `UserProfileId` it reports.
async fn user_profile(dz: &Emulator, case: &str, domain: &str, role: &str) -> String {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/user-profiles"),
            Some(json!({ "userIdentifier": role_arn(role), "userType": "IAM_ROLE" })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreateUserProfile must answer 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// Give `member` the designation `designation` in `project`, as the project's owner.
async fn add_member(
    dz: &Emulator,
    case: &str,
    domain: &str,
    project: &str,
    member: &str,
    designation: &str,
) {
    let added = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/projects/{project}/createMembership"),
            Some(json!({
                "member": { "userIdentifier": member },
                "designation": designation,
            })),
        )
        .await;
    assert_eq!(
        added.status, 201,
        "case {case:?}: CreateProjectMembership({designation}) must answer 201, got {} {:?}",
        added.status, added.body
    );
}

/// A project of `domain` carrying [`BEFORE`] as its description, created by the account's own
/// credential — which is therefore its owner.
async fn project(dz: &Emulator, case: &str, domain: &str, name: &str) -> String {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/projects"),
            Some(json!({ "name": name, "description": BEFORE })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreateProject must answer 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// The project as the account's own credential reads it back — the store's own answer about
/// what a call did or did not leave behind.
async fn read(dz: &Emulator, domain: &str, project: &str) -> Answer {
    dz.call("GET", &format!("/v2/domains/{domain}/projects/{project}"), None)
        .await
}

/// Set a case up: a role with the suite's policy, a session of it, the domain's profile for
/// that role when the case holds one, a project, and the designation the case gives.
async fn prepared(
    dz: &Emulator,
    case: &Case,
    domain: &str,
    role: &str,
    project_name: &str,
) -> (Session, String) {
    let session = assumed_session(dz, case.label, role, Some(&policy(domain))).await;
    let profile_id = if case.profile {
        Some(user_profile(dz, case.label, domain, role).await)
    } else {
        None
    };
    let project = project(dz, case.label, domain, project_name).await;
    if let Some((designation, spelling)) = case.designation {
        let member = match spelling {
            Spelling::UserProfileId => profile_id
                .clone()
                .expect("a case naming a membership by profile id holds a profile"),
            Spelling::RoleArn => role_arn(role),
        };
        add_member(dz, case.label, domain, &project, &member, designation).await;
    }
    (session, project)
}

#[tokio::test]
async fn a_project_patch_is_refused_unless_the_caller_owns_the_project() {
    let (dz, engine) = Emulator::with_iam_and_sts();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    let domain = dz.available_domain("project-designation-patch").await;

    for (index, case) in cases().into_iter().enumerate() {
        let role = format!("project-designation-patch-{index}");
        let (session, project) = prepared(
            &dz,
            &case,
            &domain,
            &role,
            &format!("designated project {index}"),
        )
        .await;

        // The sibling READ under the same policy is admitted, so what the patch below is
        // refused for is the designation and not the IAM grant.
        let seen = dz
            .call_as(
                &session.access_key_id,
                "GET",
                &format!("/v2/domains/{domain}/projects/{project}"),
                None,
            )
            .await;
        assert_eq!(
            seen.status,
            200,
            "case {:?}: the sibling GetProject must be admitted, got {} {:?}",
            case.label,
            seen.status,
            seen.body
        );

        let patched = dz
            .call_as(
                &session.access_key_id,
                "PATCH",
                &format!("/v2/domains/{domain}/projects/{project}"),
                Some(json!({ "description": AFTER })),
            )
            .await;
        let expected_description = if case.served { AFTER } else { BEFORE };
        if case.served {
            assert_eq!(
                (patched.status, patched.s("description")),
                (200, AFTER.to_string()),
                "case {:?}: the owner's patch must be served, got {} {:?}",
                case.label,
                patched.status,
                patched.body
            );
        } else {
            assert_eq!(
                (
                    patched.status,
                    patched.error_code.as_str(),
                    patched.s("message")
                ),
                (
                    ACCESS_DENIED_STATUS,
                    ACCESS_DENIED,
                    not_permitted("UpdateProject")
                ),
                "case {:?}: expected the designation refusal, got {} {:?}",
                case.label,
                patched.status,
                patched.body
            );
        }
        // The store, not the answer: a refused patch must have written nothing.
        let stored = read(&dz, &domain, &project).await;
        assert_eq!(
            (stored.status, stored.s("description")),
            (200, expected_description.to_string()),
            "case {:?}: expected the stored description {expected_description:?}, got {} {:?}",
            case.label,
            stored.status,
            stored.body
        );
    }
}

#[tokio::test]
async fn a_project_delete_is_refused_unless_the_caller_owns_the_project() {
    let (dz, engine) = Emulator::with_iam_and_sts();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    let domain = dz.available_domain("project-designation-delete").await;

    for (index, case) in cases().into_iter().enumerate() {
        let role = format!("project-designation-delete-{index}");
        let (session, project) = prepared(
            &dz,
            &case,
            &domain,
            &role,
            &format!("deletable project {index}"),
        )
        .await;

        let deleted = dz
            .call_as(
                &session.access_key_id,
                "DELETE",
                &format!("/v2/domains/{domain}/projects/{project}"),
                None,
            )
            .await;
        if case.served {
            assert_eq!(
                deleted.status, 204,
                "case {:?}: the owner's delete must be served, got {} {:?}",
                case.label, deleted.status, deleted.body
            );
        } else {
            assert_eq!(
                (
                    deleted.status,
                    deleted.error_code.as_str(),
                    deleted.s("message")
                ),
                (
                    ACCESS_DENIED_STATUS,
                    ACCESS_DENIED,
                    not_permitted("DeleteProject")
                ),
                "case {:?}: expected the designation refusal, got {} {:?}",
                case.label,
                deleted.status,
                deleted.body
            );
        }
        // The store decides whether the project went: a refused delete leaves it readable.
        let stored = read(&dz, &domain, &project).await;
        let expected_status = if case.served { 404 } else { 200 };
        assert_eq!(
            stored.status, expected_status,
            "case {:?}: expected the project to read back {expected_status}, got {} {:?}",
            case.label, stored.status, stored.body
        );
    }
}
