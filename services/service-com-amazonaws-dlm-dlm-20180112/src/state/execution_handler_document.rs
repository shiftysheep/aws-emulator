// SPDX-License-Identifier: CC0-1.0

//! The SSM document a schedule's script set names, resolved from Systems Manager
//! before a policy that names it is stored.
//!
//! `Script$ExecutionHandler` is "the SSM document that includes the pre and/or
//! post scripts to run" and names it by "either the name or ARN of the SSM
//! document" (`smithy_query(query="doc", shape="Script",
//! member="ExecutionHandler")`), run through the service the sibling member
//! `Script$ExecutionHandlerService` names — whose value set holds the one Systems
//! Manager member (`smithy_query(query="shape",
//! shape="ExecutionHandlerServiceValues")`) and whose documented default is that
//! same member. So the handler is a reference to a resource ANOTHER service owns,
//! and the only thing that can say what it resolves to is that service's own read:
//! Systems Manager is asked for the document, the way every other emulated service
//! asks another ([`::service_common::ssm_client`]), and the hook the policy would
//! run has to be a hook that document can run.
//!
//! Three facts about the resolved document decide it, and each is a different
//! refusal:
//!
//! * Systems Manager holds no document of that name, so the script set names
//!   nothing to run.
//! * The document is not of the `DocumentType` a snapshot hook is run as. Amazon
//!   Data Lifecycle Manager "calls the SSM document with the `pre-script`
//!   parameter" and with the `post-script` parameter (`smithy_query(query="doc",
//!   shape="Script", member="Stages")`), which is a Run Command invocation of the
//!   document, so only a `Command` document can serve as one.
//! * The document declares no allowed values for the `command` parameter those
//!   stages are passed in, so the stage the policy would run could never be
//!   requested of it.
//!
//! Nothing in the model expresses any of it — `ExecutionHandler` is a plain string
//! (`smithy_query(query="shape", shape="Script")`) — so the resolution runs here,
//! on EVERY element of `Schedules` and on every script set a schedule's creation
//! rule carries, and a policy is refused for whichever script set names a document
//! the hook cannot be run through.
//!
//! The ONE value of `ExecutionHandler` that names no document of the caller's is
//! the VSS one: "If you are automating VSS backups, specify `AWS_VSS_BACKUP`. In
//! this case, Amazon Data Lifecycle Manager automatically uses the
//! `AWSEC2-CreateVssSnapshot` SSM document", so the handler states which
//! automation to run rather than naming a document, and there is nothing of the
//! caller's to resolve for it.
//!
//! WHICH policies may state a script set at all is a different sentence —
//! `CreateRule$Scripts` is "[Custom snapshot policies that target instances only]"
//! — judged where the member-admission tables live ([`super::target_resource_type`],
//! [`super::policy_type`]), and WHICH of a script set's own parameters its stages
//! admit is [`super::script_stage_parameters`]. This resolution runs after both, as
//! the last thing asked before the first write: only a policy that may carry a
//! script set, and whose script set is internally consistent, has a document for
//! this to be asked about.

use super::script_stage_parameters::{CREATE_RULE, SCRIPTS};
use super::*;
use crate::ops::types::Script;

/// The service `Script$ExecutionHandlerService` names a script set's handler is
/// run through when the request states none: "Default: AWS_SYSTEMS_MANAGER", the
/// one member of `ExecutionHandlerServiceValues`
/// (`crate::ops::types::EXECUTION_HANDLER_SERVICE_VALUES_VALUES`, asserted
/// against it in this module's tests).
const AWS_SYSTEMS_MANAGER: &str = "AWS_SYSTEMS_MANAGER";

/// The one `ExecutionHandler` value that names no document of the caller's: the
/// VSS automation, for which "Amazon Data Lifecycle Manager automatically uses
/// the `AWSEC2-CreateVssSnapshot` SSM document"
/// (`smithy_query(query="doc", shape="Script", member="ExecutionHandler")`).
const VSS_BACKUP_HANDLER: &str = "AWS_VSS_BACKUP";

/// The `DocumentType` a document run as a snapshot hook carries — the type Run
/// Command runs a document on a managed node as, which is how the pre and post
/// stages call it.
const COMMAND_DOCUMENT_TYPE: &str = "Command";

/// The document's own parameter the stages are passed in, and the member of it
/// that enumerates the values it accepts, as a document body spells them.
const PARAMETERS_MEMBER: &str = "parameters";
const COMMAND_PARAMETER: &str = "command";
const ALLOWED_VALUES_MEMBER: &str = "allowedValues";

/// How a refusal names the members it is about, relative to the script set and
/// the schedule carrying it.
const EXECUTION_HANDLER: &str = "ExecutionHandler";
const EXECUTION_HANDLER_SERVICE: &str = "ExecutionHandlerService";
const DOCUMENT_TYPE: &str = "Document type";

/// What Systems Manager said about the document an `ExecutionHandler` names.
///
/// Three answers, because the question has three outcomes and only two of them
/// are about the document: Systems Manager HOLDS it, Systems Manager answers
/// that it holds none of that name, or nothing was answered at all — it could not
/// be reached, or it failed — in which case nothing is known about the document
/// and the policy is taken as sent, the fail-safe direction this emulator's other
/// cross-service existence checks take.
#[derive(Debug, Clone, PartialEq, Eq)]
enum HandlerDocument {
    /// The document, with the two facts a hook is judged by.
    Held {
        document_type: String,
        content: String,
    },
    /// Systems Manager answered that it holds no document of that name.
    Absent,
    /// Nothing was answered about the document.
    Unknown,
}

/// Why Amazon Data Lifecycle Manager refuses the script set of one of `details`'
/// schedules, or `None` when every script set names a document Systems Manager
/// holds that the hook can be run through.
///
/// Both write paths run it, after the rules that judge the request's own members
/// and before the first write, so no stored policy names a document its hook
/// could never run and no read reports one.
pub async fn execution_handler_document_violation(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    details: Option<&PolicyDetails>,
) -> Option<InvalidRequestException> {
    for (position, schedule) in details?.schedules.as_ref()?.iter().enumerate() {
        let Some(scripts) = schedule
            .create_rule
            .as_ref()
            .and_then(|rule| rule.scripts.as_ref())
        else {
            continue;
        };
        for script in scripts {
            let Some(handler) = caller_named_document(script) else {
                continue;
            };
            let service = handler_service(script);
            let label = schedule_label(position, schedule);
            match resolved_document(callback, region, handler).await {
                HandlerDocument::Absent => {
                    return Some(document_does_not_exist(handler, service, &label))
                }
                HandlerDocument::Held {
                    document_type,
                    content,
                } => {
                    if document_type != COMMAND_DOCUMENT_TYPE {
                        return Some(document_type_refused(
                            &document_type,
                            handler,
                            service,
                            &label,
                        ));
                    }
                    if !declares_command_allowed_values(&content) {
                        return Some(allowed_values_missing(handler, service, &label));
                    }
                }
                HandlerDocument::Unknown => {}
            }
        }
    }
    None
}

/// The SSM document `script`'s `ExecutionHandler` names, or `None` where it names
/// none of the caller's documents ([`VSS_BACKUP_HANDLER`], or a value carrying no
/// name at all).
fn caller_named_document(script: &Script) -> Option<&str> {
    let handler = script.execution_handler.trim();
    (!handler.is_empty() && handler != VSS_BACKUP_HANDLER).then_some(handler)
}

/// The service `script` runs its handler through: the one it states, else the
/// documented default ([`AWS_SYSTEMS_MANAGER`]).
fn handler_service(script: &Script) -> &str {
    match script.execution_handler_service.as_deref() {
        Some(service) if !service.trim().is_empty() => service.trim(),
        _ => AWS_SYSTEMS_MANAGER,
    }
}

/// Ask Systems Manager for the document `name` names, in the Region the request
/// was signed for.
///
/// The content is asked for in the default `DocumentFormat`, JSON
/// (`smithy_query(query="doc", shape="GetDocumentRequest",
/// member="DocumentFormat")`: "the document format can be either JSON or YAML.
/// JSON is the default format"), so a document authored in either format is read
/// as the one tree this module inspects.
async fn resolved_document(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    name: &str,
) -> HandlerDocument {
    // The Region reaches the authority of the endpoint the in-process client is
    // addressed to, so only a well-formed Region LABEL is one this hop can be
    // made in ([`::service_common::arn::region_label`]); anything else addresses
    // no endpoint of this emulator, so nothing is known about the document.
    let Some(region) = ::service_common::arn::region_label(region) else {
        return HandlerDocument::Unknown;
    };
    let answered = ::service_common::ssm_client::ssm_client(callback, region)
        .get_document()
        .name(name)
        .document_format(::aws_sdk_ssm::types::DocumentFormat::Json)
        .send()
        .await;
    match answered {
        Ok(document) => HandlerDocument::Held {
            document_type: document
                .document_type()
                .map(|kind| kind.as_str().to_string())
                .unwrap_or_default(),
            content: document.content().unwrap_or_default().to_string(),
        },
        Err(error) => {
            // Systems Manager ANSWERING that it holds no document of that name is
            // its own modelled `InvalidDocument` ("the specified SSM document
            // doesn't exist"), and that one answer is what makes the handler name
            // nothing. Every other outcome says nothing about the document.
            match error.as_service_error() {
                Some(::aws_sdk_ssm::operation::get_document::GetDocumentError::InvalidDocument(
                    _,
                )) => HandlerDocument::Absent,
                _ => {
                    ::tracing::warn!(
                        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                        "Amazon Data Lifecycle Manager could not ask Systems Manager for this \
                         ExecutionHandler document"
                    );
                    HandlerDocument::Unknown
                }
            }
        }
    }
}

/// Whether a document body declares allowed values for the `command` parameter
/// the stages are passed in — `parameters.command.allowedValues`, a non-empty
/// list of the values the document accepts there.
///
/// The body is read as the JSON tree Systems Manager rendered it as
/// ([`resolved_document`]) by the crate this service already parses JSON with;
/// content that is no such tree, or that carries no such member, declares no
/// allowed values.
pub fn declares_command_allowed_values(content: &str) -> bool {
    let Ok(body) = ::serde_json::from_str::<::serde_json::Value>(content) else {
        return false;
    };
    body.get(PARAMETERS_MEMBER)
        .and_then(|parameters| parameters.get(COMMAND_PARAMETER))
        .and_then(|command| command.get(ALLOWED_VALUES_MEMBER))
        .and_then(::serde_json::Value::as_array)
        .is_some_and(|values| !values.is_empty())
}

/// The clause every refusal of a script set's handler opens with: the handler,
/// the service it is run through, the member that carries the script set and the
/// schedule carrying that — each value wrapped in braces, as every refusal this
/// service words states a value ([`super::parameter_stated`]).
fn handler_clause(handler: &str, service: &str, schedule: &str) -> String {
    format!(
        "{} for {} in {} for Schedule {{{schedule}}}",
        parameter_stated(EXECUTION_HANDLER, handler),
        parameter_stated(EXECUTION_HANDLER_SERVICE, service),
        member_path(CREATE_RULE, SCRIPTS),
    )
}

/// The `InvalidRequestException` for a handler Systems Manager holds no document
/// for, built from the request and the sentence that rules it out.
pub fn document_does_not_exist(
    handler: &str,
    service: &str,
    schedule: &str,
) -> InvalidRequestException {
    invalid_request(invalid_parameters_message(&[format!(
        "{}. The specified SSM document does not exist.",
        handler_clause(handler, service, schedule)
    )]))
}

/// The `InvalidRequestException` for a handler naming a document of another
/// `DocumentType` than the one a snapshot hook is run as. The type named is the
/// one the resolved document actually carries.
pub fn document_type_refused(
    document_type: &str,
    handler: &str,
    service: &str,
    schedule: &str,
) -> InvalidRequestException {
    invalid_request(invalid_parameters_message(&[format!(
        "{} for {}. The specified SSM document must have a document type of \
         '{COMMAND_DOCUMENT_TYPE}'.",
        parameter_stated(DOCUMENT_TYPE, document_type),
        handler_clause(handler, service, schedule)
    )]))
}

/// The `InvalidRequestException` for a handler naming a `Command` document that
/// declares no allowed values for the parameter the stages are passed in.
pub fn allowed_values_missing(
    handler: &str,
    service: &str,
    schedule: &str,
) -> InvalidRequestException {
    invalid_request(invalid_parameters_message(&[format!(
        "{}. The specified SSM document must provide allowed values in \
         {{{PARAMETERS_MEMBER}.{COMMAND_PARAMETER}.{ALLOWED_VALUES_MEMBER}}}. Refer to the user \
         guide for more information.",
        handler_clause(handler, service, schedule)
    )]))
}
