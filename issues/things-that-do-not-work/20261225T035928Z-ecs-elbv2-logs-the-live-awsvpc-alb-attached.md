Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2__logs.ecs-update-service-to-a-different-network-mode-rejected
Issue-Key: ecs__elbv2__logs.ecs-update-service-to-a-different-network-mode-rejected|_poll_until#43|Timeout|return last
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 300feb49c350b7cd891abab1f21ce7efc1a91acf

# ecs__elbv2__logs: the live awsvpc ALB-attached Fargate service never converges, so the UpdateService-to-a-different-network-mode refusal reaches no verdict

> _Note: this issue was identified against the code base at commit `300feb49c350b7cd891abab1f21ce7efc1a91acf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
Cause 1 of 1: the network-mode-change rejection scenario is killed at its 60 s replay budget before the refusal is ever exercised — the ALB-attached awsvpc Fargate service it needs never reaches the state the check polls for.

AWS: recorded behavior only for the convergence (Smithy: UpdateService errors include InvalidParameterException, client, HTTP 400). On AWS the scenario settles: the awsvpc Fargate service with a registered target group becomes steady and answers HTTP through the load balancer, UpdateService onto a bridge-mode revision of the same family is then refused with InvalidParameterException (HTTP 400) while the service keeps serving, and the same call succeeds once the candidate revision's network mode is repaired. Every one of those states is reached inside the budget on the recording.
Emulator: "Check timed out after 60.0s" — no refusal, no acceptance, no answer at all. Hypothesis: the ALB-attached Fargate service never becomes observable as serving (the task never reaches RUNNING/healthy in the target group, or the load balancer never answers), so the poll that precedes the UpdateService refusal never converges and the rejection assertion is unreachable.
Why: a client gets a service creation that neither settles nor fails — nothing that waits for services-stable or for the load balancer to answer can proceed, and the guard that must refuse a network-mode change on a live service is never reached, so an invalid update would not be reported either.
Fix: the ECS service/deployment state that must drive an awsvpc Fargate task to RUNNING and register it in its target group so the ALB serves it, plus the UpdateService validation that must refuse a revision whose networkMode differs from the running service's with InvalidParameterException.
Traces: ecs__elbv2__logs.ecs-update-service-to-a-different-network-mode-rejected.

## Evidence
Expected: the awsvpc Fargate service behind the ALB answers HTTP, UpdateService onto a bridge-mode revision is refused with InvalidParameterException (HTTP 400) while the service keeps answering, and the repaired (awsvpc) revision is accepted.
Actual (replay): 'Error: Check timed out after 60.0s' — the scenario never reaches the UpdateService call.

## Steps to Reproduce
1. Create a cluster, a log group, an execution role, an awsvpc task definition revision and a target group + ALB + listener. 2. CreateService (FARGATE, awsvpc, desiredCount 1) with that target group and a health check grace period, and poll until the ALB serves the task's body. 3. RegisterTaskDefinition a bridge-mode revision of the same family and call UpdateService onto it. The run never gets past step 2 inside the replay budget.
