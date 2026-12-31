Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 000fdd7e5ec51f486183205ec50a306cea470bf8

# eks: an add-on's configurationValues never reach the in-cluster workload — CreateAddon/UpdateAddon/DeleteAddon(preserve=false) reach no verdict inside the replay budget

> _Note: this issue was identified against the code base at commit `000fdd7e5ec51f486183205ec50a306cea470bf8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Open issue 20261230T222750Z-eks-3-net-new-causes-in-cluster-effects.md lists this check id in its Issue-Trace-Ids but carries replay keys only for eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni and eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops, so the suite report does not mark this check OWNED and it is filed here; a fixer should treat the two as the same underlying area.

Cause 1 of 1: an EKS add-on's configurationValues are accepted by the control plane but never projected onto the add-on's in-cluster objects, and DeleteAddon(preserve=false) never removes them.
AWS: Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateAddon POST /clusters/{clusterName}/addons and UpdateAddon POST /clusters/{clusterName}/addons/{addonName}/update both take `configurationValues` — documented as "The set of configuration values for the add-on that's created. The values that you provide are validated against the schema returned by DescribeAddonConfiguration"; DeleteAddon DELETE /clusters/{clusterName}/addons/{addonName} takes `preserve` (default false), documented as "Specifying this option preserves the add-on software on your cluster but Amazon EKS stops managing any settings for the add-on", i.e. with preserve=false the add-on software is removed from the cluster. Recorded behavior only for the data-plane effect itself: after CreateAddon with a configurationValues document naming the schema's own integer replica-count property, the add-on reaches ACTIVE and the add-on's kube-system Deployment exists with spec.replicas equal to the configured value and that many status.readyReplicas; UpdateAddon with a different value moves spec.replicas; DeleteAddon(preserve=false) makes GET /apis/apps/v1/namespaces/kube-system/deployments/<addon> return 404, and a subsequent UpdateAddon on the deleted add-on is refused with ResourceNotFoundException (HTTP 404).
Emulator: the check never reaches any of those assertions. It exhausts its entire replay budget polling and is killed — the suite reports "the check timed out: its process outlived its 60s budget and was killed" with no assertion of its own having fired, so the configured workload is never observed in the cluster and the terminal reads (the moved spec.replicas, the 404 after delete, the ResourceNotFoundException on the dead add-on) are never produced.
Why: a client can submit and read back configurationValues, but nothing in the cluster changes — the entire purpose of the field is lost. Any workflow that tunes a managed add-on (replica counts, resource requests, tolerations) through the EKS API, or that relies on DeleteAddon(preserve=false) to clean the add-on's objects out of kube-system, silently does nothing, and a client that waits for the configured workload to converge waits forever instead of receiving a response.
Fix: the add-on reconciliation path behind the EKS add-on handlers — the component that projects an accepted add-on record (its addonVersion and its validated configurationValues) into the emulated cluster's Kubernetes objects, keeps projecting on UpdateAddon, and deletes those objects on DeleteAddon with preserve=false. Hypothesis: the add-on record is stored in control-plane state only and no reconciler writes it into the in-cluster API, so every poll of the Deployment is answered 404 forever (or the poll never gets an answer at all).
Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Suite report, ### eks: "#### [mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload / Error: the check timed out: its process outlived its 60s budget and was killed". No per-assertion failure is reported, so the control-plane calls preceding the poll (DescribeAddonVersions, DescribeAddonConfiguration, CreateAddon, DescribeAddon) did not themselves raise; what is missing is the promised in-cluster effect. Expected: after CreateAddon(configurationValues={<schema replica property>: N}) the add-on reaches ACTIVE and GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server returns 200 with spec.replicas == N and status.readyReplicas == N; after UpdateAddon with the schema default, spec.replicas moves to that default; after DeleteAddon(preserve=false) that GET returns 404 and UpdateAddon on the deleted add-on is refused with ResourceNotFoundException (HTTP 404). Actual: the Deployment is never observed and the check is killed at its budget without a verdict. (The 60s figure is this run's harness budget, not a requirement.)

## Steps to Reproduce
1. CreateCluster and wait for status ACTIVE; CreateNodegroup and wait for status ACTIVE so the add-on has somewhere to run.
2. DescribeAddonVersions(addonName="metrics-server", kubernetesVersion=<cluster version>) and pick a version declaring compatibility with the cluster version; DescribeAddonConfiguration for that version and read the schema's integer replica-count property and its default.
3. Confirm GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server on the cluster's Kubernetes endpoint returns 404 (pre-state).
4. CreateAddon(clusterName, addonName="metrics-server", addonVersion, configurationValues=JSON naming that property with a value different from the schema default, resolveConflicts="OVERWRITE"); wait for DescribeAddon status ACTIVE.
5. Poll GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server → expected 200 with spec.replicas and status.readyReplicas equal to the configured value; observed: never appears.
6. UpdateAddon with the schema default value and poll the same object → expected spec.replicas to move; observed: nothing to observe.
7. DeleteAddon(preserve=false), wait for DescribeAddon to report the add-on gone, then GET the Deployment → expected 404, and UpdateAddon on the deleted add-on → expected ResourceNotFoundException (HTTP 404).
