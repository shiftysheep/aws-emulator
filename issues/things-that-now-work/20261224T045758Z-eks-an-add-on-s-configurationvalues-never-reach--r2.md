Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: dceaa425fc5f7b878b8c29137234ded1afe90906

# eks: an add-on's configurationValues never reach the in-cluster workload — the CreateAddon/UpdateAddon/DeleteAddon data-plane flow reaches no verdict (killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `dceaa425fc5f7b878b8c29137234ded1afe90906`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Cause 1 of 1: the EKS add-on configurationValues -> kube-system Deployment flow is never observable; the check is killed at its 60 s budget before any part of it answers.

AWS: Smithy models CreateAddon as POST /clusters/{clusterName}/addons (200) with members addonName, addonVersion, `configurationValues` (String), resolveConflicts and tags, UpdateAddon as POST /clusters/{clusterName}/addons/{addonName}/update with the same `configurationValues` member, and both carry InvalidParameterException(400)/InvalidRequestException(400)/ResourceInUseException(409)/ResourceNotFoundException(404). DescribeAddonVersions must list the add-on with a version whose compatibilities name the cluster's own Kubernetes version, and DescribeAddonConfiguration must return a `configurationSchema` JSON document containing exactly one integer replica-count property with a default. AWS then APPLIES those values to the add-on's workload: the replica-count property supplied in configurationValues becomes the kube-system Deployment's spec.replicas (GET /apis/apps/v1/namespaces/kube-system/deployments/<addon> answers 200 once the add-on controller has written it, 404 before), converges to that many Running+Ready pods, UpdateAddon with a new value moves spec.replicas, DeleteAddon removes the Deployment (the GET returns to 404) and DescribeAddon then answers ResourceNotFoundException. DescribeAddon reports status ACTIVE once applied. (Recorded behavior for the data-plane effect; the API shapes and errors are modeled.)

Emulator: none of it is ever answered — the replay reports `the check timed out: its process outlived its 60s budget and was killed`. The emulator never produces a settled cluster + node group (the check requires at least 2 nodes reporting Ready via GET /api/v1/nodes) from which the kube-system Deployment could be read, so no configurationValues effect, no UpdateAddon move and no DeleteAddon removal is ever observed. No status, error code or message is recorded at all.

Why: a client that sizes an add-on through configurationValues — the documented way to configure CoreDNS, metrics-server or the VPC CNI — gets an API that takes the value and a cluster in which it has no observable effect, and no point at which the add-on can be seen applied, updated or removed.

Fix: the EKS add-on handlers (CreateAddon / UpdateAddon / DeleteAddon) together with the served cluster's Kubernetes state — configurationValues must be rendered into the add-on's kube-system Deployment that the served API exposes, and the cluster/nodegroup/add-on state machines must settle inside one client session so the Deployment is reachable.

The open issue 20261220T144821Z-eks-5-causes-the-add-on-configurationvalues-workload.md names this check in its trace ids but carries NO replay key for it (its keys cover only the HPA and certificate-authority checks), so the replay report does not mark this failure owned and it is filed here.

Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Expected (AWS): DescribeAddonVersions lists metrics-server for the cluster's Kubernetes version; DescribeAddonConfiguration returns a schema with one integer replica property and default; CreateAddon with configurationValues={<replica prop>: N} makes GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server answer 200 with spec.replicas == N and N Ready pods, DescribeAddon reports ACTIVE; UpdateAddon with a different value moves spec.replicas; DeleteAddon returns that GET to 404 and DescribeAddon to ResourceNotFoundException.
Actual (emulator): `Error: the check timed out: its process outlived its 60s budget and was killed` — no cluster/nodegroup ever settles with >= 2 Ready nodes, and not one of the reads above is answered.

## Steps to Reproduce
1. Build and boot the emulator, then replay eks.addon-configuration-values-reach-the-in-cluster-workload.
2. By hand: CreateCluster (authenticationMode API_AND_CONFIG_MAP, subnets in two zones) and poll DescribeCluster to ACTIVE; CreateNodegroup with desiredSize 2 and poll it to ACTIVE.
3. Build a kubeconfig from DescribeCluster's endpoint + certificateAuthority.data and GET /api/v1/nodes — expect >= 2 nodes with Ready=True.
4. Call DescribeAddonVersions(addonName=metrics-server, kubernetesVersion=<cluster version>) and DescribeAddonConfiguration for the chosen version; read the schema's integer replica property and default.
5. CreateAddon with configurationValues={<that property>: a value differing from the default}, then GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server and compare spec.replicas and the Ready pod count; UpdateAddon with another value and re-read; DeleteAddon and confirm the Deployment GET answers 404 and DescribeAddon answers ResourceNotFoundException.
6. Each step must answer inside the client's session budget.
