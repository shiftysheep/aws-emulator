Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc elasticache.redis-custom-port-reaches-node-primary-and-reader-endpoints elasticache.valkey-replication-group-without-transit-encryption-choice-rejected
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc|run#21|AssertionError|assert config["Port"] == _PORT, f"configuration endpoint port {config['Port']!r}"
Issue-Key: elasticache.redis-custom-port-reaches-node-primary-and-reader-endpoints|run#30|AssertionError|assert node_endpoint["Port"] == _PORT, (
Issue-Key: elasticache.valkey-replication-group-without-transit-encryption-choice-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 000fdd7e5ec51f486183205ec50a306cea470bf8

# ElastiCache cache-cluster and replication-group endpoints publish emulator-allocated ports instead of the cluster's configured port, and a valkey CreateReplicationGroup with TransitEncryptionEnabled unset is accepted instead of refused

> _Note: this issue was identified against the code base at commit `000fdd7e5ec51f486183205ec50a306cea470bf8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheClusters

## Description
Two net-new root causes in the elasticache emulator, both grounded in failing behavioral checks.

Cause 1 of 2: every Endpoint a cache cluster or replication group publishes carries an emulator-allocated listener port, not the port the cluster was configured with.
AWS: Smithy (com-amazonaws-elasticache-amazonelasticachev9) documents CreateCacheCluster.Port / CreateReplicationGroup.Port as "The port number on which each of the cache nodes accepts connections." Every endpoint ElastiCache then publishes for that cluster — CacheNodes[].Endpoint.Port from DescribeCacheClusters(ShowCacheNodeInfo=true), ConfigurationEndpoint.Port for a Memcached cluster, and NodeGroups[].PrimaryEndpoint.Port / ReaderEndpoint.Port / NodeGroupMembers[].ReadEndpoint.Port from DescribeReplicationGroups — reports exactly that number. When Port is omitted, the engine default applies (11211 for memcached, 6379 for redis/valkey). The port is a property of the cluster's configuration, identical on every node of the cluster, and never a per-node or per-run value.
Emulator: it reports whatever ephemeral TCP port it bound the backing listener to. A Memcached cluster created with the default port answered ConfigurationEndpoint.Port 38807 instead of 11211 (check memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc). A redis cluster created with Port=6390 answered CacheNodes[0].Endpoint.Port 46243 instead of 6390 (check redis-custom-port-reaches-node-primary-and-reader-endpoints). The replayed value differs on every run, so the defect is the substitution of an allocated port for the configured one, not the particular number.
Why: a client reads the endpoint from the API and connects to it. Any client that instead uses the port it asked for — or the engine default it is entitled to, which is what every memcached auto-discovery client and every library default does — connects to a closed port. Code that asserts the cluster came up on the port it requested (IaC drift checks, security-group rules keyed to the port, client config generated from DescribeCacheClusters) is wrong against the emulator even though the request was honoured on paper.
Fix: in the elasticache state/serializer that materialises Endpoint values for cache nodes, configuration endpoints and node-group primary/reader/read endpoints: the published Port must come from the cluster's stored configured port (request Port, else the engine default), with any internal host-port mapping kept out of the API representation. Related but distinct open issues cover other symptoms of the same family and do NOT cover these two checks: 20261206T201956Z-elasticache-describeserverlesscaches-publishes-emulator-allocated-ports-on-the-serverless.md (serverless caches only), 20261230T224049Z-ec2-elasticache-elasticache-on-ec2-a-memcached-cache-node-reports.md (node-vs-configuration-endpoint port disagreement), 20261225T173402Z-elasticache-publishes-endpoint-addresses-under-a-cache-localhost.md and 20261225T035041Z-elasticache-in-vpc-endpoint-dns-answers-127-0.md (endpoint Address, not Port).
Traces: elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc (AssertionError: configuration endpoint port 38807), elasticache.redis-custom-port-reaches-node-primary-and-reader-endpoints (AssertionError: the cluster's node endpoint serves port 46243, expected 6390).

Cause 2 of 2: CreateReplicationGroup for Engine=valkey with TransitEncryptionEnabled omitted is accepted instead of refused.
AWS: recorded behavior only — the Smithy model marks TransitEncryptionEnabled optional with "Default: false" and documents it for the redis engine; it states no valkey rule. The recording shows AWS refusing a valkey replication group whose transit-encryption choice is unset: HTTP 400, error code InvalidParameterValue (modeled error InvalidParameterValueException, awsQueryError code InvalidParameterValue, httpResponseCode 400) with the message "You must specify a value (true or false) for the parameter TransitEncryptionEnabled." That message is entirely fixed text — the only variable part is the parameter name TransitEncryptionEnabled, which names the member of the request that was omitted. After the refusal nothing is created, so DescribeReplicationGroups on that id answers ReplicationGroupNotFoundFault with "ReplicationGroup <ReplicationGroupId> not found." (fixed text around the id taken from the request).
Emulator: the same request (Engine=valkey, EngineVersion=8.2, CacheNodeType=cache.t3.micro, NumCacheClusters=1, a subnet group and a security group, no TransitEncryptionEnabled) returns HTTP 200 with a ReplicationGroup in Status 'creating' and TransitEncryptionEnabled defaulted to false, so the group exists and the follow-on not-found read cannot happen.
Why: a client that relies on AWS to force an explicit in-transit-encryption decision for valkey silently gets an unencrypted group. Negative-path tests and guardrails that assert the refusal pass against AWS and fail against the emulator, and the emulator's state diverges by holding a group AWS never created.
Fix: in the CreateReplicationGroup handler's validation for the elasticache service — before any state is written, when Engine is valkey and TransitEncryptionEnabled is absent, refuse with InvalidParameterValue and the message above.
Traces: elasticache.valkey-replication-group-without-transit-encryption-choice-rejected (AssertionError: expected a refusal, the call succeeded).

## Evidence
Cause 1:
- elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc — expected ConfigurationEndpoint.Port == 11211 (memcached default, Port not supplied); got `AssertionError: configuration endpoint port 38807`.
- elasticache.redis-custom-port-reaches-node-primary-and-reader-endpoints — CreateCacheCluster(Engine=redis, Port=6390) then DescribeCacheClusters(ShowCacheNodeInfo=True): expected CacheNodes[0].Endpoint.Port == 6390; got `AssertionError: the cluster's node endpoint serves port 46243, expected 6390`. The same check goes on to require NodeGroups[0].PrimaryEndpoint.Port, ReaderEndpoint.Port and every NodeGroupMembers[].ReadEndpoint.Port of a Port=6390 replication group to read 6390.

Cause 2:
- elasticache.valkey-replication-group-without-transit-encryption-choice-rejected — expected: ClientError, code `InvalidParameterValue`, message `You must specify a value (true or false) for the parameter TransitEncryptionEnabled.`; then DescribeReplicationGroups(<id>) -> `ReplicationGroupNotFoundFault` / `ReplicationGroup <id> not found.`. Actual: HTTPStatusCode 200 and `{'ReplicationGroup': {'ReplicationGroupId': '<id>', 'Status': 'creating', ..., 'TransitEncryptionEnabled': False, 'Engine': 'valkey', ...}}` (ids, addresses, ports and timestamps in that body are per-run values, not requirements).

## Steps to Reproduce
Cause 1 (configured port):
1. Create a VPC with two subnets and an ElastiCache cache subnet group over them.
2. `create_cache_cluster(CacheClusterId=<id>, Engine='redis', CacheNodeType='cache.t3.micro', NumCacheNodes=1, Port=6390, CacheSubnetGroupName=<sng>)` and wait for `available`.
3. `describe_cache_clusters(CacheClusterId=<id>, ShowCacheNodeInfo=True)` -> CacheNodes[0].Endpoint.Port is an emulator-allocated port, not 6390.
4. `create_replication_group(..., Engine='redis', NumCacheClusters=2, Port=6390, CacheSubnetGroupName=<sng>)`, wait for `available`, then `describe_replication_groups` -> NodeGroups[0].PrimaryEndpoint.Port / ReaderEndpoint.Port / NodeGroupMembers[].ReadEndpoint.Port likewise diverge from 6390.
5. Same with a memcached cluster created without Port: ConfigurationEndpoint.Port is not 11211.

Cause 2 (valkey transit-encryption choice):
1. Create a cache subnet group over a private subnet.
2. `create_replication_group(ReplicationGroupId=<id>, ReplicationGroupDescription='...', Engine='valkey', EngineVersion='8.2', CacheNodeType='cache.t3.micro', NumCacheClusters=1, CacheSubnetGroupName=<sng>, SecurityGroupIds=[<sg>])` with no TransitEncryptionEnabled.
3. Expected HTTP 400 InvalidParameterValue 'You must specify a value (true or false) for the parameter TransitEncryptionEnabled.'; the emulator returns 200 and creates the group.
4. `describe_replication_groups(ReplicationGroupId=<id>)` — expected ReplicationGroupNotFoundFault; the emulator returns the group.
