Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.intrinsic-array-contains-null-empty-containers-and-structural-equality-edges stepfunctions.intrinsic-base64-decode-skips-characters-outside-the-alphabet stepfunctions.intrinsic-base64-encode-literal-argument-keeps-escape-sequences stepfunctions.intrinsic-literal-escapes-dropped-by-format-kept-by-base64-encode stepfunctions.intrinsic-bracket-path-arguments-read-non-identifier-field-names stepfunctions.intrinsic-format-inserts-values-verbatim-and-objects-as-key-equals-value stepfunctions.intrinsic-format-non-string-template-renders-as-json-text-then-slot-count-rejected stepfunctions.intrinsic-hash-object-and-array-data-digest-their-text-form stepfunctions.intrinsic-math-random-string-seed-fails-execution-rejected stepfunctions.intrinsic-math-random-truncates-non-integer-bounds-toward-zero stepfunctions.intrinsic-open-escape-backslash-in-literal-rejected stepfunctions.intrinsic-string-to-json-keeps-wide-integers-exact-and-the-last-duplicate-key
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.intrinsic-array-contains-null-empty-containers-and-structural-equality-edges|run#10|AssertionError|assert got == want, f"ArrayContains edges\nexpected: {want!r}\ngot : {got!r}"
Issue-Key: stepfunctions.intrinsic-base64-decode-skips-characters-outside-the-alphabet|run#3|AssertionError|assert done["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.intrinsic-base64-encode-literal-argument-keeps-escape-sequences|run#11|AssertionError|assert out.get(key) == want, (
Issue-Key: stepfunctions.intrinsic-literal-escapes-dropped-by-format-kept-by-base64-encode|run#10|AssertionError|assert raw == _LITERAL, (
Issue-Key: stepfunctions.intrinsic-bracket-path-arguments-read-non-identifier-field-names|run#4|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.intrinsic-format-inserts-values-verbatim-and-objects-as-key-equals-value|run#18|AssertionError|assert output == {"line": expected}, f"rendered {output!r}, expected {{'line': {expected!r}}}"
Issue-Key: stepfunctions.intrinsic-format-non-string-template-renders-as-json-text-then-slot-count-rejected|run#7|AssertionError|assert json.loads(good["output"]) == {"line": text}, (
Issue-Key: stepfunctions.intrinsic-hash-object-and-array-data-digest-their-text-form|run#4|AssertionError|assert got == want, (
Issue-Key: stepfunctions.intrinsic-math-random-string-seed-fails-execution-rejected|run#10|AssertionError|assert got == ("FAILED", "States.Runtime"), (
Issue-Key: stepfunctions.intrinsic-math-random-truncates-non-integer-bounds-toward-zero|run#9|AssertionError|assert done["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.intrinsic-open-escape-backslash-in-literal-rejected|_refusal#6|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: stepfunctions.intrinsic-string-to-json-keeps-wide-integers-exact-and-the-last-duplicate-key|run#18|AssertionError|assert out.get(field) == expected[field], (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# stepfunctions: 10 causes in intrinsic-function and payload-template evaluation — ArrayContains key-order equality, Base64Decode/Encode and literal escaping, bracket paths, Format/Hash object rendering, MathRandom, a 64-path cap AWS does not have, and StringToJson precision

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Ten root causes in the JSONPath-mode intrinsic-function evaluator and the payload-template path engine. They are net-new against the resolved 20261127T221043Z-stepfunctions-9-causes-in-intrinsic-function-evaluation-argument.md, which covers a different set of intrinsics/arity rules and carries none of these replay keys.

Cause 1 of 10: States.ArrayContains compares objects without regard to key order.
AWS: ArrayContains is a structural comparison in which an object whose members are in a different order is NOT equal — reorderedKeys and reorderedPlainKeys are both false, while a reordered ARRAY is also false and a same-order object is true. recorded behavior only.
Emulator: returns true for both reordered-key cases, i.e. it uses an order-insensitive map comparison.
Why: a membership test used to decide whether an item has already been processed reports a false positive, so items are skipped.
Fix: the States.ArrayContains intrinsic's equality predicate.
Traces: stepfunctions.intrinsic-array-contains-null-empty-containers-and-structural-equality-edges.

Cause 2 of 10: States.Base64Decode rejects input containing characters outside the Base64 alphabet instead of skipping them.
AWS: Base64Decode skips characters outside the alphabet, so 'U3R*lcA==', 'U3Rl\r\ncA==' and 'U3Rl cA==' all decode to the same text as 'U3RlcA=='. recorded behavior only.
Emulator: fails the execution with error `States.Runtime` and cause `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). There was an error while evaluating the intrinsic function: States.Base64Decode($.star). Invalid arguments in States.Base64Decode`.
Why: any payload that arrived with embedded whitespace or line breaks — the normal shape of wrapped Base64 — fails the workflow.
Fix: the States.Base64Decode intrinsic.
Traces: stepfunctions.intrinsic-base64-decode-skips-characters-outside-the-alphabet.

Cause 3 of 10: escaped characters inside an intrinsic string literal are unescaped before the literal is used.
AWS: inside an intrinsic argument literal the escape sequences \', \{, \} and \\ denote those characters as WRITTEN — States.Base64Encode of the literal `it\'s \{x\} and \\ back` encodes the backslash-bearing text, while States.Format drops the escapes when interpolating.
Emulator: strips the escapes before encoding, so Base64Encode produces the digest of the unescaped text.
Why: any literal carrying braces, quotes or backslashes (JSON fragments, Windows paths, templates) is silently rewritten before it reaches the function.
Fix: the intrinsic-argument lexer's literal handling, which must keep escapes for Base64Encode while Format consumes them.
Traces: stepfunctions.intrinsic-base64-encode-literal-argument-keeps-escape-sequences, stepfunctions.intrinsic-literal-escapes-dropped-by-format-kept-by-base64-encode.

Cause 4 of 10: bracket-notation paths naming non-identifier fields are not evaluated as intrinsic arguments.
AWS: `$.abc.['def ghi']` is a valid reference path inside an intrinsic argument and reads the member whose name contains a space. recorded behavior only.
Emulator: fails the execution with `States.Runtime` and the cause `... There was an error while evaluating the intrinsic function: States.Format('<{}>', $.abc.['def ghi']). '$.abc.['def ghi']' is not a path this service evaluates: '$.abc.['def ghi']' carries an empty member name` — an emulator-authored sentence.
Why: inputs whose keys contain spaces or punctuation (common for third-party events) cannot be read at all.
Fix: the reference-path parser used for intrinsic arguments.
Traces: stepfunctions.intrinsic-bracket-path-arguments-read-non-identifier-field-names.

Cause 5 of 10: States.Format renders object and array arguments as JSON instead of AWS's key=value text.
AWS: Format interpolates a non-string argument using the service's own text form, in which an object renders as `{k=v, n=null}` and nested values keep their JSON quoting — e.g. `{k=[1,"t-..."]}` — and a non-string TEMPLATE renders as JSON text before the slot count is checked.
Emulator: interpolates `{"k":[1,"t-..."]}` / `{"k":"...","n":null}`, i.e. plain JSON with quoted keys.
Why: every message, subject line or log line built with Format carries different text than on AWS, so consumers that parse it break.
Fix: the States.Format intrinsic's value-to-text rendering.
Traces: stepfunctions.intrinsic-format-inserts-values-verbatim-and-objects-as-key-equals-value, stepfunctions.intrinsic-format-non-string-template-renders-as-json-text-then-slot-count-rejected.

Cause 6 of 10: States.Hash digests the JSON form of an object/array instead of its text form.
AWS: Hash of a structured argument digests the service's text form — {'ledger': 'Q3'} hashes as the text `{ledger=Q3}` (md5 10c7a0a2bff1e33af8f79bd4bf5d55a7). recorded behavior only.
Emulator: digests `{"ledger":"Q3"}`, producing a different digest for every structured input.
Why: content fingerprints computed on AWS and in the emulator never agree, so caches and dedup tables keyed on them miss.
Fix: the States.Hash intrinsic — serialize the argument with the same renderer States.Format uses (cause 5).
Traces: stepfunctions.intrinsic-hash-object-and-array-data-digest-their-text-form.

Cause 7 of 10: States.MathRandom accepts a string seed instead of failing the execution.
AWS: a non-numeric seed fails the execution with error States.Runtime. recorded behavior only.
Emulator: the execution ends SUCCEEDED with output `{"draw":<n>}` and no error.
Why: a definition bug (a seed wired from a string field) is never surfaced; the workflow produces a draw instead of failing.
Fix: the States.MathRandom intrinsic's argument validation.
Traces: stepfunctions.intrinsic-math-random-string-seed-fails-execution-rejected.

Cause 8 of 10: payload templates carrying many paths are refused by a cap AWS does not impose.
AWS: a Parameters/payload template with more than 64 path-bearing members is evaluated normally. recorded behavior only — no such limit appears in the recordings.
Emulator: fails the execution with error `States.ParameterPathFailure` and the emulator-authored cause `the payload template carries more than the 64 paths this service evaluates`, so a wide Parameters block never runs.
Why: any state that projects a wide record (more than 64 `.$` members) fails with an error code AWS never returns here.
Fix: remove the 64-path cap from the payload-template evaluator.
Traces: stepfunctions.intrinsic-math-random-truncates-non-integer-bounds-toward-zero.

Cause 9 of 10: an unterminated backslash escape in an intrinsic literal is accepted at CreateStateMachine.
AWS: a definition whose intrinsic argument literal ends in a lone, unclosed backslash escape is refused by CreateStateMachine with 400 InvalidDefinition. Smithy: CreateStateMachine errors include InvalidDefinition (client, httpError 400).
Emulator: returns 200 with a stateMachineArn, so the malformed definition is created.
Why: the definition fails later at run time (or silently mis-renders) instead of being rejected at deploy time, which is where CI catches it.
Fix: the ASL definition validator's intrinsic-argument lexer.
Traces: stepfunctions.intrinsic-open-escape-backslash-in-literal-rejected.

Cause 10 of 10: States.StringToJson loses integer precision and the duplicate-key rule.
AWS: StringToJson keeps a wide integer exact — '123456789012345678901234567890' stays an integer of that value — and keeps the LAST duplicate key. recorded behavior only.
Emulator: parses it as a float, yielding ('float', '1.2345678901234568e+29').
Why: ids and amounts carried as wide integers are corrupted the moment they pass through StringToJson.
Fix: the States.StringToJson intrinsic's JSON number parsing.
Traces: stepfunctions.intrinsic-string-to-json-keeps-wide-integers-exact-and-the-last-duplicate-key.

## Evidence
Cause 1 — expected {'reorderedKeys': False, 'reorderedPlainKeys': False, ...}; got {'reorderedKeys': True, 'reorderedPlainKeys': True, ...} (all other edges matched).
Cause 2 — {'plain': 'U3RlcA==', 'star': 'U3R*lcA==', 'crlf': 'U3Rl\r\ncA==', 'space': 'U3Rl cA=='} must all decode; got FAILED / States.Runtime / "... There was an error while evaluating the intrinsic function: States.Base64Decode($.star). Invalid arguments in States.Base64Decode".
Cause 3 — Base64Encode of the literal `it\'s \{x\} and \\ back` expected 'aXRcJ3MgXHt4XH0gYW5kIFxcIGJhY2s=', got 'aXQncyB7eH0gYW5kIFwgYmFjaw=='; and Base64Encode of a literal encoded "it's {braced} a\\b, c" where the literal as written was wanted.
Cause 4 — got FAILED / States.Runtime / "... States.Format('<{}>', $.abc.['def ghi']). '$.abc.['def ghi']' is not a path this service evaluates: ... carries an empty member name"; expected the member to be read.
Cause 5 — rendered {'line': 'run-...|{}|it\'s|a\\b|{"k":[1,"t-..."]}'}, expected {'line': 'run-...|{}|it\'s|a\\b|{k=[1,"t-..."]}'}; object argument rendered '{"line":"v={\\"k\\":\\"...\\",\\"n\\":null}"}' instead of 'v={k=..., n=null}'.
Cause 6 — {'ledger': 'Q3'} expected md5 10c7a0a2bff1e33af8f79bd4bf5d55a7 / sha256 f87fbdbd5c4b9b4e7571001c1670518d86bb09432b014f94e21ca127fbf4bf36 (the text '{ledger=Q3}'); got md5 a9e8ecf9bbdb174c161f8e46b6a82e3a / sha256 c4ae6fa6db870de400bad6640b94c8b49c94159e74f0f6b9fc05a699b7ec5b6f.
Cause 7 — string seed ended ('SUCCEEDED', None) with output '{"draw":3}'; expected FAILED with States.Runtime.
Cause 8 — got FAILED / 'States.ParameterPathFailure' / 'the payload template carries more than the 64 paths this service evaluates'; expected the draws to succeed.
Cause 9 — CreateStateMachine returned 200 {'stateMachineArn': 'arn:aws:states:<region>:<account>:stateMachine:<name>'}; expected a 400 InvalidDefinition refusal.
Cause 10 — StringToJson('123456789012345678901234567890') gave ('float', '1.2345678901234568e+29'), expected ('int', '123456789012345678901234567890').

## Steps to Reproduce
1. CreateStateMachine (JSONPath query language) with a Pass state whose Parameters exercise the intrinsic under test: States.ArrayContains over objects with reordered keys; States.Base64Decode('U3R*lcA=='); States.Base64Encode of a literal containing \\', \\{, \\} and \\\\; States.Format('<{}>', $.abc.['def ghi']); States.Format with an object argument; States.Hash of an object; States.MathRandom with a string seed; a Parameters block with more than 64 '.$' members; a literal ending in a lone backslash escape; States.StringToJson('123456789012345678901234567890').
2. For cause 9 observe the CreateStateMachine response code; for the rest StartExecution and read DescribeExecution status/error/cause/output.
