Issue-Source: trace-sweep-divergence
Issue-Trace: iotjobsdata-command-execution-parameter-conditions-and-defaults
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotjobsdata-command-execution-parameter-conditions-and-defaults iotjobsdata-command-execution-parameter-name-and-unsigned-pattern
Issue-Shape-Id: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Key: iot|GetCommandExecution|2xx->2xx|$.parameters.mode
Issue-Key: iot|GetCommandExecution|2xx->2xx|$.parameters.pump.rate_1-a.UL
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Trace-Services: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: 986441b8740f3af1a46c2db76ee01f350f2a139c

# iot GetCommandExecution parameter map: 2 causes — a defaulted command parameter is dropped and a dotted-name parameter's UL member diverges

> _Note: this issue was identified against the code base at commit `986441b8740f3af1a46c2db76ee01f350f2a139c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCommandExecution

## Description
Two root causes in how the iot control plane projects a command execution's `parameters` map on GetCommandExecution (GET /command-executions/{executionId}), both replayed from the simparity-wire-aws-v1 wire corpus. Each must be closed before this issue is done.

Cause 1 of 2: a command parameter the caller did not supply is missing from the execution's parameters map — its declared defaultValue is never materialized (fixture iotjobsdata-command-execution-parameter-conditions-and-defaults, step task#9).
AWS: Smithy (iot) GetCommandExecution: GET /command-executions/{executionId}, http code 200, output member parameters -> CommandExecutionParameterMap (map, @length min 1, key CommandParameterName @length 1..192 @pattern ^[.$a-zA-Z0-9_-]+$, value CommandParameterValue, a structure with exactly one of S/B/I/L/D/BIN/UL set — "The commandParameterValue can only have one of the below fields listed"). Smithy CommandParameter.defaultValue -> CommandParameterValue is documented as "The default value used to describe the command. This is the value assumed by the parameter if no other value is assigned to it." So when StartCommandExecution omits a parameter the command declares with a defaultValue, the created execution carries that parameter with its default, and GetCommandExecution reports it: in the recording $.parameters.mode is present with its string member set (the recorded value being the command's declared default, here S = 'eco'). The parameter NAME and the fact that defaults are materialized are the requirement; the particular default value belongs to the fixture's command definition.
Emulator: the response is HTTP 200 and every other member matches, but $.parameters has no 'mode' entry at all — the defaulted parameter is absent from the map (replay: "$.parameters.mode: missing ... got None"). The emulator evidently stores only the parameters the StartCommandExecution request carried and never merges the command's declared defaults into the execution.
Why: `parameters` is what a client reads to learn the effective values this execution will deliver to the device. Dropping defaulted entries makes the execution look like it carries fewer parameters than it does, so an operator or tool reconciling an execution against its command sees a parameter as unset when the service considers it set, and any client that reads the effective value of an unspecified parameter (rather than re-deriving it from GetCommand) gets nothing.
Fix: the command-execution state in the iot/iot-jobs-data Commands plane — StartCommandExecution must materialize each declared parameter's defaultValue for any parameter the caller did not override when it creates the execution, and the GetCommandExecution response projection in the iot service crate must report the whole effective parameter map.
Traces: iotjobsdata-command-execution-parameter-conditions-and-defaults#task#9.

Cause 2 of 2: the UL (unsigned long) member of a parameter whose NAME contains a dot is not round-tripped as recorded (fixture iotjobsdata-command-execution-parameter-name-and-unsigned-pattern, step task#8).
AWS: Smithy CommandParameterName permits dots (@pattern ^[.$a-zA-Z0-9_-]+$), so 'pump.rate_1-a' is a legal parameter name; CommandParameterValue.UL targets UnsignedLongParameterValue (@length 1..20, @pattern ^[0-9]*$) — i.e. the unsigned long is carried on the wire as a decimal STRING, not as a JSON number, and it is one of the mutually exclusive value members. A GetCommandExecution for an execution started with {"pump.rate_1-a": {"UL": "<digits>"}} reports that entry back under the same key with UL serialized as the recorded member. Status and the rest of the response match; only this member's serialization diverges, so: recorded behavior only for the exact serialization, and the replay's assertion on $.parameters.pump.rate_1-a.UL is what fails.
Emulator: the replay reports $.parameters.pump.rate_1-a.UL as a value_mismatch in which both sides render as None in the diff — that is, the member is present on both sides at that path but the emulator's serialization of it is not the recorded one (a JSON-type/representation difference at the UL member, not a different numeric value). Hypothesis: the emulator emits UL as a JSON number (or as an explicit null / under a renormalized key, the parameter name containing a dot) where AWS emits the decimal string the @pattern ^[0-9]*$ shape describes, so the comparator resolves the member but not an equal representation. This is the only member of the response that diverges.
Why: UL exists precisely so that a 64-bit unsigned value survives the wire without loss; a client that reads a device parameter's unsigned-long value gets a differently typed (and for large values, lossy) field than AWS sends, and SDK deserialization of a numeric where a string shape is modeled either coerces or fails. Combined with the dotted parameter name, it also means a legal command parameter name is not round-tripped faithfully.
Fix: the GetCommandExecution response serializer for CommandParameterValue in the iot service crate — serialize UL as the modeled decimal string (and keep CommandParameterValue's single-member-set contract), and key the parameters map by the parameter name exactly as stored, dots included.
Traces: iotjobsdata-command-execution-parameter-name-and-unsigned-pattern#task#8.

Neither cause is covered by an existing open issue: the replay reports both clusters as unowned, and the nearest open issues on this surface — 20261229T234314Z-iot-3-net-new-wire-divergences-deletecommandexecution-refuses.md (DeleteCommandExecution / GetTopicRuleDestination), 20261229T142657Z-iot-jobs-data-startcommandexecution-never-delivers-the-command.md (MQTT delivery of the command request) and 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md (jobs/Commands behavioral causes) — describe neither the parameters map projection nor these replay keys.

## Evidence
Replay: simparity-wire-aws-v1, 20 fixtures / 212 steps, 200 passed, 12 mismatched, score 94.3%. Neither cluster was blocked by a stub or owned by an open issue.

Cause 1 — fixture iotjobsdata-command-execution-parameter-conditions-and-defaults, step task#9 (operation GetCommandExecution, service iot):
  expected: HTTP 200 with $.parameters.mode present, its value structure carrying the command's declared default for that parameter (recorded: the S member set to 'eco', the other members of CommandParameterValue unset)
  actual:   HTTP 200 with no 'mode' key in $.parameters at all
  replay detail: $.parameters.mode: missing (expected {'B': None, 'BIN': None, 'D': None, 'F': None, 'I': None, 'L': None, 'S': 'eco', 'UL': None}, got None)
  divergence_key: service=iot|GetCommandExecution|status=200->200|keys=$.parameters.mode

Cause 2 — fixture iotjobsdata-command-execution-parameter-name-and-unsigned-pattern, step task#8 (operation GetCommandExecution, service iot):
  expected: HTTP 200 with $.parameters['pump.rate_1-a'].UL serialized as the recording has it (the modeled decimal-string unsigned long)
  actual:   HTTP 200 with that member serialized differently — the replay reports a value_mismatch at the member while both sides render as None in the diff, i.e. a representation/type divergence at UL rather than a different numeric value
  replay detail: $.parameters.pump.rate_1-a.UL: value_mismatch (expected None, got None)
  divergence_key: service=iot|GetCommandExecution|status=200->200|keys=$.parameters.pump.rate_1-a.UL
  (status, and every other member of the GetCommandExecution response, matched.)

## Steps to Reproduce
1. git clone the repo, boot the emulator built from it, and replay the simparity-wire-aws-v1 wire corpus (fixtures iotjobsdata-command-execution-parameter-conditions-and-defaults and iotjobsdata-command-execution-parameter-name-and-unsigned-pattern).
2. Cause 1: iot CreateCommand declaring a parameter named 'mode' with a defaultValue (e.g. {"S": "eco"}); iot-jobs-data StartCommandExecution against a thing target WITHOUT supplying 'mode'; then iot GetCommandExecution (GET /command-executions/{executionId}?targetArn=<thing arn>) -> expect $.parameters to contain the 'mode' entry carrying the declared default; observe 'mode' absent from the parameters map. Replay iotjobsdata-command-execution-parameter-conditions-and-defaults#task#9.
3. Cause 2: iot CreateCommand declaring a parameter whose name contains a dot ('pump.rate_1-a'); StartCommandExecution with parameters {"pump.rate_1-a": {"UL": "<up to 20 digits>"}}; then GetCommandExecution and inspect $.parameters['pump.rate_1-a'].UL -> expect the modeled decimal-string unsigned long exactly as sent; observe a differently serialized member. Replay iotjobsdata-command-execution-parameter-name-and-unsigned-pattern#task#8.
