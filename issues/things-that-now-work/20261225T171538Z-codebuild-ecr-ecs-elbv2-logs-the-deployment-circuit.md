Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: fb09e1a9e812f91b85a2444efc6c88d68d64a344

# codebuild__ecr__ecs__elbv2__logs: the deployment-circuit-breaker rollback chain reaches no observable step — no terminal build, no pushed digest, no task placement, no target health, no rolloutState and no served bytes

> _Note: this issue was identified against the code base at commit `fb09e1a9e812f91b85a2444efc6c88d68d64a344`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1 (failing check: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served): the CodeBuild -> ECR -> ECS/ALB container CI/CD chain never advances to its first assertable observation, so the ECS deployment-circuit-breaker safety property — a revision that fails the target group's health check is rolled back while the load balancer keeps serving the previous revision's bytes — is wholly unobservable. The check is cut off by the harness budget with no step completed and no response captured.

AWS: Smithy — com.amazonaws.ecs#DeploymentRolloutState enum = [COMPLETED, FAILED, IN_PROGRESS] (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113); CodeBuild models the build state machine as com.amazonaws.codebuild#StatusType {SUCCEEDED, FAILED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED} over BuildPhaseType {SUBMITTED, QUEUED, PROVISIONING, DOWNLOAD_SOURCE, INSTALL, PRE_BUILD, BUILD, POST_BUILD, UPLOAD_ARTIFACTS, FINALIZING, COMPLETED}. On AWS a StartBuild of a project whose buildspec succeeds walks those phases and BatchGetBuilds reports buildStatus SUCCEEDED; the image the buildspec pushed is then addressable in ECR by a sha256 digest with non-zero size; an ECS Fargate service on a task definition pinning repoUri@digest reaches exactly one RUNNING task whose ENI address the ELBv2 target group reports healthy; and a GET through the listener returns 200 with the bytes baked into the image. For a service with deploymentCircuitBreaker enabled, AWS's documented behavior (ECS deployment circuit breaker) is that a revision whose tasks never pass the health check makes that deployment reach rolloutState FAILED with the circuit-breaker rolloutStateReason, the service rolls back to the last COMPLETED revision, and the load balancer keeps answering 200 with the previous revision's bytes throughout. The intermediate per-step values are recorded behavior only.

Emulator: nothing in the chain is answered observably. The only captured result is `[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served` with `Error: Check timed out after 60.0s` — unlike the other failures in this run there is no status code, error code or mismatched field, because the flow produced none: no buildStatus, no image digest, no task, no target-health entry, no ALB response and no deployment rolloutState. Hypothesis (stated by neither the model nor any captured response in this run): the first blocker is the CodeBuild build-execution gap this project records elsewhere, where a started build never leaves QUEUED/PROVISIONING (or ends FAULT) instead of reaching SUCCEEDED, so no digest is ever pushed and nothing downstream can exist; a second candidate is an ECS/ELBv2 steady state (service task placement, target health, or deployment rollout) that never settles and consumes the whole budget.

Why: building an image in CodeBuild, pushing it to ECR and rolling it out to an ECS service behind an ALB is the standard container CI/CD topology, and the property a client depends on is exactly the one asserted here — a bad build must not take the service down, because the circuit breaker rejects it and the old bytes keep being served. Against this emulator the client gets no chain at all: the build never reports a terminal successful outcome, no digest exists, no task becomes healthy, no deployment ever reports a rolloutState, and code that polls for these documented steady states hangs rather than completing or failing, which is strictly worse than a wrong answer.

Fix: the CodeBuild build-execution state machine behind StartBuild/BatchGetBuilds (phase progression and terminal buildStatus) must drive a successful buildspec to SUCCEEDED so the chain's first observation exists; then each downstream steady state this flow waits on must settle — the ECR image/manifest digest written by the build, the ECS service's task placement and its deployment rolloutState (including the circuit-breaker FAILED path, its rolloutStateReason and the rollback to the last COMPLETED revision), and the ELBv2 target-group health plus the listener data path.

Traces: behavioral check codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served (verdict mismatch, 'Check timed out after 60.0s'). Open issues describing a similar chain that do NOT carry this check's replay key for this run (the existing one's key is a teardown step, _delete_net#2), so they do not cover it: 20261105T082918Z-codebuild-ecr-ecs-elbv2-logs-the-circuit-breaker.md, 20261221T171738Z-codebuild-builds-started-on-the-assembled-emulator-never.md, 20261222T182441Z-codebuild-builds-that-mint-a-buildspec-declared-report.md.

## Evidence
Expected (AWS): StartBuild returns buildStatus IN_PROGRESS; BatchGetBuilds polls it to SUCCEEDED with each phase phaseStatus SUCCEEDED; DescribeImages for the pushed tag returns an imageDigest beginning 'sha256:' with non-zero imageSizeInBytes; an ECS Fargate service on a task definition pinning repoUri@digest reaches exactly one RUNNING task whose private ENI address the target group reports 'healthy'; a GET through the ALB listener returns HTTP 200 carrying the bytes baked into the image. Then, for the revision whose image fails the health check, DescribeServices reports that deployment with rolloutState 'FAILED' and the circuit-breaker rolloutStateReason, the PRIMARY deployment returns to the last good taskDefinition with rolloutState 'COMPLETED', every 200 sampled through the ALB during the failed rollout still carries the previous build's body, and no sample ever carries the broken build's id.

Actual (emulator): none of those assertions was reached. Replay verdict line, verbatim:
  [mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
  Error: Check timed out after 60.0s
The requirement is the enum vocabulary and the transitions themselves (buildStatus IN_PROGRESS -> SUCCEEDED; DeploymentRolloutState COMPLETED/FAILED/IN_PROGRESS; target health 'healthy'; the ALB keeping the previous body). The project name, build id, image tag, digest, task addresses and load-balancer DNS name any one run mints are values of that run and are not part of the requirement.

## Steps to Reproduce
1. Create an ECR repository and two CloudWatch log groups (one for the build, one for the ECS tasks).
2. Create a CodeBuild service role trusted by codebuild.amazonaws.com with ECR push/pull and logs permissions, and a task execution role trusted by ecs-tasks.amazonaws.com with ECR pull permissions.
3. CreateProject with a buildspec that builds a tiny HTTP-serving image (baking a token, the build id and the tag into the body it serves) and docker-pushes it to that repository under tag 'good1'.
4. StartBuild with environmentVariablesOverride carrying the token, the tag and the Dockerfile; assert the returned buildStatus is IN_PROGRESS.
5. Create a public VPC with two subnets, an ALB security group open on tcp/80, a task security group admitting tcp/80 only from the ALB group, a target group, an ALB and an HTTP listener forwarding to it; create an ECS cluster.
6. Poll BatchGetBuilds until the build leaves IN_PROGRESS and assert buildStatus == 'SUCCEEDED'; read the pushed image's digest and size with DescribeImages.
   -> AWS: SUCCEEDED, digest addressable. Emulator: never observed — the check is cut off at the 60s budget with nothing captured.
7. RegisterTaskDefinition pinning repoUri@digest; CreateService (Fargate, behind the target group, deploymentCircuitBreaker enabled); poll for one RUNNING task, a 'healthy' target and an HTTP 200 through the ALB whose body equals the baked body.
8. Build and push a revision whose payload is NOT at the health-check path, register it in the same family and UpdateService onto it.
9. Poll DescribeServices for that deployment's rolloutState == 'FAILED' with the circuit-breaker rolloutStateReason, then for the PRIMARY deployment to be the last good task definition with rolloutState == 'COMPLETED'; while polling, sample the ALB and assert every 200 still carries the previous build's body and none carries the broken build's id.
10. Repair the build, UpdateService onto the repaired revision and poll until the ALB serves the repaired body.
