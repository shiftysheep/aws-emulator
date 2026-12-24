// SPDX-License-Identifier: CC0-1.0

//! Where the `AccessDenied` message of a call refused to a session THIS service minted ENDS:
//! at the pointer to the authorization detail of the decision that refused it.
//!
//! RULE: a refusal the identity service reaches because no identity-based grant was in force
//! states its sentence — `User: ` + the ARN of the principal that signed + ` is not authorized
//! to perform: ` + the action + ` on resource: ` + the resource + ` because no identity-based
//! policy allows the <action> action` — and then CLOSES with AWS's pointer at that decision's
//! authorization detail: `. Go to <the console address of the authorization details> for
//! complete details, or call the GetRequestAuthorizationDetails API with the following
//! authorization id: <authorization id>`. The clause is fixed text apart from the id, which is
//! minted per refused request and named twice, once in the console address and once as the id
//! to read the detail back with; the console it addresses is the partition's, so its host and
//! its `region` parameter are the same for every request whatever Region the refused call was
//! addressed to. A grant the decision READ can leave a session's refusal the sentence alone,
//! but only where it could have applied to a request that credential makes: a clause comparing
//! a fact settled when the credential was MINTED — the instant the session it belongs to was
//! issued — stands between the grant and every request the credential signs, so for that
//! credential no grant about the action is in force at all and its refusal carries the pointer
//! like every other refusal of that family. A credential scoped down from such a session
//! belongs to that same session and answers with the same issue instant, so each layer is
//! refused and worded exactly as the session itself is.
//!
//! And the pointer is BACKED: the id it hands out resolves, through the very API the sentence
//! names, to the record of this decision — the action and the resource it was reached on —
//! served by the service that owns authorization details, mounted here beside this service and
//! the identity service on one shared engine, as the router mounts them.
//!
//! Three crates have to agree for any of it to hold — this service mints the session and the
//! layers scoped down from it, the identity service holds the role's documents and words the
//! refusal, and the authorization-details service serves the record — so no single crate's own
//! fixture can drive it: `tests/all/token_issue_time_conditions.rs` pins which calls such a
//! clause DECIDES, and this suite pins what the refusal it decides READS as.
//!
//! The rows differ along what the rule generalises over: which side of the cut-off the session
//! was issued on, how many scope-down layers stand between it and the credential that signs
//! (none, one, two), which comparison over the issue instant withheld the grant, and whether
//! the grant is written about the role the call addresses or about every resource. No row
//! depends on how fast the host runs: the cut-off is read off the clock BETWEEN the two mints,
//! so which side of it each session was issued on is settled before any document is written.

use super::assume_role_denial_detail_resolves::{
    authorization_details, emulator_with_authorization_details,
};
use super::sts_sessions::{
    AUTHORIZATION_DETAILS_API, AUTHORIZATION_DETAILS_CONSOLE, authorization_id, call, element,
    member, now_secs,
};
use super::token_issue_time_conditions::{
    after_the_second_of, get_role, iam_call, scoped_down, stated, trust,
};

/// The access key id the sessions are minted with: the account's own credential, which no
/// identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORPOINTER01";

/// The role every row reads, and the inline document each row replaces on it.
const ROLE_NAME: &str = "IssueTimePointer";
const POLICY_NAME: &str = "issue-time";

/// The action the refused call is decided on, as the refusal names it.
const IAM_ACTION: &str = "iam:GetRole";

/// The alphabet the modelled `authorizationId` admits
/// (`GetRequestAuthorizationDetailsInput$authorizationId`, pattern
/// `^[0123456789abcdefghijklmnopqrstuvwxyz]+$`), which the id the pointer hands out has to be
/// spelled in for the read the pointer names to accept it.
const AUTHORIZATION_ID_ALPHABET: &str = "0123456789abcdefghijklmnopqrstuvwxyz";

/// How far past the cut-off the instant a `DateGreaterThan` row compares against lies: far
/// enough that every session of this suite was issued before it.
const FAR_AHEAD_SECONDS: i64 = 3_600;

/// The effect the record of a refusal nothing allowed reports for its evaluation
/// (`EvaluatedEffect`: "IMPLICIT_DENY - The action was denied because no policy allowed it").
const IMPLICIT_DENY: &str = "IMPLICIT_DENY";

/// The role document a row is decided by: the scope-down this suite mints layers with, and
/// `iam:GetRole` on `resource` narrowed by `operator` over the instant the signing session was
/// issued.
fn document(resource: &str, operator: &str, instant: i64) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"sts:GetScopedCredentials","Resource":"*"}},{{"Effect":"Allow","Action":"iam:GetRole","Resource":"{resource}","Condition":{{"{operator}":{{"aws:TokenIssueTime":"{}"}}}}}}]}}"#,
        stated(instant)
    )
}

/// The WHOLE message a refusal of `iam:GetRole` to `session_arn` must read as, for a decision
/// filed under `authorization_id`: the sentence, and then the pointer naming that id twice.
fn expected_message(session_arn: &str, role_name: &str, authorization_id: &str) -> String {
    format!(
        "User: {session_arn} is not authorized to perform: {IAM_ACTION} on resource: \
         role {role_name} because no identity-based policy allows the {IAM_ACTION} \
         action{AUTHORIZATION_DETAILS_CONSOLE}{authorization_id}\
         {AUTHORIZATION_DETAILS_API}{authorization_id}"
    )
}

/// A session of `role_arn` named `session_name`: the access key id it was minted under, and the
/// ARN of the principal it speaks for, which is what a refusal of its calls names as the caller.
async fn assumed_session(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    role_arn: &str,
    session_name: &str,
) -> (String, String) {
    let (status, body) = call(
        router,
        ACCOUNT_KEY,
        "AssumeRole",
        &[
            ("RoleArn", role_arn.to_string()),
            ("RoleSessionName", session_name.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: assuming the role as {session_name:?} must succeed, got {status}: {body}"
    );
    (
        member(case, &body, "AccessKeyId"),
        member(case, &body, "Arn"),
    )
}

/// One row: which session signs, how many layers stand between it and the credential, what the
/// grant of the refused action is written about, which comparison narrows it, and whether the
/// grant reaches the credential at all.
struct Row {
    case: &'static str,
    /// Whether the session was issued BEFORE the cut-off, as against at or after it.
    early: bool,
    layers: usize,
    /// Whether the grant names the role the call addresses, as against every resource.
    names_the_role: bool,
    /// The comparison the grant is narrowed by, and how far past the cut-off the instant it
    /// compares against lies.
    operator: &'static str,
    ahead_seconds: i64,
    /// Whether the documents in force leave the call to the caller.
    served: bool,
}

/// The rows the rule runs over.
fn rows() -> [Row; 7] {
    [
        // The session the grant cannot reach: issued at or after the cut-off a `DateLessThan`
        // over the issue instant names, so nothing about the action is in force for it.
        Row {
            case: "the session issued at or after the cut-off",
            early: false,
            layers: 0,
            names_the_role: true,
            operator: "DateLessThan",
            ahead_seconds: 0,
            served: false,
        },
        Row {
            case: "one layer scoped down from that session",
            early: false,
            layers: 1,
            names_the_role: true,
            operator: "DateLessThan",
            ahead_seconds: 0,
            served: false,
        },
        Row {
            case: "two layers scoped down from that session, against a grant on every resource",
            early: false,
            layers: 2,
            names_the_role: false,
            operator: "DateLessThan",
            ahead_seconds: 0,
            served: false,
        },
        // The other comparison over the same key: a grant reaching only the sessions issued
        // after an instant still to come, which no session of this suite was.
        Row {
            case: "a grant reaching only the sessions issued after an instant still to come",
            early: true,
            layers: 0,
            names_the_role: false,
            operator: "DateGreaterThan",
            ahead_seconds: FAR_AHEAD_SECONDS,
            served: false,
        },
        Row {
            case: "two layers scoped down from the session that grant cannot reach either",
            early: true,
            layers: 2,
            names_the_role: true,
            operator: "DateGreaterThan",
            ahead_seconds: FAR_AHEAD_SECONDS,
            served: false,
        },
        // The controls: the identical clause over the identical key, for the session it DOES
        // reach — so the rows above are refused by the clause and not by the fixture, and a
        // layer of a reached session is reached too.
        Row {
            case: "the session issued before the cut-off",
            early: true,
            layers: 0,
            names_the_role: true,
            operator: "DateLessThan",
            ahead_seconds: 0,
            served: true,
        },
        Row {
            case: "two layers scoped down from the session issued before the cut-off",
            early: true,
            layers: 2,
            names_the_role: false,
            operator: "DateLessThan",
            ahead_seconds: 0,
            served: true,
        },
    ]
}

/// RULE: see the module docs.
#[tokio::test]
async fn a_refusal_of_a_session_an_issue_time_grant_cannot_reach_points_at_its_detail() {
    let router = emulator_with_authorization_details();
    let case = "a role whose grant of GetRole reaches only some of its sessions";

    let (status, body) = iam_call(
        &router,
        "CreateRole",
        &[
            ("RoleName", ROLE_NAME.to_string()),
            ("AssumeRolePolicyDocument", trust()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole must succeed, got {status}: {body}"
    );
    let role_arn = member(case, &body, "Arn");

    // The EARLY session, then the cut-off read off the clock once it has left the second that
    // mint happened in, then a session of the same role issued at or after it. Which side of
    // the cut-off each session was issued on is settled by the order of these calls.
    let minted_in = now_secs();
    let (early_key, early_arn) = assumed_session(&router, case, &role_arn, "early").await;
    let cutoff = after_the_second_of(minted_in.max(now_secs())).await;
    let (late_key, late_arn) = assumed_session(&router, case, &role_arn, "late").await;

    let mut handed_out: Vec<String> = Vec::new();
    for row in rows() {
        let resource = if row.names_the_role {
            role_arn.as_str()
        } else {
            "*"
        };
        let (status, body) = iam_call(
            &router,
            "PutRolePolicy",
            &[
                ("RoleName", ROLE_NAME.to_string()),
                ("PolicyName", POLICY_NAME.to_string()),
                (
                    "PolicyDocument",
                    document(resource, row.operator, cutoff + row.ahead_seconds),
                ),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: PutRolePolicy must succeed, got {status}: {body}",
            row.case
        );

        let (session_key, session_arn) = if row.early {
            (&early_key, &early_arn)
        } else {
            (&late_key, &late_arn)
        };
        let signing_key = scoped_down(&router, row.case, session_key, row.layers).await;
        let (status, body) = get_role(&router, &signing_key, ROLE_NAME).await;

        if row.served {
            assert_eq!(
                status, 200,
                "case {:?}: the grant must reach this credential, got {status}: {body}",
                row.case
            );
            assert_eq!(
                element(&body, "Arn").as_deref(),
                Some(role_arn.as_str()),
                "case {:?}: expected the role {role_arn:?} to be reported, got {body}",
                row.case
            );
            continue;
        }

        assert_eq!(
            status, 403,
            "case {:?}: expected HTTP 403, got {status}: {body}",
            row.case
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some("AccessDenied"),
            "case {:?}: expected the AccessDenied code, got {body}",
            row.case
        );

        // The id the pointer hands out, read back out of the message the way a client reads it:
        // `None` for a message carrying no pointer a caller could follow at all.
        let message = member(row.case, &body, "Message");
        let id = authorization_id(&message).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the refusal to close with the pointer at its authorization \
                 detail, got {message:?}",
                row.case
            )
        });
        assert!(
            !id.is_empty() && id.chars().all(|spelled| AUTHORIZATION_ID_ALPHABET.contains(spelled)),
            "case {:?}: expected an authorization id in the alphabet the read admits, got {id:?}",
            row.case
        );
        assert_eq!(
            message,
            expected_message(session_arn, ROLE_NAME, &id),
            "case {:?}: expected the sentence closed by the pointer at its detail, got \
             {message:?}",
            row.case
        );

        // ... and it RESOLVES, through the API the sentence names, to the record of this very
        // decision.
        let (status, detail) = authorization_details(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {:?}: the authorization id {id:?} the refusal handed out must resolve, got \
             {status}: {detail:?}",
            row.case
        );
        let evaluation = &detail["evaluations"][0];
        assert_eq!(
            (
                evaluation["action"].as_str(),
                evaluation["resource"].as_str(),
                evaluation["evaluatedEffect"].as_str(),
            ),
            (
                Some(IAM_ACTION),
                Some(role_arn.as_str()),
                Some(IMPLICIT_DENY),
            ),
            "case {:?}: expected the record of this decision, got {detail:?}",
            row.case
        );
        handed_out.push(id);
    }

    let distinct: ::std::collections::BTreeSet<&String> = handed_out.iter().collect();
    assert_eq!(
        distinct.len(),
        handed_out.len(),
        "expected each refusal to name its own authorization id, got {handed_out:?}"
    );
}
