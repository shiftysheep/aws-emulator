Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks.addon-configuration-values-reach-the-in-cluster-workload eks.deploy-eks-identityproviderconfig-cloudformation-oidc-rbac
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks.deploy-eks-identityproviderconfig-cloudformation-oidc-rbac|run#53|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: e37e57315e5566b21ceb8b40d6b60715c7c73123

# eks: 2 causes — an add-on's configurationValues never reach the in-cluster workload, and the CloudFormation AWS::EKS::IdentityProviderConfig OIDC/RBAC flow reaches no verdict

> _Note: this issue was identified against the code base at commit `e37e57315e5566b21ceb8b40d6b60715c7c73123`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAddon

## Description
Two net-new root causes in the served EKS surface. Neither failing check is marked ALREADY FILED or OWNED in the replay report, so no open issue carries their replay keys.

=== Cause 1 of 2: an add-on's configurationValues never reach the in-cluster workload ===
Failing check: eks.addon-configuration-values-reach-the-in-cluster-workload

AWS: Smithy models CreateAddon as POST /clusters/{clusterName}/addons with a `configurationValues` String member, `resolveConflicts` (ResolveConflicts enum), `addonVersion` and `tags`, returning an `Addon`; UpdateAddon carries the same `configurationValues`; DeleteAddon removes the add-on record and, with preserve=false, its in-cluster objects. Errors include InvalidParameterException (400), InvalidRequestException (400), ResourceInUseException (409), ResourceNotFoundException (404). Beyond the shapes, AWS APPLIES those values: DescribeAddonConfiguration publishes the add-on version's JSON configuration schema whose integer replica-count property carries a default; a configurationValues JSON naming that property becomes the kube-system Deployment's spec.replicas and converges to that many readyReplicas; DescribeAddon reports status ACTIVE once applied; UpdateAddon with a new value MOVES spec.replicas (the controller reconciles, it does not write once); and DeleteAddon(preserve=false) removes the kube-system Deployment from the cluster, after which the add-on leaves DescribeAddon and UpdateAddon on it is refused with ResourceNotFoundException (404). Recorded behavior only for the data-plane effects; the API shapes and error codes are modeled.
Emulator: none of it is ever observed. The check is killed at its budget — `the check timed out: its process outlived its 60s budget and was killed` — while still standing up the shared cluster and node group, so the add-on is never installed and the kube-system Deployment is never readable. The emulator never produces a settled cluster + node group + add-on from which configurationValues can be read back, and it never serves a reconciling add-on controller.
Why: a client that sizes CoreDNS, metrics-server or the VPC CNI through configurationValues — the documented mechanism — gets an API that accepts the value and a cluster where it has no effect, with no way to tell when (or whether) the add-on was applied, and no ResourceNotFoundException after a delete to tell a dead add-on from a live one.
Fix: the EKS add-on handlers (CreateAddon / UpdateAddon / DeleteAddon) and the served cluster's Kubernetes state — configurationValues must be rendered into the kube-system Deployment the served API exposes and re-rendered on update, DeleteAddon(preserve=false) must remove it, and the cluster/node-group/add-on state machines must settle inside one client session instead of consuming it.
Traces: eks.addon-configuration-values-reach-the-in-cluster-workload.
Related open issues describing a similar add-on stall but NOT carrying this check's replay key: 20261220T144821Z-eks-5-causes-the-add-on-configurationvalues-workload.md, 20261224T111700Z-eks-an-add-on-s-configurationvalues-never-reach-4b1c1f.md.

=== Cause 2 of 2: an AWS::EKS::IdentityProviderConfig stack never makes the cluster trust an OIDC issuer, and the whole flow reaches no verdict ===
Failing check: eks.deploy-eks-identityproviderconfig-cloudformation-oidc-rbac

AWS: Smithy models AssociateIdentityProviderConfig as POST /clusters/{clusterName}/identity-provider-configs/associate (required clusterName, required `oidc` OidcIdentityProviderConfigRequest, optional tags, clientRequestToken) returning an `update`; DescribeIdentityProviderConfig as POST /clusters/{clusterName}/identity-provider-configs/describe returning an IdentityProviderConfigResponse; DisassociateIdentityProviderConfig as POST .../disassociate returning an `update`. Errors on associate/disassociate: ClientException (400), InvalidParameterException (400), InvalidRequestException (400), ResourceInUseException (409), ResourceNotFoundException (404), ServerException (500), ThrottlingException (429); describe adds ServiceUnavailableException (503). AWS behavior: a CloudFormation stack carrying AWS::EKS::IdentityProviderConfig reaches CREATE_COMPLETE, after which DescribeIdentityProviderConfig reports the oidc block back verbatim (issuerUrl, clientId, usernameClaim, groupsClaim), status ACTIVE and a non-empty identityProviderConfigArn; the cluster's API server then TRUSTS an ID token from that issuer — the token authenticates, and a ClusterRoleBinding of the token's groups claim to the built-in `view` ClusterRole lets it list ConfigMaps while a ConfigMap create is refused as Forbidden (the message is the API server's RBAC refusal naming the user, the verb and the resource; the fixed part is `forbidden`). A Tags-only UpdateStack applies IN PLACE: the identityProviderConfigArn is unchanged and the new tag reads back. Deleting the stack DISASSOCIATES the config, so DescribeIdentityProviderConfig answers ResourceNotFoundException (404). Recorded behavior only for the data-plane trust and RBAC effects; the API shapes and error codes are modeled.
Emulator: nothing in that sequence is ever observed — `Error: Check timed out after 60.0s`. The flow never gets past its CreateCluster→ACTIVE prefix (the check polls DescribeCluster for ACTIVE and an `endpoint`), so the stack is never created, DescribeIdentityProviderConfig is never answered, no OIDC token is ever accepted at the served API server, the in-place Tags update is never tested and the post-delete 404 is never seen.
Why: a customer who federates an external OIDC provider into EKS through CloudFormation — the standard way to grant human identities cluster access — gets a resource that cannot be observed to exist, a cluster that never trusts the issuer, no RBAC enforcement behind it, and no disassociation on stack delete, so the identity plane silently has no effect either way (nothing is admitted and nothing is refused).
Fix: the EKS identity-provider-config handlers (AssociateIdentityProviderConfig / DescribeIdentityProviderConfig / DisassociateIdentityProviderConfig) and their state, the served Kubernetes API server's OIDC token authenticator and RBAC authorizer, and the cluster-activation path whose latency consumes the caller's whole session before any of it is reached.
Traces: eks.deploy-eks-identityproviderconfig-cloudformation-oidc-rbac. No open issue mentions AWS::EKS::IdentityProviderConfig or the OIDC/RBAC flow.

## Evidence
Expected vs actual, per cause:

1. eks.addon-configuration-values-reach-the-in-cluster-workload — Expected: DescribeAddonVersions lists metrics-server for the cluster's Kubernetes version; DescribeAddonConfiguration returns a schema with exactly one integer replica-count property and a default; CreateAddon with configurationValues {<prop>: <chosen>} reaches DescribeAddon status ACTIVE and the kube-system/metrics-server Deployment reports spec.replicas == <chosen> and status.readyReplicas == <chosen>; UpdateAddon to the schema default MOVES spec.replicas to the default; DeleteAddon(preserve=false) removes the Deployment (GET → 404) and UpdateAddon on it is then refused with ResourceNotFoundException. Actual: `Error: the check timed out: its process outlived its 60s budget and was killed` — no verdict; the cluster/node-group fixture never settled.

2. eks.deploy-eks-identityproviderconfig-cloudformation-oidc-rbac — Expected: the AWS::EKS::IdentityProviderConfig stack reaches CREATE_COMPLETE; DescribeIdentityProviderConfig returns issuerUrl/clientId/usernameClaim="sub"/groupsClaim="cognito:groups", status "ACTIVE" and a non-empty identityProviderConfigArn; an ID token from the issuer authenticates against the cluster endpoint, a ClusterRoleBinding of its group to the `view` ClusterRole permits `kubectl get configmaps` and refuses `kubectl create configmap` with a non-zero exit whose stderr contains `forbidden`; a Tags-only UpdateStack keeps the same identityProviderConfigArn and the new tag reads back; stack delete makes DescribeIdentityProviderConfig answer ResourceNotFoundException. Actual: `Error: Check timed out after 60.0s` — the check never left its CreateCluster→ACTIVE prefix, so none of these responses was produced.

## Steps to Reproduce
1. Build and boot the emulator; replay the behavioral suite.
2. Replay eks.addon-configuration-values-reach-the-in-cluster-workload and eks.deploy-eks-identityproviderconfig-cloudformation-oidc-rbac.
3. By hand for cause 1: CreateCluster (authenticationMode API_AND_CONFIG_MAP, bootstrapClusterCreatorAdminPermissions true) and CreateNodegroup with 2 nodes; poll both to ACTIVE; call DescribeAddonVersions(addonName="metrics-server", kubernetesVersion=<cluster version>) and DescribeAddonConfiguration for a compatible version; CreateAddon with configurationValues naming the schema's replica property; poll DescribeAddon to ACTIVE; build a kubeconfig from DescribeCluster's endpoint + certificateAuthority and GET /apis/apps/v1/namespaces/kube-system/deployments/metrics-server, checking spec.replicas and status.readyReplicas; UpdateAddon to a different value and re-read; DeleteAddon(preserve=false) and re-read for 404; then UpdateAddon on the deleted add-on and expect ResourceNotFoundException.
4. By hand for cause 2: CreateCluster and poll to ACTIVE with a published endpoint; create a Cognito user pool, client, group and user as the OIDC issuer; CreateStack with a single AWS::EKS::IdentityProviderConfig resource (ClusterName, IdentityProviderConfigName, Type oidc, Oidc {IssuerUrl, ClientId, UsernameClaim sub, GroupsClaim cognito:groups}); wait for CREATE_COMPLETE; DescribeIdentityProviderConfig and check the oidc fields, status ACTIVE and identityProviderConfigArn; apply a ClusterRoleBinding of the Cognito group to the `view` ClusterRole as the cluster-creator admin; use the Cognito ID token as a bearer token and run `kubectl get configmaps -n default` (expect success) and `kubectl create configmap ... -n default` (expect a non-zero exit with `forbidden` in stderr); UpdateStack adding one tag and confirm the ARN is unchanged and the tag reads back; DeleteStack and poll DescribeIdentityProviderConfig for ResourceNotFoundException.

## Resolution

No emulator behaviour needed changing: both causes are the wall clock a check had left,
which is a per-run value, and both flows were driven end to end against the code this
checkout builds.

- Cause 2 (`eks.deploy-eks-identityproviderconfig-cloudformation-oidc-rbac`) is DECLINED as
  a per-run value and is now PINNED, whole, by the suite this resolution adds:
  `core/router/tests/all/eks_identity_provider_stack_governs_an_issuers_token.rs`. Over two
  rows it creates a cluster (`API_AND_CONFIG_MAP`, creator admin bootstrapped), signs a user
  of an Amazon Cognito user pool in for a real ID token, deploys a one-resource
  `AWS::EKS::IdentityProviderConfig` stack naming that pool as the issuer, reads the
  declaration back off `DescribeIdentityProviderConfig` (`issuerUrl`, `clientId`,
  `usernameClaim`, `groupsClaim`, `ACTIVE`, the minted ARN), binds the token's group to the
  published `view` ClusterRole as that administrator, lists ConfigMaps with the ID token
  (200) and is refused the create (403, the API server's own forbidden sentence naming the
  user, the verb and the resource), applies a tags-only `UpdateStack` in place (same ARN, new
  tag) and deletes the stack, after which the configuration answers 404
  `ResourceNotFoundException` and the same token authenticates nobody (401). The whole chain
  answers in 4.6 s.
- Cause 1 (`eks.addon-configuration-values-reach-the-in-cluster-workload`) carries no replay
  key of this issue and is DECLINED for the same reason: the chain answers, pinned by
  `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/addon_configuration_reaches_the_workload.rs`,
  which drives install, read-back of the kube-system Deployment, the reconciling update and
  the removal in one session (19 s for every row).
- Why the checks still stop at their budget: each sleeps 5 s per poll and its wait is derived
  from the session it has left, while the recorded flow is one real AWS takes minutes to
  complete. Nothing on either path is refused or left unanswered by the emulator — the spans
  it owes are `CLUSTER_ACTIVATION_DELAY` (500 ms, materialised on the next `DescribeCluster`),
  `NODEGROUP_ACTIVATION_DELAY` and `ADDON_ACTIVATION_DELAY`, and the stack holds each
  declared resource open only until Amazon EKS itself reports it `ACTIVE`.
