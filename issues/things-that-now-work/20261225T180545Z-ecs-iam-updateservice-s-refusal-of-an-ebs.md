Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected
Issue-Key: ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected|run#26|AssertionError|assert message.startswith("ECS was unable to assume the configured ECS Infrastructure Role '") and (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7

# ecs__iam: UpdateService's refusal of an EBS volume whose infrastructure role ARN names no IAM role truncates the InvalidParameterException message after the role ARN

> _Note: this issue was identified against the code base at commit `0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1: UpdateService correctly refuses a managedEBSVolume whose roleArn names no IAM role, but the refusal message stops after the role ARN and omits the remediation sentence AWS appends.

AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): UpdateService.volumeConfigurations -> ServiceVolumeConfigurations; the refusal is modeled as InvalidParameterException (client error, HTTP 400). Recorded behavior for the message: AWS answers HTTP 400, error code InvalidParameterException, message "ECS was unable to assume the configured ECS Infrastructure Role '<roleArn>'. Please verify that the role being passed has the proper trust relationship with Amazon ECS." The fixed text of that message is everything outside the quotes, i.e. the leading "ECS was unable to assume the configured ECS Infrastructure Role '", the closing "'. " and the whole second sentence "Please verify that the role being passed has the proper trust relationship with Amazon ECS."; the only variable part is <roleArn>, echoed from the request's volumeConfigurations[].managedEBSVolume.roleArn (an account- and run-specific value, never part of the template).

Emulator: the status (400) and the code (InvalidParameterException) are right and the ARN is echoed, but the message ends immediately after the ARN: "ECS was unable to assume the configured ECS Infrastructure Role '<roleArn>'." — the second sentence is missing entirely, so a message ending in "'. Please verify that the role being passed has the proper trust relationship with Amazon ECS." never appears.

Why: a client (or an operator-facing tool) that matches or displays the full AWS refusal text loses the only part of the message that states the cause — that ECS could not assume the role / that the role needs a trust relationship with ecs.amazonaws.com — and assertions on the documented wording fail even though the error class is right.

Fix: the ECS UpdateService handler's volumeConfigurations infrastructure-role validation, where the InvalidParameterException message for an unassumable/absent ECS Infrastructure Role is formatted; it must emit both sentences, with only the role ARN taken from the request.

Traces: ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected.

## Evidence
Suite report, ### ecs__iam:
  [mismatch] ecs__iam.update-service-ebs-volume-role-absent-from-iam-rejected
  AssertionError: the refusal reads "ECS was unable to assume the configured ECS Infrastructure Role 'arn:aws:iam::<account>:role/<role>'."

Expected (HTTP 400, InvalidParameterException): message == "ECS was unable to assume the configured ECS Infrastructure Role '<roleArn>'. Please verify that the role being passed has the proper trust relationship with Amazon ECS."
Actual (HTTP 400, InvalidParameterException): message == "ECS was unable to assume the configured ECS Infrastructure Role '<roleArn>'." — truncated after the ARN.

The check's earlier assertions pass (code is InvalidParameterException, the ARN appears, the message starts with the documented prefix); only the documented trailing sentence is absent.

## Steps to Reproduce
1. CreateCluster.
2. RegisterTaskDefinition (FARGATE, awsvpc, cpu 256, memory 512) for a plain container, and a second revision whose volumes contain {name: scratch, configuredAtLaunch: true} with a matching mountPoint.
3. CreateService on that cluster with the plain revision, desiredCount 0, launchType FARGATE.
4. Call UpdateService with taskDefinition=<volume revision> and volumeConfigurations=[{name: "scratch", managedEBSVolume: {roleArn: "arn:aws:iam::<account>:role/<a role name IAM does not hold>", sizeInGiB: 1}}].
5. Inspect the refusal: HTTP 400 / InvalidParameterException, but the message ends after the role ARN instead of continuing "'. Please verify that the role being passed has the proper trust relationship with Amazon ECS."
