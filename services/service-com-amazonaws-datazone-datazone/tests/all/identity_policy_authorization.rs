// SPDX-License-Identifier: CC0-1.0

//! Whether the IAM policies in force on the CALLER let it perform the DataZone action it asks
//! for, end to end over the wire.
//!
//! THE RULE under test: AWS decides authorization at the IAM layer, ahead of the service, so a
//! DataZone call is served only where the identity-based policies in force on the principal its
//! credential names ALLOW `datazone:<OperationName>` on the resource the request addresses —
//! for a domain-scoped route, the domain it is scoped to
//! (`arn:aws:datazone:<region>:<account>:domain/<id>`, the ARN `CreateDomain` reports). Every
//! other call is refused HTTP 403 `AccessDeniedException` carrying IAM's own sentence for that
//! refusal, and PERFORMS NOTHING: the project is not created, so its would-be creator is never
//! listed as its owner.
//!
//! The rows span what the rule generalises over: which effect the session's policy states, which
//! action it names (the one asked for, a wildcard over this service, another action of it),
//! which resource it is scoped to (the domain addressed, every resource, another domain), how
//! many statements the document carries, and a session carrying no policy at all. Two further
//! tests pin what the table cannot: that the decision is taken for EVERY operation of this
//! service rather than for the create alone, and that it is read from the IAM store on each
//! call — a policy written after the session was minted takes effect on the next one, and
//! deleting it lifts the grant again.
//!
//! DataZone, IAM and the token service are mounted on ONE engine, as the router mounts them:
//! the role and its inline policy are IAM's records, the session is the token service's, and the
//! decision about each DataZone call is DataZone's. Every fixture and every assertion goes over
//! the wire.

use serde_json::{json, Value};

use crate::domain_execution_role::{datazone_trust, seed_role};
use crate::domain_project_lifecycle::urlencode;
use crate::harness::{Emulator, DEFAULT_ACCESS_KEY_ID};

/// The policy-language version every document below states.
const POLICY_VERSION: &str = "2012-10-17";

/// The API versions the two awsQuery services take, as their own models declare them.
const IAM_API_VERSION: &str = "2010-05-08";
const STS_API_VERSION: &str = "2011-06-15";

/// The `RoleSessionName` every `AssumeRole` here asks for — the last segment of the
/// assumed-role ARN a refusal names as the principal.
const SESSION_NAME: &str = "project-author";

/// The Region every call of this suite signs for ([`crate::harness::Emulator::call_as`]), and
/// the one every ARN below names.
const REGION: &str = "us-west-2";

/// The error this service refuses an unauthorized request with, and the status its model gives
/// that shape (`smithy_query(query="operation", operation="CreateProject")`:
/// `AccessDeniedException`, `httpError: 403`).
pub(crate) const ACCESS_DENIED: &str = "AccessDeniedException";
pub(crate) const ACCESS_DENIED_STATUS: u16 = 403;

/// The role every `CreateDomain` of this suite names, which DataZone resolves against the IAM
/// mounted beside it: the domain create is refused unless the account holds a role the service
/// can assume ([`crate::domain_execution_role`]), so every case seeds it first.
pub(crate) const DOMAIN_EXECUTION_ROLE: &str = "AmazonDataZoneDomainExecution";

/// The sentence AWS refuses an unauthorized request with: the principal that signed, the action
/// it asked for, the resource it asked for, and which of IAM's rules withheld the grant.
///
/// Written out here rather than taken from the crate the service words it with, so this suite
/// pins the wording.
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    format!("User: {principal} is not authorized to perform: {action} on resource: {resource} {reason}")
}

/// The reason clause of a refusal that fell to IAM's DEFAULT deny: no readable statement allows
/// the action on the resource addressed.
fn because_no_policy_allows(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}

/// The reason clause of a refusal an explicit `Deny` took.
const EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// The ARN of the domain `domain_id`, which is the resource every domain-scoped call of this
/// service is judged against — the value `CreateDomain` reports as the domain's `arn`.
pub(crate) fn domain_arn(domain_id: &str) -> String {
    ::engine::emulator_arn("datazone", REGION, &format!("domain/{domain_id}"))
}

/// One identity-based policy document over `statements`.
pub(crate) fn document(statements: Value) -> String {
    json!({ "Version": POLICY_VERSION, "Statement": statements }).to_string()
}

/// One statement: `effect` for `action` on `resource`.
pub(crate) fn statement(effect: &str, action: &str, resource: &str) -> Value {
    json!({ "Effect": effect, "Action": action, "Resource": resource })
}

/// The trust document a role every case assumes carries: this account may assume it.
fn trust_policy() -> String {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()) },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The text of the first `<name>` element of an awsQuery answer, read with the maintained XML
/// reader this workspace already reads an awsQuery answer with.
pub(crate) fn xml_element(body: &str, name: &str) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(body);
    let mut inside = false;
    let mut text = String::new();
    loop {
        match reader
            .read_event()
            .unwrap_or_else(|error| panic!("the answer must be well-formed XML: {error}"))
        {
            quick_xml::events::Event::Start(start) => {
                inside = start.name().as_ref() == name.as_bytes();
                text.clear();
            }
            quick_xml::events::Event::Text(chunk) if inside => {
                text.push_str(&chunk.xml10_content().unwrap_or_default());
            }
            quick_xml::events::Event::End(end) => {
                if end.name().as_ref() == name.as_bytes() && !text.is_empty() {
                    return Some(text);
                }
                inside = false;
                text.clear();
            }
            quick_xml::events::Event::Eof => return None,
            _ => {}
        }
    }
}

/// The `<name>` element an answer that must carry one holds.
pub(crate) fn element(case: &str, body: &str, name: &str) -> String {
    xml_element(body, name)
        .unwrap_or_else(|| panic!("case {case:?}: the answer must carry <{name}>, got {body}"))
}

/// One session a DataZone call is made with: the access key id it signs with, and the principal
/// ARN a refusal of it must blame — the assumed-role ARN the token service reports.
pub(crate) struct Session {
    pub(crate) access_key_id: String,
    pub(crate) principal_arn: String,
}

/// Create the IAM role `role`, give it `document` as an inline policy when it carries one,
/// assume it, and answer the session a case then calls DataZone with.
///
/// Every step is a wire call to the service that owns it, so the policy in force is the one
/// `iam:PutRolePolicy` wrote and the credential is the one `sts:AssumeRole` minted.
pub(crate) async fn assumed_session(
    dz: &Emulator,
    case: &str,
    role: &str,
    policy: Option<&str>,
) -> Session {
    let (status, body) = dz
        .query(
            "iam",
            format!(
                "Action=CreateRole&Version={IAM_API_VERSION}&RoleName={}&\
                 AssumeRolePolicyDocument={}",
                urlencode(role),
                urlencode(&trust_policy())
            ),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role}) must answer 200, got {status} with {body}"
    );
    if let Some(policy) = policy {
        put_role_policy(dz, case, role, policy).await;
    }
    assume_role(dz, case, role).await
}

/// Write `policy` as the inline policy of `role`, the way a client gives a role its
/// permissions.
pub(crate) async fn put_role_policy(dz: &Emulator, case: &str, role: &str, policy: &str) {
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
}

/// Take that inline policy away again, which lifts every grant it carried.
async fn delete_role_policy(dz: &Emulator, case: &str, role: &str) {
    let (status, body) = dz
        .query(
            "iam",
            format!(
                "Action=DeleteRolePolicy&Version={IAM_API_VERSION}&RoleName={}&\
                 PolicyName=datazone-access",
                urlencode(role)
            ),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteRolePolicy({role}) must answer 200, got {status} with {body}"
    );
}

/// Assume `role` and answer the session the token service minted for it.
async fn assume_role(dz: &Emulator, case: &str, role: &str) -> Session {
    let role_arn = ::engine::emulator_arn("iam", "", &format!("role/{role}"));
    let (status, body) = dz
        .query(
            "sts",
            format!(
                "Action=AssumeRole&Version={STS_API_VERSION}&RoleArn={}&RoleSessionName={}",
                urlencode(&role_arn),
                urlencode(SESSION_NAME)
            ),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role_arn}) must answer 200, got {status} with {body}"
    );
    Session {
        access_key_id: element(case, &body, "AccessKeyId"),
        principal_arn: element(case, &body, "Arn"),
    }
}

/// Ask `domain` for the ids of the projects it holds, with the account's own credential — which
/// no identity-based policy bounds, so this read answers whatever a refused call did or did not
/// leave behind.
async fn project_ids(dz: &Emulator, domain: &str) -> Vec<String> {
    let listed = dz
        .call("GET", &format!("/v2/domains/{domain}/projects"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "ListProjects({domain}) must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Create a project in `domain` as the session behind `access_key_id`.
async fn create_project_as(
    dz: &Emulator,
    access_key_id: &str,
    domain: &str,
    name: &str,
) -> crate::harness::Answer {
    dz.call_as(
        access_key_id,
        "POST",
        &format!("/v2/domains/{domain}/projects"),
        Some(json!({ "name": name })),
    )
    .await
}

/// What a case expects of its call: the project it creates, or the reason clause of the refusal
/// it is answered with.
enum Expected {
    Served,
    Refused(String),
}

#[tokio::test]
async fn a_project_create_is_refused_unless_the_sessions_policy_allows_it() {
    let (dz, engine) = Emulator::with_iam_and_sts();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    let domain = dz.available_domain("identity-authz-domain").await;
    let elsewhere = dz.available_domain("identity-authz-elsewhere").await;
    let addressed = domain_arn(&domain);
    let action = "datazone:CreateProject";
    let allow = statement("Allow", action, &addressed);

    // (case, the document in force on the session, what the create is answered with)
    let rows: Vec<(&str, Option<String>, Expected)> = vec![
        (
            "a grant naming the action and the domain addressed",
            Some(document(json!([allow]))),
            Expected::Served,
        ),
        (
            "a grant reaching the action through a wildcard over this service",
            Some(document(json!([statement("Allow", "datazone:*", "*")]))),
            Expected::Served,
        ),
        (
            "a grant of the action on every resource",
            Some(document(json!([statement("Allow", action, "*")]))),
            Expected::Served,
        ),
        (
            "a grant beside a statement about another service",
            Some(document(json!([
                statement("Allow", "s3:GetObject", "*"),
                statement("Allow", action, &addressed),
            ]))),
            Expected::Served,
        ),
        (
            // The reported case: the session's role policy does not allow the action.
            "a document naming only another action of this service",
            Some(document(json!([statement(
                "Allow",
                "datazone:GetProject",
                "*"
            )]))),
            Expected::Refused(because_no_policy_allows(action)),
        ),
        (
            "a grant of the action on ANOTHER domain",
            Some(document(json!([statement(
                "Allow",
                action,
                &domain_arn(&elsewhere)
            )]))),
            Expected::Refused(because_no_policy_allows(action)),
        ),
        (
            "no policy at all",
            None,
            Expected::Refused(because_no_policy_allows(action)),
        ),
        (
            "an explicit deny beside the grant, whichever order it is written in",
            Some(document(json!([
                statement("Allow", action, &addressed),
                statement("Deny", action, "*"),
            ]))),
            Expected::Refused(EXPLICIT_DENY.to_string()),
        ),
        (
            "an explicit deny of every action of this service",
            Some(document(json!([statement("Deny", "datazone:*", &addressed)]))),
            Expected::Refused(EXPLICIT_DENY.to_string()),
        ),
    ];

    for (index, (case, policy, expected)) in rows.into_iter().enumerate() {
        let role = format!("identity-authz-{index}");
        let session = assumed_session(&dz, case, &role, policy.as_deref()).await;
        let before = project_ids(&dz, &domain).await;
        let name = format!("project-{index}");
        let created = create_project_as(&dz, &session.access_key_id, &domain, &name).await;
        let after = project_ids(&dz, &domain).await;
        match expected {
            Expected::Served => {
                assert_eq!(
                    created.status, 201,
                    "case {case:?}: expected the create to be served, got {} {:?}",
                    created.status, created.body
                );
                // Read the project back through the domain's own listing and its read: a
                // served create is stored, not merely answered.
                let id = created.s("id");
                assert!(
                    after.contains(&id) && !before.contains(&id),
                    "case {case:?}: the created project {id:?} must be listed, got {after:?}"
                );
                let read = dz
                    .call("GET", &format!("/v2/domains/{domain}/projects/{id}"), None)
                    .await;
                assert_eq!(
                    (read.status, read.s("name")),
                    (200, name.clone()),
                    "case {case:?}: the created project must read back, got {} {:?}",
                    read.status,
                    read.body
                );
            }
            Expected::Refused(reason) => {
                let expected_message =
                    not_authorized(&session.principal_arn, action, &addressed, &reason);
                assert_eq!(
                    (
                        created.status,
                        created.error_code.as_str(),
                        created.s("message")
                    ),
                    (ACCESS_DENIED_STATUS, ACCESS_DENIED, expected_message),
                    "case {case:?}: expected the refusal IAM states, got {} {:?}",
                    created.status,
                    created.body
                );
                // Nothing was performed: the domain holds no further project, so the caller
                // the create was refused for is the owner of nothing.
                assert_eq!(
                    after, before,
                    "case {case:?}: a refused create must store no project, got {after:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn every_operation_of_this_service_is_decided_against_its_own_action() {
    let (dz, engine) = Emulator::with_iam_and_sts();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    let domain = dz.available_domain("identity-authz-surface").await;
    let addressed = domain_arn(&domain);
    // A session allowed exactly ONE action of this service, on the domain addressed.
    let session = assumed_session(
        &dz,
        "a session allowed one action",
        "identity-authz-surface",
        Some(&document(json!([statement(
            "Allow",
            "datazone:CreateProject",
            &addressed
        )]))),
    )
    .await;

    let created = create_project_as(&dz, &session.access_key_id, &domain, "the-one-project").await;
    assert_eq!(
        created.status, 201,
        "the one action the policy allows must be served, got {} {:?}",
        created.status, created.body
    );
    let project = created.s("id");

    // (case, method, the URI, the action the refusal must name, the resource it must name)
    let rows: Vec<(&str, &str, String, &str, String)> = vec![
        (
            "a read of the project this very session created",
            "GET",
            format!("/v2/domains/{domain}/projects/{project}"),
            "datazone:GetProject",
            addressed.clone(),
        ),
        (
            "the listing of the domain's projects",
            "GET",
            format!("/v2/domains/{domain}/projects"),
            "datazone:ListProjects",
            addressed.clone(),
        ),
        (
            "a read of the domain itself",
            "GET",
            format!("/v2/domains/{domain}"),
            "datazone:GetDomain",
            addressed.clone(),
        ),
        (
            "a read of a domain unit inside the domain",
            "GET",
            format!("/v2/domains/{domain}/domain-units/4jr2ay5uvwg1"),
            "datazone:GetDomainUnit",
            addressed.clone(),
        ),
    ];
    for (case, method, uri, action, resource) in rows {
        let answered = dz.call_as(&session.access_key_id, method, &uri, None).await;
        assert_eq!(
            (
                answered.status,
                answered.error_code.as_str(),
                answered.s("message")
            ),
            (
                ACCESS_DENIED_STATUS,
                ACCESS_DENIED,
                not_authorized(
                    &session.principal_arn,
                    action,
                    &resource,
                    &because_no_policy_allows(action)
                )
            ),
            "case {case:?}: expected the refusal IAM states for {action}, got {} {:?}",
            answered.status,
            answered.body
        );
    }

    // A route that addresses no resource of this service — the domain collection — is judged
    // against the action alone, so the sentence closes after it.
    let listed = dz
        .call_as(&session.access_key_id, "GET", "/v2/domains", None)
        .await;
    assert_eq!(
        (listed.status, listed.error_code.as_str(), listed.s("message")),
        (
            ACCESS_DENIED_STATUS,
            ACCESS_DENIED,
            format!(
                "User: {} is not authorized to perform: datazone:ListDomains {}",
                session.principal_arn,
                because_no_policy_allows("datazone:ListDomains")
            )
        ),
        "the domain listing must be refused naming the action alone, got {} {:?}",
        listed.status,
        listed.body
    );

    // And the account's own published credential, which holds no IAM policies, still reads
    // everything the session may not.
    let read = dz
        .call_as(
            DEFAULT_ACCESS_KEY_ID,
            "GET",
            &format!("/v2/domains/{domain}/projects/{project}"),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "the account's own credential must still be served, got {} {:?}",
        read.status, read.body
    );
}

#[tokio::test]
async fn the_policy_in_force_is_read_from_iam_on_every_call() {
    let (dz, engine) = Emulator::with_iam_and_sts();
    seed_role(&engine, DOMAIN_EXECUTION_ROLE, Some(datazone_trust()));
    let domain = dz.available_domain("identity-authz-written-later").await;
    let addressed = domain_arn(&domain);
    let role = "identity-authz-written-later";
    let case = "a session minted before any policy was written";
    let session = assumed_session(&dz, case, role, None).await;
    let grant = document(json!([statement(
        "Allow",
        "datazone:CreateProject",
        &addressed
    )]));

    // Nothing in force yet: the create falls to IAM's default deny and stores nothing.
    let refused = create_project_as(&dz, &session.access_key_id, &domain, "before-the-grant").await;
    assert_eq!(
        (refused.status, refused.error_code.as_str()),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case {case:?}: expected the default deny, got {} {:?}",
        refused.status,
        refused.body
    );
    assert!(
        project_ids(&dz, &domain).await.is_empty(),
        "case {case:?}: a refused create must store no project"
    );

    // The document `iam:PutRolePolicy` writes takes effect on the NEXT call, with no new
    // session minted for it.
    put_role_policy(&dz, case, role, &grant).await;
    let served = create_project_as(&dz, &session.access_key_id, &domain, "after-the-grant").await;
    assert_eq!(
        served.status, 201,
        "case {case:?}: the grant must take effect on the next call, got {} {:?}",
        served.status, served.body
    );
    assert_eq!(
        project_ids(&dz, &domain).await,
        vec![served.s("id")],
        "case {case:?}: the served create must store exactly its own project"
    );

    // And deleting it lifts the grant again, for the same credential.
    delete_role_policy(&dz, case, role).await;
    let refused_again =
        create_project_as(&dz, &session.access_key_id, &domain, "after-the-delete").await;
    assert_eq!(
        (refused_again.status, refused_again.error_code.as_str()),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case {case:?}: deleting the policy must lift the grant, got {} {:?}",
        refused_again.status,
        refused_again.body
    );
    assert_eq!(
        project_ids(&dz, &domain).await,
        vec![served.s("id")],
        "case {case:?}: the refused create must leave the store as it was"
    );
}
