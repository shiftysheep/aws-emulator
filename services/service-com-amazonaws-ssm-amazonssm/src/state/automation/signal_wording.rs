// SPDX-License-Identifier: CC0-1.0

//! How Automation WORDS the refusals of the operations that address one execution: a read, a
//! report of its steps, a signal to it, a stop of it, and the runbook a start could not
//! resolve.
//!
//! One wording per refusal, in one place, so the operations that answer the same class cannot
//! word it differently.

use super::*;

/// The refusal an execution-scoped Automation operation answers for an execution id this
/// endpoint holds no execution for: a FIXED sentence with no variable parts, which is how
/// Systems Manager words this one — the id a caller sent is not repeated back to it.
///
/// One wording for the whole slice, because it is one refusal: the read of an execution,
/// the report of its steps, a signal to it and a stop of it all carry this sentence in the
/// `AutomationExecutionNotFoundException` they answer with.
pub const EXECUTION_NOT_FOUND_MESSAGE: &str = "The input automation execution does not exist.";

/// The refusal a signal whose type needs the STEP it is about is answered with when the
/// payload names none.
///
/// The signal type is the one variable part and it comes from the request; the rest is the
/// fixed text Systems Manager words this refusal with, which names the payload member it
/// wants — `StepName` — for every signal type that is about one step.
pub fn signal_step_name_required_message(signal_type: &str) -> String {
    format!("One StepName is required when signal type is {signal_type}.")
}

/// The refusal it answers for a signal naming a step the runbook does not declare.
///
/// The signal type, the step name the payload carried, and the document and version the
/// EXECUTION runs are what vary; everything else is the fixed text Systems Manager words
/// this refusal with.
pub fn signal_step_not_defined_message(
    signal_type: &str,
    step_name: &str,
    document_name: &str,
    document_version: &str,
) -> String {
    format!(
        "Failed to process signal {signal_type}. Step {step_name} is not defined in document: \
         {document_name} (version {document_version})."
    )
}

/// The refusal it answers for a signal the execution's own state does not admit, whichever
/// way it does not admit it: the automation the signal was sent to is NAMED in it, so a
/// caller handling several executions can tell which one refused the signal.
///
/// The signal type and the execution id are the variable parts, both from the request. The
/// fixed text is not this emulator's: the leading clause is the one the recorded refusals of
/// this operation open with (`Failed to process signal <SignalType>`, as
/// [`signal_step_not_defined_message`] carries it), and the sentence after it is the modelled
/// error's own ([`SIGNAL_NOT_VALID`]) — nothing about WHY the state does not admit the signal
/// is worded here, because the wording of that is the service's and is recorded nowhere this
/// emulator can read; it is recorded beside the refusal in the operation's own trace event
/// instead.
///
/// This is the refusal of a state that is not about the automation's STATUS: a status that
/// does not admit the signal is stated as the status it is
/// ([`signal_needs_waiting_message`]).
pub fn signal_not_valid_message(signal_type: &str, execution_id: &str) -> String {
    format!("Failed to process signal {signal_type}, automation {execution_id}. {SIGNAL_NOT_VALID}.")
}

/// The refusal a signal that only a WAITING automation admits is answered with when the
/// automation it named is in another status.
///
/// Systems Manager states the status that refused the signal: the status the automation IS
/// in, and the status the signal can be sent in — so a caller can tell a signal sent before
/// the run parked from one sent after the run ended, which the bare
/// [`signal_not_valid_message`] leaves it unable to.
///
/// The signal type and the execution id are the variable parts the request carries and the
/// status is the one this emulator's own state holds; everything else is fixed text.
pub fn signal_needs_waiting_message(signal_type: &str, execution_id: &str, status: &str) -> String {
    format!(
        "Failed to process signal {signal_type}, automation {execution_id} is in {status} \
         status. {signal_type} signal can only be sent to automations in {STATUS_WAITING} \
         status."
    )
}

/// The fixed sentence every invalid-signal refusal carries, as the modelled
/// `InvalidAutomationSignalException` words it
/// (`smithy_query(query="shape",shape="InvalidAutomationSignalException")`).
pub const SIGNAL_NOT_VALID: &str = "The signal isn't valid for the current Automation execution";

/// Whether `approver` — one entry of an approval step's [`APPROVERS_INPUT`] — names the
/// principal the ARN `caller_arn` speaks for.
///
/// The spellings an approver is named by are the documented ones: "An Identity and Access
/// Management (IAM) user name. An IAM user ARN. An IAM role ARN. An IAM assume role user ARN"
/// (`aws:approve`'s `Approvers`). So a caller signing as a SESSION of a role is named by that
/// session's own ARN, by the role's ARN and by the role's name alike — a role is never acted
/// as directly, every call under one is made as a session of it — and a caller signing as an
/// IAM user is named by that user's ARN and by its user name.
pub fn approver_names_caller(approver: &str, caller_arn: &str) -> bool {
    let approver = approver.trim();
    if approver.is_empty() {
        return false;
    }
    if approver == caller_arn {
        return true;
    }
    // The ENTITY each side names; a value that is no ARN at all is the bare name form, which
    // is the entity's own name.
    let named = entity_named(approver).unwrap_or(approver);
    entity_named(caller_arn).is_some_and(|caller| caller == named)
}

/// The IAM entity an identity ARN names: the role behind an assumed-role session, the role
/// a role ARN names, or the user a user ARN names — each read through the one shared reading
/// of that form (`service_common::iam_role`). `None` for a value that names no IAM entity,
/// which is what the bare NAME form of an approver is.
pub(super) fn entity_named(arn: &str) -> Option<&str> {
    ::service_common::iam_role::assumed_role_session_role_name(arn)
        .or_else(|| ::service_common::iam_role::role_name(arn))
        .or_else(|| ::service_common::iam_role::user_name(arn))
}

/// The refusal a signal naming a step execution this execution does not hold is answered
/// with, as the modelled `AutomationStepNotFoundException` words it ("The specified step name
/// and execution ID don't exist. Verify the information and try again.").
pub const SIGNAL_STEP_EXECUTION_NOT_FOUND_MESSAGE: &str =
    "The specified step name and execution ID don't exist. Verify the information and try again.";

/// The refusal a `StopStep` signal is answered with when the step execution its payload
/// names is in no step of the execution it was sent to: a FIXED sentence with no variable
/// parts, which is how Systems Manager words this one — the id a caller sent is not repeated
/// back to it.
///
/// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, unit
/// `ssm.send-automation-signal-nonexistent-step-rejected`): a `StopStep` whose payload
/// carries a `StepExecutionId` no step of the live execution holds is answered 400
/// `AutomationStepNotFoundException` with exactly this sentence. It is the STOP's own
/// wording, which is why it is not [`SIGNAL_STEP_EXECUTION_NOT_FOUND_MESSAGE`]: the two
/// sentences keep "the step id you asked me to stop is not in this execution" and the generic
/// step-not-found condition apart.
pub const STOP_STEP_NOT_FOUND_MESSAGE: &str = "The step you are trying to stop doesn't exist.";

/// The refusal a STOP of an execution that is running nothing to stop is answered with, as
/// the modelled `InvalidAutomationStatusUpdateException` words it ("The specified update
/// status operation isn't valid.") — a fixed sentence with no variable parts.
pub const STOP_NOT_VALID_MESSAGE: &str = "The specified update status operation isn't valid.";

/// The refusal a stop asking for an automation to be COMPLETED is answered with when that
/// automation is not running in `Interactive` mode: a completion is the one stop type only
/// that mode admits.
///
/// The execution the request named and the `ExecutionMode` it is running in are the variable
/// parts — the first from the request, the second from this store; the rest is the fixed
/// text Systems Manager words this refusal with: TWO sentences, each ended by the full stop
/// that belongs to it, so a caller matching the documented wording exactly — by string
/// equality or by an anchored pattern — recognises the refusal.
pub fn complete_not_interactive_message(execution_id: &str, mode: &str) -> String {
    format!(
        "Failed to complete automation {execution_id}, automation is running in {mode} mode. \
         Completion request is only supported in {EXECUTION_MODE_INTERACTIVE} mode."
    )
}

/// The refusal a start carrying an idempotency token this Region has already started an
/// execution with — and asking for something OTHER than what that execution was started with
/// — is answered with.
///
/// How an operation that runs or previews an Automation runbook words the miss of a
/// runbook name: a name no document of this Region carries, and a document of that name
/// that is no Automation runbook, are the same miss — there is no Automation runbook of
/// that name to run.
///
/// A FIXED sentence with no variable parts, which is how Systems Manager words this one:
/// the name a caller sent is not repeated back to it. Worded here rather than in either
/// handler so the two operations that resolve a runbook (`StartAutomationExecution`,
/// `StartExecutionPreview`) cannot word one refusal two ways.
pub const RUNBOOK_NOT_FOUND_MESSAGE: &str =
    "Invalid input for field document name, expected valid document in account.";

/// The same, for a version selector the resolved runbook holds no version for.
///
/// A FIXED sentence with no variable parts, worded about the FIELD the request carried the
/// selector in rather than about the runbook it failed to resolve to — the sibling of
/// [`RUNBOOK_NOT_FOUND_MESSAGE`], which words the miss of the name the same way: Systems
/// Manager states a field-level input refusal here and repeats neither the name a caller
/// sent nor the version it asked for. Worded here rather than in either handler so the two
/// operations that resolve a runbook (`StartAutomationExecution`, `StartExecutionPreview`)
/// cannot word one refusal two ways.
pub const RUNBOOK_VERSION_NOT_FOUND_MESSAGE: &str =
    "Invalid input for field document version, expected valid document version in account.";

/// The same, for the step names a runbook's flow members name that it does not declare
/// ([`unknown_step_references`]).
pub fn unknown_step_reference_message(unknown: &[String]) -> String {
    format!("The runbook declares no step named {}", unknown.join(", "))
}
