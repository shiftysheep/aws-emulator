Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__ecs__iam.e2e-ecracc-ecs-services-ecr-access-check-lifecycle
Issue-Key: ecr__ecs__iam.e2e-ecracc-ecs-services-ecr-access-check-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 300feb49c350b7cd891abab1f21ce7efc1a91acf

# ecr__ecs__iam: the repository URI resolved from an ECS task definition image is the emulator's bare host:port, so it addresses no repository in this account and Region

> _Note: this issue was identified against the code base at commit `300feb49c350b7cd891abab1f21ce7efc1a91acf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRepositories

## Description
Cause 1 of 1: the ECR-access solve trajectory resolves the task definition's container image back to a repository URI, and the URI the emulator publishes names neither the account nor the Region.

AWS: Smithy (ECR) Repository.repositoryUri — "The URI for the repository. You can use this URI for container image push and pull operations". DescribeRepositories answers `<registryId>.dkr.ecr.<region>.amazonaws.com/<repositoryName>`: fixed text `.dkr.ecr.` and `.amazonaws.com`, with the registry id (the owning account), the Region and the repository name taken from the repository being described. That is what lets a caller confirm that an ECS container image points at a repository in this account and Region.
Emulator: the resolved URI is the emulator listener authority plus the repository name — of the form `<ip>:<port>/<repositoryName>` (replayed as '127.0.0.1:43339/sim2real-ecracc-e2e-41d4bcbe762f-repository-c2a8ac94df51'). It carries no `.dkr.ecr.` segment, no Region label and no account id, so the ECR-access check cannot tie the image to the repository it describes and phase 2 of 4 (solve) fails.
Why: a client auditing which ECR repository an ECS service pulls from (the documented ecs:DescribeTaskDefinition -> ecr:DescribeRepositories trajectory) cannot match the image reference to a repository, cannot tell an in-account repository from a foreign one, and cannot build the `docker login` registry host from the API answer.
Fix: the ECR repository serializer/state that composes repositoryUri for DescribeRepositories (and CreateRepository), which must derive the authority from the repository's registryId and Region rather than from the listener address. The open issues 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md and 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md name the same member under the `ecr` heading and are not marked OWNED for this check.
Traces: ecr__ecs__iam.e2e-ecracc-ecs-services-ecr-access-check-lifecycle.

## Evidence
Expected: a repository URI of the form <registryId>.dkr.ecr.<region>.amazonaws.com/<repositoryName> that addresses the described repository in the caller's account and Region.
Actual (replay): AssertionError: [phase 2/4 solve] the resolved repository URI '127.0.0.1:43339/sim2real-ecracc-e2e-41d4bcbe762f-repository-c2a8ac94df51' must address 'sim2real-ecracc-e2e-41d4bcbe762f-repository-c2a8ac94df51' in this account and region. (host:port and the generated repository name vary per run; the missing registry authority is the defect.)

## Steps to Reproduce
1. Deploy the ecracc Fargate service stack so a task definition references an ECR repository in this account. 2. Run the solve trajectory: ecs:ListServices, ecs:DescribeServices, ecs:DescribeTaskDefinition, iam:ListAttachedRolePolicies, iam:ListRolePolicies, ecr:DescribeRepositories. 3. Compare the image's registry authority with the described repository's repositoryUri: the emulator returns '<ip>:<port>/<name>', which names no account or Region.
