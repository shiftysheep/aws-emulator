Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs.ecs-task-definition-cross-region-ecr-uri-rejected
Issue-Key: cloudwatch__ecr__ecs.ecs-task-definition-cross-region-ecr-uri-rejected|run#38|AssertionError|assert "network configuration" in reason.lower(), f"expected a network-reachability failure, got: {reason}"
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# cloudwatch__ecr__ecs: a task naming another region's ECR registry stops with a 'not found' pull error instead of a network-reachability failure

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: in a subnet whose only egress is same-region ECR VPC endpoints (no internet route, no endpoint for any other region), a task whose container image URI names ANOTHER region's ECR registry host stops with a registry-lookup 'not found' error instead of the unreachable-endpoint failure AWS reports.

AWS:      recorded behavior only (no Smithy constraint covers image URIs: RegisterTaskDefinition.containerDefinitions[].image is an unconstrained String, and the stop reason is agent-authored). The recording shows the same-region image pulling successfully over the VPC endpoints (positive control: container exitCode 0), while the cross-region URI — a host with no interface endpoint and no route — stops the task with lastStatus STOPPED, stopCode 'TaskFailedToStart', no container exitCode at all (the container never runs) and a stoppedReason that names the task's NETWORK CONFIGURATION: the reason's fixed text classifies it as a CannotPullContainerError whose text contains 'network configuration' (case-insensitive — AWS's ECS pull failures for an unreachable registry endpoint are worded as a connection/dial failure telling the operator to check the task's network configuration); its variable parts are the registry host, repository and tag taken from the request's image URI. The point is the failure CLASS: unreachable endpoint, not absent image.

Emulator: stopCode is 'TaskFailedToStart' and the container has no exitCode (both correct), but the stoppedReason is 'CannotPullContainerError: pull image manifest has been retried 7 time(s): failed to resolve ref <account>.dkr.ecr.<other-region>.amazonaws.com/<repo>:<tag>: <account>.dkr.ecr.<other-region>.amazonaws.com/<repo>:<tag>: not found' — i.e. the cross-region registry hostname is resolved against the emulator's own registry and answered as a missing image, with no mention of reachability or network configuration. The registry host's region, and the fact that the task's subnet has neither a route nor an endpoint for that host, are both ignored.

Why:     the two failures an operator must distinguish collapse into one. A client diagnosing a stuck deployment reads 'not found' and goes looking for an unpushed tag or a wrong repository name, when the real defect is a missing VPC endpoint / cross-region registry reference; any automation that branches on the stoppedReason (retry the pull vs fix the networking) takes the wrong branch, and a cross-region image URI that AWS can never pull from an isolated subnet looks like a fixable image problem.

Fix:     the task-start image-pull path in the ECS data-plane emulation — resolving containerDefinitions[].image's registry host against the task's networkConfiguration (route table, VPC interface/gateway endpoints) before any repository lookup, and the stoppedReason that path writes for a host the task cannot reach. Related but distinct open issues on registry-host handling: 20261214T224417Z-cloudwatch-ecr-ecs-a-cfn-deployed-ecs-task--r4.md (CFN task-definition image rewritten to the emulator's host:port) and 20261216T161935Z-ecr-ecs-logs-createrepository-publishes-repositoryuri-as-the.md (repositoryUri published as the emulator host); neither covers the reachability classification and the suite marked this check neither OWNED nor ALREADY FILED.

Traces:  failing check cloudwatch__ecr__ecs.ecs-task-definition-cross-region-ecr-uri-rejected (verdict mismatch, AssertionError on the stoppedReason).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 875/1109 passed, 172 mismatched, 62 errored, bootstrap_signal false. Service heading `### cloudwatch__ecr__ecs`: 21/35, 5 failed; this check carries no OWNED / ALREADY FILED marker.

[mismatch] cloudwatch__ecr__ecs.ecs-task-definition-cross-region-ecr-uri-rejected
  check_cloudwatch__ecr__ecs_ecs_task_definition_cross_region_ecr_uri_rejected.py, line 79, in run
    assert "network configuration" in reason.lower(), f"expected a network-reachability failure, got: {reason}"
  AssertionError: expected a network-reachability failure, got: CannotPullContainerError: pull image manifest has been retried 7 time(s): failed to resolve ref 000000000000.dkr.ecr.us-east-1.amazonaws.com/sim2real-ecrxr-2b1ff157bb9d/amazonlinux/amazonlinux:2023: 000000000000.dkr.ecr.us-east-1.amazonaws.com/sim2real-ecrxr-2b1ff157bb9d/amazonlinux/amazonlinux:2023: not found
  (the account id, repository prefix and region in that string are this run's values filling the template, not requirements; the requirement is the failure class the text expresses.)
  Preceding assertions that PASSED: the same-region pull over the VPC endpoints exited 0, and the cross-region task's stopCode was 'TaskFailedToStart' — only the reason's classification diverges, plus the fact that the pull was attempted against a registry the task has no route to at all.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateVpc + CreateSubnet with no internet gateway and no NAT; attach a gateway endpoint for com.amazonaws.<region>.s3 and interface endpoints for com.amazonaws.<region>.ecr.api and com.amazonaws.<region>.ecr.dkr only.
3. CreateCluster; CreatePullThroughCacheRule for public.ecr.aws and warm the repository <prefix>/amazonlinux/amazonlinux:2023.
4. RegisterTaskDefinition A with image <account>.dkr.ecr.<region>.amazonaws.com/<repo>:2023 and an execution role; RunTask it in the isolated subnet — it must pull over the endpoints and exit 0 (this passes).
5. RegisterTaskDefinition B identical except image <account>.dkr.ecr.<OTHER-region>.amazonaws.com/<repo>:2023; RunTask it in the same subnet.
6. DescribeTasks until lastStatus STOPPED. Observed: stopCode 'TaskFailedToStart' and no exitCode (correct) but stoppedReason 'CannotPullContainerError: pull image manifest has been retried 7 time(s): failed to resolve ref <uri>: <uri>: not found'. Expected: a CannotPullContainerError naming the task's network configuration / an unreachable registry endpoint, because the subnet has no route or endpoint for the other region's registry host.
