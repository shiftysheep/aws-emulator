// SPDX-License-Identifier: CC0-1.0

//! The WHOLE walk a role's outstanding session makes when the account stops holding that
//! role: what each probe is answered BEFORE the deletion, AFTER it, and after a role of the
//! SAME NAME has been created again.
//!
//! RULE: **a temporary credential speaks for the IAM identity its mint recorded, and a saved
//! resource-policy `Principal` is bound to the entity that stood at the ARN it named — so once
//! the account holds no such entity, the credential speaks for nobody and the statement names
//! nobody.** An IAM identity is identified by its unique id and not by its name ("the stable
//! and unique string identifying the role", `Role$RoleId`), so a role created again under the
//! same name is ANOTHER principal behind the same ARN: it revives neither the first one's
//! sessions nor the grants saved for it, and its own session is admitted only by the documents
//! held for the role the account holds NOW.
//!
//! Three things follow, and this suite drives them IN ORDER, which is what no row of a table
//! can state:
//!
//! 1. while the role stands, each probe is served by whichever document grants it — the role's
//!    own inline policy for the attribute read, and each queue's own `Policy` for the two
//!    sends, one naming the SESSION's ARN and one the ROLE's;
//! 2. once the role is gone, every service the credential is presented to refuses it as an
//!    unresolved credential — the class its own protocol family names one by, with AWS's fixed
//!    sentence for a security token that resolves to nothing, at HTTP 403 — and each stored
//!    `Principal` reads back as the gone role's unique id, with the session's own name after it
//!    where the statement named the session;
//! 3. a role of the same name again leaves the first role's session refused exactly as before,
//!    while a session of the NEW role is served where its own grant reaches and refused
//!    `AccessDenied` where only the gone role's grant did — an AUTHORIZATION denial, because
//!    that credential's principal is one the account holds.
//!
//! Why the whole walk rather than another row: the two readings this crate already holds are
//! each about ONE boundary — [`super::withdrawn_credentials_and_deleted_principals`] spans the
//! KINDS of credential and the SPELLINGS a statement may name a principal by, and
//! [`super::queue_policy_authorization`] spans where a grant comes from — while what this one
//! is about is the SEQUENCE: that the live phase, the withdrawn phase and the recreated phase
//! each answer as recorded, with the same credentials and the same two queues throughout, and
//! that no phase leaks into the next. Nothing is seeded by hand: the role, its policy, the
//! session and the deletions are made through IAM's and STS's own operations beside this
//! service on one engine, and the harness is [`super::queue_policy_authorization`]'s.
//!
//! The withdrawal of a deleted identity reaches a credential already issued for it one
//! propagation span after the call, so the far side of that boundary is reached on the
//! emulator's own clock (`Emulator::past_the_withdrawal_propagation`) rather than by waiting
//! for real time to pass.

use serde_json::{json, Value};

use super::queue_policy_authorization::{
    implicit_denial, principal_values, trust_policy, Emulator, OWNER_KEY, SESSION_NAME,
};
use super::support::{account, error_code, expected_arn, message_of, xml_element};

/// The class this endpoint's JSON request form names a credential that resolves to no
/// principal by. Spelled out rather than imported, because the NAME is the requirement.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The class the AWS Query form — the one AWS STS answers in — names the same condition by.
const INVALID_CLIENT_TOKEN_ID: &str = "InvalidClientTokenId";

/// The sentence both carry, as AWS words it: fixed text naming nothing of the request.
const INVALID_TOKEN_SENTENCE: &str = "The security token included in the request is invalid.";

/// The class a request whose principal IS resolved, and whose policies do not permit the
/// action, is refused with — the answer none of the refusals above may be confused with.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The status a refusal of either kind carries.
const FORBIDDEN: u16 = 403;

/// The policy-language version every document here states.
const POLICY_VERSION: &str = "2012-10-17";

/// The role this walk makes, deletes, and makes again under the same name.
const ROLE_NAME: &str = "revoked-session-role";

/// The inline policy the role carries, under the name both the put and the delete name it by.
const INLINE_POLICY: &str = "granted";

/// The queue whose `Policy` names the SESSION's ARN, and the one whose `Policy` names the
/// ROLE's: the two spellings a statement can grant a role's session by.
const SESSION_GRANTED_QUEUE: &str = "revoked-session-granted";
const ROLE_GRANTED_QUEUE: &str = "revoked-role-granted";

/// The role's ONLY identity-based grant: the attribute read on the first queue, which is what
/// tells a grant the role itself carries from the two the queues carry.
fn identity_grant(queue_arn: &str) -> Value {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Action": "sqs:GetQueueAttributes",
            "Resource": queue_arn,
        }],
    })
}

/// A queue policy granting `principal` the send on the queue at `queue_arn`.
fn send_grant(principal: &str, queue_arn: &str) -> Value {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": principal},
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
        }],
    })
}

/// WHICH call a probe makes, and therefore which of this emulator's front doors resolves the
/// credential it presents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Probe {
    /// `sts:GetCallerIdentity` — "no permissions are required", so what it answers is decided
    /// by the credential alone.
    CallerIdentity,
    /// A data-plane send on the queue whose policy names the session's ARN.
    SendToSessionGranted,
    /// A data-plane send on the queue whose policy names the role's ARN.
    SendToRoleGranted,
    /// The attribute read the role's own inline policy grants.
    ReadSessionGranted,
}

/// Every probe the walk makes, in the order the phases below read them: the two services the
/// credential addresses, the two spellings a statement grants the session by, and the one call
/// an identity-based document grants.
const PROBES: [Probe; 4] = [
    Probe::CallerIdentity,
    Probe::SendToSessionGranted,
    Probe::SendToRoleGranted,
    Probe::ReadSessionGranted,
];

impl Probe {
    /// The case this probe is named by in a failure.
    fn case(self) -> &'static str {
        match self {
            Self::CallerIdentity => "sts:GetCallerIdentity",
            Self::SendToSessionGranted => "sqs:SendMessage on the session-granted queue",
            Self::SendToRoleGranted => "sqs:SendMessage on the role-granted queue",
            Self::ReadSessionGranted => "sqs:GetQueueAttributes on the session-granted queue",
        }
    }
}

/// What one probe answered: its status, the error class it named and the sentence it carried.
/// A served call carries no class and no sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answered {
    status: u16,
    code: String,
    message: String,
}

/// Make `probe` with the credential `access_key_id` names, and read its answer in the envelope
/// of the protocol family that answered it.
async fn probed(
    emulator: &Emulator,
    probe: Probe,
    access_key_id: &str,
    urls: (&str, &str),
) -> Answered {
    let (session_url, role_url) = urls;
    // The one place each variant is read: the STS call is the one that names no queue, so it is
    // the arm that carries no request body for this endpoint.
    let addressed = match probe {
        Probe::CallerIdentity => None,
        Probe::SendToSessionGranted => Some((
            "SendMessage",
            json!({"QueueUrl": session_url, "MessageBody": "probe"}),
        )),
        Probe::SendToRoleGranted => Some((
            "SendMessage",
            json!({"QueueUrl": role_url, "MessageBody": "probe"}),
        )),
        Probe::ReadSessionGranted => Some((
            "GetQueueAttributes",
            json!({"QueueUrl": session_url, "AttributeNames": ["QueueArn"]}),
        )),
    };
    let Some((operation, body)) = addressed else {
        let (status, body) = emulator
            .query_as(access_key_id, "sts", "2011-06-15", "GetCallerIdentity", &[])
            .await;
        return Answered {
            status,
            code: xml_element(&body, "Code").unwrap_or_default(),
            message: xml_element(&body, "Message").unwrap_or_default(),
        };
    };
    let (status, answered) = emulator.sqs(access_key_id, operation, &body).await;
    if status == 200 {
        return Answered {
            status,
            code: String::new(),
            message: String::new(),
        };
    }
    Answered {
        status,
        code: error_code(&answered),
        message: message_of(&answered),
    }
}

/// The answer a credential that resolves to no principal earns from the front door that
/// answered `probe`: one class per protocol family, one sentence, one status.
fn unresolved_credential(probe: Probe) -> Answered {
    Answered {
        status: FORBIDDEN,
        code: match probe {
            // AWS STS answers in the AWS Query family's vocabulary.
            Probe::CallerIdentity => INVALID_CLIENT_TOKEN_ID.to_string(),
            // This endpoint's JSON request form answers in the `awsJson` family's.
            Probe::SendToSessionGranted
            | Probe::SendToRoleGranted
            | Probe::ReadSessionGranted => UNRECOGNIZED_CLIENT.to_string(),
        },
        message: INVALID_TOKEN_SENTENCE.to_string(),
    }
}

/// The `Principal` values the queue at `url` reports, as a read of its `Policy` renders them.
async fn stored_principals(emulator: &Emulator, case: &str, url: &str) -> Vec<String> {
    let reported = emulator.attributes(case, url).await;
    let document = reported
        .get("Policy")
        .unwrap_or_else(|| panic!("case {case:?}: the queue must report its Policy"));
    principal_values(document)
}

/// Create the role, give it its one identity grant, and assume it — answering the role's ARN,
/// the unique id the account holds it under, and the session's access key id.
async fn role_and_session(
    emulator: &Emulator,
    case: &str,
    queue_arn: &str,
) -> (String, String, String) {
    let created = emulator
        .iam(
            case,
            "CreateRole",
            &[
                ("RoleName", ROLE_NAME.to_string()),
                ("AssumeRolePolicyDocument", trust_policy().to_string()),
            ],
        )
        .await;
    let role_arn = xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole answered {created}"));
    let role_id = xml_element(&created, "RoleId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole answered no RoleId"));
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", ROLE_NAME.to_string()),
                ("PolicyName", INLINE_POLICY.to_string()),
                ("PolicyDocument", identity_grant(queue_arn).to_string()),
            ],
        )
        .await;
    let (status, body) = emulator
        .query_as(
            OWNER_KEY,
            "sts",
            "2011-06-15",
            "AssumeRole",
            &[
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected AssumeRole to succeed, got {status} {body}"
    );
    let key = xml_element(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered no AccessKeyId"));
    (role_arn, role_id, key)
}

/// Take the role away: the inline policy first, as `DeleteRole` requires ("you must delete the
/// items attached to the role manually, or the deletion fails"), then the role — and then the
/// propagation of that going to the services that resolve a credential, crossed on the
/// emulator's own clock.
///
/// The NEAR side of that propagation is read before it is crossed: the going is immediate in the
/// account's own records, and reaches a credential ALREADY ISSUED one span later, so the call
/// that immediately follows the delete still resolves to the session's own identity — the
/// boundary a withdrawal made synchronous with the delete would break.
async fn delete_the_role(emulator: &Emulator, case: &str, key: &str) {
    emulator
        .iam(
            case,
            "DeleteRolePolicy",
            &[
                ("RoleName", ROLE_NAME.to_string()),
                ("PolicyName", INLINE_POLICY.to_string()),
            ],
        )
        .await;
    emulator
        .iam(case, "DeleteRole", &[("RoleName", ROLE_NAME.to_string())])
        .await;
    // The role reads back as gone at once, which is the boundary the withdrawal of the
    // credentials it had issued is measured from.
    let (status, body) = emulator
        .query_as(
            OWNER_KEY,
            "iam",
            "2010-05-08",
            "GetRole",
            &[("RoleName", ROLE_NAME.to_string())],
        )
        .await;
    assert_eq!(
        (
            status,
            xml_element(&body, "Code").unwrap_or_default().as_str()
        ),
        (404, "NoSuchEntity"),
        "case {case:?}: the deleted role must read back as gone, got {status} {body}"
    );
    // The call that immediately follows the delete still RESOLVES the session: the going reaches
    // a credential already issued for the role one propagation span later, never within the call
    // that took the role away.
    let immediately_after = probed(emulator, Probe::CallerIdentity, key, ("", "")).await;
    assert_eq!(
        immediately_after.status,
        200,
        "case {case:?}: the call that immediately follows the delete must still resolve the \
         session, got {immediately_after:?}"
    );
    emulator.past_the_withdrawal_propagation();
}

/// RULE: the three phases above, in order, with the same two queues and the same credentials
/// throughout.
#[tokio::test]
async fn a_deleted_roles_session_walks_from_served_to_refused_and_is_not_revived() {
    let case = "a session of a role the account deletes";
    let emulator = Emulator::new();
    let session_url = emulator.queue(case, SESSION_GRANTED_QUEUE).await;
    let role_url = emulator.queue(case, ROLE_GRANTED_QUEUE).await;
    let urls = (session_url.as_str(), role_url.as_str());
    let session_queue_arn = expected_arn(SESSION_GRANTED_QUEUE);
    let role_queue_arn = expected_arn(ROLE_GRANTED_QUEUE);

    let (role_arn, role_id, key) = role_and_session(&emulator, case, &session_queue_arn).await;
    let session_arn = format!(
        "arn:aws:sts::{}:assumed-role/{ROLE_NAME}/{SESSION_NAME}",
        account()
    );
    emulator
        .set_policy(
            case,
            &session_url,
            &send_grant(&session_arn, &session_queue_arn),
        )
        .await;
    emulator
        .set_policy(case, &role_url, &send_grant(&role_arn, &role_queue_arn))
        .await;

    // PHASE 1: every probe is served, each by the document that grants it.
    for probe in PROBES {
        let answered = probed(&emulator, probe, &key, urls).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?} ({}): the live session's call must be served, got {answered:?}",
            probe.case()
        );
    }
    // And the identity that credential speaks for is the SESSION of that role — the spelling a
    // statement naming the session is held against, read from STS with the credential itself.
    let reported = emulator.caller_user_id(case, &key).await;
    assert_eq!(
        reported,
        format!("{role_id}:{SESSION_NAME}"),
        "case {case:?}: the session must report the role's unique id and its own name, got \
         {reported:?}"
    );
    // While the role stands, each statement reads back as the ARN its caller wrote.
    let named = stored_principals(&emulator, case, &session_url).await;
    assert_eq!(
        named,
        vec![session_arn.clone()],
        "case {case:?}: while the role is held the stored principal must be the ARN submitted, \
         got {named:?}"
    );

    // PHASE 2: the role goes, so the credential speaks for nobody and the statements name
    // nobody.
    delete_the_role(&emulator, case, &key).await;
    for probe in PROBES {
        let answered = probed(&emulator, probe, &key, urls).await;
        assert_eq!(
            answered,
            unresolved_credential(probe),
            "case {case:?} ({}): expected the unresolved-credential refusal, got {answered:?}",
            probe.case()
        );
    }
    let gone_session_principal = format!("{role_id}:{SESSION_NAME}");
    let named = stored_principals(&emulator, case, &session_url).await;
    assert_eq!(
        named,
        vec![gone_session_principal.clone()],
        "case {case:?}: a statement naming the session must read back as the gone role's unique \
         id with the session's name, got {named:?}"
    );
    let named = stored_principals(&emulator, case, &role_url).await;
    assert_eq!(
        named,
        vec![role_id.clone()],
        "case {case:?}: a statement naming the role must read back as its unique id, got {named:?}"
    );

    // PHASE 3: a role of the same name again is ANOTHER principal.
    let recreated = "a role created again under the same name";
    let (_, new_role_id, fresh) = role_and_session(&emulator, recreated, &session_queue_arn).await;
    assert_ne!(
        new_role_id, role_id,
        "case {recreated:?}: the role created again must carry a new unique id, got \
         {new_role_id:?}"
    );

    // The first role's session stays refused, exactly as it was before the role came back —
    // and as an unresolved credential rather than as an authorization denial, which is what
    // sends a client to its credential chain rather than to its policies.
    for probe in PROBES {
        let answered = probed(&emulator, probe, &key, urls).await;
        assert_eq!(
            answered,
            unresolved_credential(probe),
            "case {recreated:?} ({}): the session of the role that went must stay refused, got \
             {answered:?}",
            probe.case()
        );
    }

    // The NEW session is served where the recreated role's OWN grant reaches it, and refused
    // as an authorization denial where only the gone role's grant did.
    let served = probed(&emulator, Probe::ReadSessionGranted, &fresh, urls).await;
    assert_eq!(
        served.status,
        200,
        "case {recreated:?}: the new session's own identity grant must serve it, got {served:?}"
    );
    for (probe, queue_arn) in [
        (Probe::SendToRoleGranted, &role_queue_arn),
        (Probe::SendToSessionGranted, &session_queue_arn),
    ] {
        let answered = probed(&emulator, probe, &fresh, urls).await;
        assert_eq!(
            (answered.status, answered.code.as_str()),
            (FORBIDDEN, ACCESS_DENIED),
            "case {recreated:?} ({}): a grant saved for the role that went must refuse the new \
             session as an authorization denial, got {answered:?}",
            probe.case()
        );
        assert_eq!(
            answered.message,
            implicit_denial(&session_arn, "sqs:sendmessage", queue_arn),
            "case {recreated:?} ({}): expected the denial AWS words for a missing grant, got \
             {answered:?}",
            probe.case()
        );
    }

    // And the statements still name the entity that is gone, because the new role is another
    // principal: a read reports the first role's unique id, not the second's and not the ARN.
    let named = stored_principals(&emulator, recreated, &session_url).await;
    assert_eq!(
        named,
        vec![gone_session_principal],
        "case {recreated:?}: the stored principal must keep naming the role that went, got \
         {named:?}"
    );
    let named = stored_principals(&emulator, recreated, &role_url).await;
    assert_eq!(
        named,
        vec![role_id],
        "case {recreated:?}: the stored principal must keep naming the role that went, got \
         {named:?}"
    );
}
