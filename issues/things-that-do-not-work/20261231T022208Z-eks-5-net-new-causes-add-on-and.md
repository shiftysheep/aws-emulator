Issue-Source: trace-sweep-divergence
Issue-Trace: eks-efsfips-traj-reference-install-retry-and-update-while-creating
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eks-efsfips-traj-reference-install-retry-and-update-while-creating eks-efsfips-traj-rollback-delete-and-reinstall-while-deleting eks-ekscc-traj-lenient-scalar-coercion eks-ekscc-traj-reference-create-retry-and-delete
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|UpdateAddon|4xx->2xx|$.addonName
Issue-Key: eks|UpdateAddon|4xx->2xx|$.clusterName
Issue-Key: eks|UpdateAddon|4xx->2xx|$.message
Issue-Key: eks|UpdateAddon|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: eks|UpdateAddon|4xx->2xx|status
Issue-Key: eks|DescribeAddon|2xx->4xx|$.addon
Issue-Key: eks|DescribeAddon|2xx->4xx|status
Issue-Key: eks|DeleteAddon|2xx->4xx|$.addon
Issue-Key: eks|DeleteAddon|2xx->4xx|status
Issue-Key: eks|CreateAddon|4xx->2xx|$.message
Issue-Key: eks|CreateAddon|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: eks|CreateAddon|4xx->2xx|status
Issue-Key: eks|DeleteCluster|2xx->2xx|$.cluster.certificateAuthority.active
Issue-Key: eks|DeleteCluster|2xx->2xx|$.cluster.certificateAuthority.data
Issue-Key: eks|DeleteCluster|2xx->2xx|$.cluster.endpoint
Issue-Key: eks|DeleteCluster|2xx->2xx|$.cluster.identity
Issue-Key: eks|DeleteCluster|2xx->2xx|$.cluster.resourcesVpcConfig.clusterSecurityGroupId
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: ad85106e5c967c3921d0572f73b0c8d2c820ce51

# eks: 5 net-new causes — add-on and cluster lifecycle states are instantaneous, so the DELETING and CREATING gates never fire

> _Note: this issue was identified against the code base at commit `ad85106e5c967c3921d0572f73b0c8d2c820ce51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAddon

## Description
Five net-new wire root causes on the EKS add-on and cluster surfaces. They share one fault: the emulator mutates the resource record at request time instead of modelling a transitional state, so CREATING and DELETING are never observable and every gate that depends on them is missing. None of these clusters is marked stub_path or owned_by in the replay report. The open BEHAVIORAL issue 20261230T222750Z-eks-5-net-new-causes-node-group-add.md describes the same family from the behavioural corpus (its Cause 4 is the UpdateAddon/CREATING gate) but carries no wire replay key, so it does not cover these fixture steps; 20261230T222750Z-eks-7-net-new-causes-cluster-updates-apply.md likewise covers cluster UPDATES, not the create-time provisioning in Cause 5.

Cause 1 of 5: UpdateAddon is not gated on an add-on that is still CREATING.
AWS: Smithy models UpdateAddon POST /clusters/{clusterName}/addons/{addonName}/update with error ResourceInUseException (errorKind client, httpError 409), whose shape carries members clusterName, addonName and message. Re-configuring an add-on that has not finished installing is refused with HTTP 409, the x-amzn-errortype header naming ResourceInUseException, clusterName and addonName echoed from the request, and the message "Addon <addonName> cannot be updated as it is currently in <status> state" — fixed text "Addon ", " cannot be updated as it is currently in ", " state"; <addonName> comes from the request path and <status> from the add-on's own state.
Emulator: the UpdateAddon returns HTTP 200 with an Update object; no x-amzn-errortype header, no clusterName/addonName/message body.
Why: a client that re-configures an installing add-on is told it succeeded, and its configurationValues may be discarded when the install settles, instead of receiving the retryable 409 it would retry on AWS.
Fix: the UpdateAddon handler's validation — refuse unless the add-on's status is ACTIVE or DEGRADED, and serialise against the open create.
Traces: eks-efsfips-traj-reference-install-retry-and-update-while-creating#task#12.

Cause 2 of 5: an add-on stops being describable the moment DeleteAddon is accepted.
AWS: Smithy models DescribeAddon GET /clusters/{clusterName}/addons/{addonName} returning an Addon (http code 200). The documented add-on lifecycle is CREATING -> ACTIVE -> DELETING -> gone, and DescribeAddon answers 200 with the Addon for every step before removal, reporting status DELETING with the add-on's addonName, clusterName, addonVersion, addonArn, createdAt/modifiedAt, configurationValues and namespaceConfig intact. Only once the add-on is actually gone does it answer ResourceNotFoundException (404).
Emulator: the first DescribeAddon issued after DeleteAddon answers HTTP 404 with no addon member at all.
Why: a client cannot poll a deletion to completion — the very first poll after DeleteAddon fails instead of reporting DELETING, so waiters and CloudFormation/CDK delete handlers see a hard 404 where AWS gives them a progress read.
Fix: the DeleteAddon handler's state — keep the add-on record describable in status DELETING until removal completes, rather than dropping it inline.
Traces: eks-efsfips-traj-rollback-delete-and-reinstall-while-deleting#task#8.

Cause 3 of 5: a repeat DeleteAddon on an add-on already DELETING answers 404 instead of the add-on.
AWS: Smithy models DeleteAddon DELETE /clusters/{clusterName}/addons/{addonName} returning an Addon with http code 200. Deleting an add-on that is already DELETING is idempotent — it answers 200 with the add-on in status DELETING, not a not-found error (ResourceNotFoundException is modelled for DeleteAddon, but it is reserved for an add-on that no longer exists).
Emulator: the repeat DeleteAddon answers HTTP 404 with no addon member.
Why: a client that retries a delete (the normal reaction to a timeout or a dropped connection) gets a hard failure rather than the idempotent success AWS gives, so retry logic reports the delete as broken.
Fix: the DeleteAddon handler's state — the same record retained for Cause 2, returned for a delete that targets an add-on already in DELETING.
Traces: eks-efsfips-traj-rollback-delete-and-reinstall-while-deleting#task#9.

Cause 4 of 5: CreateAddon is admitted while an add-on of the same name is still DELETING.
AWS: Smithy models CreateAddon POST /clusters/{clusterName}/addons with error ResourceInUseException (errorKind client, httpError 409). While an add-on of that name still exists on the cluster — including while it is DELETING — a create for the same addonName is refused with HTTP 409, the x-amzn-errortype header naming ResourceInUseException and the message "Addon already exists." That message is entirely fixed text: it has no variable part.
Emulator: the CreateAddon returns HTTP 200 with a fresh Addon; no x-amzn-errortype header and no message.
Why: a reinstall-during-delete sequence silently produces a second add-on record that races the pending delete, so the client ends up with the add-on either absent or in an undefined state, where AWS would have told it to wait and retry.
Fix: the CreateAddon handler's validation — a name-collision check against add-ons in any state, including DELETING.
Traces: eks-efsfips-traj-rollback-delete-and-reinstall-while-deleting#task#10.

Cause 5 of 5: a cluster that never reached ACTIVE already publishes its provisioned control-plane fields.
AWS: Smithy models DeleteCluster DELETE /clusters/{name} returning a Cluster. Cluster.endpoint, Cluster.certificateAuthority (both its `data` and its `active` ActiveCertificateAuthority), Cluster.identity.oidc.issuer and Cluster.resourcesVpcConfig.clusterSecurityGroupId are populated only once the control plane has actually been provisioned; for a cluster still in CREATING — which is what a create-then-delete sequence deletes — all of them come back null, and the recorded response for this step asserts exactly that (each of those members expected None).
Emulator: DeleteCluster returns all of them populated — a cluster endpoint, a Base64 certificateAuthority.data plus a certificateAuthority.active object, an identity.oidc.issuer and a clusterSecurityGroupId — on a cluster that was created and deleted without ever being ACTIVE. (The concrete host, port, certificate bytes, security-group id and OIDC issuer path differ per run and are not themselves the requirement; the requirement is that these members are absent until the control plane is provisioned.) Hypothesis: CreateCluster provisions the endpoint, CA, OIDC identity and cluster security group synchronously in the same request, so there is no un-provisioned CREATING phase for them to be absent in.
Why: a client cannot distinguish a cluster whose control plane exists from one that was torn down before provisioning — it will build a kubeconfig, an OIDC trust policy or a security-group rule from values that name nothing on AWS.
Fix: the CreateCluster handler's state — populate endpoint, certificateAuthority, identity and resourcesVpcConfig.clusterSecurityGroupId only when the cluster transitions to ACTIVE, and leave them null while CREATING.
Traces: eks-ekscc-traj-lenient-scalar-coercion#task#6, eks-ekscc-traj-reference-create-retry-and-delete#task#7.

## Evidence
Cause 1 — eks-efsfips-traj-reference-install-retry-and-update-while-creating#task#12, UpdateAddon: "status: expected 409, got 200; $.clusterName: missing (expected 'sim2real-probe-efsfips-ref-9f378d03', got None); $.addonName: missing (expected 'aws-efs-csi-driver', got None); $.message: missing (expected 'Addon aws-efs-csi-driver cannot be updated as it is currently in CREATING state', got None); $headers.x-amzn-errortype: missing". The cluster name is a per-run value; the requirement is the 409, the ResourceInUseException errortype, the echoed clusterName/addonName and the message template.

Cause 2 — eks-efsfips-traj-rollback-delete-and-reinstall-while-deleting#task#8, DescribeAddon: "status: expected 200, got 404; $.addon: missing (expected {'addonName': 'aws-efs-csi-driver', 'clusterName': ..., 'status': 'DELETING', 'addonVersion': 'v3.5.2-eksbuild.1', 'health': {'issues': []}, 'addonArn': ..., 'configurationValues': '{\"useFIPS\": true}', 'namespaceConfig': {'namespace': 'kube-system'}}, got None)".

Cause 3 — eks-efsfips-traj-rollback-delete-and-reinstall-while-deleting#task#9, DeleteAddon: "status: expected 200, got 404; $.addon: missing (expected the same add-on with status 'DELETING', got None)".

Cause 4 — eks-efsfips-traj-rollback-delete-and-reinstall-while-deleting#task#10, CreateAddon: "status: expected 409, got 200; $.message: missing (expected 'Addon already exists.', got None); $headers.x-amzn-errortype: missing".

Cause 5 — eks-ekscc-traj-lenient-scalar-coercion#task#6 and eks-ekscc-traj-reference-create-retry-and-delete#task#7, DeleteCluster, status 200 both sides: "$.cluster.endpoint: type_mismatch (expected None, got a URL); $.cluster.resourcesVpcConfig.clusterSecurityGroupId: type_mismatch (expected None, got 'sg-...'); $.cluster.identity: type_mismatch (expected None, got {'oidc': {'issuer': ...}}); $.cluster.certificateAuthority.data: type_mismatch (expected None, got a Base64 certificate chain); $.cluster.certificateAuthority.active: type_mismatch (expected None, got an object with an id)".

## Steps to Reproduce
1. CreateCluster, then CreateAddon(clusterName, addonName='aws-efs-csi-driver', configurationValues='{"useFIPS": true}'); while the add-on is still CREATING call UpdateAddon with a new configurationValues → 200 with an Update instead of 409 ResourceInUseException "Addon aws-efs-csi-driver cannot be updated as it is currently in CREATING state" (Cause 1).
2. With an installed add-on, call DeleteAddon, then immediately DescribeAddon on the same clusterName/addonName → 404 instead of 200 with the add-on in status DELETING (Cause 2).
3. Call DeleteAddon a second time on that add-on while it is DELETING → 404 instead of 200 with the add-on in status DELETING (Cause 3).
4. While that delete is pending, call CreateAddon for the same addonName → 200 with a new Addon instead of 409 ResourceInUseException "Addon already exists." (Cause 4).
5. CreateCluster and, without waiting for ACTIVE, DeleteCluster it; inspect the returned Cluster → endpoint, certificateAuthority.data, certificateAuthority.active, identity and resourcesVpcConfig.clusterSecurityGroupId are all populated instead of null (Cause 5).
