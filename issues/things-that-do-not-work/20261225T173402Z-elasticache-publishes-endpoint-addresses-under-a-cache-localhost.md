Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-replication-group-explicit-port-read-back-tags-and-not-found
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-replication-group-explicit-port-read-back-tags-and-not-found elasticache-test-failover-letter-in-node-group-id-looked-up elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeReplicationGroups|2xx->2xx|$.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.NodeGroupMembers.NodeGroupMember.ReadEndpoint.Address
Issue-Key: elasticache|DescribeReplicationGroups|2xx->2xx|$.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.PrimaryEndpoint.Address
Issue-Key: elasticache|DescribeReplicationGroups|2xx->2xx|$.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.ReaderEndpoint.Address
Issue-Key: elasticache|DescribeCacheClusters|2xx->2xx|$.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Address
Issue-Key: elasticache|DescribeCacheClusters|2xx->2xx|$.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.ConfigurationEndpoint.Address
Issue-Key: elasticache|DeleteCacheCluster|2xx->2xx|$.DeleteCacheClusterResponse.DeleteCacheClusterResult.CacheCluster.ConfigurationEndpoint.Address
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 8b5ec8c774d6a828cb6d68cf866d2ad5b358e9e8

# ElastiCache publishes endpoint Addresses under a '.cache.localhost' host the emulator does not serve

> _Note: this issue was identified against the code base at commit `8b5ec8c774d6a828cb6d68cf866d2ad5b358e9e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplicationGroups

## Description
THIS BUNDLE CARRIES 4 CAUSES (Cause 1 of 4 .. Cause 4 of 4); ALL FOUR must be closed before submitting. They are the 4 divergence clusters of this wire replay (simparity-wire-aws-v1, 67 fixtures / 580 steps, 546 passed, 34 mismatched, score 94.1%) that the report binds to NO open issue and does NOT mark stub-blocked. The other 15 clusters are marked OWNED (14 by 20261225T043443Z-elasticache-describecacheparameters-per-family-catalogs-still-diverge-from.md and 20261223T104954Z-elasticache-reference-catalogs-serve-invented-content-for-engine.md) and were skipped.

All four causes are the same defect in different serializers: every Endpoint.Address the ElastiCache control plane publishes is synthesised in a '<...>.<region>.cache.localhost' domain whose host is NOT an address the emulator answers on, instead of the AWS-form cache endpoint hostname the fixture recorded. The replay verdict for every one of them is 'host_not_own'. The concrete cluster/group ids ('sim2real-probe-ec-mc-82e3a8c4', 'sim2real-probe-ec-rg-c53dee78'), the 'ga7wjm' DNS discriminator and the 'us-west-2'/'usw2' region tokens in the quoted strings are per-run and per-environment values and are NOT the requirement; the requirement is the SHAPE of the name and, above all, the RELATION that the published host is one the emulator serves the engine port on.

Cause 1 of 4 — DescribeReplicationGroups publishes PrimaryEndpoint.Address, ReaderEndpoint.Address and NodeGroupMembers[].ReadEndpoint.Address under '.cache.localhost'. Fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found, step task#5 (also elasticache-test-failover-letter-in-node-group-id-looked-up#task#8).
  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) — shape Endpoint {Address: 'The DNS hostname of the cache node.', Port: 'The port number that the cache engine is listening on.'}, documented 'Represents the information required for client programs to connect to a cache node. This value is read-only.'; NodeGroup.PrimaryEndpoint is 'The endpoint of the primary node in this node group (shard).', NodeGroup.ReaderEndpoint 'The endpoint of the replica nodes in this node group (shard). This value is read-only.' Recorded behavior: AWS returns, for a cluster-mode-disabled replication group, a primary endpoint of the form '<replication-group-id>.<6-char-dns-discriminator>.ng.0001.<region-short>.cache.amazonaws.com', a reader endpoint identical except for a '-ro' suffix on the group id ('<replication-group-id>-ro.<disc>.ng.0001.<region-short>.cache.amazonaws.com'), and a node-group member ReadEndpoint of '<replication-group-id>-<nnn>.<disc>.<nnnn>.<region-short>.cache.amazonaws.com'. Fixed text in those templates: the literal label 'ng', the node-group index label '0001', the '-ro' reader suffix and the '.cache.amazonaws.com' suffix. Variable parts from the request/state: the replication-group id, the node id, the shard index and the region short code; the DNS discriminator is per-resource.
  Emulator: returns 'master.<replication-group-id>.us-west-2.cache.localhost' for PrimaryEndpoint.Address, 'replica.<replication-group-id>.us-west-2.cache.localhost' for ReaderEndpoint.Address and '<replication-group-id>-001-0001.<replication-group-id>.us-west-2.cache.localhost' for the member ReadEndpoint.Address, at HTTP 200. The replay flags all three 'host_not_own': the announced host is not one of the emulator's own hosts.
  Why: a client that does the normal thing — DescribeReplicationGroups, read NodeGroups[0].PrimaryEndpoint.Address/Port, connect — connects to nothing, because the emulator announces an address other than the one it is reached on. The '.cache.localhost' labels also break any client that string-matches the documented '.cache.amazonaws.com' form or derives the reader endpoint by appending '-ro' to the primary.
  Fix: the replication-group endpoint publisher — the Endpoint.Address construction in the DescribeReplicationGroups/CreateReplicationGroup/ModifyReplicationGroup response serializer and the node-address allocator in the replication-group state. The published host must be an address the emulator serves the engine port on, and it must be built from the documented template rather than the 'master.'/'replica.' prefix scheme.
  Traces: elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#5, elasticache-test-failover-letter-in-node-group-id-looked-up#task#8.

Cause 2 of 4 — DescribeCacheClusters publishes a replication-group member's CacheNodes[].Endpoint.Address under the same '.cache.localhost' host. Fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found, step task#6.
  AWS: Smithy CacheNode.Endpoint is 'The hostname for connecting to this cache node.' Recorded behavior: for a cache cluster that is a member of a replication group, AWS returns '<replication-group-id>-<nnn>.<disc>.<nnnn>.<region-short>.cache.amazonaws.com' — the SAME name DescribeReplicationGroups publishes for that member's ReadEndpoint, so the two views agree. Fixed text: the '.cache.amazonaws.com' suffix and the zero-padded node/shard indices; variable parts: the group id, node id and region short code.
  Emulator: returns '<replication-group-id>-001-0001.<replication-group-id>.us-west-2.cache.localhost' at HTTP 200 — verdict 'host_not_own'.
  Why: besides being unreachable, this makes the per-node view disagree with AWS's naming, so a client that caches node hostnames from DescribeCacheClusters and compares them with the shard membership from DescribeReplicationGroups sees names that are internally consistent only in the emulator.
  Fix: the same node-address allocator, read by the DescribeCacheClusters response serializer when ShowCacheNodeInfo is set.
  Traces: elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#6.

Cause 3 of 4 — DescribeCacheClusters publishes a memcached cluster's ConfigurationEndpoint.Address under '.cache.localhost' with an extra numeric label. Fixture elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found, step task#17.
  AWS: Smithy CacheCluster.ConfigurationEndpoint — 'Represents a Memcached cluster endpoint which can be used by an application to connect to any node in the cluster. The configuration endpoint will always have .cfg in it.', with the model's own example 'mem-3.9dvc4r.cfg.usw2.cache.amazonaws.com:11211'. So the required form is '<cache-cluster-id>.<dns-discriminator>.cfg.<region-short>.cache.amazonaws.com' — fixed text: the '.cfg' label and the '.cache.amazonaws.com' suffix; variable parts: the cluster id from the request, the per-resource discriminator and the region short code. There is no numeric node label between the discriminator and '.cfg'.
  Emulator: returns '<cache-cluster-id>.000001.cfg.us-west-2.cache.localhost' at HTTP 200 — verdict 'host_not_own'. Two deviations: the host is not one the emulator serves, and the label before '.cfg' is a synthetic '000001' counter rather than a DNS discriminator.
  Why: memcached clients are configured from the configuration endpoint and use it for auto-discovery; an address nothing answers on makes the cluster unusable from the emulator, and the extra numeric label breaks anything that parses the documented '<id>.<disc>.cfg.<region>.cache.amazonaws.com' form.
  Fix: the memcached ConfigurationEndpoint construction in the cache-cluster state / DescribeCacheClusters response serializer.
  Traces: elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found#task#17.

Cause 4 of 4 — DeleteCacheCluster echoes the same unreachable ConfigurationEndpoint.Address. Fixture elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found, step task#18.
  AWS: Smithy DeleteCacheCluster returns the CacheCluster shape, so ConfigurationEndpoint carries the same documented '.cfg' form as in Cause 3; the delete response echoes the cluster as it stood, it does not re-derive the name.
  Emulator: returns '<cache-cluster-id>.000001.cfg.us-west-2.cache.localhost' at HTTP 200 — verdict 'host_not_own'. It is listed separately because it is a second serializer reading the same field, so fixing only DescribeCacheClusters leaves this response diverging.
  Why: a client that records the endpoint from the delete response (for teardown logging or to confirm which endpoint it was using) records a host that resolves to nothing.
  Fix: the DeleteCacheCluster response serializer must render the cluster's stored ConfigurationEndpoint through the same corrected builder as Cause 3, not a second copy of the '.cache.localhost' scheme.
  Traces: elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found#task#18.

Related but, per this replay report, NOT covering these four clusters (none carries their fixture#step replay keys, and the report marks all four unowned): 20261225T131416Z-elasticache-data-plane-replication-group-endpoints-are-published.md (behavioral corpus; same '.cache.localhost' symptom reached through PublishedUrlRejected in the behavioral harness, no wire fixture keys), 20261225T035041Z-elasticache-in-vpc-endpoint-dns-answers-127-0.md (DNS answering 127.0.0.0/8 outside the node's AZ subnet), 20261224T133511Z-elasticache-memcached-cache-cluster-endpoints-are-not-resolvable.md (memcached endpoints published as a raw IPv4 literal — the wire now shows a '.cache.localhost' NAME instead, so that issue's symptom is not what this replay observes), 20261130T013826Z-elasticache-cluster-mode-replication-group-is-one-backend.md and 20261206T201956Z-elasticache-describeserverlesscaches-publishes-emulator-allocated-ports-on-the-serverless.md.

## Evidence
Replay of trace set simparity-wire-aws-v1 against this checkout: emulator_up=true, bootstrap_signal=false, 67 fixtures replayed, 580 steps, 546 passed, 34 mismatched, 0 errored, 0 blocked, score 94.1%, 19 divergence clusters. 15 clusters are marked OWNED by an open issue and were skipped; 0 are stub-blocked. The 4 below are the survivors, all service=elasticache, all verdict=mismatch at expected_status 200 / actual_status 200.

Cause 1 — fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found, step task#5 (affected_count 2; also elasticache-test-failover-letter-in-node-group-id-looked-up#task#8), operation DescribeReplicationGroups:
  $.DescribeReplicationGroupsResponse.DescribeReplicationGroupsResult.ReplicationGroups.ReplicationGroup.NodeGroups.NodeGroup.PrimaryEndpoint.Address: host_not_own
    expected 'sim2real-probe-ec-rg-c53dee78.ga7wjm.ng.0001.usw2.cache.amazonaws.com'
    got      'master.sim2real-probe-ec-rg-c53dee78.us-west-2.cache.localhost'
  $...NodeGroup.ReaderEndpoint.Address: host_not_own
    expected 'sim2real-probe-ec-rg-c53dee78-ro.ga7wjm.ng.0001.usw2.cache.amazonaws.com'
    got      'replica.sim2real-probe-ec-rg-c53dee78.us-west-2.cache.localhost'
  $...NodeGroup.NodeGroupMembers.NodeGroupMember.ReadEndpoint.Address: host_not_own
    expected 'sim2real-probe-ec-rg-c53dee78-001.ga7wjm.0001.usw2.cache.amazonaws.com'
    got      'sim2real-probe-ec-rg-c53dee78-001-0001.sim2real-probe-ec-rg-c53dee78.us-west-2.cache.localhost'
  (The group id 'sim2real-probe-ec-rg-c53dee78', the discriminator 'ga7wjm' and the region tokens are this run's values. The requirement is the template — '<group-id>[-ro].<disc>.ng.0001.<region-short>.cache.amazonaws.com' and '<group-id>-<nnn>.<disc>.<nnnn>.<region-short>.cache.amazonaws.com' — and that the host is one the emulator serves.)

Cause 2 — fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found, step task#6, operation DescribeCacheClusters:
  $.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.CacheNodes.CacheNode.Endpoint.Address: host_not_own
    expected 'sim2real-probe-ec-rg-c53dee78-001.ga7wjm.0001.usw2.cache.amazonaws.com'
    got      'sim2real-probe-ec-rg-c53dee78-001-0001.sim2real-probe-ec-rg-c53dee78.us-west-2.cache.localhost'

Cause 3 — fixture elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found, step task#17, operation DescribeCacheClusters:
  $.DescribeCacheClustersResponse.DescribeCacheClustersResult.CacheClusters.CacheCluster.ConfigurationEndpoint.Address: host_not_own
    expected '<shaped-not-asserted>' (the fixture asserts the shape/ownership of the host, not a literal)
    got      'sim2real-probe-ec-mc-82e3a8c4.000001.cfg.us-west-2.cache.localhost'
  Expected (AWS/Smithy): '<cache-cluster-id>.<disc>.cfg.<region-short>.cache.amazonaws.com', per the model's documented example 'mem-3.9dvc4r.cfg.usw2.cache.amazonaws.com:11211'.

Cause 4 — same fixture, step task#18, operation DeleteCacheCluster:
  $.DeleteCacheClusterResponse.DeleteCacheClusterResult.CacheCluster.ConfigurationEndpoint.Address: host_not_own
    expected '<shaped-not-asserted>'
    got      'sim2real-probe-ec-mc-82e3a8c4.000001.cfg.us-west-2.cache.localhost'

No status code or error code diverges in any of the four clusters — every response is HTTP 200 as recorded; the divergence is entirely in the published Endpoint.Address values.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).

Cause 1 (fixture elasticache-replication-group-explicit-port-read-back-tags-and-not-found, step task#5; also elasticache-test-failover-letter-in-node-group-id-looked-up#task#8):
1. Create a VPC with subnets in two AZs and CreateCacheSubnetGroup over them.
2. CreateReplicationGroup (redis, cache.t3.micro, cluster mode disabled, explicit Port) and poll DescribeReplicationGroups until Status='available'.
3. Read NodeGroups[0].PrimaryEndpoint.Address, NodeGroups[0].ReaderEndpoint.Address and NodeGroups[0].NodeGroupMembers[0].ReadEndpoint.Address. OBSERVE 'master.<group-id>.<region>.cache.localhost', 'replica.<group-id>.<region>.cache.localhost' and '<group-id>-001-0001.<group-id>.<region>.cache.localhost'. EXPECT '<group-id>.<disc>.ng.0001.<region-short>.cache.amazonaws.com', '<group-id>-ro.<disc>.ng.0001.<region-short>.cache.amazonaws.com' and '<group-id>-001.<disc>.0001.<region-short>.cache.amazonaws.com', each on a host the emulator actually serves the engine port on.

Cause 2 (same fixture, step task#6):
4. Call DescribeCacheClusters(CacheClusterId='<group-id>-001', ShowCacheNodeInfo=true) for the member created by that replication group and read CacheNodes[0].Endpoint.Address. OBSERVE '<group-id>-001-0001.<group-id>.<region>.cache.localhost'. EXPECT the SAME name DescribeReplicationGroups publishes for that member's ReadEndpoint, i.e. '<group-id>-001.<disc>.0001.<region-short>.cache.amazonaws.com'.

Cause 3 (fixture elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found, step task#17):
5. In the same VPC, CreateCacheCluster(Engine='memcached', NumCacheNodes>=1) over a cache subnet group spanning two AZs and poll DescribeCacheClusters until CacheClusterStatus='available'.
6. Read CacheClusters[0].ConfigurationEndpoint.Address. OBSERVE '<cluster-id>.000001.cfg.<region>.cache.localhost'. EXPECT '<cluster-id>.<disc>.cfg.<region-short>.cache.amazonaws.com' (the '.cfg' label is required by the model; there is no numeric node label before it) on a host the emulator serves port 11211 on.

Cause 4 (same fixture, step task#18):
7. DeleteCacheCluster(CacheClusterId=<that cluster>) and read CacheCluster.ConfigurationEndpoint.Address from the response. OBSERVE the same '<cluster-id>.000001.cfg.<region>.cache.localhost'. EXPECT the response to echo the corrected documented form.

8. Re-replay all four bindings to confirm the fix: elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#5, elasticache-replication-group-explicit-port-read-back-tags-and-not-found#task#6, elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found#task#17 and elasticache-cache-subnet-group-mixed-case-name-lowercased-tags-second-zone-and-not-found#task#18.
