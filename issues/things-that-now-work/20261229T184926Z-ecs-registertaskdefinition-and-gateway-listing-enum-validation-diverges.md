Issue-Source: trace-sweep-divergence
Issue-Trace: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused ecs-register-task-definition-gpu-mps-compute-percent-outside-1-to-100-refused ecs-register-task-definition-gpu-mps-memory-below-one-refused ecs-register-task-definition-off-enum-members-refused ecs-register-task-definition-pid-mode-outside-host-and-task-refused ecs-register-task-definition-proxy-type-outside-appmesh-refused ecs-register-task-definition-rejects-efs-transit-encryption-outside-enum ecs-register-task-definition-rejects-ipc-mode-outside-enum ecs-register-task-definition-rejects-network-mode-outside-enum ecs-register-task-definition-rejects-port-mapping-app-protocol-outside-enum ecs-register-task-definition-rejects-resource-requirement-type-outside-enum ecs-task-definition-cpu-architecture-enum-edge ecs-task-definition-isolation-mode-enum-edge ecs-task-definition-operating-system-family-enum-edge ecs-register-task-definition-gpu-mps-mixed-with-exclusive-or-external-refused ecs-register-task-definition-refuses-references-to-undeclared-containers ecs-register-task-definition-unrecognised-port-protocol-stored-as-tcp ecs-gateway-cluster-association-listing-refusals
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs|RegisterTaskDefinition|4xx->4xx|$.__type
Issue-Key: ecs|RegisterTaskDefinition|4xx->4xx|$.message
Issue-Key: ecs|RegisterTaskDefinition|4xx->2xx|$.__type
Issue-Key: ecs|RegisterTaskDefinition|4xx->2xx|$.message
Issue-Key: ecs|RegisterTaskDefinition|4xx->2xx|status
Issue-Key: ecs|RegisterTaskDefinition|2xx->4xx|$.taskDefinition
Issue-Key: ecs|RegisterTaskDefinition|2xx->4xx|status
Issue-Key: ecs|DescribeTaskDefinition|2xx->4xx|$.tags
Issue-Key: ecs|DescribeTaskDefinition|2xx->4xx|$.taskDefinition
Issue-Key: ecs|DescribeTaskDefinition|2xx->4xx|status
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->2xx|$.__type
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->2xx|$.message
Issue-Key: ecs|ListGatewayClusterAssociations|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ecs: RegisterTaskDefinition and gateway listing enum validation diverges from AWS

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
5 causes. The emulator's input validation for ECS enum-valued members diverges from AWS in three directions at once: an off-enum value is refused with the wrong error class and emulator-authored wording, several content rules AWS enforces are not enforced at all, and one value AWS accepts is refused.

Cause 1 of 5: an off-enum member value is refused as InvalidParameterException with emulator wording instead of ClientException with AWS's wording.
  AWS: Smithy: RegisterTaskDefinition's modelled errors include both `ClientException` (httpError 400) and `InvalidParameterException` (httpError 400); `EFSAuthorizationConfig.iam` targets the `EFSAuthorizationConfigIAM` enum. The recorded refusal is HTTP 400, `__type` = `ClientException`, message `The authorizationConfig.iam value is not valid. Supported values are ENABLED and DISABLED.` The fixed text is `The <memberPath> value is not valid. Supported values are <v1> and <v2>.` — the member path (`authorizationConfig.iam`) comes from the request and the supported-value list from the member's enum; only the template is the requirement, not this recording's particular member.
  Emulator: HTTP 400 but `$.__type` = `InvalidParameterException` and `$.message` = `iam should be one of [DISABLED,ENABLED]` — an emulator-authored sentence with a bare member name, bracket-list syntax and no trailing period.
  Why: a client that branches on the error code sees InvalidParameterException where AWS raises ClientException, so retry/classification logic and any error-message assertion both take the wrong path. This single cluster covers 18 recorded steps across pidMode, ipcMode, networkMode, appProtocol, resourceRequirement type, cpuArchitecture, osFamily and isolation-mode validation, so the wrong class/wording is systematic across RegisterTaskDefinition's enum validation.
  Fix: RegisterTaskDefinition's input validation — the error class it raises for an off-enum member and the message template it formats.
  Traces: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#5 (18 affected steps, incl. ecs-register-task-definition-off-enum-members-refused#task#1..4 and ecs-task-definition-cpu-architecture-enum-edge#task#1).

Cause 2 of 5: content rules AWS refuses are accepted with HTTP 200.
  AWS: recorded behavior — HTTP 400, `__type` = `ClientException`, message `EFS IAM authorization requires a task role.` for an EFS volume with `authorizationConfig.iam: ENABLED` and no `taskRoleArn`. The cluster's other members show the same shape of refusal for GPU MPS mixed with exclusive/EXTERNAL use and for container references to undeclared containers. Fixed text is the whole sentence; it has no variable part.
  Emulator: HTTP 200 with the registration accepted — `status: expected 400, got 200`, `$.__type` missing, `$.message` missing.
  Why: a client gets a revision ECS would never have minted; the task then fails to launch (or mounts without the intended IAM authorization) instead of the registration being rejected, and the family's revision counter advances, shifting every later ARN.
  Fix: RegisterTaskDefinition's validation — the cross-member checks over volumes/authorizationConfig/taskRoleArn, resourceRequirements and container dependency references.
  Traces: ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#6 (7 affected steps, incl. ecs-register-task-definition-gpu-mps-mixed-with-exclusive-or-external-refused#task#4 and ecs-register-task-definition-refuses-references-to-undeclared-containers#task#1).

Cause 3 of 5: an unrecognised portMapping protocol is refused instead of being normalised to tcp.
  AWS: Smithy: `TransportProtocol` enum = tcp | udp. Recorded behavior shows RegisterTaskDefinition answers HTTP 200 and stores the unrecognised protocol as `tcp` — the recorded `taskDefinition.containerDefinitions[0].portMappings` is `[{containerPort 6100, hostPort 0, protocol 'tcp'}, {6101, 0, 'tcp'}, {6102, 0, 'udp'}]`. The requirement is acceptance with normalisation, not refusal.
  Emulator: `status: expected 200, got 400` and `$.taskDefinition` missing from the response.
  Why: a client that submits a protocol string outside the enum (an older SDK, a template with a typo) has its registration rejected where AWS would have accepted it, so the whole downstream flow stops.
  Fix: RegisterTaskDefinition's validation/normalisation of `portMappings[].protocol` — it must coerce an unrecognised value to tcp rather than raise.
  Traces: ecs-register-task-definition-unrecognised-port-protocol-stored-as-tcp#task#1 (3 affected steps, incl. ecs-task-definition-cpu-architecture-enum-edge#task#3).

Cause 4 of 5: the DescribeTaskDefinition that follows that registration therefore 400s as well.
  AWS: recorded behavior — HTTP 200 returning the stored revision (`revision: 1`, `status: 'ACTIVE'`, `requiresCompatibilities: ['EC2']`) and `tags: []`.
  Emulator: `status: expected 200, got 400`; `$.taskDefinition` and `$.tags` both missing.
  Why: the describe fails because the revision does not exist, so a client cannot even read back what was (not) registered. Listed separately because it is a distinct operation and a distinct replay step a fixer must re-run.
  Fix: resolved by cause 3 in the RegisterTaskDefinition validation; re-verify DescribeTaskDefinition's 200 path.
  Traces: ecs-register-task-definition-unrecognised-port-protocol-stored-as-tcp#task#2 (3 affected steps).

Cause 5 of 5: ListGatewayClusterAssociations accepts a status filter value outside the modelled enum.
  AWS: Smithy: `ListGatewayClusterAssociations.status` targets `GatewayClusterAssociationStatusList` (length max 3, uniqueItems) over `GatewayClusterAssociationStatus` = ACTIVE | DISASSOCIATING | INACTIVE; modelled errors include `ClientException` (400). Recorded behavior: HTTP 400, `__type` = `ClientException`, message `Invalid status filter value: DELETED` — fixed text `Invalid status filter value: ` followed by the offending value taken verbatim from the request.
  Emulator: HTTP 200 with a successful listing — `status: expected 400, got 200`, `$.__type` missing, `$.message` missing.
  Why: a caller filtering on a status the service does not define gets an answer (silently filtered or unfiltered) instead of the refusal, so a typo'd filter looks like "no associations in that state". Related open issues 20261227T122941Z-ecs-gateway-listing-operations-accept-status-filter-values.md and 20261229T043825Z-ecs-2-net-new-causes-listgatewayclusterassociations-accepts-out.md describe the same family but the replay does not mark this cluster as owned by either, and 20261226T051024Z-ecs-listgatewayclusterassociations-refuses-a-status-filter-at-the.md is about the opposite (over-refusal at the three-item ceiling).
  Fix: ListGatewayClusterAssociations' input validation for the `status` list members.
  Traces: ecs-gateway-cluster-association-listing-refusals#task#7.

## Evidence
Replay of simparity-wire-aws-v1 (score 95.0%, 115/2308 steps mismatched):
- RegisterTaskDefinition ecs-register-task-definition-efs-iam-authorization-outside-enum-refused#task#5 (18 affected steps), 400->400: `$.__type: value_mismatch (expected 'ClientException', got 'InvalidParameterException')`; `$.message: value_mismatch (expected 'The authorizationConfig.iam value is not valid. Supported values are ENABLED and DISABLED.', got 'iam should be one of [DISABLED,ENABLED]')`
- RegisterTaskDefinition #task#6 (7 affected steps), 400->200: `$.__type: missing (expected 'ClientException')`; `$.message: missing (expected 'EFS IAM authorization requires a task role.')`
- RegisterTaskDefinition ecs-register-task-definition-unrecognised-port-protocol-stored-as-tcp#task#1 (3 affected), 200->400: `$.taskDefinition: missing`; recorded response stores protocol 'tcp' for the unrecognised value
- DescribeTaskDefinition #task#2 (3 affected), 200->400: `$.taskDefinition: missing`, `$.tags: missing (expected [])`
- ListGatewayClusterAssociations ecs-gateway-cluster-association-listing-refusals#task#7, 400->200: `$.__type: missing (expected 'ClientException')`; `$.message: missing (expected 'Invalid status filter value: DELETED')`

## Steps to Reproduce
1. Replay ecs-register-task-definition-efs-iam-authorization-outside-enum-refused: step task#5 returns 400 with __type InvalidParameterException and the message 'iam should be one of [DISABLED,ENABLED]' instead of ClientException / 'The authorizationConfig.iam value is not valid. Supported values are ENABLED and DISABLED.'; step task#6 returns 200 where 400 ClientException 'EFS IAM authorization requires a task role.' is recorded.
2. Replay ecs-register-task-definition-unrecognised-port-protocol-stored-as-tcp: steps task#1 (RegisterTaskDefinition) and task#2 (DescribeTaskDefinition) both return 400 where 200 is recorded.
3. Replay ecs-gateway-cluster-association-listing-refusals step task#7: ListGatewayClusterAssociations with status ['DELETED'] returns 200 instead of 400 ClientException 'Invalid status filter value: DELETED'.
