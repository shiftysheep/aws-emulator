Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels ec2__eks.update-cluster-config-partial-auto-mode-rejected
Issue-Key: ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels|_eks_template#26|AssertionError|assert len(found) == 1, (
Issue-Key: ec2__eks.update-cluster-config-partial-auto-mode-rejected|run#48|AssertionError|assert got == ("InvalidParameterException", _NO_UPDATE_TYPE), (
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# ec2__eks: 2 net-new causes — no EKS-tagged launch template for a managed node group, and the wrong refusal message for a partial Auto Mode update

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Two net-new root causes on the EKS/EC2 boundary. Neither check is marked ALREADY FILED or OWNED in the suite report; the open issue 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md covers the node group's INSTANCES and the EC2 tag-value filter, and 20261229T170903Z-ec2-eks-updateclusterconfig-looks-the-cluster-up-before.md covers UpdateClusterConfig's lookup order — not the causes below.

Cause 1 of 2: CreateNodegroup without a launchTemplate creates no EKS-owned, EKS-tagged launch template in EC2.
AWS: Smithy models CreateNodegroup with an optional launchTemplate (LaunchTemplateSpecification). When it is omitted, EKS creates the launch template for the node group itself in the caller's account and tags it eks:cluster-name=<clusterName> and eks:nodegroup-name=<nodegroupName>; its default version's UserData carries the node's --node-labels (the eks.amazonaws.com/* labels) and an ImageId for the amiType. The template is therefore discoverable with EC2 DescribeLaunchTemplates filtered on tag:eks:cluster-name and tag:eks:nodegroup-name.
Emulator: that filtered DescribeLaunchTemplates returns zero templates for a node group created without one ("expected one launch template tagged for node group <ng>, found 0"), so neither the template, its tags, nor the user-data labels exist. Hypothesis: either no launch template is materialised for an EKS-managed node group, or it is created without the two eks: tags that make it discoverable.
Why: a client that inspects how its nodes are configured — the AMI, the bootstrap user data, the node labels EKS injects — finds nothing in EC2, and any automation that locates the EKS-made template by those tags (node-label audits, template version pinning) fails.
Fix: the CreateNodegroup handler's state — materialise the node group's launch template in EC2 with the eks:cluster-name / eks:nodegroup-name tags and user data carrying the node labels.
Traces: ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels.

Cause 2 of 2: a partial EKS Auto Mode UpdateClusterConfig is refused with the wrong message.
AWS: Smithy models UpdateClusterConfig with computeConfig, storageConfig and kubernetesNetworkConfig and InvalidParameterException (400). Sending only part of the Auto Mode trio (computeConfig alone, or computeConfig + storageConfig without elasticLoadBalancing) is not recognised as an Auto Mode change at all, so it is refused InvalidParameterException with the message "The type for cluster update was not provided." — fixed text, no variable parts. Only the complete trio is read as an Auto Mode change, which is then refused on the cluster's state with InvalidRequestException "Cannot modify EKS Auto Mode configuration. Auto Mode is not enabled on this cluster."
Emulator: the partial update is refused with the right code, InvalidParameterException, but the message "For EKS Auto Mode, please ensure that all required configs, including computeConfig, kubernetesNetworkConfig, and blockStorage are all either fully enabled or fully disabled." — that is AWS's wording for a different rule, not for an update whose type could not be determined.
Why: clients and SDK/CFN handlers match on the message to distinguish "no update type" from an Auto Mode consistency violation; the substituted message misroutes that branch and misleads anyone reading the error.
Fix: the UpdateClusterConfig handler's validation — an input that names no recognised update type must answer "The type for cluster update was not provided."
Traces: ec2__eks.update-cluster-config-partial-auto-mode-rejected.

## Evidence
Cause 1 — ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels: "AssertionError: expected one launch template tagged for node group sim2real-ng-plain-<id>, found 0", from ec2.describe_launch_templates(Filters=[{'Name': 'tag:eks:cluster-name', ...}, {'Name': 'tag:eks:nodegroup-name', ...}]) (the names are per-run values).
Cause 2 — ec2__eks.update-cluster-config-partial-auto-mode-rejected: "AssertionError: enabling compute alone was answered ('InvalidParameterException', 'For EKS Auto Mode, please ensure that all required configs, including computeConfig, kubernetesNetworkConfig, and blockStorage are all either fully enabled or fully disabled.')"; expected ('InvalidParameterException', 'The type for cluster update was not provided.').

## Steps to Reproduce
Cause 1: CreateCluster, wait ACTIVE, CreateNodegroup(clusterName, nodegroupName, subnets, nodeRole) with NO launchTemplate; then ec2.DescribeLaunchTemplates with Filters tag:eks:cluster-name=<cluster> and tag:eks:nodegroup-name=<nodegroup> → 0 templates (AWS: exactly 1, whose $Default version's UserData contains the eks.amazonaws.com node labels).
Cause 2: on an ACTIVE non-Auto-Mode cluster call UpdateClusterConfig(name, computeConfig={'enabled': True}) → InvalidParameterException with the "please ensure that all required configs" message; AWS answers InvalidParameterException "The type for cluster update was not provided.". Same for computeConfig + storageConfig.blockStorage without kubernetesNetworkConfig.elasticLoadBalancing.
