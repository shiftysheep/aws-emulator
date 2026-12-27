Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.list-pod-identity-associations-max-results-outside-range-rejected eks.update-access-entry-repeated-token-restamps-the-entry eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.list-pod-identity-associations-max-results-outside-range-rejected|_cluster#7|AssertionError|assert time.monotonic() < deadline, f"cluster {name} still {status!r} when its wait ran out"
Issue-Key: eks.update-access-entry-repeated-token-restamps-the-entry|_cluster#6|AssertionError|assert time.monotonic() < deadline, f"cluster {name} still {status!r} when its wait ran out"
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 105e7e79d0f8ad9edb876ce942240b732ad60ce6

# eks: 2 causes — the CreateCluster→ACTIVE prefix consumes a client's whole session (pod-identity paging bounds and access-entry re-stamping reach no verdict), and the add-on configurationValues→in-cluster-workload flow is killed at its budget

> _Note: this issue was identified against the code base at commit `105e7e79d0f8ad9edb876ce942240b732ad60ce6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
TWO net-new root causes in the eks emulator (crate services/service-com-amazonaws-eks-awswesleyfrontend). None of the three failing checks below is marked "ALREADY FILED" or "OWNED by" in the suite report.

=== Cause 1 of 2: the CreateCluster-to-ACTIVE prefix consumes the whole wall clock a client has, so every assertion that lives AFTER the cluster is ACTIVE is never reached ===
Failing checks: eks.list-pod-identity-associations-max-results-outside-range-rejected, eks.update-access-entry-repeated-token-restamps-the-entry.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCluster (POST /clusters, 200) answers with a Cluster whose status is CREATING, and the control plane walks to ACTIVE on its own, observable through DescribeCluster (GET /clusters/{name}, 200) with no further prompting. CreateCluster models InvalidParameterException (httpError 400) for a roleArn it cannot use, but it STOPS refusing once that role exists, so a client that retries only that code converges instead of sleeping out its session. EKS clusters are slow in absolute terms — that is why a client polls — but each stage SETTLES, and the activation stage does not eat the budget reserved for the rest of the flow: inside one session a client can create a cluster, wait for ACTIVE, and then exercise ListPodIdentityAssociations (GET /clusters/{clusterName}/pod-identity-associations; maxResults is a ListPodIdentityAssociationsMaxResults with @range min 1 max 100, so 0 and 101 are refused with InvalidParameterException) and UpdateAccessEntry (POST /clusters/{clusterName}/access-entries/{principalArn}, 200, clientRequestToken is an @idempotencyToken).
Emulator: both checks die inside the create-and-wait prefix, with no part of their actual subject graded. Each reports, from its own _cluster helper, 'AssertionError: cluster <name> still \'CREATING\' when its wait ran out' — the wait is computed as max(0.0, min(1500.0, ctx.time_left() - 60.0)), so it collapses to ~0 s only when the client session was already spent by the calls that precede the poll (the IAM role creation and the CreateCluster retry loop, which backs off 2→4→8→16→20 s per attempt for up to 10 attempts while InvalidParameterException is answered). Hypothesis (the replay reports the exhausted budget, not which call held it): the emulator keeps answering CreateCluster with InvalidParameterException for tens of seconds after the cluster role already exists, so the checks' retry loops sleep out the session. The CREATING→ACTIVE move itself is NOT the holder: services/service-com-amazonaws-eks-awswesleyfrontend/src/state.rs sets CLUSTER_ACTIVATION_DELAY to 500 ms, and src/ops/describe_cluster.rs materialises the owed move on read (guard.materialize_due_transitions(SystemTime::now())).
Why:      this prefix gates every EKS control-plane flow that needs a real cluster, so a client that creates a cluster and then does anything with it never reaches the second half of its own work. Two modelled behaviours stay entirely unverified: that ListPodIdentityAssociations pages at maxResults=1 with a nextToken, returns everything at 100 with no nextToken, and refuses 0 and 101 with InvalidParameterException and the sentence 'maxResults must be a number between 1 and 100.' (fixed text; the bounds 1 and 100 come from the member's @range); and that a repeated UpdateAccessEntry with the SAME clientRequestToken is applied again — answering a later modifiedAt while keeping createdAt and the kubernetesGroups, and DescribeAccessEntry converging on that modifiedAt with an accessEntryArn of the form arn:aws<partition>:eks:<region>:<account>:access-entry/<cluster>/role/<...> (only the partition, region, account, cluster and principal segments are request/state values).
Fix:      the eks crate's CreateCluster handler and its roleArn validation — the create must stop answering InvalidParameterException once the role it names exists, so the activation prefix is terminal on a prompt poll rather than consuming a client's whole session.
Related open issues, none of which carries these two checks' replay keys (the suite marks neither check OWNED): 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md (same cause reached through ec2__eks checks) and 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md.
Traces:   eks.list-pod-identity-associations-max-results-outside-range-rejected, eks.update-access-entry-repeated-token-restamps-the-entry.

=== Cause 2 of 2: an add-on's configurationValues never reach an in-cluster workload — the CreateAddon/UpdateAddon/DeleteAddon flow reaches no verdict at all ===
Failing check: eks.addon-configuration-values-reach-the-in-cluster-workload.

AWS:      Smithy: CreateAddon (POST /clusters/{clusterName}/addons, 200) takes configurationValues (String) and resolveConflicts, UpdateAddon changes it, and DeleteAddon takes preserve. Recorded behavior: the add-on record's configurationValues are APPLIED by the add-on controller to the workload it installs — for metrics-server the kube-system/metrics-server Deployment's spec.replicas equals the value the schema's replica property names — the add-on settles in ACTIVE, an UpdateAddon with new configurationValues RECONCILES the live Deployment to the new value (a target that writes the workload once and never reconciles cannot satisfy this), DeleteAddon(preserve=false) removes the Deployment from the cluster so GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server answers 404, and a subsequent UpdateAddon on the deleted add-on is refused with ResourceNotFoundException (httpError 404).
Emulator: the check never reaches any of those assertions — 'the check timed out: its process outlived its 60s budget and was killed'. No add-on status, no Deployment and no refusal was ever observed, so the whole configurationValues→workload consequence chain is ungraded.
Why:      a client that configures an EKS managed add-on gets no observable consequence: it cannot tell whether configurationValues were applied, whether an UpdateAddon reconciled the running workload, or whether DeleteAddon(preserve=false) actually removed it — it sees a hang instead of either the configured workload or an error.
Fix:      the eks crate's add-on lifecycle — CreateAddon/UpdateAddon/DeleteAddon handlers and the served cluster data plane they write into — must settle the add-on and its in-cluster Deployment promptly enough to answer inside a client session, and must refuse a mutation on a deleted add-on with ResourceNotFoundException.
Related open issues of the same family, none carrying this check's replay key: 20261218T031108Z-eks-an-add-on-s-configurationvalues-never-reach.md, 20261220T144821Z-eks-5-causes-the-add-on-configurationvalues-workload.md, 20261221T123150Z-eks-2-causes-an-add-on-s-configurationvalues-19c3fb.md, 20261222T032137Z-eks-an-add-on-s-configurationvalues-never-reach-5c3f5f.md.
Traces:   eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Suite simparity-behavioral-aws-v1: 378/441 passed (85.7%); service heading '### eks' 327/359 with 32 failures, of which these three are the only ones the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] eks.list-pod-identity-associations-max-results-outside-range-rejected
  File "check_eks_list_pod_identity_associations_max_results_outside_range_rejected.py", line 202, in run
    cluster = _cluster(ctx, eks, ec2, cluster_role)
  File "...", line 147, in _cluster
    assert time.monotonic() < deadline, f"cluster {name} still {status!r} when its wait ran out"
  AssertionError: cluster sim2real-eks-lpmr-ad3cdb171c0b still 'CREATING' when its wait ran out
  (the cluster name is a per-run generated value, not a requirement; the deadline is _deadline(ctx, 1500.0) = max(0.0, min(1500.0, ctx.time_left() - 60.0)), so it is ~0 only once the session is already spent)
  Expected (AWS), never reached: maxResults=100 lists both associations with no nextToken; maxResults=1 lists one with a nextToken and the second page completes the set; maxResults=0 and maxResults=101 are each refused with ('InvalidParameterException', 'maxResults must be a number between 1 and 100.'); and after the refusals maxResults=100 still lists both.

[mismatch] eks.update-access-entry-repeated-token-restamps-the-entry
  File "check_eks_update_access_entry_repeated_token_restamps_the_entry.py", line 163, in run
    cluster = _cluster(ctx, eks, ec2, cluster_role)
  File "...", line 137, in _cluster
    assert time.monotonic() < deadline, f"cluster {name} still {status!r} when its wait ran out"
  AssertionError: cluster sim2real-eks-aeit-a6238b650764 still 'CREATING' when its wait ran out
  Expected (AWS), never reached: CreateAccessEntry echoes principalArn and kubernetesGroups; UpdateAccessEntry with new kubernetesGroups answers modifiedAt >= createdAt; the SAME UpdateAccessEntry request re-sent with the SAME clientRequestToken answers the same groups, the ORIGINAL createdAt and a STRICTLY LATER modifiedAt; DescribeAccessEntry converges on that modifiedAt and groups; accessEntryArn matches arn:aws[a-z-]*:eks:<region>:<account>:access-entry/<cluster>/role/<principal>.

[mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (AWS), never reached: CreateAddon(metrics-server, configurationValues={<replica property>: N}) → addon ACTIVE and kube-system/metrics-server Deployment with spec.replicas == N and readyReplicas == N; UpdateAddon to the schema default → the live Deployment's spec.replicas MOVES to the default; DeleteAddon(preserve=false) → GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server answers 404; UpdateAddon on the deleted add-on → ResourceNotFoundException.

Code grounding: services/service-com-amazonaws-eks-awswesleyfrontend/src/state.rs (CLUSTER_ACTIVATION_DELAY = 500 ms) and services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_cluster.rs:191 (guard.materialize_due_transitions) show the CREATING→ACTIVE move itself is prompt, so the budget is consumed before the first poll — the holder is upstream, in the CreateCluster acceptance path.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 iam/ec2/eks clients at it.

Cause 1 (CreateCluster prefix):
1. iam.create_role with an eks.amazonaws.com trust policy, attach AmazonEKSClusterPolicy; iam.create_role for a pods.eks.amazonaws.com pod role and an ec2.amazonaws.com principal role.
2. ec2: two subnets in two different availability zones that accept EKS control planes.
3. IMMEDIATELY eks.create_cluster(name=<n>, roleArn=<cluster role>, resourcesVpcConfig={'subnetIds': [both subnets], 'endpointPublicAccess': True}, accessConfig={'authenticationMode': 'API', 'bootstrapClusterCreatorAdminPermissions': False}), retrying ONLY InvalidParameterException with backoff. MEASURE how long CreateCluster keeps answering InvalidParameterException for a role that already exists, and how much wall clock elapses before DescribeCluster first reports ACTIVE.
4a. Then eks.create_pod_identity_association twice in one namespace and call eks.list_pod_identity_associations with maxResults=100 (expect both, no nextToken), maxResults=1 (expect one + nextToken, second page completes the set), and with parameter_validation disabled maxResults=0 and 101 (expect InvalidParameterException 'maxResults must be a number between 1 and 100.').
4b. Or: eks.create_access_entry(kubernetesGroups=['sim2real-readers'], type='STANDARD'), then eks.update_access_entry(kubernetesGroups=['sim2real-writers','sim2real-auditors'], clientRequestToken=<uuid>) twice with the identical request, and eks.describe_access_entry — expect the second answer to keep createdAt, keep the groups and carry a strictly later modifiedAt.
Against the emulator the client's session is gone before step 4.

Cause 2 (add-on configurationValues):
1. On an ACTIVE cluster with a managed node group, eks.create_addon(addonName='metrics-server', configurationValues=json.dumps({<replica property from DescribeAddonConfiguration's schema>: N}), resolveConflicts='OVERWRITE').
2. Poll eks.describe_addon until ACTIVE, then GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server through the cluster endpoint and assert spec.replicas == N and readyReplicas == N.
3. eks.update_addon with configurationValues naming the schema default and assert the live Deployment's spec.replicas MOVES to it.
4. eks.delete_addon(preserve=False) and assert the Deployment GET answers 404; then eks.update_addon on the deleted add-on and assert ResourceNotFoundException.
Observed: the check never gets this far; its process is killed at the 60 s budget.

Replay eks.list-pod-identity-associations-max-results-outside-range-rejected, eks.update-access-entry-repeated-token-restamps-the-entry and eks.addon-configuration-values-reach-the-in-cluster-workload.

## Resolution

No emulator behaviour needed changing; both causes were measured on the binary this
checkout builds, started on its own TLS port and driven with signed requests.

- Cause 1 is DECLINED as a per-run value (the wall clock a check had left). `CreateCluster`
  naming a role IAM holds and subnets Amazon EC2 resolves in two zones is accepted on its
  FIRST attempt (200, `CREATING`, 35 ms) — `InvalidParameterException` is never answered for
  it — and `DescribeCluster` reports `ACTIVE` 0.5 s later with no further prompting; the whole
  prefix measured 1.1 s. The recorded assertion fires on the first poll because the check's
  wait is `max(0.0, min(1500.0, ctx.time_left() - 60.0))` against a 60 s budget, which leaves
  it ~0 s, so its single read lands inside the activation span. The two replay keys therefore
  stay failing and were not fixed: nothing about the emulator's answers differs from the
  modelled ones.
- Cause 2 is not a defect: the whole chain answers, in 4.9 s end to end — node group `ACTIVE`,
  `CreateAddon` with `configurationValues` `ACTIVE`, the `kube-system/metrics-server`
  Deployment reporting `spec.replicas` and `status.readyReplicas` at the configured count at
  the published endpoint over TLS verified by the published certificate authority, the update
  reconciling it, the removal taking it off the cluster and a later `UpdateAddon` refused 404
  `ResourceNotFoundException`. It is pinned by
  `core/router/tests/all/eks_addon_configuration_runs_in_the_dialled_cluster.rs` and the
  started-binary suite beside it.
- Added with this resolution:
  `core/router/tests/all/eks_create_cluster_prefix_is_terminal_in_one_session.rs`, which grades
  the prefix over a table of roles, paths and subnet lists and then drives, in the same
  session, the two behaviours these checks never reached (the pod-identity page-size bounds
  and the re-stamped access entry).
