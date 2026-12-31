Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 17e52263d2cd977a1ef396718a8ec776320a3040

# eks: an add-on's configurationValues never reach the in-cluster workload — the CreateAddon→DescribeAddon→UpdateAddon→DeleteAddon data-plane flow reaches no verdict inside a client session

> _Note: this issue was identified against the code base at commit `17e52263d2cd977a1ef396718a8ec776320a3040`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
One net-new root cause in the `eks` emulator, grounded in the only failing behavioral check in this run's report that no open issue carries the replay key for. The check is listed under the suite heading `### eks` and is marked neither ALREADY FILED nor OWNED by.

Note on a related open issue: 20261229T232703Z-eks-2-causes-an-add-on-s-configurationvalues--r2.md describes this same surface as its 'Cause 1 of 2', but its `Issue-Key` is bound to the OTHER check it bundles (eks.hpa-min-replicas-above-max-replicas-rejected), so the replay key for this check is not carried by it and the report does not treat it as owned. A fixer should close the two together; this issue exists so the add-on data-plane cause is gated on its own replay key rather than on the HPA one. Other open issues naming the add-on surface without this check's key: 20261229T170903Z-eks-2-net-new-causes-the-add-on-10d2f7.md, 20261226T140521Z-eks-an-add-on-s-configurationvalues-never-reach-db61fa.md, 20261220T035535Z-eks-3-causes-the-add-on-configurationvalues-flow.md.

Cause 1 of 1: the managed add-on lifecycle does not drive the cluster's served Kubernetes data plane, and the flow never produces an observable result inside a client session.
Failing check id: eks.addon-configuration-values-reach-the-in-cluster-workload

AWS: Smithy (com-amazonaws-eks-awswesleyfrontend) — CreateAddon `POST /clusters/{clusterName}/addons` accepts `addonName` (required), `addonVersion`, `resolveConflicts` (enum ResolveConflicts) and `configurationValues: String`, returning `addon: Addon`; UpdateAddon `POST /clusters/{clusterName}/addons/{addonName}/update` accepts the same `configurationValues` plus `resolveConflicts` and returns `update: Update`; DeleteAddon `DELETE /clusters/{clusterName}/addons/{addonName}` with `preserve` (httpQuery, boolean, default false) returns `addon`; DescribeAddon `GET /clusters/{clusterName}/addons/{addonName}` returns `addon` with its `status`. All four model ResourceNotFoundException at HTTP 404. On AWS the add-on controller applies the JSON in `configurationValues` against the schema DescribeAddonConfiguration publishes for that addonVersion, so the replica property in that schema becomes `spec.replicas` of the kube-system/metrics-server Deployment and converges to that many `status.readyReplicas`; the add-on leaves CREATING for ACTIVE; a later UpdateAddon with a different value RECONCILES the live Deployment (it is not a one-shot write); DeleteAddon(preserve=false) removes the Deployment from the cluster so a subsequent `GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server` answers 404; and a mutation on the deleted add-on is refused with error code `ResourceNotFoundException` at HTTP 404. Recorded behavior shows this whole sequence completing within a client session.

Emulator: the check is killed at its replay budget — "the check timed out: its process outlived its 60s budget and was killed" — with no assertion ever graded. The session never gets past the cluster/node-group fixture prefix and the first served Kubernetes read, so neither the add-on reconciliation, nor the Deployment it must write, nor the post-delete 404, nor the ResourceNotFoundException refusal on the dead add-on is ever observable.

Why: a client that installs a managed add-on with `configurationValues`, waits for ACTIVE and then reads back the resulting Kubernetes object gets no workload at all; nothing it configures takes effect and nothing it deletes is cleaned out of the cluster. Because the call hangs rather than answering, a client cannot distinguish a refusal from a stall, and tooling that drives an add-on and then verifies the in-cluster object (Helm/CDK/eksctl-style) blocks indefinitely instead of converging.

Fix: the add-on handlers (CreateAddon, UpdateAddon, DeleteAddon, DescribeAddon) and the state backing them must drive the served Kubernetes data plane — CreateAddon must materialise the add-on's Deployment from `configurationValues` and settle `status` CREATING→ACTIVE promptly, UpdateAddon must reconcile the existing object rather than write it once, and DeleteAddon(preserve=false) must remove the object and make later mutations fail with `ResourceNotFoundException` (404). The cluster and node-group fixture prefix these calls depend on must also settle fast enough to be reached inside a client session.

Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Suite report, service heading `### eks` (overall 394/459 = 85.8%; eks 333/360 = 92%):

[mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS, per the Smithy model and recorded behavior):
  - CreateAddon(clusterName=<cluster>, addonName=metrics-server, addonVersion=<version>, configurationValues={"<replica property from DescribeAddonConfiguration's schema>": N}, resolveConflicts=OVERWRITE) → 200 with `addon`.
  - DescribeAddon polls to `status` = ACTIVE (leaving CREATING).
  - GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server → 200 with spec.replicas == N and status.readyReplicas == N.
  - UpdateAddon(configurationValues={"<same property>": <schema default>}) → 200 with `update`, and the LIVE Deployment's spec.replicas moves to the new value (reconciliation, not a one-shot write).
  - DeleteAddon(preserve=false) → 200; the add-on then reads as gone, and GET of the Deployment answers HTTP 404.
  - UpdateAddon on the deleted add-on → refused, error code `ResourceNotFoundException`, HTTP 404. (Fixed text: the error code and status are the requirement; the cluster name, add-on name, version and replica count are values taken from the request and the emulator's state, not literals from one run.)

Actual (emulator):
  - No assertion graded at all. The process is killed at the 60 s replay budget, so none of CreateAddon / DescribeAddon / UpdateAddon / DeleteAddon, nor the in-cluster Deployment read, nor the ResourceNotFoundException refusal, produce an observable result. The check does not report a wrong status or a wrong error code — it reports that the emulator never answers the flow within a client session.

This check is listed under `### eks` and is marked neither ALREADY FILED nor OWNED by in this run's report; the only open issue describing this surface (20261229T232703Z-eks-2-causes-an-add-on-s-configurationvalues--r2.md) binds its Issue-Key to eks.hpa-min-replicas-above-max-replicas-rejected instead.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a client session at it (region and credentials from the harness).
2. Adopt-or-create the shared EKS fixture: cluster `sim2real-ga-eks-shr` with managed node group `shared-ng` (2+ Ready nodes), cluster role with AmazonEKSClusterPolicy and node role with AmazonEKSWorkerNodePolicy / AmazonEKS_CNI_Policy / AmazonEC2ContainerRegistryReadOnly, on subnets in availability zones that offer t3.medium.
3. DescribeAddonVersions(addonName=metrics-server, kubernetesVersion=<cluster version>) and DescribeAddonConfiguration for the chosen version to obtain the schema's replica property.
4. CreateAddon(clusterName=<cluster>, addonName=metrics-server, addonVersion=<chosen>, configurationValues={"<replica property>": N}, resolveConflicts=OVERWRITE); poll DescribeAddon until it leaves CREATING.
5. Through the cluster endpoint, GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server and assert spec.replicas == N and status.readyReplicas == N.
6. UpdateAddon with the schema default for that property and re-read the Deployment, asserting spec.replicas MOVED off N.
7. DeleteAddon(clusterName=<cluster>, addonName=metrics-server, preserve=false); re-read the Deployment (expect HTTP 404) and re-issue UpdateAddon on the deleted add-on (expect error code ResourceNotFoundException, HTTP 404).
8. Observe that the session never reaches any of these results and the check is killed at its 60 s budget with no verdict.
9. Re-replay the check id in `trace_ids` to confirm a fix.
