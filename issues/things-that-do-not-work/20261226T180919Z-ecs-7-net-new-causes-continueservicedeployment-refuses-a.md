Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.service-deployment-hook-wait-window ecs.service-deployment-managed-orchestration ecs.create-service-alarms-with-external-controller-rejected ecs.create-service-rejects-lambda-hook-without-target-arn ecs.register-task-definition-neuron-device-count-rejected ecs.run-task-client-token-of-65-characters-rejected ecs.update-service-volume-name-not-in-task-definition-rejected ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|ContinueServiceDeployment|InvalidParameterException
Issue-Key: ecs.create-service-alarms-with-external-controller-rejected|run#13|AssertionError|assert refused == (
Issue-Key: ecs.create-service-rejects-lambda-hook-without-target-arn|run#33|AssertionError|assert (code, message) == ("InvalidParameterException", _EXPECTED_MESSAGE), (
Issue-Key: ecs.register-task-definition-neuron-device-count-rejected|run#8|AssertionError|assert on_ec2 == (
Issue-Key: ecs.run-task-client-token-of-65-characters-rejected|run#28|AssertionError|assert got == ("InvalidParameterException",
Issue-Key: ecs.update-service-volume-name-not-in-task-definition-rejected|run#16|AssertionError|assert got == ("InvalidParameterException", _NO_MATCH_MESSAGE), (
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 24082586704022012febee28351711e5b2615c02

# ecs: 7 net-new causes — ContinueServiceDeployment refuses a hookId the deployment itself issued, and five refusal messages are paraphrased rather than AWS's wording (deployment alarms, Lambda hook target, NeuronDevice, clientToken length, service volume name), plus an ASG-backed capacity-provider RunTask that never converges

> _Note: this issue was identified against the code base at commit `24082586704022012febee28351711e5b2615c02`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ContinueServiceDeployment

## Description
Seven net-new root causes under the `### ecs` heading of this replay. The listed failing checks carried neither an ALREADY FILED nor an OWNED by marker, so the replay placed none of them on an existing issue.

=== Cause 1 of 7: ContinueServiceDeployment refuses a hookId that the deployment itself issued and is reporting as AWAITING_ACTION, so no PAUSE-hook deployment can ever be released. Failing checks: ecs.service-deployment-hook-wait-window, ecs.service-deployment-managed-orchestration.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models ContinueServiceDeployment input {serviceDeploymentArn: String required, hookId: String required, action: DeploymentLifecycleHookAction} -> output {serviceDeploymentArn}, errors AccessDeniedException (403), ClientException (400), InvalidParameterException (400), ServerException (500), ServiceDeploymentNotFoundException (400), UnsupportedFeatureException (400). DeploymentLifecycleHook.targetType documents PAUSE as "Pauses the deployment at the specified lifecycle stage until you call ContinueServiceDeployment to continue or roll back". Message wording is recorded behavior only. Recorded behavior: a hookId read verbatim out of the deployment's own DescribeServiceDeployments `lifecycleHookDetails[].hookId` while that entry reads status AWAITING_ACTION is ACCEPTED (HTTP 200, the response echoes the serviceDeploymentArn), the hook's own actionable window closes, and the deployment advances past the stage; a REPEAT of the same CONTINUE on the same, already-continued hookId is likewise accepted as an idempotent no-op (HTTP 200) and reopens nothing. The refusal sentence `Provided hookId is either completed, unavailable, or not associated with the given Resource ARN` (entirely fixed text — nothing is interpolated from the request) belongs only to a hookId the deployment never issued, or one issued for a different Resource ARN.
Emulator: both checks die on a raw botocore InvalidParameterException out of ContinueServiceDeployment — `An error occurred (InvalidParameterException) when calling the ContinueServiceDeployment operation: Provided hookId is either completed, unavailable, or not associated with the given Resource ARN` — for a hookId obtained by polling DescribeServiceDeployments until a lifecycleHookDetails entry reported status AWAITING_ACTION and then passing that entry's own hookId with the deployment's own serviceDeploymentArn. The emulator therefore treats one of its own live, awaiting hook ids as unknown-or-spent against the very deployment ARN that reported it. Hypothesis: the refusal lands on the SECOND, repeat CONTINUE (both checks issue the same CONTINUE twice to prove idempotence, and the emulator's message cites "completed"), i.e. the hook lookup is consumed/erased on first use instead of being retained as a continued hook that re-continues as a no-op; if it is the first CONTINUE that is refused, the hook registry keyed by (serviceDeploymentArn, hookId) simply does not resolve the ids it publishes. Either way the published hookId and the id the handler will accept do not agree.
Why:      a PAUSE hook exists so a client can gate a deployment on its own approval. A client that does exactly what the API documents — read the awaiting hookId, call ContinueServiceDeployment with it — is told the id is spent or foreign, so the deployment stays parked until its timeoutConfiguration action fires (ROLLBACK), and every blue/green or canary rollout gated on a pause hook becomes unreleasable. Because the refusal is the association message rather than a format message, drivers read it as a benign race ("someone else already continued it") and stop retrying, hiding the failure entirely; and a continue that is not idempotent breaks any at-least-once deployment driver, which legitimately re-sends the same CONTINUE after a timeout.
Fix:      the ContinueServiceDeployment handler in the ecs service and the deployment lifecycle-hook state it reads — the hook lookup must resolve any hookId currently carried by the named deployment's lifecycleHookDetails, accept it while it is AWAITING_ACTION (closing only that hook's window and advancing the deployment), and accept a repeat CONTINUE of an already-continued hookId as a no-op that leaves status and the other hooks untouched; the association refusal must be reserved for ids the deployment never issued.
Traces:   ecs.service-deployment-hook-wait-window, ecs.service-deployment-managed-orchestration. Related OPEN issue that does not carry these replay keys and reports the OPPOSITE direction (the format message where the association message belongs, under a different service token): 20261223T085259Z-ecs-lambda-2-net-new-causes-continueservicedeployment-now.md. The two directions must be distinguished, not swapped: a live hookId must be ACCEPTED.

=== Cause 2 of 7: CreateService refuses deploymentConfiguration.alarms under an EXTERNAL deployment controller with a paraphrase of AWS's message. Failing check: ecs.create-service-alarms-with-external-controller-rejected.
AWS:      Smithy models CreateService input deploymentConfiguration: DeploymentConfiguration and deploymentController: DeploymentController; error InvalidParameterException (errorKind client, httpError 400 defaulted). DeploymentAlarms is documented: "You can only use the DeploymentAlarms method to detect failures when the DeploymentController is set to ECS." Recorded behavior: the refusal is HTTP 400 InvalidParameterException with the wholly fixed sentence `Alarm based rollback feature is only supported with ECS deployment controller. Update to ECS deployment controller and try again.` — there are no variable parts; nothing from the request appears in it. Nothing is created: DescribeServiceDeployments/DescribeServices for that name must return services [] and one failure with reason MISSING.
Emulator: HTTP 400 InvalidParameterException, but the message reads `Deployment alarms feature is only supported with ECS (rolling update) deployment controller. Update to ECS deployment controller and try again.` — a different fixed sentence: it names the feature "Deployment alarms" instead of "Alarm based rollback" and inserts the parenthetical "(rolling update)" after ECS. The status, code and refusal decision are right; only the wording diverges.
Why:      the message is the only part of this response that distinguishes one InvalidParameterException from the dozens CreateService can raise. Tooling, test suites and operator runbooks that branch on, log-scrape or assert the exact sentence do not match, so a correctly-refused request is reported as an unrecognised failure.
Fix:      the CreateService validation in the ecs service that gates deploymentConfiguration.alarms on the deployment controller — emit AWS's exact sentence.
Traces:   ecs.create-service-alarms-with-external-controller-rejected.

=== Cause 3 of 7: CreateService refuses an AWS_LAMBDA lifecycle hook with no hookTargetArn using the Smithy doc's wording instead of AWS's message. Failing check: ecs.create-service-rejects-lambda-hook-without-target-arn.
AWS:      Smithy models DeploymentLifecycleHook.hookTargetArn with the doc "The Amazon Resource Name (ARN) of the hook target. For AWS_LAMBDA hooks, this is the Lambda function ARN... You must provide this parameter when configuring an AWS_LAMBDA lifecycle hook."; CreateService raises InvalidParameterException (client, httpError 400). Recorded behavior: the refusal is HTTP 400 InvalidParameterException carrying the wholly fixed sentence `Role arn or Hook Target arn is missing for one or more deployment lifecycle hooks` — one message covers both missing roleArn and missing hookTargetArn, it is not per-hook and interpolates nothing from the request. No service is created: DescribeServices for that name returns services [] with one failure reason MISSING. The same hook with hookTargetArn set to the function ARN is accepted and stored.
Emulator: HTTP 400 InvalidParameterException with `You must provide hookTargetArn when configuring an AWS_LAMBDA lifecycle hook.` — the model's documentation sentence, not the service's message; it names a single member where AWS names the pair and uses a different sentence shape.
Why:      same as Cause 2 — a client cannot key off the message. Worse here, the emulator's wording implies only hookTargetArn is at fault, so a caller whose hook is ALSO missing roleArn is led to fix one member and resubmit, while AWS's single message tells it to check both.
Fix:      the CreateService (and UpdateService) deployment lifecycle-hook validation in the ecs service — emit AWS's exact sentence for a hook missing roleArn or hookTargetArn.
Traces:   ecs.create-service-rejects-lambda-hook-without-target-arn.

=== Cause 4 of 7: RegisterTaskDefinition refuses a NeuronDevice resource requirement on an EC2-compatible definition with a paraphrase. Failing check: ecs.register-task-definition-neuron-device-count-rejected.
AWS:      Smithy models ResourceType as an enum of GPU | InferenceAccelerator | NeuronDevice, and ResourceRequirement.value documents "When the type is NeuronDevice, the value must be ALL. This allocates all available Neuron devices on the instance to the container. Only one container in a task can specify NeuronDevice resources. This resource type is only supported on Managed Instances." RegisterTaskDefinition raises ClientException (client, httpError 400 defaulted). Recorded behavior: the refusal for requiresCompatibilities ['EC2'] is HTTP 400 ClientException with the fixed sentence `Tasks using the EC2 launch type do not support NeuronDevice resource requirements.` — it names the launch type, which is the variable part taken from the request's requiresCompatibilities; the rest is fixed. (The sibling branch, a NeuronDevice value other than ALL, is refused `NeuronDevice resource only supports value 'ALL'.` and the emulator already matches that.) Nothing registers: ListTaskDefinitions over the family, in both ACTIVE and INACTIVE status, must stay empty, and the MANAGED_INSTANCES definition asking for ALL must register as revision 1 and read back its resourceRequirements.
Emulator: HTTP 400 ClientException with `NeuronDevice resource is only supported on Managed Instances.` — the model documentation's phrasing, stated from the supported side rather than AWS's refusal, which names the launch type that is unsupported.
Why:      same as Cause 2. A caller comparing the message against AWS's catalogue of RegisterTaskDefinition refusals cannot classify this one, and the emulator's wording gives no indication of which requiresCompatibilities entry caused it when several are supplied.
Fix:      the RegisterTaskDefinition resourceRequirements validation in the ecs service — emit AWS's exact sentence, naming the offending launch type from the request.
Traces:   ecs.register-task-definition-neuron-device-count-rejected.

=== Cause 5 of 7: RunTask refuses an over-long clientToken with a terse invented message. Failing check: ecs.run-task-client-token-of-65-characters-rejected.
AWS:      Smithy models RunTask.clientToken as String with the idempotencyToken trait, and RunTask raises InvalidParameterException (client, httpError 400 defaulted). Recorded behavior: a 64-character clientToken of printable ASCII is accepted and a repeat RunTask with that token returns the SAME task (idempotent), while a 65-character token is refused HTTP 400 InvalidParameterException with the fixed sentence `Client Token must have length less than or equal to 64` — the limit 64 is the modelled bound, the rest is fixed text, and nothing from the request is echoed. The refusal starts nothing: ListTasks over the cluster must still show only the one task from the accepted call.
Emulator: HTTP 400 InvalidParameterException with `clientToken longer than 64.` — a terse internal-style message using the wire member name `clientToken` where AWS writes the human form `Client Token`, and omitting AWS's "must have length less than or equal to" phrasing.
Why:      same as Cause 2; in addition, the emulator's shape (`<member> longer than <n>.`) looks like a generic length-validator template rather than this operation's message, which suggests every length refusal on this path will diverge the same way, so a client's whole clientToken-validation branch is untestable against the emulator.
Fix:      the RunTask input validation in the ecs service (the clientToken length check) — emit AWS's exact sentence.
Traces:   ecs.run-task-client-token-of-65-characters-rejected.

=== Cause 6 of 7: UpdateService refuses a volumeConfigurations entry naming no configuredAtLaunch task-definition volume with a differently-worded sentence. Failing check: ecs.update-service-volume-name-not-in-task-definition-rejected.
AWS:      Smithy models UpdateService.volumeConfigurations: ServiceVolumeConfigurations; ServiceVolumeConfiguration.name is required with the doc "The name of the volume. This value must match the volume name from the Volume object in the task definition", and the shape itself is documented as "The configuration for a volume specified in the task definition as a volume that is configured at launch time." UpdateService raises InvalidParameterException (client, httpError 400 defaulted). Recorded behavior: the refusal is HTTP 400 InvalidParameterException with the message `The volume name '<name>' in your request does not have a matching volume in your Task Definition that is configurable at launch.` — the fixed text is the opening `The volume name '` and the tail `' in your request does not have a matching volume in your Task Definition that is configurable at launch.`, and the only variable part is the volume name copied from the request's volumeConfigurations[].name. The refused update must change nothing: the service stays on its previous task-definition revision, stores no volumeConfigurations, and its deployments are unchanged.
Emulator: HTTP 400 InvalidParameterException with `The name of the volume '<name>' must match the name of a volume that was configuredAtLaunch in the task definition.` — it interpolates the right volume name but both the opening and the tail are different fixed text ("The name of the volume" vs "The volume name"; "must match the name of a volume that was configuredAtLaunch in the task definition" vs "in your request does not have a matching volume in your Task Definition that is configurable at launch"), and it leaks the wire member spelling `configuredAtLaunch` into prose.
Why:      same as Cause 2. This is also the message CloudFormation and CDK surface verbatim when a service update is rejected, so stack events carry wording no AWS runbook or regression test recognises.
Fix:      the UpdateService volumeConfigurations validation in the ecs service — emit AWS's exact sentence with the request's volume name interpolated, and ensure the refusal is applied before any state change.
Traces:   ecs.update-service-volume-name-not-in-task-definition-rejected. The same divergent sentence is reported under the `ec2__ecs` heading as its own issue, since a bundle carries one service token.

=== Cause 7 of 7: a CFN-provisioned, ASG-backed ECS capacity provider never becomes usable for RunTask — the scenario never converges and is killed at the harness budget. Failing check: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
AWS:      Smithy models RunTask.capacityProviderStrategy: CapacityProviderStrategy, with errors ClusterNotFoundException, InvalidParameterException, UnsupportedFeatureException and the response carrying tasks/failures. The rest is recorded behavior only: a stack declaring an AWS::ECS::CapacityProvider over an Auto Scaling group together with AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE, the ASG brings up an ECS-optimized instance that registers as a container instance in the named cluster, and RunTask with a capacityProviderStrategy naming that provider returns a task with no failures and places it on an instance from that ASG.
Emulator: the check produces no assertion at all — `the check timed out: its process outlived its 60s budget and was killed` — while waiting for that chain to settle, so somewhere between stack creation, the ASG instance registering as a container instance and RunTask placing on the provider, nothing ever reaches a terminal state. The 60 s figure is the harness budget, not a requirement; the defect is the absence of convergence, since an emulator has no real instances to wait for and should settle immediately.
Why:      capacity-provider-backed RunTask is the whole point of an ASG-backed cluster. A client gets neither a placement nor a failure entry it can act on — the call simply never produces a usable answer — so a deployment pipeline that provisions capacity by CloudFormation and then runs a task hangs rather than failing fast.
Fix:      the capacity-provider path in the ecs service — the ASG-backed provider must become ACTIVE, its cluster association must make the provider selectable, container instances from the ASG must register into the named cluster, and RunTask with that capacityProviderStrategy must return either a placed task or a failure entry promptly.
Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 924/1109 passed (83.3%), 121 mismatched, 64 errored, 0 skipped, bootstrap_signal false. Heading `### ecs`: 561/636 (88%), 74 failed; 64 of those carried an OWNED by marker, the 7 clustered here did not.

Cause 1 — ContinueServiceDeployment refuses a live hookId:
[error] ecs.service-deployment-hook-wait-window
  Setup that passes: cluster + FARGATE task definition; a BLUE_GREEN service with a PAUSE lifecycle hook; ListServiceDeployments returns the deployment; DescribeServiceDeployments is polled until a lifecycleHookDetails entry reads status AWAITING_ACTION; the genuine elapsed wait to that point is >= 5s.
  Call: ContinueServiceDeployment(serviceDeploymentArn=<that deployment's own ARN>, hookId=<that hook entry's own hookId>, action='CONTINUE'); the check then repeats the identical call to prove idempotence.
  expected: HTTP 200 for both calls; the continued hook's own AWAITING_ACTION window closes and is not reopened by the repeat; the deployment ends with no lifecycleHookDetails in AWAITING_ACTION.
  actual:   botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the ContinueServiceDeployment operation: Provided hookId is either completed, unavailable, or not associated with the given Resource ARN
[error] ecs.service-deployment-managed-orchestration
  Setup that passes: cluster + FARGATE task definition; the managed controller autonomously scales up and pauses at the lifecycle hook; targetServiceRevision references the registered taskDefinitionArn; ListServiceDeployments still lists the deployment.
  Call: ContinueServiceDeployment(serviceDeploymentArn=<deployment>, hookId=<the AWAITING_ACTION hook's hookId>, action='CONTINUE'), then the same call again (idempotent no-op on AWS).
  expected: HTTP 200 both times; the deployment proceeds past the hook to IN_PROGRESS/SUCCESSFUL with no hook left AWAITING_ACTION, and the repeat resets nothing back to AWAITING_ACTION.
  actual:   botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the ContinueServiceDeployment operation: Provided hookId is either completed, unavailable, or not associated with the given Resource ARN
  Smithy: ContinueServiceDeployment {serviceDeploymentArn required, hookId required, action}; InvalidParameterException errorKind client, httpError 400. DeploymentLifecycleHook.targetType: PAUSE "Pauses the deployment at the specified lifecycle stage until you call ContinueServiceDeployment to continue or roll back."

Cause 2 — deployment alarms under EXTERNAL controller:
[mismatch] ecs.create-service-alarms-with-external-controller-rejected
  Call: CreateService(cluster=<c>, serviceName=<n>, desiredCount=0, deploymentController={'type':'EXTERNAL'}, deploymentConfiguration={'alarms':{'alarmNames':[<name>],'enable':True,'rollback':True}}).
  expected: ('InvalidParameterException', 'Alarm based rollback feature is only supported with ECS deployment controller. Update to ECS deployment controller and try again.')
  actual:   ('InvalidParameterException', 'Deployment alarms feature is only supported with ECS (rolling update) deployment controller. Update to ECS deployment controller and try again.')
  AssertionError: alarms under an EXTERNAL controller were refused with ('InvalidParameterException', 'Deployment alarms feature is only supported with ECS (rolling update) deployment controller. Update to ECS deployment controller and try again.')
  Smithy: DeploymentAlarms doc — "You can only use the DeploymentAlarms method to detect failures when the DeploymentController is set to ECS."

Cause 3 — AWS_LAMBDA hook with no hookTargetArn:
[mismatch] ecs.create-service-rejects-lambda-hook-without-target-arn
  Call: CreateService(..., launchType='FARGATE', desiredCount=0, deploymentConfiguration={'strategy':'BLUE_GREEN','bakeTimeInMinutes':0,'lifecycleHooks':[{'targetType':'AWS_LAMBDA','roleArn':<ecs role>,'lifecycleStages':['PRE_SCALE_UP']}]}) — no hookTargetArn.
  expected: ('InvalidParameterException', 'Role arn or Hook Target arn is missing for one or more deployment lifecycle hooks')
  actual:   ('InvalidParameterException', 'You must provide hookTargetArn when configuring an AWS_LAMBDA lifecycle hook.')
  AssertionError: an AWS_LAMBDA hook with no hookTargetArn was refused with ('InvalidParameterException', 'You must provide hookTargetArn when configuring an AWS_LAMBDA lifecycle hook.')
  Smithy: DeploymentLifecycleHook.hookTargetArn doc — "You must provide this parameter when configuring an AWS_LAMBDA lifecycle hook." (documentation, not the service's refusal text).

Cause 4 — NeuronDevice on an EC2-compatible definition:
[mismatch] ecs.register-task-definition-neuron-device-count-rejected
  Passing sibling: RegisterTaskDefinition with resourceRequirements [{'type':'NeuronDevice','value':'1'}] is already refused ('ClientException', "NeuronDevice resource only supports value 'ALL'.") as AWS does.
  Call: RegisterTaskDefinition(family=<f>, requiresCompatibilities=['EC2'], networkMode='awsvpc', containerDefinitions=[{... 'resourceRequirements':[{'type':'NeuronDevice','value':'ALL'}]}]).
  expected: ('ClientException', 'Tasks using the EC2 launch type do not support NeuronDevice resource requirements.')
  actual:   ('ClientException', 'NeuronDevice resource is only supported on Managed Instances.')
  AssertionError: a NeuronDevice requirement on an EC2-compatible definition was refused with ('ClientException', 'NeuronDevice resource is only supported on Managed Instances.')
  Smithy: ResourceType enum = GPU | InferenceAccelerator | NeuronDevice; ResourceRequirement.value doc — "When the type is NeuronDevice, the value must be ALL... This resource type is only supported on Managed Instances."

Cause 5 — clientToken length:
[mismatch] ecs.run-task-client-token-of-65-characters-rejected
  Setup that passes: a 64-character printable-ASCII clientToken launches one task and a repeat RunTask with the same token returns that same taskArn.
  Call: RunTask(clientToken=<that token + 'x'>, 65 characters, taskDefinition=<td>, launchType='FARGATE', networkConfiguration=...).
  expected: ('InvalidParameterException', 'Client Token must have length less than or equal to 64')
  actual:   ('InvalidParameterException', 'clientToken longer than 64.')
  AssertionError: a 65-character clientToken gave ('InvalidParameterException', 'clientToken longer than 64.')
  Smithy: RunTask.clientToken is String with trait idempotencyToken; InvalidParameterException errorKind client, httpError 400.

Cause 6 — UpdateService volume name:
[mismatch] ecs.update-service-volume-name-not-in-task-definition-rejected
  Setup that passes: cluster, two EC2/bridge revisions of one family — a plain one and one declaring volumes=[{'name':'scratch','configuredAtLaunch':True}] — and a service on the plain revision.
  Call: UpdateService(cluster=<c>, service=<s>, taskDefinition=<volume revision>, volumeConfigurations=[{'name':'elsewhere','managedEBSVolume':{'sizeInGiB':1,'volumeType':'gp3','roleArn':<role>}}]).
  expected: ('InvalidParameterException', "The volume name 'elsewhere' in your request does not have a matching volume in your Task Definition that is configurable at launch.")
  actual:   ('InvalidParameterException', "The name of the volume 'elsewhere' must match the name of a volume that was configuredAtLaunch in the task definition.")
  AssertionError: a volume configuration naming no task definition volume was refused with ('InvalidParameterException', "The name of the volume 'elsewhere' must match the name of a volume that was configuredAtLaunch in the task definition.")
  ('elsewhere' is this run's volume name from the request — the requirement is the surrounding fixed text, not that value.)
  Smithy: ServiceVolumeConfiguration.name required, doc "This value must match the volume name from the Volume object in the task definition"; shape doc "a volume specified in the task definition as a volume that is configured at launch time".

Cause 7 — ASG-backed capacity provider never usable:
[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed
  expected: the CFN stack declaring an AWS::ECS::CapacityProvider over an ASG plus AWS::ECS::ClusterCapacityProviderAssociations reaches CREATE_COMPLETE, the ASG's ECS-optimized instance registers as a container instance in the cluster, and RunTask with that capacityProviderStrategy returns a placed task with failures [].
  actual: no assertion reached — the scenario never converges inside the budget (60 s is the harness budget, not a requirement).
  Smithy: RunTask.capacityProviderStrategy: CapacityProviderStrategy; RunTask errors include ClusterNotFoundException, InvalidParameterException, UnsupportedFeatureException.

## Steps to Reproduce
Boot the emulator from this checkout.

Cause 1 (ContinueServiceDeployment refuses a live hookId):
1. CreateCluster; RegisterTaskDefinition (FARGATE, awsvpc, one 'sleep 600' container).
2. CreateService (or UpdateService) with deploymentConfiguration {strategy:'BLUE_GREEN', lifecycleHooks:[{targetType:'PAUSE', lifecycleStages:[<stage>], timeoutConfiguration:{timeoutInMinutes:60, action:'ROLLBACK'}}]}.
3. ListServiceDeployments(cluster, service) -> serviceDeploymentArn; poll DescribeServiceDeployments until some lifecycleHookDetails entry has status 'AWAITING_ACTION'; take that entry's hookId.
4. ContinueServiceDeployment(serviceDeploymentArn=<step 3 ARN>, hookId=<step 3 hookId>, action='CONTINUE') — must return HTTP 200 and close that hook's window.
5. Repeat the identical call — must again return HTTP 200 and leave the hook closed (idempotent no-op). Observed: InvalidParameterException 'Provided hookId is either completed, unavailable, or not associated with the given Resource ARN'.
6. Re-replay ecs.service-deployment-hook-wait-window and ecs.service-deployment-managed-orchestration.

Cause 2:
1. CreateCluster; RegisterTaskDefinition (EC2/bridge, one 64 MiB container).
2. CreateService(serviceName=<n>, desiredCount=0, deploymentController={'type':'EXTERNAL'}, deploymentConfiguration={'alarms':{'alarmNames':[<a>],'enable':True,'rollback':True}}) — expect InvalidParameterException 'Alarm based rollback feature is only supported with ECS deployment controller. Update to ECS deployment controller and try again.' and DescribeServices returning services [] with failure reason MISSING.
3. Confirm the control still passes: the same alarms under deploymentController {'type':'ECS'} are accepted and read back unchanged from deploymentConfiguration.alarms.
4. Re-replay ecs.create-service-alarms-with-external-controller-rejected.

Cause 3:
1. Create a Lambda function and an ecs.amazonaws.com role allowed to invoke it; CreateCluster; RegisterTaskDefinition (FARGATE, awsvpc, 256/512).
2. CreateService(desiredCount=0, launchType='FARGATE', deploymentConfiguration={'strategy':'BLUE_GREEN','bakeTimeInMinutes':0,'lifecycleHooks':[{'targetType':'AWS_LAMBDA','roleArn':<role>,'lifecycleStages':['PRE_SCALE_UP']}]}) — expect InvalidParameterException 'Role arn or Hook Target arn is missing for one or more deployment lifecycle hooks' and DescribeServices returning services [] with failure reason MISSING.
3. Confirm the same hook WITH hookTargetArn=<function ARN> is accepted and stored.
4. Re-replay ecs.create-service-rejects-lambda-hook-without-target-arn.

Cause 4:
1. RegisterTaskDefinition(family=<f>, requiresCompatibilities=['MANAGED_INSTANCES'], networkMode='awsvpc', container resourceRequirements=[{'type':'NeuronDevice','value':'1'}]) — expect ClientException "NeuronDevice resource only supports value 'ALL'." (already correct).
2. RegisterTaskDefinition(same family, requiresCompatibilities=['EC2'], resourceRequirements=[{'type':'NeuronDevice','value':'ALL'}]) — expect ClientException 'Tasks using the EC2 launch type do not support NeuronDevice resource requirements.'
3. ListTaskDefinitions(familyPrefix=<f>) for both ACTIVE and INACTIVE must be empty; then the MANAGED_INSTANCES/'ALL' registration must become revision 1 and read back resourceRequirements [{'type':'NeuronDevice','value':'ALL'}].
4. Re-replay ecs.register-task-definition-neuron-device-count-rejected.

Cause 5:
1. CreateCluster; RegisterTaskDefinition (awsvpc, FARGATE).
2. RunTask with a 64-character printable-ASCII clientToken; poll until RUNNING; RunTask again with the same token and confirm the same taskArn is returned.
3. RunTask with the same token plus one extra character (65) — expect InvalidParameterException 'Client Token must have length less than or equal to 64'.
4. ListTasks(cluster) must still show exactly the one task.
5. Re-replay ecs.run-task-client-token-of-65-characters-rejected.

Cause 6:
1. CreateCluster; RegisterTaskDefinition twice in one family (EC2/bridge): a plain revision, and one with volumes=[{'name':'scratch','configuredAtLaunch':True}] mounted by the container.
2. CreateService on the plain revision; create an ecs.amazonaws.com infrastructure role with an EBS inline policy.
3. UpdateService(taskDefinition=<volume revision>, volumeConfigurations=[{'name':'elsewhere','managedEBSVolume':{'sizeInGiB':1,'volumeType':'gp3','roleArn':<role>}}]) — expect InvalidParameterException "The volume name 'elsewhere' in your request does not have a matching volume in your Task Definition that is configurable at launch.", the service still on the plain revision and storing no volumeConfigurations.
4. Confirm the control: the same update naming 'scratch' is accepted and the PRIMARY deployment stores that volume with its roleArn and sizeInGiB.
5. Re-replay ecs.update-service-volume-name-not-in-task-definition-rejected.

Cause 7:
1. Resolve the ECS-optimized AMI via SSM GetParameter and a default subnet/security group.
2. CreateStack with a template declaring an Auto Scaling group, an AWS::ECS::CapacityProvider over it and AWS::ECS::ClusterCapacityProviderAssociations for the named cluster; wait for CREATE_COMPLETE.
3. Poll ListContainerInstances / DescribeContainerInstances until the ASG instance registers in the cluster.
4. RunTask(cluster=<c>, taskDefinition=<td>, capacityProviderStrategy=[{'capacityProvider':<cp>,'weight':1}]) — expect a task with failures [] placed on an instance from that ASG; observed: the chain never converges and the check is killed.
5. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
