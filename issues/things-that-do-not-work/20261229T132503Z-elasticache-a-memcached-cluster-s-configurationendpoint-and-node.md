Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc|run#23|AssertionError|assert cfg_labels[0] == cluster_id and cfg_labels[2] == "cfg", (
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 2f9d51fd77ad9da5d9a60989d650554f85d8ba70

# elasticache: a Memcached cluster's ConfigurationEndpoint and node endpoints are published as bare IP addresses instead of <cluster>.<id>.cfg/<node-id>... DNS names

> _Note: this issue was identified against the code base at commit `2f9d51fd77ad9da5d9a60989d650554f85d8ba70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheClusters

## Description
THIS BUNDLE CARRIES 1 CAUSE (Cause 1 of 1); it must be closed before submitting.

Cause 1 of 1 — DescribeCacheClusters publishes a Memcached cluster's ConfigurationEndpoint.Address (and node Endpoint.Address) as a raw IPv4 literal, so the auto-discovery host shape AWS guarantees is absent. Failing check: elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc.
  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) — CacheCluster.ConfigurationEndpoint and CacheNode.Endpoint are Endpoint{Address: String, Port: Integer}. Recorded behavior (the model does not constrain the Address text, so: recorded behavior only): for a Memcached cluster the configuration endpoint Address is a DNS name whose first label is the CacheClusterId and whose third label is the fixed literal 'cfg' (<cluster-id>.<cluster-hash>.cfg.<region-suffix>), and each node's Endpoint Address is the same name with the node's CacheNodeId ('0001', '0002') in that third label; both resolve inside the VPC to distinct addresses within the cluster's subnets, and 'config get cluster' lists exactly those host names with their resolved addresses and ports.
  Emulator: the configuration endpoint Address is the bare IP literal '127.0.154.135' (a per-run value; the defect is that it is an address, not a name), so it has no <cluster>.<hash>.cfg label structure at all and the check stops at the very first endpoint-shape assertion — node endpoint naming, in-VPC resolution and the Memcached auto-discovery 'config get cluster' listing are never reached.
  Why: Memcached clients configured for ElastiCache auto-discovery derive node identity from these host names; a client handed an IP literal cannot resolve the configuration endpoint, cannot distinguish nodes, and any code that parses the '<cluster>.<id>.cfg' convention (or compares the names returned by 'config get cluster') breaks against the emulator while working on AWS.
  Fix: the ElastiCache cache-cluster endpoint state/serializer that mints ConfigurationEndpoint and per-node Endpoint addresses (it must publish a resolvable DNS name carrying the cluster id and the 'cfg'/node-id label, matching what the emulator's in-VPC resolver answers).
  Related but, per the replay report, NOT covering this check (it carries no OWNED/ALREADY FILED marker): open issue 20261225T173402Z-elasticache-publishes-endpoint-addresses-under-a-cache-localhost.md and 20261225T035041Z-elasticache-in-vpc-endpoint-dns-answers-127-0.md concern replication-group endpoint hosts and the addresses the in-VPC resolver returns; this failure is that a Memcached cluster publishes no host name at all.
  Traces: elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 213/247 passed (86.2%); 26 mismatched, 8 errored. Service elasticache: 191/213 (90%).

Under the report heading `### elasticache`:
  [mismatch] elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc
    File "check_elasticache_memcached_nodes_serve_text_protocol_and_autodiscovery_in_vpc.py", line 410, in run
      assert cfg_labels[0] == cluster_id and cfg_labels[2] == "cfg"
    AssertionError: configuration endpoint '127.0.154.135' is not <cluster>.<id>.cfg....

Expected (AWS): DescribeCacheClusters returns ConfigurationEndpoint {Address: '<cluster-id>.<hash>.cfg.<region-suffix>', Port: 11211} and, for each node, Endpoint {Address: '<cluster-id>.<hash>.<node-id>....', Port: 11211}; both resolve in-VPC to distinct addresses inside the cluster's subnets, the nodes serve the Memcached text protocol independently (no replication between them), and 'config get cluster' on the configuration endpoint returns 'CONFIG cluster 0 <len>' framing a '<version>\n<host>|<ip>|<port> <host>|<ip>|<port>\n' payload whose hosts are exactly those names in name order.
Observed: ConfigurationEndpoint.Address is a bare IPv4 literal, so the host-name assertions fail immediately and the text-protocol and auto-discovery legs are never graded. The particular address, cluster name and port host are per-run values and are not requirements; the host-name shape is.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).
1. Create a VPC with two private subnets, a cache subnet group over them and a security group admitting the Memcached port from in-VPC clients.
2. CreateCacheCluster(Engine='memcached', NumCacheNodes=2, that subnet group and security group), then poll DescribeCacheClusters until CacheClusterStatus='available'.
3. OBSERVE: ConfigurationEndpoint.Address is a bare IPv4 literal (e.g. '127.0.154.135'). EXPECT a DNS name whose first label is the CacheClusterId and whose third label is 'cfg', and per-node Endpoint Addresses with the node's CacheNodeId ('0001'/'0002') in that label position.
4. EXPECT then (currently unreachable): each node name resolves inside the VPC to a distinct address in the cluster's subnets, the configuration endpoint resolves to one of them, each node serves the Memcached text protocol ('set'/'get'/'version') without replicating the other's key, and 'config get cluster' lists exactly those host names, addresses and ports.
5. Re-replay elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc to confirm.
