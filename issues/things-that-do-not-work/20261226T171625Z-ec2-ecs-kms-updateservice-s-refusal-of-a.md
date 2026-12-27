Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__kms.update-service-kms-encrypted-volume-on-a-revision-not-configured-at-launch-rejected
Issue-Key: ec2__ecs__kms.update-service-kms-encrypted-volume-on-a-revision-not-configured-at-launch-rejected|run#24|AssertionError|assert got == ("InvalidParameterException", _NOT_CONFIGURABLE), (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.kms#TrentService
Issue-Commit: ac5daff216e8df6105dc355bdbd1e1252deca9f7

# ec2__ecs__kms: UpdateService's refusal of a volumeConfigurations entry with no configuredAtLaunch volume carries an emulator-authored InvalidParameterException message

> _Note: this issue was identified against the code base at commit `ac5daff216e8df6105dc355bdbd1e1252deca9f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1: UpdateService now refuses a managed-EBS volumeConfigurations entry whose named volume is not declared configuredAtLaunch on the target task definition revision — the status (400) and the error code (InvalidParameterException) are right — but the message is the emulator's own sentence instead of AWS's, and it interpolates the volume name AWS never puts in it.

AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): UpdateService takes volumeConfigurations: ServiceVolumeConfigurations and models InvalidParameterException (errorKind client, HTTP 400); ecs#Volume.configuredAtLaunch documents "To configure a volume at launch time, use this task definition revision and specify a volumeConfigurations object when calling the CreateService, UpdateService, RunTask or StartTask APIs". Recorded behavior for the wording: AWS refuses with HTTP 400, code InvalidParameterException and the message `Volume configuration provided but no matching configuredAtLaunch volume found in task definition.` — that whole sentence is FIXED text for this error class; it has no variable parts at all (no volume name, no task-definition ARN, no key ARN are interpolated).

Emulator: answers HTTP 400 with code InvalidParameterException (correct) but the message `The name of the volume 'scratch' must match the name of a volume that was configuredAtLaunch in the task definition.` — here `scratch` is the volume name taken from the request's volumeConfigurations[].name (the only variable part the emulator injects) and the surrounding sentence is emulator-authored fixed text that AWS never emits for this class.

Why: a client that classifies or surfaces this refusal by message — SDK error-handling branches, IaC providers that pattern-match the reason they bubble up, operators reading the failure — sees a sentence AWS never produces, so the "no matching configuredAtLaunch volume" case cannot be recognised and is mistaken for some other parameter rejection. Golden-output and snapshot tests of the refusal text fail against the emulator.

Fix: the message produced by UpdateService's volumeConfigurations validation in the ECS UpdateService handler (the InvalidParameterException raised when no task-definition volume on the target revision matches a supplied volumeConfigurations entry with configuredAtLaunch=true) — it must emit AWS's fixed sentence and interpolate nothing.

Relation to already-open issues (neither covers this, and neither owns this check's replay key now): 20261217T025403Z-ec2-ecs-kms-updateservice-accepts-volumeconfigurations-for-a.md describes the EARLIER mode of this call (the update was ACCEPTED with HTTP 200); the refusal itself and the un-mutated service state now behave as AWS, so only the wording remains divergent. 20261216T235015Z-ecs-parameter-refusals-answer-aws-s-error-class.md describes the same family (ECS parameter refusals answering with emulator-authored messages) for other parameters, not for this UpdateService volumeConfigurations check. A fixed, same-family precedent for the sibling operation is 20261118T053334Z-ec2-ecs-logs-2-net-new-causes-a-7de377.md (RunTask's configuredAtLaunch message) — a different operation and a different sentence.

Traces: ec2__ecs__kms.update-service-kms-encrypted-volume-on-a-revision-not-configured-at-launch-rejected

## Evidence
Expected (AWS): ('InvalidParameterException', 'Volume configuration provided but no matching configuredAtLaunch volume found in task definition.') — HTTP 400; the whole message is fixed text with no request-derived parts.
Actual (emulator): ('InvalidParameterException', "The name of the volume 'scratch' must match the name of a volume that was configuredAtLaunch in the task definition.") — HTTP 400 and the right code, wrong message. Reported by the check as: `AssertionError: an encrypted volume for a revision whose volume is not configuredAtLaunch gave ('InvalidParameterException', "The name of the volume 'scratch' must match the name of a volume that was configuredAtLaunch in the task definition.")` (check_ec2__ecs__kms_update_service_kms_encrypted_volume_on_a_revision_not_configured_at_launch_rejected.py line 207).
In the emulator's message, 'scratch' is the volume name from the request (a per-run/per-request value); the rest of the sentence is the emulator's fixed wording. The assertions that follow the message comparison (service left on its prior revision, no volumeConfigurations stored on the deployment) were not reached in this run, so only the wording is established as divergent.

## Steps to Reproduce
1. CreateKey (KMS) and create an ECS infrastructure role trusting ecs.amazonaws.com with ec2 volume + kms grant permissions on that key.
2. RegisterTaskDefinition (FARGATE, awsvpc) for family F with volumes=[{name:'scratch'}] — i.e. WITHOUT configuredAtLaunch — and a container that mounts sourceVolume 'scratch'.
3. CreateCluster, then CreateService on that revision with desiredCount=0.
4. UpdateService(cluster, service, taskDefinition=<that non-configuredAtLaunch revision>, volumeConfigurations=[{name:'scratch', managedEBSVolume:{encrypted:true, kmsKeyId:<key arn>, sizeInGiB:1, volumeType:'gp3', roleArn:<infrastructure role>}}]).
5. Observe the error: status 400 and code InvalidParameterException are correct, but the message is "The name of the volume 'scratch' must match the name of a volume that was configuredAtLaunch in the task definition." instead of AWS's "Volume configuration provided but no matching configuredAtLaunch volume found in task definition."
