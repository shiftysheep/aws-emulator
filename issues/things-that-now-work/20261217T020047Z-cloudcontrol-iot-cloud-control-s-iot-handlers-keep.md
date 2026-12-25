Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__iot.cloudcontrol-created-iot-job-template-serves-iot-reads-then-delete-removes-it cloudcontrol__iot.cloudcontrol-update-of-iot-job-template-rejected-while-thing-patch-applies
Issue-Key: cloudcontrol__iot|DescribeJobTemplate|ResourceNotFoundException
Issue-Key: cloudcontrol__iot|UpdateResource|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.iot#AWSIotService
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# cloudcontrol__iot: Cloud Control's IoT handlers keep private state — a Cloud-Control-created job template is invisible to IoT, and an IoT-created thing is invisible to UpdateResource

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResource

## Description
TWO net-new root causes, the two directions of one split between Cloud Control's AWS::IoT::* handlers and the IoT service's own state. A fixer must close both.

Cause 1 of 2: a job template created through Cloud Control does not exist in IoT.
AWS: CreateResource(TypeName="AWS::IoT::JobTemplate") provisions the real job template; once the request reaches SUCCESS, iot:DescribeJobTemplate(jobTemplateId=<id>) returns it with the description and document the desired state carried, and a Cloud Control DeleteResource removes it from IoT too.
Emulator: iot:DescribeJobTemplate is refused with ResourceNotFoundException "Job Template <id> cannot be found." after Cloud Control reported the create succeeded.
Why: Cloud Control reports provisioning success for a resource the owning service does not have, so anything that reads or uses the template through IoT fails, and a caller cannot tell the resource was never really made.
Fix: the AWS::IoT::JobTemplate handler's state, which must write into IoT's job-template store.
Traces: cloudcontrol__iot.cloudcontrol-created-iot-job-template-serves-iot-reads-then-delete-removes-it.

Cause 2 of 2: a thing created through the IoT API cannot be patched through Cloud Control.
AWS: a thing created with iot:CreateThing is the same resource Cloud Control updates: UpdateResource(TypeName="AWS::IoT::Thing", Identifier=<thing name>, PatchDocument=[{"op":"replace","path":"/AttributePayload/Attributes/<key>","value":"<v>"}]) settles SUCCESS and iot:DescribeThing shows the patched attribute.
Emulator: UpdateResource is refused with ResourceNotFoundException "AWS::IoT::Thing Handler returned status FAILED: Resource of type 'AWS::IoT::Thing' with identifier '<thing name>' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)" — fixed text apart from the type name, the identifier copied from the request and the generated token.
Why: the mirror image of Cause 1 — Cloud Control cannot see resources the owning service created, so it is unusable as a uniform control plane over resources provisioned any other way, and the refusal wrongly tells the caller the thing does not exist.
Fix: the AWS::IoT::Thing handler's state resolution, which must read IoT's thing registry.
Traces: cloudcontrol__iot.cloudcontrol-update-of-iot-job-template-rejected-while-thing-patch-applies (this check fails on its positive control, before reaching its AWS::IoT::JobTemplate assertion).

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1). Thing names, template ids and request tokens below are per-run fill-ins of the template.

Cause 1 — cloudcontrol__iot.cloudcontrol-created-iot-job-template-serves-iot-reads-then-delete-removes-it: botocore.errorfactory.ResourceNotFoundException when calling DescribeJobTemplate: "Job Template sim2real-xsvc-ccjtl-f984268469ee cannot be found." after the Cloud Control create.

Cause 2 — cloudcontrol__iot.cloudcontrol-update-of-iot-job-template-rejected-while-thing-patch-applies: botocore.errorfactory.ResourceNotFoundException when calling UpdateResource: "AWS::IoT::Thing Handler returned status FAILED: Resource of type 'AWS::IoT::Thing' with identifier 'sim2real-xsvc-cct-46b59e7c253a' was not found. (HandlerErrorCode: NotFound, RequestToken: <token>)", for a thing created moments earlier with iot.create_thing(thingName=..., attributePayload={"attributes": {"stage": "one"}}).

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>), iot = boto3.client("iot", endpoint_url=<emulator>).

Cause 1: cc.create_resource(TypeName="AWS::IoT::JobTemplate", DesiredState='{"JobTemplateId":"<id>","Description":"...","Document":"{\\"operation\\":\\"noop\\"}"}'), poll to SUCCESS, then iot.describe_job_template(jobTemplateId="<id>") → must return the template; observed ResourceNotFoundException "Job Template <id> cannot be found.".
Cause 2: iot.create_thing(thingName="<thing>", attributePayload={"attributes": {"stage": "one"}}), then cc.update_resource(TypeName="AWS::IoT::Thing", Identifier="<thing>", PatchDocument='[{"op":"replace","path":"/AttributePayload/Attributes/stage","value":"two"}]') → must settle SUCCESS and iot.describe_thing must read {"stage": "two"}; observed ResourceNotFoundException from UpdateResource.
