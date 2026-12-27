Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.pause-hooks-sharing-a-stage-each-take-their-own-continue
Issue-Key: ecs__events__sqs.pause-hooks-sharing-a-stage-each-take-their-own-continue|_until#42|AssertionError|raise AssertionError(f"{what} did not happen within {budget:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 24082586704022012febee28351711e5b2615c02

# ecs__events__sqs: ECS deployment pause hooks publish no 'ECS Hook State Change' event, so HOOK_AWAITING_ACTION/HOOK_SUCCEEDED never reach an EventBridge rule

> _Note: this issue was identified against the code base at commit `24082586704022012febee28351711e5b2615c02`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
One net-new root cause under the `### ecs__events__sqs` heading of this replay (1 failing check). The check carried neither an ALREADY FILED nor an OWNED by marker, so the replay placed it on no existing issue.

Cause 1 of 1: an ECS service deployment that pauses on PAUSE lifecycle hooks never publishes the corresponding 'ECS Hook State Change' event to EventBridge, so neither the HOOK_AWAITING_ACTION announcement of each issued hookId nor the HOOK_SUCCEEDED announcement after ContinueServiceDeployment is ever observable. Failing check: ecs__events__sqs.pause-hooks-sharing-a-stage-each-take-their-own-continue.

AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models the hook surface this event mirrors: DeploymentLifecycleHook{targetType: DeploymentLifecycleHookTargetType (AWS_LAMBDA|PAUSE, PAUSE documented as "Pauses the deployment at the specified lifecycle stage until you call ContinueServiceDeployment to continue or roll back"), lifecycleStages: DeploymentLifecycleHookStageList, timeoutConfiguration}, and DeploymentLifecycleHookDetail{hookId ("Use this value when calling ContinueServiceDeployment"), targetType, targetArn, status: DeploymentLifecycleHookStatus (AWAITING_ACTION|IN_PROGRESS|SUCCEEDED|FAILED|TIMED_OUT), expiresAt, timeoutAction}; ServiceDeploymentLifecycleStage enumerates RECONCILE_SERVICE, PRE_SCALE_UP, SCALE_UP, POST_SCALE_UP, TEST_TRAFFIC_SHIFT, POST_TEST_TRAFFIC_SHIFT, PRODUCTION_TRAFFIC_SHIFT, POST_PRODUCTION_TRAFFIC_SHIFT, BAKE_TIME, CLEAN_UP. The EventBridge event itself is recorded behavior only: when a deployment's PAUSE hook becomes AWAITING_ACTION, ECS publishes an event on the default bus with source `aws.ecs` and detail-type `ECS Hook State Change`, whose detail carries eventName `HOOK_AWAITING_ACTION`, the `hookId` the deployment reports in lifecycleHookDetails, `hookType` `PAUSE`, `lifecycleStage` equal to the stage the hook is configured at, `serviceArn` of the paused service and `serviceDeploymentArn` of the paused deployment; one such event is published per outstanding hookId, so two pause hooks sharing a stage announce two distinct hookIds. When a hook is continued with ContinueServiceDeployment(action=CONTINUE), ECS publishes the same event shape with eventName `HOOK_SUCCEEDED` for that hookId and for no other. Field names and the detail-type are the fixed part of the contract; hookIds, ARNs, stage and timestamps are values taken from the request and the emulator's own state.

Emulator: the deployment itself now reaches the pause correctly — the check's earlier assertions pass: UpdateService with two identical PAUSE hooks at PRE_PRODUCTION_TRAFFIC_SHIFT starts one BLUE_GREEN deployment, DescribeServiceDeployments lists two lifecycleHookDetails entries in status AWAITING_ACTION with two distinct hookIds, each matching `^ecs-pause-[A-Za-z0-9_-]{43}$`. What never happens is the announcement: with an ENABLED rule whose pattern is {source:["aws.ecs"], detail-type:["ECS Hook State Change"], detail:{serviceArn:[<service arn>]}} and an SQS target permitted by a queue policy scoped to that rule's ARN, the queue stays empty for the whole polling window — `AssertionError: a HOOK_AWAITING_ACTION event for each hookId did not happen within 5s; last read []`. `last read []` is the accumulated message list, so not one message of any kind arrived: no hook event is published at all, not merely a malformed one. The 5 s figure is the harness's remaining budget, not a requirement.

Why:      a client drives a gated deployment off this event. The hookId is minted by ECS and is only learnable by polling DescribeServiceDeployments or by receiving HOOK_AWAITING_ACTION; an event-driven approver (a Lambda or queue consumer that runs the verification and then calls ContinueServiceDeployment) is never woken, so a deployment configured to pause for external approval hangs until its timeoutConfiguration action fires. The missing HOOK_SUCCEEDED likewise denies the consumer the only signal that its continue took effect, so it cannot distinguish a hook it continued from one still outstanding and will re-continue or stall. Because the hook STATUSES are visible on the API and only the event is absent, a client that polls appears to work while the identical event-driven client silently never progresses.

Fix:      the ECS deployment lifecycle-hook state machine and its EventBridge publisher — every transition of a DeploymentLifecycleHookDetail must emit an `aws.ecs` / `ECS Hook State Change` event on the default bus, one per hookId, with eventName HOOK_AWAITING_ACTION when the hook starts awaiting action and HOOK_SUCCEEDED when ContinueServiceDeployment resolves that hookId, carrying hookId, hookType, lifecycleStage, serviceArn and serviceDeploymentArn in the detail; the publish must go through the same default-bus path the other aws.ecs events use so rule matching and SQS target delivery apply.

Traces:   ecs__events__sqs.pause-hooks-sharing-a-stage-each-take-their-own-continue. Adjacent OPEN issue that does NOT carry this check's current replay key: 20261216T202848Z-ecs-events-sqs-deployment-pause-hooks-never-reach.md — it reported the earlier state of this check, where only ONE hookId was ever outstanding ('the deployment pausing on both hooks did not happen within 5s; last read ["ecs-pause-00000001-..."]'). That per-hook accounting now behaves (two distinct, correctly shaped hookIds are reported), and the check fails one step later, on the event that is never published; the HOOK_FAILED-on-rollback half of that issue is a different transition of the same publisher. See also 20261223T085259Z-ecs-lambda-2-net-new-causes-continueservicedeployment-now.md, which covers the AWS_LAMBDA hook target and the hookId refusal messages, not the event.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 1190/1282 passed (92.8%), 77 mismatched, 15 errored, 0 skipped, bootstrap_signal false. Heading `### ecs__events__sqs`: 5/7 (71%), 2 failed — the other failure is marked OWNED by 20261217T040703Z-ecs-events-sqs-2-net-new-causes-no.md and is skipped; this one carried no marker.

[mismatch] ecs__events__sqs.pause-hooks-sharing-a-stage-each-take-their-own-continue

Setup that PASSES (so the divergence is isolated to the event):
  - CreateCluster; RegisterTaskDefinition twice into one family (FARGATE/awsvpc, cpu 256, memory 512, one idle container differing only by a MARKER env var).
  - CreateService(desiredCount=0, launchType=FARGATE, awsvpcConfiguration) answers a serviceArn matching ^arn:aws[a-z-]*:ecs:<region>:<account>:service/<cluster>/<name>$; the first deployment reaches a final status.
  - CreateQueue + GetQueueAttributes(QueueArn); PutRule(State=ENABLED) with EventPattern {"source":["aws.ecs"],"detail-type":["ECS Hook State Change"],"detail":{"serviceArn":[<service arn>]}}; SetQueueAttributes with a policy allowing events.amazonaws.com sqs:SendMessage on the queue ARN under ArnEquals aws:SourceArn <rule arn>; PutTargets(Id="hook-events", Arn=<queue arn>).
  - UpdateService(taskDefinition=<2nd revision>, deploymentConfiguration={strategy:"BLUE_GREEN", bakeTimeInMinutes:0, lifecycleHooks:[{targetType:"PAUSE", lifecycleStages:["PRE_PRODUCTION_TRAFFIC_SHIFT"], timeoutConfiguration:{timeoutInMinutes:60, action:"ROLLBACK"}} x2]}) — ListServiceDeployments shows exactly one new serviceDeploymentArn matching ^arn:...:ecs:...:service-deployment/<cluster>/<service>/<id>$.
  - DescribeServiceDeployments reports TWO lifecycleHookDetails in status AWAITING_ACTION with two DISTINCT hookIds, each matching ^ecs-pause-[A-Za-z0-9_-]{43}$.

The divergence:
  expected: ReceiveMessage on the rule's queue yields, for EACH of the two awaiting hookIds, an event with detail.eventName == "HOOK_AWAITING_ACTION", detail.hookId == that hookId, detail.hookType == "PAUSE", detail.lifecycleStage == "PRE_PRODUCTION_TRAFFIC_SHIFT" and detail.serviceDeploymentArn == the paused deployment's ARN — and exactly those two hookIds, no more; later, after ContinueServiceDeployment(hookId=<first>, action=CONTINUE), a detail.eventName == "HOOK_SUCCEEDED" for the first hookId and for it alone, and after the second continue one for the second, so sorted(HOOK_SUCCEEDED hookIds) == the two issued hookIds.
  actual:   no message of any kind is ever received on the queue.
  AssertionError: a HOOK_AWAITING_ACTION event for each hookId did not happen within 5s; last read []
    at check_ecs__events__sqs_pause_hooks_sharing_a_stage_each_take_their_own_continue.py line 192 ->
       _until(ctx, drain, lambda _: set(named("HOOK_AWAITING_ACTION")) >= set(hook_ids), ...)
    where drain() accumulates every ReceiveMessage body seen; `last read []` is that accumulator, i.e. zero events delivered.

  Because the whole rule/target/queue-policy path is the same one other aws.ecs events use in this suite, and because the hook states themselves are correct on DescribeServiceDeployments, the gap is the publish of the hook state change, not the matching or the delivery.

Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): DeploymentLifecycleHookTargetType = [AWS_LAMBDA, PAUSE]; DeploymentLifecycleHookDetail{hookId, targetType, targetArn, status, expiresAt, timeoutAction}, status doc "Valid values include AWAITING_ACTION, IN_PROGRESS, SUCCEEDED, FAILED, and TIMED_OUT"; ServiceDeploymentLifecycleStage includes PRODUCTION_TRAFFIC_SHIFT and the hook stage list documents PRE_PRODUCTION_TRAFFIC_SHIFT. The event envelope (source aws.ecs / detail-type 'ECS Hook State Change' / detail.eventName) is recorded behavior only.

## Steps to Reproduce
Boot the emulator from this checkout.
1. CreateCluster; RegisterTaskDefinition twice into one family (FARGATE, awsvpc, cpu 256, memory 512, one idle container, the two revisions differing only by an env var).
2. CreateService(cluster, serviceName, taskDefinition=<revision 1>, desiredCount=0, launchType='FARGATE', networkConfiguration.awsvpcConfiguration={subnets:[...], assignPublicIp:'DISABLED'}); wait for ListServiceDeployments to show one deployment and DescribeServiceDeployments to report it in a final status.
3. CreateQueue and read its QueueArn; PutRule(State='ENABLED', EventPattern={"source":["aws.ecs"],"detail-type":["ECS Hook State Change"],"detail":{"serviceArn":[<service arn>]}}); SetQueueAttributes with a Policy allowing events.amazonaws.com sqs:SendMessage on the queue ARN with Condition ArnEquals aws:SourceArn = <rule arn>; PutTargets(Rule, Targets=[{Id:'hook-events', Arn:<queue arn>}]).
4. UpdateService(cluster, service, taskDefinition=<revision 2>, deploymentConfiguration={strategy:'BLUE_GREEN', bakeTimeInMinutes:0, lifecycleHooks:[{targetType:'PAUSE', lifecycleStages:['PRE_PRODUCTION_TRAFFIC_SHIFT'], timeoutConfiguration:{timeoutInMinutes:60, action:'ROLLBACK'}}, {same again}]}).
5. Poll ListServiceDeployments for the new serviceDeploymentArn, then DescribeServiceDeployments until two lifecycleHookDetails read status AWAITING_ACTION; note the two hookIds (they appear correctly, distinct, shaped 'ecs-pause-<43 chars>').
6. ReceiveMessage(QueueUrl, MaxNumberOfMessages=10, WaitTimeSeconds=5) in a loop — observed: nothing ever arrives. AWS delivers one 'ECS Hook State Change' event per awaiting hookId, detail.eventName 'HOOK_AWAITING_ACTION', carrying hookId, hookType 'PAUSE', lifecycleStage 'PRE_PRODUCTION_TRAFFIC_SHIFT', serviceArn and serviceDeploymentArn.
7. ContinueServiceDeployment(serviceDeploymentArn, hookId=<first>, action='CONTINUE') and keep receiving — AWS delivers a 'HOOK_SUCCEEDED' event for that hookId only, while the deployment stays IN_PROGRESS awaiting the second hook; continue the second and a second HOOK_SUCCEEDED follows before the deployment reaches SUCCESSFUL.
8. Re-replay ecs__events__sqs.pause-hooks-sharing-a-stage-each-take-their-own-continue.
