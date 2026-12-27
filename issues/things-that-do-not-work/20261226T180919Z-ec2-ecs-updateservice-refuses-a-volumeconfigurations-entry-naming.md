Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected
Issue-Key: ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected|run#31|AssertionError|assert (message.startswith("The volume name '")
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 24082586704022012febee28351711e5b2615c02

# ec2__ecs: UpdateService refuses a volumeConfigurations entry naming an unknown volume with its own wording instead of AWS's 'The volume name '<name>' in your request does not have a matching volume in your Task Definition that is configurable at launch.'

> _Note: this issue was identified against the code base at commit `24082586704022012febee28351711e5b2615c02`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
One net-new root cause under the `### ec2__ecs` heading of this replay. The failing check carried neither an ALREADY FILED nor an OWNED by marker, so the replay placed it on no existing issue.

Cause 1 of 1: UpdateService correctly REFUSES a volumeConfigurations entry whose name matches no configuredAtLaunch volume in the target task definition, with the right status and error code, but the refusal message is a different fixed sentence from AWS's. Failing check: ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models UpdateService input volumeConfigurations: ServiceVolumeConfigurations with error InvalidParameterException (errorKind client, httpError 400 defaulted). ServiceVolumeConfiguration.name is required and documented "The name of the volume. This value must match the volume name from the Volume object in the task definition", and the shape is documented as "The configuration for a volume specified in the task definition as a volume that is configured at launch time." The message wording is recorded behavior only. Recorded behavior: the refusal is HTTP 400 InvalidParameterException with the message `The volume name '<name>' in your request does not have a matching volume in your Task Definition that is configurable at launch.` Its FIXED text is the opening `The volume name '` and the tail `' in your request does not have a matching volume in your Task Definition that is configurable at launch.`; its one VARIABLE part is the volume name, copied verbatim from the request's volumeConfigurations[].name. The refusal must also be inert: the service stays on its previous task-definition revision, its deployment list is unchanged (same deployment ids), and the already-RUNNING task is not replaced.
Emulator: HTTP 400 InvalidParameterException — correct status and code — but the message reads `The name of the volume '<name>' must match the name of a volume that was configuredAtLaunch in the task definition.` The request's volume name is interpolated in the right place, but both halves of the fixed text differ: the opening is `The name of the volume '` instead of `The volume name '`, and the tail is `' must match the name of a volume that was configuredAtLaunch in the task definition.` instead of AWS's `' in your request does not have a matching volume in your Task Definition that is configurable at launch.` The emulator also leaks the wire member spelling `configuredAtLaunch` into prose, where AWS writes "configurable at launch".
Why:      the message is the only part of this response that separates one UpdateService InvalidParameterException from the many others the operation can raise (bad platform version, missing role, unknown volume, incompatible network configuration...). A client that classifies the refusal by matching the sentence — and CloudFormation/CDK, which surface this string verbatim in a stack event when a service update is rejected — sees text no AWS runbook, regression suite or log pattern recognises, so a correctly-refused request is reported as an unknown failure and operators cannot find the fix for it.
Fix:      the UpdateService volumeConfigurations validation in the ecs service — emit AWS's exact sentence, interpolating only the offending volume name from the request, and keep the refusal inert with respect to the service's revision, deployments and running tasks.
Traces:   ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected. The same divergent sentence also fails ecs.update-service-volume-name-not-in-task-definition-rejected under the `ecs` heading, filed separately because an issue carries one service token; fixing the shared validation closes both.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 924/1109 passed (83.3%), 121 mismatched, 64 errored, 0 skipped, bootstrap_signal false. Heading `### ec2__ecs`: 22/35 (63%), 13 failed; 12 carried an OWNED by marker, this one did not.

[mismatch] ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected
  Setup that passes: CreateCluster; two FARGATE/awsvpc (cpu 256, memory 512) revisions of one family — a plain one and one declaring volumes=[{'name':'data','configuredAtLaunch':True}]; CreateService on the plain revision with desiredCount 1 and awsvpcConfiguration; one task RUNNING; an ecs.amazonaws.com infrastructure role with least-privilege EBS CreateVolume/CreateTags/Attach/Detach/DeleteVolume permissions.
  Call: UpdateService(cluster=<c>, service=<s>, taskDefinition=<the configuredAtLaunch revision>, volumeConfigurations=[{'name':'elsewhere','managedEBSVolume':{'roleArn':<role>,'volumeType':'gp3','sizeInGiB':3,'tagSpecifications':[...]}}]).
  expected: HTTP 400, Error.Code == 'InvalidParameterException' (asserted and already correct) and Error.Message beginning with the fixed opening `The volume name '`, containing the request's volume name in quotes, and ending with the fixed tail `' in your request does not have a matching volume in your Task Definition that is configurable at launch.`; afterwards DescribeServices must still report the PLAIN task definition, the same deployment ids as before the call, and the original task still RUNNING.
  actual:   HTTP 400 InvalidParameterException with Message "The name of the volume 'elsewhere' must match the name of a volume that was configuredAtLaunch in the task definition."
  AssertionError (check line 229): refusal message "The name of the volume 'elsewhere' must match the name of a volume that was configuredAtLaunch in the task definition."
  Note: 'elsewhere' is this run's requested volume name and 'data' this run's declared volume name — neither is part of the requirement; the requirement is the surrounding fixed text plus interpolation of whatever name the request carried.
  Smithy: UpdateService.volumeConfigurations -> ServiceVolumeConfigurations; ServiceVolumeConfiguration.name required ("This value must match the volume name from the Volume object in the task definition"); InvalidParameterException errorKind client, httpError 400.

## Steps to Reproduce
Boot the emulator from this checkout.
1. Create (or resolve) a subnet and security group; create an IAM role trusted by ecs.amazonaws.com with the EBS volume policy (ec2:CreateVolume, ec2:CreateTags, ec2:Describe*, ec2:AttachVolume, ec2:DetachVolume, ec2:DeleteVolume).
2. CreateCluster.
3. RegisterTaskDefinition twice in one family with requiresCompatibilities=['FARGATE'], networkMode='awsvpc', cpu='256', memory='512': once plain, once with volumes=[{'name':'data','configuredAtLaunch':True}] mounted by the container at /mnt/data.
4. CreateService on the PLAIN revision with desiredCount=1, launchType='FARGATE' and awsvpcConfiguration; wait for one task to reach RUNNING; record DescribeServices' deployment ids.
5. UpdateService(cluster=<c>, service=<s>, taskDefinition=<the configuredAtLaunch revision>, volumeConfigurations=[{'name':'elsewhere','managedEBSVolume':{'roleArn':<role>,'volumeType':'gp3','sizeInGiB':3}}]).
   Expected: InvalidParameterException with Message "The volume name 'elsewhere' in your request does not have a matching volume in your Task Definition that is configurable at launch."
   Observed: InvalidParameterException with Message "The name of the volume 'elsewhere' must match the name of a volume that was configuredAtLaunch in the task definition."
6. Confirm the refusal is inert: DescribeServices still reports the plain task definition, the same deployment ids, and the original task still RUNNING.
7. Re-replay ec2__ecs.update-service-volume-configuration-for-an-unknown-volume-name-rejected (and ecs.update-service-volume-name-not-in-task-definition-rejected, which the same validation fixes).
