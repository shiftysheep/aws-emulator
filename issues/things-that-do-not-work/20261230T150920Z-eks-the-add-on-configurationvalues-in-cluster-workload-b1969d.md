Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: f6fe29250242dfd9fce32873300f4d713820e8d5

# eks: the add-on configurationValues -> in-cluster workload flow still reaches no verdict — CreateAddon/UpdateAddon/DeleteAddon never settle inside the budget

> _Note: this issue was identified against the code base at commit `f6fe29250242dfd9fce32873300f4d713820e8d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Cause 1 of 1: the metrics-server add-on data-plane flow produces no observable outcome — the check's process outlives its 60s budget and is killed, so none of CreateAddon reaching ACTIVE, the kube-system/metrics-server Deployment being written with the spec.replicas that configurationValues named, UpdateAddon moving that Deployment to the schema default, DeleteAddon(preserve=false) removing it, or UpdateAddon on the deleted add-on answering ResourceNotFoundException is ever graded. Failing check: eks.addon-configuration-values-reach-the-in-cluster-workload.

NOTE: this cause is adjacent to a family of already-open issues that name the same flow — 20261218T015133Z-eks-2-net-new-causes-the-add-on.md, 20261220T035535Z-eks-3-causes-the-add-on-configurationvalues-flow.md, 20261221T123150Z-eks-2-causes-an-add-on-s-configurationvalues-19c3fb.md, 20261226T073425Z / 20261226T140521Z, 20261227T033547Z, 20261228T050623Z, 20261229T083346Z, 20261229T170903Z-eks-2-net-new-causes-the-add-on-10d2f7.md, 20261229T232703Z and 20261230T050818Z / 20261230T111537Z. The replay report does not mark this check as owned by any of them (no open issue carries its replay key), so it is filed here and those issues are named rather than assumed to cover it; whoever fixes this should reconcile it with them.

AWS: Smithy (com.amazonaws.eks): CreateAddon takes clusterName, addonName, addonVersion, configurationValues and resolveConflicts; DescribeAddonConfiguration publishes the add-on version's JSON schema, whose property (for metrics-server, the replica count) configurationValues sets; Addon.status is an AddonStatus enum documented as a transient that settles on ACTIVE (or CREATE_FAILED/DEGRADED). UpdateAddon re-applies configurationValues to the running workload, and DeleteAddon with preserve=false is documented to remove the add-on's Kubernetes objects from the cluster, not merely the control-plane record; an operation naming a deleted add-on is refused with ResourceNotFoundException (404). AWS therefore both reaches those statuses and reconciles the in-cluster Deployment to match. Recorded behavior only for the per-phase durations.

Emulator: the check is killed with `the check timed out: its process outlived its 60s budget and was killed` — every phase is ungraded. The flow's only waits are polls on DescribeAddon's status (15s interval) and on GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server through the served cluster API (10s interval), so a kill at 60s means at least one of those two reads never changed: the add-on is still in CREATING/UPDATING/DELETING, or the Deployment the add-on controller must write never appears (or never moves its spec.replicas when configurationValues changes, or never disappears on DeleteAddon(preserve=false)).

Why: a client that installs an add-on with configurationValues and waits for it has nothing to wait on — DescribeAddon never reports a terminal status and the workload never shows up in the cluster — so the installation can neither be confirmed nor declared failed, and every assertion this flow would make about the control plane actually reaching the data plane is invisible rather than reported. Operators and GitOps tooling that gate on 'addon ACTIVE then Deployment ready' hang indefinitely.

Fix: the EKS add-on reconciler — the CreateAddon/UpdateAddon/DeleteAddon handlers and the state they drive — must advance status out of CREATING/UPDATING/DELETING to a terminal value, and must write, update and remove the add-on's Kubernetes objects in the cluster's served data plane so that spec.replicas tracks the configurationValues property named by the version's own schema and DeleteAddon(preserve=false) removes the Deployment.

Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Expected (AWS): CreateAddon(clusterName=<shared>, addonName=metrics-server, addonVersion=<default>, configurationValues={"<schema replica property>": N}, resolveConflicts=OVERWRITE) leaves CREATING for ACTIVE; GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server then returns 200 with spec.replicas == N and status.readyReplicas == N; UpdateAddon with the schema's own default moves spec.replicas to that default; DeleteAddon(preserve=false) drives the add-on to gone (DescribeAddon -> ResourceNotFoundException) AND makes the Deployment GET return 404; UpdateAddon on the deleted add-on is refused with error code ResourceNotFoundException (404).

Actual (emulator):

  [mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
  Error: the check timed out: its process outlived its 60s budget and was killed

No add-on status and no Deployment body were ever observed, so the flow is ungraded end to end. The only blocking reads in the check are the DescribeAddon status poll (15s interval, 600s internal budget) and the kube-system/metrics-server Deployment GET (10s interval), which places the stall in the add-on status transition and/or in the add-on controller never writing the Deployment into the served cluster API.

## Steps to Reproduce
1. Against the shared cluster fixture (ACTIVE, with at least 2 Ready nodes), confirm metrics-server is not installed: DescribeAddon -> ResourceNotFoundException, and GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server -> 404.
2. DescribeAddonVersions / DescribeAddonConfiguration for metrics-server to read the default version and its configuration JSON schema's replica property and default.
3. eks.CreateAddon(clusterName=<shared>, addonName="metrics-server", addonVersion=<default>, configurationValues=json({<replica property>: N}) with N != the schema default, resolveConflicts="OVERWRITE", tags={...}).
4. Poll eks.DescribeAddon until status is one of ACTIVE/CREATE_FAILED/DEGRADED -> AWS reaches ACTIVE; the emulator never leaves its in-progress status and the run is killed at the 60s cap.
5. GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server through the cluster endpoint -> expect 200 with spec.replicas == N and status.readyReplicas == N.
6. eks.UpdateAddon(configurationValues=json({<replica property>: <schema default>}), resolveConflicts="OVERWRITE"); poll to ACTIVE and re-GET the Deployment -> expect spec.replicas to have MOVED to the schema default.
7. eks.DeleteAddon(preserve=false); poll until DescribeAddon reports the add-on gone and the Deployment GET returns 404; then eks.UpdateAddon on the deleted add-on -> expect error code ResourceNotFoundException.
