// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step taken in front of every operation, before it reads or writes the
//! Savings Plans store.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at what a
//! handler would do, so a caller whose identity-based policies do not grant the action — or
//! that an explicit `Deny` covers — is told it is not authorized rather than told anything
//! about the resource it named, and the call changes nothing. In particular the decision is
//! taken BEFORE the plan lookup, so a caller with no grant for a plan ARN is refused rather
//! than told whether a plan with that ARN exists.
//!
//! The refusal is `AccessDeniedException` at HTTP 403. It is the AUTHORIZATION layer's
//! answer rather than one of this service's modelled errors — this model declares only
//! `ValidationException` and `InternalServerException` service-wide, plus
//! `ResourceNotFoundException` and `ServiceQuotaExceededException` per operation
//! (`smithy_query(query="digest")`) — which is why it is rendered through the same
//! pre-dispatch envelope this service's other pre-handler refusals are rendered in
//! ([`refusal_response`]) rather than returned by a handler.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS
//!    minted that key for (`sts_store::resolve_caller`, the same record
//!    `sts:GetCallerIdentity` answers from, so the principal a refusal blames is the one the
//!    caller reads back for the credentials it signed with), else the IAM user that owns the
//!    long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`), where the
//!    collection rule itself lives — so a document `iam:PutRolePolicy` wrote takes effect on
//!    the next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared evaluation
//!    of those documents against `(action, resource)`, so this service and every other one
//!    handed the same documents answer alike: an explicit `Deny` wins, otherwise an `Allow`
//!    about the request grants it, and with neither the request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the refusal's wording does.
//! The lookups stay in this crate because hoisting them into `service-common` would make
//! every service that depends on that crate link the IAM and STS service crates.
//!
//! ## The action and the resource
//!
//! The action is `<signing name>:<OperationName>`, read off the request's own resolved
//! identity rather than restated here, so one statement scoped to this service's actions
//! covers every operation of it and nothing outside it.
//!
//! The resource is the one the REQUEST addresses ([`judged`]), built from what the request
//! carried rather than from a stored record:
//!
//! * an action that ADDRESSES one Savings Plan is judged against that plan's ARN — the one it
//!   carries at [`PLAN_ARN_MEMBER`], or the ARN of the plan it names by id at
//!   [`PLAN_ID_MEMBER`] — so a grant scoped to one plan's ARN covers the calls on that plan
//!   and no others, however the request spells it;
//! * an action that addresses NO single plan is judged against the account's plan collection,
//!   the `savingsplan/*` form a grant over every plan of the account is written as: the bulk
//!   search, whose plan lists narrow a read of the account's plans rather than addressing one
//!   (which is why a grant has to cover the collection for it to be served at all), and the
//!   purchase, whose plan does not exist yet;
//! * the two catalog searches, which AWS defines over no resource type at all
//!   ([`CATALOG_OPERATIONS`]), are judged against the operation's own ARN form.
//!
//! A Savings Plan is account-wide rather than regional, so its ARN carries no region
//! ([`crate::state::savings_plan_arn`]); the operation ARN form of a catalog search carries
//! the one region this service is reached in ([`ENDPOINT_REGION`]).
//!
//! ## The condition context
//!
//! A statement's `Condition` is part of its grant, so the decision is taken with the keys
//! this gate can answer for ([`PUBLISHED_CONDITION_KEYS`]): the global tag families a
//! request that carries tags answers for — `aws:RequestTag/<key>` holding the value sent
//! under one tag key, and the multi-valued `aws:TagKeys` holding every key the request
//! names, which a removal names without sending a value. Declaring them is what lets a
//! tag-value guardrail be decided here exactly as IAM decides it: a clause over a key the
//! gate could not answer for would leave its statement undecided, which never grants, so a
//! request carrying NO tag has to be able to answer that it carries none.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the
//!   store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no principal
//! spelling, so every action it asks for is refused. (A session the authenticating layer has
//! already refused never reaches a handler at all.)

use std::time::SystemTime;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use service_common::iam_authorization::{self as iam, Decision};
use smithy_server_runtime::{OperationContext, Refused, Service};

/// The wire name of the refusal this gate answers with, which is also the shape
/// `restJson1` resolves it from in `x-amzn-errortype`.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// The one region AWS Savings Plans is reached in, and so the region of every regional ARN
/// this service names.
///
/// The service is not regionalized: the partition has a single Savings Plans endpoint
/// (`savingsplans.amazonaws.com`, built from the `endpointPrefix` of
/// `smithy_query(query="service_info")`), and this model's own endpoint rule set pins that
/// endpoint's signing region, so every request to it is signed for that one region whatever
/// Region the caller configured. The ARN of an action this service serves therefore carries
/// that region rather than the Region a request happens to be sent from.
const ENDPOINT_REGION: &str = "us-east-1";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The input member a request carries ONE Savings Plan ARN at: the `resourceArn` of the
/// three tagging operations (`smithy_query(query="shape",
/// shape="ListTagsForResourceRequest,TagResourceRequest,UntagResourceRequest")`).
const PLAN_ARN_MEMBER: &str = "resourceArn";

/// The input member a request names ONE Savings Plan by id at
/// (`smithy_query(query="shape", shape="DeleteQueuedSavingsPlanRequest,\
/// DescribeSavingsPlanRatesRequest,ReturnSavingsPlanRequest")`).
const PLAN_ID_MEMBER: &str = "savingsPlanId";

/// The input member carrying the tags a request WRITES: the `TagMap` of a purchase and of a
/// tag call (`smithy_query(query="shape",
/// shape="CreateSavingsPlanRequest,TagResourceRequest")`).
const TAGS_MEMBER: &str = "tags";

/// The input member carrying the tag KEYS a removal names, which it names without sending a
/// value (`smithy_query(query="shape", shape="UntagResourceRequest")`).
const TAG_KEYS_MEMBER: &str = "tagKeys";

/// The resource section of the ARN a grant over every Savings Plan of the account is written
/// as: the account's plan collection, which is what a request naming no single plan is judged
/// against.
const ANY_PLAN: &str = "*";

/// The operations of this service AWS publishes with NO resource type: the two catalog
/// searches, which read the published offering catalog rather than anything the account
/// holds, and so are judged against the operation's own ARN form rather than against a plan.
///
/// Source: "Actions defined by AWS Savings Plans" (IAM Service Authorization Reference,
/// `list_awssavingsplans.html`), whose resource-type column is empty for exactly these two;
/// every other action of this service is published over the `savingsplan` resource type.
const CATALOG_OPERATIONS: &[&str] = &[
    "DescribeSavingsPlansOfferings",
    "DescribeSavingsPlansOfferingRates",
];

/// The condition-key FAMILY one tag a request writes is named in, each member after the tag
/// key it carries: `aws:RequestTag/team` holds the value the request sends under the tag key
/// `team` ("`aws:RequestTag/tag-key` — compares the tag key-value pair that was passed in the
/// request", AWS General Reference, *Global condition context keys*).
const REQUEST_TAG_FAMILY: &str = "aws:RequestTag/";

/// The condition key carrying every tag KEY a request names, which is what a grant that
/// bounds WHICH tags may be written is written over. Multi-valued, so a policy decides it
/// under one of IAM's set qualifiers.
const TAG_KEYS_KEY: &str = "aws:TagKeys";

/// The condition keys this gate can answer for, whether or not a request carries a value for
/// each: the global tag families, written up to and including the separator their members are
/// named after. A key outside that set leaves its statement undecided, which never grants and
/// never weakens a deny.
///
/// Every operation of this service answers for them, because every one of them knows the tags
/// it writes: the two that carry a `TagMap` and the one that carries tag keys name what the
/// request named, and every other operation writes none at all — which is an answer, not an
/// absence.
const PUBLISHED_CONDITION_KEYS: &[&str] = &[REQUEST_TAG_FAMILY, TAG_KEYS_KEY];

/// One refused request: the sentence IAM states the refusal with, and nothing else — the
/// status and the error shape are this module's constants.
#[derive(Debug, Clone)]
struct Denial {
    /// What the caller is told: who was refused, which action, on which resource, and which
    /// of IAM's rules refused it.
    message: String,
}

/// What a request ADDRESSES, and what the decision about it is taken under.
#[derive(Debug, Clone)]
struct Judged {
    /// The resource the request addresses, which the action must be permitted on: the ARN of
    /// the plan the input addresses, the account's plan collection for a request addressing
    /// none, or the operation's own ARN for a catalog search.
    resource: String,
    /// The condition context the request answers for: the tags it writes.
    context: Vec<(String, String)>,
}

/// The response this gate refuses `req` with, or `None` for a request IAM permits, where
/// `operation` is the operation's own name ([`smithy_server_runtime::Operation::NAME`]).
///
/// Written ONCE for every operation — it names none of them, only the routing key the
/// protocol resolved — so the ten wrappers in front of this service's operations share one
/// copy of the gate rather than carrying ten.
#[must_use]
pub fn refused<Eng: Send + Sync + 'static>(
    engine: &Eng,
    svc: &dyn Service,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
    operation: &str,
) -> Option<RtResponse> {
    let judged = judged(operation, req);
    let denial = authorize(engine, ctx, operation, &judged).err()?;
    Some(refusal_response(svc, req, &denial))
}

/// The resource this request addresses and the condition context it answers for, read off the
/// request itself.
///
/// Built from what the request CARRIED rather than from a stored record, so the decision does
/// not depend on whether the plan it names exists — which is what keeps a refused call from
/// telling an unauthorized caller whether it does.
fn judged(operation: &str, req: &RtRequest) -> Judged {
    let members = req
        .body()
        .bytes()
        .and_then(|body| ::serde_json::from_slice::<::serde_json::Value>(body).ok())
        .and_then(|document| match document {
            ::serde_json::Value::Object(members) => Some(members),
            _ => None,
        })
        .unwrap_or_default();
    let resource = if CATALOG_OPERATIONS.contains(&operation) {
        operation_arn(operation)
    } else {
        addressed_plan(&members).unwrap_or_else(|| crate::state::savings_plan_arn(ANY_PLAN))
    };
    Judged {
        resource,
        context: tag_context(&members),
    }
}

/// The ARN form an action this service defines over no resource is judged against:
/// this service's namespace, the one region it is reached in ([`ENDPOINT_REGION`]), and the
/// operation's own name as its resource section.
fn operation_arn(operation: &str) -> String {
    ::engine::emulator_arn(
        crate::state::SERVICE_NAMESPACE,
        ENDPOINT_REGION,
        &format!("/{operation}"),
    )
}

/// The Savings Plan the request body `members` ADDRESSES, as the ARN it is held under: the
/// ARN it carries as written, or the ARN of the plan it names by id — and `None` for a
/// request that addresses no single plan.
///
/// Only the members the model binds ONE plan to are read. A `restJson1` request may carry
/// members the input shape does not declare, which the codec discards, so reading an ARN out
/// of one would judge the request against a resource the operation never acts on; and the
/// plan LISTS of the bulk search narrow a read of the account's plans rather than addressing
/// one, which is why that search is judged against the collection whichever plans it names.
fn addressed_plan(members: &::serde_json::Map<String, ::serde_json::Value>) -> Option<String> {
    if let Some(arn) = members
        .get(PLAN_ARN_MEMBER)
        .and_then(::serde_json::Value::as_str)
    {
        return Some(arn.to_string());
    }
    let id = members
        .get(PLAN_ID_MEMBER)
        .and_then(::serde_json::Value::as_str)?;
    Some(crate::state::savings_plan_arn(id))
}

/// The string entries of the list the request body `members` carries at `member`, in the
/// order the request wrote them, and none for a member it does not carry.
fn strings_at<'members>(
    members: &'members ::serde_json::Map<String, ::serde_json::Value>,
    member: &str,
) -> Vec<&'members str> {
    members
        .get(member)
        .and_then(::serde_json::Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(::serde_json::Value::as_str)
                .collect()
        })
        .unwrap_or_default()
}

/// The condition context the tags a request WRITES determine: one `aws:RequestTag/<key>`
/// holding the value sent under that key, and one [`TAG_KEYS_KEY`] value per key named —
/// including a key a REMOVAL names, which carries no value to compare.
///
/// A multi-valued key is passed as one `(key, value)` pair per value, which is how
/// [`::service_common::iam_authorization`] reads one.
fn tag_context(members: &::serde_json::Map<String, ::serde_json::Value>) -> Vec<(String, String)> {
    let mut context = Vec::new();
    if let Some(tags) = members
        .get(TAGS_MEMBER)
        .and_then(::serde_json::Value::as_object)
    {
        for (key, value) in tags {
            context.push((
                format!("{REQUEST_TAG_FAMILY}{key}"),
                value.as_str().unwrap_or_default().to_string(),
            ));
            context.push((TAG_KEYS_KEY.to_string(), key.clone()));
        }
    }
    for key in strings_at(members, TAG_KEYS_MEMBER) {
        context.push((TAG_KEYS_KEY.to_string(), key.to_string()));
    }
    context
}

/// Authorize this request, where `operation` is the operation's own name
/// ([`smithy_server_runtime::Operation::NAME`]) and `judged` what the request addresses
/// ([`judged`]).
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see the
/// module docs); the refusal otherwise. Taken BEFORE the operation runs, so a refused request
/// reads and writes nothing.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises the
/// session expiries the clock has already made due; that write is owed at the same instant
/// whether or not anybody called, which is why a REPORTING operation of this service takes
/// this decision too.
fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    operation: &str,
    judged: &Judged,
) -> Result<(), Denial> {
    let action = iam::iam_action(ctx.identity().signing_name(), operation);
    let caller = caller(engine, ctx);
    let documents = iam::prepare_documents(&caller.documents);
    let boundary = caller
        .boundary
        .as_ref()
        .map(|boundary| iam::prepare_documents(::std::slice::from_ref(boundary)));
    decided(
        &caller,
        &documents,
        boundary.as_deref(),
        &action,
        &judged.resource,
        &judged.context,
    )
}

/// IAM's decision about `action` on `resource` for `caller`: `Ok(())` where it is permitted,
/// the refusal otherwise.
fn decided(
    caller: &Caller,
    documents: &[iam::PreparedDocument],
    boundary: Option<&[iam::PreparedDocument]>,
    action: &str,
    resource: &str,
    context: &[(String, String)],
) -> Result<(), Denial> {
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, and this service publishes no resource-based policy of its own (its model
    // declares no policy operation), so the decision below rests on the action, the resource
    // and the tags written.
    let request = iam::Request::new(action, resource, &caller.principals)
        .with_context(context)
        .with_published_keys(PUBLISHED_CONDITION_KEYS);
    let identity_said = iam::identity_decision_prepared(documents, &request);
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
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = boundary {
        let reason = match iam::identity_decision_prepared(boundary, &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the identity-based
            // policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(action),
        };
        return Err(not_authorized(&caller.arn, action, resource, &reason));
    }
    Ok(())
}

/// The refusal IAM states an authorization failure with: who was refused, which action, on
/// which resource, and which of IAM's rules refused it.
///
/// Every value in it comes from the request and from the stored policies — the principal from
/// the credential the request presented, the action from the operation it named, the resource
/// from the ARN it addressed — and the sentence itself is the shared one, so this service and
/// every other that reaches the same decision word it alike.
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> Denial {
    Denial {
        message: iam::not_authorized_by_identity_policy(principal, action, resource, reason),
    }
}

/// The wire answer to a request this gate refused: HTTP 403 `AccessDeniedException`, rendered
/// through the SAME pre-dispatch envelope this service answers every other refusal taken in
/// front of a handler in — so an authorization refusal and a constraint refusal cannot answer
/// in different envelopes, and the shape travels in `x-amzn-errortype` as `restJson1`
/// resolves it.
///
/// The structural error names the authorization layer's own status (403) and carries no
/// sentence of its own: the code and the message below replace both, so nothing of the
/// framework's default wording reaches a caller.
#[must_use]
fn refusal_response(svc: &dyn Service, req: &RtRequest, denial: &Denial) -> RtResponse {
    svc.definition().refusal_response(
        ProtocolError::Unauthenticated {
            code: ACCESS_DENIED_EXCEPTION,
            message: "",
        },
        Some(Refused {
            code: ACCESS_DENIED_EXCEPTION.to_owned(),
            message: denial.message.clone(),
        }),
        req,
    )
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the IAM
    /// role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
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
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's own
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State,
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
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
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
        // principal spelling, and every action it asks for falls to the default deny. The key
        // id it presented is NOT quoted back — this module echoes no credential of the
        // request — and in the assembled emulator the layer that authenticates a request
        // refuses an expired credential before any handler runs.
        Err(_expired) => {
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
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller
    // through), so a request signed with one speaks for THAT user and is judged on the user's
    // policies rather than served as the account. A key the IAM store does not hold either
    // really is the account's own published credential.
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
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not.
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

    /// The account every ARN of this emulator carries.
    fn account() -> &'static str {
        ::engine::emulator_account_id()
    }

    /// One plan ARN of this account, as this service mints one.
    fn plan_arn(id: &str) -> String {
        format!("arn:aws:savingsplans::{}:savingsplan/{id}", account())
    }

    /// The resource a request body addresses, as [`judged`] reads it for every operation but
    /// the two catalog searches.
    fn addressed(body: &str) -> String {
        let members = ::serde_json::from_str::<::serde_json::Value>(body)
            .ok()
            .and_then(|document| match document {
                ::serde_json::Value::Object(members) => Some(members),
                _ => None,
            })
            .unwrap_or_default();
        addressed_plan(&members).unwrap_or_else(|| crate::state::savings_plan_arn(ANY_PLAN))
    }

    /// RULE: an action that ADDRESSES one Savings Plan is judged against that plan's ARN,
    /// however the request spells the plan, and every other request is judged against the
    /// account's plan collection.
    ///
    /// The rows span what the rule generalises over: which member the plan is addressed at,
    /// how it is spelled (an ARN as written, an id the ARN is built from), a bulk search whose
    /// plan LISTS narrow the read rather than addressing one plan, a purchase whose plan does
    /// not exist yet, and a body carrying no member at all.
    #[test]
    fn the_judged_resource_is_the_plan_the_request_addresses() {
        let first = "11111111-1111-1111-8111-111111111111";
        let second = "22222222-2222-2222-9222-222222222222";
        // (case, request body, the resource it addresses)
        let rows: Vec<(&str, String, String)> = vec![
            (
                "a tag call naming a plan by ARN",
                ::serde_json::json!({ "resourceArn": plan_arn(first), "tags": { "k": "v" } })
                    .to_string(),
                plan_arn(first),
            ),
            (
                "a removal naming a plan by ARN",
                ::serde_json::json!({ "resourceArn": plan_arn(first), "tagKeys": ["k"] })
                    .to_string(),
                plan_arn(first),
            ),
            (
                "a rate query naming a plan by id",
                ::serde_json::json!({ "savingsPlanId": first }).to_string(),
                plan_arn(first),
            ),
            (
                "a bulk search naming one plan by ARN",
                ::serde_json::json!({ "savingsPlanArns": [plan_arn(first)] }).to_string(),
                plan_arn(ANY_PLAN),
            ),
            (
                "a bulk search naming two plans by ARN",
                ::serde_json::json!({ "savingsPlanArns": [plan_arn(first), plan_arn(second)] })
                    .to_string(),
                plan_arn(ANY_PLAN),
            ),
            (
                "a bulk search naming plans by id",
                ::serde_json::json!({ "savingsPlanIds": [first, second] }).to_string(),
                plan_arn(ANY_PLAN),
            ),
            (
                "a bulk search naming no plan",
                ::serde_json::json!({ "maxResults": 10 }).to_string(),
                plan_arn(ANY_PLAN),
            ),
            (
                "a purchase, whose plan does not exist yet",
                ::serde_json::json!({ "savingsPlanOfferingId": "offering", "commitment": "1" })
                    .to_string(),
                plan_arn(ANY_PLAN),
            ),
            (
                "a request carrying no member at all",
                "{}".to_string(),
                plan_arn(ANY_PLAN),
            ),
            (
                "a body that is not a JSON object",
                "[]".to_string(),
                plan_arn(ANY_PLAN),
            ),
            (
                "a body that is not JSON",
                "not-json".to_string(),
                plan_arn(ANY_PLAN),
            ),
        ];
        for (case, body, expected) in rows {
            let actual = addressed(&body);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the judged resource {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an action this service defines over no resource is judged against the
    /// operation's own ARN form, carrying the one region this service is reached in.
    #[test]
    fn a_catalog_search_is_judged_against_the_operations_own_arn() {
        for operation in CATALOG_OPERATIONS {
            let expected = format!(
                "arn:aws:savingsplans:{ENDPOINT_REGION}:{}:/{operation}",
                ::engine::emulator_account_id()
            );
            let actual = operation_arn(operation);
            assert_eq!(
                actual, expected,
                "case {operation:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the tags a request writes answer the global tag families — one
    /// `aws:RequestTag/<key>` per pair it sends and one `aws:TagKeys` value per key it names,
    /// a removal naming keys without any value.
    #[test]
    fn the_tags_a_request_writes_answer_the_global_tag_families() {
        /// One row: the case, the request body, and the context it answers.
        type Row = (&'static str, String, Vec<(String, String)>);

        // (case, request body, the context it answers)
        let rows: Vec<Row> = vec![
            (
                "a request writing no tag",
                ::serde_json::json!({ "savingsPlanId": "plan" }).to_string(),
                Vec::new(),
            ),
            (
                "a request writing one tag",
                ::serde_json::json!({ "tags": { "team": "payments" } }).to_string(),
                vec![
                    ("aws:RequestTag/team".to_string(), "payments".to_string()),
                    ("aws:TagKeys".to_string(), "team".to_string()),
                ],
            ),
            (
                "a request writing two tags",
                ::serde_json::json!({ "tags": { "a": "1", "b": "2" } }).to_string(),
                vec![
                    ("aws:RequestTag/a".to_string(), "1".to_string()),
                    ("aws:TagKeys".to_string(), "a".to_string()),
                    ("aws:RequestTag/b".to_string(), "2".to_string()),
                    ("aws:TagKeys".to_string(), "b".to_string()),
                ],
            ),
            (
                "a request writing an empty value",
                ::serde_json::json!({ "tags": { "team": "" } }).to_string(),
                vec![
                    ("aws:RequestTag/team".to_string(), String::new()),
                    ("aws:TagKeys".to_string(), "team".to_string()),
                ],
            ),
            (
                "a removal naming two keys",
                ::serde_json::json!({ "tagKeys": ["a", "b"] }).to_string(),
                vec![
                    ("aws:TagKeys".to_string(), "a".to_string()),
                    ("aws:TagKeys".to_string(), "b".to_string()),
                ],
            ),
        ];
        for (case, body, expected) in rows {
            let members = ::serde_json::from_str::<::serde_json::Value>(&body)
                .ok()
                .and_then(|document| match document {
                    ::serde_json::Value::Object(members) => Some(members),
                    _ => None,
                })
                .unwrap_or_default();
            let actual = tag_context(&members);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the context {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the refusal names the principal, the action, the resource the request addressed
    /// and which of IAM's rules refused it.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let principal = format!("arn:aws:sts::{}:assumed-role/probe/session", account());
        let plan = plan_arn("11111111-1111-1111-8111-111111111111");
        let searched = operation_arn("DescribeSavingsPlansOfferingRates");
        // (case, the operation, the resource it addressed)
        let rows: Vec<(&str, &str, &str)> = vec![
            ("a plan action", "ListTagsForResource", plan.as_str()),
            (
                "a catalog search",
                "DescribeSavingsPlansOfferingRates",
                searched.as_str(),
            ),
        ];
        for (case, operation, resource) in rows {
            let action = iam::iam_action(crate::state::SERVICE_NAMESPACE, operation);
            for reason in [
                iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string(),
                iam::no_identity_policy_allows(&action),
            ] {
                let refused = not_authorized(&principal, &action, resource, &reason);
                assert_eq!(
                    refused.message,
                    format!(
                        "User: {principal} is not authorized to perform: {action} on resource: \
                         {resource} {reason}"
                    ),
                    "case {case:?}: expected IAM's wording, got {:?}",
                    refused.message
                );
            }
        }
    }
}
