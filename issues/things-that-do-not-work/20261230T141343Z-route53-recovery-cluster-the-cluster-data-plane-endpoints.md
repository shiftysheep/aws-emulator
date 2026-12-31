Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53-recovery-cluster.update-routing-control-state-upper-case-value-rejected route53-recovery-cluster.update-routing-control-states-duplicate-entry-conflict-rejected
Issue-Shape-Id: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Key: route53-recovery-cluster.update-routing-control-state-upper-case-value-rejected|_own_cluster#2|AssertionError|assert url.scheme == "https" and region in (url.hostname or "").split("."), (
Issue-Key: route53-recovery-cluster.update-routing-control-states-duplicate-entry-conflict-rejected|_own_cluster#2|AssertionError|assert url.scheme == "https" and region in (url.hostname or "").split("."), (
Issue-Finder-Service: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Trace-Services: com.amazonaws.route53recoverycluster#ToggleCustomerAPI
Issue-Commit: 626ee6ef8b92e41f3968bcc3c7fd2f9f6e272da4

# route53-recovery-cluster: the cluster data-plane endpoints published for the five Regions all carry one host that names no Region, so a client cannot address the Regional endpoint for its own Region

> _Note: this issue was identified against the code base at commit `626ee6ef8b92e41f3968bcc3c7fd2f9f6e272da4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCluster

## Description
One net-new root cause in the Route 53 ARC cluster (data-plane) surface, reached through the ClusterEndpoints the control plane publishes.

Cause 1 of 1: every entry of Cluster$ClusterEndpoints is published with the SAME host, and that host names no Region, so the Region member of each entry corresponds to nothing in the address a client is told to dial.

  AWS: Smithy (services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/smithy-model/com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig.json): Cluster$ClusterEndpoints -> __listOfClusterEndpoint; ClusterEndpoint{Endpoint -> __stringMin1Max128PatternAZaZ09 (@length 1..128, @pattern ^[A-Za-z0-9:.\/_-]*$), Region -> __stringMin1Max32PatternS (@length 1..32, @pattern ^\S+$)}. ClusterEndpoint$Endpoint is documented "A cluster endpoint. Specify an endpoint and Amazon Web Services Region when you want to set or retrieve a routing control state in the cluster", and a Cluster is documented as "a set of five redundant Regional endpoints" — the cluster API has NO generic regional endpoint, so the endpoint a caller dials IS the per-Region address. The model states no hostname, so for the host form: recorded behavior only — AWS publishes one entry per supported Region whose Endpoint is an https URL whose host contains that entry's Region as one of its dot-separated labels (the recorded shape being https://<cluster-id>.route53-recovery-cluster.<region>.amazonaws.com/v1), i.e. the Region member and the address agree, and the five entries are five DISTINCT, Region-distinguishable addresses. The concrete domain, the cluster id and the port are per-environment values and are NOT the requirement; the requirement is that each published Endpoint is an https URL, on a host the serving environment actually answers on, whose host names the entry's own Region as a dot-separated label, with one entry per Region.

  Emulator: DescribeCluster (and CreateCluster) publish five entries that differ in Region alone and share one Endpoint of the form https://<emulator-host>:<port>/_aws/route53-recovery-cluster/<cluster-id> — the cluster identity is carried in the PATH and the Region label appears nowhere in the authority. Replayed values: Endpoint 'https://127.0.0.1:41123/_aws/route53-recovery-cluster/c0dbfec1-7728-5b24-4483-8c33f0e84f91' and 'https://127.0.0.1:35981/_aws/route53-recovery-cluster/ad9bb782-3dec-3fd5-807c-a29ad10ccade' for Region 'us-west-2' (the host, port and cluster id are per-run values; the defect is that no label of the host is the entry's Region). Both replayed checks stop at exactly this read of DescribeCluster(ClusterArn).Cluster.ClusterEndpoints, with AssertionError: "endpoint '<url>' is not an https URL whose host names its Region 'us-west-2'". The projection is deliberate in the source: state.rs cluster_endpoints() maps every label from cluster_endpoint_regions() onto one endpoint_base + cluster_endpoint_path(), so the Region is never reflected in the address.

  Why: a client that follows AWS's documented discovery path — describe the cluster, select the entry for its own Region, dial that address — cannot distinguish the five published endpoints at all: picking the entry for Region A and the entry for Region B sends the same request to the same place, so any failover tooling that pins traffic to a Regional ARC endpoint (the whole point of the five redundant endpoints) silently loses its Region selection, and any client that validates or parses the published address against AWS's Regional endpoint form rejects it. Concretely, both behavioral checks below die in setup and never reach their subject, so two data-plane behaviors remain entirely unverified against this emulator: UpdateRoutingControlState's case-sensitive rejection of upper-case state values ('OFF'/'ON' -> ValidationException 'Unexpected state OFF'/'Unexpected state ON' with the control unchanged), and UpdateRoutingControlStates' refusal of a batch carrying two entries for the same routing control.

  Fix: the cluster-endpoint projection in the recovery-control-config service's state module — services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs lines 200-256 (cluster_endpoints, which currently clones one address across every label from cluster_endpoint_regions) together with cluster_endpoint_path (lines 265-278) and the reverse lookup cluster_addressed_by_path (lines 280-298) that reads the cluster back out of the request — must mint a per-Region address whose host names that entry's Region (a Region label on a host the emulator itself announces and answers on, with the port it serves), and the data plane must keep resolving the addressed cluster from whatever it writes there. It must stay inside the modeled @length 1..128 / @pattern ^[A-Za-z0-9:.\/_-]*$ and must stay on a host the emulator serves: the earlier fixed issue 20261109T160848Z-route53-recovery-cluster-data-plane-is-unreachable-the.md removed the real-AWS hostname precisely because nothing here serves it, and 20261109T193409Z-route53-recovery-control-config-publishes-real-aws-clusterendpoints.md is its control-plane counterpart — this issue is the other half of that same contract (reachable AND Region-distinguishable), not a request to go back to amazonaws.com hosts. This is not covered by the one open issue for this service (20261230T055054Z-route53-recovery-cluster-2-net-new-causes-the.md), which concerns two refusal MESSAGES on the data plane and carries no replay key for either check below, nor by 20261110T015246Z-...-describecluster-publishes-clusterendpoints-in-a-fixed-alphabetical-region (fixed), which was about the ORDER of the entries, not their addresses.

  Traces: route53-recovery-cluster.update-routing-control-state-upper-case-value-rejected, route53-recovery-cluster.update-routing-control-states-duplicate-entry-conflict-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against this checkout: route53-recovery-cluster 19/23 (83%), 4 failed. Two of the four are already filed (OWNED by 20261230T055054Z-route53-recovery-cluster-2-net-new-causes-the.md); the two below are this issue, and both fail with the identical assertion in their shared _own_cluster setup helper, before any data-plane call is made.

Expected (AWS): DescribeCluster(ClusterArn).Cluster.ClusterEndpoints is a list of per-Region {Region, Endpoint} entries in which, for every entry, urlsplit(Endpoint).scheme == 'https' and the entry's Region is one of urlsplit(Endpoint).hostname.split('.') — the recorded AWS form being https://<cluster-id>.route53-recovery-cluster.<region>.amazonaws.com/v1, one distinct address per Region.

Actual (emulator), route53-recovery-cluster.update-routing-control-state-upper-case-value-rejected:
  File "check_route53_recovery_cluster_update_routing_control_state_upper_case_value_rejected.py", line 88, in _own_cluster
    assert url.scheme == "https" and region in (url.hostname or "").split(".")
  AssertionError: endpoint 'https://127.0.0.1:41123/_aws/route53-recovery-cluster/c0dbfec1-7728-5b24-4483-8c33f0e84f91' is not an https URL whose host names its Region 'us-west-2'

Actual (emulator), route53-recovery-cluster.update-routing-control-states-duplicate-entry-conflict-rejected:
  File "check_route53_recovery_cluster_update_routing_control_states_duplicate_entry_conflict_rejected.py", line 90, in _own_cluster
    assert url.scheme == "https" and region in (url.hostname or "").split(".")
  AssertionError: endpoint 'https://127.0.0.1:35981/_aws/route53-recovery-cluster/ad9bb782-3dec-3fd5-807c-a29ad10ccade' is not an https URL whose host names its Region 'us-west-2'

(The hosts 127.0.0.1, the ports 41123/35981 and the cluster ids are per-run values and are not themselves the defect; the scheme is already https and the ClusterEndpoints Region member already passes the Region-name check at line 620 of the same helper. What fails is that no dot-separated label of the authority is the entry's Region, for any of the five entries.)

Source of the published value (current checkout): services/service-com-amazonaws-route53recoverycontrolconfig-route53recoverycontrolconfig/src/state.rs:242-256
    pub fn cluster_endpoints(endpoint_base: &str, home_region: &str, cluster_arn: &str) -> Vec<(String, String)> {
        let endpoint = format!("{}{}", endpoint_base.trim_end_matches('/'), cluster_endpoint_path(cluster_arn));
        cluster_endpoint_regions(home_region).into_iter().map(|region| (region.to_string(), endpoint.clone())).collect()
    }
and state.rs:272-278 (cluster_endpoint_path -> "/_aws/route53-recovery-cluster/<cluster id>"). The doc comment at state.rs:225-229 states the intent explicitly: "the five entries differ in Region alone".

Model evidence: ClusterEndpoint{Endpoint: @length 1..128 @pattern ^[A-Za-z0-9:.\/_-]*$, Region: @length 1..32 @pattern ^\S+$}; Endpoint doc "Specify an endpoint and Amazon Web Services Region when you want to set or retrieve a routing control state in the cluster." A Region-labelled host on the emulator's own announced host and port fits both the pattern and the length bound.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. route53-recovery-control-config CreateCluster(ClusterName=<unique>, Tags={...}); poll DescribeCluster(ClusterArn) until Cluster.Status == 'DEPLOYED'.
3. Read Cluster.ClusterEndpoints. Observed: five entries whose Region values are the five supported Regions (the run's home Region first) but whose Endpoint values are all the SAME string, 'https://<emulator-host>:<port>/_aws/route53-recovery-cluster/<cluster-id>'. Expected: five entries whose Endpoint values are distinct https URLs, each on a host the environment serves and each naming its own entry's Region as a dot-separated label of that host.
4. For any entry, assert urlsplit(Endpoint).hostname.split('.') contains that entry's Region — it does not, for any of the five, so the per-Region endpoint selection AWS documents is impossible.
5. Replay check route53-recovery-cluster.update-routing-control-state-upper-case-value-rejected and route53-recovery-cluster.update-routing-control-states-duplicate-entry-conflict-rejected: both stop at step 3/4 inside their _own_cluster helper (lines 88 and 90 respectively) and never reach their subjects — the case-sensitive rejection of 'OFF'/'ON' with ValidationException 'Unexpected state OFF'/'Unexpected state ON', and the duplicate-entry batch conflict refusal.
