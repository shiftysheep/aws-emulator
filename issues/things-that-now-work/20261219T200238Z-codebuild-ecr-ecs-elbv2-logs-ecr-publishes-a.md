Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 3739c1c0aeba8d2b2e3b483604c4ada8bbf9a1da

# codebuild__ecr__ecs__elbv2__logs: ECR publishes a repositoryUri on a registry host the emulator does not serve, so no image can be pushed or pulled and the container CI/CD chain never starts

> _Note: this issue was identified against the code base at commit `3739c1c0aeba8d2b2e3b483604c4ada8bbf9a1da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository / DescribeRepositories (repositoryUri)

## Description
Cause 1 of 1: the repositoryUri ECR hands back names a registry authority that is not one of the emulator's own listeners, so every push and pull against it fails to connect.
  AWS: Smithy (ecr) documents Repository.repositoryUri as 'The URI for the repository. You can use this URI for container image push and pull operations.' — the published URI is a usable address, and the address an emulator publishes must be an address it is reached on (host:port it serves, with the resource path carried in the path).
  Emulator: CreateRepository answers a repositoryUri of the form '<account>.dkr.ecr.<region>.localhost:<port>/<repoName>' — e.g. '000000000000.dkr.ecr.us-west-2.localhost:33033/<repo>' and '...localhost:35085/<repo>' on two runs. That host is not one of the emulator's own hosts; the emulator is reached on 127.0.0.1:<api-port> (41285 and 38491 on the two runs). The shape, not the particular port, is the defect: the authority is synthesised from the AWS DNS template rather than from the listener the emulator actually announces, so it resolves/connects nowhere.
  Why: a client that does what the member documents — docker login / docker push / docker pull against repositoryUri, or any build that bakes it into a task definition's image — cannot reach a registry at all. In this scenario it means CodeBuild cannot publish an image, ECS cannot pull one, and the whole CI/CD chain (build → push → deploy → ALB serves the baked body, and its rollback twin) never gets past its first step.
  Fix: ECR's repositoryUri construction in the CreateRepository/DescribeRepositories response serializer (and wherever registryUri/the registry authority is minted for the OCI data plane) must publish the emulator's own served authority rather than the AWS '<account>.dkr.ecr.<region>.<suffix>' template.
  Note: open issue 20261217T063533Z-ecr-public-unreachable-published-registry-authority-blocks-the.md and 20261218T130130Z-ecr-public-published-registry-authority-has-no-public.md report the same class of defect for ECR *Public*; neither covers the private-registry repositoryUri failing here. Open issue 20261217T090000Z-codebuild-ecr-ecs-elbv2-logs-the-chain-settles-but-a-targets-first-verdict-is-a-cadence-away.md is a different cause in this same service group (target health cadence) and does not cover this.
  Traces: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image, codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served.

## Evidence
Both checks fail on the same assertion, line 44/46 of their runners:
  assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p

Actual (emulator), run 1:
  AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:33033/sim2real-xsvc-ecr-4d0ef489697f: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:41285/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Actual (emulator), run 2:
  AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:35085/sim2real-xsvc-ecr-5d406e27d5fa: its host is not one of the emulator's own hosts; ... needs http(s)://127.0.0.1:38491/<resource path> ...

Expected (AWS): the repositoryUri is an authority the emulator serves, with the repository name as the path — the registry host must be one the emulator announces, not the '<account>.dkr.ecr.<region>.<suffix>' DNS template. (The accounts, repository names and ports above are per-run values; the unreachable-authority shape is the requirement being violated.)

The failure is the first ECR assertion in each check, so neither CodeBuild, ECS, ELBv2 nor Logs behavior in these two scenarios was ever exercised.

## Steps to Reproduce
1. Call ecr:CreateRepository for any repository name.
2. Read repositoryUri from the response (or from a subsequent DescribeRepositories).
3. Compare the host:port of that URI to the authority the emulator is actually reached on.
4. Observe it is '<account>.dkr.ecr.<region>.localhost:<some port>' — a host the emulator does not serve — so an HTTP(S) request to https://<repositoryUri>/v2/ (or a docker login/push against it) cannot connect.
