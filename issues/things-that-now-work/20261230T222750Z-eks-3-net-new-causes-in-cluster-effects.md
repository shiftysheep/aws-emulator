Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni|run#21|Timeout|time.sleep(2)
Issue-Key: eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops|run#28|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# eks: 3 net-new causes — in-cluster effects of add-on config, pod networking and HPA never materialise

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAddon

## Description
Three net-new root causes where the EKS control plane accepts the request but the in-cluster (data-plane) effect the API promises never appears: each check exhausts its whole replay budget polling the cluster for an effect that never lands. Grounded only in budget exhaustion, so each cause names the promised effect and labels the mechanism as a hypothesis. None of these checks is marked ALREADY FILED or OWNED in the suite report.

Cause 1 of 3: an add-on's configurationValues never reach the workload it configures.
AWS: recorded behavior only — CreateAddon/UpdateAddon accept configurationValues validated against the add-on's configuration schema, and EKS applies that document to the add-on's in-cluster objects, so the running workload reflects it.
Emulator: the check polls the cluster for the configured workload for the whole budget and is killed at 60s without ever observing it ("the check timed out: its process outlived its 60s budget and was killed").
Why: a client can store configurationValues and read them back, but nothing in the cluster changes — an add-on configured through the EKS API has no effect, which is the entire point of the field.
Fix: the add-on reconciliation that projects an accepted add-on (and its configurationValues) into the cluster's objects.
Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

Cause 2 of 3: a pod IP is never a secondary address on a VPC ENI.
AWS: recorded behavior only — with the VPC CNI, a pod's IP is a secondary private address on an ENI attached to a node in the cluster's VPC, visible through EC2 DescribeNetworkInterfaces.
Emulator: the check runs its whole 60s budget without the pod IP ever appearing as a secondary address on an ENI and is killed.
Why: anything that reasons about pod addressing from the VPC side (security groups for pods, ENI exhaustion, address accounting) cannot be modelled; pod IPs are detached from the emulated VPC.
Fix: the node/ENI state behind the cluster's data plane — pod addresses must be allocated as secondary addresses on real emulated ENIs.
Traces: eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni.

Cause 3 of 3: a HorizontalPodAutoscaler never scales out under CPU load (or back in).
AWS: recorded behavior only — an EKS cluster serves metrics to an HPA, which scales a deployment out while CPU load is applied and back in when it stops.
Emulator: the check runs its whole 60s budget without the replica count moving and is killed.
Why: autoscaling behaviour on an emulated cluster is inert, so any scenario validating an HPA (or the metrics pipeline it depends on) cannot be exercised.
Fix: the in-cluster controller surface behind the emulated Kubernetes API (metrics + HPA reconciliation).
Traces: eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops.

## Evidence
All three checks fail identically with budget exhaustion rather than a wrong response: eks.addon-configuration-values-reach-the-in-cluster-workload — "Error: the check timed out: its process outlived its 60s budget and was killed"; eks.eks-pod-ip-is-a-secondary-address-on-a-real-vpc-eni — "Error: Check timed out after 60.0s"; eks.hpa-scales-out-under-cpu-load-and-back-in-when-it-stops — "Error: Check timed out after 60.0s". In each case the control-plane calls that precede the poll succeeded, so the missing piece is the in-cluster effect each operation promises, not the request/response shape.

## Steps to Reproduce
1. CreateCluster, wait ACTIVE.
2. CreateAddon with a configurationValues document, then read the configured object from the cluster's Kubernetes API → it never appears (Cause 1).
3. Create a pod on the cluster, take its status.podIP, and look for that address among the secondary private addresses returned by EC2 DescribeNetworkInterfaces in the cluster VPC → never present (Cause 2).
4. Deploy a CPU-burning deployment with a HorizontalPodAutoscaler, apply load, and poll the replica count → it never changes (Cause 3).

## Resolution

Cause 3 was a rule divergence and is fixed: the scale-in stabilization window an autoscaler's
manifest states none of is the CONTROLLER's own span, and this controller syncs every 500 ms
rather than every published 15 s — so the window is now the published one counted in this
controller's own syncs instead of five minutes of wall clock, which no client session could
outlast. A window a manifest states is still held to exactly what it states. Pinned by
`services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/autoscaler_window_a_client_states_none_of.rs`.

Causes 1 and 2 were driven end to end against the assembled emulator and hold there — an
add-on's `configurationValues` reach its `kube-system` workload, which converges to the
configured count in `status.readyReplicas` on the node group's real instances, and a pod's
`status.podIP` is a secondary private address of the `aws-K8S-<instance-id>` interface the
plugin attached to the node that took it. They are pinned by the owning crate's add-on
configuration suites and by
`core/router/tests/all/eks_pod_address_is_a_vpc_subnet_address.rs`, whose second case drives
the cluster a client gets from `CreateCluster` (default networking add-ons bootstrapped, a
node group of two nodes, a pod that reaches `Running`).

What REMAINS, for a later reader: all three recorded checks still exhaust their 60 s budget
with no assertion graded, at the same frame they carried before (`run#21` / `run#28`, inside
a `time.sleep(2)` poll). With each flow holding end to end on the assembled emulator, the
remainder is not a rule any of these operations breaks that could be stated from the
evidence in this report — it reads as the checks' own budget. A finder that can grade an
assertion on any of the three should file that assertion, which is what a fix needs.
