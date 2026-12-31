Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__eks.deploy-cfn-kro-capability-installs-crd-reads-back-then-child-and-stack-delete
Issue-Key: cloudformation__eks.deploy-cfn-kro-capability-installs-crd-reads-back-then-child-and-stack-delete|_crd_group#25|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: f6fe29250242dfd9fce32873300f4d713820e8d5

# cloudformation__eks: the AWS::EKS::Capability (KRO) stack flow reaches no verdict — no CloudFormation or EKS step of the capability deploy is graded inside the budget

> _Note: this issue was identified against the code base at commit `f6fe29250242dfd9fce32873300f4d713820e8d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCapability

## Description
Cause 1 of 1: the CloudFormation deploy of an AWS::EKS::Capability of type KRO never produces an observable outcome — the check is killed at the harness's 60s cap with not one of its CloudFormation or EKS assertions graded, so the whole capability lifecycle (stack CREATE_COMPLETE, Ref/GetAtt Arn agreeing with ListCapabilities, DescribeCapability settling on ACTIVE, the AmazonEKSKROPolicy access policy on the capability role, the KRO CRD being served in-cluster, the capability-dropping update, and the stack delete taking the cluster with it) reaches no verdict at all. Failing check: cloudformation__eks.deploy-cfn-kro-capability-installs-crd-reads-back-then-child-and-stack-delete.

AWS: Smithy (com.amazonaws.eks): CreateCapability POST /clusters/{clusterName}/capabilities with required type (CapabilityType enum = ACK | KRO | ARGOCD), roleArn and deletePropagationPolicy; Capability.status is a CapabilityStatus enum whose documentation states 'CREATING – The capability is being created' and 'ACTIVE – The capability is running and available', i.e. the status is a transient that MUST settle. DescribeCapability GET /clusters/{clusterName}/capabilities/{capabilityName} and ListCapabilities read it back, and the Capability shape carries arn, version, configuration, health and deletePropagationPolicy. CloudFormation's own contract is that every stack operation ends in a terminal StackStatus (CREATE_COMPLETE or a CREATE_FAILED/ROLLBACK_* outcome) and that a resource's Ref/Fn::GetAtt values match what the service's own read operations report. Per the EKS user guide, a KRO capability installs the KRO ResourceGraphDefinition CRD (group kro.run) into the cluster. Recorded behavior only for the exact per-phase durations.

Emulator: the check is killed with the bare detail `Check timed out after 60.0s` — no CloudFormation status, no DescribeCapability status and no kubectl output were ever asserted on, so every step of the flow is ungraded. The sibling check eks__iam.ack-capability-disabled-services-list-replaces-and-gates-crds shows the EKS capability control plane does settle on ACTIVE and that the cluster's Kubernetes API serves no customresourcedefinitions resource type at all. Hypothesis: this flow stalls the same way — on the `_crd_group()` loop, which polls `kubectl get crd resourcegraphdefinitions.kro.run -o jsonpath={.spec.group}` for up to 600s against a cluster API that can never answer it — or, earlier, on a stack or capability status that never leaves its in-progress value. The report carries no further diagnosis, so which of those it is cannot be read off the replay.

Why: a client deploying a KRO capability through CloudFormation gets no decision. `create_stack` + a waiter never returns, so there is no stack to read outputs from, no Ref/GetAtt to resolve, and no way to learn that the capability is not usable; CI that waits on the stack hangs until its own timeout rather than being told the deploy failed. Because nothing is graded, a real divergence anywhere in the flow — a wrong capability ARN, a missing AmazonEKSKROPolicy access policy, a capability that survives being dropped from the template, or a cluster that outlives its stack delete — is invisible instead of reported.

Fix: the EKS capability reconciler and the cluster's served Kubernetes data plane (the apiextensions.k8s.io CRD surface a KRO capability must install resourcegraphdefinitions.kro.run into, missing per the ACK finding), plus the CloudFormation resource provider for AWS::EKS::Capability that drives create/update/delete and publishes Ref, Arn and Version. Every phase must reach its terminal state promptly: stack to CREATE_COMPLETE/UPDATE_COMPLETE/DELETE_COMPLETE, capability to ACTIVE then gone, and the cluster API must serve the CRD read rather than leaving the poller to spin.

Traces: cloudformation__eks.deploy-cfn-kro-capability-installs-crd-reads-back-then-child-and-stack-delete.

## Evidence
Expected (AWS): the stack carrying AWS::EKS::Cluster + AWS::EKS::Capability (Type: KRO, DeletePropagationPolicy: RETAIN) reaches CREATE_COMPLETE; `Ref Kro` and `Fn::GetAtt [Kro, Arn]` both equal the single ListCapabilities summary's arn for that capability; DescribeCapability settles on status ACTIVE with type KRO, the template's roleArn, deletePropagationPolicy RETAIN, the GetAtt Version and the declared tags; ListAssociatedAccessPolicies for the capability role contains arn:<partition>:eks::aws:cluster-access-policy/AmazonEKSKROPolicy; `kubectl get crd resourcegraphdefinitions.kro.run -o jsonpath={.spec.group}` prints `kro.run`; a stack update dropping the capability reaches UPDATE_COMPLETE, DescribeCapability then answers ResourceNotFoundException while DescribeCluster still reports ACTIVE; and the stack delete leaves DescribeCluster answering ResourceNotFoundException with message "No cluster found for name: <cluster>." (fixed text "No cluster found for name: " plus the requested cluster name).

Actual (emulator):

  [mismatch] cloudformation__eks.deploy-cfn-kro-capability-installs-crd-reads-back-then-child-and-stack-delete
  Error: Check timed out after 60.0s

No assertion in the flow was reached: no StackStatus, no DescribeCapability status, no ListCapabilities arn and no CRD group were ever observed. The nearest-neighbour evidence is eks__iam.ack-capability-disabled-services-list-replaces-and-gates-crds, where the same cluster API answers `kubectl get crd` with `error: the server doesn't have a resource type "crd"` — a read the KRO flow polls on for 600s and can therefore never satisfy.

## Steps to Reproduce
1. cloudformation.CreateStack with a template declaring: ControlPlaneRole (AWS::IAM::Role trusting eks.amazonaws.com, AmazonEKSClusterPolicy attached), KroRole (AWS::IAM::Role trusting capabilities.eks.amazonaws.com), Cluster (AWS::EKS::Cluster over the VPC subnets with AccessConfig AuthenticationMode=API, BootstrapClusterCreatorAdminPermissions=true), and Kro (AWS::EKS::Capability with ClusterName={Ref Cluster}, CapabilityName=<cap>, Type=KRO, RoleArn={GetAtt KroRole.Arn}, DeletePropagationPolicy=RETAIN, one tag); Outputs KroRef={Ref Kro}, KroArn={GetAtt Kro.Arn}, KroVersion={GetAtt Kro.Version}, KroRoleArn. Capabilities=[CAPABILITY_IAM].
2. Poll DescribeStacks until the StackStatus is terminal -> AWS reaches CREATE_COMPLETE; the emulator run is killed at the 60s cap with no terminal status observed.
3. eks.ListCapabilities(clusterName=<cluster>) (all pages) and compare each summary's arn to the stack's KroRef and KroArn outputs.
4. eks.DescribeCapability(clusterName=<cluster>, capabilityName=<cap>) and poll until status != CREATING -> expect ACTIVE.
5. eks.ListAssociatedAccessPolicies(clusterName=<cluster>, principalArn=<KroRoleArn>) -> expect arn:<partition>:eks::aws:cluster-access-policy/AmazonEKSKROPolicy.
6. Build a kubeconfig from DescribeCluster's endpoint/certificateAuthority with a k8s-aws-v1 presigned GetCallerIdentity bearer token and run: kubectl get crd resourcegraphdefinitions.kro.run -o jsonpath={.spec.group} -> expect `kro.run`.
7. cloudformation.UpdateStack with the same template minus the Kro resource -> expect UPDATE_COMPLETE, DescribeCapability -> ResourceNotFoundException, DescribeCluster -> ACTIVE.
8. cloudformation.DeleteStack -> expect DescribeCluster to answer ResourceNotFoundException "No cluster found for name: <cluster>."
