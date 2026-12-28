Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol.list-resources-of-appstream-app-block-refused-as-unsupported
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrol|ListResources|TypeNotFoundException
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: c9c84a88dcda64cea3f76792b84b805753e63b36

# cloudcontrol: AWS::AppStream::AppBlockBuilder is still absent from the type registry, so ListResources on it is refused with TypeNotFoundException

> _Note: this issue was identified against the code base at commit `c9c84a88dcda64cea3f76792b84b805753e63b36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
REOPENS 20261217T020047Z-cloudcontrol-six-net-new-causes-unsupportedactionexception-is-never.md: its fix left the call refused.

ONE net-new root cause.

Cause 1 of 1: a public resource type AWS's registry carries is still missing from the emulator's registry, so a listable type cannot be listed at all.
AWS: AWS::AppStream::AppBlockBuilder is a registered public resource type WITH a list handler. cc.list_resources(TypeName="AWS::AppStream::AppBlockBuilder") answers HTTP 200, echoes TypeName in the response and returns a ResourceDescriptions list (empty when the account holds none). It is the positive control for the sibling type AWS::AppStream::AppBlock, which has no list handler and must be refused with UnsupportedActionException "Resource type AWS::AppStream::AppBlock does not support LIST action" (Smithy: com.amazonaws.cloudcontrol#UnsupportedActionException, errorKind client, @httpError 405; the recorded wire status for this service is 400).
Emulator: ListResources on AWS::AppStream::AppBlockBuilder is refused with TypeNotFoundException "The type 'AWS::AppStream::AppBlockBuilder' cannot be found." (Smithy: com.amazonaws.cloudcontrol#TypeNotFoundException, errorKind client, @httpError 404). The fixed text of that message is "The type '" + "' cannot be found." and the variable part is the TypeName copied from the request — the wording itself is right; the type should not be unknown. The refusal lands before the check can exercise the AppBlock LIST gate at all.
Why: a caller is told a type AWS supports does not exist. Inventory and cleanup workflows that enumerate AppStream resource types abort on an error that names a type name the caller spelled correctly, and no client can tell a genuinely unregistered type from a gap in the emulator's registry seed. The earlier fix added AWS::SecurityAgent::AgentSpace, AWS::Bedrock::Guardrail and AWS::Scheduler::ScheduleGroup (the agent-space check now reaches its read-back assertions) but left the AppStream types out.
Fix: the type-registry seed/state for AWS::AppStream::AppBlockBuilder (and its sibling AWS::AppStream::AppBlock, which must be registered WITHOUT a list handler so the action gate can refuse it), plus their resource handlers.
Traces: cloudcontrol.list-resources-of-appstream-app-block-refused-as-unsupported.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1).

cloudcontrol.list-resources-of-appstream-app-block-refused-as-unsupported [error]: botocore.errorfactory.TypeNotFoundException: An error occurred (TypeNotFoundException) when calling the ListResources operation: The type 'AWS::AppStream::AppBlockBuilder' cannot be found. The call is the check's FIRST statement (its positive control), so the AppBlock legs — expected ('UnsupportedActionException', 'Resource type AWS::AppStream::AppBlock does not support LIST action', 400) and the AppBlock read handler's not-found message — were never reached.

The resolved issue 20261217T020047Z-cloudcontrol-six-net-new-causes-unsupportedactionexception-is-never.md lists this exact check id in Issue-Trace-Ids and carries Issue-Key "cloudcontrol|ListResources|TypeNotFoundException"; its Cause 3 was "resource types that exist in AWS's registry are absent from the emulator's registry". The call is still refused with TypeNotFoundException.

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>).

1. cc.list_resources(TypeName="AWS::AppStream::AppBlockBuilder") → must answer HTTP 200 with TypeName echoed and a ResourceDescriptions list; observed TypeNotFoundException "The type 'AWS::AppStream::AppBlockBuilder' cannot be found."
2. cc.list_resources(TypeName="AWS::AppStream::AppBlock") → must be refused with UnsupportedActionException, Message "Resource type AWS::AppStream::AppBlock does not support LIST action", HTTP 400.
3. cc.get_resource(TypeName="AWS::AppStream::AppBlock", Identifier="arn:aws:appstream:<region>:<account>:app-block/<absent-name>") → must be ResourceNotFoundException at HTTP 400 with Message "AWS::AppStream::AppBlock Handler returned status FAILED: Resource of type 'AWS::AppStream::AppBlock' with identifier '<arn>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)".
