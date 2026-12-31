Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eks__iam.ack-capability-disabled-services-list-replaces-and-gates-crds
Issue-Key: eks__iam.ack-capability-disabled-services-list-replaces-and-gates-crds|_crds#23|AssertionError|assert r.returncode == 0, f"kubectl get crd failed: {r.stderr[-400:]}"
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: f6fe29250242dfd9fce32873300f4d713820e8d5

# eks__iam: an ACK capability reaches ACTIVE but installs no CRDs — the served Kubernetes API has no customresourcedefinitions resource type at all

> _Note: this issue was identified against the code base at commit `f6fe29250242dfd9fce32873300f4d713820e8d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCapability

## Description
Cause 1 of 1: an EKS ACK capability is accepted, reaches ACTIVE and reads back its configuration correctly, but the capability never materialises in the cluster: the Kubernetes API the emulator serves for that cluster does not expose the CustomResourceDefinition resource type (apiextensions.k8s.io/v1 customresourcedefinitions) at all, so neither the enabled services' CRDs nor the gating of ack.disabledServices can be observed. Failing check: eks__iam.ack-capability-disabled-services-list-replaces-and-gates-crds.

AWS: Smithy (com.amazonaws.eks): CreateCapability POST /clusters/{clusterName}/capabilities, required members capabilityName, type (CapabilityType enum = ACK | KRO | ARGOCD), roleArn, deletePropagationPolicy; optional configuration (CapabilityConfigurationRequest, member ack -> AckConfigRequest). UpdateCapability POST /clusters/{clusterName}/capabilities/{capabilityName} takes configuration (UpdateCapabilityConfiguration). Capability.status is a CapabilityStatus enum documented as 'ACTIVE – The capability is running and available.' An ACK capability whose status is ACTIVE therefore means the ACK service controllers are installed and running in the cluster; per the EKS user guide for the ACK capability (https://docs.aws.amazon.com/eks/latest/userguide/create-ack-capability.html) each enabled service's controller registers its CRDs under <plural>.<service>.services.k8s.aws (for example buckets.s3.services.k8s.aws, queues.sqs.services.k8s.aws), and ack.disabledServices names the services whose controllers — and therefore whose CRDs — are NOT installed. Reading those CRDs back is a plain Kubernetes API read: GET /apis/apiextensions.k8s.io/v1/customresourcedefinitions, which every EKS cluster serves whether or not any CRD exists (an empty cluster answers 200 with an empty items list, never 'no such resource type').

Emulator: the control-plane half of the flow is fine — CreateCluster/DescribeCluster reach ACTIVE, CreateCapability(type=ACK, configuration={ack:{disabledServices:[s3,sqs]}}) is accepted, DescribeCapability settles on ACTIVE and reads the list back as ['s3','sqs'], and ListAccessEntries contains the capability role's access entry. The flow then dies on the first read of the cluster: `kubectl --kubeconfig <cfg> get crd -o json` exits non-zero with `error: the server doesn't have a resource type "crd"`. kubectl only prints that after discovery succeeded against the served API and found no customresourcedefinitions resource registered in it, so the emulator's cluster API serves no apiextensions.k8s.io group — there is no CRD surface for an ACK capability to install into, and consequently no observable difference between an enabled and a disabled service.

Why: a client that enables the ACK capability does so precisely to drive AWS resources as Kubernetes objects. Against this emulator the capability reports ACTIVE and healthy while nothing it promises exists: `kubectl get crd` errors instead of listing, `kubectl get buckets.s3.services.k8s.aws` cannot resolve, no ACK custom resource can be applied, and ack.disabledServices is a value that round-trips through DescribeCapability with no consequence. Worse, the control plane actively asserts the opposite of the truth — ACTIVE is documented as 'running and available' — so a client polling for readiness is told to proceed and then fails on every subsequent cluster operation. Any tooling that enumerates CRDs for capability discovery (kubectl, Helm, ACK's own controllers, GitOps reconcilers) breaks on the discovery call rather than on a specific object.

Fix: two parts, both in the EKS service's served Kubernetes data plane. (1) The cluster's Kubernetes API must register the apiextensions.k8s.io/v1 group and the customresourcedefinitions resource in its discovery document and serve list/get on it, answering 200 with an empty items list on a cluster that has no CRDs rather than leaving the resource type unknown. (2) The capability reconciler behind CreateCapability/UpdateCapability must, before it moves a capability out of CREATING/UPDATING to ACTIVE, install the CRDs of each enabled ACK service into that cluster's CRD store and remove the CRDs of the services named in ack.disabledServices — so that UpdateCapability replacing the list (['s3','sqs'] -> ['sqs']) adds the s3 CRDs back, an update omitting disabledServices leaves the installed set unchanged, and an empty list installs every service's CRDs.

Traces: eks__iam.ack-capability-disabled-services-list-replaces-and-gates-crds (fails at `_crds()`'s assertion `kubectl get crd failed: error: the server doesn't have a resource type "crd"` on the first barrier, waiting for the dynamodb CRDs of an enabled service).

## Evidence
Expected (AWS): with an ACK capability ACTIVE on the cluster, `kubectl get crd -o json` exits 0 and its items include the CRDs of every enabled service, named <plural>.<service>.services.k8s.aws (e.g. buckets.s3.services.k8s.aws, queues.sqs.services.k8s.aws, and the dynamodb group's CRDs), while the services named in configuration.ack.disabledServices contribute none. On a cluster with no CRDs at all the same call still exits 0 with an empty items list — GET /apis/apiextensions.k8s.io/v1/customresourcedefinitions is always served.

Actual (emulator): control plane agrees — DescribeCapability returns status ACTIVE with configuration.ack.disabledServices == ['s3','sqs'] and ListAccessEntries contains the capability role ARN — but the cluster read fails outright:

  AssertionError: kubectl get crd failed: error: the server doesn't have a resource type "crd"
    at check_eks__iam_ack_capability_disabled_services_list_replaces_and_gates_crds.py:233 in _crds
    reached from line 322: names = _until(lambda: _crds(ctx, kubeconfig), lambda n: _of(n, "dynamodb"), "dynamodb CRDs installed", ...)

The failure is on discovery, not on a missing object: kubectl resolved the server and was told the customresourcedefinitions resource type does not exist, so no ACK CRD — enabled or disabled — can ever be observed, and the disabledServices gating has no observable effect.

## Steps to Reproduce
1. iam.CreateRole a cluster role trusting eks.amazonaws.com with AmazonEKSClusterPolicy attached, and a capability role trusting capabilities.eks.amazonaws.com for sts:AssumeRole + sts:TagSession.
2. eks.CreateCluster with accessConfig={authenticationMode: API, bootstrapClusterCreatorAdminPermissions: true} over the VPC's subnets; poll DescribeCluster until ACTIVE.
3. eks.CreateCapability(clusterName=<cluster>, capabilityName=<cap>, type="ACK", roleArn=<capability role>, deletePropagationPolicy="RETAIN", configuration={"ack": {"disabledServices": ["s3", "sqs"]}}); poll DescribeCapability until status == ACTIVE (it does, with the list read back verbatim).
4. Build a kubeconfig from DescribeCluster's endpoint + certificateAuthority.data with `aws eks get-token` as the exec credential, then run: kubectl --kubeconfig <cfg> get crd -o json
   -> exits non-zero with `error: the server doesn't have a resource type "crd"`. AWS exits 0 and lists the CRDs of the enabled services (dynamodb among them) and none for s3/sqs.
5. eks.UpdateCapability(configuration={"ack": {"disabledServices": ["sqs"]}}), wait for ACTIVE, repeat the kubectl call: AWS now serves buckets.s3.services.k8s.aws and still no sqs CRDs; the emulator still cannot answer the call at all.
