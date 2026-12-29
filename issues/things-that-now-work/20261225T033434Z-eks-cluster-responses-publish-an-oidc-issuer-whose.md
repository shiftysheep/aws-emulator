Issue-Source: trace-sweep-divergence
Issue-Trace: cluster-trust-bundle-rotation-and-kro-capability-lifecycle
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cluster-trust-bundle-rotation-and-kro-capability-lifecycle eks-cluster-provider-explicit-off-switches-logging-update-tags-and-node-group-held-at-zero eks-fargate-profile-create-describe-delete-on-private-cluster
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|DescribeCluster|2xx->2xx|$.cluster.identity.oidc.issuer
Issue-Key: eks|DeleteCluster|2xx->2xx|$.cluster.identity.oidc.issuer
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 300feb49c350b7cd891abab1f21ce7efc1a91acf

# eks: cluster responses publish an OIDC issuer whose host no resolver answers and the emulator does not serve

> _Note: this issue was identified against the code base at commit `300feb49c350b7cd891abab1f21ce7efc1a91acf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCluster

## Description
TWO net-new wire causes in the eks surface, both the SAME underlying defect reached through two different cluster-returning operations: every response that carries a Cluster projects identity.oidc.issuer as an 'oidc.' label glued onto the emulator's own endpoint host, which produces a DNS name underneath an IP literal — an authority no resolver answers and on which the emulator serves nothing. Number of causes to close before submitting: 2.

Related prior art, named here because it does NOT cover these steps (the replay reports both clusters as unowned — no open issue carries their replay key): open issue 20261224T205259Z-eks-3-causes-the-published-oidc-issuer-host.md cause 1 and open issue 20261222T002908Z-eks-5-causes-the-cluster-s-oidc-issuer.md cause 1 describe the same published-issuer defect from the BEHAVIORAL corpus (discovery-document fetch and trust-anchor separation); this issue is its WIRE grounding on DescribeCluster and DeleteCluster, and 20261224T205259Z-cloudformation-eks-a-private-cluster-s-oidc-discovery.md carries the CloudFormation-group instance. Close them together.

=== Cause 1 of 2: DescribeCluster publishes an unreachable OIDC issuer authority ===
AWS:      Smithy com.amazonaws.eks#DescribeCluster is GET /clusters/{name} -> 200 {cluster: Cluster}; Cluster.identity is com.amazonaws.eks#Identity whose only member is oidc (com.amazonaws.eks#OIDC), whose only member is issuer, documented as 'The issuer URL for the OIDC identity provider.' Beyond that shape it is recorded behavior only: the issuer is a LIVE https URL whose authority is a name a resolver answers and which serves the OIDC documents (on AWS, oidc.eks.<region>.amazonaws.com/id/<32 upper-case hex>). The requirement is that the authority the emulator ANNOUNCES is one it is reachable on and serves; the particular host, port and the 32-hex id are per-environment and are not part of the requirement.
Emulator: the replayed DescribeCluster answers 200 but $.cluster.identity.oidc.issuer is rejected as host_unresolvable — the emulator published an issuer of the form 'https://oidc.<ip-literal>/id/<32 hex>' (this run: 'https://oidc.127.0.0.1/id/A2FDD39B6A50B8B35F875658FB747573'). 'oidc.' prefixed to an IP literal is a DNS name under an address: nothing resolves it, and the emulator answers on the bare host:port it was reached on, not there. The status, the shape and every other member of the cluster projection match the recording.
Why:      the issuer is consumed as a URL, not a label. Any IRSA relying party, kubelet, or OIDC client GETs <issuer>/.well-known/openid-configuration and then the advertised jwks_uri; against this emulator all of those fail name resolution before a request is even sent, so no projected ServiceAccount token can be validated and the whole IRSA path is unusable even though the control-plane calls succeed. The emulator is announcing an address other than the one it is reached on.
Fix:      the eks crate's cluster state/serializer that derives identity.oidc.issuer from the service endpoint (services/service-com-amazonaws-eks-awswesleyfrontend) — the published authority must be one the emulator actually answers on (its serving host:port, or a dedicated per-resource listener), and GET <issuer>/.well-known/openid-configuration plus the jwks_uri it advertises must answer 200 there.
Traces:   cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#11; the same cluster also covers eks-cluster-provider-explicit-off-switches-logging-update-tags-and-node-group-held-at-zero#task#10 and #task#20 and eks-fargate-profile-create-describe-delete-on-private-cluster#task#10 (4 affected steps).

=== Cause 2 of 2: DeleteCluster's returned cluster carries the same unreachable issuer ===
AWS:      Smithy com.amazonaws.eks#DeleteCluster is DELETE /clusters/{name} -> 200 {cluster: Cluster}, i.e. it echoes the same Cluster projection (now in status DELETING) including identity.oidc.issuer. Recorded behavior only for the issuer's content, exactly as in cause 1: an authority that resolves and serves.
Emulator: the replayed DeleteCluster answers 200 with $.cluster.identity.oidc.issuer again rejected as host_unresolvable ('https://oidc.<ip-literal>/id/<32 hex>'), so the defect is in the shared cluster projection rather than in one handler.
Why:      a client that records the issuer from the delete response (to deregister the matching IAM OIDC provider, for example) receives an address it cannot reach, and the divergence survives any fix applied only to DescribeCluster's handler.
Fix:      the same shared cluster projection/serializer — fix the derivation once in the state layer so every operation returning a Cluster (DescribeCluster, DeleteCluster, CreateCluster, UpdateCluster*) publishes the reachable authority.
Traces:   cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#31; the same cluster also covers eks-cluster-provider-explicit-off-switches-logging-update-tags-and-node-group-held-at-zero#task#28 (2 affected steps).

## Evidence
Wire replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 684/780 steps passed (87.7%), 96 mismatched, 7 divergence clusters; emulator_up=true. Both clusters below report stub_path='' and owned_by=[] — unimplemented-operation coverage and open-issue ownership do not apply.

Cause 1 — [mismatch] service=eks DescribeCluster, status 200 -> 200, key $.cluster.identity.oidc.issuer
  fixture cluster-trust-bundle-rotation-and-kro-capability-lifecycle, step task#11 (divergence_key service=eks|DescribeCluster|status=200->200|keys=$.cluster.identity.oidc.issuer; affected_count 4)
  detail: "$.cluster.identity.oidc.issuer: host_unresolvable (expected '<shaped-not-asserted>', got 'https://oidc.127.0.0.1/id/A2FDD39B6A50B8B35F875658FB747573')"
  Expected (AWS): an issuer URL whose authority resolves and is served (AWS: https://oidc.eks.<region>.amazonaws.com/id/<32 hex>); the recording asserts the SHAPE, not the literal host or id. Actual: an 'oidc.'-labelled IP literal that no resolver answers.

Cause 2 — [mismatch] service=eks DeleteCluster, status 200 -> 200, key $.cluster.identity.oidc.issuer
  fixture cluster-trust-bundle-rotation-and-kro-capability-lifecycle, step task#31 (divergence_key service=eks|DeleteCluster|status=200->200|keys=$.cluster.identity.oidc.issuer; affected_count 2)
  detail: identical host_unresolvable rejection of the same published issuer, proving the defect sits in the shared Cluster projection.

Neither is a runner artefact: the host that fails to resolve was published by the emulator itself in a 200 response, which is an egress refusal of the emulator's own announced address. The 32-hex id, the IP and the port in the recorded strings are this environment's values and are not the requirement.

## Steps to Reproduce
Boot the emulator from this checkout and point a boto3 eks client at it.
1. Cause 1: create a cluster and poll it to ACTIVE, then eks.describe_cluster(name=<n>) and read cluster.identity.oidc.issuer. Expect an https URL whose authority is a host that resolves and that the emulator serves; observe 'https://oidc.<serving-ip>/id/<32 hex>'. Confirm with a resolver (or any HTTP client) that the authority answers nothing, then GET <issuer>/.well-known/openid-configuration and expect 200 with a document whose 'issuer' equals the published issuer and which advertises a jwks_uri.
2. Cause 2: eks.delete_cluster(name=<n>) and read cluster.identity.oidc.issuer from the delete response — the same unreachable authority comes back, so the fix must land in the shared cluster projection.
3. Re-replay fixture cluster-trust-bundle-rotation-and-kro-capability-lifecycle steps task#11 and task#31 (and the other affected steps listed under Traces) to confirm the fix.
