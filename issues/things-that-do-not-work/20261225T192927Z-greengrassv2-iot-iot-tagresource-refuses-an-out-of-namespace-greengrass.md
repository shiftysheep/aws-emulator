Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: greengrassv2__iot.iot-tag-resource-on-greengrass-deployment-arn-rejected
Issue-Key: greengrassv2__iot.iot-tag-resource-on-greengrass-deployment-arn-rejected|run#19|AssertionError|assert got == ("InvalidRequestException", "Invalid arn in request"), (
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.greengrassv2#GreengrassV2 com.amazonaws.iot#AWSIotService
Issue-Commit: ec28db1ad8f48cd0da3ddcb86565c5453e64b14f

# iot: TagResource refuses an out-of-namespace (Greengrass deployment) ARN with an emulator-authored "Invalid ResourceArn: <arn>" message instead of AWS's "Invalid arn in request"

> _Note: this issue was identified against the code base at commit `ec28db1ad8f48cd0da3ddcb86565c5453e64b14f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
One net-new cause.

Cause 1 of 1: IoT `TagResource` correctly REFUSES a `resourceArn` that addresses a resource outside the IoT namespace (here a Greengrass deployment ARN, `arn:<partition>:greengrass:<region>:<account>:deployments:<deploymentId>`) with the modelled `InvalidRequestException`, but the refusal carries the emulator's own sentence instead of AWS's.
Failing check id: greengrassv2__iot.iot-tag-resource-on-greengrass-deployment-arn-rejected

AWS:      Smithy (services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json): `TagResource` input `resourceArn` (target `ResourceArn`, @required), `tags` (`TagList`, @required); modelled errors InternalFailureException(500), InvalidRequestException(400) "The request is not valid.", LimitExceededException(410), ResourceNotFoundException(404), ThrottlingException(400); HTTP POST /tags. The model does not state the refusal's message text, so the recorded behavior is the requirement: AWS answers HTTP 400 `InvalidRequestException` with the message `Invalid arn in request`. That whole sentence is FIXED text — it has no variable parts, in particular it does NOT quote the offending ARN or the member name. (Recorded behavior only for the message wording; the status and code are modelled.) The same call against the deployment's own IoT job ARN (`arn:<partition>:iot:<region>:<account>:job/<id>`) is accepted and reads back through ListTagsForResource, which the check confirms the emulator already does correctly.

Emulator: answers code `InvalidRequestException` (correct) with message `Invalid ResourceArn: arn:aws:greengrass:us-west-2:000000000000:deployments:e9b3d863-7cc7-4be0-a29f-e9e84643e5a2` — i.e. the fixed text is replaced by an emulator-authored `Invalid ResourceArn: ` prefix plus the request's ARN echoed back. (The ARN, region, account and deployment id in that quote are this run's values, not part of the expected template; the defect is the wording, which is wrong for every input.)

Why:     A client that distinguishes IoT refusals by message — assertions, log scrapers, and SDK/CLI users reading the error — sees a sentence AWS never emits for this class, and a client matching AWS's exact `Invalid arn in request` string never matches. The prefix also leaks the request's ARN into the message, which AWS does not do here, so message-equality checks and redaction expectations both diverge.

Fix:     The out-of-namespace ARN refusal path of the IoT `TagResource` handler — the `crate::state::parse_tagged_resource` error sentence it surfaces. The message helper in the IoT service state should state AWS's fixed sentence for an ARN that addresses no resource of this service's namespace, rather than formatting the ARN into the message. Sibling tag operations that surface the same helper (`UntagResource`, `ListTagsForResource`) should state the same sentence.

Traces:  greengrassv2__iot.iot-tag-resource-on-greengrass-deployment-arn-rejected — assertion at check line 105: `got == ("InvalidRequestException", "Invalid arn in request")`, answered `('InvalidRequestException', 'Invalid ResourceArn: arn:aws:greengrass:...:deployments:<uuid>')`. Handler site: services/service-com-amazonaws-iot-awsiotservice/src/ops/tag_resource.rs lines 191-198 (maps `parse_tagged_resource`'s message straight into `InvalidRequestException.message`); message origin: `parse_tagged_resource` in services/service-com-amazonaws-iot-awsiotservice/src/state.rs.

## Evidence
Expected (AWS, recorded): HTTP 400, Error.Code = "InvalidRequestException", Error.Message = "Invalid arn in request" (entire message is fixed text; no request values interpolated).
Actual (emulator): HTTP 400, Error.Code = "InvalidRequestException", Error.Message = "Invalid ResourceArn: arn:aws:greengrass:us-west-2:000000000000:deployments:e9b3d863-7cc7-4be0-a29f-e9e84643e5a2".
Check failure: AssertionError: IoT TagResource on a Greengrass deployment ARN answered ('InvalidRequestException', 'Invalid ResourceArn: arn:aws:greengrass:us-west-2:000000000000:deployments:e9b3d863-7cc7-4be0-a29f-e9e84643e5a2')
Side behaviors in the same check that DID pass: the refused write left the deployment's tags unchanged, and IoT TagResource on the deployment's iotJobArn was accepted. So only the refusal wording diverges.

## Steps to Reproduce
1. iot.create_thing_group(thingGroupName=<group>) -> thingGroupArn.
2. greengrassv2.create_deployment(targetArn=<thingGroupArn>, deploymentName=<group>, tags={"sim2real": <check>}) -> deploymentId, iotJobArn.
3. Build the deployment ARN: arn:<partition>:greengrass:<region>:<account>:deployments:<deploymentId> (partition taken from iotJobArn).
4. Call iot.tag_resource(resourceArn=<deployment ARN>, tags=[{"Key": "owner", "Value": "team-red"}]).
5. Observe the ClientError: Code is InvalidRequestException (correct) but Message is "Invalid ResourceArn: <the ARN>" instead of AWS's fixed "Invalid arn in request".
