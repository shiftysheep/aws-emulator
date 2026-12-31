Issue-Source: trace-sweep-divergence
Issue-Trace: iotjobsdata-command-execution-parameter-conditions-and-defaults
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotjobsdata-command-execution-parameter-conditions-and-defaults iotjobsdata-command-execution-parameter-map-size iotjobsdata-command-execution-parameter-name-and-unsigned-pattern iotjobsdata-command-execution-parameter-name-length iotjobsdata-command-execution-parameter-value-length-bounds
Issue-Shape-Id: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Key: iot-jobs-data|StartCommandExecution|4xx->2xx|$.message
Issue-Key: iot-jobs-data|StartCommandExecution|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iot-jobs-data|StartCommandExecution|4xx->2xx|status
Issue-Key: iot-jobs-data|StartCommandExecution|4xx->4xx|$.message
Issue-Key: iot-jobs-data|StartCommandExecution|2xx->2xx|$.executionId
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Trace-Services: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: 986441b8740f3af1a46c2db76ee01f350f2a139c

# iot-jobs-data StartCommandExecution: 3 causes — valueConditions unenforced, empty-parameters constraint message mis-rendered, non-UUID executionId

> _Note: this issue was identified against the code base at commit `986441b8740f3af1a46c2db76ee01f350f2a139c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCommandExecution

## Description
Three independent root causes on the iot-jobs-data data plane's StartCommandExecution (POST /command-executions), all replayed from the simparity-wire-aws-v1 wire corpus. Each must be closed before this issue is done.

Cause 1 of 3: a parameter value that violates the command's declared valueConditions is ACCEPTED (200) instead of refused 400 ValidationException (fixture iotjobsdata-command-execution-parameter-conditions-and-defaults, step task#4; same cluster also task#5, task#6, task#7).
AWS: Smithy (iot) CommandParameter.valueConditions -> CommandParameterValueConditionList, documented as "The list of conditions that a command parameter value must satisfy to create a command execution", each CommandParameterValueCondition carrying a required comparisonOperator (CommandParameterValueComparisonOperator, with the note "IN_RANGE, and NOT_IN_RANGE operators include boundary values") and a required operand. Smithy (iot-jobs-data) StartCommandExecution: POST /command-executions, http code 200, output StartCommandExecutionResponse{executionId}; modeled errors ConflictException (409), InternalServerException (500), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ThrottlingException (429) and ValidationException (400, errorKind client, member message). When a supplied parameter value does not satisfy a condition the command declares, AWS refuses the start with HTTP 400 ValidationException and the message "Request does not satisfy value conditions" (that whole sentence is FIXED text — it has no variable parts: it names neither the parameter nor the operand), serialized with the x-amzn-errortype header naming the ValidationException shape, and no command execution is created. Boundary values are accepted; a parameter the caller omits takes the command's defaultValue.
Emulator: the request succeeds — HTTP 200 with a StartCommandExecutionResponse carrying a freshly minted executionId; $.message is absent and the x-amzn-errortype header is absent, because no refusal is produced at all. The conditions attached to the command's parameters are never evaluated. Four recorded steps of this fixture (task#4..task#7, the operators/boundaries the fixture exercises) diverge identically.
Why: valueConditions are the service-side guardrail that keeps out-of-range parameter values from ever reaching a device. A client relying on it has out-of-bounds values dispatched to firmware, sees an execution on the target that AWS would never have created, and never receives the refusal its error handling is written around.
Fix: the StartCommandExecution handler's input validation in the iot-jobs-data service crate — after resolving commandArn, evaluate every supplied parameter against that command's parameter definitions and their valueConditions (inclusive bounds for IN_RANGE/NOT_IN_RANGE) BEFORE any execution state is written, and refuse with 400 ValidationException "Request does not satisfy value conditions". Note the open BEHAVIORAL issue 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md describes this same gap as its cause 3, but it carries no wire replay key for this fixture step (the replay reports this cluster as unowned), so this divergence is filed with that issue named.
Traces: iotjobsdata-command-execution-parameter-conditions-and-defaults#task#4 (+ task#5, task#6, task#7).

Cause 2 of 3: the empty-parameters-map ValidationException renders the offending value as a count ("0 entries") instead of the value itself ("{}") (fixture iotjobsdata-command-execution-parameter-map-size, step task#4).
AWS: Smithy StartCommandExecution.parameters targets CommandExecutionParameterMap, a map with @length min 1 (key CommandParameterName @length 1..192 @pattern ^[.$a-zA-Z0-9_-]+$, value CommandParameterValue). A request carrying an empty map is refused with 400 ValidationException whose message is AWS's standard constraint sentence: fixed text "1 validation error detected: Value '" + <the rejected value, rendered> + "' at '" + <the member name> + "' failed to satisfy constraint: Member must have length greater than or equal to " + <the min from the model>. Only the rendered value and the member name come from the request; the rest of the sentence, including the bound 1, is fixed. For a map the rendered value is the map itself — "{}" for an empty map — never a cardinality description.
Emulator: status (400), error class and the x-amzn-errortype header all match; only the message diverges — it reads "1 validation error detected: Value '0 entries' at 'parameters' failed to satisfy constraint: Member must have length greater than or equal to 1", substituting the emulator's own "0 entries" rendering for the value. The same wrong rendering appears on every fixture whose first step trips this bound (iotjobsdata-command-execution-parameter-map-size#task#4, iotjobsdata-command-execution-parameter-name-and-unsigned-pattern#task#4, iotjobsdata-command-execution-parameter-name-length#task#4, iotjobsdata-command-execution-parameter-value-length-bounds#task#5), i.e. it is one rendering defect in the shared constraint-message formatter, not four.
Why: an error message that differs from AWS's wording is a defect in its own right; here it also misinforms — clients and operators that read or match the rendered offending value get a phrase AWS never emits, and tooling that parses the standard "Value '<x>' at '<member>'" form cannot recover the value that was rejected.
Fix: the constraint-violation message formatter used by the iot-jobs-data request validation (the collection-length branch that renders the offending value) — render a map/list value as the value itself, as AWS does, rather than as an "<n> entries" summary.
Traces: iotjobsdata-command-execution-parameter-map-size#task#4 (same cause: iotjobsdata-command-execution-parameter-name-and-unsigned-pattern#task#4, iotjobsdata-command-execution-parameter-name-length#task#4, iotjobsdata-command-execution-parameter-value-length-bounds#task#5).

Cause 3 of 3: the minted executionId does not have the shape AWS's command-execution ids have (fixture iotjobsdata-command-execution-parameter-map-size, step task#5; same cluster iotjobsdata-command-execution-parameter-name-length#task#5).
AWS: Smithy StartCommandExecutionResponse.executionId targets CommandExecutionId (@length 1..64, @pattern ^[a-zA-Z0-9_-]+$); the model bounds the id but does not fix its form, so: recorded behavior only — the recording's executionId is not asserted literally (it is a per-run value) but its SHAPE is, and the emulator's id fails that shape assertion. Hypothesis: AWS mints a hyphenated UUID-form id (8-4-4-4-12 hexadecimal characters, 36 characters total) for a command execution, which is the form the recorded value has.
Emulator: it mints a bare 32-character lower-case hexadecimal string with no hyphens (the replay shows e.g. '64a0f90670a124ef2613e55817d3d768' against the recording's shape). The particular characters are a per-run value and are NOT the requirement; the id's FORM is, and this form is a different one. The same id generator feeds GetCommandExecution/ListCommandExecutions, so every surface that echoes an executionId carries the wrong form.
Why: clients, fleet tooling and device-side firmware that parse, log, index or validate a command-execution id against the id form AWS issues (and anything round-tripping it through a field that validates a UUID) reject or mishandle the emulator's ids, and an assertion written against a recorded AWS id form fails.
Fix: the command-execution id generator in the iot-jobs-data service crate (the StartCommandExecution handler / the Commands execution state that mints the id) — mint ids in the form AWS issues rather than a bare hex digest.
Traces: iotjobsdata-command-execution-parameter-map-size#task#5 (+ iotjobsdata-command-execution-parameter-name-length#task#5).

## Evidence
Replay: simparity-wire-aws-v1, 20 fixtures / 212 steps, 200 passed, 12 mismatched, score 94.3%. No cluster below was marked blocked by a stub or owned by an open issue.

Cause 1 — fixture iotjobsdata-command-execution-parameter-conditions-and-defaults, step task#4 (operation StartCommandExecution, service iot-jobs-data), cluster also covering task#5, task#6, task#7:
  expected: HTTP 400, $.message == "Request does not satisfy value conditions", x-amzn-errortype header naming ValidationException
  actual:   HTTP 200 (StartCommandExecutionResponse with an executionId); $.message missing; x-amzn-errortype missing
  replay detail: status: expected 400, got 200 | $.message: missing (expected 'Request does not satisfy value conditions', got None) | $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
  divergence_key: service=iot-jobs-data|StartCommandExecution|status=400->200|keys=$.message,$headers.x-amzn-errortype,status

Cause 2 — fixture iotjobsdata-command-execution-parameter-map-size, step task#4 (operation StartCommandExecution), cluster also covering iotjobsdata-command-execution-parameter-name-and-unsigned-pattern#task#4, iotjobsdata-command-execution-parameter-name-length#task#4, iotjobsdata-command-execution-parameter-value-length-bounds#task#5:
  expected: HTTP 400, $.message == "1 validation error detected: Value '{}' at 'parameters' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual:   HTTP 400, $.message == "1 validation error detected: Value '0 entries' at 'parameters' failed to satisfy constraint: Member must have length greater than or equal to 1"
  replay detail: $.message: value_mismatch (status, error class and x-amzn-errortype all matched)
  divergence_key: service=iot-jobs-data|StartCommandExecution|status=400->400|keys=$.message

Cause 3 — fixture iotjobsdata-command-execution-parameter-map-size, step task#5 (operation StartCommandExecution), cluster also covering iotjobsdata-command-execution-parameter-name-length#task#5:
  expected: HTTP 200, $.executionId of the recorded command-execution id shape (value itself not asserted — it is per-run)
  actual:   HTTP 200, $.executionId == '64a0f90670a124ef2613e55817d3d768' (32 bare hex characters, no hyphens) — fails the shape assertion
  replay detail: $.executionId: value_mismatch (expected '<shaped-not-asserted>', got '64a0f90670a124ef2613e55817d3d768')
  divergence_key: service=iot-jobs-data|StartCommandExecution|status=200->200|keys=$.executionId
  (corroborated independently by the behavioral evidence in open issue 20261216T203352Z-...: "actual: HTTP 200 {'executionId': '<32 hex chars>'}")

## Steps to Reproduce
1. git clone the repo, boot the emulator built from it, and replay the simparity-wire-aws-v1 wire corpus (fixtures iotjobsdata-command-execution-parameter-conditions-and-defaults, iotjobsdata-command-execution-parameter-map-size, iotjobsdata-command-execution-parameter-name-length, iotjobsdata-command-execution-parameter-name-and-unsigned-pattern, iotjobsdata-command-execution-parameter-value-length-bounds).
2. Cause 1: iot CreateCommand with a parameter that declares valueConditions (e.g. name 'level', type INTEGER, valueConditions [{comparisonOperator: IN_RANGE, operand: {numberRange: {min: "20", max: "80"}}}]); then iot-jobs-data StartCommandExecution (POST /command-executions) with parameters {"level": {"I": 19}} -> expect HTTP 400 ValidationException with message "Request does not satisfy value conditions" and no execution created; observe HTTP 200 with an executionId. Replay iotjobsdata-command-execution-parameter-conditions-and-defaults#task#4 (and task#5..task#7).
3. Cause 2: POST /command-executions with a valid targetArn and commandArn and parameters = {} (an empty map) -> expect 400 ValidationException "1 validation error detected: Value '{}' at 'parameters' failed to satisfy constraint: Member must have length greater than or equal to 1"; observe the same refusal with "Value '0 entries'" in place of "Value '{}'". Replay iotjobsdata-command-execution-parameter-map-size#task#4.
4. Cause 3: POST /command-executions with a well-formed single-entry parameters map -> expect 200 and an executionId of the form AWS mints for command executions (hyphenated UUID form); observe a bare 32-character hexadecimal string. Replay iotjobsdata-command-execution-parameter-map-size#task#5 (and iotjobsdata-command-execution-parameter-name-length#task#5).
