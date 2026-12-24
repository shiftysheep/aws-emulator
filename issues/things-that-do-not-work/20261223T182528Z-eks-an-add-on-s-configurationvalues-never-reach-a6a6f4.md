Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 0b4ff0775b07369588dfa130f87d5173dfc80bfa

# eks: an add-on's configurationValues never reach the in-cluster workload — the CreateAddon/UpdateAddon/DeleteAddon flow reaches no verdict (killed at its 60 s budget)

> _Note: this issue was identified against the code base at commit `0b4ff0775b07369588dfa130f87d5173dfc80bfa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
ONE root cause behind the only failing eks check that the suite report marks neither "ALREADY FILED" nor "OWNED by", so no open issue carries its replay key.

=== Cause 1 of 1: the add-on configurationValues → in-cluster workload flow never settles, so no part of the add-on lifecycle is graded ===
Failing check: eks.addon-configuration-values-reach-the-in-cluster-workload.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateAddon is POST /clusters/{clusterName}/addons with required clusterName and addonName plus addonVersion, configurationValues and resolveConflicts; UpdateAddon is POST /clusters/{clusterName}/addons/{addonName}/update and also takes configurationValues; DeleteAddon is DELETE /clusters/{clusterName}/addons/{addonName} with the preserve query member (default false); DescribeAddon is GET /clusters/{clusterName}/addons/{addonName}; DescribeAddonConfiguration is GET /addons/configuration-schemas and returns configurationSchema. All four model ResourceNotFoundException (HTTP 404). Recorded behavior for this flow: with the cluster ACTIVE and a node group ACTIVE, CreateAddon(addonName=metrics-server, addonVersion=<a version the catalogue declares compatible with the cluster's version>, configurationValues={"<the schema's own integer replica property>": N}, resolveConflicts=OVERWRITE) leaves CREATING and reaches status ACTIVE; the served Kubernetes API then exposes the kube-system Deployment metrics-server at GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server with spec.replicas == N and status.readyReplicas == N; UpdateAddon with a different configurationValues replica count returns to ACTIVE and the Deployment's spec.replicas MOVES to the new value; DeleteAddon(preserve=false) takes the add-on to not-found (DescribeAddon → ResourceNotFoundException) and removes the Deployment (the data-plane GET answers 404); and a subsequent UpdateAddon on the deleted add-on is refused with ResourceNotFoundException.
Emulator: the check reaches no verdict at all — the replay reports "Error: the check timed out: its process outlived its 60s budget and was killed". Nothing in the lifecycle is graded: not the add-on reaching ACTIVE, not spec.replicas/readyReplicas matching the configured value, not the UpdateAddon re-reconciliation, not DeleteAddon(preserve=false) removing the Deployment, not the ResourceNotFoundException on the dead add-on. Hypothesis (neither the model nor the recording states which call held the budget): the flow's prefix — adopt-or-create the shared cluster and wait for ACTIVE, then adopt-or-create the shared node group and wait for ACTIVE, then read /api/v1/nodes for at least two Ready nodes through the served Kubernetes endpoint — never settles, so the whole session is consumed before CreateAddon is ever issued.
Why:      a client that configures an EKS managed add-on through configurationValues gets no observable effect and no answer it can key off: the add-on never becomes an installed, reconfigurable, deletable workload, so Helm-style chart-value configuration, replica sizing and add-on teardown cannot be driven against the emulator at all, and any automation that creates an add-on and then polls DescribeAddon or the cluster's own Deployment hangs until its own deadline.
Fix:      the eks crate's add-on lifecycle (services/service-com-amazonaws-eks-awswesleyfrontend): the CreateAddon/UpdateAddon/DeleteAddon handlers, the add-on state machine that must leave CREATING/UPDATING promptly, and the reconciler that projects configurationValues onto the served Kubernetes kube-system Deployment (including removing it on DeleteAddon(preserve=false)); plus whatever in the cluster/node-group activation prefix does not settle inside a client session, since the flow cannot reach CreateAddon without an ACTIVE cluster, an ACTIVE node group and Ready nodes. Several OPEN issues describe this same scenario without carrying this check's replay key — most recently 20261222T032137Z-eks-an-add-on-s-configurationvalues-never-reach-5c3f5f.md, 20261221T123150Z-eks-2-causes-an-add-on-s-configurationvalues-19c3fb.md and 20261220T144821Z-eks-5-causes-the-add-on-configurationvalues-workload.md — none of which covers this check, so it is filed here and those are named rather than relied on.
Traces:   eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Suite simparity-behavioral-aws-v1: 378/441 passed (85.7%); service eks 327/359 (91%) with 32 failures, of which this is the only one marked neither "ALREADY FILED" nor "OWNED by" (one of only two such failures in the whole report).

[mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
  Error: the check timed out: its process outlived its 60s budget and was killed
  Nothing graded — no response reached an assertion.

Expected (AWS), in order:
  1. The shared cluster reads back status ACTIVE with a PEM-decodable certificateAuthority.data, and the shared node group reads back ACTIVE; GET /api/v1/nodes on the served endpoint reports >= 2 Ready nodes.
  2. DescribeAddonVersions(addonName=metrics-server, kubernetesVersion=<cluster version>) lists at least one version declaring compatibility with that cluster version, and DescribeAddonConfiguration returns a configurationSchema with exactly one integer replica-count property carrying a default.
  3. CreateAddon(configurationValues={"<that property>": N}, resolveConflicts=OVERWRITE) reaches status ACTIVE, and GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server returns 200 with spec.replicas == N and status.readyReplicas == N.
  4. UpdateAddon with the schema default returns to ACTIVE and the Deployment's spec.replicas moves to that default.
  5. DeleteAddon(preserve=false): DescribeAddon → ResourceNotFoundException, the Deployment GET → 404, and a further UpdateAddon → ResourceNotFoundException.

Actual (emulator): no step graded; the client process was killed at the 60 s budget, with the cluster/node-group/Ready-node activation prefix ahead of CreateAddon the only part that could have run.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 eks, ec2 and iam clients at it, with a VPC that has subnets in at least two availability zones.

1. Create (or adopt) a cluster with accessConfig={"authenticationMode": "API_AND_CONFIG_MAP", "bootstrapClusterCreatorAdminPermissions": true} and endpointPublicAccess=true; poll describe_cluster until status == "ACTIVE" and base64-decode certificateAuthority.data to a PEM certificate.
2. Create (or adopt) a managed node group on it with scalingConfig min/max/desired = 2, instanceTypes=["t3.medium"], amiType="AL2023_x86_64_STANDARD"; poll describe_nodegroup until ACTIVE, then GET /api/v1/nodes on the cluster endpoint and expect >= 2 Ready nodes.
3. describe_addon_versions(addonName="metrics-server", kubernetesVersion=<cluster version>) and describe_addon_configuration for a compatible version; read the schema's single integer replica property and its default.
4. create_addon(addonName="metrics-server", addonVersion=<that version>, configurationValues=json({prop: N}) with N != the default, resolveConflicts="OVERWRITE"); poll describe_addon to ACTIVE, then GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server and expect spec.replicas == N and status.readyReplicas == N.
5. update_addon with configurationValues=json({prop: default}) and expect spec.replicas to move to the default.
6. delete_addon(preserve=false) and expect describe_addon → ResourceNotFoundException, the Deployment GET → 404, and a further update_addon → ResourceNotFoundException.
Time the run: against the emulator the 60 s client session is consumed in steps 1-2 and step 4 is never reached.

Re-replay check eks.addon-configuration-values-reach-the-in-cluster-workload to confirm the fix.
