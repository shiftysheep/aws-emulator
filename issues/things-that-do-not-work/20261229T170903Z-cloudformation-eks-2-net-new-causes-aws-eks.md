Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__eks.deploy-eks-cluster-scaling-tier-outside-enum-rejected cloudformation__eks.deploy-cfn-kro-capability-installs-crd-reads-back-then-child-and-stack-delete
Issue-Key: cloudformation__eks.deploy-eks-cluster-scaling-tier-outside-enum-rejected|run#16|AssertionError|assert (fields, path) == (want, _TIER_PATH), (
Issue-Key: eks|ListAssociatedAccessPolicies|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 6dd8c415b7c6c1662cda403bd0952b754e616442

# cloudformation__eks: 2 net-new causes — AWS::EKS::Cluster rejects ControlPlaneScalingConfig as an unsupported property instead of validating its Tier enum, and an EKS capability creates no access entry for its role

> _Note: this issue was identified against the code base at commit `6dd8c415b7c6c1662cda403bd0952b754e616442`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes grounded in behavioral checks the replay report lists under '### cloudformation__eks' and marks neither ALREADY FILED nor OWNED by an open issue's replay key. Neither is a REOPENS: no call here is refused that a fixed issue claimed to fix.

Cause 1 of 2: the CloudFormation resource schema for AWS::EKS::Cluster does not know the ControlPlaneScalingConfig property, so a template carrying it is refused as an unsupported property instead of being validated against the Tier enum.
AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json) models CreateCluster with the member controlPlaneScalingConfig -> ControlPlaneScalingConfig{tier: ProvisionedControlPlaneTier}, documented as "The control plane scaling tier configuration. Available options are standard, tier-xl, tier-2xl, tier-4xl, or tier-8xl"; so the property IS part of the resource and only the VALUE is out of range. Recorded behavior: a stack whose AWS::EKS::Cluster declares Properties.ControlPlaneScalingConfig.Tier = <value outside the enum> ends ROLLBACK_COMPLETE with exactly ONE early-validation row from DescribeEvents (EventType VALIDATION_ERROR): LogicalResourceId <the cluster's logical id>, ValidationName PROPERTY_VALIDATION, ValidationStatus FAILED, ValidationFailureMode FAIL, ValidationPath '/Resources/<LogicalId>/Properties/ControlPlaneScalingConfig/Tier' and a ValidationStatusReason that OPENS with '<refused value> is not a valid enum value.' and goes on to list the legal tiers (including 'standard'). The message's fixed text is '<value> is not a valid enum value.' plus the enumeration of legal values; the refused value and the logical id are taken from the request. The stack provisions nothing (ListStackResources empty) and EKS knows no cluster of that name.
Emulator: the single validation row reads ValidationPath '/Resources/Cluster/Properties/ControlPlaneScalingConfig' (the parent property, not the Tier member) and ValidationStatusReason 'Unsupported property [ControlPlaneScalingConfig]'. The classification fields (PROPERTY_VALIDATION / FAILED / FAIL) are right; the path and the reason are the whole divergence — the emulator refuses the PROPERTY rather than the out-of-enum VALUE.
Why: a client that sets a scaling tier on a cluster template is told the property does not exist. A correct template at a legal tier is refused the same way, so provisioned-control-plane clusters cannot be deployed through CloudFormation at all, and a client reading the reason to fix its template is pointed at the wrong element and given no list of legal tiers.
Fix: the CloudFormation crate's resource-type schema/registry entry for AWS::EKS::Cluster must declare ControlPlaneScalingConfig (with its Tier member bound to the EKS ProvisionedControlPlaneTier enum), and the early property-validation pass must emit the enum violation at the Tier path with AWS's '<value> is not a valid enum value.' wording and the legal-value list; the accepted path must then carry the tier through to CreateCluster so DescribeCluster reports controlPlaneScalingConfig.
Traces: cloudformation__eks.deploy-eks-cluster-scaling-tier-outside-enum-rejected.

Cause 2 of 2: an EKS capability (here AWS::EKS::Capability for KRO, deployed by CloudFormation) reaches ACTIVE but no EKS access entry is created for the capability's IAM role, so ListAssociatedAccessPolicies for that principal is refused as not-found.
AWS: Smithy models ListAssociatedAccessPolicies as GET /clusters/{clusterName}/access-entries/{principalArn}/access-policies -> 200 {clusterName, principalArn, associatedAccessPolicies} with ResourceNotFoundException (404) reserved for a cluster or an ACCESS ENTRY that does not exist. Recorded behavior: once the capability is ACTIVE, the capability's role has an access entry on the cluster and ListAssociatedAccessPolicies(clusterName, principalArn=<the capability role ARN>) answers 200 with an associatedAccessPolicies entry whose policyArn is 'arn:<partition>:eks::aws:cluster-access-policy/AmazonEKSKROPolicy'. The partition, role ARN and cluster name are per-run values; the presence of the grant is the requirement.
Emulator: the call is refused — 'botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the ListAssociatedAccessPolicies operation: The requested resource does not exist.' — and the check errors there, so nothing after it (the KRO CRD being served, the child resource and the stack delete) is graded. Hypothesis (neither model nor recording states this): the capability handler records the capability but never creates the access entry and policy association for its role, so the principal is unknown to the access-entry store.
Why: a client that installs a capability and then reads back the access it was granted — the documented way to confirm the capability's role can act on the cluster — gets a 404 for a principal the service says is active. Automation that waits for the grant never converges, and the capability's in-cluster effect cannot be reached.
Fix: the eks crate's capability lifecycle handler (and the state it projects) must create the capability role's access entry and associate the capability's managed cluster-access policy when the capability becomes ACTIVE, so ListAssociatedAccessPolicies answers 200 for that principal; ResourceNotFoundException must be reserved for a principal with no access entry. Open issue 20261229T143122Z-eks-iam-eks-capabilities-no-access-entry-for-the-capability.md describes the same missing access entry for the ACK capability under the eks__iam heading; its replay key does not join this check, so this is filed rather than left unrun — close them together.
Traces: cloudformation__eks.deploy-cfn-kro-capability-installs-crd-reads-back-then-child-and-stack-delete.

## Evidence
Cause 1 — [mismatch] cloudformation__eks.deploy-eks-cluster-scaling-tier-outside-enum-rejected:
  Actual (emulator): the one VALIDATION_ERROR row is ('Cluster', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', 'Unsupported property [ControlPlaneScalingConfig]', '/Resources/Cluster/Properties/ControlPlaneScalingConfig').
  Expected (AWS): ('<LogicalId>', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '<refused tier> is not a valid enum value. ...<legal tiers including standard>', '/Resources/<LogicalId>/Properties/ControlPlaneScalingConfig/Tier'); the stack ends ROLLBACK_COMPLETE, provisions nothing, and the identical template at Tier 'standard' creates a cluster DescribeCluster reports with controlPlaneScalingConfig {tier: standard}.

Cause 2 — [error] cloudformation__eks.deploy-cfn-kro-capability-installs-crd-reads-back-then-child-and-stack-delete:
  Actual (emulator): ResourceNotFoundException 'The requested resource does not exist.' from ListAssociatedAccessPolicies(clusterName=<cluster>, principalArn=<capability role ARN>) after DescribeCapability reported the capability ACTIVE.
  Expected (AWS): 200 with associatedAccessPolicies containing policyArn 'arn:<partition>:eks::aws:cluster-access-policy/AmazonEKSKROPolicy' for that principal.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Cause 1, by hand: CreateStack with a network stack (VPC + two subnets in two zones + an EKS cluster role), then CreateStack with an AWS::EKS::Cluster whose Properties include ControlPlaneScalingConfig: {Tier: 'tier-3xl'} (a value outside the ProvisionedControlPlaneTier enum). Wait for ROLLBACK_COMPLETE, then read DescribeEvents OperationEvents for StackName=<stack id> and inspect the EventType=VALIDATION_ERROR rows: compare ValidationPath and ValidationStatusReason with AWS's Tier-path/enum wording. Then deploy the same template at Tier 'standard' and confirm the cluster is created and DescribeCluster reports controlPlaneScalingConfig {tier: standard}.
3. Cause 2, by hand: deploy a stack creating an EKS cluster plus an AWS::EKS::Capability of type KRO with its own IAM role; poll DescribeCapability to ACTIVE; call ListAssociatedAccessPolicies(clusterName=<cluster>, principalArn=<the capability's role ARN>) and observe ResourceNotFoundException instead of the AmazonEKSKROPolicy association.
4. Re-replay both check ids to confirm the fix.
