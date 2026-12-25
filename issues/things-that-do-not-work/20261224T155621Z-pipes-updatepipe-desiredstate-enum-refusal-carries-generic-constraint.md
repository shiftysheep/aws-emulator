Issue-Source: trace-sweep-divergence
Issue-Trace: pipes-update-pipe-desired-state-enum-edges
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipes-update-pipe-desired-state-enum-edges
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|UpdatePipe|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 225abbf2c3bd477bdfb0bdd3336fc0ee1790b0b6

# pipes: UpdatePipe DesiredState enum refusal carries generic constraint-engine text instead of the service enum message

> _Note: this issue was identified against the code base at commit `225abbf2c3bd477bdfb0bdd3336fc0ee1790b0b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePipe

## Description
One root cause. The emulator refuses an out-of-set UpdatePipe.DesiredState with the correct HTTP status (400) and the correct error code (ValidationException), but serialises a message written by its own generic constraint checker rather than the message the pipes service sends for an enum-membership violation.

Cause 1 of 1: UpdatePipe's DesiredState enum refusal uses the generic 'N validation error detected' sentence instead of the service's enum form.
AWS: Smithy com.amazonaws.pipes#RequestedPipeState is a string enum whose values are exactly ["RUNNING", "STOPPED"], and UpdatePipe.DesiredState targets it; UpdatePipe models com.amazonaws.pipes#ValidationException (errorKind client, httpError 400, members message + fieldList). A DesiredState outside that set is refused with HTTP 400 / ValidationException whose message is the constraint-engine enum form:
  [instance value ("<value>") not found in enum (possible values: ["RUNNING","STOPPED"])]
Its FIXED text is `[instance value ("`, then `") not found in enum (possible values: [`, then `])]`; the only VARIABLE part is <value>, the rejected value taken verbatim from the request. The possible-values list is not a per-run value either: it is the member's modelled enum, rendered as double-quoted values joined by commas with no spaces, in model order.
Emulator: returns HTTP 400 and ValidationException (both correct) but the message is the generic shape-validation sentence `1 validation error detected: Value '<value>' at 'desiredState' failed to satisfy constraint: Member must satisfy enum value set: [RUNNING, STOPPED]` — a different dialect entirely: a leading error count, a member-path clause, and the allowed values rendered unquoted and space-separated.
Why: the error message is part of the contract for this error class. A client that matches the service's enum message, or that parses the allowed values out of it to show the caller what it may send, does not recognise the emulator's sentence — it sees an unmatched error and either surfaces raw text or treats a well-understood 400 as an unknown failure. Retry/validation wrappers keyed on the message text break.
Fix: the UpdatePipe input validator's enum check and the shared pipes ValidationException message renderer — an enum-membership violation must be rendered in the service's `[instance value (...) not found in enum (possible values: [...])]` form from the member's modelled enum, not routed through the generic 'validation error detected' renderer.
Related: the open issue 20261218T201616Z-pipes-validation-refusals-carry-generic-constraint-engine-text.md describes this same fault as its Cause 4, but it does NOT carry this fixture step's replay key: its Issue-Trace-Ids list bare fixture ids (`pipes-update-pipe-desired-state-enum-edges`) with no `#step` half, so the replay pointer does not bind to this cluster and the replay report shows it unowned. This issue exists to carry that key, and closing it should be coordinated with that issue.
Traces: pipes-update-pipe-desired-state-enum-edges#task#1 and #task#2 (same cluster, divergence_key service=pipes|UpdatePipe|status=400->400|keys=$.message).

## Evidence
Replay of fixture pipes-update-pipe-desired-state-enum-edges, step task#1 (UpdatePipe with DesiredState outside the modelled enum, recorded as 'PAUSED'):
  expected_status 400, actual_status 400 (match)
  error code ValidationException (match)
  $.message: value_mismatch
    expected: [instance value ("PAUSED") not found in enum (possible values: ["RUNNING","STOPPED"])]
    actual:   1 validation error detected: Value 'PAUSED' at 'desiredState' failed to satisfy constraint: Member must satisfy enum value set: [RUNNING, STOPPED]
In the expected message, `[instance value ("`, `") not found in enum (possible values: [`, `])]` is fixed text; 'PAUSED' is the value from the request; "RUNNING","STOPPED" is the modelled enum of com.amazonaws.pipes#RequestedPipeState (smithy_query shape RequestedPipeState -> values [RUNNING, STOPPED]), not a recorded constant.
Affected steps in this cluster (affected_count 2): pipes-update-pipe-desired-state-enum-edges#task#1, pipes-update-pipe-desired-state-enum-edges#task#2.
Model citation: Smithy UpdatePipe.DesiredState -> com.amazonaws.pipes#RequestedPipeState (values RUNNING, STOPPED); error com.amazonaws.pipes#ValidationException (httpError 400, members message, fieldList).

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreatePipe to create a pipe, then call UpdatePipe on it with DesiredState set to a value outside the modelled enum (the fixture uses 'PAUSED').
3. Observe the 400 ValidationException and read Error.Message: the emulator returns "1 validation error detected: Value 'PAUSED' at 'desiredState' failed to satisfy constraint: Member must satisfy enum value set: [RUNNING, STOPPED]" instead of '[instance value ("PAUSED") not found in enum (possible values: ["RUNNING","STOPPED"])]'.
4. Re-replay fixture pipes-update-pipe-desired-state-enum-edges steps task#1 and task#2 to confirm the fix.
