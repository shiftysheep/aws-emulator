Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# codebuild__ecr__ecs__elbv2__logs: the ECR repository URI the emulator publishes names a host the emulator does not serve (<account>.dkr.ecr.<region>.localhost:<port>), so the CI/CD chain's image push and pull are unreachable

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRepositories

## Description
Cause 1 of 1: the repositoryUri the emulator serves for the chain's ECR repository is published on a DNS authority that is not one of the emulator's own hosts, so no client of the emulator can reach the registry at the address the emulator told it to use.
AWS: recorded behavior only for the emulator's addressing contract — on AWS the registry authority <registryId>.dkr.ecr.<region>.amazonaws.com resolves and serves the OCI Distribution v2 data plane, and a client that takes repositoryUri from the API and pushes/pulls there succeeds. An emulator must therefore publish an authority it actually answers on: http(s)://<the emulator's own host>:<port>/<resource path>, or a per-resource listener on one of its own hosts.
Emulator: repositoryUri is served as `<account>.dkr.ecr.<region>.localhost:<port>/<repository-name>` — a host in the unserved .localhost zone that is not among the emulator's own hosts, while the emulator is actually reached on 127.0.0.1:<its port>. Both CI/CD-chain checks abort on the very first step, before any build, push or ECS rollout, because the address they were handed cannot be used. (Related but distinct from the open ecr-service issues 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md and 20261225T043740Z-ecr-describerepositories-serves-repository-repositoryuri-as-the-emulator--r3.md; those are filed under service 'ecr'. It is also not the already-open chain issues 20261228T203020Z-codebuild-ecr-ecs-elbv2-logs-the-codebuild-ecr--r4.md / 20261228T064801Z-codebuild-ecr-ecs-elbv2-logs-the-unhealthy-build--r2.md, which describe the chain reaching no observable step after it starts; here it is refused at the published address.)
Why: the whole CodeBuild→ECR→ECS/ALB flow is unusable — a client that does the documented thing (read repositoryUri, docker login/push to it, reference it as an ECS task-definition image) gets a name that does not resolve or a host the emulator never answers, so neither the roll-forward nor the circuit-breaker rollback scenario can be exercised at all.
Fix: the ECR repository URI construction (the component that builds repositoryUri/registry authority for CreateRepository/DescribeRepositories responses) must publish an authority the emulator serves, and the registry data plane must answer on it.
Traces: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image, codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served

## Evidence
codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image — AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:35201/sim2real-xsvc-ecr-<id>: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener.
codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served — AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:35725/sim2real-xsvc-ecr-<id>: same published-host mismatch.
Both failures are raised by ctx.published_url_mismatch at the top of the check (line 44/46), i.e. on the repositoryUri read back from the newly created repository, before any build or deployment step runs. The host portion is the defect; the port and the generated repository name differ per run and are not part of the requirement.

## Steps to Reproduce
1) CreateRepository in ECR (the CI/CD chain scenario's repository).
2) Read repositoryUri from the CreateRepository/DescribeRepositories response.
3) Compare its host with the emulator's own serving hosts: it is <account>.dkr.ecr.<region>.localhost, which the emulator does not serve and which does not resolve, while the emulator answers on 127.0.0.1:<port>.
4) Any attempt to docker login / push / pull or to use the URI as an ECS task-definition image therefore cannot connect.
