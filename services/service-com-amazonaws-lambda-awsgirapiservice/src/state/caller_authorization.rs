// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the principal a CONTROL-PLANE request speaks for perform the action it
//! asks for on the resource it addresses.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at what the
//! request asks for: a principal whose identity-based policies do not allow the action — or
//! that an explicit `Deny` covers — is refused rather than served, and the call performs
//! nothing. Nothing is minted, no configuration is replaced, no status moves and nothing is
//! read back. This model declares no error shape for that decision (no operation of this
//! service lists an access error, `smithy_query(query="digest")`), because the refusal is the
//! AWS COMMON `AccessDeniedException` answered by the layer in front of a service's own code:
//! it travels here through [`crate::scaffolded::Scaffolded::AccessDenied`], which renders
//! HTTP 403 with the error code `AccessDeniedException`.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read by the ONE reading
//!    of a request's caller this crate has ([`super::invoke_authorization::caller`]): the
//!    session STS minted that key for, else the IAM user that owns the long-term key, else the
//!    account's own published credential. It is the same record `sts:GetCallerIdentity`
//!    answers from, so the principal a refusal blames is the one the caller reads back for the
//!    credentials it signed with;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors, where the collection rule itself lives — so a document
//!    `iam:PutRolePolicy` wrote takes effect on the next request and deleting it lifts it
//!    again;
//! 3. **the decision and its wording** — [`::service_common::iam_authorization`], the tree's
//!    ONE evaluation of policy documents against `(action, resource)` and the one sentence
//!    every service in this tree refuses an unauthorized request with, so two services handed
//!    the same documents answer alike and word the refusal alike.
//!
//! A request also carries the CONDITION KEYS it publishes a value about
//! ([`authorize_caller`]): the values of its own input a statement's `Condition`
//! element is written over, which is how a grant narrowed to one of them covers only the calls
//! that carry it. A key the operation MODELS travels whether or not the request named a value
//! for it ([`::service_common::iam_authorization::Request::with_published_keys`]), so a
//! statement conditioned on a value the request omitted is decided on that absence rather than
//! left undecidable — which is what makes a grant written over such a key constrain the call
//! that supplies none.
//!
//! Beside those, the call carries the condition keys the CREDENTIAL it was signed with fixes:
//! the function an AWS API call was made from, which this service puts into the request context
//! of every call a function's code makes ([`crate::state::source_function_credentials`]). So a
//! grant narrowed to one function of a shared execution role is decided on its own terms,
//! whichever operation the request asks for.
//!
//! The resource is the ARN the REQUEST addresses, built from the request alone, so the
//! decision does not depend on whether that resource exists — which is also what keeps a
//! refused call from telling an unauthorized caller what the account holds. A request that
//! addresses no single resource of its own is judged against
//! [`super::invoke_authorization::ANY_RESOURCE`], as IAM writes
//! the resource of such a request.
//!
//! The decision is the UNION of what the principal's identity-based documents say and what the
//! resource-based policy in force on the addressed resource says, which is the one evaluation
//! this service's gates share ([`super::invoke_authorization`], whose `permits` this delegates
//! to): "you can use resource-based policies to grant other accounts and Amazon Web Services
//! services permissions to access your Lambda resources", and the actions such a statement
//! grants are not only the invoking ones — a statement allowing a principal a management action
//! on the function it is attached to is a grant of that action, so the call it permits is served
//! whatever the caller's identity-based documents state. A resource that holds no policy of its
//! own contributes nothing, so for every such resource the decision is the identity-based one.
//! An explicit `Deny` in either kind of document refuses whatever the other grants.
//!
//! ## The callers this gate does not bound
//!
//! Exactly the ones the invocation gate does not bound, for the reasons stated there: the
//! account's own published credential (the position AWS account root credentials are in,
//! which every in-process call another emulated service makes is signed with), a principal
//! holding an attachment this emulator cannot read (an AWS-managed policy, whose document the
//! IAM store deliberately does not hold — refusing on a grant this emulator cannot see would
//! deny access AWS permits), and an engine carrying no STS or IAM store, where no session and
//! no role can exist. An explicit `Deny` in a document that CAN be read still refuses every
//! one of them, and a permissions boundary the store DOES hold still caps the grant.
//!
//! WHERE IT IS TAKEN: at this service's front door, for every modelled control-plane
//! operation at once ([`crate::service::control_plane_authorization`]), which is what names the
//! action and the resource each request is judged against. A handler is reached only by a call
//! this decision permitted, so no handler takes it again.
//!
//! LOCK ORDER: this service's own store lock is taken and released first, to read the policy in
//! force on the addressed resource, and then the STS registry's lock and the IAM store's, each
//! in turn by the caller reading above — never one inside another, and all of them before the
//! handler that locks this service's store again, which is why the decision is taken ahead of
//! it. Neither of those services reads this one's state.

use super::invoke_authorization::ACTION_PREFIX;
use crate::scaffolded::AccessDeniedException;

/// The IAM action the operation `operation` is performed under — the ONE reading of that
/// mapping this service has.
///
/// Which action an operation is performed under is the IAM Service Authorization Reference's to
/// say ("Actions defined by AWS Lambda"): it is `lambda:<ApiName>` for every operation of this
/// service, after the service's own action prefix
/// ([`super::invoke_authorization::ACTION_PREFIX`], which is its `arnNamespace`), with one
/// exception — the by-ARN layer read, an entry point that reference publishes no action of its
/// own for and which performs the plain read action
/// ([`super::layer_authorization::GET_LAYER_VERSION_ACTION`]).
///
/// Stated here rather than per surface because it answers for EVERY operation: the front-door
/// gate ([`crate::service::control_plane_authorization`]) reads it for each control-plane call,
/// and the layer surface reads the same mapping for the cross-account decision it takes
/// ([`super::layer_authorization`]).
#[must_use]
pub fn published_action(operation: &str) -> String {
    match operation {
        "GetLayerVersionByArn" => super::layer_authorization::GET_LAYER_VERSION_ACTION.to_string(),
        named => format!("{ACTION_PREFIX}:{named}"),
    }
}

/// Whether IAM lets this request perform `action` on `resource`.
///
/// `action` is the action the operation is performed under ([`published_action`]) and `resource`
/// the ARN the request ADDRESSES, or [`super::invoke_authorization::ANY_RESOURCE`] for a request
/// that addresses no single resource. `context` are the `(key, value)` pairs the request carries
/// a value for, and `published` the keys the operation MODELS — every key it would publish a
/// value for, named whether or not this request supplied one, which is what lets a statement
/// conditioned on a key the request omitted be decided on that absence instead of staying
/// undecidable (see the module docs). Both are empty for the operations that publish none.
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see the
/// module docs); the refusal otherwise, which the gate returns through
/// [`crate::scaffolded::Scaffolded::AccessDenied`]. It is taken BEFORE this service's store is
/// locked and before anything is resolved, so a refused call changes nothing and tells an
/// unauthorized caller nothing about what the account holds.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises the
/// session expiries the clock has already made due; that write is owed at the same instant
/// whether or not anybody called, which is why a REPORTING operation may take this decision
/// too.
pub fn authorize_caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    action: &str,
    resource: &str,
    context: &[(String, String)],
    published: &[&str],
) -> Result<(), AccessDeniedException> {
    // The RESOURCE-BASED policy in force on the resource this request addresses, when it
    // carries one: "you can use resource-based policies to grant other accounts and Amazon Web
    // Services services permissions to access your Lambda resources", and the actions such a
    // statement grants are not only the invoking ones — a statement allowing a principal a
    // management action on the function it is attached to is a grant of that action. So the
    // decision is the union both gates of this service take ([`super::invoke_authorization`]),
    // over the very statements `AddPermission` and `PutResourcePolicy` wrote. A resource that
    // holds no such policy contributes nothing and the decision rests on the identity-based
    // documents alone.
    let resource_policy = super::invoke_authorization::function_resource_policy(engine, resource);
    super::invoke_authorization::permits(
        engine,
        ctx,
        action,
        resource,
        resource_policy.as_deref(),
        context,
        published,
    )
    .map_err(AccessDeniedException::new)
}

#[cfg(test)]
mod tests {
    use ::service_common::iam_authorization as iam;

    use super::super::invoke_authorization::Caller;
    use super::*;

    /// A principal holding `documents` and nothing else — no boundary, not the account's own
    /// credential, no unreadable attachment.
    fn principal(documents: &[&str]) -> Caller {
        Caller {
            arn: "arn:aws:sts::000000000000:assumed-role/caller/session".to_string(),
            principals: vec!["arn:aws:sts::000000000000:assumed-role/caller/session".to_string()],
            documents: documents.iter().map(|held| (*held).to_string()).collect(),
            boundary: None,
            account_credential: false,
            unreadable_attachment: false,
        }
    }

    /// The decision a CONTROL-PLANE request is taken by, over a principal already read and a
    /// resource that carries the resource-based policy `resource_policy`: the one evaluation
    /// both gates of this service share ([`super::super::invoke_authorization::decide`]), asked
    /// here the way this gate asks it.
    fn decided(
        caller: &Caller,
        action: &str,
        resource: &str,
        resource_policy: Option<&str>,
        context: &[(String, String)],
        published: &[&str],
    ) -> Result<(), AccessDeniedException> {
        super::super::invoke_authorization::decide(
            caller,
            action,
            resource,
            resource_policy,
            context,
            published,
        )
        .map_err(AccessDeniedException::new)
    }

    /// RULE: an explicit `Deny` about the request WINS over every `Allow` beside it, whatever
    /// width either is written at and in whichever order they are written — and the sentence
    /// names that document as the rule that refused.
    #[test]
    fn an_explicit_deny_refuses_whatever_a_grant_beside_it_says() {
        let action = "lambda:UpdateCapacityProvider";
        let resource = "arn:aws:lambda:us-west-2:000000000000:capacity-provider:scale";
        // (case, the documents in force, whether the request is permitted)
        let rows: &[(&str, Vec<String>, bool)] = &[
            (
                "a wildcard allow alone",
                vec![r#"{"Statement":[{"Effect":"Allow","Action":"lambda:*","Resource":"*"}]}"#
                    .to_string()],
                true,
            ),
            (
                "a wildcard allow with the action denied after it",
                vec![format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"lambda:*","Resource":"*"}},
                        {{"Effect":"Deny","Action":"{action}","Resource":"*"}}]}}"#
                )],
                false,
            ),
            (
                "the action denied BEFORE a wildcard allow",
                vec![format!(
                    r#"{{"Statement":[{{"Effect":"Deny","Action":"{action}","Resource":"*"}},
                        {{"Effect":"Allow","Action":"lambda:*","Resource":"*"}}]}}"#
                )],
                false,
            ),
            (
                "the deny in a SECOND document beside an allowing one",
                vec![
                    r#"{"Statement":[{"Effect":"Allow","Action":"*","Resource":"*"}]}"#.to_string(),
                    format!(
                        r#"{{"Statement":[{{"Effect":"Deny","Action":"{action}","Resource":"*"}}]}}"#
                    ),
                ],
                false,
            ),
            (
                "a deny scoped to THIS resource",
                vec![format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"*","Resource":"*"}},
                        {{"Effect":"Deny","Action":"*","Resource":"{resource}"}}]}}"#
                )],
                false,
            ),
            (
                "a deny scoped to ANOTHER resource",
                vec![format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"*","Resource":"*"}},
                        {{"Effect":"Deny","Action":"*","Resource":"{resource}-other"}}]}}"#
                )],
                true,
            ),
        ];

        for (case, documents, permitted) in rows {
            let held: Vec<&str> = documents.iter().map(String::as_str).collect();
            let answered = decided(&principal(&held), action, resource, None, &[], &[]);
            match (permitted, answered) {
                (true, Ok(())) => {}
                (false, Err(denial)) => assert!(
                    denial.message.ends_with(iam::IDENTITY_POLICY_EXPLICIT_DENY),
                    "case {case:?}: expected the explicit-deny rule to be named, got {:?}",
                    denial.message
                ),
                (expected, answered) => {
                    panic!("case {case:?}: expected permitted={expected}, got {answered:?}")
                }
            }
        }
    }

    /// RULE: a statement whose `Condition` is written over a key the OPERATION models is
    /// decided against the value this request published for it — including against the
    /// ABSENCE of a value, where the request named none — so a grant narrowed to one value
    /// covers only the calls that carry it.
    #[test]
    fn a_grant_conditioned_on_a_published_key_is_decided_on_the_value_the_request_carries() {
        let action = "lambda:CreateFunction";
        let resource = "arn:aws:lambda:us-east-1:000000000000:function:orders";
        let approved = "arn:aws:lambda:us-east-1:000000000000:code-signing-config:csc-0123456789abcdef0";
        let other = "arn:aws:lambda:us-east-1:000000000000:code-signing-config:csc-fedcba98765432100";
        let key = super::super::CODE_SIGNING_CONFIG_ARN_CONDITION_KEY;
        let published = super::super::CODE_SIGNING_CONFIG_CONDITION_KEYS;
        // The documents each row is judged on: a grant narrowed to the approved value, one
        // that holds where the request carries no value (`IfExists`), one that asks for the
        // key's ABSENCE (`Null`), and the unconditioned grant.
        let equals = format!(
            r#"{{"Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"*",
                "Condition":{{"StringEquals":{{"{key}":"{approved}"}}}}}}]}}"#
        );
        let if_exists = format!(
            r#"{{"Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"*",
                "Condition":{{"StringEqualsIfExists":{{"{key}":"{approved}"}}}}}}]}}"#
        );
        let absent = format!(
            r#"{{"Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"*",
                "Condition":{{"Null":{{"{key}":"true"}}}}}}]}}"#
        );
        let unconditioned =
            format!(r#"{{"Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"*"}}]}}"#);
        // (case, the document in force, the value the request published, whether it is served)
        let rows: &[(&str, &String, Option<&str>, bool)] = &[
            ("the approved value under an equality", &equals, Some(approved), true),
            ("another value under that equality", &equals, Some(other), false),
            ("no value at all under that equality", &equals, None, false),
            ("the approved value under IfExists", &if_exists, Some(approved), true),
            ("another value under IfExists", &if_exists, Some(other), false),
            ("no value at all under IfExists", &if_exists, None, true),
            ("no value at all where absence is asked for", &absent, None, true),
            ("a value where absence is asked for", &absent, Some(approved), false),
            ("no value at all under no condition", &unconditioned, None, true),
            ("a value under no condition", &unconditioned, Some(approved), true),
        ];

        for (case, document, carried, served) in rows {
            let context: Vec<(String, String)> = carried
                .map(|value| vec![(key.to_string(), value.to_string())])
                .unwrap_or_default();
            let held = [document.as_str()];
            let answered =
                decided(&principal(&held), action, resource, None, &context, published);
            match (served, answered) {
                (true, Ok(())) => {}
                (false, Err(denial)) => assert!(
                    denial.message.ends_with(&iam::no_identity_policy_allows(action)),
                    "case {case:?}: expected the default-deny rule to be named, got {:?}",
                    denial.message
                ),
                (expected, answered) => {
                    panic!("case {case:?}: expected served={expected}, got {answered:?}")
                }
            }
        }
    }

    /// RULE: the resource-based policy in force on the addressed resource is part of the
    /// decision for EVERY action a control-plane call is performed under, not only for the
    /// invoking ones: a statement of it that allows the asking principal the action serves the
    /// call on its own, an explicit `Deny` in it refuses whatever the identity-based documents
    /// grant, and a resource that holds no policy leaves the identity-based decision standing.
    ///
    /// The rows span what the rule generalises over: the management actions a function carries
    /// (a read, a configuration write and a delete), each asked with and without an
    /// identity-based grant beside the resource policy, and the statements a policy can hold
    /// about them (a grant of the action, a grant of another action, the service-wide grant, an
    /// explicit deny, and no policy at all).
    #[test]
    fn a_resource_policy_statement_grants_the_control_plane_action_it_names() {
        let session = "arn:aws:sts::000000000000:assumed-role/caller/session";
        let resource = "arn:aws:lambda:us-west-2:000000000000:function:orders";
        // The policy document a function holds, written as `AddPermission` and
        // `PutResourcePolicy` write one: a `Principal` element naming the asking session.
        let granting = |granted: &str| {
            format!(
                r#"{{"Version":"2012-10-17","Id":"default","Statement":[{{"Sid":"grant",
                    "Effect":"Allow","Principal":{{"AWS":"{session}"}},"Action":"{granted}",
                    "Resource":"{resource}"}}]}}"#
            )
        };
        let denying = format!(
            r#"{{"Version":"2012-10-17","Id":"default","Statement":[{{"Sid":"deny",
                "Effect":"Deny","Principal":{{"AWS":"{session}"}},"Action":"lambda:*",
                "Resource":"{resource}"}}]}}"#
        );
        let identity_allows_everything =
            r#"{"Statement":[{"Effect":"Allow","Action":"lambda:*","Resource":"*"}]}"#;

        // Every action a management call of this service is performed under is decided the
        // same way, so the table asks each row of three of them.
        let actions = [
            "lambda:GetFunction",
            "lambda:UpdateFunctionConfiguration",
            "lambda:DeleteFunction",
        ];
        for action in actions {
            // (case, the function's own policy, the identity-based documents, whether served)
            let rows: Vec<(&str, Option<String>, Vec<&str>, bool)> = vec![
                (
                    "a resource-policy grant of the action, with no identity policy at all",
                    Some(granting(action)),
                    Vec::new(),
                    true,
                ),
                (
                    "a resource-policy grant of every action of this service",
                    Some(granting("lambda:*")),
                    Vec::new(),
                    true,
                ),
                (
                    "a resource-policy grant of ANOTHER action",
                    Some(granting("lambda:ListTags")),
                    Vec::new(),
                    false,
                ),
                ("no resource policy at all", None, Vec::new(), false),
                (
                    "an identity-based grant with no resource policy",
                    None,
                    vec![identity_allows_everything],
                    true,
                ),
                (
                    "an explicit resource-policy deny over an identity-based grant",
                    Some(denying.clone()),
                    vec![identity_allows_everything],
                    false,
                ),
            ];
            for (case, policy, documents, served) in rows {
                let case = format!("{case} for {action}");
                let answered = decided(
                    &principal(&documents),
                    action,
                    resource,
                    policy.as_deref(),
                    &[],
                    &[],
                );
                match (served, answered) {
                    (true, Ok(())) => {}
                    (false, Err(denial)) => assert!(
                        denial.message.starts_with(&format!(
                            "User: {session} is not authorized to perform: {action} on resource: \
                             {resource}"
                        )),
                        "case {case:?}: expected the refusal to name the principal, the action \
                         and the resource, got {:?}",
                        denial.message
                    ),
                    (expected, answered) => {
                        panic!("case {case:?}: expected served={expected}, got {answered:?}")
                    }
                }
            }
        }
    }
}
