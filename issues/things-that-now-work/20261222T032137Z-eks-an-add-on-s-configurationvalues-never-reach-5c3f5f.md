Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: ce106bb55456b0c72a5a64790e412387dd156bf3

# eks: an add-on's configurationValues never reach the in-cluster workload — the CreateAddon/UpdateAddon/DeleteAddon flow reaches no verdict (killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `ce106bb55456b0c72a5a64790e412387dd156bf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Cause 1 of 1: the add-on configurationValues → in-cluster workload flow never reaches any verdict; the check's process is killed at its 60 s budget.

AWS: Smithy (service-com-amazonaws-eks-awswesleyfrontend) models CreateAddon as POST /clusters/{clusterName}/addons with a `configurationValues` String member, UpdateAddon as POST /clusters/{clusterName}/addons/{addonName}/update with the same member returning an `update`, and DeleteAddon as DELETE /clusters/{clusterName}/addons/{addonName}; all three carry ResourceNotFoundException (404) and InvalidParameterException (400). Beyond the shapes, the data-plane effect is recorded behavior only: AWS renders configurationValues into the add-on's kube-system workload, so a replicaCount supplied at CreateAddon becomes the kube-system Deployment's spec.replicas (readable through the cluster endpoint at /apis/apps/v1/namespaces/kube-system/deployments/<addon>) and converges to that many Running/Ready pods, UpdateAddon with a new value moves spec.replicas, DescribeAddon reports status ACTIVE once applied, and DeleteAddon removes the Deployment.
Emulator: none of that is ever observed. The replay reports `the check timed out: its process outlived its 60s budget and was killed` — the shared cluster + node group + add-on prefix never settles inside a client session, so the served Kubernetes API is never asked for the kube-system Deployment and no configurationValues effect, add-on ACTIVE status or deletion is read back.
Why: a client that sizes a managed add-on the documented way (configurationValues on CreateAddon/UpdateAddon — how CoreDNS, metrics-server and the VPC CNI are configured) gets an API that takes the value and a cluster in which it demonstrably has no effect, and no observable point at which the add-on is applied.
Fix: the EKS add-on handlers (CreateAddon/UpdateAddon/DeleteAddon) and the served cluster's Kubernetes state — configurationValues must be rendered into the kube-system Deployment the served API exposes — plus the cluster/nodegroup/add-on state machines whose activation latency consumes the caller's whole session.
Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

Note on existing issues: open issues 20261220T144821Z-eks-5-causes-the-add-on-configurationvalues-workload.md, 20261221T062559Z-eks-2-causes-an-add-on-s-configurationvalues.md and 20261221T123150Z-eks-2-causes-an-add-on-s-configurationvalues-19c3fb.md describe the same flow, but the replay report marks this check neither ALREADY FILED nor OWNED by any of them, so it is filed here and they are named for the fixer.

## Evidence
Expected (AWS): on an ACTIVE cluster with a Ready node, CreateAddon(addonName="metrics-server", configurationValues={"replicaCount":N}) reaches DescribeAddon status ACTIVE and the kube-system Deployment metrics-server reports spec.replicas == N with N Running/Ready pods; UpdateAddon with a different replicaCount moves spec.replicas; DeleteAddon removes the Deployment.

Actual (emulator): no response is ever compared — the replay reports for eks.addon-configuration-values-reach-the-in-cluster-workload:
  `Error: the check timed out: its process outlived its 60s budget and was killed`
No add-on status, no kube-system Deployment read and no deletion is observed.

## Steps to Reproduce
1. Build and boot the emulator and replay the behavioral suite.
2. Replay eks.addon-configuration-values-reach-the-in-cluster-workload.
3. By hand: bring up an EKS cluster plus a managed node group and wait for both to settle; build a kubeconfig from DescribeCluster.
4. CreateAddon(addonName="metrics-server", configurationValues with a replicaCount), poll DescribeAddon to ACTIVE, then GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server through the cluster endpoint and compare spec.replicas to the configured replicaCount.
5. UpdateAddon with a different replicaCount and re-read spec.replicas; then DeleteAddon and confirm the Deployment is gone.
