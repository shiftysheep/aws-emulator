Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: b188f4a1b0954c29a40a760987f25eefe41e28f9

# eks: an add-on's configurationValues never reach the in-cluster workload and DeleteAddon(preserve=false) never removes it — the CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon data-plane flow reaches no verdict

> _Note: this issue was identified against the code base at commit `b188f4a1b0954c29a40a760987f25eefe41e28f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
1 net-new root cause in the EKS add-on data plane, grounded in the only failing behavioral check of this run that no open issue carries the replay key for. Several open issues describe a similar-sounding symptom and none of them carries this check's replay key, so this is filed to give the cause a key of its own; the closest ones are 20261231T130132Z-eks-2-net-new-causes-addon-configurationvalues-never.md, 20261230T233652Z-eks-an-add-on-s-configurationvalues-never-reach-1b6470.md, 20261230T165401Z-eks-the-add-on-configurationvalues-in-cluster-workload-ac5a69.md, 20261230T150920Z-eks-the-add-on-configurationvalues-in-cluster-workload-b1969d.md, 20261230T111537Z-eks-an-add-on-s-configurationvalues-never-reach--r3.md, 20261230T050818Z-eks-the-add-on-configurationvalues-in-cluster-workload.md, 20261226T140521Z-eks-an-add-on-s-configurationvalues-never-reach-db61fa.md and 20261226T073425Z-eks-an-add-on-s-configurationvalues-never-reach-0f8c43.md. A fixer should treat those as the same work and close them together with this one.

Cause 1 of 1: configurationValues passed to CreateAddon/UpdateAddon are never reconciled into the add-on's Kubernetes objects, the add-on's status never follows them, and DeleteAddon(preserve=false) never removes the workload.
AWS: Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateAddon POST /clusters/{clusterName}/addons takes configurationValues: String; UpdateAddon POST /clusters/{clusterName}/addons/{addonName}/update takes the same member and returns an Update; DescribeAddon GET /clusters/{clusterName}/addons/{addonName} returns Addon (status); DeleteAddon DELETE /clusters/{clusterName}/addons/{addonName} takes preserve: Boolean (httpQuery 'preserve', default false); the legal configuration document is the JSON Schema DescribeAddonConfiguration (GET /addons/configuration-schemas) returns in configurationSchema. AWS's behavior: installing metrics-server with configurationValues naming the schema's own replica property writes kube-system/metrics-server into the cluster with spec.replicas equal to the requested value, the add-on leaves CREATING for ACTIVE, and the Deployment reports status.readyReplicas equal to that value; an UpdateAddon that changes configurationValues RECONCILES the existing object so spec.replicas MOVES to the new value and the add-on returns to ACTIVE; DeleteAddon(preserve=false) removes the Deployment from the cluster, so a later GET of /apis/apps/v1/namespaces/kube-system/deployments/metrics-server is 404 and DescribeAddon reports the add-on gone; a subsequent UpdateAddon on the deleted add-on is refused with HTTP 404 and error code ResourceNotFoundException (Smithy: UpdateAddon errors include ResourceNotFoundException, httpError 404), whose message names the add-on and the cluster from the request — the fixed text is the not-found wording for an add-on, the variable parts are the addonName and clusterName the caller sent.
Emulator: the check never reaches any of those states. The suite reports 'the check timed out: its process outlived its 60s budget and was killed'. One of the convergences above — the add-on leaving CREATING for ACTIVE, the Deployment appearing with the requested spec.replicas/readyReplicas, spec.replicas moving after an UpdateAddon that changes configurationValues, the add-on reaching gone after DeleteAddon, or the Deployment reaching 404 — never happens, so every bounded poll in the check runs to the harness budget instead of to a value. The emulator is serving: 329/360 of this run's eks checks pass, including add-on control-plane checks, so this is the in-cluster reconciliation of configurationValues and of DeleteAddon(preserve=false), not a dead endpoint or a missing runner tool.
Why: a client that installs an add-on with configurationValues and then reads the workload — the documented way to confirm a configuration took effect — sees either nothing or chart defaults; an UpdateAddon that changes configuration is accepted but never changes the cluster; DeleteAddon(preserve=false) leaves the workload running while the control-plane record disappears; and anything that waits on DescribeAddon or the Kubernetes object converging hangs instead of failing, so deployment gates and CI never terminate.
Fix: the add-on reconciler behind CreateAddon/UpdateAddon/DeleteAddon — the component that translates configurationValues into the add-on's Kubernetes objects and keeps the Addon status in step with them — together with the state the emulated Kubernetes API serves for kube-system, and the UpdateAddon handler's not-found path for a deleted add-on.
Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Failing check eks.addon-configuration-values-reach-the-in-cluster-workload, verdict mismatch, detail: 'Error: the check timed out: its process outlived its 60s budget and was killed'.

The check's sequence and what each step expects vs. what the emulator does:
1. DescribeAddonVersions('metrics-server') -> pick a version whose compatibilities name the cluster version; DescribeAddonConfiguration(addonName, addonVersion) -> read the replica property and its default out of configurationSchema. Expected: a replica property and default. 
2. Asserts the add-on is not installed and GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server is 404 (pre-state).
3. CreateAddon(clusterName, addonName='metrics-server', addonVersion, configurationValues=JSON naming that property with a value N different from the schema default, resolveConflicts='OVERWRITE', tags). Expected: DescribeAddon leaves CREATING and reports status 'ACTIVE' within 600s (poll every 15s). Actual: never observed — the poll is still running when the process is killed.
4. Expected: GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server reports status.readyReplicas == N and spec.replicas == N. Actual: never observed.
5. UpdateAddon(configurationValues=JSON with the schema default, resolveConflicts='OVERWRITE'). Expected: add-on returns to 'ACTIVE' and the Deployment's spec.replicas MOVES from N to the default. Actual: never observed.
6. DeleteAddon(clusterName, addonName, preserve=false). Expected: DescribeAddon reports the add-on gone, and the Deployment GET becomes 404. Actual: never observed.
7. UpdateAddon on the deleted add-on. Expected: refused, HTTP 404, Error.Code 'ResourceNotFoundException' (message naming the addonName and clusterName from the request). Actual: the check is killed before reaching this assertion, so the refusal is unverified.

No recorded response shows a wrong status code or error code here; the divergence is that the cluster-side state AWS converges is never reached, so the check reaches no verdict at all.

## Steps to Reproduce
1. Create an EKS cluster with a managed node group presenting at least two Ready nodes (the check uses a shared fixture cluster with a t3.medium node group).
2. DescribeAddonVersions for addonName='metrics-server' and select an addonVersion whose compatibilities list the cluster's Kubernetes version.
3. DescribeAddonConfiguration(addonName='metrics-server', addonVersion=<that version>) and read the replica property name and its default out of configurationSchema.
4. CreateAddon(clusterName=<cluster>, addonName='metrics-server', addonVersion=<that version>, configurationValues=JSON naming that property with a value N that differs from the schema default, resolveConflicts='OVERWRITE').
5. Poll DescribeAddon until it leaves CREATING — observe it does not reach ACTIVE. Then GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server through the cluster endpoint — observe it never reports spec.replicas == N or status.readyReplicas == N.
6. UpdateAddon(clusterName, addonName='metrics-server', configurationValues=JSON with the property set to the schema default, resolveConflicts='OVERWRITE') and observe spec.replicas does not move.
7. DeleteAddon(clusterName, addonName='metrics-server', preserve=false) and observe the Deployment is not removed from the cluster (the GET does not become 404) and DescribeAddon does not report the add-on gone.
8. Call UpdateAddon again on the deleted add-on and observe it is not refused with HTTP 404 / ResourceNotFoundException.
