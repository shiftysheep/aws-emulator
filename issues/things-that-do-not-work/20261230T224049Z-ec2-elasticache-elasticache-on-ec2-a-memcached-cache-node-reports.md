Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elasticache.tgwc-memcached-cluster-resolves-to-isolated-route-table-and-group
Issue-Key: ec2__elasticache.tgwc-memcached-cluster-resolves-to-isolated-route-table-and-group|run#24|AssertionError|assert len(nodes) == 1 and nodes[0]["Endpoint"]["Port"] == c["ConfigurationEndpoint"]["Port"], f"nodes {nodes!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 4863fabc08be9b7a2636dc10bd065e7bf37027c2

# ElastiCache on EC2: a memcached cache node reports a loopback endpoint on a port that does not match the cluster's configuration endpoint

> _Note: this issue was identified against the code base at commit `4863fabc08be9b7a2636dc10bd065e7bf37027c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheClusters

## Description
Cause 1 of 1: a memcached cluster's per-node endpoint is served as a loopback address on an arbitrary local port instead of the node's in-VPC endpoint on the cluster's own port.

AWS: DescribeCacheClusters with ShowCacheNodeInfo returns, for a single-node memcached cluster, one CacheNodes entry whose Endpoint.Address is the node's DNS name inside the VPC (a name under the cache's domain, resolving to the address held by the cluster's requester-managed ENI in the cluster's subnet) and whose Endpoint.Port is the SAME port the cluster reports in ConfigurationEndpoint.Port — node and configuration endpoint share the cluster's port; the node address is never a loopback address (recorded behavior only: the Smithy model types Endpoint as Address/Port and constrains neither, so the relationship between the two endpoints and the in-VPC addressing come from recorded behavior).

Emulator: the node entry carries Endpoint.Address '127.0.0.1' and an ephemeral Endpoint.Port that differs from the cluster's ConfigurationEndpoint.Port, so neither the address family nor the port relationship holds. The specific address/port seen in a run is per-run; the requirements are that the address is the node's in-VPC endpoint (not loopback) and that its port equals ConfigurationEndpoint.Port.

Why: a client reads the node endpoint to connect to a specific node (memcached clients hash keys across nodes using exactly these endpoints) and to correlate the node with the ENI/security group/subnet the cluster was placed in. A loopback address is unreachable from anywhere but the emulator host, and a node port that disagrees with the configuration endpoint breaks auto-discovery, which hands clients the configuration endpoint's port for every node.

Fix: the cache-node endpoint derivation in the ElastiCache cluster state/serializer — derive the node address from the cluster's requester-managed ENI in its subnet and reuse the cluster's port.

Traces: ec2__elasticache.tgwc-memcached-cluster-resolves-to-isolated-route-table-and-group.

## Evidence
Grounded in the failing behavioral check listed under the suite's `### ec2__elasticache` heading.

Expected: exactly one CacheNodes entry whose Endpoint.Port equals the cluster's ConfigurationEndpoint.Port, with Endpoint.Address the node's in-VPC endpoint name.
Actual (emulator): CacheNodes == [{'CacheNodeId': '0001', 'CacheNodeStatus': 'available', 'Endpoint': {'Address': '127.0.0.1', 'Port': 33053}, 'ParameterGroupStatus': 'in-sync', 'CustomerAvailabilityZone': 'us-west-2a'}] — a loopback address and a port that is not the cluster's configuration-endpoint port. (The id, timestamp and the particular port number are per-run values; the divergence is the loopback address and the port mismatch.)

## Steps to Reproduce
1. Create a VPC with one subnet and a local-only route table, a security group, and an ElastiCache subnet group over that subnet.
2. CreateCacheCluster for memcached (single node) in that subnet group with that security group and TLS enabled; wait for 'available'.
3. DescribeCacheClusters with ShowCacheNodeInfo=True and compare CacheNodes[0].Endpoint.Address / .Port with the cluster's ConfigurationEndpoint.
Check: ec2__elasticache.tgwc-memcached-cluster-resolves-to-isolated-route-table-and-group.
