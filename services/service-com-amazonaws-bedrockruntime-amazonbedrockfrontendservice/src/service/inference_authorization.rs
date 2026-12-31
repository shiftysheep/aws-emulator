// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service run the inference it asks for — the
//! authorization step an invocation takes BEFORE anything is generated for it.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at the
//! request's own content, so a caller whose identity-based policies do not grant the action
//! the operation performs is told it is not authorized rather than served a turn, and the
//! call generates nothing, records nothing in the inference log and meters nothing. Each
//! operation of this plane states the action it performs in its own documentation, and the
//! two differ: the STREAMING invocations are authorized against
//! `bedrock:InvokeModelWithResponseStream` and the unary ones against `bedrock:InvokeModel`
//! (`smithy_query(query="doc",shape="ConverseStream")`: "This operation requires permission
//! for the `bedrock:InvokeModelWithResponseStream` action"; the same sentence on `Converse`,
//! `InvokeModel`, `InvokeModelWithResponseStream` and `StartAsyncInvoke` names the action
//! each of those performs). So a session granted one of the two actions reaches only the
//! operations that perform it; the other is refused with the modelled
//! `AccessDeniedException` (`@httpError(403)`).
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS
//!    minted that key for (`sts_store::resolve_caller`, the same place
//!    `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the one
//!    the caller reads back for the credentials it signed with), else the IAM user that
//!    owns the long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for
//!    that principal and the permissions boundary that caps them, read through the IAM
//!    service's OWN accessors (`principal_policies`, `permissions_boundary_document`),
//!    where the collection rule itself lives — so a policy `iam:PutRolePolicy` wrote takes
//!    effect on the next request, deleting it lifts it again, and this service reads an
//!    identity's permissions exactly as IAM's own authorizer does;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared
//!    evaluation of those documents against `(action, resource)`, so this service and
//!    every other one handed the same documents answer alike: an explicit `Deny` wins,
//!    otherwise an `Allow` about the request grants it, and with neither the request falls
//!    to IAM's default deny. The refusal's SENTENCE comes from that same module, so two
//!    services that reach one decision word it one way.
//!
//! Only the store LOOKUPS live here; neither the decision nor its wording does. That is the
//! same split every other gate in this tree makes, and the lookups stay in the service
//! crate for the reason those keep theirs there: hoisting them into `service-common` would
//! make every service that depends on that crate link the IAM and STS service crates.
//!
//! CROSS-REFERENCE: the Bedrock CONTROL plane runs the same gate over its own operations,
//! and the two cannot be one module today — that crate depends on THIS one (it mounts this
//! data plane's state for the catalogue and the guardrails an invocation is evaluated
//! against), so a gate held there and called from here would be a dependency cycle. What
//! both read from one place is everything that decides and words the refusal
//! ([`::service_common::iam_authorization`]); what is restated is the pair of store lookups
//! above, which is what a service crate holding a gate holds.
//!
//! ## What the decision is made about
//!
//! The RESOURCE is the inference target the request NAMES in its `modelId`: that identifier
//! when it already is an ARN, and otherwise the `foundation-model` ARN of the model id in
//! the Region the caller signed for ([`model_resource`]). The ARN is built from the
//! identifier the request CARRIED rather than from a stored record, so the decision does
//! not depend on whether that model exists — which is also what keeps a refused call from
//! telling an unauthorized caller whether it does.
//!
//! A foundation model is published by AWS rather than owned by the account invoking it, so
//! its ARN carries an EMPTY account field: the modelled identifier spells it
//! `arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}::foundation-model/…`
//! (`smithy_query(query="shape",shape="ConversationalModelId")`), which is the form a policy
//! scoped to a model is written against.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root
//!   credentials are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed
//!   policy belongs to AWS rather than to this account, so the IAM store holds no document
//!   for it; refusing on a grant this emulator cannot see would deny access AWS permits.
//!   An explicit `Deny` in a document that CAN be read still refuses, and a permissions
//!   boundary the store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no
//! principal spelling, so every action it asks for is refused. (A session the
//! authenticating layer has already refused never reaches a handler at all.)

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::ops::types::AccessDeniedException;

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// This plane's IAM action namespace: an action is `bedrock:<Action>` ("Actions defined by
/// Amazon Bedrock", IAM Service Authorization Reference), which is this service's
/// `sigv4Name` (`smithy_query(query="service_info")`) — the one every Bedrock-family
/// service shares (`::service_common::bedrock::ARN_NAMESPACE`).
pub const ACTION_PREFIX: &str = ::service_common::bedrock::ARN_NAMESPACE;

/// The action a UNARY invocation of a model performs, as each unary operation's own
/// documentation names it: `Converse`, `InvokeModel` and `StartAsyncInvoke` each state
/// "This operation requires permission for the `bedrock:InvokeModel` action".
pub const INVOKE_MODEL: &str = "InvokeModel";

/// The action a STREAMING invocation of a model performs: `ConverseStream` and
/// `InvokeModelWithResponseStream` each state "This operation requires permission for the
/// `bedrock:InvokeModelWithResponseStream` action".
pub const INVOKE_MODEL_WITH_RESPONSE_STREAM: &str = "InvokeModelWithResponseStream";

/// The resource segment a `foundation-model` ARN carries the model id in.
const FOUNDATION_MODEL_SEGMENT: &str = "foundation-model";

/// The inference target IAM judges an invocation against: the ARN the request's `modelId`
/// names when that identifier IS an ARN, and otherwise the `foundation-model` ARN of that
/// identifier in `region`.
///
/// See the module docs for why the ARN carries an empty account field.
#[must_use]
pub fn model_resource(region: &str, model_id: &str) -> String {
    if ::service_common::arn::parse(model_id).is_some() {
        return model_id.to_string();
    }
    format!("arn:aws:{ACTION_PREFIX}:{region}::{FOUNDATION_MODEL_SEGMENT}/{model_id}")
}

/// Authorize an invocation, where `action` is the model-invocation action the operation
/// performs ([`INVOKE_MODEL`] or [`INVOKE_MODEL_WITH_RESPONSE_STREAM`]) and `model_id` the
/// inference target its request named.
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see
/// the module docs); the modelled refusal otherwise, which each operation returns as its
/// own `AccessDeniedException`. Call it BEFORE the model is resolved and before any turn is
/// composed: nothing an unauthorized call asked for may be generated, logged or metered.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises
/// the session expiries the clock has already made due; that write is owed at the same
/// instant whether or not anybody called.
pub fn authorize_invocation<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action: &str,
    model_id: &str,
) -> Result<(), AccessDeniedException> {
    let action = iam::iam_action(ACTION_PREFIX, action);
    let resource = model_resource(&crate::state::request_region(ctx.parts()), model_id);
    authorize_action(engine, ctx, &action, &resource)
}

/// The identity-based decision, taken for the IAM `action` spelled whole against the
/// `resource` it names.
fn authorize_action<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action: &str,
    resource: &str,
) -> Result<(), AccessDeniedException> {
    let caller = caller(engine, ctx);
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, and this plane publishes no resource-based policy of its own, so the
    // decision below rests on the action and the resource.
    let request = iam::Request::new(action, resource, &caller.principals);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(not_authorized(
            &caller.arn,
            action,
            resource,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Err(not_authorized(
            &caller.arn,
            action,
            resource,
            &iam::no_identity_policy_allows(action),
        ));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy
    // can grant" (IAM, permissions boundaries): a grant the boundary does not also allow
    // is not a permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the
            // identity-based policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(action),
        };
        return Err(not_authorized(&caller.arn, action, resource, &reason));
    }
    Ok(())
}

/// The refusal IAM states an authorization failure with, as this service's modelled
/// `AccessDeniedException` (HTTP 403): who was refused, which action, on which resource,
/// and which of IAM's rules refused it.
///
/// The sentence is the shared one ([`iam::not_authorized_by_identity_policy`]), and every
/// value in it comes from the request and from the stored policies — the principal from the
/// credential the request presented, the action from the operation it addressed, the
/// resource from the inference target it named.
fn not_authorized(
    principal: &str,
    action: &str,
    resource: &str,
    reason: &str,
) -> AccessDeniedException {
    AccessDeniedException {
        message: Some(iam::not_authorized_by_identity_policy(
            principal, action, resource, reason,
        )),
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the
    /// IAM role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds
    /// no IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no
    /// IAM policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's
    /// own accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's
            // own catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential.
        None => Ok(sts_store::ambient_identity()),
    };
    let identity = match identity {
        Ok(identity) => identity,
        // The session credential has expired, so it speaks for nobody: no documents, no
        // principal spelling, and every action it asks for falls to the default deny. The
        // key id it presented is NOT quoted back — this module echoes no value of the
        // request — and in the assembled emulator the layer that authenticates a request
        // refuses an expired credential before any handler runs.
        Err(expired) => {
            let _ = expired;
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                principals: Vec::new(),
                documents: Vec::new(),
                boundary: None,
                account_credential: false,
                unreadable_attachment: false,
            };
        }
    };

    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        documents: Vec::new(),
        boundary: None,
        unreadable_attachment: false,
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to
    // the user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller
    // through), so a request signed with one speaks for THAT user and is judged on the
    // user's policies rather than served as the account. A key the IAM store does not hold
    // either really is the account's own published credential.
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
            caller.principals = vec![user.arn.clone()];
        }
    }
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed
        // by the ARN the account holds it under — which carries its PATH, where the
        // session ARN does not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            caller.principals.push(held.arn.clone());
            caller.read_policies_of(&store, &held.arn.clone());
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The decision one stored document reaches about an action on a resource, through the
    /// shared evaluator this gate consults.
    fn decision(document: &str, action: &str, resource: &str) -> Decision {
        iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new(action, resource, &[]),
        )
    }

    /// RULE: the two model-invocation actions are DISTINCT grants, so a document allowing
    /// one says nothing about the other — which is what makes a session granted the unary
    /// action reach no streaming invocation, and the other way round.
    #[test]
    fn each_invocation_action_is_granted_on_its_own() {
        // (the action a document allows, the action asked about, the decision expected)
        let rows = [
            (INVOKE_MODEL, INVOKE_MODEL, Decision::Allowed),
            (
                INVOKE_MODEL,
                INVOKE_MODEL_WITH_RESPONSE_STREAM,
                Decision::NotStated,
            ),
            (
                INVOKE_MODEL_WITH_RESPONSE_STREAM,
                INVOKE_MODEL_WITH_RESPONSE_STREAM,
                Decision::Allowed,
            ),
            (
                INVOKE_MODEL_WITH_RESPONSE_STREAM,
                INVOKE_MODEL,
                Decision::NotStated,
            ),
        ];
        for (granted, asked, expected) in rows {
            let document = format!(
                r#"{{"Statement":[{{"Effect":"Allow","Action":"{ACTION_PREFIX}:{granted}",
                   "Resource":"*"}}]}}"#
            );
            let reached = decision(
                &document,
                &iam::iam_action(ACTION_PREFIX, asked),
                &model_resource("us-east-1", "amazon.nova-lite-v1:0"),
            );
            assert_eq!(
                reached, expected,
                "case granted {granted:?} asked {asked:?}: expected {expected:?}, got {reached:?}"
            );
        }
    }

    /// RULE: the resource an invocation is judged against is the inference target the
    /// request NAMED — the identifier itself when it is an ARN, and the `foundation-model`
    /// ARN of a bare model id, in the Region the caller signed for, with the empty account
    /// field the modelled identifier spells.
    #[test]
    fn the_resource_is_the_inference_target_the_request_named() {
        let account = ::engine::emulator_account_id();
        // (case, the Region, the `modelId`, the resource it is judged against)
        let rows = [
            (
                "a bare foundation-model id",
                "us-east-1",
                "amazon.nova-lite-v1:0".to_string(),
                "arn:aws:bedrock:us-east-1::foundation-model/amazon.nova-lite-v1:0".to_string(),
            ),
            (
                "a bare id in another Region",
                "eu-central-1",
                "anthropic.claude-3-5-sonnet-20241022-v2:0".to_string(),
                "arn:aws:bedrock:eu-central-1::foundation-model/\
                 anthropic.claude-3-5-sonnet-20241022-v2:0"
                    .to_string(),
            ),
            (
                "a cross-region inference profile id, which is no ARN",
                "us-west-2",
                "us.amazon.nova-lite-v1:0".to_string(),
                "arn:aws:bedrock:us-west-2::foundation-model/us.amazon.nova-lite-v1:0".to_string(),
            ),
            (
                "a foundation-model ARN, carried through as named",
                "us-east-1",
                "arn:aws:bedrock:us-east-1::foundation-model/meta.llama3-70b-instruct-v1:0"
                    .to_string(),
                "arn:aws:bedrock:us-east-1::foundation-model/meta.llama3-70b-instruct-v1:0"
                    .to_string(),
            ),
            (
                "an inference-profile ARN of this account",
                "us-east-1",
                format!("arn:aws:bedrock:us-east-1:{account}:inference-profile/us.amazon.nova-lite-v1:0"),
                format!("arn:aws:bedrock:us-east-1:{account}:inference-profile/us.amazon.nova-lite-v1:0"),
            ),
            (
                "a provisioned-model ARN of this account",
                "ap-south-1",
                format!("arn:aws:bedrock:ap-south-1:{account}:provisioned-model/abcdefgh1234"),
                format!("arn:aws:bedrock:ap-south-1:{account}:provisioned-model/abcdefgh1234"),
            ),
        ];
        for (case, region, model_id, expected) in rows {
            let actual = model_resource(region, &model_id);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a policy scoped to ONE model grants the invocation of that model alone, so the
    /// resource the gate builds is what a resource-scoped grant is matched against.
    #[test]
    fn a_grant_scoped_to_one_model_covers_that_model_alone() {
        let granted = model_resource("us-east-1", "amazon.nova-lite-v1:0");
        let document = format!(
            r#"{{"Statement":[{{"Effect":"Allow","Action":"{ACTION_PREFIX}:{INVOKE_MODEL}",
               "Resource":"{granted}"}}]}}"#
        );
        let action = iam::iam_action(ACTION_PREFIX, INVOKE_MODEL);
        // (case, the model invoked, the decision expected)
        let rows = [
            ("the granted model", "amazon.nova-lite-v1:0", Decision::Allowed),
            (
                "another model of the same provider",
                "amazon.nova-pro-v1:0",
                Decision::NotStated,
            ),
            (
                "a model of another provider",
                "meta.llama3-70b-instruct-v1:0",
                Decision::NotStated,
            ),
        ];
        for (case, model_id, expected) in rows {
            let reached = decision(&document, &action, &model_resource("us-east-1", model_id));
            assert_eq!(
                reached, expected,
                "case {case:?}: expected {expected:?}, got {reached:?}"
            );
        }
    }
}
