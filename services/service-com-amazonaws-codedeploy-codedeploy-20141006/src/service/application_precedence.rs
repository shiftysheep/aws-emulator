// SPDX-License-Identifier: CC0-1.0

//! What a request addressed to an APPLICATION answers before a refusal of a
//! member's maximum length: the application itself.
//!
//! CodeDeploy reads a request's names before it measures them. A name outside the
//! character set a name may hold, and one the request did not state at all, are
//! refused as the request is read — the recorded service answers the
//! character-pattern refusal of a deployment group name ahead of the application it
//! was asked about. The modelled MAXIMUM LENGTH is not applied there: with a
//! syntactically valid `applicationName` naming no application of the account and a
//! `deploymentGroupName` past its bound, the recorded service answers
//! `ApplicationDoesNotExistException` — it resolves the application the request is
//! addressed to first, and the bound is applied after.
//!
//! The framework's validating walk refuses every modelled constraint before any
//! handler runs, so without this layer the length refusal pre-empts the
//! application the handler would have resolved. This layer restores that order in
//! the one seam a service has before dispatch
//! (`smithy_server_runtime::Service::override_operation`, through
//! [`super::precedence`]), and it claims a request only when ALL of:
//!
//! * the operation it was sent to is addressed to ONE application — it carries an
//!   `applicationName` member — and models `ApplicationDoesNotExistException`, so
//!   the answer is one of that operation's own modelled errors
//!   (`smithy_query(query="digest")` lists both for each operation in
//!   [`addressed`]);
//! * the framework's walk would refuse the body, and the member it would name is
//!   refused for its LENGTH. A refusal of any other kind — the character set, a
//!   value outside an enumerated set, a member the request never stated — is
//!   answered before the application resolves, exactly as it is today;
//! * the member refused for its length is NOT the application name: that name is
//!   what resolution READS, so a name no application could hold is refused for its
//!   own form rather than reported as an application that does not exist;
//! * the account does not hold that application. Otherwise the request falls
//!   through to the modelled operation, which refuses the body exactly as before.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, OperationContext, ServerHttpProtocol, Service,
    Violation, ViolationKind,
};

use super::precedence::{refused_input, serve, Answer};
use crate::ops::types::{
    ApplicationDoesNotExistException, BatchGetApplicationRevisionsInput,
    BatchGetDeploymentGroupsInput, CreateDeploymentGroupInput, CreateDeploymentInput,
    GetApplicationInput, GetApplicationRevisionInput, GetDeploymentGroupInput,
    ListApplicationRevisionsInput, ListDeploymentGroupsInput, ListDeploymentsInput,
    RegisterApplicationRevisionInput, UpdateApplicationInput, UpdateDeploymentGroupInput,
    BATCH_GET_APPLICATION_REVISIONS_INPUT_SCHEMA, BATCH_GET_DEPLOYMENT_GROUPS_INPUT_SCHEMA,
    CREATE_DEPLOYMENT_GROUP_INPUT_SCHEMA, CREATE_DEPLOYMENT_INPUT_SCHEMA,
    GET_APPLICATION_INPUT_SCHEMA, GET_APPLICATION_REVISION_INPUT_SCHEMA,
    GET_DEPLOYMENT_GROUP_INPUT_SCHEMA, LIST_APPLICATION_REVISIONS_INPUT_SCHEMA,
    LIST_DEPLOYMENTS_INPUT_SCHEMA, LIST_DEPLOYMENT_GROUPS_INPUT_SCHEMA,
    REGISTER_APPLICATION_REVISION_INPUT_SCHEMA, SCHEMA_APPLICATION_DOES_NOT_EXIST_EXCEPTION,
    UPDATE_APPLICATION_INPUT_SCHEMA, UPDATE_DEPLOYMENT_GROUP_INPUT_SCHEMA,
};

/// The error code an application the account does not hold is refused with.
const APPLICATION_DOES_NOT_EXIST_EXCEPTION: &str = "ApplicationDoesNotExistException";

/// The member carrying the application a request is addressed to, as the framework
/// reports a violated member (by its lowerCamel name, the spelling every operation
/// in [`addressed`] uses for it).
const APPLICATION_NAME_MEMBER: &str = "applicationName";

/// The application question one claimed request carries: the application it is
/// addressed to, and what the framework's walk would refuse about the body.
#[derive(Debug)]
struct Addressed {
    /// The `applicationName` the request carries, or `None` where it names none
    /// (`ListDeployments` lists the account's deployments then, so there is no
    /// application to resolve).
    application_name: Option<String>,
    /// The violations the walk found, in the order it found them: the FIRST is the
    /// one the service names ([`crate::service::EmulatedService::override_refusal`]
    /// answers for that one), so it is the refusal this layer is about.
    violations: Vec<Violation>,
    /// Whether the operation words a missing application the way a BATCH read of
    /// one does; see [`reports_the_account`].
    reports_the_account: bool,
}

/// Whether the operation `key` names reports a missing application against the
/// ACCOUNT whose applications it resolved rather than against the name the
/// request carried.
///
/// The sentence belongs to the error class AS THAT CALL raises it: the batch read
/// of an application's deployment groups resolves the account's applications and
/// reports that account for a name the account has no record of
/// ([`crate::state::batch_application_refusal`]), where
/// every other reader of this service names the application it could not find
/// ([`crate::state::application_not_found`]) — which is the sentence recorded for
/// each of them, `BatchGetApplicationRevisions` included, so this is a table of
/// the operations observed to report the account and not a property derived from
/// an operation's name. This layer answers for the same operations the handlers
/// do, so it has to word the refusal the way the handler it stands in front of
/// would.
fn reports_the_account(key: &str) -> bool {
    const REPORTS_THE_ACCOUNT: &[&str] = &["BatchGetDeploymentGroups"];
    REPORTS_THE_ACCOUNT.contains(&key)
}

/// Read one claimed operation's request and name the application question it
/// carries, or `None` when the walk accepts the body (so there is no question) or
/// the body cannot be read at all.
fn addressed_with<T: DeserializableStruct + ::aws_smithy_schema::serde::SerializableStruct>(
    key: &str,
    protocol: &dyn ServerHttpProtocol,
    schema: &'static Schema,
    req: &RtRequest,
    application: impl FnOnce(&T) -> Option<String>,
) -> Option<Addressed> {
    let (input, violations) = refused_input::<T>(protocol, schema, req)?;
    Some(Addressed {
        application_name: application(&input),
        violations,
        reports_the_account: reports_the_account(key),
    })
}

/// The application question the operation `key` names carries, for this request.
///
/// Every operation here takes one `applicationName` and models
/// `ApplicationDoesNotExistException` for it, which is what lets this layer answer
/// for the application rather than for the member bound. `None` for every other
/// operation, which keeps the generated routing table as its only source. On every
/// wire format this service declares a routing key is the operation's own shape
/// name, so one table of keys serves them all.
fn addressed(key: &str, protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> Option<Addressed> {
    match key {
        "BatchGetApplicationRevisions" => addressed_with(
            key,
            protocol,
            BATCH_GET_APPLICATION_REVISIONS_INPUT_SCHEMA,
            req,
            |input: &BatchGetApplicationRevisionsInput| Some(input.application_name.clone()),
        ),
        "BatchGetDeploymentGroups" => addressed_with(
            key,
            protocol,
            BATCH_GET_DEPLOYMENT_GROUPS_INPUT_SCHEMA,
            req,
            |input: &BatchGetDeploymentGroupsInput| Some(input.application_name.clone()),
        ),
        "CreateDeployment" => addressed_with(
            key,
            protocol,
            CREATE_DEPLOYMENT_INPUT_SCHEMA,
            req,
            |input: &CreateDeploymentInput| Some(input.application_name.clone()),
        ),
        "CreateDeploymentGroup" => addressed_with(
            key,
            protocol,
            CREATE_DEPLOYMENT_GROUP_INPUT_SCHEMA,
            req,
            |input: &CreateDeploymentGroupInput| Some(input.application_name.clone()),
        ),
        "GetApplication" => addressed_with(
            key,
            protocol,
            GET_APPLICATION_INPUT_SCHEMA,
            req,
            |input: &GetApplicationInput| Some(input.application_name.clone()),
        ),
        "GetApplicationRevision" => addressed_with(
            key,
            protocol,
            GET_APPLICATION_REVISION_INPUT_SCHEMA,
            req,
            |input: &GetApplicationRevisionInput| Some(input.application_name.clone()),
        ),
        "GetDeploymentGroup" => addressed_with(
            key,
            protocol,
            GET_DEPLOYMENT_GROUP_INPUT_SCHEMA,
            req,
            |input: &GetDeploymentGroupInput| Some(input.application_name.clone()),
        ),
        "ListApplicationRevisions" => addressed_with(
            key,
            protocol,
            LIST_APPLICATION_REVISIONS_INPUT_SCHEMA,
            req,
            |input: &ListApplicationRevisionsInput| Some(input.application_name.clone()),
        ),
        "ListDeploymentGroups" => addressed_with(
            key,
            protocol,
            LIST_DEPLOYMENT_GROUPS_INPUT_SCHEMA,
            req,
            |input: &ListDeploymentGroupsInput| Some(input.application_name.clone()),
        ),
        "ListDeployments" => addressed_with(
            key,
            protocol,
            LIST_DEPLOYMENTS_INPUT_SCHEMA,
            req,
            |input: &ListDeploymentsInput| input.application_name.clone(),
        ),
        "RegisterApplicationRevision" => addressed_with(
            key,
            protocol,
            REGISTER_APPLICATION_REVISION_INPUT_SCHEMA,
            req,
            |input: &RegisterApplicationRevisionInput| Some(input.application_name.clone()),
        ),
        "UpdateApplication" => addressed_with(
            key,
            protocol,
            UPDATE_APPLICATION_INPUT_SCHEMA,
            req,
            |input: &UpdateApplicationInput| input.application_name.clone(),
        ),
        "UpdateDeploymentGroup" => addressed_with(
            key,
            protocol,
            UPDATE_DEPLOYMENT_GROUP_INPUT_SCHEMA,
            req,
            |input: &UpdateDeploymentGroupInput| Some(input.application_name.clone()),
        ),
        _ => None,
    }
}

/// Whether the refusal the service would name for this body is a member measured
/// past its modelled maximum length, and not the application name's own form.
///
/// The path is rooted at the top-level input member and descends from there
/// (`deploymentGroupNames.1.member`), so the root segment is the member the caller
/// sent — the same reading `crate::service` words a refused member by.
fn length_of_another_member(violation: &Violation) -> bool {
    let member = violation.path.split('.').next().unwrap_or_default();
    matches!(violation.kind, ViolationKind::MaxLength(_)) && member != APPLICATION_NAME_MEMBER
}

/// The operation this service serves for a request whose body the walk refuses for a
/// member's length and whose application the account does not hold.
///
/// An [`ErasedOperation`] rather than a response built in
/// `Service::override_operation`, because that seam hands the router a BORROWED
/// operation. It holds the shared engine, because the question is answered from this
/// service's own store.
pub struct ApplicationPrecedence<Eng> {
    engine: Arc<Eng>,
}

impl<Eng> ApplicationPrecedence<Eng> {
    /// Hold the shared engine, the same one every operation of this service is
    /// constructed from — never a store of its own.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> std::fmt::Debug for ApplicationPrecedence<Eng> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApplicationPrecedence")
            .finish_non_exhaustive()
    }
}

impl<Eng: Send + Sync + 'static> ApplicationPrecedence<Eng> {
    /// Whether this layer has a question about the request `key` names — the
    /// decision `crate::service::EmulatedService::override_operation` makes.
    ///
    /// It is the WHOLE decision: the layer claims a request only when it has an
    /// answer for it, so a request it claims is never handed back to the modelled
    /// operation. [`super::precedence::serve`] re-derives the answer from the same
    /// request and falls through to that operation if there is none after all.
    pub fn has_a_question(
        &self,
        key: &str,
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
    ) -> bool {
        self.answer_for(key, protocol, req).is_some()
    }

    /// The answer this layer owes the request `key` names, or `None` when it owes
    /// none and the modelled operation serves it as it always did.
    fn answer_for(
        &self,
        key: &str,
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
    ) -> Option<Answer> {
        self.answer(&addressed(key, protocol, req)?)
    }

    /// The answer this layer owes `addressed`, or `None` when the body's refusal is
    /// not one the application resolves ahead of, or the account holds the
    /// application after all.
    fn answer(&self, addressed: &Addressed) -> Option<Answer> {
        if !length_of_another_member(addressed.violations.first()?) {
            return None;
        }
        let name = addressed.application_name.as_deref()?;
        if self.holds_application(name) {
            return None;
        }
        let message = if addressed.reports_the_account {
            crate::state::batch_application_refusal(self.has_held_application(name), name)
        } else {
            crate::state::application_not_found(name)
        };
        Some(Answer::new(
            ApplicationDoesNotExistException {
                message: Some(message.clone()),
            },
            &SCHEMA_APPLICATION_DOES_NOT_EXIST_EXCEPTION,
            APPLICATION_DOES_NOT_EXIST_EXCEPTION,
            message,
        ))
    }

    /// Whether this service's store holds the application `name`, read through
    /// [`crate::state::with_state`] — the one way this service reads it, so this
    /// layer resolves exactly what a handler would. Nothing here writes.
    ///
    /// A store this engine cannot answer for is not evidence that the application is
    /// missing, so such a request is left to the handler, which answers the modelled
    /// server error for it.
    fn holds_application(&self, name: &str) -> bool {
        crate::state::with_state(&*self.engine, |state| state.applications.contains_key(name))
            .unwrap_or(true)
    }

    /// Whether this account has a record of HOLDING an application of this name
    /// (`crate::state::ComAmazonawsCodedeployCodedeploy20141006State::has_held_application_name`),
    /// which is what picks the sentence a BATCH read refuses it with
    /// ([`crate::state::batch_application_refusal`]). Read the same way, and nothing
    /// here writes.
    ///
    /// A store this engine cannot answer for has no record of the name, which is the
    /// account-scoped sentence — the one this layer answered before it could tell the
    /// two apart.
    fn has_held_application(&self, name: &str) -> bool {
        crate::state::with_state(&*self.engine, |state| {
            state.has_held_application_name(name)
        })
        .unwrap_or(false)
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for ApplicationPrecedence<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        serve(svc, req, ctx, |key, protocol, req| {
            self.answer_for(key, protocol, req)
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so this
        // layer cannot weaken the schemes the model declares for it.
        None
    }
}
