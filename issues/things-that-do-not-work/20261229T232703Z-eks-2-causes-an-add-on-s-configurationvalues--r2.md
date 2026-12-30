Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload eks.hpa-min-replicas-above-max-replicas-rejected
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.hpa-min-replicas-above-max-replicas-rejected|_wait_for#19|Timeout|val = fn()
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 98a3cbe4ea06a8a144830fbe9f42b794cff55436

# eks: 2 causes — an add-on's configurationValues never reach the in-cluster workload, and the HorizontalPodAutoscaler bounds-validation flow reaches no verdict (both killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `98a3cbe4ea06a8a144830fbe9f42b794cff55436`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Two net-new root causes in the `eks` emulator, both grounded in failing behavioral checks that were killed at their 60 s replay budget with no verdict. Both flows begin by adopting-or-creating the shared cluster + managed node group fixture and then talking to the cluster's served Kubernetes API; neither ever gets far enough to grade an assertion, so the emulator answers nothing at all for these two surfaces. Related open issues describe the same surfaces but do NOT carry these checks' replay keys and therefore do not cover them: 20261229T170903Z-eks-2-net-new-causes-the-add-on-10d2f7.md, 20261228T050623Z-eks-4-net-new-causes-the-published-oidc.md, 20261227T033547Z-eks-2-causes-a-cluster-created-with-accessconfig.md, 20261226T140521Z-eks-an-add-on-s-configurationvalues-never-reach-db61fa.md and 20261220T035535Z-eks-3-causes-the-add-on-configurationvalues-flow.md; this issue names them so a fixer can close the family together.

Cause 1 of 2: CreateAddon/UpdateAddon/DeleteAddon `configurationValues` never reach the in-cluster workload — the whole add-on data-plane flow reaches no verdict.
Failing check id: eks.addon-configuration-values-reach-the-in-cluster-workload
AWS: Smithy (com-amazonaws-eks-awswesleyfrontend) — CreateAddon POST /clusters/{clusterName}/addons takes `configurationValues: String`; UpdateAddon POST /clusters/{clusterName}/addons/{addonName}/update takes the same member plus `resolveConflicts`; DeleteAddon DELETE /clusters/{clusterName}/addons/{addonName}?preserve=<bool>; DescribeAddon GET .../addons/{addonName} returns `addon` with `status`, and ResourceNotFoundException (404) once the add-on is gone. On AWS, the add-on controller applies the JSON given in `configurationValues` against the schema DescribeAddonConfiguration publishes for that addonVersion, so a replica-count property becomes the kube-system/metrics-server Deployment's `spec.replicas` and converges to that many readyReplicas; the add-on leaves CREATING for ACTIVE; an UpdateAddon with a different value RECONCILES the live Deployment to the new value (not a one-shot write); DeleteAddon(preserve=false) removes the Deployment from the cluster (a subsequent GET of /apis/apps/v1/namespaces/kube-system/deployments/metrics-server returns 404) and a later UpdateAddon on the deleted add-on is refused with ResourceNotFoundException (404). Recorded behavior shows this full sequence completing.
Emulator: the check is killed at its 60 s budget — "the check timed out: its process outlived its 60s budget and was killed" — with no assertion ever graded. The flow never gets past the cluster/node-group fixture and the first served Kubernetes read, so the emulator demonstrably serves neither the add-on reconciliation nor the Deployment it is supposed to write; the whole CreateAddon → DescribeAddon → in-cluster read → UpdateAddon → DeleteAddon path is unobservable.
Why: a client that installs a managed add-on with configurationValues, waits for ACTIVE and then reads the resulting Kubernetes object gets no workload at all; nothing it configures takes effect, and nothing it deletes is cleaned out of the cluster. Any tooling (Helm/CDK/eksctl-style) that drives an add-on and then verifies the in-cluster object hangs indefinitely instead of converging.
Fix: the add-on handlers (CreateAddon/UpdateAddon/DeleteAddon/DescribeAddon) and the state that backs them must drive the served Kubernetes data plane: CreateAddon must materialise the add-on's Deployment from configurationValues and settle status CREATING→ACTIVE promptly, UpdateAddon must reconcile the existing object, and DeleteAddon(preserve=false) must remove it and make later mutations ResourceNotFoundException. The cluster/node-group fixture prefix must also settle fast enough that a client session reaches these calls.
Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

Cause 2 of 2: the HorizontalPodAutoscaler bounds validation (minReplicas > maxReplicas) reaches no verdict — the served Kubernetes API never answers the apply.
Failing check id: eks.hpa-min-replicas-above-max-replicas-rejected
AWS: recorded behavior only (this is the cluster's Kubernetes API, not a modelled EKS operation). On a real EKS cluster the API server REJECTS an autoscaling/v2 HorizontalPodAutoscaler whose spec.minReplicas exceeds spec.maxReplicas: `kubectl apply` exits non-zero and stderr reads as a Kubernetes validation failure — it contains "is invalid" and names `spec.maxReplicas` as the invalid field (fixed text: `HorizontalPodAutoscaler "<name>" is invalid: spec.maxReplicas: Invalid value: <maxReplicas>: must be greater than or equal to minReplicas`; the variable parts are the object's name taken from the request manifest and the maxReplicas value from the request, never literals from one run). Nothing is stored: a following GET of that name fails with "not found". The corrected manifest is accepted and a live HPA controller writes `status.currentReplicas` back equal to the target's running replica count, with minReplicas <= maxReplicas preserved.
Emulator: "Check timed out after 60.0s" — the check is killed with no verdict. Neither the rejection, its wording, the absence of the rejected object, nor the positive control's controller-written status is ever observed; the served data plane does not answer the apply/get within a client session.
Why: a client that relies on the API server to refuse an inverted replica range gets no answer at all — it cannot tell a refusal from a hang, and an autoscaler object with no reachable replica range may silently exist. A client that creates a valid HPA never sees a controller adopt it (no status.currentReplicas), so scaling never happens.
Fix: the served Kubernetes API of an EKS cluster — its autoscaling/v2 HorizontalPodAutoscaler admission/validation path and the HPA controller that writes status — plus the cluster/node-group fixture prefix that must settle inside a client session for these calls to be reached.
Traces: eks.hpa-min-replicas-above-max-replicas-rejected.

## Evidence
Suite report, service heading `### eks` (394/459 overall, eks 333/360):

[mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (AWS): CreateAddon(configurationValues={"<replicaProperty>": N}) → DescribeAddon status ACTIVE → GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server shows spec.replicas == N and status.readyReplicas == N → UpdateAddon(configurationValues={"<replicaProperty>": <schema default>}) moves spec.replicas → DeleteAddon(preserve=false) leaves the Deployment GET at 404 and a later UpdateAddon refused ResourceNotFoundException (404).
  Actual (emulator): no assertion graded; the process is killed at 60 s, so none of CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon or the in-cluster Deployment read ever produce an observable result.

[mismatch] eks.hpa-min-replicas-above-max-replicas-rejected
  Error: Check timed out after 60.0s
  Expected (AWS): `kubectl apply` of an HPA with minReplicas=4 > maxReplicas=1 exits non-zero with stderr containing "is invalid" and naming `spec.maxReplicas`; GET of that HPA name then reports "not found"; the corrected HPA is accepted and the controller writes status.currentReplicas equal to the target's replica count.
  Actual (emulator): no assertion graded; the check is killed at its 60 s budget, so neither the rejection nor the positive control is ever observed.

Both checks are listed under `### eks` and neither is marked ALREADY FILED nor OWNED by any open issue in this run's report.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a client session at it (region/credentials from the harness).
2. Cause 1: adopt-or-create the shared EKS cluster fixture (cluster `sim2real-ga-eks-shr` with managed node group `shared-ng`, 2+ Ready nodes), then: DescribeAddonVersions(addonName=metrics-server, kubernetesVersion=<cluster version>) → DescribeAddonConfiguration for the chosen version → CreateAddon(clusterName=<cluster>, addonName=metrics-server, addonVersion=<chosen>, configurationValues={"<replica property from the schema>": N}, resolveConflicts=OVERWRITE) → poll DescribeAddon until it leaves CREATING → GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server through the cluster endpoint → UpdateAddon with the schema default → re-read the Deployment → DeleteAddon(preserve=false) → re-read the Deployment and re-issue UpdateAddon. Observe that the session never reaches a result inside its budget.
3. Cause 2: against the same shared cluster, `kubectl apply` a Deployment with a 50m CPU request, then apply an autoscaling/v2 HorizontalPodAutoscaler with minReplicas=4 and maxReplicas=1 targeting it. Observe that no rejection is returned; then `kubectl get horizontalpodautoscalers.v2.autoscaling/<name>` and apply the corrected HPA (minReplicas=1, maxReplicas=4) and observe that no controller-written status.currentReplicas appears. The check is killed at 60 s.
4. Replay the two check ids in `trace_ids` to confirm a fix.
