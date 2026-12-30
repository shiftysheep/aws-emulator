Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused ecs-register-task-definition-rejects-efs-transit-encryption-outside-enum ecs-register-task-definition-gpu-mps-compute-percent-outside-1-to-100-refused ecs-register-task-definition-gpu-mps-memory-below-one-refused ecs-register-task-definition-gpu-mps-mixed-with-exclusive-or-external-refused ecs-register-task-definition-proxy-type-outside-appmesh-refused ecs-task-definition-isolation-mode-enum-edge
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.compatibilities[*]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.volumes[*].efsVolumeConfiguration.rootDirectory
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.compatibilities[*]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.volumes[*].efsVolumeConfiguration.rootDirectory
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.25"]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="ecs.capability.efs"]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="ecs.capability.efsAuth"]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.revision
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.taskDefinitionArn
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.25"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="ecs.capability.efs"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="ecs.capability.efsAuth"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.revision
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.17"]
Issue-Key: ecs|RegisterTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="ecs.capability.aws-appmesh"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.17"]
Issue-Key: ecs|DescribeTaskDefinition|2xx->2xx|$.taskDefinition.requiresAttributes[name="ecs.capability.aws-appmesh"]
Issue-Related: 20261229T133014Z-ecs-registertaskdefinition-omits-the-derived-requiresattributes-list.md
Issue-Related: 20261229T184926Z-ecs-task-definition-responses-omit-the-derived-requiresattributes--r2.md
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ecs: registered task definitions report the wrong compatibilities set and drop feature capability attributes

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
10 causes. The emulator computes a task definition's `compatibilities` list from the request without narrowing it by the launch types the definition's content actually supports, and it omits the feature capability entries (EFS, EFS-IAM, GPU MPS, App Mesh) from `requiresAttributes`. Both the write path (RegisterTaskDefinition) and the read-back path (DescribeTaskDefinition) carry the same wrong values, and the EFS volume default for `rootDirectory` is not materialised. The open issue 20261229T170216Z-ecs-9-net-new-causes-putaccountsetting-ignores-principalarn.md mentions SHARED isolation not narrowing compatibilities, but none of the clusters below are marked owned by it, so they are filed here.

Cause 1 of 10: RegisterTaskDefinition of an EFS-IAM volume reports compatibilities out of order/with the wrong members, drops the EFS capability attributes, and omits the rootDirectory default.
  AWS: Smithy: `Compatibility` enum = EC2 | FARGATE | EXTERNAL | MANAGED_INSTANCES; `TaskDefinition.compatibilities` is service-derived. `EFSVolumeConfiguration.rootDirectory` doc: "If this parameter is omitted, the root of the Amazon EFS volume will be used. Specifying `/` will have the same effect as omitting this parameter" — the recording shows the service echoes the resolved value `/`. Recorded behavior shows this definition is compatible with EC2 only (compatibilities `['EC2']`) and derives `ecs.capability.efsAuth`, `ecs.capability.efs`, `com.amazonaws.ecs.capability.docker-remote-api.1.25`.
  Emulator: `$.taskDefinition.compatibilities[0]` is 'EXTERNAL' where 'EC2' is required and an extra `compatibilities[1]`='EC2' is appended; `requiresAttributes[0..2]` (efsAuth, efs, docker-remote-api.1.25) all missing; `$.taskDefinition.volumes[0].efsVolumeConfiguration.rootDirectory` missing (expected '/'). Status 200 both sides.
  Why: a client picking a launch type from `compatibilities` is told the revision runs on EXTERNAL (ECS Anywhere) when it cannot, and sees no EFS requirement at all; a client diffing a stored revision against its template sees rootDirectory flapping between unset and '/'.
  Fix: the RegisterTaskDefinition handler's task-definition derivation (compatibilities narrowing + capability-attribute derivation) and the EFS volume defaulting in its input normalisation.
  Traces: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#3 (2 affected steps).

Cause 2 of 10: DescribeTaskDefinition reads the same EFS revision back with the same wrong compatibilities, missing EFS attributes and missing rootDirectory.
  AWS: as cause 1 — DescribeTaskDefinition returns the same `TaskDefinition` shape.
  Emulator: identical key set diverges on a 200.
  Why: the defect is not recoverable by re-describing.
  Fix: DescribeTaskDefinition's state read/serializer for the stored revision.
  Traces: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#4 (2 affected steps).

Cause 3 of 10: the second EFS registration in the same family repeats cause 1 and also lands on the wrong revision number.
  AWS: recorded behavior — the second accepted registration in the family is revision 2 with ARN suffix `:2`; revision numbering advances once per ACCEPTED registration.
  Emulator: `$.taskDefinition.revision` 3 where 2 is required and `$.taskDefinition.taskDefinitionArn` ends `:3` instead of `:2`, plus the cause-1 compatibilities/efsAuth/efs/docker-remote-api.1.25/rootDirectory divergences. (The revision skew follows from registrations the emulator accepts that AWS refuses — see the companion issue on RegisterTaskDefinition validation.)
  Why: every ARN a client stores for the revision points at a different revision than AWS would have minted, so service/task references built from it are wrong.
  Fix: the RegisterTaskDefinition handler's revision allocation (allocate only after validation succeeds) plus the derivation step from cause 1.
  Traces: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#7.

Cause 4 of 10: DescribeTaskDefinition of that revision reports revision 3 for the family's second revision and repeats the EFS divergences.
  AWS: as cause 3.
  Emulator: `$.taskDefinition.revision` 3 vs 2, plus compatibilities/efsAuth/efs/docker-remote-api.1.25/rootDirectory, on a 200.
  Fix: as cause 3, read path.
  Traces: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#8.

Cause 5 of 10: RegisterTaskDefinition of a GPU MPS resource requirement reports the wrong compatibilities and drops `ecs.capability.gpu-sharing-mps`.
  AWS: recorded behavior only — compatibilities `['EC2']` and `requiresAttributes` containing `{'name': 'ecs.capability.gpu-sharing-mps'}`.
  Emulator: `compatibilities[0]`='EXTERNAL' instead of 'EC2' with an extra 'EC2' appended; `requiresAttributes[0]` missing. Status 200.
  Why: a GPU-sharing revision looks runnable on EXTERNAL instances and carries no GPU-sharing requirement for placement.
  Fix: the same derivation step, for resourceRequirements content.
  Traces: ecs-register-task-definition-gpu-mps-compute-percent-outside-1-to-100-refused#task#2 (4 affected steps).

Cause 6 of 10: DescribeTaskDefinition reads the GPU MPS revision back with the same divergence.
  AWS: as cause 5.
  Emulator: same three keys diverge on a 200.
  Fix: read path of the same derivation.
  Traces: ecs-register-task-definition-gpu-mps-compute-percent-outside-1-to-100-refused#task#4 (4 affected steps).

Cause 7 of 10: RegisterTaskDefinition of an App Mesh proxyConfiguration adds MANAGED_INSTANCES to compatibilities and drops the App Mesh capability attributes.
  AWS: Smithy: RegisterTaskDefinition input member `proxyConfiguration` targets `ProxyConfiguration`; `Compatibility` includes MANAGED_INSTANCES but the recording shows this definition is not compatible with it. Recorded behavior derives `com.amazonaws.ecs.capability.docker-remote-api.1.17` and `ecs.capability.aws-appmesh`.
  Emulator: extra `$.taskDefinition.compatibilities[1]`='MANAGED_INSTANCES' (expected absent); both named `requiresAttributes` entries missing. Status 200.
  Why: a client is told an App Mesh sidecar revision can be launched on ECS Managed Instances, and loses the App Mesh host requirement.
  Fix: the same derivation step, for proxyConfiguration content.
  Traces: ecs-register-task-definition-proxy-type-outside-appmesh-refused#task#2.

Cause 8 of 10: DescribeTaskDefinition repeats cause 7 for the stored revision.
  AWS: as cause 7.
  Emulator: same keys diverge on a 200.
  Fix: read path.
  Traces: ecs-register-task-definition-proxy-type-outside-appmesh-refused#task#3.

Cause 9 of 10: RegisterTaskDefinition of a task definition whose isolation/runtime content restricts it to MANAGED_INSTANCES returns the unnarrowed three-member compatibilities list.
  AWS: recorded behavior only — compatibilities is exactly `['MANAGED_INSTANCES']` for this content.
  Emulator: `compatibilities[0]`='EC2' where 'MANAGED_INSTANCES' is required, with extra `[1]`='FARGATE' and `[2]`='MANAGED_INSTANCES'. Status 200.
  Why: the emulator reports launch types the revision cannot use, so launch-type selection built on the response fails at RunTask instead of being ruled out up front.
  Fix: the compatibilities narrowing in the RegisterTaskDefinition handler — it appears to emit the full `Compatibility` enum rather than the supported subset.
  Traces: ecs-task-definition-isolation-mode-enum-edge#task#2.

Cause 10 of 10: DescribeTaskDefinition repeats cause 9.
  AWS: as cause 9.
  Emulator: same three keys diverge on a 200.
  Fix: read path.
  Traces: ecs-task-definition-isolation-mode-enum-edge#task#4.

## Evidence
Replay of simparity-wire-aws-v1 (score 95.0%). All ten clusters are verdict=mismatch with expected_status==actual_status==200:
- RegisterTaskDefinition ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#3: `compatibilities[0]: value_mismatch (expected 'EC2', got 'EXTERNAL')`; `compatibilities[1]: extra (got 'EC2')`; `requiresAttributes[0]` ecs.capability.efsAuth, `[1]` ecs.capability.efs, `[2]` com.amazonaws.ecs.capability.docker-remote-api.1.25 missing; `volumes[0].efsVolumeConfiguration.rootDirectory: missing (expected '/')`
- DescribeTaskDefinition #task#4: identical key set
- RegisterTaskDefinition #task#7 and DescribeTaskDefinition #task#8: the above plus `revision: value_mismatch (expected 2, got 3)` and `taskDefinitionArn` ending ':3' instead of ':2'
- RegisterTaskDefinition ecs-register-task-definition-gpu-mps-compute-percent-outside-1-to-100-refused#task#2 and DescribeTaskDefinition #task#4: `compatibilities[0]` 'EC2'->'EXTERNAL', extra `[1]`='EC2', `requiresAttributes[0]` ecs.capability.gpu-sharing-mps missing (4 affected steps each)
- RegisterTaskDefinition/DescribeTaskDefinition ecs-register-task-definition-proxy-type-outside-appmesh-refused#task#2/#task#3: extra `compatibilities[1]`='MANAGED_INSTANCES'; `requiresAttributes[name="com.amazonaws.ecs.capability.docker-remote-api.1.17"]` and `[name="ecs.capability.aws-appmesh"]` missing
- RegisterTaskDefinition/DescribeTaskDefinition ecs-task-definition-isolation-mode-enum-edge#task#2/#task#4: `compatibilities[0]: value_mismatch (expected 'MANAGED_INSTANCES', got 'EC2')`, extra `[1]`='FARGATE', extra `[2]`='MANAGED_INSTANCES'

## Steps to Reproduce
1. Replay ecs-register-task-definition-efs-iam-authorization-outside-enum-refused and read `$.taskDefinition.compatibilities`, `$.taskDefinition.requiresAttributes` and `$.taskDefinition.volumes[0].efsVolumeConfiguration.rootDirectory` at steps task#3, task#4, task#7 and task#8.
2. Replay ecs-register-task-definition-gpu-mps-compute-percent-outside-1-to-100-refused steps task#2 and task#4 and read compatibilities/requiresAttributes.
3. Replay ecs-register-task-definition-proxy-type-outside-appmesh-refused steps task#2 and task#3.
4. Replay ecs-task-definition-isolation-mode-enum-edge steps task#2 and task#4 and read compatibilities.
Every response is HTTP 200 and diverges on the keys listed in the evidence.
