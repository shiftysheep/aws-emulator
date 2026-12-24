Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 58c8b3cb7440d1d34a37befe776a1eb88c60812a

# ecr__eks__logs: the ECR-read-only managed node group never produces an observable runnable data plane, so the pull-through-cache pod flow is killed at its budget with no verdict

> _Note: this issue was identified against the code base at commit `58c8b3cb7440d1d34a37befe776a1eb88c60812a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: an EKS managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never settles into a node a Kubernetes client can see as Ready, so the whole deploy-and-pull scenario consumes its entire client session and is killed before it can assert anything. Failing check: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

AWS: recorded behavior only — the Smithy model for EKS describes CreateNodegroup/DescribeNodegroup shapes but not settlement timing, and no refusal is involved here (the recording's calls all succeed). What the recorded behavior shows is: after a CloudFormation stack creates an EKS cluster, an IAM node role with AmazonEKSWorkerNodePolicy/AmazonEKS_CNI_Policy/AmazonEC2ContainerRegistryReadOnly and an AWS::EKS::Nodegroup, the cluster becomes reachable with the published endpoint and certificateAuthority, the node group reaches ACTIVE, and `kubectl get nodes` reports at least one node with a Ready condition of status "True" within the polling bound; a pod whose image is a private ECR (pull-through cache) repository URI then reaches a terminal phase of Succeeded, because the node role's ECR read-only grant authorises the kubelet's image pull.

Emulator: the check never reaches any of those observables. It is killed at the harness's 60s budget — 'the check timed out: its process outlived its 60s budget and was killed' — with no assertion ever evaluated. The flow is spent polling for 'EKS worker node reaching Ready' (and, if it ever got past that, for the pod to reach Succeeded/Failed), so no node ever becomes observably Ready inside one client session; neither the node-readiness assertion nor the pod-phase assertion is reached, and the emulator therefore returns no verdict at all on whether the ECR read-only grant enables a real pull.

Why: a client that provisions a managed node group and then waits for capacity (eksctl, the CDK, Karpenter bootstrap scripts, any `kubectl wait --for=condition=Ready node`) hangs forever against the emulator instead of getting the node it asked for. No pod can be scheduled, so every workload-level behavior that depends on worker capacity — including whether a node role's ECR permissions actually gate an image pull — is unobservable.

Fix: the EKS node group lifecycle and the served cluster data plane — whatever advances a created node group to ACTIVE must also register the corresponding node object with the served Kubernetes API and give it a Ready condition, and the kubelet-side image pull path must resolve ECR repository URIs so a pod can reach a terminal phase. The node-group state transition and the cluster data-plane node registration are the components to look at, not the CloudFormation resource handler (the stack side of the recording completes).

Related open issues that describe the same scenario but were not reported as owning this check's replay key: 20261218T112734Z-ecr-eks-logs-the-managed-node-group-whose.md, 20261218T071440Z-ecr-eks-logs-the-ecr-read-only-managed--r2.md, 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md. None of them was reported as covering this check, so it is filed here.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Expected (recorded AWS behavior): after the stack creates the cluster + node role + node group, `kubectl get nodes -o json` returns at least one item whose status.conditions contains {type: "Ready", status: "True"}; the test pod using the private ECR pull-through-cache image URI then reaches status.phase == "Succeeded".

Actual (emulator): no assertion is ever reached. The suite reports for ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy:
  [mismatch] Error: the check timed out: its process outlived its 60s budget and was killed
The check's own polling bounds are 420s for 'EKS worker node reaching Ready' and 900s for 'pod ... reaching a terminal phase', so the session is entirely consumed waiting for a node that never becomes Ready — the node-Ready assertion and the `phase == "Succeeded"` assertion are both unreached, and the ECR-pull behavior is left unverified.

## Steps to Reproduce
1. CreateStack a template with an AWS::IAM::Role trusting eks.amazonaws.com (AmazonEKSClusterPolicy), an AWS::IAM::Role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly, an AWS::EKS::Cluster over the default VPC subnets, and an AWS::EKS::Nodegroup referencing the node role.
2. Wait for the stack to reach CREATE_COMPLETE and the node group to reach ACTIVE.
3. Build a kubeconfig from DescribeCluster's endpoint and certificateAuthority and run `kubectl get nodes -o json`.
4. Observe that no node ever reports a Ready condition with status "True" — the poll never succeeds and the scenario is killed at the client's session budget.
5. Consequently `kubectl apply` of a pod whose image is the private ECR pull-through-cache repository URI never reaches a terminal phase, so the ECR read-only pull assertion is never evaluated.
