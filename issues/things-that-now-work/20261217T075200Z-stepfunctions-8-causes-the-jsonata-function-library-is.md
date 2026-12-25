Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.jsonata-hash-algorithm-from-assigned-variable-matches-digest stepfunctions.jsonata-hash-algorithm-outside-documented-set-rejected stepfunctions.jsonata-hash-numeric-algorithm-fails-execution-rejected stepfunctions.jsonata-parse-decodes-escapes-into-a-navigable-value stepfunctions.jsonata-parse-keeps-a-one-element-array-and-raw-unicode-text stepfunctions.jsonata-partition-negative-chunk-size-rejected stepfunctions.jsonata-partition-string-chunk-size-fails-execution-rejected stepfunctions.jsonata-partition-zero-chunk-size-yields-undefined-rejected stepfunctions.jsonata-range-boolean-step-fails-execution-rejected stepfunctions.jsonata-exists-is-true-for-a-function-reference stepfunctions.jsonata-replace-function-replacement-reads-match-text-and-groups stepfunctions.jsonata-replace-regex-group-references-and-escaped-dollar stepfunctions.jsonata-distinct-hands-back-a-function-argument-still-callable stepfunctions.jsonata-distinct-with-a-second-argument-is-caught-as-a-signature-error-rejected stepfunctions.jsonata-function-value-as-a-pass-output-field-fails-the-execution-rejected stepfunctions.jsonata-to-millis-non-string-picture-fails-execution-rejected stepfunctions.jsonata-now-empty-and-unicode-pictures-format-the-live-instant stepfunctions.jsonata-now-numeric-timezone-fails-execution-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.jsonata-hash-algorithm-from-assigned-variable-matches-digest|run#3|AssertionError|assert done["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-hash-algorithm-outside-documented-set-rejected|run#4|AssertionError|assert good["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-hash-numeric-algorithm-fails-execution-rejected|run#5|AssertionError|assert hashed["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-parse-decodes-escapes-into-a-navigable-value|run#13|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-parse-keeps-a-one-element-array-and-raw-unicode-text|run#7|AssertionError|assert done["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-partition-negative-chunk-size-rejected|run#4|AssertionError|assert ok["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-partition-string-chunk-size-fails-execution-rejected|run#5|AssertionError|assert ok["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-partition-zero-chunk-size-yields-undefined-rejected|run#10|AssertionError|assert ok["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-range-boolean-step-fails-execution-rejected|run#4|AssertionError|assert control["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-exists-is-true-for-a-function-reference|run#9|AssertionError|assert done["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-replace-function-replacement-reads-match-text-and-groups|run#4|AssertionError|assert done["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-replace-regex-group-references-and-escaped-dollar|run#4|AssertionError|assert done["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-distinct-hands-back-a-function-argument-still-callable|run#9|AssertionError|assert done["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-distinct-with-a-second-argument-is-caught-as-a-signature-error-rejected|run#10|AssertionError|assert json.loads(control["output"]) == {"result": ["k", "q", "z"]}, (
Issue-Key: stepfunctions.jsonata-function-value-as-a-pass-output-field-fails-the-execution-rejected|run#10|AssertionError|assert json.loads(control["output"]) == {"result": "function"}, (
Issue-Key: stepfunctions.jsonata-to-millis-non-string-picture-fails-execution-rejected|run#4|AssertionError|assert good["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.jsonata-now-empty-and-unicode-pictures-format-the-live-instant|run#22|AssertionError|assert out["blank"] == "", f"$now('') gave {out['blank']!r}, expected the empty string"
Issue-Key: stepfunctions.jsonata-now-numeric-timezone-fails-execution-rejected|run#8|AssertionError|assert out["offset"] == "-05:00", f"[Z01:01] in zone -0500 rendered {out['offset']!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# stepfunctions: 8 causes — the JSONata function library is missing $hash/$parse/$partition/$range, refuses regex literals and $distinct outright, and ignores $now/$toMillis picture strings

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Eight distinct root causes in the Step Functions JSONata evaluator's built-in function registry. All eight are net-new relative to the open issue 20261127T221043Z-stepfunctions-10-causes-the-jsonata-evaluator-is-missing.md (which owns a different set of replay keys) and to the resolved 20261127T221043Z-stepfunctions-10-causes-in-jsonata-evaluation-semantics-and.md; neither carries the check ids listed here.

Cause 1 of 8: $hash is not a callable function.
AWS: Step Functions' JSONata dialect provides $hash(data, algorithm) returning the lowercase hex digest of the UTF-8 bytes of `data`. recorded behavior only — Smithy models the ASL program as the opaque CreateStateMachine.definition string (target Definition, @length 1..1048576), so the function set is not in the model. The recordings show $hash evaluating for a literal algorithm, for an algorithm read from $states.input, and for an algorithm bound by Assign; only an algorithm outside the documented set fails, and then as a JSONata evaluation error about the argument, not about the function itself.
Emulator: EVERY $hash call fails the execution with status FAILED, error `States.QueryEvaluationError` and cause `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). The JSONata expression '<expression>' specified for the field '<field>' threw an error during evaluation. T1006: Attempted to invoke a non-function`. Fixed text: everything outside the angle brackets, including the literal `T1006: Attempted to invoke a non-function`; variable parts: the state name, the event id, the expression and the field path, all taken from the definition and the run. The emulator emits this even for $hash($states.input.text, 'MD5').
Why: a workflow that fingerprints a payload before writing it can never run — the state machine is created, then every execution fails, so idempotency keys, content hashes and dedup ids are unobtainable.
Fix: the JSONata evaluator's built-in function registry — register $hash and implement MD5/SHA-1/SHA-256/SHA-384/SHA-512 over the UTF-8 encoding of the subject.
Traces: stepfunctions.jsonata-hash-algorithm-from-assigned-variable-matches-digest, stepfunctions.jsonata-hash-algorithm-outside-documented-set-rejected, stepfunctions.jsonata-hash-numeric-algorithm-fails-execution-rejected.

Cause 2 of 8: $parse is not a callable function.
AWS: $parse(text) deserializes JSON text into a navigable value; escapes are decoded, a one-element array stays an array, and raw Unicode text round-trips. recorded behavior only.
Emulator: every $parse call fails with `States.QueryEvaluationError` and the same `... threw an error during evaluation. T1006: Attempted to invoke a non-function` cause.
Why: any workflow that reads a JSON string out of a queue/record field and navigates it is dead on arrival.
Fix: the JSONata evaluator's built-in function registry — register $parse.
Traces: stepfunctions.jsonata-parse-decodes-escapes-into-a-navigable-value, stepfunctions.jsonata-parse-keeps-a-one-element-array-and-raw-unicode-text.

Cause 3 of 8: $partition is not a callable function.
AWS: $partition(array, size) splits an array into chunks of `size`; a valid positive integer size evaluates, and the documented edges (negative, zero, non-numeric size) each have their own outcome. recorded behavior only.
Emulator: every $partition call — including $partition([1,2,3,4,5], 2) with literal arguments — fails with `States.QueryEvaluationError` and `... T1006: Attempted to invoke a non-function`, so the positive control in each edge check never runs.
Why: batching a list before a Map state is impossible; the execution fails instead of iterating.
Fix: the JSONata evaluator's built-in function registry — register $partition.
Traces: stepfunctions.jsonata-partition-negative-chunk-size-rejected, stepfunctions.jsonata-partition-string-chunk-size-fails-execution-rejected, stepfunctions.jsonata-partition-zero-chunk-size-yields-undefined-rejected.

Cause 4 of 8: $range is not a callable function.
AWS: $range(start, end, step) yields the sequence; a numeric step evaluates. recorded behavior only.
Emulator: $range(0, 6, <numeric step>) fails with `States.QueryEvaluationError` and `... T1006: Attempted to invoke a non-function`.
Why: counter/fan-out generation fails the execution.
Fix: the JSONata evaluator's built-in function registry — register $range.
Traces: stepfunctions.jsonata-range-boolean-step-fails-execution-rejected.

Cause 5 of 8: regular-expression literals are refused instead of evaluated.
AWS: JSONata regex literals (/pattern/) are first-class values and are accepted wherever a matcher is taken — $contains, $exists, $replace with a string or a function replacement, and group back-references such as '$3/$2/$1'. recorded behavior only.
Emulator: any expression containing a regex literal fails the execution with error `States.QueryEvaluationError` and an emulator-authored cause of the form `'<expression>' uses a regular-expression literal, whose cost this emulator cannot bound, so it was not evaluated` — a sentence AWS never sends, and one that does not even carry the `An error occurred while executing the state ...` preamble AWS puts on every query-evaluation cause.
Why: every pattern-matching workflow fails, and the failure text is unparseable by anything written against AWS.
Fix: the JSONata evaluator — evaluate regex literals (bound the cost internally if needed) rather than refusing the whole expression.
Traces: stepfunctions.jsonata-exists-is-true-for-a-function-reference, stepfunctions.jsonata-replace-function-replacement-reads-match-text-and-groups, stepfunctions.jsonata-replace-regex-group-references-and-escaped-dollar.

Cause 6 of 8: $distinct is refused instead of evaluated.
AWS: $distinct(arg) returns first occurrences by deep equality for an array, returns a non-array argument unchanged, and is itself a function value that can be passed around ($type($distinct($uppercase)) evaluates). recorded behavior only.
Emulator: any expression mentioning $distinct fails with `States.QueryEvaluationError` and the emulator-authored cause `'<expression>' uses $distinct, whose cost this emulator cannot bound, so it was not evaluated` — again with no `An error occurred while executing the state ...` preamble.
Why: de-duplication fails the execution, and a Catch that names States.QueryEvaluationError receives emulator prose instead of AWS's cause.
Fix: the JSONata evaluator's built-in function registry — evaluate $distinct.
Traces: stepfunctions.jsonata-distinct-hands-back-a-function-argument-still-callable, stepfunctions.jsonata-distinct-with-a-second-argument-is-caught-as-a-signature-error-rejected, stepfunctions.jsonata-function-value-as-a-pass-output-field-fails-the-execution-rejected.

Cause 7 of 8: $toMillis ignores its picture-string argument.
AWS: $toMillis(timestamp, picture) parses the timestamp according to the picture (e.g. '[D01]/[M01]/[Y0001]') and returns the epoch milliseconds. recorded behavior only.
Emulator: the two-argument form returns nothing, so the execution fails with `States.QueryEvaluationError` and cause `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). The JSONata expression '<expression>' specified for the field '<field>' returned nothing (undefined).`
Why: parsing a non-ISO date out of an input field is impossible; the workflow fails rather than producing a timestamp.
Fix: the JSONata evaluator's $toMillis implementation — honour the XPath-style picture argument.
Traces: stepfunctions.jsonata-to-millis-non-string-picture-fails-execution-rejected.

Cause 8 of 8: $now ignores its picture and timezone arguments.
AWS: $now(picture) and $now(picture, timezone) format the live instant per the picture — an empty picture yields the empty string, '[Y0001]-[M01]-[D01]' yields a date-only string, a seconds-precision picture drops the milliseconds, and a timezone offset shifts the rendered value. recorded behavior only.
Emulator: $now always returns the full default ISO-8601 instant `<YYYY>-<MM>-<DD>T<hh>:<mm>:<ss>.<mmm>Z` regardless of the arguments, so an empty picture yields that instant instead of '', a date-only picture yields that instant instead of the date, and a numeric/offset timezone is ignored instead of shifting or failing.
Why: any output field formatted from $now carries the wrong text; downstream consumers that key on a date-only string or a seconds stamp mis-parse it.
Fix: the JSONata evaluator's $now implementation — apply the picture/timezone arguments.
Traces: stepfunctions.jsonata-now-empty-and-unicode-pictures-format-the-live-instant, stepfunctions.jsonata-now-numeric-timezone-fails-execution-rejected.

## Evidence
Cause 1 — expected: $hash evaluates. Got: FAILED / States.QueryEvaluationError / "An error occurred while executing the state 'Digest' (entered at the event id #2). The JSONata expression '$hash($states.input.text, 'MD5')' specified for the field 'Output/MD5' threw an error during evaluation. T1006: Attempted to invoke a non-function".
Cause 2 — got: "...The JSONata expression '$parse($states.input.text)' specified for the field 'Output/value' threw an error during evaluation. T1006: Attempted to invoke a non-function".
Cause 3 — got: "...The JSONata expression '$partition([1,2,3,4,5], 2)' specified for the field 'Output/r0' threw an error during evaluation. T1006: Attempted to invoke a non-function".
Cause 4 — got: "...The JSONata expression '$range(0, 6, $states.input.step)' specified for the field 'Output/evens' threw an error during evaluation. T1006: Attempted to invoke a non-function".
Cause 5 — got: FAILED / States.QueryEvaluationError / "'$replace($states.input.dates, /(\\d+)-(\\d+)-(\\d+)/, '$3/$2/$1')' uses a regular-expression literal, whose cost this emulator cannot bound, so it was not evaluated"; also "'$exists(/re+lay/)' uses a regular-expression literal, ...". Expected: the expressions evaluate.
Cause 6 — got: "'$distinct($states.input.labels)' uses $distinct, whose cost this emulator cannot bound, so it was not evaluated"; and a Catch output of '{"caught":{"Error":"States.QueryEvaluationError","Cause":"\'$distinct($states.input.items)\' uses $distinct, ..."}}'. Expected: $distinct evaluates; the one-argument form is not an error at all.
Cause 7 — got: "...The JSONata expression '$toMillis('13/04/2020', '[D01]/[M01]/[Y0001]')' specified for the field 'Output/r0' returned nothing (undefined)." Expected: the epoch milliseconds.
Cause 8 — got: $now('') => '2026-12-17T07:37:30.144Z' (expected the empty string); $now('[Y0001]-[M01]-[D01]') => '2026-12-17T07:34:46.798Z' (expected a date-only string); a seconds picture => '...T07:29:02.775Z' (expected a seconds-precision stamp); '[Z01:01]' with zone -0500 => the unshifted default instant. (Dates/ids above are one run's values; only the shape is the requirement.)

## Steps to Reproduce
1. CreateStateMachine with QueryLanguage JSONata and a Pass/Task state whose Output field holds the expression under test, e.g. {"digest": "{% $hash($states.input.text, 'MD5') %}"}, {% $parse($states.input.text) %}, {% $partition([1,2,3,4,5], 2) %}, {% $range(0, 6, 2) %}, {% $replace($states.input.text, /[a-z]+/, 'x') %}, {% $distinct($states.input.labels) %}, {% $toMillis('13/04/2020', '[D01]/[M01]/[Y0001]') %} or {% $now('[Y0001]-[M01]-[D01]') %}.
2. StartExecution with a matching input and poll DescribeExecution until terminal.
3. Observe status FAILED with States.QueryEvaluationError instead of SUCCEEDED (causes 1-7), or a SUCCEEDED run whose output carries the unformatted default instant (cause 8).
