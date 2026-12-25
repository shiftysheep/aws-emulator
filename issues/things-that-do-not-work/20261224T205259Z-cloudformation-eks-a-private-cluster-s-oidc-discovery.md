Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__eks.cfn-eks-private-cluster-in-place-update-serves-oidc-discovery-then-not-found
Issue-Key: cloudformation__eks.cfn-eks-private-cluster-in-place-update-serves-oidc-discovery-then-not-found|_get#25|PublishedUrlRejected|target, headers = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 40f4d96ee6941924997fa6713444eab51237a03b

# cloudformation__eks: a private cluster's OIDC discovery document cannot be fetched — the issuer AWS::EKS::Cluster publishes names a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `40f4d96ee6941924997fa6713444eab51237a03b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCluster

## Description
ONE root cause, grounded in the single check the suite report lists under '### cloudformation__eks' and marks neither ALREADY FILED nor OWNED by any open issue's replay key. Number of causes to close before submitting: 1. (The other six cloudformation__eks failures are marked OWNED and are not part of this issue.)

=== Cause 1 of 1: the OIDC issuer published for a stack-created, private-endpoint-only cluster is not an address the emulator answers on, so its discovery document is never fetched ===
Failing check id: cloudformation__eks.cfn-eks-private-cluster-in-place-update-serves-oidc-discovery-then-not-found.
AWS:      Smithy com.amazonaws.eks#OIDC models one member, issuer: 'The issuer URL for the OIDC identity provider.', reached as Cluster.identity.oidc.issuer; a cluster created by an AWS::EKS::Cluster resource exposes it exactly as a direct CreateCluster does. Beyond the shape this is recorded behavior only: the issuer is a LIVE https endpoint that is PUBLIC even when the cluster's API endpoint is private-only (endpointPublicAccess false, endpointPrivateAccess true) — a client GETs <issuer>/.well-known/openid-configuration and is answered 200 with a discovery document whose 'issuer' equals the published issuer, and the jwks_uri it advertises answers 200. After the stack is deleted the cluster is gone and DescribeCluster answers ResourceNotFoundException (404) 'No cluster found for name: <cluster name>.' — the fixed text is 'No cluster found for name: ' plus the requested name. The requirement is that the announced issuer authority is reachable and serves those documents; its host, port and the 32-hex id are per-environment and are not the requirement.
Emulator: the published issuer is built by gluing an 'oidc.' label onto the service endpoint's host, so when the emulator is reached at an IP literal the issuer is 'https://oidc.<ip>/id/<32 upper-case hex>' — a DNS name under an IP address, which no resolver answers and on which the emulator serves nothing. The check's fetch of the discovery document is refused at egress with nothing asked of the emulator: 'simparity.published.PublishedUrlRejected: endpoint_url was given https://oidc.<ip>/id/<32 hex>/.well-known/openid-configuration (published by the emulator or built by the check): its host is a name under an IP address, which no resolver answers; a customer of the emulator needs http(s)://<serving host>:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. Everything after that point in the flow — the in-place (Tags/version) UpdateStack keeping the same issuer, the stack delete, and the post-delete ResourceNotFoundException — is therefore ungraded.
Why:      a private-endpoint cluster is precisely the case where the OIDC issuer must stay publicly fetchable: IRSA relying parties outside the VPC validate projected ServiceAccount tokens by fetching <issuer>/.well-known/openid-configuration and then its jwks_uri. Against this emulator every such fetch fails name resolution, so a customer provisioning a private cluster through CloudFormation gets a control-plane resource that reports an issuer no client can use, and cannot tell a working federation from a broken one. The emulator announces an address other than the one it is reached on.
Fix:      the eks crate's cluster state/serializer that derives identity.oidc.issuer from the service endpoint, and the listener that must serve the issuer's documents — the published issuer must be an authority the emulator actually answers on (the serving host:port, or a dedicated per-resource listener), with GET <issuer>/.well-known/openid-configuration and the advertised jwks_uri both answering 200 there, for stack-created clusters exactly as for directly created ones. This is the SAME root cause as cause 1 of the companion eks-service issue filed in this sweep for eks.eks-oidc-discovery-and-jwks-verify-a-projected-token-offline; it is filed separately only because the two checks are listed under different service headings, and it reopens the issuer work claimed fixed by 20261217T004949Z-eks-access-entry-refusals-use-the-wrong-error.md (cause 3), whose fix produced a correctly SHAPED but unreachable issuer.
Traces:   cloudformation__eks.cfn-eks-private-cluster-in-place-update-serves-oidc-discovery-then-not-found.

## Evidence
Suite simparity-behavioral-aws-v1: 383/441 passed (86.8%); cloudformation__eks 2/9 (22%) with 7 failures, 6 of them marked OWNED by open issues. The one below is the remainder.

[mismatch] cloudformation__eks.cfn-eks-private-cluster-in-place-update-serves-oidc-discovery-then-not-found:
  File "context.py", line 740, in endpoint_route -> _published_target
  simparity.published.PublishedUrlRejected: endpoint_url was given https://oidc.127.0.0.1/id/D342A1C4AB4C132885C5A31BF179A5FB/.well-known/openid-configuration (published by the emulator or built by the check): its host is a name under an IP address, which no resolver answers; a customer of the emulator needs http(s)://127.0.0.1:46523/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Expected (AWS): the AWS::EKS::Cluster stack reaches CREATE_COMPLETE for a control-plane-only, private-endpoint-only cluster; DescribeCluster publishes identity.oidc.issuer; GET <issuer>/.well-known/openid-configuration answers 200 with a document whose 'issuer' equals the published issuer and which advertises a fetchable jwks_uri; an in-place UpdateStack leaves that issuer unchanged; after DeleteStack, DescribeCluster answers ResourceNotFoundException (404) 'No cluster found for name: <cluster name>.'
Actual: the issuer's authority is a name under an IP address that resolves nowhere and that the emulator does not serve, so the discovery fetch never reaches the emulator and no later step of the flow is graded. (The host, port and 32-hex id above are this environment's; the requirement is that the announced authority is one the emulator answers on.)

This is not a runner artefact: the rejected URL is one the EMULATOR published in DescribeCluster, so the failure is an egress refusal of the emulator's own announced address.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 cloudformation/eks/ec2/iam clients at it.
1. CreateStack with a template holding an AWS::IAM::Role for eks.amazonaws.com and an AWS::EKS::Cluster whose ResourcesVpcConfig sets EndpointPublicAccess false and EndpointPrivateAccess true over two subnets in two EKS-capable zones; wait for CREATE_COMPLETE.
2. eks.describe_cluster(name=<cluster>) and read cluster.identity.oidc.issuer.
3. GET <issuer>/.well-known/openid-configuration — expect 200 and a document whose 'issuer' equals the published issuer, then GET its jwks_uri and expect 200. Observe that the issuer's host is an 'oidc.' label glued onto the emulator's endpoint host (e.g. oidc.<ip>), which no resolver answers and on which the emulator serves nothing.
4. UpdateStack in place (tags only) and confirm the issuer is unchanged; then DeleteStack and poll eks.describe_cluster for ResourceNotFoundException with the message 'No cluster found for name: <cluster name>.'
5. Re-replay cloudformation__eks.cfn-eks-private-cluster-in-place-update-serves-oidc-discovery-then-not-found to confirm the fix.
