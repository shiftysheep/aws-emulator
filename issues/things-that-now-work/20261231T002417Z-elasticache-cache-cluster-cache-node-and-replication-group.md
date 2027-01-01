Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found elasticache-modify-replication-group-digit-led-user-group-id-looked-up elasticache-replication-group-explicit-port-read-back-tags-and-not-found elasticache-test-failover-letter-in-node-group-id-looked-up elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeCacheClusters|2xx->2xx|$.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.ConfigurationEndpoint.Port
Issue-Key: elasticache|DeleteCacheCluster|2xx->2xx|$.DeleteCacheClusterResponse.DeleteCacheClusterResult.CacheCluster.ConfigurationEndpoint.Port
Issue-Key: elasticache|DescribeReplicationGroups|2xx->2xx|$.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.NodeGroupMembers.NodeGroupMember.ReadEndpoint.Port
Issue-Key: elasticache|DescribeReplicationGroups|2xx->2xx|$.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.PrimaryEndpoint.Port
Issue-Key: elasticache|DescribeReplicationGroups|2xx->2xx|$.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.ReaderEndpoint.Port
Issue-Key: elasticache|DescribeCacheClusters|2xx->2xx|$.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Port
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: b038ce979634d338b50673141d245512f70379ac

# ElastiCache cache-cluster, cache-node and replication-group endpoints publish emulator-allocated listener ports instead of the cluster's configured engine port

> _Note: this issue was identified against the code base at commit `b038ce979634d338b50673141d245512f70379ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheClusters

## Description
THIS ISSUE CARRIES 4 CAUSES (Cause 1 of 4 .. Cause 4 of 4). All four steps answer HTTP 200 on both sides, so no HTTP status, no error code and no error message is involved — every divergence is wholly inside the 200 body, in an Endpoint.Port member. The shared fault is one thing: wherever the emulator materialises a com.amazonaws.elasticache#Endpoint for a cache cluster, a cache node or a replication-group node group, it fills Port with the ephemeral TCP port it happened to bind its own backing listener to on this boot, rather than with the port the cluster is configured with. The four causes below are the four distinct read paths that each carry that substitution, and each one has to be closed for a client to see a coherent port.

Shared AWS behaviour (cited once, applies to all four causes). Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): com.amazonaws.elasticache#Endpoint is a structure {Address: String 'The DNS hostname of the cache node', Port: Integer 'The port number that the cache engine is listening on'}, with the shape doc 'Represents the information required for client programs to connect to a cache node. This value is read-only.' CreateCacheCluster.Port / CreateReplicationGroup.Port are documented as 'The port number on which each of the cache nodes accepts connections'; when Port is omitted the engine default applies — 11211 for memcached, 6379 for redis/valkey (and, for a serverless cache, the fixed 6379 write / 6380 reader pair). The model constrains Port to an integer but not to a value, so the concrete numbers are 'recorded behavior only': the recordings show a memcached cluster created without Port publishing ConfigurationEndpoint.Port 11211, and redis/valkey clusters and replication groups publishing 6379 on every node endpoint. The general requirement is that Port is a property of the CLUSTER's configuration — the requested Port, else the engine default — that is identical on every endpoint of that cluster and identical in every run; only Address varies per account/region. It is never a per-node value and never a per-process value.

Cause 1 of 4 — DescribeCacheClusters publishes an allocated port in a Memcached cluster's ConfigurationEndpoint. Fixture elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found, step task#17.
AWS: as above; the memcached cluster in this fixture is created without an explicit Port, so ConfigurationEndpoint.Port is the memcached engine default 11211.
Emulator: answers 200 with $.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.ConfigurationEndpoint.Port = '33295' where the recording has '11211'. 33295 is a host-allocated listener port and changes on every boot.
Why: every memcached auto-discovery client reads the configuration endpoint and then talks the ASCII config protocol to it; libraries that fall back to the documented default 11211, security-group rules keyed to 11211, and IaC drift checks that assert the cluster came up on the default port all point at a port the emulator is not serving, for a reason unrelated to the client.
Fix: the endpoint projection in the DescribeCacheClusters read path (and the cache-cluster state that records the published configuration endpoint) must emit the cluster's stored configured port; the internal host-port mapping belongs in the emulator's own address table, not in the Port member it serves.
Traces: elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found#task#17.

Cause 2 of 4 — DeleteCacheCluster echoes the same allocated port in the returned CacheCluster's ConfigurationEndpoint. Fixture elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found, step task#18.
AWS: DeleteCacheCluster returns DeleteCacheClusterResult{CacheCluster: CacheCluster}; the CacheCluster it returns is the cluster as it stood when deletion began, so its ConfigurationEndpoint.Port is the same configured/default port the describe path publishes — 11211 for this memcached cluster.
Emulator: answers 200 with $.DeleteCacheClusterResponse.DeleteCacheClusterResult.CacheCluster.ConfigurationEndpoint.Port = '33295' where the recording has '11211'.
Why: a client that captures the terminal representation of a cluster from the delete response (for audit records, for a teardown report, or to re-create the cluster with the same configuration) records a per-boot number as the cluster's port.
Fix: this is a SECOND serialisation site, in the DeleteCacheCluster handler's CacheCluster projection — fixing the describe path alone leaves it diverging, so it must take the configured port from the same stored field.
Traces: elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found#task#18.

Cause 3 of 4 — DescribeReplicationGroups publishes allocated ports on PrimaryEndpoint, ReaderEndpoint and every NodeGroupMembers[].ReadEndpoint. Fixture elasticache-modify-replication-group-digit-led-user-group-id-looked-up, step task#8.
AWS: a replication group's NodeGroups[].PrimaryEndpoint.Port, NodeGroups[].ReaderEndpoint.Port and NodeGroups[].NodeGroupMembers[].ReadEndpoint.Port all report the group's configured port — 6379 for these redis/valkey groups, which do not override Port. All three members carry the SAME value for a given group.
Emulator: answers 200 with all three members set to '39369' where the recording has '6379' on each: $...ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.PrimaryEndpoint.Port, $...NodeGroups.NodeGroup.ReaderEndpoint.Port and $...NodeGroups.NodeGroup.NodeGroupMembers.NodeGroupMember.ReadEndpoint.Port.
Why: a redis/valkey client is configured straight from DescribeReplicationGroups — the primary endpoint for writes, the reader endpoint for reads. Against the emulator that configuration is valid only for the boot it was read on, and any client or template that pins the engine default 6379 connects nowhere.
Fix: the node-group endpoint projection in the DescribeReplicationGroups read path, sourcing all three endpoint members from the replication group's stored configured port.
Traces: elasticache-modify-replication-group-digit-led-user-group-id-looked-up#task#8; same cluster also at elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#5, elasticache-test-failover-letter-in-node-group-id-looked-up#task#8, elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key#task#6 and #task#7.

Cause 4 of 4 — DescribeCacheClusters(ShowCacheNodeInfo) publishes an allocated port on CacheNodes[].Endpoint. Fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found, step task#6.
AWS: with ShowCacheNodeInfo the per-node CacheNodes[].Endpoint.Port is the cluster's configured port — 6379 here — and is the same on every node of the cluster and the same as the replication group's endpoints.
Emulator: answers 200 with $.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Port = '44269' where the recording has '6379'. Note this is a THIRD, independent allocation: in the same corpus run the replication group covering this cluster published 39369 (Cause 3) while its member node published 44269, so the emulator's nodes and groups do not even agree with each other.
Why: beyond the per-boot instability, a client that cross-checks a node endpoint against its group's primary endpoint (which is how a reader/writer split or a failover check is validated) sees two different ports for one cache node and concludes the topology is inconsistent.
Fix: the per-node endpoint projection in the DescribeCacheClusters ShowCacheNodeInfo path must read the same stored configured port as the group projection, so that node, configuration and group endpoints are one value.
Traces: elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#6.

NOT already filed. The replay reports all four clusters with stub_path '' and owned_by [], so no open issue carries their replay keys. Named for context, none of which covers these steps: 20261206T201956Z-elasticache-describeserverlesscaches-publishes-emulator-allocated-ports-on-the-serverless.md owns the SAME shared fault but only on the serverless-cache Endpoint/ReaderEndpoint keys (the replay marks elasticache-serverless-cache-iam-user-endpoint-discovery#task#11 owned_by it); 20261230T234839Z-elasticache-cache-cluster-and-replication-group-endpoints-publish.md states the same root cause but is a BEHAVIORAL issue from the simparity-behavioral-aws-v1 suite and carries no wire replay key, so a fix gated on it would never re-replay these four wire steps; 20261230T224049Z-ec2-elasticache-elasticache-on-ec2-a-memcached-cache-node-reports.md covers the node-vs-configuration-endpoint disagreement; 20261225T173402Z-elasticache-publishes-endpoint-addresses-under-a-cache-localhost.md and 20261225T035041Z-elasticache-in-vpc-endpoint-dns-answers-127-0.md concern Endpoint.Address, not Port.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (detail '/__admin/health answered 200 and the :46335 data listener accepts'), bootstrap_signal false, 70 fixtures replayed, 589 steps total, 546 passed, 43 mismatched, 0 errored, 0 blocked, 23 divergence clusters, score_pct 92.7.

Cause 1 — cluster: service 'elasticache', operation DescribeCacheClusters, fixture elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found, step task#17, verdict 'mismatch', expected_status 200 / actual_status 200 (body-only), affected_count 1, stub_path '', owned_by [].
- $.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.ConfigurationEndpoint.Port: value_mismatch (expected '11211', got '33295')
divergence_key: service=elasticache|DescribeCacheClusters|status=200->200|keys=$...CacheClusters.CacheCluster.ConfigurationEndpoint.Port

Cause 2 — cluster: operation DeleteCacheCluster, fixture elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found, step task#18, expected 200 / actual 200, affected_count 1, stub_path '', owned_by [].
- $.DeleteCacheClusterResponse.DeleteCacheClusterResult.CacheCluster.ConfigurationEndpoint.Port: value_mismatch (expected '11211', got '33295')
divergence_key: service=elasticache|DeleteCacheCluster|status=200->200|keys=$...DeleteCacheClusterResult.CacheCluster.ConfigurationEndpoint.Port

Cause 3 — cluster: operation DescribeReplicationGroups, fixture elasticache-modify-replication-group-digit-led-user-group-id-looked-up, step task#8, expected 200 / actual 200, affected_count 5, stub_path '', owned_by []. Affected members: elasticache-modify-replication-group-digit-led-user-group-id-looked-up#task#8, elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#5, elasticache-test-failover-letter-in-node-group-id-looked-up#task#8, elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key#task#6, elasticache-valkey-replication-group-default-at-rest-encryption-reports-service-managed-key#task#7.
- $...ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.NodeGroupMembers.NodeGroupMember.ReadEndpoint.Port: value_mismatch (expected '6379', got '39369')
- $...ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.ReaderEndpoint.Port: value_mismatch (expected '6379', got '39369')
- $...ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.PrimaryEndpoint.Port: value_mismatch (expected '6379', got '39369')
divergence_key: service=elasticache|DescribeReplicationGroups|status=200->200|keys=$...NodeGroupMember.ReadEndpoint.Port,$...NodeGroup.PrimaryEndpoint.Port,$...NodeGroup.ReaderEndpoint.Port

Cause 4 — cluster: operation DescribeCacheClusters, fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found, step task#6, expected 200 / actual 200, affected_count 1, stub_path '', owned_by [].
- $.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Port: value_mismatch (expected '6379', got '44269')
divergence_key: service=elasticache|DescribeCacheClusters|status=200->200|keys=$...CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Port

The expected values are the engine defaults the recordings publish (11211 memcached, 6379 redis/valkey) and are stable across runs. The emulator's 33295 / 39369 / 44269 are host-allocated listener ports that differ per boot and differ from one another within a single run — that instability and mutual disagreement is the defect, not the particular numbers.

Model evidence (smithy_query, model_path services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): com.amazonaws.elasticache#Endpoint{Address: String 'The DNS hostname of the cache node', Port: Integer 'The port number that the cache engine is listening on'}, shape doc 'Represents the information required for client programs to connect to a cache node. This value is read-only.' DescribeCacheClusters -> CacheClusterMessage{Marker, CacheClusters: CacheClusterList}, input {CacheClusterId, MaxRecords, Marker, ShowCacheNodeInfo, ShowCacheClustersNotInReplicationGroups}, errors CacheClusterNotFoundFault (404 / CacheClusterNotFound), InvalidParameterCombinationException (400 / InvalidParameterCombination), InvalidParameterValueException (400 / InvalidParameterValue). DeleteCacheCluster -> DeleteCacheClusterResult{CacheCluster}. DescribeReplicationGroups -> ReplicationGroupMessage{Marker, ReplicationGroups}, errors InvalidParameterCombinationException (400), InvalidParameterValueException (400), ReplicationGroupNotFoundFault (404 / ReplicationGroupNotFoundFault). No modeled error is reached: all four steps answer 200 on both sides. The model pins no numeric value for Port, hence 'recorded behavior only' for 11211/6379.

## Steps to Reproduce
1. git clone the project repository and build/boot the emulator from that checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1) against it.
3. Cause 1 and 2: replay fixture elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found through step task#17 (create a cache subnet group and a memcached cache cluster with no explicit Port, then DescribeCacheClusters) and step task#18 (DeleteCacheCluster on the same cluster). Read CacheCluster.ConfigurationEndpoint.Port in each 200 body: the recordings have 11211 (the memcached engine default), the emulator has a host-allocated port (33295 in this run) in both.
4. Cause 3: replay fixture elasticache-modify-replication-group-digit-led-user-group-id-looked-up through step task#8 (DescribeReplicationGroups after a ModifyReplicationGroup) and read NodeGroups[].PrimaryEndpoint.Port, NodeGroups[].ReaderEndpoint.Port and NodeGroups[].NodeGroupMembers[].ReadEndpoint.Port: the recording has 6379 on all three, the emulator has one allocated port (39369) on all three.
5. Cause 4: replay fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found through step task#6 (DescribeCacheClusters with ShowCacheNodeInfo over the group's member cluster) and read CacheNodes[].Endpoint.Port: the recording has 6379, the emulator has a different allocated port again (44269) — note it does not even match the 39369 its own replication-group read published for the same cluster in step task#5 of that fixture.
6. Reboot the emulator and replay the same steps: every one of those ports changes, confirming they are per-boot listener allocations rather than the cluster's configured engine port.
7. All four steps answer HTTP 200 in both the recording and the emulator; the divergence is entirely in the body.
