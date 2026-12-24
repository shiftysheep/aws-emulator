Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 8d7c19d79747f7a8673131ab108f37a02984d986

# eks: an add-on's configurationValues never reach an in-cluster workload — the CreateAddon/UpdateAddon/DeleteAddon flow reaches no verdict at all (killed mid-poll)

> _Note: this issue was identified against the code base at commit `8d7c19d79747f7a8673131ab108f37a02984d986`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
ONE net-new root cause in the eks crate (services/service-com-amazonaws-eks-awswesleyfrontend) and the Kubernetes data plane it serves, grounded in the only failing eks check this run that the report marks neither "ALREADY FILED" nor "OWNED by" — the other 35 eks failures each carry an owning open issue and were skipped.

Cause 1 of 1: an EKS add-on's configurationValues never produce an observable workload in the served cluster, and the flow now answers nothing at all — the client is cut off mid-poll with nothing graded.
Failing check: eks.addon-configuration-values-reach-the-in-cluster-workload.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateAddon is POST /clusters/{clusterName}/addons, success code 200, output member `addon`, input carrying addonName (required), addonVersion, configurationValues and resolveConflicts; errors ClientException/InvalidParameterException/InvalidRequestException 400, ResourceInUseException 409, ResourceNotFoundException 404, ServerException 500. DescribeAddon is GET /clusters/{clusterName}/addons/{addonName} -> 200 with `addon` (ResourceNotFoundException 404 when absent). UpdateAddon is POST /clusters/{clusterName}/addons/{addonName}/update -> 200 with `update`. DeleteAddon is DELETE /clusters/{clusterName}/addons/{addonName} with the `preserve` httpQuery (default false) -> 200 with `addon`. The model does not describe the in-cluster effect, so for that: recorded behavior only — on a real cluster an ACTIVE add-on IS a workload: the replica property named by the add-on version's own configurationSchema (DescribeAddonConfiguration) becomes spec.replicas of the kube-system Deployment metrics-server and converges to that many readyReplicas; UpdateAddon with new configurationValues MOVES spec.replicas; DeleteAddon(preserve=false) removes the Deployment, after which GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server answers 404 and UpdateAddon on the dead add-on answers ResourceNotFoundException. The replica number is derived per run from the schema default and the cluster's Ready node count — the requirement is that the configured value IS the Deployment's spec.replicas, not any particular number.
Emulator: no verdict of any kind. The replay detail is "the check timed out: its process outlived its 60s budget and was killed" — the client is killed while polling the control plane for the add-on to leave CREATING and/or the served cluster for the kube-system metrics-server Deployment, so neither an ACTIVE add-on status, nor a spec.replicas value, nor a readyReplicas count, nor the removal-on-delete, nor the ResourceNotFoundException on the deleted add-on is ever observed. (The 60s is this run's harness budget, a per-run value; the check's own budgets are far larger — 1500s cluster, 900s node group, 600s add-on — and every poll loop probes BEFORE sleeping, so a served, settled state would be seen on the first probe.)
Why:      a client cannot verify that an add-on's configuration has any effect, which is the only reason to set configurationValues at all: the control-plane record and the cluster disagree with no way to tell. Because the flow hangs instead of answering, the caller's own timeout/retry logic never fires — nothing distinguishes "the add-on installed nothing" from "the service is unreachable".
Fix:      the add-on install/update seam between the eks control-plane add-on slice and the served cluster Kubernetes API — materialise the add-on's kube-system workload from the installed addonVersion, apply configurationValues (the schema's replica property) to its spec.replicas, converge that many readyReplicas, move it on UpdateAddon and remove it on DeleteAddon(preserve=false) — plus the add-on status progression itself, so CreateAddon reaches ACTIVE promptly for a polling client, and the shared fixture path it rests on (cluster ACTIVE, node group ACTIVE with >=2 Ready nodes). Any resource or subresource that is not served must ANSWER (404), never hang.
Relation to what is already filed: 20261218T015133Z-eks-2-net-new-causes-the-add-on.md and 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md both name this check in their Issue-Trace-Ids, but neither carries a replay key that joins this failure, so the report marks it neither ALREADY FILED nor OWNED; it is re-filed here so the cause is not lost. This is not a REOPENS — no call is refused, nothing is answered at all.
Traces:   eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Suite simparity-behavioral-aws-v1: 362/441 passed (82.1%). Service eks 323/359 (90%) with 36 failures, of which this is the only one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (Smithy + recorded behavior):
  - Before install: DescribeAddon(clusterName, addonName="metrics-server") -> 404 ResourceNotFoundException, and GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server -> 404.
  - CreateAddon(addonName="metrics-server", addonVersion=<a version DescribeAddonVersions declares compatible with the cluster version>, configurationValues=json({<replica property from DescribeAddonConfiguration's schema>: N}), resolveConflicts="OVERWRITE") -> HTTP 200 with `addon`; DescribeAddon then reaches status "ACTIVE" with no further prompting.
  - GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server -> 200 with spec.replicas == N and status.readyReplicas == N.
  - UpdateAddon(configurationValues=json({<replica property>: M})) -> 200 and the Deployment's spec.replicas MOVES from N to M.
  - DeleteAddon(preserve=false) -> 200; DescribeAddon becomes not-found and the Deployment GET answers 404; a subsequent UpdateAddon answers ResourceNotFoundException.

Actual (emulator):
  Nothing is answered. The client is killed at its budget while polling, so no add-on status, no Deployment, no spec.replicas, no readyReplicas and no post-delete refusal is ever read.

N and M are derived per run from the add-on schema's own default and the cluster's Ready node count, and the cluster/node-group names and the "60s" budget are per-run values — none of them is part of the requirement; the requirement is that each operation answers and each state settles without further prompting.

## Steps to Reproduce
Boot the emulator from this checkout and point a boto3 eks client — and the served cluster's Kubernetes API — at it.
1. Shared fixture: eks.create_cluster over >=2 subnets in distinct AZs with accessConfig {authenticationMode: API_AND_CONFIG_MAP, bootstrapClusterCreatorAdminPermissions: true}; poll describe_cluster until ACTIVE; eks.create_nodegroup (t3.medium, desiredSize 2) and poll describe_nodegroup until ACTIVE with >=2 nodes reporting condition Ready=True in the served cluster.
2. describe_addon_versions(addonName="metrics-server", kubernetesVersion=<cluster version>) and pick a compatible addonVersion; describe_addon_configuration for its schema and read the replica property and its default.
3. Confirm describe_addon answers ResourceNotFoundException and GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server answers 404.
4. create_addon(..., configurationValues=json({<replica property>: N}), resolveConflicts="OVERWRITE") with N != the schema default and 1 <= N <= Ready nodes; poll describe_addon until ACTIVE; GET the Deployment and expect spec.replicas == N with N readyReplicas.
5. update_addon with a different value and expect spec.replicas to move; delete_addon(preserve=False) and expect the Deployment GET to answer 404 and a further update_addon to answer ResourceNotFoundException.
Against the emulator the client never reaches any of these and is killed at its budget with nothing graded.
Replay: eks.addon-configuration-values-reach-the-in-cluster-workload.
