Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.capacity-provider-instance-warmup-above-9999-rejected ecs.create-service-alarms-with-external-controller-rejected ecs.create-service-on-deleting-task-definition-revision-rejected ecs.create-service-rejects-lambda-hook-without-target-arn ecs.register-task-definition-neuron-device-count-rejected ecs.run-task-client-token-of-65-characters-rejected ecs.run-task-started-by-of-129-characters-rejected ecs.run-task-with-fifty-one-tags-rejected ecs.update-service-volume-name-not-in-task-definition-rejected ecs.update-service-ebs-volume-without-role-arn-rejected
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.capacity-provider-instance-warmup-above-9999-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ecs.create-service-alarms-with-external-controller-rejected|_refusal#12|AssertionError|raise AssertionError(f"the request was expected to be refused, but AWS answered {answer!r}")
Issue-Key: ecs.create-service-on-deleting-task-definition-revision-rejected|run#18|AssertionError|assert got == ("InvalidParameterException", "TaskDefinition is delete_in_progress"), (
Issue-Key: ecs.create-service-rejects-lambda-hook-without-target-arn|_refusal#32|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: ecs.register-task-definition-neuron-device-count-rejected|_refusal#5|AssertionError|raise AssertionError(f"the request was expected to be refused, but AWS answered {answer!r}")
Issue-Key: ecs.run-task-client-token-of-65-characters-rejected|_rejection#27|AssertionError|raise AssertionError(f"the call succeeded where a refusal was expected: {answer!r}")
Issue-Key: ecs.run-task-started-by-of-129-characters-rejected|_refusal#27|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {result!r}")
Issue-Key: ecs.run-task-with-fifty-one-tags-rejected|run#27|AssertionError|assert got == ("ClientException", "Tag Limit Exceeded."), (
Issue-Key: ecs.update-service-volume-name-not-in-task-definition-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ecs.update-service-ebs-volume-without-role-arn-rejected|run#17|AssertionError|assert got == ("InvalidParameterException", _NO_ROLE_MESSAGE), (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ecs: 10 net-new causes — Create/Run/Register/Update accept requests AWS refuses, and three refusals answer emulator-authored messages

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Ten net-new validation root causes on the ECS control plane. Related open issues (20261216T235015Z-ecs-operations-accept-parameter-combinations-aws-refuses-with.md, 20261216T235015Z-ecs-parameter-refusals-answer-aws-s-error-class.md) describe the same families but carry none of the checks below.

Cause 1 of 10: UpdateCapacityProvider accepts an `instanceWarmupPeriod` past the accepted maximum.
AWS: ManagedScaling.instanceWarmupPeriod is accepted up to 9999 s; 10000 is refused with `ClientException` and the message "The managed scaling instance warmup period value is invalid. Specify an integer greater than or equal to 0 and less than or equal to 9999 and try again." (fixed text; no variable part), and the stored value is left as it was.
Emulator: HTTP 200, and the provider reads back `managedScaling.instanceWarmupPeriod: 10000` with updateStatus UPDATE_IN_PROGRESS.
Why: a client learns a warm-up the real service rejects, and the provider's scaling behaviour silently differs.
Fix: UpdateCapacityProvider/CreateCapacityProvider validation of managedScaling.
Traces: ecs.capacity-provider-instance-warmup-above-9999-rejected.

Cause 2 of 10: CreateService accepts `deploymentConfiguration.alarms` together with an EXTERNAL deployment controller.
AWS: deployment alarms belong to the ECS rolling/blue-green controllers; with `deploymentController.type = EXTERNAL` the request is refused with a 400 InvalidParameterException naming the unsupported combination.
Emulator: HTTP 200 returning a service with both `deploymentController: {'type': 'EXTERNAL'}` and `deploymentConfiguration.alarms: {'alarmNames': [...], 'rollback': True, 'enable': True}`.
Why: a client believes alarm-based rollback is armed on a service whose deployments ECS does not drive at all.
Fix: CreateService validation (deployment configuration vs controller type).
Traces: ecs.create-service-alarms-with-external-controller-rejected.

Cause 3 of 10: CreateService on a DELETE_IN_PROGRESS task-definition revision answers the wrong message.
AWS: `InvalidParameterException` with message "TaskDefinition is delete_in_progress" — fixed text naming the revision's state.
Emulator: `InvalidParameterException` with "TaskDefinition is inactive", reporting INACTIVE for a revision that is being deleted.
Why: a client that branches on the state in the message (retry vs re-register) takes the wrong branch.
Fix: CreateService's task-definition state check (message selection per revision status).
Traces: ecs.create-service-on-deleting-task-definition-revision-rejected.

Cause 4 of 10: CreateService accepts an `AWS_LAMBDA` lifecycle hook with no `hookTargetArn`.
AWS: Smithy DeploymentLifecycleHook.hookTargetArn — "You must provide this parameter when configuring an AWS_LAMBDA lifecycle hook"; the request is refused with a 400 InvalidParameterException naming hookTargetArn.
Emulator: HTTP 200, service created with `lifecycleHooks: [{'targetType': 'AWS_LAMBDA', 'roleArn': ..., 'lifecycleStages': ['PRE_SCALE_UP']}]` and no hook target.
Why: the deployment later has a hook with nothing to invoke; the client only discovers it mid-rollout instead of at create time.
Fix: CreateService/UpdateService validation of deploymentConfiguration.lifecycleHooks.
Traces: ecs.create-service-rejects-lambda-hook-without-target-arn.

Cause 5 of 10: RegisterTaskDefinition accepts a NeuronDevice resource requirement AWS refuses.
AWS: `ResourceType` includes NeuronDevice (Smithy enum GPU|InferenceAccelerator|NeuronDevice) but the count/launch-type combination used here is refused with a 400 ClientException/InvalidParameterException, so no revision is created.
Emulator: HTTP 200, revision 1 registered with `resourceRequirements: [{'value': '1', 'type': 'NeuronDevice'}]` and compatibilities ['EC2','MANAGED_INSTANCES'].
Why: a client registers a revision real AWS never accepted and only fails when placement is attempted.
Fix: RegisterTaskDefinition validation of containerDefinitions[].resourceRequirements.
Traces: ecs.register-task-definition-neuron-device-count-rejected.

Cause 6 of 10: RunTask accepts a `clientToken` of 65 characters.
AWS: RunTask.clientToken is capped at 64 characters; a longer value is refused with a 400 before any task is started.
Emulator: HTTP 200 with a PROVISIONING task.
Why: idempotency keys longer than the real cap appear to work, then fail against AWS.
Fix: RunTask input validation (clientToken length).
Traces: ecs.run-task-client-token-of-65-characters-rejected.

Cause 7 of 10: RunTask accepts a `startedBy` of 129 characters.
AWS: RunTask.startedBy is capped at 128 characters; 129 is refused with a 400 and no task runs.
Emulator: HTTP 200 with a PROVISIONING task carrying the 129-character `startedBy` verbatim.
Why: a client that keys tasks by startedBy builds values AWS refuses.
Fix: RunTask input validation (startedBy length).
Traces: ecs.run-task-started-by-of-129-characters-rejected.

Cause 8 of 10: RunTask with 51 tags is refused with the wrong error class and an emulator-authored message.
AWS: `ClientException` with message "Tag Limit Exceeded." (fixed text, no variable part) and the cluster keeps running only the tasks it had.
Emulator: `InvalidParameterException` with "1 validation error detected: Value '51 items' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50".
Why: a client catching ClientException for tag-limit handling sees an InvalidParameterException instead and does not recognise the condition.
Fix: RunTask tag validation (error class + message).
Traces: ecs.run-task-with-fifty-one-tags-rejected.

Cause 9 of 10: UpdateService accepts `volumeConfigurations` naming a volume absent from the service's task definition.
AWS: the named volume must exist in the revision and be `configuredAtLaunch`; otherwise a 400 InvalidParameterException naming the volume is returned and no deployment starts.
Emulator: HTTP 200 and a new PRIMARY deployment carrying `volumeConfigurations: [{'name': 'elsewhere', 'managedEBSVolume': {...}}]`.
Why: a typo'd volume name produces a deployment that cannot be reproduced on AWS, and the client gets no signal.
Fix: UpdateService validation of volumeConfigurations against the target revision's volumes.
Traces: ecs.update-service-volume-name-not-in-task-definition-rejected.

Cause 10 of 10: UpdateService's refusal of a managed EBS volume without `roleArn` carries an emulator-authored message.
AWS: `InvalidParameterException` with "An ECS Infrastructure Role is required for ECS managed EBS volumes. Specify a roleArn in the managedEBSVolume configuration and try again." (fixed text; Smithy marks ServiceManagedEBSVolumeConfiguration.roleArn required).
Emulator: `InvalidParameterException` with "1 validation error detected: Value null at 'volumeConfigurations.1.member.managedEBSVolume.roleArn' failed to satisfy constraint: Member must not be null" — a generated constraint message instead of AWS's sentence.
Why: a client surfacing the message to an operator shows text (and a member path) AWS never emits.
Fix: UpdateService volume validation message.
Traces: ecs.update-service-ebs-volume-without-role-arn-rejected.

## Evidence
1: expected ('ClientException', 'The managed scaling instance warmup period value is invalid. Specify an integer greater than or equal to 0 and less than or equal to 9999 and try again.'); actual HTTP 200 with instanceWarmupPeriod 10000.
2: expected a 400; actual HTTP 200 service with deploymentController EXTERNAL + deploymentConfiguration.alarms.
3: expected ('InvalidParameterException', 'TaskDefinition is delete_in_progress'); actual ('InvalidParameterException', 'TaskDefinition is inactive').
4: expected a 400 naming hookTargetArn; actual HTTP 200 with lifecycleHooks [{'targetType': 'AWS_LAMBDA', ...}] and no hookTargetArn.
5: expected a refusal; actual HTTP 200 revision with resourceRequirements [{'value': '1', 'type': 'NeuronDevice'}].
6/7: expected a 400; actual HTTP 200 with a PROVISIONING task (clientToken 65 chars / startedBy 129 chars).
8: expected ('ClientException', 'Tag Limit Exceeded.'); actual ('InvalidParameterException', "1 validation error detected: Value '51 items' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50").
9: expected a 400 naming the volume; actual HTTP 200 with volumeConfigurations [{'name': 'elsewhere', ...}].
10: expected ('InvalidParameterException', 'An ECS Infrastructure Role is required for ECS managed EBS volumes. Specify a roleArn in the managedEBSVolume configuration and try again.'); actual ('InvalidParameterException', "1 validation error detected: Value null at 'volumeConfigurations.1.member.managedEBSVolume.roleArn' failed to satisfy constraint: Member must not be null").

## Steps to Reproduce
1. CreateCapacityProvider with managedScaling.instanceWarmupPeriod 120, then UpdateCapacityProvider with 10000 — accepted (cause 1).
2. CreateService with deploymentController EXTERNAL and deploymentConfiguration.alarms — accepted (cause 2).
3. DeregisterTaskDefinition + DeleteTaskDefinitions to put a revision in DELETE_IN_PROGRESS, then CreateService on it — wrong message (cause 3).
4. CreateService with a BLUE_GREEN deploymentConfiguration whose lifecycleHooks entry is targetType AWS_LAMBDA with no hookTargetArn — accepted (cause 4).
5. RegisterTaskDefinition with resourceRequirements [{type: NeuronDevice, value: '1'}] — accepted (cause 5).
6. RunTask with a 65-character clientToken (cause 6) and with a 129-character startedBy (cause 7) — accepted.
7. RunTask with 51 tags — wrong error class/message (cause 8).
8. UpdateService with volumeConfigurations naming a volume not in the revision (cause 9) and with a managedEBSVolume lacking roleArn (cause 10).
