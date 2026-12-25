Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull
Issue-Key: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task|_pull_through_cache_repo#4|AssertionError|assert ".dkr.ecr." in uri, uri
Issue-Key: ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull|_pull_through_cache_repo#3|AssertionError|assert ".dkr.ecr." in uri, uri
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 300feb49c350b7cd891abab1f21ce7efc1a91acf

# ecr__ecs__logs: a pull-through-cache repository URI has no .dkr.ecr. registry authority, so no ECS task can be launched off a private cache image

> _Note: this issue was identified against the code base at commit `300feb49c350b7cd891abab1f21ce7efc1a91acf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
Cause 1 of 1: the private pull-through-cache repository the container-image-pull checks build reports a repositoryUri with no registry authority, so both checks abort in setup before any pull is attempted.

AWS: Smithy (ECR) Repository.repositoryUri — "The URI for the repository. You can use this URI for container image push and pull operations". For a pull-through cache repository the private image reference is `<registryId>.dkr.ecr.<region>.amazonaws.com/<ecrRepositoryPrefix>/<upstream-repository-path>:<tag>` — the `.dkr.ecr.` and `.amazonaws.com` labels are fixed text, the registry id and Region come from the account and Region the repository lives in, and the path comes from the cache rule's prefix plus the upstream image path.
Emulator: the URI is the emulator listener authority plus the path — of the form `<ip>:<port>/<prefix>/<upstream-path>:<tag>` (replayed as '127.0.0.1:41029/sim2real-xsvc-ptc-a640b1d91f7b/docker/library/busybox:latest' and '127.0.0.1:45431/sim2real-xsvc-ptc-167e9ff7f7d6/docker/library/busybox:latest'). It contains no '.dkr.ecr.' substring, so the assertion that the private image is an ECR registry reference fails in _pull_through_cache_repo.
Why: a client that composes a private pull-through-cache image reference from the API answer gets a reference that is not an ECR registry reference at all: it cannot authenticate to it with an ECR authorization token, cannot put it in a task definition image field that ECS resolves as ECR, and cannot tell which account/Region the cache lives in. Here it also makes the execution-role permission differential (ResourceInitializationError for a role without ecr:GetAuthorizationToken vs CannotPullContainerError 403 for a role without the repository actions) unreachable.
Fix: the ECR repository serializer/state that composes repositoryUri, including for repositories created by a pull-through cache rule — it must emit `<registryId>.dkr.ecr.<region>.amazonaws.com/<path>` rather than the listener address. The open issues 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md and 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md cover the same member under the `ecr` heading and are not marked OWNED for these checks.
Traces: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task, ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull.

## Evidence
Expected: `assert ".dkr.ecr." in uri` holds for the private pull-through-cache image URI, i.e. <registryId>.dkr.ecr.<region>.amazonaws.com/<prefix>/docker/library/busybox:latest.
Actual (replay): AssertionError: 127.0.0.1:41029/sim2real-xsvc-ptc-a640b1d91f7b/docker/library/busybox:latest (and 127.0.0.1:45431/sim2real-xsvc-ptc-167e9ff7f7d6/docker/library/busybox:latest in the second check). The host:port and generated prefix vary per run; the absent registry authority is the defect.

## Steps to Reproduce
1. ecr:CreatePullThroughCacheRule for the docker.io upstream with a prefix. 2. Create/describe the backing repository and read repositoryUri. 3. Build the private image reference '<repositoryUri>:latest' — it has no '.dkr.ecr.' authority, so it is not an ECR registry reference and the ECS task that should pull through the cache is never launched.
