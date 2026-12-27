Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonata-single-zero-or-many-matches-fails-execution-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonata-single-zero-or-many-matches-fails-execution-rejected|run#9|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: a8a3f3ef427dd30cae53c7f2885cd32fae0d4e44

# stepfunctions: the JSONata $single no-match evaluation error prefixes AWS's D3139 text with an extra "No values matched the predicate.: " sentence

> _Note: this issue was identified against the code base at commit `a8a3f3ef427dd30cae53c7f2885cd32fae0d4e44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Cause 1 of 1: the JSONata error text reported for `$single(...)` with zero matching elements is not AWS's D3139 message.

AWS: in a JSONata-mode state, an expression that throws during evaluation fails the execution with error `States.QueryEvaluationError` and a cause of the fixed form `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). The JSONata expression '<expression>' specified for the field '<FieldPath>' threw an error during evaluation. <CODE>: <text>`, where `<CODE>: <text>` is the JSONata error verbatim. recorded behavior only — Smithy models the ASL program as the opaque `CreateStateMachine.definition` string, so neither the function set nor the error catalogue is in the model; the recording shows the JSONata error for `$single` over a predicate that matches nothing as code `D3139` with the text `The $single() function expected exactly 1 matching result.  Instead it matched 0.` (fixed text, including the two spaces before "Instead"; the only variable part of this class of message is the matched count, 0 here, taken from the evaluation). The sibling case — more than one match — is code `D3138` with `The $single() function expected exactly 1 matching result.  Instead it matched more.`

Emulator: everything around the message is right — the execution ends FAILED with `States.QueryEvaluationError`, carries no output, emits exactly one EvaluationFailed event naming state `Pick` and location `Output/line`, does not emit PassStateExited, ends the history with ExecutionFailed, and the cause matches AWS's preamble and names the same state and field. Only the JSONata error text diverges: the emulator serves code `D3139` with the text `No values matched the predicate.: The $single() function expected exactly 1 matching result.  Instead it matched 0.` — AWS's sentence prefixed with an emulator-authored `No values matched the predicate.: ` clause that AWS never sends. Because the run stops at this assertion, the many-match D3138 case in the same check is never graded; the same prefixing defect plausibly affects it too.

This is net-new relative to the open issue 20261217T075200Z-stepfunctions-8-causes-the-jsonata-function-library-is.md (missing $hash/$parse/$partition/$range, refused regex literals and $distinct, ignored $now/$toMillis pictures) and to 20261217T191323Z-stepfunctions-jsonata-numeric-results-are-rounded-to-14.md; neither carries this check id, and here `$single` itself evaluates correctly — the single-match run SUCCEEDS with the right output.

Why: a client that catches `States.QueryEvaluationError` and parses the cause to recover the JSONata code and message — e.g. to distinguish "nothing matched" (D3139) from "too many matched" (D3138), or to surface the engine's message to an operator — reads a message that does not match the JSONata catalogue. Anything keying on the exact text (log assertions, alarm filters, error-mapping tables written against AWS) misses, and the injected clause makes the cause unparseable by a reader that expects `<CODE>: <text>` to be the engine's own text.

Fix: the JSONata evaluator's error formatting for `$single` (the place where the evaluation error is turned into the `<CODE>: <text>` tail of the QueryEvaluationError cause) — emit the JSONata catalogue text alone, with no added prefix clause, for both D3139 (no match) and D3138 (more than one match).

Traces: stepfunctions.jsonata-single-zero-or-many-matches-fails-execution-rejected.

## Evidence
Check stepfunctions.jsonata-single-zero-or-many-matches-fails-execution-rejected, assertion in run():

  assert got == ("D3139", "The $single() function expected exactly 1 matching result.  Instead it matched 0.")
  AssertionError: $single with no match raised ('D3139', 'No values matched the predicate.: The $single() function expected exactly 1 matching result.  Instead it matched 0.')

Expected (AWS) cause tail: `... threw an error during evaluation. D3139: The $single() function expected exactly 1 matching result.  Instead it matched 0.`
Actual (emulator) cause tail: `... threw an error during evaluation. D3139: No values matched the predicate.: The $single() function expected exactly 1 matching result.  Instead it matched 0.`

Fixed text: `The $single() function expected exactly 1 matching result.  Instead it matched 0.` (and `... Instead it matched more.` for D3138). Variable parts of the surrounding cause: the state name, the event id, the expression and the field path, all taken from the definition and the run. The extra leading `No values matched the predicate.: ` is emulator-authored and has no counterpart in AWS's message.

Everything else in the check matched: FAILED / States.QueryEvaluationError, no output, one EvaluationFailed event with state 'Pick' and location 'Output/line', no PassStateExited, history ending in ExecutionFailed, and a SUCCEEDED single-match run whose output was {"line": {"sku": "bo-7", "qty": 5}}.

## Steps to Reproduce
1. CreateStateMachine (type STANDARD) with QueryLanguage JSONata and one Pass state:
   {"Pick": {"Type": "Pass", "Output": {"line": "{% $single($states.input.lines, function($l) { $l.sku = $states.input.sku }) %}"}, "End": true}}
2. StartExecution with an input whose predicate matches nothing, e.g. {"sku": "zz-0", "lines": [{"sku": "ap-1", "qty": 2}, {"sku": "bo-7", "qty": 5}, {"sku": "ap-1", "qty": 9}]}, and poll DescribeExecution until terminal.
3. Read the `cause` of the FAILED execution (and the EvaluationFailed event in GetExecutionHistory): the JSONata tail reads `D3139: No values matched the predicate.: The $single() function expected exactly 1 matching result.  Instead it matched 0.` instead of `D3139: The $single() function expected exactly 1 matching result.  Instead it matched 0.`
4. Repeat with an input whose predicate matches twice (sku "ap-1") and check the D3138 text the same way.
