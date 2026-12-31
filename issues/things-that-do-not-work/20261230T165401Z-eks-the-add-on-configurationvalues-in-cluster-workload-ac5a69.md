Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 3e389c02bd8b85b3a0856e09e45c3317a53e8481

# eks: the add-on configurationValues → in-cluster workload flow still reaches no verdict — CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon never settle inside a client session

> _Note: this issue was identified against the code base at commit `3e389c02bd8b85b3a0856e09e45c3317a53e8481`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
One net-new root cause in the `eks` emulator, grounded in the only failing behavioral check in this run that is neither marked ALREADY FILED nor OWNED by an open issue. Several open issues describe the same surface but do NOT carry this check's replay key, so they do not cover it; this issue names them so a fixer can close the family together: 20261229T232703Z-eks-2-causes-an-add-on-s-configurationvalues--r2.md (its Issue-Key binds the HPA check, not this one), 20261230T150920Z-eks-the-add-on-configurationvalues-in-cluster-workload-b1969d.md, 20261230T111537Z-eks-an-add-on-s-configurationvalues-never-reach--r3.md, 20261230T050818Z-eks-the-add-on-configurationvalues-in-cluster-workload.md, 20261229T170903Z-eks-2-net-new-causes-the-add-on-10d2f7.md, 20261228T050623Z-eks-4-net-new-causes-the-published-oidc.md, 20261227T033547Z-eks-2-causes-a-cluster-created-with-accessconfig.md, 20261226T140521Z-eks-an-add-on-s-configurationvalues-never-reach-db61fa.md, 20261226T073425Z-eks-an-add-on-s-configurationvalues-never-reach-0f8c43.md, 20261220T035535Z-eks-3-causes-the-add-on-configurationvalues-flow.md.

Cause 1 of 1: an add-on's `configurationValues` never reach the in-cluster workload — the whole CreateAddon → DescribeAddon → in-cluster read → UpdateAddon → DeleteAddon data-plane flow reaches no verdict inside a client session.
Failing check id: eks.addon-configuration-values-reach-the-in-cluster-workload
AWS: Smithy (com-amazonaws-eks-awswesleyfrontend) — CreateAddon POST /clusters/{clusterName}/addons takes `configurationValues: String` (plus addonName required, addonVersion, resolveConflicts, tags) and returns `addon: Addon`; DescribeAddon GET /clusters/{clusterName}/addons/{addonName} returns `addon` with its `status`; UpdateAddon POST /clusters/{clusterName}/addons/{addonName}/update takes `configurationValues` + `resolveConflicts` and returns `update: Update`; DeleteAddon DELETE /clusters/{clusterName}/addons/{addonName} with httpQuery `preserve` (default false); all four model ResourceNotFoundException (404). On AWS the add-on controller applies the JSON in `configurationValues` against the schema DescribeAddonConfiguration publishes for that addonVersion, so the schema's own integer replica-count property becomes the kube-system/metrics-server Deployment's `spec.replicas` and converges to that many `status.readyReplicas`; the add-on leaves CREATING for ACTIVE; an UpdateAddon with a different value RECONCILES the live Deployment (it is not a one-shot write); DeleteAddon(preserve=false) removes the Deployment from the cluster, so a later GET of /apis/apps/v1/namespaces/kube-system/deployments/metrics-server returns 404; and a subsequent UpdateAddon on the deleted add-on is refused with error code `ResourceNotFoundException` at HTTP 404. The recording shows this full sequence completing.
Emulator: the check is killed at its replay budget — "the check timed out: its process outlived its 60s budget and was killed" — with no assertion ever graded. The session never gets past the shared cluster/node-group fixture prefix and the first served Kubernetes read, so neither the add-on reconciliation nor the Deployment it is supposed to write, nor the post-delete refusal, is ever observable.
Why: a client that installs a managed add-on with configurationValues, waits for ACTIVE and then reads the resulting Kubernetes object gets no workload at all; nothing it configures takes effect and nothing it deletes is cleaned out of the cluster. Tooling that drives an add-on and then verifies the in-cluster object (Helm/CDK/eksctl-style) hangs instead of converging, and cannot distinguish a refusal from a hang.
Fix: the add-on handlers (CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon) and the state backing them must drive the served Kubernetes data plane — CreateAddon must materialise the add-on's Deployment from configurationValues and settle status CREATING→ACTIVE promptly, UpdateAddon must reconcile the existing object, DeleteAddon(preserve=false) must remove it and make later mutations ResourceNotFoundException (404) — and the cluster/node-group fixture prefix (CreateCluster→ACTIVE, CreateNodegroup→ACTIVE with Ready nodes) must settle fast enough that a client session reaches these calls at all.
Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.

## Evidence
Suite report, service heading `### eks` (399/459 overall, eks 333/360):

[mismatch] eks.addon-configuration-values-reach-the-in-cluster-workload
  Error: the check timed out: its process outlived its 60s budget and was killed

  Expected (AWS): DescribeAddonVersions(addonName=metrics-server, kubernetesVersion=<cluster version>) lists a compatible version → DescribeAddonConfiguration publishes a schema with exactly one integer replica-count property and a default → CreateAddon(configurationValues={"<that property>": N}, resolveConflicts=OVERWRITE) → DescribeAddon reaches status ACTIVE → GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server returns 200 with spec.replicas == N and status.readyReplicas == N → UpdateAddon(configurationValues={"<that property>": <schema default>}) returns an Update, DescribeAddon settles back to ACTIVE and the live Deployment's spec.replicas MOVES to the schema default → DeleteAddon(preserve=false) → DescribeAddon 404 ResourceNotFoundException and the Deployment GET returns 404 → a later UpdateAddon on the deleted add-on is refused with error code ResourceNotFoundException at HTTP 404.
  Actual (emulator): no assertion graded at all; the process is killed at its 60 s budget, so none of CreateAddon/DescribeAddon/UpdateAddon/DeleteAddon nor the in-cluster Deployment read produce an observable result.

This check is listed under `### eks` and is the only failing check in the run marked neither ALREADY FILED nor OWNED by an open issue — the similar open issues listed in the description carry other checks' replay keys.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a client session at it (region/credentials from the harness).
2. Adopt-or-create the shared EKS fixture: CreateCluster (name sim2real-ga-eks-shr, cluster role with AmazonEKSClusterPolicy, subnets in >= 2 supported AZs, accessConfig.authenticationMode=API_AND_CONFIG_MAP, bootstrapClusterCreatorAdminPermissions=true) and poll DescribeCluster to ACTIVE; CreateNodegroup (shared-ng, scalingConfig min/max/desired = 2, t3.medium, AL2023_x86_64_STANDARD) and poll DescribeNodegroup to ACTIVE.
3. DescribeAddonVersions(addonName=metrics-server, kubernetesVersion=<cluster.version>) and pick a version declaring compatibility with that cluster version; DescribeAddonConfiguration(addonName=metrics-server, addonVersion=<that version>) and read the single integer replica-count property and its default.
4. Through the cluster endpoint (bearer token = presigned STS GetCallerIdentity with x-k8s-aws-id), GET /api/v1/nodes and confirm >= 2 Ready nodes; GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server and confirm 404 before the install.
5. CreateAddon(clusterName=<cluster>, addonName=metrics-server, addonVersion=<chosen>, configurationValues={"<replica property>": N} where N differs from the schema default, resolveConflicts=OVERWRITE); poll DescribeAddon until it leaves CREATING; GET the kube-system/metrics-server Deployment and check spec.replicas == N and status.readyReplicas == N.
6. UpdateAddon with configurationValues set to the schema default, poll DescribeAddon back to ACTIVE, and re-read the Deployment expecting spec.replicas to have MOVED.
7. DeleteAddon(preserve=false); poll DescribeAddon to ResourceNotFoundException; re-read the Deployment expecting 404; re-issue UpdateAddon and expect error code ResourceNotFoundException at HTTP 404.
8. Observe that the session never reaches a result inside its budget and the check is killed with no verdict. Replay eks.addon-configuration-values-reach-the-in-cluster-workload to confirm a fix.
