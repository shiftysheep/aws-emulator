// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step taken in front of every operation, before anything of the
//! notifications store is read or written.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at the
//! resource a request names, so a caller whose identity-based policies do not grant the
//! action is told it is not authorized rather than told anything about the resource it
//! addressed, and the call reports nothing and mints nothing. It is a fact of the
//! CREDENTIAL the request presented and of the policies in force on the principal it
//! speaks for, not of this service's store, which is why it is decided once here rather
//! than in each of this service's forty handlers. `AccessDeniedException` (HTTP 403) is a
//! SERVICE-COMMON error of this model (`smithy_query(query="digest")` lists it under
//! `common_errors`), so it is the answer every one of those operations gives such a caller.
//!
//! Three pieces, each held in exactly one place — the shape every other gate in this tree
//! takes, because this is one rule and not one per service:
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
//!    effect on the next request and deleting it lifts the grant again;
//! 3. **the decision, and the sentence it is stated in** —
//!    [`::service_common::iam_authorization`], the ONE shared evaluation of those documents
//!    against `(action, resource, condition context)`, so this service and every other one
//!    handed the same documents answer alike: an explicit `Deny` wins, otherwise an `Allow`
//!    ABOUT the request grants it, and with neither the request falls to IAM's default
//!    deny. The WORDS of a refusal come from that same module, so no part of IAM's wording
//!    is spelled in this crate.
//!
//! Only the store LOOKUPS live here; neither the decision nor its wording does. They stay
//! in this service crate for the reason every other gate keeps theirs there: hoisting them
//! into `service-common` would make every service that depends on that crate link the IAM
//! and STS service crates.
//!
//! ## What the decision is taken about
//!
//! The ACTION is `notifications:<OperationName>` ([`ACTION_PREFIX`], this service's
//! `arnNamespace` and `sigv4Name`, `smithy_query(query="service_info")`) in front of the
//! operation the request named.
//!
//! The RESOURCE is the ARN OF THIS SERVICE the request names, wherever the model binds one
//! ([`addressed`]): a `@httpLabel` of the request line, a query-bound member, or a member
//! of the request document. A request naming none — the account-wide listings, the create,
//! the hub and organization calls — is judged against [`any_resource`], every resource of
//! the kind its API is about, which is also what its refusal names. An ARN of ANOTHER
//! service that a member carries (a Channel ARN names an Amazon Q Developer, Console Mobile
//! Application or notifications-contacts resource) is not a resource of this service, so it
//! is not what this service's action is judged against.
//!
//! The CONDITION CONTEXT is [`condition_context`]: the Region the call was made in, read
//! off the request's own SigV4 credential scope, and the principal that made it. A clause
//! over a key absent from it cannot be decided, and the shared evaluator's fail-closed
//! reading applies — such a statement never grants and still refuses.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root
//!   credentials are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An
//!   explicit `Deny` in a document that CAN be read still refuses, and a permissions
//!   boundary the store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no
//! principal spelling, so every action it asks for falls to the default deny. (In the
//! assembled emulator the layer that authenticates a request refuses such a credential
//! before any handler runs.)
//!
//! Resolving the caller goes through STS's own `resolve_caller`, which first materialises
//! the session expiries the clock has already made due; that write is owed at the same
//! instant whether or not anybody called, which is why a REPORTING operation of this
//! service may take this decision too.

use std::time::SystemTime;

use ::aws_smithy_runtime_api::http::{Request as WireRequest, Response as WireResponse};
use ::aws_smithy_types::body::SdkBody;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// This service's IAM action prefix: an action is `notifications:<OperationName>`
/// ("Actions defined by AWS User Notifications", IAM Service Authorization Reference),
/// which is this service's `arnNamespace` and `sigv4Name`
/// (`smithy_query(query="service_info")`) — the same string every ARN this service
/// publishes spells.
pub const ACTION_PREFIX: &str = "notifications";

/// The resource a request that names no ARN of this service is judged against, as AWS
/// writes it for such a request: every resource of the KIND the operation's API is ABOUT,
/// in the Region the request was made for and the account this emulator serves, written in
/// this service's own ARN form with the resource NAME wildcarded rather than as a bare `*`.
///
/// That ARN is what such a call is refused ON, and it is what a statement has to cover to
/// grant it: the account-wide listing of NotificationConfigurations and the create of one
/// are judged against every configuration of the account
/// (`arn:<partition>:notifications:<region>:<account>:configuration/*`), and an API about no
/// one kind of resource — the NotificationHub calls, whose resource this model gives no ARN
/// form at all, and the organization calls, which act on the account's own trust rather than
/// on a resource — against every resource of this service, the TYPE wildcarded as well
/// ([`EVERY_RESOURCE`]). A request that DOES name an ARN is judged against that ARN alone
/// ([`addressed`]).
#[must_use]
pub fn any_resource(operation: &str, region: &str) -> String {
    let resource = match api_resource_type(operation) {
        Some(kind) => format!("{kind}/{EVERY_RESOURCE}"),
        None => EVERY_RESOURCE.to_string(),
    };
    ::engine::emulator_arn(ACTION_PREFIX, region, &resource)
}

/// The resource TYPE each operation that names no ARN of its own is ABOUT — the first
/// segment of the resource field of that kind's ARN — keyed by the operation's shape name.
///
/// Source: the `@pattern` of the ARN shape each kind of resource is addressed by
/// (`smithy_query(query="shape",shape="NotificationConfigurationArn,NotificationEventArn,
/// ManagedNotificationConfigurationOsArn,ManagedNotificationEventArn")`): a
/// NotificationConfiguration and the events stored under one are
/// `…:configuration/<id>[/event/<id>]`, a ManagedNotificationConfiguration and its events
/// `…:managed-notification-configuration/category/<c>/sub-category/<s>[/event/<id>]`. An
/// operation absent from this table is about no one kind: every NotificationHub call (a hub
/// is addressed by its Region and this model gives it no ARN at all) and the three
/// organization-access calls (which act on the account's trust with AWS Organizations).
///
/// Only the operations whose input binds no ARN of this service can reach this table; every
/// other request is judged against the ARN it carried.
const API_RESOURCE_TYPE: &[(&str, &str)] = &[
    ("CreateNotificationConfiguration", CONFIGURATION_RESOURCE),
    ("ListNotificationConfigurations", CONFIGURATION_RESOURCE),
    ("ListNotificationEvents", CONFIGURATION_RESOURCE),
    (
        "ListManagedNotificationConfigurations",
        MANAGED_CONFIGURATION_RESOURCE,
    ),
    (
        "ListManagedNotificationEvents",
        MANAGED_CONFIGURATION_RESOURCE,
    ),
];

/// The resource TYPE `operation`'s API is about, or `None` for one about no single kind.
fn api_resource_type(operation: &str) -> Option<&'static str> {
    API_RESOURCE_TYPE
        .iter()
        .find_map(|(named, kind)| (*named == operation).then_some(*kind))
}

/// `configuration`, the resource field a NotificationConfiguration's own ARN opens with.
const CONFIGURATION_RESOURCE: &str = "configuration";

/// `managed-notification-configuration`, the same for a ManagedNotificationConfiguration.
const MANAGED_CONFIGURATION_RESOURCE: &str = "managed-notification-configuration";

/// The resource field of [`any_resource`] for an API about no one kind, and the wildcard
/// that stands for every resource NAME of a kind: every resource.
const EVERY_RESOURCE: &str = "*";

/// The Region a request that carries no readable SigV4 credential scope is taken to have
/// been made in — the Region this emulator's own endpoint answers in.
const DEFAULT_REGION: &str = "us-east-1";

/// The wire name of the refusal this gate answers with, and the status an authorization
/// failure carries (`smithy_query(query="shape",shape="AccessDeniedException")`, whose
/// `httpError` is 403).
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The media type this restJson1 service renders an error in.
const JSON_CONTENT_TYPE: &str = "application/json";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The global condition key carrying the Region the request was made in ("aws:RequestedRegion
/// — the Region that was called in the request", IAM global condition context keys).
const REQUESTED_REGION_KEY: &str = "aws:RequestedRegion";

/// The global condition keys naming the principal the request speaks for: its ARN, the
/// account it belongs to, and — where it is an IAM user — its user name.
const PRINCIPAL_ARN_KEY: &str = "aws:PrincipalArn";
const PRINCIPAL_ACCOUNT_KEY: &str = "aws:PrincipalAccount";
const USERNAME_KEY: &str = "aws:username";

/// The input members this model binds an ARN to, in the order a request is read for one.
///
/// Source: `smithy_query(query="shape")` over this model's `…Request` shapes — `arn` (the
/// `@httpLabel` of every configuration, event-rule, event and tagging route), the
/// `notificationConfigurationArn` a channel, organizational-unit, event-rule or
/// member-account call names its configuration in, the
/// `managedNotificationConfigurationArn` the managed calls name theirs in, and the
/// `aggregateManagedNotificationEventArn` / `aggregateNotificationEventArn` an event
/// listing is scoped by. No input of this model binds two ARNS OF THIS SERVICE, so the
/// first one a request carries is the resource it addresses.
///
/// Only a member the model BINDS is read: a `restJson1` request may carry members the input
/// shape does not declare, which the codec discards, so reading an ARN out of one would
/// judge the request against a resource the operation never acts on.
const ARN_MEMBERS: &[&str] = &[
    "arn",
    "notificationConfigurationArn",
    "managedNotificationConfigurationArn",
    "aggregateManagedNotificationEventArn",
    "aggregateNotificationEventArn",
];

/// One refused request: the sentence IAM states the refusal with, and nothing else — the
/// status and the error shape are this module's constants.
#[derive(Debug, Clone)]
pub struct Denial {
    /// What the caller is told: who was refused, which action, on which resource when the
    /// request addressed one, and which of IAM's rules refused it.
    pub message: String,
}

/// The IAM action `operation` is authorized under: `notifications:<OperationName>`.
#[must_use]
pub fn action_of(operation: &str) -> String {
    iam::iam_action(ACTION_PREFIX, operation)
}

/// The Region this request was signed for, which is the value `aws:RequestedRegion` answers
/// with: read off the caller's own SigV4 credential scope, and [`DEFAULT_REGION`] for a
/// request carrying none.
#[must_use]
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// The resource this request ADDRESSES: the ARN of this service it names, at the first of
/// [`ARN_MEMBERS`] it carries one at, or `None` for a request that addresses no resource of
/// this service.
///
/// The three places the model binds those members are all read, because one member is bound
/// differently by different operations: the request line's `@httpLabel` (percent-decoded,
/// as the codec that deserializes the request decodes it), the query string, and the
/// request document. A label is read positionally — every route of this model carries at
/// most one — and counts only when it is a well-formed ARN of this service.
#[must_use]
pub fn addressed(req: &WireRequest) -> Option<String> {
    let uri = req.uri();
    let in_path = ::service_common::request_path(uri)
        .trim_start_matches('/')
        .split('/')
        .map(::service_common::percent_decode_path_label)
        .find(|segment| is_own_arn(segment));
    if let Some(arn) = in_path {
        return Some(arn);
    }
    let query = ::service_common::request_query(uri).unwrap_or_default();
    let in_query = ARN_MEMBERS
        .iter()
        .filter_map(|member| ::service_common::bound_query_parameter(query, member))
        .find(|value| is_own_arn(value));
    if let Some(arn) = in_query {
        return Some(arn);
    }
    arn_in_document(req.body().bytes().unwrap_or_default())
}

/// The ARN of this service the request document `body` names at one of [`ARN_MEMBERS`], or
/// `None` for a document that names none — which covers a body that is not a readable JSON
/// object and one whose bound ARN member carries something that is not an ARN of this
/// service.
fn arn_in_document(body: &[u8]) -> Option<String> {
    let document: ::serde_json::Value = ::serde_json::from_slice(body).ok()?;
    let members = document.as_object()?;
    ARN_MEMBERS
        .iter()
        .filter_map(|member| members.get(*member).and_then(::serde_json::Value::as_str))
        .find(|value| is_own_arn(value))
        .map(str::to_string)
}

/// Whether `value` is a well-formed resource ARN of THIS service, read through the one
/// parse this tree states for a caller-supplied ARN.
fn is_own_arn(value: &str) -> bool {
    ::service_common::arn::is_resource_arn_of(value, ACTION_PREFIX)
}

/// Whether IAM lets this request perform the action of `operation` — the operation's own
/// name ([`::smithy_server_runtime::Operation::NAME`]) — on the resource it `addressed`
/// ([`addressed`]).
///
/// `Ok(())` for a request IAM permits and for every caller this gate does not bound (see
/// the module docs); `Err` carries the refusal, which [`refusal_response`] renders. Taken
/// BEFORE the request's own input is read, and with the ARN the request CARRIED rather than
/// one resolved from a stored record, so the decision does not depend on whether that
/// resource exists — which is also what keeps a refused call from telling an unauthorized
/// caller whether it does.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    addressed: Option<&str>,
) -> Result<(), Denial> {
    let action = action_of(operation);
    let caller = caller(engine, ctx);
    let context = condition_context(ctx, &caller);
    let resource = match addressed {
        Some(addressed) => addressed.to_string(),
        None => any_resource(operation, &request_region(ctx.parts())),
    };
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no
    // such element, and this service publishes no resource-based policy — its model
    // declares no policy operation and no policy member — so the decision below rests on
    // the action, the resource and the context.
    let request = iam::Request::new(&action, &resource, &caller.principals).with_context(&context);
    let identity_said = iam::identity_decision(&caller.documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(caller.refused(&action, &resource, iam::IDENTITY_POLICY_EXPLICIT_DENY));
    }
    let granted =
        iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded();
    if !granted {
        return Err(caller.refused(&action, &resource, &iam::no_identity_policy_allows(&action)));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy
    // can grant" (IAM, permissions boundaries): a grant the boundary does not also allow is
    // not a permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the
            // identity-based policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(&action),
        };
        return Err(caller.refused(&action, &resource, &reason));
    }
    Ok(())
}

/// The condition context of a request to this service: the Region it was made in, read off
/// its own credential scope, and the principal it speaks for.
fn condition_context(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    caller: &Caller,
) -> Vec<(String, String)> {
    let mut context = vec![
        (REQUESTED_REGION_KEY.to_string(), request_region(ctx.parts())),
        (PRINCIPAL_ARN_KEY.to_string(), caller.arn.clone()),
        (
            PRINCIPAL_ACCOUNT_KEY.to_string(),
            ::engine::emulator_account_id().to_string(),
        ),
    ];
    // "aws:username — the friendly name of the principal that made the request" (IAM global
    // condition context keys), which only an IAM user has: read off the principal's ARN by
    // the one reading of that form this tree has.
    if let Some(user_name) = ::service_common::iam_role::user_name(&caller.arn) {
        context.push((USERNAME_KEY.to_string(), user_name.to_string()));
    }
    context
}

/// The wire answer to a request this gate refused: HTTP 403 `AccessDeniedException`, in the
/// envelope the framework renders every other failure of this restJson1 service in — the
/// `__type` plus lowercase `message` body, and the `x-amzn-errortype` header restJson1
/// resolves an error shape from.
#[must_use]
pub fn refusal_response(denial: &Denial) -> WireResponse {
    let body = ::serde_json::json!({
        "__type": ACCESS_DENIED_EXCEPTION,
        "message": denial.message,
    });
    let mut response = WireResponse::new(
        ::aws_smithy_runtime_api::http::StatusCode::try_from(ACCESS_DENIED_STATUS)
            .expect("the status is a constant of this module"),
        SdkBody::from(body.to_string()),
    );
    response
        .headers_mut()
        .insert("content-type", JSON_CONTENT_TYPE);
    response
        .headers_mut()
        .insert("x-amzn-errortype", ACCESS_DENIED_EXCEPTION);
    response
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

    /// This caller's refusal of one action on the resource the request addressed.
    ///
    /// `resource` is what the request addressed, which for a request naming no ARN of this
    /// service is every resource of the kind its API is about ([`any_resource`]) — the
    /// refusal names that there, just as it names the ARN a request that carried one
    /// addressed. The sentence is the shared one
    /// ([`::service_common::iam_authorization`]), so a correction to IAM's wording reaches
    /// this service instead of being copied into it.
    fn refused(&self, action: &str, resource: &str, reason: &str) -> Denial {
        Denial {
            message: iam::not_authorized_by_identity_policy(&self.arn, action, resource, reason),
        }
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
        // request.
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
        // by the ARN the account holds it under — which carries its PATH, where the session
        // ARN does not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            let role_arn = held.arn.clone();
            caller.principals.push(role_arn.clone());
            caller.read_policies_of(&store, &role_arn);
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

    /// A configuration ARN of this service, as `CreateNotificationConfiguration` mints one.
    const CONFIGURATION_ARN: &str =
        "arn:aws:notifications::000000000000:configuration/abcdefghijklmnopqrstuvwxyz0";

    /// A Channel ARN, which names a resource of ANOTHER service: the form
    /// `smithy_query(query="shape",shape="AssociateChannelRequest")` declares for `arn`
    /// there.
    const CHANNEL_ARN: &str = "arn:aws:chatbot:us-east-1:000000000000:chat-configuration/slack/ops";

    /// One request on the wire, as a path, a query and a document.
    fn request(path: &str, query: &str, body: &str) -> WireRequest {
        let uri = if query.is_empty() {
            path.to_string()
        } else {
            format!("{path}?{query}")
        };
        WireRequest::try_from(
            ::http::Request::builder()
                .method("POST")
                .uri(uri)
                .body(SdkBody::from(body.to_string()))
                .expect("a well-formed request"),
        )
        .expect("a request the runtime can hold")
    }

    /// Percent-encode one URI path segment, the way an SDK encodes a non-greedy
    /// `@httpLabel`.
    fn encoded(value: &str) -> String {
        value.replace(':', "%3A").replace('/', "%2F")
    }

    /// RULE: the resource a decision is taken against is the ARN OF THIS SERVICE the
    /// request names, wherever the model binds it; a request naming none, or naming only
    /// another service's ARN, addresses no resource of this service.
    #[test]
    fn the_resource_is_this_services_arn_wherever_the_request_names_it() {
        // (case, path, query, body, the resource addressed)
        let rows: &[(&str, String, String, String, Option<&str>)] = &[
            (
                "an arn in a percent-encoded path label",
                format!(
                    "/notification-configurations/{}",
                    encoded(CONFIGURATION_ARN)
                ),
                String::new(),
                String::new(),
                Some(CONFIGURATION_ARN),
            ),
            (
                "an arn in a path label whose colons are literal",
                format!("/tags/{}", CONFIGURATION_ARN.replace('/', "%2F")),
                String::new(),
                String::new(),
                Some(CONFIGURATION_ARN),
            ),
            (
                "an arn bound to a query member",
                "/channels".to_string(),
                format!(
                    "notificationConfigurationArn={}&maxResults=3",
                    encoded(CONFIGURATION_ARN)
                ),
                String::new(),
                Some(CONFIGURATION_ARN),
            ),
            (
                "an arn named in the request document",
                "/event-rules".to_string(),
                String::new(),
                format!(
                    r#"{{"notificationConfigurationArn":"{CONFIGURATION_ARN}","source":"aws.ec2"}}"#
                ),
                Some(CONFIGURATION_ARN),
            ),
            (
                "a channel route, whose label is another service's arn and whose document \
                 names this service's",
                format!("/channels/associate/{}", encoded(CHANNEL_ARN)),
                String::new(),
                format!(r#"{{"notificationConfigurationArn":"{CONFIGURATION_ARN}"}}"#),
                Some(CONFIGURATION_ARN),
            ),
            (
                "a listing naming no resource at all",
                "/notification-hubs".to_string(),
                String::new(),
                String::new(),
                None,
            ),
            (
                "a label that is not an arn",
                "/notification-hubs/us-east-1".to_string(),
                String::new(),
                String::new(),
                None,
            ),
            (
                "a request naming only another service's arn",
                format!("/channels/disassociate/{}", encoded(CHANNEL_ARN)),
                String::new(),
                String::new(),
                None,
            ),
        ];
        for (case, path, query, body, expected) in rows {
            let reached = addressed(&request(path, query, body));
            assert_eq!(
                reached.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {reached:?}"
            );
        }
    }

    /// RULE: the action asked about carries this service's own prefix, so a policy scoped
    /// to its actions covers every operation of it and nothing outside it.
    #[test]
    fn the_action_asked_about_carries_this_services_prefix() {
        let document =
            r#"{"Statement":[{"Effect":"Allow","Action":"notifications:*","Resource":"*"}]}"#;
        for operation in [
            "ListNotificationHubs",
            "ListNotificationConfigurations",
            "GetNotificationConfiguration",
            "ListTagsForResource",
        ] {
            let action = action_of(operation);
            assert_eq!(
                action,
                format!("{ACTION_PREFIX}:{operation}"),
                "case {operation:?}: the action is this service's prefix and the operation"
            );
            let reached = iam::identity_decision(
                &[document.to_string()],
                &iam::Request::new(&action, &any_resource(operation, "us-east-1"), &[]),
            );
            assert_eq!(
                reached,
                Decision::Allowed,
                "case {operation:?}: expected notifications:* to allow {action}, got {reached:?}"
            );
        }
        let outside = iam::identity_decision(
            &[document.to_string()],
            &iam::Request::new(
                "sns:Publish",
                &any_resource("ListNotificationHubs", "us-east-1"),
                &[],
            ),
        );
        assert_eq!(
            outside,
            Decision::NotStated,
            "case \"another service\": expected notifications:* to grant nothing outside this \
             service, got {outside:?}"
        );
    }

    /// RULE: the refusal names the principal, the action, the resource the request
    /// addressed and which of IAM's rules refused it — naming IAM's any-resource element
    /// for a request that addresses no resource of this service.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let caller = Caller {
            arn: "arn:aws:sts::000000000000:assumed-role/reader/session-1".to_string(),
            principals: Vec::new(),
            documents: Vec::new(),
            boundary: None,
            account_credential: false,
            unreadable_attachment: false,
        };
        // (case, the operation, the resource it addressed)
        let rows: &[(&str, &str, String)] = &[
            (
                "a request addressing a configuration",
                "GetNotificationConfiguration",
                CONFIGURATION_ARN.to_string(),
            ),
            (
                "a request addressing no resource of this service",
                "ListNotificationHubs",
                any_resource("ListNotificationHubs", "us-east-1"),
            ),
        ];
        for (case, operation, resource) in rows {
            let action = action_of(operation);
            let reason = iam::no_identity_policy_allows(&action);
            let message = caller.refused(&action, resource, &reason).message;
            assert_eq!(
                message,
                format!(
                    "User: {} is not authorized to perform: {action} on resource: {resource} \
                     {reason}",
                    caller.arn
                ),
                "case {case:?}: expected IAM's wording, got {message:?}"
            );
        }
    }

    /// RULE: a request that names no ARN of this service is judged against every resource
    /// of the KIND its API is about, in the Region the call was made for — and against
    /// every resource of the service for an API about no one kind.
    ///
    /// The rows span the kinds this model publishes an ARN form for and the APIs about no
    /// kind, and two Regions, so the Region the ARN carries is the one the call was made
    /// for rather than a constant.
    #[test]
    fn a_request_naming_no_arn_is_judged_against_every_resource_of_its_apis_kind() {
        // (case, the operation, the resource field its judged ARN carries)
        let rows: &[(&str, &str, &str)] = &[
            (
                "the listing of the account's configurations",
                "ListNotificationConfigurations",
                "configuration/*",
            ),
            (
                "the create of one, whose resource has no ARN until the store mints it",
                "CreateNotificationConfiguration",
                "configuration/*",
            ),
            (
                "the listing of the events stored under them",
                "ListNotificationEvents",
                "configuration/*",
            ),
            (
                "the listing of the managed configurations",
                "ListManagedNotificationConfigurations",
                "managed-notification-configuration/*",
            ),
            (
                "the listing of their events",
                "ListManagedNotificationEvents",
                "managed-notification-configuration/*",
            ),
            (
                "a hub call, whose resource this model gives no ARN form",
                "ListNotificationHubs",
                "*",
            ),
            (
                "the register of a hub",
                "RegisterNotificationHub",
                "*",
            ),
            (
                "an organization-access call, which acts on the account's own trust",
                "GetNotificationsAccessForOrganization",
                "*",
            ),
        ];
        for region in ["us-east-1", "eu-west-1"] {
            for (case, operation, resource) in rows {
                let judged = any_resource(operation, region);
                let expected = format!(
                    "arn:aws:{ACTION_PREFIX}:{region}:{}:{resource}",
                    ::engine::emulator_account_id()
                );
                assert_eq!(
                    judged, expected,
                    "case {case:?} in {region}: expected {expected:?}, got {judged:?}"
                );
            }
        }
    }
}
