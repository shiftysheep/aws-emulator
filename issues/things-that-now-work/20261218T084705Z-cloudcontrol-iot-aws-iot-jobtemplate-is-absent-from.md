Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__iot.cloudcontrol-created-iot-job-template-serves-iot-reads-then-delete-removes-it
Issue-Key: cloudcontrol__iot|CreateResource|TypeNotFoundException
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.iot#AWSIotService
Issue-Commit: c9c84a88dcda64cea3f76792b84b805753e63b36

# cloudcontrol__iot: AWS::IoT::JobTemplate is absent from the type registry, so CreateResource for it is refused with TypeNotFoundException

> _Note: this issue was identified against the code base at commit `c9c84a88dcda64cea3f76792b84b805753e63b36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
ONE net-new root cause.

Cause 1 of 1: a registered AWS resource type is unknown to the emulator's Cloud Control type registry, so the resource cannot be provisioned at all.
AWS: AWS::IoT::JobTemplate is a registered public resource type with create, read, list and delete handlers. cc.create_resource(TypeName="AWS::IoT::JobTemplate", DesiredState={"JobTemplateId": ..., "Description": ..., "Document": ..., "Tags": [...]}) is accepted and settles to OperationStatus SUCCESS with Identifier = the JobTemplateId; IoT then describes the same template (jobTemplateArn arn:<partition>:iot:<region>:<account>:jobtemplate/<id>, its description and document), lists it through ListJobTemplates and reports its tag, and the Cloud Control DeleteResource removes it from IoT (DescribeJobTemplate then answers ResourceNotFoundException "Job Template <id> cannot be found.").
Emulator: the create is refused up front with TypeNotFoundException "The type 'AWS::IoT::JobTemplate' cannot be found." (Smithy: com.amazonaws.cloudcontrol#TypeNotFoundException, errorKind client, @httpError 404). The message's fixed text "The type '" + "' cannot be found." and its TypeName fill-in are correct wording for a genuinely unregistered type — the defect is that this type is registered in AWS.
Why: a caller is told a type AWS supports does not exist, so a provisioning workflow that creates IoT job templates through Cloud Control cannot run at all and a caller debugging the refusal is sent looking for a typo in a type name that is correct. No part of the create/read/delete round trip through IoT can be exercised.
Fix: the type-registry seed/state for AWS::IoT::JobTemplate plus its Cloud Control resource handlers, which must read and write IoT's own job-template store. Open issue 20261217T020047Z-cloudcontrol-iot-cloud-control-s-iot-handlers-keep.md covers Cloud Control's IoT handlers keeping PRIVATE state for types that ARE registered; it does not carry this check's replay key and a missing registry entry is a different cause — but a fix for this one must also land the IoT-backed state that issue requires.
Traces: cloudcontrol__iot.cloudcontrol-created-iot-job-template-serves-iot-reads-then-delete-removes-it.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1).

cloudcontrol__iot.cloudcontrol-created-iot-job-template-serves-iot-reads-then-delete-removes-it [error]: botocore.errorfactory.TypeNotFoundException: An error occurred (TypeNotFoundException) when calling the CreateResource operation: The type 'AWS::IoT::JobTemplate' cannot be found. The failing call is the check's first Cloud Control request, so none of the IoT-side assertions (DescribeJobTemplate ARN/description/document, ListTagsForResource, ListJobTemplates, and the post-delete ResourceNotFoundException "Job Template <id> cannot be found.") were reached.

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>), iot = boto3.client("iot", endpoint_url=<emulator>).

1. cc.create_resource(TypeName="AWS::IoT::JobTemplate", DesiredState=json.dumps({"JobTemplateId": "<id>", "Description": "maintenance sweep", "Document": json.dumps({"steps": ["inspect", "report"]}), "Tags": [{"Key": "sim2real", "Value": "<id>"}]})) → must be accepted and settle to SUCCESS with Identifier "<id>"; observed TypeNotFoundException "The type 'AWS::IoT::JobTemplate' cannot be found."
2. iot.describe_job_template(jobTemplateId="<id>") → must return jobTemplateArn arn:<partition>:iot:<region>:<account>:jobtemplate/<id>, the description and the document; iot.list_tags_for_resource(resourceArn=<that arn>) must return the tag; iot.list_job_templates() must list the id.
3. cc.delete_resource(TypeName="AWS::IoT::JobTemplate", Identifier="<id>") → settles SUCCESS, after which iot.describe_job_template answers ResourceNotFoundException "Job Template <id> cannot be found." and ListJobTemplates no longer lists it.
