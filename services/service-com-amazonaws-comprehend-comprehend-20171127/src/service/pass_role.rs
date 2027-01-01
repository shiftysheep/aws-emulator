// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the caller HAND COMPREHEND an IAM role — the decision every request
//! that supplies a data-access role takes before it creates or starts anything.
//!
//! ## The rule
//!
//! A request carrying `DataAccessRoleArn` asks Comprehend to ACT AS that role: the member
//! names "the IAM role that grants Amazon Comprehend read access to your input data"
//! (`smithy_query(query="shape",shape="StartPiiEntitiesDetectionJobRequest")`), and the
//! service reads and writes the caller's buckets as it. Handing a service a role is the IAM
//! action [`PASS_ROLE_ACTION`] performed on the ROLE, which AWS keeps separate from the
//! permission to make the call itself — "to pass a role to a service, a user must have
//! permission to pass the role to the service" — so a caller whose identity-based policies
//! allow the operation but say nothing about `iam:PassRole` for the role its request names
//! is refused with the AWS-common `AccessDeniedException` and NOTHING of the request is
//! created or started. Without that separation any principal that may submit a job could
//! make Comprehend act as any role of the account, which is the privilege escalation AWS
//! closes here.
//!
//! The question is asked for the role the REQUEST carried, before anything is resolved or
//! written, so a refused call leaves the account exactly as it was; a request that names no
//! role hands nothing over and is decided by nothing here. Whether the role EXISTS is not
//! asked either — IAM decides the hand-over before the service looks at anything the request
//! names — so a refused caller reads that it is not authorized whether or not the account
//! holds that role.
//!
//! The condition context carries [`PASSED_TO_SERVICE_KEY`], whose value is the service the
//! role is handed TO — the key AWS publishes for this action, so a grant written against it
//! decides this hand-over and withholds the same role being handed to another service.
//!
//! ## The three pieces
//!
//! 1. **who** — the principal the request's access key id speaks for: the role SESSION the
//!    credential was minted for, read from the IAM store's own record of it, else the IAM
//!    user that owns the long-term key, read from IAM's own `access_keys` registry, else the
//!    account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    own accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule lives — so a document `iam:PutRolePolicy` wrote takes effect on the
//!    next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation
//!    of those documents against `(action, resource, condition context)`, so this service
//!    and every other one handed the same documents answer alike: an explicit `Deny` wins,
//!    otherwise an `Allow` about the request grants it, and with neither the request falls
//!    to IAM's default deny. The refusal's WORDING comes from that module too, for the same
//!    reason the decision does.
//!
//! Only the store LOOKUPS live here; neither the decision nor the wording of the refusal
//! does. Hoisting the lookups into `service-common` would make every service that depends on
//! that crate link the IAM service crate, which is why each authorizing service keeps its
//! own.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id the IAM store
//!   holds no record for resolves to the account's own identity, which is not a principal
//!   that store holds policies for — the position AWS account root credentials are in. Such
//!   a request is allowed, which is also what lets one emulated service act on a caller's
//!   behalf.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the
//!   store DOES hold still caps the grant.
//! * **An engine carrying no IAM store**, where no principal and no policy can exist.
//!
//! LOCK ORDER: the IAM store's lock is taken and released BEFORE this service's own store
//! lock — every caller authorizes first and reaches the store after — so no request holds
//! the two at once. IAM does not read this service's state.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The IAM action a caller performs by handing a role to a service: `iam:PassRole`
/// ("Granting a user permissions to pass a role to an AWS service", IAM User Guide).
///
/// IAM's own action rather than one of this service's, because the resource it is performed
/// on is the ROLE.
pub const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The service principal Comprehend takes such a role on as — this service's own name in the
/// `<endpoint prefix>.amazonaws.com` form, which is the principal a data-access role's trust
/// policy names.
pub const SERVICE_PRINCIPAL: &str = "comprehend.amazonaws.com";

/// The condition key naming the service a role is being handed to — the one AWS publishes
/// for this action, so a grant can be scoped to the service principals the account means a
/// role to be usable by.
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The condition keys a hand-over DECLARES it models: the service the role goes to is known
/// in full, which is what lets a clause written with IAM's `IfExists` suffix, or a negated
/// clause, be answered. A key outside this set leaves its statement undecided, which never
/// grants and never weakens a deny.
const PASS_ROLE_CONDITION_KEYS: &[&str] = &[PASSED_TO_SERVICE_KEY];

/// The refusal a request handing Comprehend the role `role_arn` names is answered with when
/// the documents in force on the caller do not allow that hand-over, and `None` when nothing
/// refuses it.
///
/// Handing over a role is a permission of the CALLER rather than a property of the role: the
/// account bounds which of its roles each of its principals may lend out, so the answer is
/// the identity-based decision asked for [`PASS_ROLE_ACTION`] on the role's own ARN. A grant
/// `iam:PutRolePolicy` wrote therefore takes effect on the next request and removing it
/// refuses again, and every caller this gate does not bound (see the module docs) is
/// withheld nothing, because a refusal has to rest on a document that was READ.
///
/// Asked with NO store guard of this service held, and BEFORE anything the request names is
/// resolved or written.
#[must_use]
pub fn data_access_role_denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    role_arn: &str,
) -> Option<String> {
    let context = [(
        PASSED_TO_SERVICE_KEY.to_string(),
        SERVICE_PRINCIPAL.to_string(),
    )];
    let caller = caller(engine, ctx);
    // Nothing this gate can read bears on the request: no document that could deny it, no
    // boundary that could cap it, and a credential it does not bound.
    if caller.documents.is_empty() && caller.boundary.is_none() && caller.unbounded() {
        return None;
    }
    let refusal = caller.withheld(
        PASS_ROLE_ACTION,
        role_arn,
        &context,
        PASS_ROLE_CONDITION_KEYS,
    )?;
    ::tracing::info!(
        action = PASS_ROLE_ACTION,
        "iam does not allow this caller to hand this service the role its request named"
    );
    Some(refusal)
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session's own ARN, and the ARN of the IAM role
    /// behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no IAM
    /// policies, or a principal carrying a grant this emulator cannot read.
    fn unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// The sentence IAM refuses this caller performing `action` on `resource` with, or
    /// `None` when the documents in force on that principal permit it.
    ///
    /// IAM's own evaluation ORDER: an explicit `Deny` in a document that CAN be read refuses
    /// the request whatever else the principal carries; then a GRANT is needed, which is an
    /// identity-based allow or a caller this gate does not bound ([`Self::unbounded`]); then
    /// the permissions boundary caps it — "a permissions boundary sets the maximum
    /// permissions that an identity-based policy can grant" (IAM, permissions boundaries) —
    /// taking permissions away and granting none of its own.
    ///
    /// `context` carries the condition keys the request answers for and `published` the keys
    /// it MODELS, so a clause over one of them is decided rather than left undecided.
    fn withheld(
        &self,
        action: &str,
        resource: &str,
        context: &[(String, String)],
        published: &'static [&'static str],
    ) -> Option<String> {
        // An identity-based document states no `Principal` element; the spellings travel
        // with the request because that is what such an element would be matched against.
        let request = iam::Request::new(action, resource, &self.principals)
            .with_context(context)
            .with_published_keys(published);
        let identity_said = iam::identity_decision(&self.documents, &request);
        // Taken FIRST, so an explicit `Deny` in a document that CAN be read refuses the
        // request whatever else the principal carries — including a grant this emulator
        // cannot read, which only lifts the DEFAULT deny of a request no readable statement
        // allows.
        if identity_said == Decision::Denied {
            return Some(self.refusal(action, resource, iam::IDENTITY_POLICY_EXPLICIT_DENY));
        }
        if !(iam::is_allowed(identity_said, Decision::NotStated) || self.unbounded()) {
            return Some(self.refusal(action, resource, &iam::no_identity_policy_allows(action)));
        }
        // The account's own credential carries no boundary.
        let boundary = self.boundary.as_ref()?;
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return None,
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the
            // identity-based policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(action),
        };
        Some(self.refusal(action, resource, &reason))
    }

    /// The refusal IAM states an authorization failure with: who was refused, which action,
    /// on which resource, and which of IAM's rules refused it.
    ///
    /// The tree's one wording of an identity-based authorization failure
    /// ([`::service_common::iam_authorization::not_authorized_by_identity_policy`]), called
    /// rather than written again. Every value in it comes from the request and from the
    /// stored policies — the principal from the credential the request presented, the action
    /// from what this gate asked about, the resource from the role ARN the request carried.
    fn refusal(&self, action: &str, resource: &str, reason: &str) -> String {
        iam::not_authorized_by_identity_policy(&self.arn, action, resource, reason)
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's own
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let ambient = ::service_common::caller_principal::ambient_user_arn();
    let mut caller = Caller {
        account_credential: true,
        principals: vec![ambient.clone()],
        arn: ambient,
        documents: Vec::new(),
        boundary: None,
        unreadable_attachment: false,
    };
    // No IAM store on this engine: no principal and no policy can exist, so nothing can be
    // judged and the caller is left unbounded (see the module docs) — whatever credential it
    // presented.
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A TEMPORARY credential of a role session: "the temporary security credentials … have
    // the permissions of the role" (`AssumeRole`), so the principal is the session and the
    // documents are the ROLE's, under the ARN the account holds the role by — which carries
    // its PATH, where the session ARN does not.
    if let Some(session) = store.role_session(&access_key_id, iam_store::now()) {
        let session_arn = session.session_arn.clone();
        let role_arn = session.role_arn.clone();
        caller.account_credential = false;
        caller.arn = session_arn.clone();
        caller.principals = vec![session_arn, role_arn.clone()];
        caller.read_policies_of(&store, &role_arn);
        return caller;
    }
    // IAM's store maps an access key id to the user that owns it (`access_keys`, the map
    // IAM's own `GetUser` resolves a caller through), so a request signed with one speaks for
    // THAT user and is judged on the user's policies. A key that store does not hold is the
    // account's own published credential.
    if let Some(user) = store
        .access_keys
        .get(&access_key_id)
        .and_then(|record| store.users.get(&record.user_key))
    {
        let user_arn = user.arn.clone();
        caller.account_credential = false;
        caller.arn = user_arn.clone();
        caller.principals = vec![user_arn.clone()];
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A caller carrying `documents` as its identity-based policies, spelled as an
    /// assumed-role session the way a temporary credential's principal is.
    fn session_caller(documents: &[&str]) -> Caller {
        let arn = format!(
            "arn:aws:sts::{}:assumed-role/comprehend-operator/probe",
            ::engine::emulator_account_id()
        );
        Caller {
            principals: vec![arn.clone()],
            arn,
            documents: documents.iter().map(|text| (*text).to_string()).collect(),
            boundary: None,
            account_credential: false,
            unreadable_attachment: false,
        }
    }

    /// The ARN of the role `name` of this account — the resource `iam:PassRole` is performed
    /// on.
    fn role_arn(name: &str) -> String {
        format!(
            "arn:aws:iam::{}:role/{name}",
            ::engine::emulator_account_id()
        )
    }

    /// One identity-based statement, as a whole policy document.
    fn document(effect: &str, action: &str, resource: &str) -> String {
        format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{effect}","Action":"{action}","Resource":"{resource}"}}]}}"#
        )
    }

    /// RULE: the hand-over is decided on `iam:PassRole` for the ROLE the request named, so a
    /// grant of this service's own actions authorizes none of it, a grant on another role
    /// authorizes none of it, and an explicit deny refuses whatever else is allowed.
    #[test]
    fn the_pass_is_decided_on_the_action_and_the_role_the_request_named() {
        let role = role_arn("ComprehendDataAccess");
        let other = role_arn("OtherRole");
        // (case, the caller's policy documents, whether the hand-over is allowed)
        let rows: &[(&str, Vec<String>, bool)] = &[
            ("a caller holding no policy at all", Vec::new(), false),
            (
                "a caller allowed every Comprehend action but no pass",
                vec![document("Allow", "comprehend:*", "*")],
                false,
            ),
            (
                "a caller allowed iam:PassRole on every resource",
                vec![document("Allow", PASS_ROLE_ACTION, "*")],
                true,
            ),
            (
                "a caller allowed iam:PassRole on exactly that role",
                vec![document("Allow", PASS_ROLE_ACTION, &role)],
                true,
            ),
            (
                "a caller allowed iam:PassRole on another role only",
                vec![document("Allow", PASS_ROLE_ACTION, &other)],
                false,
            ),
            (
                "a caller allowed everything and denied the pass of that role",
                vec![
                    document("Allow", "*", "*"),
                    document("Deny", PASS_ROLE_ACTION, &role),
                ],
                false,
            ),
        ];

        for (case, documents, allowed) in rows {
            let caller = session_caller(
                &documents
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<&str>>(),
            );
            let context = [(
                PASSED_TO_SERVICE_KEY.to_string(),
                SERVICE_PRINCIPAL.to_string(),
            )];
            let refusal = caller.withheld(
                PASS_ROLE_ACTION,
                &role,
                &context,
                PASS_ROLE_CONDITION_KEYS,
            );
            assert_eq!(
                refusal.is_none(),
                *allowed,
                "case {case:?}: expected allowed={allowed}, got {refusal:?}"
            );
            if let Some(message) = refusal {
                for expected in [caller.arn.as_str(), PASS_ROLE_ACTION, role.as_str()] {
                    assert!(
                        message.contains(expected),
                        "case {case:?}: the refusal must name {expected:?}, got {message:?}"
                    );
                }
            }
        }
    }

    /// RULE: a grant scoped to the service a role may be handed to is decided by the service
    /// Comprehend takes the role on as, so a pass scoped to this service authorizes the
    /// hand-over and one scoped to another service does not.
    #[test]
    fn a_pass_scoped_to_a_service_is_decided_by_the_service_the_role_is_handed_to() {
        let role = role_arn("ComprehendDataAccess");
        // (case, the service the grant is scoped to, whether the hand-over is allowed)
        let rows: &[(&str, &str, bool)] = &[
            ("scoped to this service", SERVICE_PRINCIPAL, true),
            ("scoped to another service", "sagemaker.amazonaws.com", false),
        ];

        for (case, scoped_to, allowed) in rows {
            let document = format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{PASS_ROLE_ACTION}","Resource":"{role}","Condition":{{"StringEquals":{{"{PASSED_TO_SERVICE_KEY}":"{scoped_to}"}}}}}}]}}"#
            );
            let caller = session_caller(&[document.as_str()]);
            let context = [(
                PASSED_TO_SERVICE_KEY.to_string(),
                SERVICE_PRINCIPAL.to_string(),
            )];
            let refusal = caller.withheld(
                PASS_ROLE_ACTION,
                &role,
                &context,
                PASS_ROLE_CONDITION_KEYS,
            );
            assert_eq!(
                refusal.is_none(),
                *allowed,
                "case {case:?}: expected allowed={allowed}, got {refusal:?}"
            );
        }
    }
}
