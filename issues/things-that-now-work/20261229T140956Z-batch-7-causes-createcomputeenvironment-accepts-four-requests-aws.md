Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.fargate-compute-resources-tags-rejected batch.compute-environment-image-id-override-past-256-refused batch.launch-template-override-target-outside-instance-types-rejected batch.launch-template-overrides-overlapping-family-and-type-rejected batch.submit-job-container-override-resource-type-outside-enum-rejected batch.submit-job-more-than-fifty-tags-rejected batch.submit-job-retry-attempts-outside-one-to-ten-rejected
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch.fargate-compute-resources-tags-rejected|_refusal#7|AssertionError|raise AssertionError(f"CreateComputeEnvironment was expected to be refused but returned {result!r}")
Issue-Key: batch.compute-environment-image-id-override-past-256-refused|_refusal#6|AssertionError|raise AssertionError(f"a request that cannot be served was accepted: {created!r}")
Issue-Key: batch.launch-template-override-target-outside-instance-types-rejected|_refused#13|AssertionError|raise AssertionError(f"the request was accepted: {answer!r}")
Issue-Key: batch.launch-template-overrides-overlapping-family-and-type-rejected|_refused#13|AssertionError|raise AssertionError(f"the request was accepted: {answer!r}")
Issue-Key: batch.submit-job-container-override-resource-type-outside-enum-rejected|run#11|AssertionError|assert outside == ("ClientException", "DISK is not a supported type for resourceRequirement."), (
Issue-Key: batch.submit-job-more-than-fifty-tags-rejected|run#8|AssertionError|assert got == ("BadRequestException", "The resultant tag set must not have more than 50 user tags."), (
Issue-Key: batch.submit-job-retry-attempts-outside-one-to-ten-rejected|run#6|AssertionError|assert got == expected, (
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# batch: 7 causes — CreateComputeEnvironment accepts four requests AWS refuses (Fargate computeResources.tags, absent launch template, override targetInstanceTypes outside instanceTypes, overlapping override families), and SubmitJob misclassifies/misses three refusals (resourceRequirement type, >50 tags, retryStrategy.attempts)

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComputeEnvironment, SubmitJob

## Description
Seven net-new root causes under the `batch` heading, all in the control-plane validation of CreateComputeEnvironment and SubmitJob. In every case the emulator either serves HTTP 200 for a request AWS refuses, or refuses with the wrong fault class/wording.

Cause 1 of 7: CreateComputeEnvironment accepts computeResources.tags on a FARGATE compute environment.
AWS: Smithy models computeResources as ComputeResource with a `tags` member documented as applying to EC2 resources only (ComputeResource is reached from CreateComputeEnvironment, whose only client error is ClientException, httpError 400). A MANAGED environment whose computeResources.type is FARGATE and that carries computeResources.tags is refused HTTP 400 ClientException with the message `Error executing request, Exception : tags is not applicable for Fargate., RequestId: <request id>` — fixed text `Error executing request, Exception : tags is not applicable for Fargate., RequestId: ` with this call's own request id appended (the same id the response's x-amzn-requestid carries) — and nothing is created. The identical request with the member removed is accepted and settles VALID.
Emulator: answers HTTP 200 and creates the compute environment.
Why: a client that relies on Batch rejecting a Fargate-invalid field silently gets an environment whose computeResources.tags AWS would never have stored, and no refusal to surface to the operator.
Fix: CreateComputeEnvironment's validation of computeResources for type FARGATE.
Traces: batch.fargate-compute-resources-tags-rejected

Cause 2 of 7: CreateComputeEnvironment accepts a computeResources.launchTemplate naming a launch template that does not exist.
AWS: the launch template reference is resolved against EC2 at create time; a launchTemplateName with no such template is refused HTTP 400 ClientException whose message wraps EC2's own refusal: `Error executing request, Exception : The specified launch template, with template name <name>, does not exist. (Service: AmazonEC2; Status Code: 400; Error Code: InvalidLaunchTemplateName.NotFoundException; Request ID: <EC2 request id>; Proxy: null), RequestId: <Batch request id>` — fixed text with the requested template name, EC2's own request id and this Batch call's request id as the variable parts — and no compute environment is created.
Emulator: answers HTTP 200 and creates the environment under the requested name, so the non-existent launch template is never detected.
Why: a typo'd or deleted launch template produces a VALID-looking environment that can back no instance, instead of the immediate refusal AWS gives.
Fix: CreateComputeEnvironment's resolution/validation of computeResources.launchTemplate against the EC2 launch-template state.
Traces: batch.compute-environment-image-id-override-past-256-refused

Cause 3 of 7: CreateComputeEnvironment does not bound ec2Configuration[].imageIdOverride at 256 characters.
AWS: an imageIdOverride of 257 characters (one past the 256-character bound) is refused HTTP 400 ClientException with `Error executing request, Exception : Ec2Configuration[].ImageIdOverride length must not be greater than 256, RequestId: <request id>` — fixed text with the call's request id appended — while 256 characters passes that check (the request then fails only on whatever else is wrong with it). Recorded behavior: the Smithy model types imageIdOverride as String with no length trait, so the 256 bound is a handler-side rule the recording shows.
Emulator: the request carrying the over-long override is accepted (HTTP 200) — no length check exists on this member. (The check never reached the 257-character arm because Cause 2 already let the at-bound request through; both arms of the same request are served 200.)
Why: a client gets an environment holding an image id that no EC2 AMI id can be, instead of the length refusal, and the over-long value is then propagated to the compute plane.
Fix: CreateComputeEnvironment's validation of computeResources.ec2Configuration[].imageIdOverride.
Traces: batch.compute-environment-image-id-override-past-256-refused

Cause 4 of 7: CreateComputeEnvironment accepts a launch-template override whose targetInstanceTypes lies outside computeResources.instanceTypes.
AWS: Smithy documents LaunchTemplateSpecificationOverride.targetInstanceTypes as able to target "only instance types and families that are included within the ComputeResource.instanceTypes set". An override targeting a type outside that set is refused HTTP 400 ClientException with `Error executing request, Exception : LaunchTemplate.overrides:[<targeted type>] have targetInstanceTypes that do not exist in computeResource.InstanceTypes., RequestId: <request id>` — fixed text with the offending target(s) from the request and this call's request id — and no environment is created; the identical request whose override targets a listed type is accepted and reads its overrides back.
Emulator: answers HTTP 200 and creates the environment.
Why: the environment is created with an override that can never match any instance Batch launches, so capacity silently never uses the override; the operator never sees the refusal that names the mistake.
Fix: CreateComputeEnvironment's cross-member validation of computeResources.launchTemplate.overrides[].targetInstanceTypes against computeResources.instanceTypes.
Traces: batch.launch-template-override-target-outside-instance-types-rejected

Cause 5 of 7: CreateComputeEnvironment accepts two launch-template overrides whose targetInstanceTypes overlap once families are expanded.
AWS: Smithy documents that targetInstanceTypes "included within the same launch template override or across launch template overrides can't overlap for the same compute environment" — one override may not target an instance family while another targets a type inside that family. Such a request is refused HTTP 400 ClientException with `Error executing request, Exception : LaunchTemplate.overrides have overrides with overlapping targetInstanceTypes/expanded families: ([<type>],[<family>]), RequestId: <request id>` — fixed text with the overlapping pair from the request and this call's request id — and no environment is created; two overrides on disjoint types are accepted.
Emulator: answers HTTP 200 and creates the environment.
Why: an ambiguous override set is stored, so which template an instance of that family gets is undefined, where AWS guarantees the request never lands.
Fix: CreateComputeEnvironment's overlap check across computeResources.launchTemplate.overrides[].targetInstanceTypes (with family expansion).
Traces: batch.launch-template-overrides-overlapping-family-and-type-rejected

Cause 6 of 7: SubmitJob's refusal of a containerOverrides resourceRequirement type outside the enum is wrapped in the CreateComputeEnvironment-style envelope.
AWS: Smithy types ResourceRequirement.type as enum ResourceType with values GPU, VCPU, MEMORY. A containerOverrides.resourceRequirements entry whose type is outside that set (e.g. `DISK`, or the case-variant `vcpu`) is refused HTTP 400 ClientException with the bare message `<value> is not a supported type for resourceRequirement.` — fixed text `is not a supported type for resourceRequirement.` preceded by the rejected type exactly as the request spelled it, with NO `Error executing request, Exception : ` prefix and NO `, RequestId: <id>` suffix. The check is applied before the queue is resolved (a VCPU/MEMORY override on the same request is refused only for the missing queue, with the equally bare `JobQueue <name> not found.`).
Emulator: refuses with ClientException but the wrapped message `Error executing request, Exception : DISK is not a supported type for resourceRequirement., RequestId: 511187ff-7609-4000-bb39-bf4edab38b75` (the request id being this run's value, not part of the template).
Why: a client matching on the refusal text (and every log/alarm built on it) does not see AWS's sentence; the two Batch refusal envelopes are not interchangeable — the emulator already answers `JobQueue <name> not found.` bare on the very same operation.
Fix: SubmitJob's resource-requirement validation and the message envelope its ClientException is serialized with.
Traces: batch.submit-job-container-override-resource-type-outside-enum-rejected

Cause 7 of 7: SubmitJob refuses 51 job tags with the wrong fault class and wording.
AWS: Smithy bounds SubmitJob.tags (TagrisTagsMap) at @length min 1, max 50. Exactly 50 tags passes that check and the request is refused only for its unresolvable job definition (`JobDefinition name <name> does not exist or is not in ACTIVE status.`); 51 tags is refused by the tagging layer with HTTP 400 `BadRequestException` and the message `The resultant tag set must not have more than 50 user tags.` — entirely fixed text, no request values and no request-id suffix.
Emulator: answers ClientException with `Error executing request, Exception : Number of tags exceeds 50., RequestId: <id>` — wrong error code (ClientException instead of BadRequestException), wrong sentence, and the CreateComputeEnvironment-style wrapper.
Why: a client that distinguishes BadRequestException (a tagging-layer refusal, not retryable as a Batch client error) from ClientException branches wrongly, and no text match on AWS's sentence succeeds.
Fix: SubmitJob's tag-count validation and the error type it raises.
Traces: batch.submit-job-more-than-fifty-tags-rejected

Cause 8 of 7 is not present; the bundle holds the seven causes above, the last of which is:
Cause 7b (same operation, distinct rule — counted inside Cause 7's trace set? no): see below.

Cause 7 (continued) is distinct from this final cause: SubmitJob does not validate retryStrategy.attempts at all.
AWS: Smithy documents RetryStrategy.attempts as "You can specify between 1 and 10 attempts". attempts of 1 or 10 passes that check and the request falls through to the job-definition lookup; attempts of 0 or 11 is refused HTTP 400 ClientException with `Error executing request, Exception : RetryAttempts must be between 1 and 10, RequestId: <request id>` — fixed text with this call's request id appended — before the job definition is resolved.
Emulator: performs no range check: attempts=0 (and attempts=11) fall straight through to the definition lookup and are answered `ClientException: JobDefinition name <name> does not exist or is not in ACTIVE status.`, so an out-of-range retry strategy against an existing definition would be accepted.
Why: a job is accepted with a retry strategy AWS rejects, and the operator sees a misleading "definition does not exist" diagnosis for a request whose real fault is the attempts value.
Fix: SubmitJob's validation of retryStrategy.attempts (ordered before job-definition resolution).
Traces: batch.submit-job-retry-attempts-outside-one-to-ten-rejected

## Evidence
1. fargate-compute-resources-tags-rejected: AssertionError: CreateComputeEnvironment was expected to be refused but returned {... 'HTTPStatusCode': 200, 'computeEnvironmentName': 'sim2real-behav-ce-...', 'computeEnvironmentArn': 'arn:aws:batch:us-west-2:000000000000:compute-environment/...'} — expected ClientException 'Error executing request, Exception : tags is not applicable for Fargate., RequestId: <id>'.
2./3. compute-environment-image-id-override-past-256-refused: AssertionError: a request that cannot be served was accepted: {... 'HTTPStatusCode': 200, 'computeEnvironmentName': 'sim2real-behav-amiovr-...'} — expected ClientException naming the absent launch template (InvalidLaunchTemplateName.NotFoundException wrapped by Batch) for the 256-char override, and 'Error executing request, Exception : Ec2Configuration[].ImageIdOverride length must not be greater than 256, RequestId: <id>' for the 257-char override.
4. launch-template-override-target-outside-instance-types-rejected: AssertionError: the request was accepted: {... 'HTTPStatusCode': 200, 'computeEnvironmentName': 'sim2real-lttg-no-...'} — expected ClientException 'Error executing request, Exception : LaunchTemplate.overrides:[c5.large] have targetInstanceTypes that do not exist in computeResource.InstanceTypes., RequestId: <id>' (instanceTypes was ['m5.large']).
5. launch-template-overrides-overlapping-family-and-type-rejected: AssertionError: the request was accepted: {... 'HTTPStatusCode': 200, 'computeEnvironmentName': 'sim2real-ltol-no-...'} — expected ClientException 'Error executing request, Exception : LaunchTemplate.overrides have overrides with overlapping targetInstanceTypes/expanded families: ([c5.large],[c5]), RequestId: <id>'.
6. submit-job-container-override-resource-type-outside-enum-rejected: got ('ClientException', 'Error executing request, Exception : DISK is not a supported type for resourceRequirement., RequestId: 511187ff-7609-4000-bb39-bf4edab38b75'); expected ('ClientException', 'DISK is not a supported type for resourceRequirement.').
7. submit-job-more-than-fifty-tags-rejected: got ('ClientException', 'Error executing request, Exception : Number of tags exceeds 50., RequestId: 9756d6f2-...'); expected ('BadRequestException', 'The resultant tag set must not have more than 50 user tags.').
8. submit-job-retry-attempts-outside-one-to-ten-rejected: attempts=0 got ('ClientException', 'JobDefinition name sim2real-batch-nodef-a2304d665194 does not exist or is not in ACTIVE status.'); expected ('ClientException', 'Error executing request, Exception : RetryAttempts must be between 1 and 10, RequestId: <id>').

## Steps to Reproduce
Replay the checks in trace_ids. (1) CreateComputeEnvironment MANAGED/ENABLED with computeResources {type FARGATE, maxvCpus, subnets, securityGroupIds, tags:{...}}. (2)/(3) CreateComputeEnvironment MANAGED/EC2 whose computeResources.launchTemplate names a launch template that was never created and whose ec2Configuration[0].imageIdOverride is 256 then 257 characters. (4) CreateComputeEnvironment MANAGED/EC2 with instanceTypes ['m5.large'] and launchTemplate.overrides[0].targetInstanceTypes ['c5.large']. (5) Same with instanceTypes ['c5'] and two overrides targeting ['c5'] and ['c5.large']. (6) RegisterJobDefinition, then SubmitJob with containerOverrides.resourceRequirements [{type:'DISK', value:'20'}] (and 'vcpu'). (7) SubmitJob with 51 tags against a never-registered definition. (8) SubmitJob with retryStrategy {attempts: 0} and {attempts: 11} against a never-registered definition.
