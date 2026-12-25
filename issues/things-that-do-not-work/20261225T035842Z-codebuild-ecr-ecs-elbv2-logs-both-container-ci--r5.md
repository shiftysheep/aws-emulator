Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 300feb49c350b7cd891abab1f21ce7efc1a91acf

# codebuild__ecr__ecs__elbv2__logs: both container CI/CD chain checks reach no verdict — a StartBuild never produces a terminal SUCCEEDED build, so no image digest, task, target health, ALB body or deployment rolloutState is ever observable

> _Note: this issue was identified against the code base at commit `300feb49c350b7cd891abab1f21ce7efc1a91acf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
One net-new root cause, grounded in both surviving failing checks of this service group (neither is marked ALREADY FILED nor OWNED in this run's report).

Cause 1 of 1: the CodeBuild -> ECR -> ECS/ALB chain never advances to its first assertable observation. Both checks are cut off by the harness budget with no step completed and no response captured ('Check timed out after 60.0s'): no terminal buildStatus, no pushed image digest, no RUNNING task, no target-group health entry, no HTTP body through the listener and no deployment rolloutState is ever produced. Failing checks: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image, codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served.

AWS: Smithy: com.amazonaws.codebuild#StatusType = {SUCCEEDED, FAILED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED}; com.amazonaws.codebuild#BuildPhaseType = {SUBMITTED, QUEUED, PROVISIONING, DOWNLOAD_SOURCE, INSTALL, PRE_BUILD, BUILD, POST_BUILD, UPLOAD_ARTIFACTS, FINALIZING, COMPLETED}. StartBuild returns a Build with buildStatus IN_PROGRESS; BatchGetBuilds polls it through those phases to a terminal buildStatus, which for a buildspec that succeeds is SUCCEEDED with every phase phaseStatus SUCCEEDED. The image the buildspec docker-pushes is then addressable in ECR by digest (DescribeImages reports an imageDigest beginning 'sha256:' with a non-zero imageSizeInBytes); an ECS service on a task definition pinning <repositoryUri>@<digest> reaches one RUNNING task whose address the ELBv2 target group reports 'healthy' (TargetHealthStateEnum), and a GET through the listener returns HTTP 200 with the bytes baked into the image. For a revision whose image fails the target group's health check on a service with deploymentCircuitBreaker enabled, AWS documents that the deployment reaches rolloutState FAILED with a circuit-breaker rolloutStateReason, the service rolls back to the last COMPLETED revision, and the load balancer keeps serving the previous revision's bytes throughout (AWS docs: Amazon ECS deployment circuit breaker). Recorded behavior only for the intermediate values the scenario mints.

Emulator: nothing in the chain is answered observably. The only captured result for either check is the harness cutting it off with no completed step — unlike the other failures in this run there is no status code, error code or mismatched field, because the flow produced none. Hypothesis (stated by neither the model nor any response captured in this run): the first blocker is CodeBuild build execution, which other service groups in this corpus record as a build walking [(SUBMITTED, SUCCEEDED), (QUEUED, SUCCEEDED), (PROVISIONING, FAULT), (COMPLETED, None)] and ending buildStatus FAULT instead of SUCCEEDED — if no build succeeds, no image digest exists and nothing downstream can; a second candidate is one of the provisioning polls in the networking/ECS setup (load balancer, target health or ECS service deployment) never settling and consuming the whole budget.

Why: building a container image in CodeBuild, pushing it to ECR and rolling it out to an ECS service behind an ALB is the standard container CI/CD topology. A client gets no chain at all: a build never reports a terminal successful outcome, so there is no digest to pin, no task becomes healthy, the ALB serves nothing, and the deployment never reports a rolloutState. Code that polls for any of these documented steady states hangs rather than completing or failing — strictly worse than a wrong answer. The safety property the second check asserts (a bad build must not take the service down, because the circuit breaker rejects it while the old bytes keep being served) is wholly unverifiable.

Fix: the CodeBuild build-execution state machine behind StartBuild/BatchGetBuilds (phase progression and terminal buildStatus) must drive a succeeding buildspec to SUCCEEDED so the chain's first observation exists; then each downstream steady state this flow waits on must settle rather than stay pending — the ECR image and digest written by the build, the ECS service's task placement and its deployment rolloutState (including the circuit-breaker FAILED/rollback path and its rolloutStateReason), and the ELBv2 target-group health plus the listener data path.

Traces: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image; codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served.

Related already-filed issues, named here because none of them carries either check's replay key for this run and the report therefore does not mark these checks as owned: 20261105T082918Z-codebuild-ecr-ecs-elbv2-logs-the-circuit-breaker.md lists the rollout check among its trace ids but its Issue-Key binds a teardown step ('_delete_net#2'), not this run's cut-off; 20261221T171738Z-codebuild-builds-started-on-the-assembled-emulator-never.md and 20261022T172625Z-codebuild-codepipeline-ecr-ci-chain-pipeline-executions-never.md describe the CodeBuild provisioning-FAULT family on other service groups.

## Evidence
Suite run: 658/775 passed. Service codebuild__ecr__ecs__elbv2__logs scored 0/2 (0%), 2 failed; neither failure is marked ALREADY FILED or OWNED.

[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
  Error: Check timed out after 60.0s

[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
  Error: Check timed out after 60.0s

Expected (AWS): StartBuild returns buildStatus 'IN_PROGRESS'; BatchGetBuilds polls the build to terminal buildStatus 'SUCCEEDED' with every phase phaseStatus 'SUCCEEDED'; ECR DescribeImages for the pushed tag returns an imageDigest beginning 'sha256:' with non-zero size; an ECS Fargate service on a task definition pinning <repositoryUri>@<digest> reaches exactly one RUNNING task whose address DescribeTargetHealth reports 'healthy'; a GET through the ALB listener returns HTTP 200 whose body is the token + build id + tag baked into the image; after a second build is deployed by digest the ALB serves build #2's body with the deployment's rolloutState 'COMPLETED'; and for the health-check-failing revision the deployment reaches rolloutState 'FAILED' with the circuit-breaker rolloutStateReason while the ALB keeps serving the previous revision's bytes.

Actual (emulator): none of these assertions was reached in either check. No build status, image digest, task, target-health entry, ALB response or rolloutState was captured — the harness cut both checks off with no completed step. The requirement is the enum vocabulary and the transitions themselves (buildStatus IN_PROGRESS -> SUCCEEDED; rolloutState COMPLETED / FAILED; target health 'healthy'; HTTP 200 with the baked body). The project name, build id, image tag, digest, addresses, hosts and ports in any one run are values that run mints and are not part of the requirement.

## Steps to Reproduce
1. Create an ECR repository and two CloudWatch Logs log groups (one for the build, one for the ECS tasks).
2. Create an IAM role trusted by codebuild.amazonaws.com with ECR push/pull and logs permissions, and an execution role trusted by ecs-tasks.amazonaws.com with ECR pull permissions.
3. CreateProject with a buildspec that builds a tiny HTTP-serving image (baking a token, the build id and the tag into the body it serves) and docker-pushes it to that repository under tag v1.
4. StartBuild with environmentVariablesOverride carrying the token and the tag; assert the returned buildStatus is 'IN_PROGRESS'.
5. Create a public VPC with subnets, a security group open on tcp/80 to the client, a task security group admitting tcp/80 only from the ALB group, a target group, an ALB and an HTTP listener forwarding to it; create an ECS cluster.
6. Poll BatchGetBuilds until the build leaves IN_PROGRESS and assert buildStatus == 'SUCCEEDED'.
   -> AWS: the build SUCCEEDS and the image is addressable by digest. Emulator: nothing in the chain reaches an observable outcome and the check is cut off at the harness budget with nothing captured.
7. Read the v1 image digest from ECR, register a task definition pinning <repositoryUri>@<digest>, create a Fargate service on it behind the target group, and poll for one RUNNING task, a 'healthy' target and an HTTP 200 through the ALB whose body equals the baked body.
8. Run a second build for tag v2, update the service to the new digest, and poll for the ALB to serve build #2's body with the deployment rolloutState 'COMPLETED'.
9. For the rollback variant, deploy a revision whose image fails the target group's health check with deploymentCircuitBreaker enabled, and poll for that deployment's rolloutState 'FAILED' with the circuit-breaker rolloutStateReason, for the rollback to the last COMPLETED revision, and for the ALB to have kept serving the previous build's bytes throughout.
