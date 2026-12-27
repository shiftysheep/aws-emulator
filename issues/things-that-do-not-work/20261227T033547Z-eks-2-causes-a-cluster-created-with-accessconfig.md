Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.list-pod-identity-associations-max-results-outside-range-rejected eks.update-access-entry-repeated-token-restamps-the-entry eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.list-pod-identity-associations-max-results-outside-range-rejected|_cluster#7|AssertionError|assert time.monotonic() < deadline, f"cluster {name} still {status!r} when its wait ran out"
Issue-Key: eks.update-access-entry-repeated-token-restamps-the-entry|_cluster#6|AssertionError|assert time.monotonic() < deadline, f"cluster {name} still {status!r} when its wait ran out"
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 17e8f7ca475d3f02dc2be8f5e9136b692dd81587

# eks: 2 causes — a cluster created with accessConfig.authenticationMode=API never leaves CREATING, and the add-on configurationValues → in-cluster workload flow never answers

> _Note: this issue was identified against the code base at commit `17e8f7ca475d3f02dc2be8f5e9136b692dd81587`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Two net-new root causes in the eks service, both found by the behavioral replay. Both must be closed before this issue is submitted.

Cause 1 of 2: CreateCluster with accessConfig.authenticationMode=API (and bootstrapClusterCreatorAdminPermissions=false) is accepted but the cluster never settles — DescribeCluster keeps answering status CREATING for the whole wait budget, so every operation that needs an ACTIVE cluster is never reached.
  AWS:      Smithy (com-amazonaws-eks-awswesleyfrontend): CreateCluster POST /clusters returns 200 with a Cluster whose `status` begins at CREATING; DescribeCluster GET /clusters/{name} reports the same Cluster. AWS's cluster state machine advances CREATING -> ACTIVE on its own (or -> FAILED), and accessConfig is a CreateAccessConfigRequest that selects the authentication mode only — it is not a gate on reaching ACTIVE. Recorded behavior: the cluster becomes ACTIVE and the subsequent access-entry and pod-identity calls are served.
  Emulator: DescribeCluster answers `status: "CREATING"` indefinitely for a cluster created with `accessConfig={authenticationMode: "API", bootstrapClusterCreatorAdminPermissions: false}` and `resourcesVpcConfig={subnetIds: <two EKS-capable subnets>, endpointPublicAccess: true}`. Neither ACTIVE nor FAILED is ever reported; the replay's poll loop exhausts its budget with the last read still 'CREATING' ("cluster <name> still 'CREATING' when its wait ran out"). No error is returned — the status simply never transitions, so the check never gets to the behavior it grades (the ListPodIdentityAssociations maxResults 1..100 range refusal, and the repeated-clientRequestToken UpdateAccessEntry restamp).
  Why:      Every client that waits on the documented terminal state — the EKS waiter `cluster_active`, `eksctl`, Terraform, CDK, or any poll of DescribeCluster — blocks forever on an API-authentication-mode cluster. Nothing downstream of cluster activation (CreateAccessEntry/UpdateAccessEntry, pod identity associations, node groups, add-ons) can be exercised, and the emulator reports no failure a client could react to.
  Fix:      The CreateCluster handler and the cluster state/lifecycle component of the eks service: the asynchronous CREATING -> ACTIVE transition must fire for clusters whose accessConfig selects authenticationMode API, exactly as it does for the default-authentication clusters that do settle today. Related open issues describe asynchronous EKS state that never settles in other shapes (20261029T175608Z-eks-3-net-new-root-causes-startinsightsrefresh-response.md, 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md) — neither carries these two checks' replay keys.
  Traces:   eks.list-pod-identity-associations-max-results-outside-range-rejected, eks.update-access-entry-repeated-token-restamps-the-entry.

Cause 2 of 2: the add-on configurationValues -> in-cluster workload flow produces no answer at all — the check's process outlives its 60 s budget and is killed.
  AWS:      recorded behavior only. The recording shows CreateAddon for `metrics-server` with configurationValues accepted, the add-on reaching ACTIVE, and the configured values observable on the in-cluster Deployment at /apis/apps/v1/namespaces/kube-system/deployments/metrics-server, with UpdateAddon/DeleteAddon following. Smithy models CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon as ordinary control-plane operations; the model says nothing about how long they take.
  Emulator: the whole flow produces no verdict: the replay reports "the check timed out: its process outlived its 60s budget and was killed". Some step of the create-cluster / create-addon / read-the-deployment sequence never returns or never settles, so the emulator serves no terminal answer within a client session.
  Why:      A client cannot distinguish 'still working' from 'never going to answer'. An add-on whose configurationValues never reach the served workload also means a client reading the cluster sees a configuration different from the one the control plane accepted.
  Fix:      The add-on handlers (CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon) and the served cluster data plane of the eks service, plus whichever prefix of the flow fails to settle. Open issues describe this same flow reaching no verdict (20261226T140521Z-eks-an-add-on-s-configurationvalues-never-reach-db61fa.md, 20261226T105441Z-eks-2-causes-the-add-on-configurationvalues-in-c6db52.md, 20261224T152113Z-eks-2-causes-an-add-on-s-configurationvalues-23efb9.md); none of them carries this check's replay key, so it is filed here.
  Traces:   eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Cause 1 — expected: DescribeCluster(name=<cluster>) reports status ACTIVE within the cluster-activation window, after CreateCluster(name, roleArn, resourcesVpcConfig={subnetIds:[<az-a subnet>,<az-b subnet>], endpointPublicAccess:true}, accessConfig={authenticationMode:'API', bootstrapClusterCreatorAdminPermissions:false}) returned 200. Actual: DescribeCluster reports status 'CREATING' on every poll until the budget expires; no FAILED, no error. Replay output:
  check_eks_list_pod_identity_associations_max_results_outside_range_rejected.py line 147 — AssertionError: cluster sim2real-eks-lpmr-c18ea34526ee still 'CREATING' when its wait ran out
  check_eks_update_access_entry_repeated_token_restamps_the_entry.py line 137 — AssertionError: cluster sim2real-eks-aeit-a524f1697e50 still 'CREATING' when its wait ran out
(The cluster names above are per-run generated values, not part of the requirement; the requirement is that the status reaches ACTIVE.) Because of this, the graded behavior was never reached: ListPodIdentityAssociations maxResults=0 and maxResults=101 must be refused with InvalidParameterException and the message 'maxResults must be a number between 1 and 100.' (fixed text; Smithy ListPodIdentityAssociationsMaxResults @range min 1 max 100), and UpdateAccessEntry resent with the same clientRequestToken and parameters must answer again with the same createdAt and a strictly later modifiedAt.

Cause 2 — expected: the CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon flow for metrics-server completes and the configurationValues are visible on the kube-system/metrics-server Deployment. Actual: no response at all; replay output: 'Error: the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
Cause 1:
1. Create an EKS cluster role trusted by eks.amazonaws.com with AmazonEKSClusterPolicy attached, and two subnets in two EKS-capable availability zones.
2. CreateCluster(name=<n>, roleArn=<role>, resourcesVpcConfig={subnetIds:[<s1>,<s2>], endpointPublicAccess:true}, accessConfig={authenticationMode:'API', bootstrapClusterCreatorAdminPermissions:false}, tags={...}) — it returns 200.
3. Poll DescribeCluster(name=<n>) and observe cluster.status stays 'CREATING' and never becomes ACTIVE or FAILED.
4. Replay eks.list-pod-identity-associations-max-results-outside-range-rejected and eks.update-access-entry-repeated-token-restamps-the-entry to confirm.

Cause 2:
1. Replay eks.addon-configuration-values-reach-the-in-cluster-workload: CreateAddon('metrics-server') with configurationValues against a cluster with a node group, then read /apis/apps/v1/namespaces/kube-system/deployments/metrics-server and run the UpdateAddon/DeleteAddon tail.
2. Observe the check is killed at its 60 s budget with no answer served.
