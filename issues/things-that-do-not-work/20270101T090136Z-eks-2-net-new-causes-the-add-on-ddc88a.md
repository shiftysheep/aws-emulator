Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni|run#21|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: d71280c7500295f7946f12ffef0bf296c37cd017

# eks: 2 net-new causes — the add-on configurationValues → in-cluster workload flow and the VPC-CNI pod-address flow both reach no verdict inside the check budget

> _Note: this issue was identified against the code base at commit `d71280c7500295f7946f12ffef0bf296c37cd017`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Two distinct EKS data-plane root causes, each grounded in a failing behavioral check. Both flows run out their whole 60 s replay budget without the emulator ever reaching the state AWS reaches, so neither reaches a verdict. Neither is marked ALREADY FILED nor OWNED in the suite report. Similar-looking open issues exist and are named per cause below; none of them carries these replay keys, so they do not cover these checks.

=== Cause 1 of 2: an add-on's configurationValues never reach the in-cluster workload, and the CreateAddon→DescribeAddon→UpdateAddon→DeleteAddon lifecycle never settles ===
Failing check: eks.addon-configuration-values-reach-the-in-cluster-workload

AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend) models CreateAddon (POST /clusters/{clusterName}/addons, 200) with members addonName, addonVersion and configurationValues:String, UpdateAddon (POST /clusters/{clusterName}/addons/{addonName}/update, 200 → Update), DescribeAddon (GET .../addons/{addonName} → Addon) and DeleteAddon (DELETE .../addons/{addonName}?preserve, default false). All four model ResourceNotFoundException (404), ResourceInUseException (409) and InvalidParameterException (400). In AWS, configurationValues is a JSON document validated against the add-on version's own configurationSchema (DescribeAddonConfiguration) and is then applied by the add-on controller to the add-on's Kubernetes objects: for metrics-server the schema's replica property sets spec.replicas on the kube-system/metrics-server Deployment, the add-on leaves CREATING for ACTIVE only once that Deployment reports that many readyReplicas, an UpdateAddon that changes configurationValues RECONCILES the live Deployment to the new value (the add-on re-enters UPDATING and returns to ACTIVE), and DeleteAddon(preserve=false) removes the Deployment from the cluster, not just the add-on record — after which a mutation on the dead add-on is refused with ResourceNotFoundException (404). Recorded behavior only for the intermediate CREATING/UPDATING/DELETING dwell: the recording shows the add-on occupying those non-terminal states while the Deployment converges.
Emulator: the check is killed at its 60 s budget ('the check timed out: its process outlived its 60s budget and was killed') before any of those assertions is graded. Nothing in the flow ever converges: the served cluster has no add-on controller that writes or reconciles a kube-system/metrics-server Deployment, so the poll for a Deployment whose status.readyReplicas equals the requested replica count never terminates and the check consumes the entire session.
Why: a client that installs an add-on with configurationValues and then waits on the add-on's status, or that changes configurationValues and expects the cluster to follow, never gets the workload it asked for — Helm/Terraform/eksctl add-on management, and any in-cluster consumer of metrics-server, block indefinitely or act on a Deployment that does not exist. DeleteAddon(preserve=false) leaving the workload behind also means an uninstall never frees the cluster.
Fix: the add-on handlers (CreateAddon/UpdateAddon/DeleteAddon) and the add-on state machine that should project the add-on record onto the served Kubernetes API objects, plus the reconcile path that re-applies configurationValues on update and removes the objects on preserve=false delete.
Similar open issues, none of which owns this replay key: 20270101T052138Z-eks-an-add-on-s-configurationvalues-never-reach-8276a3.md, 20261231T130132Z-eks-2-net-new-causes-addon-configurationvalues-never.md, 20261230T233652Z-eks-an-add-on-s-configurationvalues-never-reach-1b6470.md.
Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

=== Cause 2 of 2: a pod's podIP is not a secondary address on a real VPC ENI of its node's instance, and the whole CNI address flow reaches no verdict ===
Failing check: eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni

AWS: recorded behavior only (the Kubernetes data plane and the VPC CNI are not in the EKS Smithy model). The recording shows that for a managed node group node, the Amazon VPC CNI attaches at least one ENI to the node's EC2 instance described after that instance, and every pod scheduled on the node receives a podIP that (a) DescribeNetworkInterfaces reports as an address carried by an ENI attached to that instance, (b) is a SECONDARY address, never the ENI's primary, (c) falls inside the CIDR of the subnet that ENI sits in, (d) differs from the node's own InternalIP, and (e) is distinct per pod and unique across instances in the VPC. The CNI also keeps a warm pool — the instance's ENIs carry strictly more secondary addresses than there are pods holding one — and deleting a pod returns its address to that warm pool: the address REMAINS on the ENI and is simply no longer claimed by any pod.
Emulator: 'Check timed out after 60.0s' — the flow is killed at its budget with none of (a)–(e), the warm-pool surplus or the release arm graded. The create-cluster/node-group prefix and the pod-Running-with-a-podIP poll consume the whole session, so the emulator never presents a pod with an address it can attribute to a VPC ENI.
Why: any client that resolves pod connectivity through VPC primitives — security-group-per-pod, NACL and route-table reasoning, ENI/IP accounting, or simply correlating a podIP back to an ENI via DescribeNetworkInterfaces — is given an address the EC2 side of the emulator does not know about, or no address at all. Capacity planning against max-pods/warm-pool also has nothing to read.
Fix: the node-group/instance provisioning state that should attach CNI-described ENIs to the node instances and allocate secondary private addresses on them, and the served Kubernetes pod-admission path that must take each pod's podIP from that per-instance secondary-address pool (and return it to the pool, not to the subnet, on pod delete).
Similar open issue, which does not own this replay key: 20261207T210000Z-eks-2-root-causes-still-open-irsa-in-pod-and-nodegroup-taint-reach-no-verdict.md.
Traces: eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni.

## Evidence
Suite report (simparity-behavioral-aws-v1), service heading '### eks', 31 failures of which these two are the only ones not marked ALREADY FILED / OWNED:

#### [mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
Error: the check timed out: its process outlived its 60s budget and was killed
Expected (AWS): CreateAddon(metrics-server, configurationValues={<schema replica property>: N}, resolveConflicts=OVERWRITE) → add-on leaves CREATING for status ACTIVE; GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server reports status.readyReplicas == N and spec.replicas == N; UpdateAddon with configurationValues={<prop>: <schema default>} → add-on returns to ACTIVE and the live Deployment's spec.replicas MOVES to the schema default; DeleteAddon(preserve=false) → add-on GONE and the Deployment GET returns 404; a subsequent UpdateAddon on the deleted add-on is refused with error code ResourceNotFoundException (HTTP 404). Fixed text of that refusal is the ResourceNotFoundException class; its variable parts are the cluster name and add-on name taken from the request.
Actual (emulator): no assertion is reached — the process is killed at 60 s while polling for the Deployment to report the requested readyReplicas. The add-on's configurationValues are never projected onto any in-cluster object.

#### [mismatch] eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni
Error: Check timed out after 60.0s
Expected (AWS): an ENI attached to the node instance is described '<CNI ENI description prefix><instance-id>'; each pod pinned to that node reaches phase Running with a podIP; that podIP appears in DescribeNetworkInterfaces for the instance as a NON-primary (secondary) address; it lies inside the CidrBlock of the subnet carrying that ENI; it differs from the node's InternalIP; two pods on one instance get two distinct addresses; no other instance carries either address; the instance's ENIs hold strictly more secondary addresses than there are pods holding one; after deleting pod B its address REMAINS on the ENI and is no longer claimed by any pod while pod A keeps its own.
Actual (emulator): none of this is graded — the check is killed at 60.0 s, so the emulator never produced a pod address attributable to a VPC ENI of the node's instance.

## Steps to Reproduce
1. git clone the build branch and boot the emulator.
2. Cause 1: against the shared EKS fixture cluster, call DescribeAddonVersions/DescribeAddonConfiguration for addonName=metrics-server to read the configurationSchema's replica property and default; confirm the add-on is not installed and GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server returns 404. Call CreateAddon(clusterName=<shared cluster>, addonName=metrics-server, addonVersion=<compatible version>, configurationValues={"<replica prop>": N}, resolveConflicts=OVERWRITE) with N != the schema default and N <= the cluster's Ready node count. Poll DescribeAddon until status leaves CREATING, then GET the kube-system/metrics-server Deployment and compare spec.replicas/status.readyReplicas to N. Then UpdateAddon with configurationValues={"<replica prop>": <schema default>} and re-read the Deployment; then DeleteAddon(preserve=false) and re-read it; then UpdateAddon again and inspect the error code. Observe that the add-on status/Deployment never converge and the flow never completes.
3. Cause 2: create a cluster with a managed node group, wait for a node to be Ready, resolve its instance id and InternalIP, then DescribeNetworkInterfaces for that instance. Create a namespace and two sleeper pods pinned to that node via spec.nodeName, wait for each to be Running with a podIP, and check each podIP against the instance's ENI addresses (present, non-primary, inside the ENI subnet's CIDR, != InternalIP, distinct per pod, absent from every other instance). Count secondary addresses vs pods holding one. Delete one pod and re-read the ENI addresses and the cluster's claimed pod IPs. Observe that the flow never reaches these reads inside the budget.
4. Replay both checks directly: eks.addon-configuration-values-reach-the-in-cluster-workload and eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni.
