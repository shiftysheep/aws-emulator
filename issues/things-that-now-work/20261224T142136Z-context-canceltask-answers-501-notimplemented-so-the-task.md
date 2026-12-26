Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.cancel-completed-task-rejected
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: context.cancel-completed-task-rejected|run#9|AssertionError|assert code == "ConflictException", f"CancelTask on a COMPLETED task gave {code!r}"
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 375050b948e24a8142625710db377cc4febe540f

# context: CancelTask answers 501 NotImplemented, so the task-cancel state machine (ConflictException on a COMPLETED task, acceptance on a fresh task, ResourceNotFoundException on an unknown task id) is unobservable

> _Note: this issue was identified against the code base at commit `375050b948e24a8142625710db377cc4febe540f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelTask

## Description
Cause 1 of 1: `CancelTask` is still the generated scaffold stub, so every cancel — refused or accepted — comes back as HTTP 501 `NotImplemented` instead of the modeled outcome. Failing check: context.cancel-completed-task-rejected.

AWS: Smithy `com.amazonaws.context#CancelTask` — POST /api/v1/agent-contexts/{agentContextId}/tasks/{taskId}/cancel (rpcv2Cbor: bindings inert, dispatched by target), success status 200, `@idempotent`. Its documentation states the full state machine: "Cancels a task that is PENDING or IN_PROGRESS. The task moves to CANCELLING, and then to CANCELLED when it stops. AWS Context keeps the change sets that the task already created. Canceling a CANCELLED task returns it unchanged. Canceling a CANCELLING task returns it unchanged, unless the task's work has already stopped, in which case the cancel completes and the task is returned as CANCELLED. Canceling a COMPLETED or FAILED task fails with ConflictException." Modeled errors: ConflictException (409), ResourceNotFoundException (404), AccessDeniedException (403), ValidationException (400), ThrottlingException (429), InternalServerException (500). A successful cancel returns the task itself: required `id`, `arn`, `agentContextId`, `type`, `status`, `createdAt`, `updatedAt`, `inputConfiguration`, plus optional `description`, `statistics`, `outputs`.
  Three refusals/acceptances are required here (messages: fixed text as AWS words it, with the variable parts taken from the request and state):
   (a) a task already in a terminal non-cancellable state — 409 `ConflictException`, message `Task <taskId> is <STATUS> and cannot be cancelled.` where `<taskId>` is the request's taskId and `<STATUS>` is the task's current status (`COMPLETED` or `FAILED`) from state; the recorded expectation is `Task <finished task id> is COMPLETED and cannot be cancelled.`
   (b) a PENDING/IN_PROGRESS task — 200 with `status` `CANCELLING` (or `CANCELLED` once the work has stopped), and a subsequent GetTask settling on `CANCELLED`.
   (c) a task id that does not exist in the agent context — 404 `ResourceNotFoundException`, message `No task <taskId> in agent context <agentContextId>.`, both values taken from the request.
  A refused cancel must also be a no-op on the task: status, `updatedAt` and `outputs` are unchanged on the next GetTask.

Emulator: every CancelTask call answers HTTP 501 with error code `NotImplemented` and message `operation CancelTask is scaffolded but not implemented in this emulator`. The replay asserts on the COMPLETED-task cancel and reports `CancelTask on a COMPLETED task gave 'NotImplemented'`; the fresh-task cancel and the unknown-task-id cancel are never reached because the check stops at the first refusal mismatch. `services/service-com-amazonaws-context-context/src/ops/cancel_task.rs` still carries the `//! SCAFFOLDED, NOT IMPLEMENTED:` marker and its `handle` body is `Err(crate::scaffolded::Scaffolded::not_implemented("CancelTask"))`.

Why: a client cannot stop a running import task at all, and cannot distinguish "this task already finished" (409, retry pointless) from "no such task" (404) from "cancel accepted, poll for CANCELLED" (200). 501/`NotImplemented` is not a modeled error for this operation, so SDK error handling for ConflictException/ResourceNotFoundException never fires and retry/clean-up logic built on the documented state machine breaks. Teardown paths that cancel in-flight tasks before deleting an agent context also cannot make progress.

Fix: implement the operation's handler, `services/service-com-amazonaws-context-context/src/ops/cancel_task.rs` — look the task up in the service state under its agent context, map its current status onto the documented transition table (PENDING/IN_PROGRESS -> CANCELLING then CANCELLED; CANCELLED/CANCELLING -> returned unchanged; COMPLETED/FAILED -> ConflictException), refuse an unknown agent context or task id with ResourceNotFoundException, return the full task shape on success with a 200, and delete the SCAFFOLDED marker line. A related issue has been filed for the bare stub of this same operation; this issue carries the behavioural contract the implementation must satisfy, and the open issue 20261223T160722Z-context-curation-policy-lifecycle-7-causes-createcurationpolicy-answers.md covers a different resource and does not cover it.

Traces: context.cancel-completed-task-rejected (mismatch).

## Evidence
Expected (AWS, per Smithy doc for CancelTask):
  - CancelTask on a COMPLETED task -> HTTP 409 `ConflictException`, message `Task <taskId> is COMPLETED and cannot be cancelled.`; the task is left COMPLETED with its `updatedAt` and `outputs` unchanged.
  - CancelTask on a freshly started (PENDING/IN_PROGRESS) task -> HTTP 200 with `status` in {CANCELLING, CANCELLED}, settling on CANCELLED.
  - CancelTask with a task id that is not in the agent context -> HTTP 404 `ResourceNotFoundException`, message `No task <taskId> in agent context <agentContextId>.`

Actual (emulator):
  HTTP 501, Error.Code = `NotImplemented`, Error.Message = `operation CancelTask is scaffolded but not implemented in this emulator`.
  Replay assertion: `AssertionError: CancelTask on a COMPLETED task gave 'NotImplemented'` (check_context_cancel_completed_task_rejected.py line 227).
  Source: services/service-com-amazonaws-context-context/src/ops/cancel_task.rs line 4 (`SCAFFOLDED, NOT IMPLEMENTED`) and line 201 (`Err(crate::scaffolded::Scaffolded::not_implemented("CancelTask"))`).

## Steps to Reproduce
1. Opt Glue catalog discovery in, create a Glue database with one table, and create an ingestion role.
2. context:CreateConnection over the Glue catalog scoped to that database, then context:CreateAgentContext mapping that connection; poll GetAgentContext until status is ACTIVE.
3. context:StartTask with inputConfiguration.importVerifiedQueries carrying one SQL document; poll GetTask until status is COMPLETED.
4. Call context:CancelTask(agentContextId=<ac id>, taskId=<the COMPLETED task id>). Observed: 501 `NotImplemented`. Expected: 409 `ConflictException` with `Task <taskId> is COMPLETED and cannot be cancelled.`, and GetTask unchanged afterwards.
5. StartTask three more tasks and call CancelTask on the newest while it is still PENDING/IN_PROGRESS. Expected: 200 with status CANCELLING/CANCELLED, settling on CANCELLED.
6. Call CancelTask with a task id that does not exist (e.g. `task-<random hex>`). Expected: 404 `ResourceNotFoundException` with `No task <taskId> in agent context <agentContextId>.`
