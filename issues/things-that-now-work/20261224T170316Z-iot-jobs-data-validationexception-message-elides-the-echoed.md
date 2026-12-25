Issue-Source: trace-sweep-divergence
Issue-Trace: iotjobsdata-command-execution-length-edges
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotjobsdata-command-execution-length-edges
Issue-Shape-Id: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Key: iot-jobs-data|StartCommandExecution|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Trace-Services: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: 3d1bc811d433ef12db255db4fac515035bc7b186

# iot-jobs-data: ValidationException message elides the echoed value at 256 bytes instead of stating it in full

> _Note: this issue was identified against the code base at commit `3d1bc811d433ef12db255db4fac515035bc7b186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCommandExecution

## Description
Cause 1 of 1: a modeled @length refusal whose offending value is longer than 256 bytes is answered with a message that TRUNCATES the echoed value and appends an elision marker, where AWS states the whole value the request sent (fixture iotjobsdata-command-execution-length-edges, step task#7).

AWS: Smithy `StartCommandExecution` (POST /command-executions, success 200) declares the client-input refusal `ValidationException` (httpError 400). Its length-constrained input members are `targetArn` (TargetArn, @length min 0 max 2048, @required), `clientToken` (ClientRequestTokenV2, @length 1..64, @pattern ^[\x21-\x7E]+$) and the `parameters` map's key shape `CommandParameterName` (@length 1..192, @pattern ^[.$a-zA-Z0-9_-]+$). For a member over its modeled maximum AWS answers HTTP 400 with `__type` `ValidationException` and the counted-envelope message whose FIXED text is `<N> validation error(s) detected: Value '` + `' at '` + `' failed to satisfy constraint: Member must have length less than or equal to ` and whose VARIABLE parts come from the request and the model: N is the number of violations, the quoted value is the member's value AS SENT, the quoted path is the dotted lowerCamel member path, and the bound is that member's modeled maximum. The recorded response for this step is exactly that: HTTP 400 with `$.message` opening `1 validation error detected: Value '` followed by the request's over-long value — a repeated-'t' string — stated in FULL, with no truncation and no byte-count marker. Hypothesis (the recording's path segment is beyond the captured prefix of the diff): the violated member is `targetArn`, the only member of this input whose over-long edge value in a length-edge fixture exceeds 256 bytes, and the value is 't' x 2049 against the 2048 maximum; the requirement below does not depend on which member it is.

Emulator: the status and the error shape are right — replay reports expected 400 / actual 400 and the only diverging key is `$.message` — but the emulator's message states a TRUNCATED value. The shared constraint-validation walk the framework runs ahead of this handler caps every echoed value at 256 bytes and renders anything longer as the first 256 bytes plus the literal suffix `... [<len> bytes]`, so the clause reads `Value '<256 chars>... [2049 bytes]' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>` instead of quoting the value the caller sent. The elision is applied where the violation is CONSTRUCTED, so it reaches the message of every constraint clause (length, range, pattern, uniqueItems) of every service in the fleet, not just this operation; this service's own refusal seam declines length refusals whole (`override_refusal` keeps the framework's wording for a length bound), so nothing downstream restores the value.

Why: the error message is part of the contract. A client that parses the quoted value back out of a `ValidationException` — to report which of a batch of targets was refused, to log the rejected identifier, or to assert on it in a test — reads a value the request never contained: a 256-character prefix with `... [2049 bytes]` appended. Round-tripping or comparing that text against the submitted input fails, and a caller cannot tell a truly truncated-looking value from the emulator's marker. Every operation in the fleet whose refused value can exceed 256 bytes diverges the same way, so the whole class of large-value validation refusals is unfaithful.

Fix: the framework's constraint-validation walk, in the violation-rendering path shared by every service — not this operation's handler, which never runs for this request. The echoed value must be stated as sent rather than capped at a fixed 256 bytes; if an amplification bound is still wanted, it must be derived so that a value refused for exceeding its member's own modeled maximum is still quoted whole (that maximum already bounds how long a legitimately-refused value's clause can be), and the pattern/enum checks must keep judging the UNELIDED value as they do today. The per-message elision marker `... [<len> bytes]` has no counterpart in AWS's wording and must not appear in a rendered clause.

Traces: iotjobsdata-command-execution-length-edges#task#7 (replay: service iot-jobs-data, StartCommandExecution, verdict mismatch, expected 400 / actual 400, `$.message: value_mismatch`). Code: vendor/smithy-schema-server/src/constraints.rs:406 (`const MAX_ECHOED_VALUE: usize = 256`) and :417-427 (`fn echoed`, which formats `"{}... [{} bytes]"`), reached from every `Violation` construction in that walk; the service seam that declines to reword length refusals is services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/src/service.rs:109-128. Related but NOT covering this: open issue 20261221T160120Z-iot-jobs-data-startcommandexecution-refuses-a-targetarn-whose.md concerns the same operation's absent-target precondition (a 404 where AWS accepts the start) and says nothing about validation-message wording; the replay marked this cluster with no `owned_by` and no `stub_path`.

## Evidence
Replay of trace set simparity-wire-aws-v1: 164 steps, 163 passed, 1 mismatched (score 99.4%), emulator up (/__admin/health 200, data listener accepting). The single divergence:

  fixture_id: iotjobsdata-command-execution-length-edges
  step_key:   task#7
  service:    iot-jobs-data
  operation:  StartCommandExecution
  verdict:    mismatch
  expected_status: 400, actual_status: 400
  divergence_key: service=iot-jobs-data|StartCommandExecution|status=400->400|keys=$.message
  detail: "$.message: value_mismatch (expected \"1 validation error detected: Value 'tttttttt…\" ...)"
  stub_path: "" (nothing unimplemented), owned_by: [] (no open issue carries this replay key), affected_count: 1

Expected (recorded AWS): HTTP 400, ValidationException, message `1 validation error detected: Value '<the over-long value, stated in full — a repeated-'t' string>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <that member's modeled maximum>`.

Actual (emulator): HTTP 400, ValidationException, same counted envelope and same clause, but the quoted value is the first 256 bytes followed by `... [<total> bytes]` — the fixed cap `MAX_ECHOED_VALUE = 256` applied by `echoed()` in the shared validating walk (vendor/smithy-schema-server/src/constraints.rs:406, 417-427), whose own doc comment records the value is "ALREADY elided to MAX_ECHOED_VALUE" before `Violation::message` interpolates it. The crate's unit tests pin the elision (`a_huge_rejected_value_is_elided_in_the_message`, `a_long_duplicate_is_elided_in_the_clause`), so the behavior is intentional in the framework and is what diverges from the recording.

Model citations (smithy_query, com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice): StartCommandExecution input {targetArn @required TargetArn @length(0,2048), commandArn @required CommandArn, parameters CommandExecutionParameterMap @length(min 1) with key CommandParameterName @length(1,192) @pattern ^[.$a-zA-Z0-9_-]+$, executionTimeoutSeconds @range(min 1), clientToken ClientRequestTokenV2 @length(1,64) @pattern ^[\x21-\x7E]+$}; errors ConflictException(409), InternalServerException(500), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), ValidationException(400); http POST /command-executions code 200.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from it.
2. replay_wire_corpus() -> the summary reports 164 steps with 1 mismatch; the one divergence line is fixture iotjobsdata-command-execution-length-edges, step task#7, service iot-jobs-data, operation StartCommandExecution.
3. By hand: POST /command-executions at the iot-jobs-data endpoint with a body whose `targetArn` is a single character repeated 2049 times (one over TargetArn's modeled 2048 maximum) and a well-formed `commandArn`.
4. Observe HTTP 400 ValidationException whose `message` quotes only the first 256 characters of that value and then `... [2049 bytes]`, where the recording quotes the 2049-character value in full. Any member over its modeled maximum with a value longer than 256 bytes reproduces it (the cap is in the shared walk, not in this operation).
5. Re-replay iotjobsdata-command-execution-length-edges#task#7 to confirm the fix: the step must pass with the value stated in full and no `... [<n> bytes]` marker anywhere in the clause.
