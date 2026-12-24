Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda-core.create-runtime-taken-name-rejected-while-active-and-pending-deletion
Issue-Shape-Id: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Key: lambda-core.create-runtime-taken-name-rejected-while-active-and-pending-deletion|run#10|AssertionError|assert message == "Runtime already exists", f"taken-name refusal message was {message!r}"
Issue-Finder-Service: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Trace-Services: com.amazonaws.lambdacore#LambdaCoreApiService
Issue-Commit: 52b6a3069ce3ad2abf3e0cc1ecb444bc53e0a9b1

# lambda-core CreateRuntime: taken-name conflict is refused with the emulator's own sentence instead of AWS's fixed "Runtime already exists" message

> _Note: this issue was identified against the code base at commit `52b6a3069ce3ad2abf3e0cc1ecb444bc53e0a9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRuntime

## Description
One net-new root cause on lambda-core CreateRuntime, grounded in behavioral check lambda-core.create-runtime-taken-name-rejected-while-active-and-pending-deletion.

Cause 1 of 1: the ResourceConflictException message for a runtime Name that is already held is not AWS's message.

AWS: Smithy (com.amazonaws.lambdacore) CreateRuntime models ResourceConflictException with httpError 409 and members Type/Message; CreateRuntime.Name -> RuntimeName is @required, @length(min:2,max:128), @pattern ^[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]$ and documented as unique within the account and Region. The model does not state the message text, so this is recorded behavior only: the recorded service refuses a create whose Name is already held — whether the holder is ACTIVE or PENDING_DELETION — with HTTP 409, Error.Code ResourceConflictException and Error.Message exactly "Runtime already exists". The ENTIRE message is fixed text: it has no variable part, and in particular it does NOT echo the requested name, an ARN, the holder's state, or the scope ("in this account"/Region).

Emulator: returns the right status and the right code (ResourceConflictException), but the message is a sentence the emulator composes itself — of the shape "A runtime with name '<name>' already exists in this account", where <name> is the Name taken verbatim from the request and "A runtime with name '...' already exists in this account" is the emulator's own fixed template. The replayed check observed "A runtime with name 'sim2real-behav-rtdup-3be52270b9b9' already exists in this account" (the quoted name is that run's generated value, not part of the requirement). Both the ACTIVE-holder and the PENDING_DELETION-holder refusals in the check produce the same wrong sentence, so the single message builder is the whole cause.

Why: a client or negative test that matches the documented refusal text — or that logs/surfaces it to a user — sees a string AWS never emits, so duplicate-name handling that keys on the message does not fire. The emulator additionally leaks the requested resource name and an account-scope claim into a message AWS deliberately keeps value-free, which makes the emulator's refusal distinguishable from the real one by any consumer that compares message bodies.

Fix: the runtime duplicate-name refusal payload builder in state, not the CreateRuntime handler's conflict detection (which correctly detects the collision and correctly classifies it as ResourceConflictException). The builder must emit AWS's fixed sentence for the runtime resource. Note that the open issue 20261217T022912Z-lambda-core-runtime-apis-refusals-aws-makes-are.md covers CreateRuntime's 400 InvalidParameterValueException validation-clause ORDERING and the DeprecationDate calendar check, and 20261023T022015Z-lambda-core-admits-requests-aws-refuses-and-misclassifies.md covers the NETWORK CONNECTOR operations; neither carries this 409 conflict-message cause.

Traces: lambda-core.create-runtime-taken-name-rejected-while-active-and-pending-deletion.

## Evidence
Behavioral suite replay against the emulator built from this checkout (36/44 passed, 81.8%).

[mismatch] lambda-core.create-runtime-taken-name-rejected-while-active-and-pending-deletion
  AssertionError: taken-name refusal message was "A runtime with name 'sim2real-behav-rtdup-3be52270b9b9' already exists in this account"
  at check_lambda_core_create_runtime_taken_name_rejected_while_active_and_pending_deletion.py:72
  assertion: assert message == "Runtime already exists"

Expected (recorded AWS): HTTP 409, Error.Code = "ResourceConflictException", Error.Message = "Runtime already exists" (all fixed text, no variable parts).
Actual (emulator): HTTP 409, Error.Code = "ResourceConflictException" (both correct), Error.Message = "A runtime with name '<Name from the request>' already exists in this account".

The check reached line 72, i.e. the FIRST (ACTIVE-holder) refusal; the second assertion at line 664 for the PENDING_DELETION holder asserts the same expected text against the same builder.

Source of the diverging text in the checkout: state::runtime::duplicate_name — services/service-com-amazonaws-lambdacore-lambdacoreapiservice/src/state/runtime.rs:243-256, which formats "A {resource} with name '{name}' already exists {scope}" with scope = "in this account"; called from the CreateRuntime handler at services/service-com-amazonaws-lambdacore-lambdacoreapiservice/src/ops/create_runtime.rs:212-219.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite().
2. Against the emulator: CreateRuntime with a fresh, pattern-valid Name (e.g. POST /2026-10-01/runtimes with Name=<name>, Description="first holder of <name>"); poll GetRuntime until State == ACTIVE.
3. Call CreateRuntime again with the SAME Name but a different Description (so it is not an @idempotent retry).
4. Observe HTTP 409 / ResourceConflictException (correct) with Error.Message "A runtime with name '<name>' already exists in this account" instead of AWS's fixed "Runtime already exists".
5. DeleteRuntime(RuntimeName=<name>, RecoveryWindowInDays=7); poll GetRuntime until State == PENDING_DELETION, then repeat step 3 — the same non-AWS sentence is returned for the pending-deletion holder.
