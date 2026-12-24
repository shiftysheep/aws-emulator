Issue-Source: trace-sweep-divergence
Issue-Trace: eks-catalog-list-access-policies
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eks-catalog-list-access-policies
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|ListAccessPolicies|2xx->2xx|$.accessPolicies[arn="arn:aws:eks::aws:cluster-access-policy/AmazonSagemakerHyperpodComputeConfigurationAdminPolicy"]
Issue-Key: eks|ListAccessPolicies|2xx->2xx|$.accessPolicies[arn="arn:aws:eks::aws:cluster-access-policy/AmazonSagemakerHyperpodComputeConfigurationPolicy"]
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 942b98dfc0f40e999d61621659ed6f0246a1311c

# eks ListAccessPolicies omits the SageMaker HyperPod cluster-access-policy rows

> _Note: this issue was identified against the code base at commit `942b98dfc0f40e999d61621659ed6f0246a1311c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccessPolicies

## Description
Cause 1 of 1 — ListAccessPolicies returns an incomplete managed access-policy catalog.
AWS: Smithy: ListAccessPolicies returns accessPolicies, a list of AccessPolicy {name, arn}; the operation takes no selector beyond paging, so a single unpaged call must return the service's whole managed catalog. The contents of that catalog are recorded behavior only (the model enumerates no policy names): the recording shows HTTP 200 whose accessPolicies list includes, among the others the emulator does serve, two SageMaker HyperPod rows — a compute-configuration admin policy and a compute-configuration policy — each with name equal to the policy's name and arn of the form 'arn:aws:eks::aws:cluster-access-policy/<name>' (partition-qualified, account-less, as the recording shows for every row).
Emulator: HTTP 200, but both of those rows are absent from accessPolicies; every other recorded row is present, so the response is a strict subset of AWS's catalog.
Why: ListAccessPolicies is the discovery call a client makes before AssociateAccessPolicy — the ARN it associates is taken from this list. A client that enumerates the catalog to pick a HyperPod compute-configuration policy finds no candidate and either fails outright or falls back to a different, more permissive policy; a conformance check that asserts the catalog is complete fails. Nothing else in the API exposes these ARNs, so the gap is unrecoverable from the client side.
Fix: the seeded managed access-policy catalog in the EKS service state that backs ListAccessPolicies (and that AssociateAccessPolicy validates its policyArn against) — the two SageMaker HyperPod compute-configuration policies must be seeded alongside the rest.
Traces: eks-catalog-list-access-policies#task#1.

Related but not covering: the open issue 20261209T003343Z-eks-catalog-reads-omit-and-mis-render-published.md covers omitted/mis-rendered rows in the add-on, cluster-version and add-on-configuration catalogs (DescribeAddonVersions, DescribeClusterVersions, DescribeAddonConfiguration) and owns those replay keys. It does not cover the access-policy catalog or ListAccessPolicies, so this cause is filed separately.

## Evidence
eks-catalog-list-access-policies#task#1, operation ListAccessPolicies: expected status 200, got 200 — the divergence is in the body.

$.accessPolicies[arn="arn:aws:eks::aws:cluster-access-policy/AmazonSagemakerHyperpodComputeConfigurationAdminPolicy"]: missing — expected {'name': 'AmazonSagemakerHyperpodComputeConfigurationAdminPolicy', 'arn': 'arn:aws:eks::aws:cluster-access-policy/AmazonSagemakerHyperpodComputeConfigurationAdminPolicy'}, got None.
$.accessPolicies[arn="arn:aws:eks::aws:cluster-access-policy/AmazonSagemakerHyperpodComputeConfigurationPolicy"]: missing — expected {'name': 'AmazonSagemakerHyperpodComputeConfigurationPolicy', 'arn': 'arn:aws:eks::aws:cluster-access-policy/AmazonSagemakerHyperpodComputeConfigurationPolicy'}, got None.

No other accessPolicies entry diverged, so the catalog is complete apart from these two rows.

Model grounding (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json): ListAccessPolicies GET /access-policies -> {accessPolicies: AccessPoliciesList, nextToken}; AccessPolicy is a structure of {name: String, arn: String}.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. GET /access-policies (eks ListAccessPolicies) with no maxResults, following nextToken to exhaustion.
3. Search the returned accessPolicies for arn 'arn:aws:eks::aws:cluster-access-policy/AmazonSagemakerHyperpodComputeConfigurationAdminPolicy' and for '.../AmazonSagemakerHyperpodComputeConfigurationPolicy'.
4. Neither row is present; AWS's recorded catalog contains both.
