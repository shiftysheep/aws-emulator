Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot-jobs-data.dynamic-command-payload-substitutes-supplied-values-and-parameter-defaults iot-jobs-data.mistyped-parameter-value-rejected-and-no-request-reaches-device
Issue-Shape-Id: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Key: iot-jobs-data.dynamic-command-payload-substitutes-supplied-values-and-parameter-defaults|request_for#40|AssertionError|raise AssertionError(
Issue-Key: iot-jobs-data.mistyped-parameter-value-rejected-and-no-request-reaches-device|request_for#39|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Trace-Services: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: 6f4e9afb957c8f1c207157f482517be2c43373b7

# iot-jobs-data: StartCommandExecution never delivers the command request to the device's reserved $aws/commands/.../request/json topic, so no payloadTemplate substitution or parameter default ever reaches the device

> _Note: this issue was identified against the code base at commit `6f4e9afb957c8f1c207157f482517be2c43373b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCommandExecution

## Description
One net-new root cause in the emulator's IoT Commands data plane, grounded in the two behavioral checks the suite lists under `### iot-jobs-data`. Neither check was marked ALREADY FILED nor OWNED by an open issue, so it is filed here. Naming the neighbours explicitly so they are not mistaken for cover: 20261216T203352Z-iot-6-net-new-causes-createjob-rejects-schedulingconfig.md Cause 5 is about the *acknowledgement* the cloud owes a device report on `.../response/accepted/json` (device -> cloud -> ack), and 20261216T213550Z-iot-the-commands-plane-never-settles-an-unanswered.md is about expiring an unanswered execution at executionTimeoutSeconds; the fixed 20261208T044637Z-iot-jobs-data-plane-startcommandexecution-event-propagation.md concerned the jobs notify-next announcement. None of them is the cloud -> device command *request* publish this issue reports, and none carries these checks' replay keys.

--- Cause 1 of 1: an accepted StartCommandExecution publishes no command request to the target device, so the rendered payload (supplied values and declared defaults) is never observable ---

AWS: Smithy iot-jobs-data `StartCommandExecution` (POST /command-executions, 200) takes `targetArn` (required), `commandArn` (required), `parameters -> CommandExecutionParameterMap` and `executionTimeoutSeconds` (@range min 1) and answers only `executionId` (@length 1..64, @pattern ^[a-zA-Z0-9_-]+$); the command itself is defined by iot `CreateCommand` with `payloadTemplate` (@length 0..32768), `preprocessor -> CommandPreprocessor` and `mandatoryParameters -> CommandParameterList` whose elements carry `defaultValue`. The reserved `$aws/commands/*` MQTT topics are not in the Smithy model, so for the delivery leg: recorded behavior only. The recording shows that once StartCommandExecution is accepted, AWS IoT renders the command's `payloadTemplate` — replacing every `${aws:iot:commandexecution::parameter:<name>}` placeholder with the value the call supplied for that parameter, and with the parameter's declared `defaultValue` for a parameter the call omitted, applying the `awsJsonSubstitution` preprocessor's `outputFormat: JSON` — and publishes the rendered document to `$aws/commands/things/<thingName>/executions/<executionId>/request/json`, where a device subscribed to `$aws/commands/things/<thingName>/executions/+/request/json` receives it within seconds. The thingName comes from the target ARN and the executionId from the response; the topic's fixed segments are `$aws/commands/things/`, `/executions/` and `/request/json`.

Emulator: the call is accepted (an executionId is minted) but nothing is ever published on that topic. Both checks fail in the same place and with the same shape of detail: `AssertionError: no request for execution '<executionId>' reached the device in ~14.8s; requests seen for 0 other execution(s)` — not merely the wrong payload, but no request message at all for any execution, while the same MQTT session's CONNECT and SUBSCRIBE on the reserved filter succeed. Hypothesis: the StartCommandExecution handler writes command-execution state only and has no reserved-topic dispatch step, so neither the template rendering nor the publish exists.

Why: a device can never learn that a command was issued to it. The entire Commands data plane is one-directional in the emulator — the cloud records executions a device is never told about, so firmware that waits on `.../request/json` does nothing, and every contract that depends on the rendered request (parameter substitution, a declared `defaultValue` filling an omitted parameter, the preprocessor's output format) is unobservable. A client cannot distinguish a command that reached the fleet from one that did not.

Fix: the StartCommandExecution handler's dispatch path plus the Commands payload renderer — after the execution is persisted, resolve the request's `parameters` against the command's `mandatoryParameters` (filling omitted parameters with their `defaultValue`), substitute each `${aws:iot:commandexecution::parameter:<name>}` placeholder in `payloadTemplate` under the configured `preprocessor`, and publish the result to `$aws/commands/things/<thingName>/executions/<executionId>/request/json` through the broker's reserved-topic publisher (the same component that owes the `.../response/accepted/json` acknowledgement).

Traces: iot-jobs-data.dynamic-command-payload-substitutes-supplied-values-and-parameter-defaults, iot-jobs-data.mistyped-parameter-value-rejected-and-no-request-reaches-device (the second check dies on the same wait for its control execution, so its downstream assertion — that a mistyped parameter value is refused with ValidationException "Parameter 'speed' type mismatch: request type 'STRING' does not match expected type 'INTEGER'" and leaves no request on the device — is unexercised).

## Evidence
Suite: 49/62 passed (79.0%); iot 32/39 (82%) 7 failed (all OWNED, skipped); iot-jobs-data 17/19 (89%) 2 failed; iot__s3 0/4 (0%) 4 failed.

Failing check [mismatch] iot-jobs-data.dynamic-command-payload-substitutes-supplied-values-and-parameter-defaults
  setup: CreateThing; CreateKeysAndCertificate(setAsActive=true); CreatePolicy granting iot:Connect on client/<thing> and iot:Subscribe/iot:Receive/iot:Publish on $aws/commands/things/<thing>/executions/*; AttachPolicy; AttachThingPrincipal; CreateCommand(namespace="AWS-IoT", payloadTemplate={"mode":"${aws:iot:commandexecution::parameter:mode}","label":"${aws:iot:commandexecution::parameter:label}"}, preprocessor={awsJsonSubstitution:{outputFormat:"JSON"}}, mandatoryParameters=[{name:"mode",type:STRING,defaultValue:{S:"eco"}},{name:"label",type:STRING,defaultValue:{S:"unnamed"}}]); MQTT CONNECT with the device certificate on 8883 and SUBSCRIBE $aws/commands/things/<thing>/executions/+/request/json — all succeed.
  expected (AWS): StartCommandExecution(parameters={"mode":{"S":"boost"},"label":{"S":<unique>}}) -> a message on $aws/commands/things/<thing>/executions/<executionId>/request/json whose body is {"mode":"boost","label":<unique>}; a second call omitting "mode" -> {"mode":"eco" (the declared defaultValue), "label":<unique>}.
  actual (emulator): HTTP 200 with an executionId, then `AssertionError: no request for execution '8c2b8e4405264e95a67f27b62c24ce2a' reached the device in 14.822525687749987s; requests seen for 0 other execution(s)`.

Failing check [mismatch] iot-jobs-data.mistyped-parameter-value-rejected-and-no-request-reaches-device
  expected (AWS): StartCommandExecution(parameters={"speed":{"I":3}}) against a command declaring mandatoryParameters=[{name:"speed",type:INTEGER}] -> the request {"speed":3} on $aws/commands/things/<thing>/executions/<executionId>/request/json; a following call with {"speed":{"S":"fast"}} -> HTTP 400 ValidationException "Parameter 'speed' type mismatch: request type 'STRING' does not match expected type 'INTEGER'" (fixed text with the parameter name, the request's type token and the command's declared type substituted), no execution created and no further request on the device.
  actual (emulator): HTTP 200 with an executionId, then `AssertionError: no request for execution 'c279571bafa6d2ed2d1661b101dea7c4' reached the device in 14.858247668500013s; requests seen for 0 other execution(s)` — the check never reaches the mistyped-value refusal.

Model facts cited: iot-jobs-data StartCommandExecution input targetArn(required)/commandArn(required)/parameters(CommandExecutionParameterMap, @length min 1)/executionTimeoutSeconds(@range min 1)/clientToken; output executionId only; errors ValidationException 400, ConflictException 409, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429, InternalServerException 500. iot CreateCommand input payloadTemplate(@length 0..32768), preprocessor(CommandPreprocessor), mandatoryParameters(CommandParameterList, @length min 1). The reserved $aws/commands/* topics are not modeled — recorded behavior only.

## Steps to Reproduce
1. Clone the repo and run run_behavioral_suite; both failures appear under the `### iot-jobs-data` heading.
2. CreateThing(thingName=T); CreateKeysAndCertificate(setAsActive=true); CreatePolicy allowing iot:Connect on client/T and iot:Subscribe/iot:Receive/iot:Publish on $aws/commands/things/T/executions/*; AttachPolicy(target=certArn); AttachThingPrincipal.
3. CreateCommand(commandId=C, namespace="AWS-IoT", payloadTemplate=json({"mode":"${aws:iot:commandexecution::parameter:mode}","label":"${aws:iot:commandexecution::parameter:label}"}), preprocessor={"awsJsonSubstitution":{"outputFormat":"JSON"}}, mandatoryParameters=[{"name":"mode","type":"STRING","defaultValue":{"S":"eco"}},{"name":"label","type":"STRING","defaultValue":{"S":"unnamed"}}]).
4. DescribeEndpoint(endpointType="iot:Data-ATS"); connect an MQTT client over TLS with the device certificate on port 8883 as client id T and SUBSCRIBE to $aws/commands/things/T/executions/+/request/json.
5. StartCommandExecution(targetArn=<thingArn of T>, commandArn=<C's arn>, executionTimeoutSeconds=60, parameters={"mode":{"S":"boost"},"label":{"S":"hall-1"}}) -> note the 200 and the executionId.
6. Wait up to 60 s on the subscription -> observe that NO message is delivered on $aws/commands/things/T/executions/<executionId>/request/json (nor on any other execution's request topic), where AWS delivers {"mode":"boost","label":"hall-1"} within seconds.
7. Repeat the call omitting "mode" -> observe again no request, so the declared defaultValue "eco" is never seen.
8. Replay iot-jobs-data.dynamic-command-payload-substitutes-supplied-values-and-parameter-defaults and iot-jobs-data.mistyped-parameter-value-rejected-and-no-request-reaches-device to confirm.
