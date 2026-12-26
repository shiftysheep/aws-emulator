Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 5d994d6881eef41bc4071cff84e8ebdb94fecfcb

# eks: an add-on's configurationValues never reach the in-cluster workload — the CreateAddon/UpdateAddon/DeleteAddon data-plane flow still reaches no verdict (killed at its 60s budget)

> _Note: this issue was identified against the code base at commit `5d994d6881eef41bc4071cff84e8ebdb94fecfcb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Cause 1 of 1: the EKS add-on configurationValues -> kube-system Deployment flow is never observable. The check is killed at its 60 s client budget before any part of the flow answers, so CreateAddon/UpdateAddon/DeleteAddon never reach a verdict. Failing check: eks.addon-configuration-values-reach-the-in-cluster-workload.

Related already-open issues that this failure is NOT marked owned by (neither carries this check's replay key, so the replay report lists the failure as unowned): 20261224T045758Z-eks-an-add-on-s-configurationvalues-never-reach--r2.md and 20261220T144821Z-eks-5-causes-the-add-on-configurationvalues-workload.md. Filing it here so the check id is bound as this issue's replay key; a fixer closing those two should re-replay the check named below.

AWS: Smithy (com.amazonaws.eks#AWSWesleyFrontend) models CreateAddon as POST /clusters/{clusterName}/addons (200) with required clusterName (@length 1..100, pattern ^[0-9A-Za-z][A-Za-z0-9\-_]*$) and addonName plus addonVersion, resolveConflicts (enum), tags and `configurationValues` (String); UpdateAddon as POST /clusters/{clusterName}/addons/{addonName}/update (200) carrying the same `configurationValues` member and returning `update`; DeleteAddon as DELETE /clusters/{clusterName}/addons/{addonName} with the `preserve` query member (default false). All three carry ClientException(400)/InvalidParameterException(400)/InvalidRequestException(400)/ResourceInUseException(409 — not on DeleteAddon)/ResourceNotFoundException(404)/ServerException(500). DescribeAddonConfiguration is GET /addons/configuration-schemas?addonName&addonVersion returning `configurationSchema` (a JSON Schema document that, for metrics-server, declares exactly one integer replica-count property with a default). Recorded behavior for the data-plane consequence: AWS APPLIES configurationValues to the add-on's workload — the replica-count property becomes the kube-system Deployment's spec.replicas (GET /apis/apps/v1/namespaces/kube-system/deployments/<addon> on the cluster endpoint answers 200 once the add-on controller has written it, 404 before), the Deployment converges to that many readyReplicas, DescribeAddon reports status ACTIVE, UpdateAddon with a new value MOVES spec.replicas, and DeleteAddon(preserve=false) removes the Deployment (that GET returns to 404) after which DescribeAddon and UpdateAddon answer ResourceNotFoundException(404).

Emulator: nothing in the flow is answered within a client session — the replay reports `the check timed out: its process outlived its 60s budget and was killed`. No status, error code or error message is produced at all. The prerequisite state never settles inside the session (the flow needs DescribeCluster ACTIVE, a node group ACTIVE, and GET /api/v1/nodes reporting at least 2 Ready nodes) and no kube-system Deployment is ever readable, so no configurationValues effect, no UpdateAddon move and no DeleteAddon removal can be observed.

Why: a client that sizes an add-on through configurationValues — the documented way to configure metrics-server, CoreDNS or the VPC CNI — gets an API that accepts the value and a cluster in which it has no observable effect, and it never reaches the point where the add-on can be seen applied, updated or removed. Any caller polling DescribeAddon or the add-on's Deployment hangs instead of converging or being refused.

Fix: the EKS add-on handlers (CreateAddon / UpdateAddon / DeleteAddon) together with the served cluster's Kubernetes state — configurationValues must be rendered into the add-on's kube-system Deployment that the served API exposes, and the cluster / nodegroup / add-on state machines must settle within one client session so that Deployment is reachable and DeleteAddon(preserve=false) removes it.

Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Expected (AWS): DescribeAddonVersions lists metrics-server for the cluster's own Kubernetes version; DescribeAddonConfiguration returns a configurationSchema with one integer replica property and its default; CreateAddon with configurationValues={<replica prop>: N} drives DescribeAddon to ACTIVE and makes GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server answer 200 with spec.replicas == N and N readyReplicas; UpdateAddon with a different value moves spec.replicas; DeleteAddon(preserve=false) returns that GET to 404 and a subsequent UpdateAddon answers ResourceNotFoundException (404).
Actual (emulator): `Error: the check timed out: its process outlived its 60s budget and was killed` — the cluster/nodegroup never settle with >= 2 Ready nodes, the kube-system Deployment is never readable, and not one of the reads or refusals above is answered (no status, no error code, no message).

## Steps to Reproduce
1. Build and boot the emulator, then replay eks.addon-configuration-values-reach-the-in-cluster-workload.
2. By hand: CreateCluster (accessConfig.authenticationMode API_AND_CONFIG_MAP, subnets in two supported zones) and poll DescribeCluster to ACTIVE; CreateNodegroup with scalingConfig desiredSize 2 and poll DescribeNodegroup to ACTIVE.
3. Build a client from DescribeCluster's endpoint + certificateAuthority.data and GET /api/v1/nodes — expect >= 2 nodes with condition Ready=True.
4. DescribeAddonVersions(addonName=metrics-server, kubernetesVersion=<cluster version>), then DescribeAddonConfiguration for a version whose compatibilities name that cluster version; read the schema's single integer replica property and its default.
5. CreateAddon(configurationValues={<that property>: a value differing from the default}, resolveConflicts=OVERWRITE); poll DescribeAddon to ACTIVE; GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server and compare spec.replicas and readyReplicas to the requested value.
6. UpdateAddon with the schema default and re-read spec.replicas; then DeleteAddon(preserve=false) and confirm the Deployment GET answers 404, DescribeAddon answers ResourceNotFoundException, and UpdateAddon on the deleted add-on answers ResourceNotFoundException.
7. Every step must answer inside the client's session budget.
