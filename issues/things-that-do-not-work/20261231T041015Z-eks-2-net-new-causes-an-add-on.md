Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops|run#28|Timeout|hpa = _get_hpa(env, ns, dep)
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: fd3d67240ef5f4da2458fb1826b6a8bf321f3702

# eks: 2 net-new causes — an add-on's configurationValues never reach the in-cluster workload, and a HorizontalPodAutoscaler never scales out under CPU load or back in

> _Note: this issue was identified against the code base at commit `fd3d67240ef5f4da2458fb1826b6a8bf321f3702`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Two served-cluster (data-plane) root causes in the eks service. Both failing checks were killed at the replay harness's 60 s budget: every poll loop they run is bounded (the add-on flow waits 600 s for the add-on to leave CREATING and for the Deployment to converge; the HPA flow waits 480 s for scale-out and 600 s for scale-in), so a kill means a condition the emulator never satisfied, not a runner defect. kubectl/aws are present in the runner — a missing binary or an unreachable API server fails fast through the check's own `DATAPLANE_UNIMPLEMENTED` assertion rather than hanging.

Several open eks issues describe this family in their titles but do NOT carry these two replay keys (the suite reports both checks as unowned): 20261230T222750Z-eks-3-net-new-causes-in-cluster-effects.md (owns only the pod-IP check), 20261229T232703Z-eks-2-causes-an-add-on-s-configurationvalues--r2.md, 20261230T233652Z-eks-an-add-on-s-configurationvalues-never-reach-1b6470.md, 20261220T035535Z-eks-3-causes-the-add-on-configurationvalues-flow.md. This issue is filed to carry the two keys named below; closing it requires re-replaying exactly those two checks.

Cause 1 of 2: CreateAddon/UpdateAddon/DeleteAddon(preserve=false) do not reconcile the add-on's configurationValues into the cluster's Kubernetes objects, and the add-on's lifecycle state never settles. Failing check: eks.addon-configuration-values-reach-the-in-cluster-workload.
AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model) models CreateAddon.configurationValues: String and UpdateAddon.configurationValues: String, with resolveConflicts: ResolveConflicts, and both return an Addon/Update whose status is observable through DescribeAddon (CreateAddon POST /clusters/{clusterName}/addons, UpdateAddon POST /clusters/{clusterName}/addons/{addonName}/update, DescribeAddon GET /clusters/{clusterName}/addons/{addonName}). On real AWS the add-on controller applies those values to the add-on's workload: installing metrics-server with configurationValues {"<replicas property from DescribeAddonConfiguration's configurationSchema>": N} leaves the add-on ACTIVE and the kube-system/metrics-server Deployment with spec.replicas == N and status.readyReplicas == N; an UpdateAddon that changes the same property moves the Deployment's spec.replicas to the new value (the controller reconciles continuously, it does not write once); DeleteAddon(preserve=false) removes the Deployment from the cluster so GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server is 404, after which UpdateAddon on the deleted add-on is refused ResourceNotFoundException (404). Recorded behavior shows all of that completing.
Emulator: none of those observable conditions is ever reached inside the session — the check is killed while polling, so the add-on never leaves its creating/updating state within a bounded wait and/or the kube-system/metrics-server Deployment never appears, never moves its spec.replicas on UpdateAddon, and is never removed by DeleteAddon(preserve=false).
Why: a client that installs an EKS managed add-on with configurationValues and then waits for the add-on to become ACTIVE and for its Deployment to report the requested replica count hangs forever; the tuning it asked for silently has no effect in the cluster, and an add-on it deleted leaves its workload behind.
Fix: the EKS add-on handlers (CreateAddon/UpdateAddon/DeleteAddon) and the add-on state/reconciler that projects an add-on record onto the served cluster's Kubernetes objects.

Cause 2 of 2: a HorizontalPodAutoscaler in the served cluster never scales a Deployment out under CPU load, nor back in when the load stops. Failing check: eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops.
AWS: recorded behavior only (this is Kubernetes behavior inside an EKS cluster, not a modeled EKS API shape; the EKS side is CreateAddon of metrics-server, whose Smithy signature is cited above). With the metrics-server add-on ACTIVE, a Deployment whose container requests 50m and is limited to 200m CPU and an HPA with averageUtilization target 60, minReplicas 1, maxReplicas 4: starting the burn loop (kubectl exec touch /tmp/burn) drives measured utilization far above the target and the autoscaler grows the Deployment above minReplicas within the scale-out window; stopping it (kubectl exec rm /tmp/burn) lets utilization fall and the autoscaler returns the Deployment to minReplicas within the stabilization window.
Emulator: neither direction is ever observed — the check is killed while polling, so the replica count never leaves minReplicas under load (no metrics pipeline/HPA controller is reconciling) or never returns.
Why: any client that relies on EKS autoscaling — a workload sized by an HPA, a load test, or a controller that reads an HPA's current/desired replicas — sees a cluster that never reacts to CPU, so capacity assertions and scaling-driven flows never terminate.
Fix: the served cluster's Kubernetes data plane — the metrics source (metrics.k8s.io served from the metrics-server add-on) and the HorizontalPodAutoscaler controller that reconciles a Deployment's replica count from it.

Traces: eks.addon-configuration-values-reach-the-in-cluster-workload (cause 1), eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops (cause 2).

## Evidence
From the behavioral suite report, service heading `### eks`:

[mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
  Error: the check timed out: its process outlived its 60s budget and was killed
  The check's own bounded waits (all far below what it was given on AWS): _ADDON_TIMEOUT_S = 600 for `addon metrics-server to leave CREATING`, then for `the kube-system/metrics-server Deployment to report <chosen> readyReplicas, the value configurationValues named for the schema's own <prop> property`, then for `the Deployment's spec.replicas to MOVE from <chosen> to <default_replicas> because UpdateAddon changed configurationValues`, then for `DeleteAddon(preserve=false) to remove the kube-system/metrics-server Deployment from the cluster, not merely the addon record from the control plane` (expects GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server -> 404), then UpdateAddon on the deleted add-on must be refused `ResourceNotFoundException`.
  Expected: add-on ACTIVE; Deployment spec.replicas == status.readyReplicas == the requested value; spec.replicas moves after UpdateAddon; Deployment gone (404) after DeleteAddon(preserve=false); UpdateAddon afterwards -> ResourceNotFoundException (404).
  Actual: no verdict — the process is killed while still polling, so none of those states is ever observed.

[mismatch] eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops
  Error: Check timed out after 60.0s
  Fixture: metrics-server add-on ACTIVE on the shared cluster, Deployment with cpu request 50m / limit 200m, HPA target averageUtilization 60, minReplicas 1, maxReplicas 4; load toggled from outside the container via `kubectl exec` on the marker file /tmp/burn; bounded waits _SCALE_OUT_TIMEOUT_S = 480 and _SCALE_IN_TIMEOUT_S = 600.
  Expected: replicas grow above minReplicas while the marker exists, and return to minReplicas after it is removed.
  Actual: no verdict — the process is killed while still polling; neither direction is observed. kubectl failures would instead surface immediately as `DATAPLANE_UNIMPLEMENTED: command failed ...`, so this is a non-converging target, not a missing runner tool.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point an AWS SDK/CLI plus kubectl at it.
2. Cause 1: create (or adopt) an EKS cluster with a node group presenting >= 2 Ready nodes. Call DescribeAddonVersions(addonName="metrics-server", kubernetesVersion=<cluster version>) and DescribeAddonConfiguration to get the configurationSchema's replica property and its default. Call CreateAddon(clusterName=<cluster>, addonName="metrics-server", addonVersion=<compatible version>, configurationValues=json({<prop>: N}) with N != the schema default, resolveConflicts="OVERWRITE"). Poll DescribeAddon for status ACTIVE, then GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server through the cluster's Kubernetes API and check spec.replicas == N and status.readyReplicas == N. Then UpdateAddon with configurationValues=json({<prop>: <schema default>}) and poll the Deployment for spec.replicas == <schema default>. Then DeleteAddon(preserve=false) and poll the same Deployment for 404, and finally UpdateAddon on the deleted add-on expecting ResourceNotFoundException. Observe that the polls never satisfy.
3. Cause 2: on the same cluster with metrics-server ACTIVE, kubectl apply a Deployment (1 replica, container cpu request 50m / limit 200m, command a loop that burns CPU only while /tmp/burn exists) and a HorizontalPodAutoscaler targeting it with averageUtilization 60, minReplicas 1, maxReplicas 4. `kubectl exec <pod> -- touch /tmp/burn` and poll `kubectl get deployment -o json` for replicas > 1; then `kubectl exec <pod> -- rm /tmp/burn` and poll for a return to 1. Observe neither transition ever happens.
4. Re-replay the two checks named in trace_ids to confirm a fix.
