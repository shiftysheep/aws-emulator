Issue-Source: trace-sweep-divergence
Issue-Trace: eks-access-entry-standard-lifecycle-with-namespace-policy
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eks-access-entry-standard-lifecycle-with-namespace-policy
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|ListAccessEntries|2xx->2xx|$.accessEntries[*]
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 300feb49c350b7cd891abab1f21ce7efc1a91acf

# eks: ListAccessEntries omits the cluster's AWSServiceRoleForAmazonEKS access entry

> _Note: this issue was identified against the code base at commit `300feb49c350b7cd891abab1f21ce7efc1a91acf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccessEntries

## Description
ONE net-new wire cause in the eks surface. Number of causes to close before submitting: 1.

AWS:      Smithy com.amazonaws.eks#ListAccessEntries is GET /clusters/{clusterName}/access-entries -> 200 {accessEntries: StringList, nextToken}, paginated over accessEntries, erroring InvalidParameterException/InvalidRequestException (400), ResourceNotFoundException (404), ServerException (500). Each element is an access entry's principalArn (com.amazonaws.eks#AccessEntry.principalArn: 'The ARN of the IAM principal for the access entry'). Which entries a cluster holds is recorded behavior only (no model trait states it): the recording shows that a cluster created with the access-entry authentication mode holds, besides the entries the client creates, an entry for the EKS service-linked role, arn:aws:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS, and that the listing is ordered (the service-linked-role ARN sorts ahead of a role under role/<name>). The requirement is the SET of principal ARNs the cluster holds — the account id and the client-created role names are request/state values, not part of the requirement.
Emulator:  the replayed ListAccessEntries answers 200 with the right status and shape, but the service-linked-role principal is absent from accessEntries: the expected element at index 0 is reported 'missing' and the element the emulator serves at that index is the client-created probe role instead (this run: expected 'arn:aws:iam::000000000000:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS', got 'arn:aws:iam::000000000000:role/sim2real-probe-eks-ae-ae8ac31b'). The cluster's seeded access-entry collection therefore contains only the entries a client created.
Why:      the listing is what every onboarding script and every access audit enumerates. A client that iterates the result to DescribeAccessEntry each principal, to prove which principals can reach the cluster, or to delete every entry on teardown, sees a cluster that is missing a principal AWS does grant, and any count-based assertion is off by one in the opposite direction from AWS. It also silently changes the first page of a paginated enumeration.
Fix:      the eks crate's cluster-creation state (services/service-com-amazonaws-eks-awswesleyfrontend) — the access-entry collection seeded at CreateCluster, and the ListAccessEntries projection and ordering over it. NOTE the conflict a fixer must resolve: open issue 20261222T002908Z-eks-5-causes-the-cluster-s-oidc-issuer.md cause 2 asserts, from the behavioral corpus, that the AWSServiceRoleForAmazonEKS entry must NOT be listed on an API_AND_CONFIG_MAP cluster created with bootstrapClusterCreatorAdminPermissions; this wire recording shows it present on the access-entry cluster exercised here. Whichever rule the fix adopts, it must satisfy both the recorded wire response and that check rather than toggling the entry on or off unconditionally; that issue does not carry this step's replay key (the replay reports owned_by=[] for this cluster), so it is filed here rather than left unrun.
Traces:   eks-access-entry-standard-lifecycle-with-namespace-policy#task#13 and the same cluster's #task#22 (2 affected steps).

## Evidence
Wire replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 684/780 steps passed (87.7%), 96 mismatched, 7 divergence clusters; emulator_up=true. This cluster reports stub_path='' and owned_by=[].

[mismatch] service=eks ListAccessEntries, status 200 -> 200, key $.accessEntries[0]
  fixture eks-access-entry-standard-lifecycle-with-namespace-policy, step task#13 (divergence_key service=eks|ListAccessEntries|status=200->200|keys=$.accessEntries[0]; affected_count 2, the other member being #task#22)
  detail: "$.accessEntries[0]: missing (expected 'arn:aws:iam::000000000000:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS', got 'arn:aws:iam::000000000000:role/sim2real-probe-eks-ae-ae8ac31b')"
  Expected (AWS): accessEntries contains the EKS service-linked-role principal arn:aws:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS alongside the client-created entries, ordered ahead of the role/<name> principal. Actual: only the client-created principal is listed. The account id (000000000000) and the generated probe role name are this run's values; the requirement is the presence of the service-linked-role principal in the set.

This is not a runner artefact: it is a served 200 response body whose list omits a member the recording shows, with no transport, DNS or tooling failure involved.

## Steps to Reproduce
Boot the emulator from this checkout and point a boto3 eks client at it.
1. Create a cluster with the access-entry authentication mode and poll it to ACTIVE.
2. eks.create_access_entry(clusterName=<n>, principalArn=<a role you create>, ...) as the fixture does, then eks.list_access_entries(clusterName=<n>).
3. Expect accessEntries to contain the EKS service-linked-role principal arn:aws:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS in addition to the created principal, with the service-linked-role ARN first; observe only the created principal.
4. Re-replay fixture eks-access-entry-standard-lifecycle-with-namespace-policy steps task#13 and task#22 to confirm the fix, and re-run the behavioral check eks.ekscc-list-access-entries-on-config-map-cluster-rejected named in the Fix note so the two rules are reconciled rather than traded.
