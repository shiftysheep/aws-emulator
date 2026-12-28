// SPDX-License-Identifier: CC0-1.0

//! The user profile a domain holds for an IAM principal that ACTS in it, end to end over the
//! wire.
//!
//! THE RULE under test: a DataZone user profile for an IAM principal is IMPLICIT — the domain
//! holds one for every principal that has acted in it, materialised by the call that first
//! records that principal as the actor rather than by a `CreateUserProfile` call of its own.
//! Such a profile is of type `IAM`, carries the `ACTIVATED` status, reports the principal's
//! own ARN under `details.iam.arn` and carries a minted `UserProfileId`; that id is what every
//! member naming the DataZone user who performed the call reports — a project's `createdBy`
//! and the `PROJECT_OWNER` membership its creator holds included — and `GetUserProfile`
//! answers with it for that principal however a request spells the identity. A principal that
//! has acted in no domain has no profile in any, so a read for it is still the modelled
//! not-found.
//!
//! The rows span what the rule generalises over: WHICH principal acts (the account's own
//! published credential, a session of one role, a session of another, a session of a role IAM
//! holds under a PATH), WHICH call records it as the actor (a project create, a domain-unit
//! create, a glossary create, a domain create), and HOW a later read spells the identity (the
//! principal's ARN, its bare name, the profile's own id). Two further tests pin what the table
//! cannot: that nothing is registered for a principal that has not acted — including one whose
//! call was refused, and one that acted in another domain — and that the principal creating a
//! DOMAIN is a user of it from the instant it exists.
//!
//! DataZone, IAM and the token service are mounted on ONE engine, as the router mounts them:
//! the roles are IAM's records, the sessions are the token service's, and the profiles are
//! DataZone's. Every fixture and every assertion goes over the wire.

use serde_json::{json, Value};

use crate::domain_execution_role::{datazone_trust, seed_role};
use crate::domain_project_lifecycle::urlencode;
use crate::harness::{Answer, Emulator, DEFAULT_ACCESS_KEY_ID};
use crate::identity_policy_authorization::{
    assumed_session, document, element, statement, DOMAIN_EXECUTION_ROLE,
};
// The one reading of `UserProfileId`'s modelled pattern this test target holds, beside the
// suite that first needed it, so every suite asserting the shape of a minted id asserts the
// same pattern.
use crate::user_profiles::is_user_profile_id;

/// The API versions the two awsQuery services take, as their own models declare them.
const IAM_API_VERSION: &str = "2010-05-08";
const STS_API_VERSION: &str = "2011-06-15";

/// The `UserProfileType` an IAM principal's profile reports, and the `UserProfileStatus` a
/// created one holds (smithy_query shape="UserProfileType": IAM | SSO; shape=
/// "UserProfileStatus": ASSIGNED | NOT_ASSIGNED | ACTIVATED | DEACTIVATED).
const PROFILE_TYPE_IAM: &str = "IAM";
const PROFILE_STATUS_ACTIVATED: &str = "ACTIVATED";

/// The designation the creator of a project holds in it, and the error a read of a profile no
/// domain holds is refused with.
const PROJECT_OWNER: &str = "PROJECT_OWNER";
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The project every acting domain of this suite is seeded with, which the glossary cases hang
/// off and the refusal case counts the domain's projects against.
const FIXTURE_PROJECT: &str = "acting-fixture-project";

/// A policy that allows every action of this service on every resource: these cases are about
/// the PROFILE a call registers, not about the IAM decision in front of it
/// ([`crate::identity_policy_authorization`] owns that rule), so each session is allowed what
/// it asks for.
fn allow_everything() -> String {
    document(json!([statement("Allow", "datazone:*", "*")]))
}

/// A policy that allows nothing of this service, so every call it makes falls to IAM's default
/// deny.
fn allow_nothing() -> String {
    document(json!([statement("Allow", "s3:GetObject", "*")]))
}

/// `GetUserProfile` for the identity `identity` in `domain`, read with the account's own
/// credential — which no identity-based policy bounds, so the read reports what the acting
/// call did or did not register.
async fn user_profile(dz: &Emulator, domain: &str, identity: &str) -> Answer {
    dz.call(
        "GET",
        &format!(
            "/v2/domains/{domain}/user-profiles/{}",
            urlencode(identity)
        ),
        None,
    )
    .await
}

/// The `(type, status, details.iam.arn)` an answer reports for an IAM principal's profile.
fn reported_iam_profile(answer: &Answer) -> (String, String, String) {
    (
        answer.s("type"),
        answer.s("status"),
        answer
            .body
            .get("details")
            .and_then(|details| details.get("iam"))
            .and_then(|iam| iam.get("arn"))
            .and_then(Value::as_str)
            .unwrap_or("<absent>")
            .to_string(),
    )
}

/// What a case has its acting principal DO in the domain: the call that records it as the
/// actor.
#[derive(Clone, Copy)]
enum Act {
    Project,
    DomainUnit,
    Glossary,
}

/// What the domain already holds for the acting calls to be made against: a project the
/// glossary cases hang off, and the root domain unit the unit cases are created under.
struct Fixtures {
    project: String,
    root_domain_unit: String,
}

/// Perform `act` in `domain` as the session behind `access_key_id`, and answer the
/// `createdBy` the service attributed the created resource to.
///
/// Every answer is read back through the operation that REPORTS the attribution — the create's
/// own output where the model gives it a `createdBy`, and `GetGlossary` for the create whose
/// output carries none — so what is asserted is what a client is told, never the store.
async fn act_as(
    dz: &Emulator,
    case: &str,
    access_key_id: &str,
    domain: &str,
    fixtures: &Fixtures,
    act: Act,
    label: &str,
) -> String {
    match act {
        Act::Project => {
            let created = dz
                .call_as(
                    access_key_id,
                    "POST",
                    &format!("/v2/domains/{domain}/projects"),
                    Some(json!({ "name": label })),
                )
                .await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: the project create must be served, got {} {:?}",
                created.status, created.body
            );
            created.s("createdBy")
        }
        Act::DomainUnit => {
            let created = dz
                .call_as(
                    access_key_id,
                    "POST",
                    &format!("/v2/domains/{domain}/domain-units"),
                    Some(json!({
                        "name": label,
                        "parentDomainUnitIdentifier": fixtures.root_domain_unit,
                    })),
                )
                .await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: the domain-unit create must be served, got {} {:?}",
                created.status, created.body
            );
            created.s("createdBy")
        }
        Act::Glossary => {
            let created = dz
                .call_as(
                    access_key_id,
                    "POST",
                    &format!("/v2/domains/{domain}/glossaries"),
                    Some(json!({
                        "name": label,
                        "owningProjectIdentifier": fixtures.project,
                    })),
                )
                .await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: the glossary create must be served, got {} {:?}",
                created.status, created.body
            );
            let read = dz
                .call(
                    "GET",
                    &format!("/v2/domains/{domain}/glossaries/{}", created.s("id")),
                    None,
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the created glossary must read back, got {} {:?}",
                read.status, read.body
            );
            read.s("createdBy")
        }
    }
}

/// Create the role `role` under `path` with a trust this account may assume, give it
/// `policy`, assume it, and answer `(access key id, the ARN IAM holds the role under)`.
///
/// What [`assumed_session`] does for a role at the default path, for the case about a role IAM
/// holds under a PATH: the identity a profile is held for is the ARN IAM holds, which carries
/// that path, so neither the assume nor the profile can be addressed by a composed
/// `role/<name>` ARN.
async fn path_role_session(
    dz: &Emulator,
    case: &str,
    path: &str,
    role: &str,
    policy: &str,
) -> (String, String) {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()) },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = dz
        .query(
            "iam",
            format!(
                "Action=CreateRole&Version={IAM_API_VERSION}&RoleName={}&Path={}&\
                 AssumeRolePolicyDocument={}",
                urlencode(role),
                urlencode(path),
                urlencode(&trust)
            ),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role}) under {path} must answer 200, got {status} with {body}"
    );
    let role_arn = element(case, &body, "Arn");
    let (status, body) = dz
        .query(
            "iam",
            format!(
                "Action=PutRolePolicy&Version={IAM_API_VERSION}&RoleName={}&\
                 PolicyName=datazone-access&PolicyDocument={}",
                urlencode(role),
                urlencode(policy)
            ),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy({role}) must answer 200, got {status} with {body}"
    );
    let (status, body) = dz
        .query(
            "sts",
            format!(
                "Action=AssumeRole&Version={STS_API_VERSION}&RoleArn={}&RoleSessionName={}",
                urlencode(&role_arn),
                urlencode("path-author")
            ),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role_arn}) must answer 200, got {status} with {body}"
    );
    (element(case, &body, "AccessKeyId"), role_arn)
}

/// The domain every case of the table below acts in, with the resources those calls need.
async fn acting_domain(dz: &Emulator, name: &str) -> (String, Fixtures) {
    let domain = dz.available_domain(name).await;
    let read = dz.call("GET", &format!("/v2/domains/{domain}"), None).await;
    let root_domain_unit = read.s("rootDomainUnitId");
    let project = dz.project(&domain, FIXTURE_PROJECT).await;
    (
        domain,
        Fixtures {
            project,
            root_domain_unit,
        },
    )
}

#[tokio::test]
async fn a_principal_that_records_itself_as_the_actor_gets_a_profile_in_that_domain() {
    let (dz, engine) = Emulator::with_iam_and_sts();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    let (domain, fixtures) = acting_domain(&dz, "acting-principal-domain").await;

    // The account's own published credential, whose DataZone user every domain holds from the
    // instant it exists.
    let ambient_arn = service_com_amazonaws_datazone_datazone::state::caller_identity_arn();
    let ambient = (
        "the account's own published credential, creating a project",
        DEFAULT_ACCESS_KEY_ID.to_string(),
        ambient_arn.clone(),
        Act::Project,
        "ambient-project",
    );

    // (case, the key the call signs with, the IAM identity it acts as, what it does, the name)
    let mut rows = vec![ambient];
    for (index, (label, act, name)) in [
        ("an assumed-role session, creating a project", Act::Project, "session-project"),
        (
            "an assumed-role session, creating a domain unit",
            Act::DomainUnit,
            "session-domain-unit",
        ),
        (
            "an assumed-role session, creating a glossary",
            Act::Glossary,
            "session-glossary",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let role = format!("acting-principal-{index}");
        let session = assumed_session(&dz, label, &role, Some(&allow_everything())).await;
        let role_arn = ::engine::emulator_arn("iam", "", &format!("role/{role}"));
        rows.push((label, session.access_key_id, role_arn, act, name));
    }
    // A role IAM holds under a PATH: the identity the profile stands for is the ARN IAM holds,
    // path and all.
    let (key, path_role_arn) = path_role_session(
        &dz,
        "a session of a role held under a path, creating a project",
        "/datazone/",
        "acting-principal-path",
        &allow_everything(),
    )
    .await;
    rows.push((
        "a session of a role held under a path, creating a project",
        key,
        path_role_arn,
        Act::Project,
        "path-project",
    ));

    for (case, access_key_id, identity_arn, act, name) in rows {
        let created_by = act_as(
            &dz,
            case,
            &access_key_id,
            &domain,
            &fixtures,
            act,
            name,
        )
        .await;
        let profile = user_profile(&dz, &domain, &identity_arn).await;
        assert_eq!(
            profile.status, 200,
            "case {case:?}: the acting principal {identity_arn} must have a profile, got {} {:?}",
            profile.status, profile.body
        );
        assert_eq!(
            reported_iam_profile(&profile),
            (
                PROFILE_TYPE_IAM.to_string(),
                PROFILE_STATUS_ACTIVATED.to_string(),
                identity_arn.clone()
            ),
            "case {case:?}: expected an ACTIVATED IAM profile for {identity_arn}, got {:?}",
            profile.body
        );
        assert_eq!(
            (profile.s("domainId"), profile.s("id")),
            (domain.clone(), created_by.clone()),
            "case {case:?}: the profile must be the domain's own and the user the create was \
             attributed to ({created_by}), got {:?}",
            profile.body
        );
        assert!(
            is_user_profile_id(&profile.s("id")),
            "case {case:?}: expected a UserProfileId-shaped id, got {:?}",
            profile.s("id")
        );
    }

    // The emulator's own published credential keeps the id every domain holds it under, so a
    // profile registered for another principal is a profile BESIDE it, never in place of it.
    let ambient = user_profile(&dz, &domain, &ambient_arn).await;
    assert_eq!(
        (ambient.status, ambient.s("id")),
        (
            200,
            service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID.to_string()
        ),
        "the account's own credential must keep its own profile, got {} {:?}",
        ambient.status,
        ambient.body
    );
}

#[tokio::test]
async fn the_profile_of_an_acting_principal_answers_every_spelling_of_the_identity() {
    let (dz, engine) = Emulator::with_iam_and_sts();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    let (domain, fixtures) = acting_domain(&dz, "acting-principal-spellings").await;
    let role = "acting-principal-speller";
    let session = assumed_session(&dz, "a session that creates a project", role, Some(&allow_everything()))
        .await;
    let role_arn = ::engine::emulator_arn("iam", "", &format!("role/{role}"));
    let created_by = act_as(
        &dz,
        "a session that creates a project",
        &session.access_key_id,
        &domain,
        &fixtures,
        Act::Project,
        "spelling-project",
    )
    .await;

    // `UserIdentifier` spells one DataZone user three ways: the profile's own id, the
    // principal's ARN and a bare principal NAME (smithy_query shape="UserIdentifier"), and all
    // three address the one profile the acting call registered.
    for (case, identifier) in [
        ("the principal's own ARN", role_arn.clone()),
        ("the role's bare name", role.to_string()),
        ("the profile's own id", created_by.clone()),
    ] {
        let profile = user_profile(&dz, &domain, &identifier).await;
        assert_eq!(
            (profile.status, profile.s("id")),
            (200, created_by.clone()),
            "case {case:?}: {identifier} must reach the acting principal's profile, got {} {:?}",
            profile.status,
            profile.body
        );
        assert_eq!(
            reported_iam_profile(&profile),
            (
                PROFILE_TYPE_IAM.to_string(),
                PROFILE_STATUS_ACTIVATED.to_string(),
                role_arn.clone()
            ),
            "case {case:?}: every spelling must report the same principal, got {:?}",
            profile.body
        );
    }

    // The profile is materialised ONCE: a second call by the same principal is attributed to
    // the profile the first one registered rather than to a second profile.
    let again = act_as(
        &dz,
        "the same session acting a second time",
        &session.access_key_id,
        &domain,
        &fixtures,
        Act::Glossary,
        "spelling-glossary",
    )
    .await;
    assert_eq!(
        again, created_by,
        "the same principal acting again must keep one profile, got {again:?} after {created_by:?}"
    );

    // And the project it created is OWNED by that user: the creator's membership names the
    // profile the create was attributed to, and is the project's only member.
    let project = dz
        .call("GET", &format!("/v2/domains/{domain}/projects"), None)
        .await;
    let created = project
        .body
        .get("items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("name").and_then(Value::as_str) == Some("spelling-project"))
                .cloned()
        })
        .unwrap_or(Value::Null);
    let project_id = created
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string();
    let members = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/projects/{project_id}/memberships"),
            None,
        )
        .await;
    let reported: Vec<(String, String)> = members
        .body
        .get("members")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|member| {
                    (
                        member
                            .get("memberDetails")
                            .and_then(|details| details.get("user"))
                            .and_then(|user| user.get("userId"))
                            .and_then(Value::as_str)
                            .unwrap_or("<absent>")
                            .to_string(),
                        member
                            .get("designation")
                            .and_then(Value::as_str)
                            .unwrap_or("<absent>")
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        reported,
        vec![(created_by.clone(), PROJECT_OWNER.to_string())],
        "the creating principal's user must be the project's only owner, got {:?}",
        members.body
    );
}

#[tokio::test]
async fn a_principal_that_has_not_acted_in_a_domain_has_no_profile_there() {
    let (dz, engine) = Emulator::with_iam_and_sts();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    let (domain, _fixtures) = acting_domain(&dz, "acting-principal-absent").await;
    let (elsewhere, elsewhere_fixtures) = acting_domain(&dz, "acting-principal-elsewhere").await;

    // A role with a session that has called nothing at all.
    let quiet = "acting-principal-quiet";
    assumed_session(&dz, "a session that never called", quiet, Some(&allow_everything())).await;

    // A role whose create was REFUSED, so it performed nothing: no project, and no profile.
    let refused_role = "acting-principal-refused";
    let refused_session = assumed_session(
        &dz,
        "a session whose create is refused",
        refused_role,
        Some(&allow_nothing()),
    )
    .await;
    let refused = dz
        .call_as(
            &refused_session.access_key_id,
            "POST",
            &format!("/v2/domains/{domain}/projects"),
            Some(json!({ "name": "refused-project" })),
        )
        .await;
    assert_eq!(
        refused.status, 403,
        "the unauthorized create must be refused, got {} {:?}",
        refused.status, refused.body
    );

    // A role that acted in ANOTHER domain: a profile belongs to the domain it was registered
    // in, so it is no user of this one.
    let other_role = "acting-principal-other-domain";
    let other_session = assumed_session(
        &dz,
        "a session acting in another domain",
        other_role,
        Some(&allow_everything()),
    )
    .await;
    act_as(
        &dz,
        "a session acting in another domain",
        &other_session.access_key_id,
        &elsewhere,
        &elsewhere_fixtures,
        Act::Project,
        "elsewhere-project",
    )
    .await;

    for (case, role) in [
        ("a principal that has called nothing", quiet),
        ("a principal whose only call was refused", refused_role),
        ("a principal that acted in another domain", other_role),
    ] {
        let identity = ::engine::emulator_arn("iam", "", &format!("role/{role}"));
        let profile = user_profile(&dz, &domain, &identity).await;
        assert_eq!(
            (
                profile.status,
                profile.error_code.as_str(),
                profile.s("message")
            ),
            (
                NOT_FOUND_STATUS,
                NOT_FOUND,
                "User profile not found".to_string()
            ),
            "case {case:?}: {identity} must have no profile in {domain}, got {} {:?}",
            profile.status,
            profile.body
        );
    }
    // Nothing the refused create was about was stored either, so the refusal left the domain
    // exactly as it was: the project it asked for is not listed.
    let listed = dz
        .call("GET", &format!("/v2/domains/{domain}/projects"), None)
        .await;
    let names: Vec<String> = listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        names,
        vec![FIXTURE_PROJECT.to_string()],
        "a refused create must leave the domain's projects as they were, got {names:?}"
    );
}

#[tokio::test]
async fn the_principal_that_creates_a_domain_is_a_user_of_it_from_the_start() {
    let (dz, engine) = Emulator::with_iam_and_sts();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    let role = "acting-principal-founder";
    let case = "a session that creates a domain";
    let session = assumed_session(&dz, case, role, Some(&allow_everything())).await;
    let role_arn = ::engine::emulator_arn("iam", "", &format!("role/{role}"));

    let created = dz
        .call_as(
            &session.access_key_id,
            "POST",
            "/v2/domains",
            Some(crate::harness::with_domain_execution_role(
                json!({ "name": "acting-principal-founded" }),
            )),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the domain create must be served, got {} {:?}",
        created.status, created.body
    );
    let domain = created.s("id");
    let settled = dz.await_domain_status(&domain, "AVAILABLE").await;

    // The creator is a DataZone user of the domain it created, and the user its root domain
    // unit records as creator and owner.
    let profile = user_profile(&dz, &domain, &role_arn).await;
    assert_eq!(
        profile.status, 200,
        "case {case:?}: the founding principal must have a profile, got {} {:?}",
        profile.status, profile.body
    );
    assert_eq!(
        reported_iam_profile(&profile),
        (
            PROFILE_TYPE_IAM.to_string(),
            PROFILE_STATUS_ACTIVATED.to_string(),
            role_arn.clone()
        ),
        "case {case:?}: expected an ACTIVATED IAM profile for {role_arn}, got {:?}",
        profile.body
    );
    let founder = profile.s("id");
    let root_unit = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{domain}/domain-units/{}",
                settled.s("rootDomainUnitId")
            ),
            None,
        )
        .await;
    assert_eq!(
        root_unit.status, 200,
        "case {case:?}: the root domain unit must read back, got {} {:?}",
        root_unit.status, root_unit.body
    );
    let owners: Vec<String> = root_unit
        .body
        .get("owners")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|owner| {
                    owner
                        .get("user")
                        .and_then(|user| user.get("userId"))
                        .and_then(Value::as_str)
                        .unwrap_or("<absent>")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        (root_unit.s("createdBy"), owners),
        (founder.clone(), vec![founder.clone()]),
        "case {case:?}: the root unit must be created and owned by the founding user \
         {founder}, got {:?}",
        root_unit.body
    );
}
