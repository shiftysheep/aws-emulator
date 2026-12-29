Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 7bc84f117e02c8c51c53845dfbc05666f65ff2e7

# codebuild__ecr__ecs__elbv2__logs: the CodeBuild->ECR->ECS/ALB roll-forward chain reaches no observable step — no SUCCEEDED build, no pushed digest, no healthy target and no served image body

> _Note: this issue was identified against the code base at commit `7bc84f117e02c8c51c53845dfbc05666f65ff2e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1 (failing check: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image): the container CI/CD chain — CodeBuild builds and pushes an image to ECR, an ECS Fargate service pins it by digest behind an ALB, and a GET through the listener returns the body the buildspec baked into that image — never advances to its first assertable observation, so the roll-forward property (after a second build is deployed by digest the ALB serves build #2's body) is wholly unobservable. The check is cut off by the harness budget with no step completed and no response captured.

AWS: Smithy (services/service-com-amazonaws-codebuild-codebuild-20161006) models the build state machine as com.amazonaws.codebuild#StatusType {SUCCEEDED, FAILED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED} over BuildPhaseType {SUBMITTED, QUEUED, PROVISIONING, DOWNLOAD_SOURCE, INSTALL, PRE_BUILD, BUILD, POST_BUILD, UPLOAD_ARTIFACTS, FINALIZING, COMPLETED}; ELBv2 models com.amazonaws.elasticloadbalancingv2#TargetHealthStateEnum = [initial, healthy, unhealthy, unhealthy.draining, unused, draining, unavailable]; ECS models com.amazonaws.ecs#DeploymentRolloutState = [COMPLETED, FAILED, IN_PROGRESS]. On AWS a StartBuild of a project whose buildspec succeeds returns buildStatus IN_PROGRESS and walks those phases until BatchGetBuilds reports SUCCEEDED; DescribeImages for the pushed tag then returns an imageDigest beginning 'sha256:' with non-zero imageSizeInBytes; RegisterTaskDefinition pinning '<repoUri>@<digest>' keeps that exact image string and increments the family revision; a Fargate service on it reaches exactly one RUNNING task whose ENI address is inside the VPC CIDR and which the target group reports 'healthy'; and a GET through the HTTP listener returns 200 with the body baked by the buildspec. A second build under a new tag yields a DIFFERENT manifest digest, and after UpdateService onto the revision pinning it the ALB answers 200 with build #2's body and DescribeServices reports the deployment rolloutState COMPLETED. The intermediate per-step values are recorded behavior only.

Emulator: nothing in the chain is answered observably. The only captured result is `[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image` with `Error: Check timed out after 60.0s` — unlike other failures in this run there is no status code, error code or mismatched field, because the flow produced none: no terminal buildStatus, no image digest, no task, no target-health entry, no ALB response and no rolloutState. Hypothesis (stated by neither the model nor any captured response in this run): the first blocker is the CodeBuild build-execution gap this project records elsewhere, where a started build never leaves QUEUED/PROVISIONING (or ends FAULT) instead of reaching SUCCEEDED, so no digest is ever pushed and nothing downstream can exist; a second candidate is an ECS/ELBv2 steady state (service task placement, target health, or the listener data path) that never settles and consumes the whole budget.

Why: a client building an image in CodeBuild, pushing it to ECR and rolling it out to an ECS service behind an ALB depends on exactly the observations this check makes — a terminal SUCCEEDED build, a digest-addressable image, a healthy target and the new image's bytes being served after UpdateService. Against this emulator none of them ever occurs, so code that polls BatchGetBuilds, DescribeImages, DescribeTargetHealth or the listener hangs until its own deadline rather than completing or failing, which is strictly worse than a wrong answer.

Fix: the CodeBuild build-execution state machine behind StartBuild/BatchGetBuilds (phase progression and terminal buildStatus) must drive a successful buildspec to SUCCEEDED so the chain's first observation exists; then each downstream steady state this flow waits on must settle — the ECR image manifest/digest written by the build (distinct digests for distinct images), the ECS service's task placement and deployment rolloutState, the ELBv2 target-group health for the task ENI address, and the listener data path serving the running image's bytes.

Traces: behavioral check codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image (verdict mismatch, 'Check timed out after 60.0s'). The open issue 20261225T171538Z-codebuild-ecr-ecs-elbv2-logs-the-deployment-circuit.md carries only the SIBLING check's replay key (cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served, the circuit-breaker rollback path) and so does not cover this roll-forward check; 20261105T082918Z-codebuild-ecr-ecs-elbv2-logs-the-circuit-breaker.md likewise does not carry it.

## Evidence
Expected (AWS): StartBuild returns buildStatus IN_PROGRESS; BatchGetBuilds polls it to 'SUCCEEDED'; DescribeImages for tag v1 returns imageDigest starting 'sha256:' with imageSizeInBytes > 0; RegisterTaskDefinition's containerDefinitions[0].image ends with that digest; the Fargate service reaches exactly one RUNNING task whose private ENI address lies in the check's VPC CIDR; DescribeTargetHealth reports that address 'healthy'; GET http://<lb DNSName>/ returns 200 whose body equals '<token> <build1 id> v1'. A second build under tag v2 reaches SUCCEEDED with a digest DIFFERENT from v1's and imageSizeInBytes > 0; the new task definition is revision+1 in the same family; after UpdateService onto it, GET through the ALB returns 200 with body '<token> <build2 id> v2' and the deployment reports rolloutState COMPLETED.

Actual (emulator): none of those assertions was reached. Replay verdict line, verbatim:
  [mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
  Error: Check timed out after 60.0s
The requirement is the enum vocabulary and the transitions themselves (buildStatus IN_PROGRESS -> SUCCEEDED; a 'sha256:'-prefixed digest unique per image; target health 'healthy'; HTTP 200 carrying the running image's baked body; DeploymentRolloutState COMPLETED). The project name, build ids, token, image tags, digests, task addresses and load-balancer DNS name any one run mints are values of that run and are not part of the requirement.

## Steps to Reproduce
1. CreateRepository in ECR and create two CloudWatch log groups (one for the build, one for the ECS tasks).
2. Create a CodeBuild service role trusted by codebuild.amazonaws.com with ECR push/pull and logs permissions, and a task execution role trusted by ecs-tasks.amazonaws.com with ECR pull permissions.
3. CreateProject with a buildspec that builds a tiny HTTP-serving image baking '<token> <build id> <tag>' into the body it serves at '/', and docker-pushes it to that repository under tag 'v1'.
4. StartBuild with environmentVariablesOverride carrying the token, the tag and the Dockerfile; assert the returned buildStatus is IN_PROGRESS.
5. Create a public VPC with two subnets, an ALB security group open on tcp/80 to the client CIDRs, a task security group admitting tcp/80 only from the ALB group, an ip-type target group, an ALB and an HTTP:80 listener forwarding to it; create an ECS cluster.
6. Poll BatchGetBuilds until the build leaves IN_PROGRESS and assert buildStatus == 'SUCCEEDED'; read the pushed image's digest and size with DescribeImages.
   -> AWS: SUCCEEDED, digest 'sha256:...' with size > 0. Emulator: never observed — the check is cut off at the 60s budget with nothing captured.
7. RegisterTaskDefinition pinning '<repoUri>@<digest1>'; CreateService (Fargate, behind the target group); poll for one RUNNING task, assert its private ENI address is in the VPC CIDR, poll DescribeTargetHealth for that address 'healthy', then poll the ALB for HTTP 200 and assert the body equals '<token> <build1 id> v1'.
8. StartBuild a second time under tag 'v2', poll it to SUCCEEDED, assert its digest differs from v1's and its size > 0.
9. RegisterTaskDefinition in the same family pinning '<repoUri>@<digest2>' (assert revision == previous+1) and UpdateService onto it.
10. Poll the ALB until it answers 200 with body '<token> <build2 id> v2' and DescribeServices reports the deployment rolloutState COMPLETED.

## Resolution

Cause 1 of 1 is closed on the link that really held the chain up: **how long a target-group
registration takes to reach a health verdict.**

Every other link of this chain already settles — the predecessor's own analysis measured the build,
the push, the digest, the task placement and the rollout settling in seconds — and the step that
did not was `DescribeTargetHealth` leaving `initial`. The run of checks a verdict is counted from
was held to a ceiling of twenty seconds
(`…-elasticloadbalancingv2-…/src/state/target_health.rs`, `MAX_VERDICT_RUN`), shared out over the
`HealthyThresholdCount`/`UnhealthyThresholdCount` checks the run takes; since the shortest cadence
`HealthCheckIntervalSeconds` admits is five seconds, EVERY group whose create named a cadence ran
its verdict out to the whole twenty. A roll-forward waits for that verdict twice — once for the
task the service is created on and once for the task the rollout replaces it with — so forty of the
client's sixty seconds went on that one signal and the chain reached no observation at all.

The ceiling is now the span this emulator owes a clock-owed move, measured over the whole run, and
it holds the run of a group that asked for no cadence as well. What a read answers is untouched:
`HealthCheckIntervalSeconds` still reports the value the create stored, and a verdict still takes
exactly as many consecutive checks as the group's thresholds count — what changed is only how far
apart those checks are, and so how long the verdict may take.

The owning crate's new suite
`…-elasticloadbalancingv2-…/tests/all/a_verdict_run_fits_one_clock_owed_span.rs` pins the rule over
both published bounds of the cadence member crossed with both published bounds of the threshold
range, asserting the stored schedule's whole run against the span a clock-owed move is owed in and
polling each registration to the verdict its checks reach.
