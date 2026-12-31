// SPDX-License-Identifier: CC0-1.0

//! Whether the caller may HAND GLUE the IAM role a job definition names, end to end over the
//! wire.
//!
//! RULE: a Glue job RUNS AS the `Role` its definition names, so writing that definition hands
//! Glue the role — the IAM action `iam:PassRole` performed on the ROLE rather than on anything
//! Glue publishes. A caller whose readable identity-based documents do not allow that hand-over
//! is refused `AccessDeniedException` naming the principal that signed, `iam:PassRole` and the
//! role's own ARN, and nothing is written: the create stores no job and the update leaves the
//! stored job on the role it already had. A caller whose documents DO allow it is served. The
//! decision rests on the (principal, role, service-the-role-goes-to) triple: a grant written for
//! another role says nothing about this one, a grant conditioned on `iam:PassedToService`
//! decides the hand-over for the service it names and withholds it for every other, an explicit
//! `Deny` refuses whatever else allows it, and the account's own published credential — which
//! holds no IAM policies at all — is not bounded by it.
//!
//! IAM and STS are mounted beside this service on ONE engine
//! ([`crate::catalog_identity_authorization::emulator`]), because the documents the decision is
//! taken from are the records `iam:CreateRole` / `iam:PutRolePolicy` wrote and the principal a
//! request speaks for is the session `sts:AssumeRole` minted: what a row is judged against is
//! what those services persisted, never anything this suite handed Glue.
//!
//! The rows differ along what the rule generalises over: WHAT the caller's documents say about
//! the hand-over (nothing at all, every resource, exactly that role, this account's roles by a
//! wildcard, another role only, a grant conditioned on the service the role goes to, one
//! conditioned on another service, and an allow of everything with a deny of that role), WHICH
//! FORM the request names the role in (its ARN and its bare name, which IAM holds one role
//! under), and WHICH write hands the role over (the create of a definition and the update of
//! one).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_identity_authorization::{
    account_id, emulator, glue_as, query, session_of, ACCOUNT_KEY,
};
use crate::crawler_role_trust::glue_trust;

/// The IAM action a caller performs by handing a role to a service, which every refusal below
/// names (IAM User Guide, *granting a user permissions to pass a role to an AWS service*).
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition key naming the service a role is being handed to, the one AWS publishes for
/// that action (`iam:PassedToService`).
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The service principal a Glue job's role is handed to.
const GLUE_SERVICE: &str = "glue.amazonaws.com";

/// A service principal that is NOT the one this hand-over goes to, so a grant scoped to it is
/// shown to decide nothing about a role handed to Glue.
const OTHER_SERVICE: &str = "ec2.amazonaws.com";

/// The role every row hands Glue: this account holds it, with a trust document admitting the
/// Glue service principal.
const JOB_ROLE: &str = "gpr-glue-job-role";

/// A second role of this account, the one an UPDATE moves a job AWAY from — so a refused update
/// can be shown to leave the stored definition on the role it already had.
const PREVIOUS_ROLE: &str = "gpr-previous-job-role";

/// A third role no row hands over, so a grant written for it is shown to grant nothing about the
/// role the request names.
const UNRELATED_ROLE: &str = "gpr-unrelated-role";

/// The ARN of the role `name` of this account, the resource `iam:PassRole` is performed on.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", account_id())
}

/// The message a refusal carries, whatever member the envelope spells it in.
fn refusal_message(answered: &Value) -> String {
    answered["Message"]
        .as_str()
        .or_else(|| answered["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// One `iam:PassRole` statement of `effect` at `resource`, held under `condition` where the row
/// states one.
fn pass_role_statement(effect: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Effect": effect,
        "Action": PASS_ROLE_ACTION,
        "Resource": resource,
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// A `Condition` admitting the hand-over only where the role goes to `service`.
fn passed_to(service: &str) -> Value {
    json!({ "StringEquals": { PASSED_TO_SERVICE_KEY: service } })
}

/// The documents in force on a row's caller: a grant of every Glue action — so only the
/// hand-over half of the decision can refuse a row — beside whatever the row says about
/// `iam:PassRole`.
fn caller_document(pass_role: &[Value]) -> Value {
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": "glue:*",
        "Resource": "*",
    })];
    statements.extend(pass_role.iter().cloned());
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// Create the IAM role `name` with a trust document admitting the Glue service principal, which
/// is what makes it a role Glue could run a job as.
async fn given_job_role(router: &MultiServiceRouter, name: &str) {
    query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", glue_trust()),
        ],
    )
    .await;
}

/// The job definition body a row submits, running as `role` as sent.
fn job_definition(name: &str, role: &str) -> Value {
    json!({
        "Name": name,
        "Role": role,
        "Command": { "Name": "glueetl", "ScriptLocation": "s3://etl-scripts/pass-role.py" },
    })
}

/// The `Role` the stored job definition `name` carries, read back as the ACCOUNT itself — the
/// one reader that says what the store really holds.
async fn stored_role(router: &MultiServiceRouter, name: &str) -> Option<String> {
    let (status, body) = glue_as(router, ACCOUNT_KEY, "GetJob", &json!({ "JobName": name })).await;
    if status != 200 {
        return None;
    }
    Some(body["Job"]["Role"].as_str().unwrap_or_default().to_string())
}

/// One row: what the caller's documents say about the hand-over, the form the request names the
/// role in, and whether the hand-over is permitted.
struct Row {
    /// The case this row is, named in every assertion it makes.
    case: &'static str,
    /// The `iam:PassRole` statements in force on this row's caller.
    pass_role: Vec<Value>,
    /// Whether the request hands the role over by its bare NAME rather than by its ARN.
    by_name: bool,
    /// Whether the documents permit the hand-over.
    allowed: bool,
    /// The clause a refusal of this row carries: which of IAM's ways of reaching a deny withheld
    /// the grant.
    clause: &'static str,
}

/// IAM's default deny, which names the action nothing granted.
const NO_GRANT: &str = "because no identity-based policy allows the iam:PassRole action";

/// The clause a request an explicit `Deny` refuses carries.
const EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// Every row of the table. The grants are the shapes IAM admits for this action: a resource
/// wildcard, one role's own ARN, a wildcard over the account's roles, another role, and a clause
/// over the service the role is passed to.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a caller holding no iam:PassRole at all",
            pass_role: Vec::new(),
            by_name: false,
            allowed: false,
            clause: NO_GRANT,
        },
        Row {
            case: "a caller allowed iam:PassRole on every resource",
            pass_role: vec![pass_role_statement("Allow", "*", None)],
            by_name: false,
            allowed: true,
            clause: "",
        },
        Row {
            case: "a caller allowed iam:PassRole on exactly the role it hands over",
            pass_role: vec![pass_role_statement("Allow", &role_arn(JOB_ROLE), None)],
            by_name: false,
            allowed: true,
            clause: "",
        },
        Row {
            case: "a caller allowed iam:PassRole on this account's roles by a wildcard",
            pass_role: vec![pass_role_statement("Allow", &role_arn("*"), None)],
            by_name: false,
            allowed: true,
            clause: "",
        },
        Row {
            case: "a caller allowed iam:PassRole on another role only",
            pass_role: vec![pass_role_statement("Allow", &role_arn(UNRELATED_ROLE), None)],
            by_name: false,
            allowed: false,
            clause: NO_GRANT,
        },
        Row {
            case: "a caller whose grant is conditioned on the service the role goes to",
            pass_role: vec![pass_role_statement(
                "Allow",
                &role_arn(JOB_ROLE),
                Some(passed_to(GLUE_SERVICE)),
            )],
            by_name: false,
            allowed: true,
            clause: "",
        },
        Row {
            case: "a caller whose grant is conditioned on another service",
            pass_role: vec![pass_role_statement(
                "Allow",
                &role_arn(JOB_ROLE),
                Some(passed_to(OTHER_SERVICE)),
            )],
            by_name: false,
            allowed: false,
            clause: NO_GRANT,
        },
        Row {
            case: "a caller allowed iam:PassRole everywhere and denied it on that role",
            pass_role: vec![
                pass_role_statement("Allow", "*", None),
                pass_role_statement("Deny", &role_arn(JOB_ROLE), None),
            ],
            by_name: false,
            allowed: false,
            clause: EXPLICIT_DENY,
        },
        Row {
            case: "a caller handing the role over by its bare name with no grant",
            pass_role: Vec::new(),
            by_name: true,
            allowed: false,
            clause: NO_GRANT,
        },
        Row {
            case: "a caller handing the role over by its bare name, granted on its ARN",
            pass_role: vec![pass_role_statement("Allow", &role_arn(JOB_ROLE), None)],
            by_name: true,
            allowed: true,
            clause: "",
        },
    ]
}

/// Hold `answered` to the refusal the rule states: the modelled `AccessDeniedException`, naming
/// the principal that signed, `iam:PassRole` and the role's own ARN.
fn assert_refused(
    case: &str,
    operation: &str,
    status: u16,
    answered: &Value,
    caller_role: &str,
    clause: &str,
) {
    assert_eq!(
        status, 400,
        "case {case:?} / {operation}: a hand-over no document allows must be refused, got \
         {status} with {answered:?}"
    );
    assert_eq!(
        answered["__type"].as_str(),
        Some("AccessDeniedException"),
        "case {case:?} / {operation}: expected the modelled refusal, got {answered:?}"
    );
    let message = refusal_message(answered);
    let expected_tail = format!(
        "is not authorized to perform: {PASS_ROLE_ACTION} on resource: {} {clause}",
        role_arn(JOB_ROLE)
    );
    assert!(
        message.starts_with("User: ") && message.ends_with(&expected_tail),
        "case {case:?} / {operation}: expected a refusal ending {expected_tail:?}, got {message:?}"
    );
    assert!(
        message.contains(&format!("assumed-role/{caller_role}/")),
        "case {case:?} / {operation}: expected the refusal to name the principal that signed, got \
         {message:?}"
    );
}

/// RULE: writing a Glue job definition hands Glue the role it names, so it is served only where
/// the caller's own identity-based documents allow `iam:PassRole` on that role for this service —
/// and a refused write stores nothing, leaving a stored definition on the role it already had.
#[tokio::test]
async fn a_job_definitions_role_is_handed_over_only_where_iam_allows_the_pass() {
    let router = emulator();
    for role in [JOB_ROLE, PREVIOUS_ROLE, UNRELATED_ROLE] {
        given_job_role(&router, role).await;
    }

    // The account's own published credential holds no IAM policies, so it is not bounded by this
    // decision: it is what every row's stored job is created and read with.
    let (status, answered) = glue_as(
        &router,
        ACCOUNT_KEY,
        "CreateJob",
        &job_definition("gpr-account-create", &role_arn(JOB_ROLE)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the account's own credential\" / CreateJob: must be served, got {status} with \
         {answered:?}"
    );

    for (index, row) in rows().into_iter().enumerate() {
        let caller_role = format!("gpr-caller-{index}");
        let key = session_of(&router, &caller_role, Some(caller_document(&row.pass_role))).await;
        let handed = if row.by_name {
            JOB_ROLE.to_string()
        } else {
            role_arn(JOB_ROLE)
        };

        // The CREATE: a definition this caller may not hand the role to is refused, and the job
        // it would have stored is not there for the account's own reader either.
        let created = format!("gpr-created-{index}");
        let (status, answered) =
            glue_as(&router, &key, "CreateJob", &job_definition(&created, &handed)).await;
        if row.allowed {
            assert_eq!(
                status, 200,
                "case {:?} / CreateJob: a permitted hand-over must be served, got {status} with \
                 {answered:?}",
                row.case
            );
            let stored = stored_role(&router, &created).await;
            assert_eq!(
                stored.as_deref(),
                Some(handed.as_str()),
                "case {:?} / CreateJob: the stored job must carry the role as sent, got \
                 {stored:?}",
                row.case
            );
        } else {
            assert_refused(
                row.case,
                "CreateJob",
                status,
                &answered,
                &caller_role,
                row.clause,
            );
            let stored = stored_role(&router, &created).await;
            assert_eq!(
                stored, None,
                "case {:?} / CreateJob: a refused create must store no job, got {stored:?}",
                row.case
            );
        }

        // The UPDATE: a job standing on another role, moved onto this one by the same caller. A
        // refused update leaves the definition where it was.
        let updated = format!("gpr-updated-{index}");
        let (status, answered) = glue_as(
            &router,
            ACCOUNT_KEY,
            "CreateJob",
            &job_definition(&updated, &role_arn(PREVIOUS_ROLE)),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup for case {:?}: CreateJob must be served for the account, got {status} with \
             {answered:?}",
            row.case
        );
        let (status, answered) = glue_as(
            &router,
            &key,
            "UpdateJob",
            &json!({
                "JobName": updated,
                "JobUpdate": {
                    "Role": handed,
                    "Command": {
                        "Name": "glueetl",
                        "ScriptLocation": "s3://etl-scripts/pass-role.py",
                    },
                },
            }),
        )
        .await;
        let stored = stored_role(&router, &updated).await;
        if row.allowed {
            assert_eq!(
                status, 200,
                "case {:?} / UpdateJob: a permitted hand-over must be served, got {status} with \
                 {answered:?}",
                row.case
            );
            assert_eq!(
                stored.as_deref(),
                Some(handed.as_str()),
                "case {:?} / UpdateJob: the stored job must carry the role the update named, got \
                 {stored:?}",
                row.case
            );
        } else {
            assert_refused(
                row.case,
                "UpdateJob",
                status,
                &answered,
                &caller_role,
                row.clause,
            );
            assert_eq!(
                stored.as_deref(),
                Some(role_arn(PREVIOUS_ROLE).as_str()),
                "case {:?} / UpdateJob: a refused update must leave the job on its previous role, \
                 got {stored:?}",
                row.case
            );
        }
    }

    // The hand-over is decided on the ROLE and not on the job: a caller granted the pass of one
    // role is refused the identical create naming another, and the refusal names the role the
    // request carried.
    let key = session_of(
        &router,
        "gpr-caller-one-role",
        Some(caller_document(&[pass_role_statement(
            "Allow",
            &role_arn(JOB_ROLE),
            None,
        )])),
    )
    .await;
    let (status, answered) = glue_as(
        &router,
        &key,
        "CreateJob",
        &job_definition("gpr-other-role", &role_arn(UNRELATED_ROLE)),
    )
    .await;
    assert_eq!(
        answered["__type"].as_str(),
        Some("AccessDeniedException"),
        "case \"a role the grant does not name\" / CreateJob: expected the modelled refusal, got \
         {status} with {answered:?}"
    );
    let message = refusal_message(&answered);
    assert!(
        message.ends_with(&format!(
            "is not authorized to perform: {PASS_ROLE_ACTION} on resource: {} {NO_GRANT}",
            role_arn(UNRELATED_ROLE)
        )),
        "case \"a role the grant does not name\" / CreateJob: expected the refusal to name the \
         role the request carried, got {message:?}"
    );
}
