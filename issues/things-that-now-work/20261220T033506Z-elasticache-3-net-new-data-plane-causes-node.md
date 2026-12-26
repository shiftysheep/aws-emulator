Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.replication-group-node-and-reader-endpoints-resolve-to-node-addresses elasticache.replication-group-primary-endpoint-follows-the-promoted-replica elasticache.deleted-replication-group-endpoints-stop-resolving-rejected elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc elasticache.elasticache-concurrent-incr-on-one-key-loses-no-increments elasticache.elasticache-redis-maxmemory-policy-evicts-under-pressure elasticache.elasticache-lua-eval-atomicity-and-script-cache
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.replication-group-node-and-reader-endpoints-resolve-to-node-addresses|_only_address#8|AssertionError|assert res["rcode"] == 0, f"{what} {name} answered rcode {res['rcode']!r}, expected 0"
Issue-Key: elasticache.replication-group-primary-endpoint-follows-the-promoted-replica|_only_address#8|AssertionError|assert res["rcode"] == 0, f"{what} {name} answered rcode {res['rcode']!r}, expected 0"
Issue-Key: elasticache.deleted-replication-group-endpoints-stop-resolving-rejected|_only_address#6|AssertionError|assert res["rcode"] == 0, f"{what} {name} answered rcode {res['rcode']!r}, expected 0"
Issue-Key: elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc|_talk#35|AssertionError|assert "bytes" in body, f"memcached exchange with {ip} failed: {body.get('error')!r}"
Issue-Key: elasticache.elasticache-concurrent-incr-on-one-key-loses-no-increments|_ready_prober#10|TimeoutError|raise TimeoutError(f"a RESP connection to {subject} at {host}:{port}: the run budget ended first; not graded")
Issue-Key: elasticache.elasticache-redis-maxmemory-policy-evicts-under-pressure|_ready_prober#18|TimeoutError|raise TimeoutError(f"a RESP connection to {subject} at {host}:{port}: the run budget ended first; not graded")
Issue-Key: elasticache.elasticache-lua-eval-atomicity-and-script-cache|_invoke#9|Timeout|resp = lam.invoke(FunctionName=fn, InvocationType="RequestResponse",
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 4036a26d491e2ac10a0297d75c9263f5517fa365

# ElastiCache: 3 net-new data-plane causes — node ReadEndpoint.Address is published as a raw loopback IP literal that the in-VPC resolver answers SERVFAIL for, memcached node addresses accept no TCP connection, and three redis data-plane checks reach no verdict inside the per-check ceiling

> _Note: this issue was identified against the code base at commit `4036a26d491e2ac10a0297d75c9263f5517fa365`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReplicationGroups

## Description
THIS BUNDLE CARRIES 3 CAUSES (Cause 1 of 3 .. Cause 3 of 3); all three must be closed before submitting. They are grounded in the 7 failing `elasticache` behavioral checks of this replay that the report binds to no open issue and does not mark ALREADY FILED (every other elasticache failure in the report is marked OWNED and was skipped).

Cause 1 of 3 — NodeGroupMembers[].ReadEndpoint.Address is published as a raw IPv4 loopback LITERAL, not a DNS hostname, so the in-VPC resolver answers rcode 2 (SERVFAIL) for it and no client can resolve a node endpoint. Failing checks: elasticache.replication-group-node-and-reader-endpoints-resolve-to-node-addresses, elasticache.replication-group-primary-endpoint-follows-the-promoted-replica, elasticache.deleted-replication-group-endpoints-stop-resolving-rejected.
  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) — Endpoint{Address: 'The DNS hostname of the cache node.', Port: 'The port number that the cache engine is listening on.'}, doc 'Represents the information required for client programs to connect to a cache node. This value is read-only.'; NodeGroupMember.ReadEndpoint targets Endpoint and is documented 'The information required for client programs to connect to a node for read operations'; NodeGroup.PrimaryEndpoint/ReaderEndpoint likewise. The model therefore REQUIRES Address to be a DNS hostname. Recorded behavior for its shape: ElastiCache mints node names under the regional ElastiCache zone `*.cache.amazonaws.com` (per-member `<cache-cluster-id>.<cluster-token>.<shard>.<region-short>.cache.amazonaws.com`), each of which resolves, from inside the group's VPC, to exactly ONE A record that is an address inside the SUBNET of that node's PreferredAvailabilityZone, distinct per node; the reader endpoint resolves only to addresses of the group's own nodes. The generated cluster token, region short code and the concrete addresses are per-environment and are NOT the requirement — the requirements are (a) Address is a resolvable DNS name, (b) it resolves to one in-zone node address, (c) node addresses are distinct per node.
  Emulator: Address is the literal text of a synthetic loopback address (this run served '127.0.165.75', '127.0.180.145', '127.0.167.145' in NodeGroupMembers.NodeGroupMember.ReadEndpoint.Address). Asking the in-VPC resolver for that published Address answers rcode 2 — 'node endpoint <address> answered rcode 2, expected 0'. Because the value is an IP literal rather than a name it can never resolve, and the 127.0.0.0/8 value is also outside the node's AZ subnet (the groups in these checks sit on 172.31.0.0/16 subnets), so even the follow-on in-zone assertion could not hold.
  Why: a cache client is handed these addresses straight out of DescribeReplicationGroups and resolves them; it gets SERVFAIL and cannot connect to any node. Every failover/endpoint behaviour a client depends on is unobservable: the primary endpoint cannot be followed to a promoted replica, the reader endpoint cannot be shown to answer only node addresses, and a client cannot even tell a DELETED group's endpoints from a live one's because the live one never resolved either. Code that derives per-AZ placement or pins a replica by name breaks outright.
  Fix: the ElastiCache replication-group endpoint builder / ReplicationGroup serializer and the emulator's in-VPC DNS zone for cache endpoints — PrimaryEndpoint / ReaderEndpoint / NodeGroupMembers[].ReadEndpoint must carry a DNS NAME in the AWS label scheme, that name must be served by the emulator's resolver, and it must answer a single A record naming an address in the node's own AZ subnet, distinct per node.
  Related but NOT covering: open issue 20261217T083454Z-elasticache-replication-group-and-cache-node-endpoints-are.md records the same component publishing '*.cache.localhost' NAMES on the wire corpus; the behavioral in-VPC path above publishes an IP LITERAL and is reported with no owner. Open issue 20261130T013826Z-elasticache-cluster-mode-replication-group-is-one-backend.md covers only the cluster-mode-ENABLED fan-out (3 shards at one address) and does not carry these replay keys.
  Traces: the three failing check ids above; each aborts in _only_address at 'assert res["rcode"] == 0'.

Cause 2 of 3 — a memcached cluster's node endpoints resolve correctly in-VPC but nothing accepts a TCP connection at the resolved address, so the memcached text protocol and auto-discovery are never served. Failing check: elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc.
  AWS: Smithy — Endpoint doc 'Represents the information required for client programs to connect to a cache node'; CacheCluster.CacheNodes[].Endpoint and ConfigurationEndpoint target it. Recorded behavior: each memcached node endpoint resolves in-VPC to one in-subnet address and that address ACCEPTS TCP on the cluster's engine port, speaking the memcached text protocol — 'set <key> 0 60 5' answers 'STORED\r\n', 'get <key>' answers 'VALUE <key> 0 5\r\n<value>\r\nEND\r\n', a key stored on the other node answers 'END\r\n' (nodes do not replicate), 'version' answers 'VERSION <EngineVersion>\r\n' matching the cluster's EngineVersion, and 'config get cluster' answers 'CONFIG cluster 0 <bytes>\r\n<version>\n<host>|<ip>|<port> <host>|<ip>|<port>\n\r\nEND\r\n' listing every node. The fixed text of those replies is the requirement; the hosts, ips and ports in them come from the cluster's own nodes.
  Emulator: the control-plane legs pass — node ids are ['0001','0002'], each Endpoint.Address is a '<cluster>.<x>.<node-id>....' name, both names resolve in-VPC to distinct in-subnet addresses and the ConfigurationEndpoint resolves to a subset of them. The data-plane leg then fails on the very first exchange: connecting to the resolved node address from inside the cluster's own VPC raises "connect: OSError(101, 'Network is unreachable')" (this run: 172.31.128.4). Nothing is listening at the address the emulator told the client to use, so not one memcached command is answered.
  Why: an endpoint that cannot be connected to is not a data plane. A memcached client that discovers nodes through the configuration endpoint and then opens connections to them gets an unreachable-network error; store/fetch, the per-node (non-replicating) key placement, the engine version banner and the 'config get cluster' auto-discovery listing — the whole reason an application uses memcached on ElastiCache — are all unavailable.
  Fix: the ElastiCache memcached node data-plane — the per-node address published for an in-VPC cache cluster must be an address the emulator actually accepts connections on, and a memcached text-protocol listener must serve it on the cluster's engine port (including 'config get cluster').
  Related but NOT covering: open issue 20261214T184003Z-elasticache-memcached-configurationendpoint-is-published-on-an-unserved.md concerns the ConfigurationEndpoint being published on an unserved 'cache.localhost' host; here the configuration endpoint and the node names DO resolve to in-subnet addresses and the defect is that those addresses accept no connection.
  Traces: elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc (aborts in _talk at 'assert "bytes" in body').

Cause 3 of 3 — three redis data-plane checks reach NO VERDICT inside the per-check ceiling: the create→available provisioning walk consumes the entire budget, so the engine legs are never graded. Failing checks: elasticache.elasticache-concurrent-incr-on-one-key-loses-no-increments, elasticache.elasticache-redis-maxmemory-policy-evicts-under-pressure, elasticache.elasticache-lua-eval-atomicity-and-script-cache.
  AWS: recorded behavior only — against AWS each of these checks completes its control-plane staging and then grades engine behaviour: concurrent INCR on one key from many connections loses no increment (the final value equals the number of increments); a cache whose maxmemory-policy evicts under pressure drops keys per the configured policy rather than erroring; and Lua runs server-side — SCRIPT LOAD returns the body's SHA1, EVALSHA matches EVAL byte for byte, an unloaded or flushed digest is refused '-NOSCRIPT', a failing script keeps earlier writes, and no other client interleaves during a script.
  Emulator: all three end with no assertion graded. Two abort in _ready_prober with 'TimeoutError: a RESP connection to cache cluster <id> at <host>:<port>: the run budget ended first; not graded' (this run 127.0.152.231:6379 and 127.0.167.231:6379) — i.e. the whole check budget was spent before the advertised endpoint ever answered a PING; the third is cut outright: 'Check timed out after 60.0s'. The emulator reports a cluster as provisioning and only advances its status on a subsequent poll, so each sequential status wait costs a client a full poll interval and the data-plane phase is never reached.
  Why: a client sees a cache that takes a multiple of the poll interval to become usable, and the emulator never demonstrates the engine semantics these checks exist to pin — concurrency safety of INCR, eviction under maxmemory pressure and Lua atomicity/script-cache behaviour all stay unverified, so an application can pass locally and fail on AWS (or vice versa) on any of them.
  Fix: the ElastiCache cache-cluster/replication-group status state machine (advance create→available on elapsed time rather than only when polled, so staging does not cost one poll interval per step) and the redis data-plane that must then answer PING at the advertised endpoint.
  Related but NOT covering: open issue 20261212T191622Z-elasticache-two-lifecycle-flows-reach-no-verdict-inside-the-per-check-ceiling.md names the same mechanism but carries only its own two lifecycle check ids; the three above are reported with no owner.
  Traces: the three failing check ids above.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 201/232 passed (86.6%); 24 mismatched, 7 errored, 0 skipped, 0 unloadable. Per service: cloudformation__elasticache 0/10, dynamodb__ec2__elasticache 2/2, ec2__ecs__elasticache 2/2, ec2__elasticache 15/15, elasticache 180/199 (19 failed), elasticache__logs 1/2, elasticache__sns 1/2. Under the report heading `### elasticache`, 12 of the 19 failures are marked OWNED by an open issue and were skipped; the 7 below are the survivors.

Cause 1 — node endpoint published as an IP literal, in-VPC resolver answers rcode 2:
  [mismatch] elasticache.replication-group-node-and-reader-endpoints-resolve-to-node-addresses
    File "check_elasticache_replication_group_node_and_reader_endpoints_resolve_to_node_addresses.py", line 421, in run
      addr = _only_address(res, m["host"], "node endpoint")
    line 208, in _only_address: assert res["rcode"] == 0, ...
    AssertionError: node endpoint 127.0.165.75 answered rcode 2, expected 0
  [mismatch] elasticache.replication-group-primary-endpoint-follows-the-promoted-replica
    line 425, in run: ips[m["id"]] = _only_address(_ask(ctx, stage, m["host"]), m["host"], "node endpoint")
    AssertionError: node endpoint 127.0.180.145 answered rcode 2, expected 0
  [mismatch] elasticache.deleted-replication-group-endpoints-stop-resolving-rejected
    line 416, in run: node_ip = _only_address(_ask(ctx, stage, node["host"]), node["host"], "node endpoint")
    AssertionError: node endpoint 127.0.167.145 answered rcode 2, expected 0
  The name asked of the resolver is exactly the value the emulator published: the checks read it as m["host"] = NodeGroupMembers[].ReadEndpoint.Address (helper `_members`), so that member is being served an IPv4 literal where the model declares 'The DNS hostname of the cache node.'. Expected: rcode 0 with exactly one A record whose address lies in ipaddress.ip_network(cidrs[member PreferredAvailabilityZone]) and is distinct per node; the reader endpoint answering, over 6 repeated queries, only addresses belonging to the group's nodes. The specific literals 127.0.165.75 / 127.0.180.145 / 127.0.167.145 are this run's values and are not requirements.

Cause 2 — memcached node address accepts no connection:
  [mismatch] elasticache.memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc
    File "check_elasticache_memcached_nodes_serve_text_protocol_and_autodiscovery_in_vpc.py", line 443, in run
      stored = _talk(ctx, relay, ip, b"set " + key + b" 0 60 5\r\n" + value + b"\r\n", b"\r\n")
    line 274, in _talk: assert "bytes" in body, f"memcached exchange with {ip} failed: {body.get('error')!r}"
    AssertionError: memcached exchange with 172.31.128.4 failed: "connect: OSError(101, 'Network is unreachable')"
  Stage reached before the failure (all passing): a 2-node memcached cluster with CacheNodeIds ['0001','0002']; each CacheNodes[].Endpoint.Address matching '<cluster>.<x>.<node-id>...' with Port = the engine port; both names resolving in-VPC to exactly one distinct in-subnet address each; the ConfigurationEndpoint resolving to a subset of those node addresses. Expected next: 'set' → b'STORED\r\n', 'get' → b'VALUE <key> 0 5\r\n<value>\r\nEND\r\n', the other node's key → b'END\r\n', 'version' → b'VERSION <EngineVersion>\r\n', 'config get cluster' → b'CONFIG cluster 0 <len>\r\n<version>\n<host>|<ip>|<port> <host>|<ip>|<port>\n\r\nEND\r\n'. Observed: the TCP connect itself fails. The address 172.31.128.4 is this run's value.

Cause 3 — no verdict inside the per-check ceiling:
  [error] elasticache.elasticache-concurrent-incr-on-one-key-loses-no-increments
    line 820, in run: probe = _ready_prober(ctx, host, port, tls=False, ...)
    line 548, in _ready_prober: raise TimeoutError(...)
    TimeoutError: a RESP connection to cache cluster sim2real-behav-ecinc-0c8f377e7a56 at 127.0.152.231:6379: the run budget ended first; not graded
  [error] elasticache.elasticache-redis-maxmemory-policy-evicts-under-pressure
    line 909, in run: probe = _ready_prober(ctx, host, port, tls=False, ...)
    line 561, in _ready_prober: raise TimeoutError(...)
    TimeoutError: a RESP connection to cache cluster sim2real-behav-ecevict-acda0f762f0a at 127.0.167.231:6379: the run budget ended first; not graded
  [mismatch] elasticache.elasticache-lua-eval-atomicity-and-script-cache
    Error: Check timed out after 60.0s
  _ready_prober polls PING with a 300 s budget clamped to the check's remaining time and raises the 'run budget ended first; not graded' branch only when ctx.time_left() <= 6.0 — i.e. the staging before it consumed the whole per-check ceiling. The cluster ids and the 127.0.x.x:6379 addresses are this run's values.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).

Cause 1 (checks: replication-group-node-and-reader-endpoints-resolve-to-node-addresses, replication-group-primary-endpoint-follows-the-promoted-replica, deleted-replication-group-endpoints-stop-resolving-rejected):
1. CreateVpc with private subnets in distinct AZs, a security group admitting tcp/6379, and CreateCacheSubnetGroup over those subnets.
2. CreateReplicationGroup (cluster mode disabled, Engine redis/valkey, CacheNodeType cache.t3.micro, one primary + two replicas) and poll DescribeReplicationGroups until Status='available' with one NodeGroup whose NodeGroupMembers all carry CurrentRole, PreferredAvailabilityZone and a ReadEndpoint.
3. Read NodeGroups[0].NodeGroupMembers[].ReadEndpoint.Address. OBSERVE an IPv4 literal (e.g. 127.0.165.75); EXPECT a DNS hostname under the regional ElastiCache zone.
4. From inside the group's VPC, send an A query for that published Address to the VPC resolver. OBSERVE rcode 2; EXPECT rcode 0 with exactly one A record, that address inside the node's own AZ subnet CIDR, and the three node endpoints resolving to three distinct addresses.
5. Query NodeGroups[0].ReaderEndpoint.Address six times: EXPECT rcode 0 every time, answering only addresses belonging to the group's nodes.

Cause 2 (check: memcached-nodes-serve-text-protocol-and-autodiscovery-in-vpc):
1. Create a 2-node memcached cache cluster in a VPC subnet group with the engine port open to an in-VPC client.
2. DescribeCacheClusters(ShowCacheNodeInfo=True), resolve each CacheNodes[].Endpoint.Address in-VPC (this succeeds today), then open a TCP connection from inside the VPC to the resolved address on the engine port.
3. OBSERVE 'connect: OSError(101, Network is unreachable)'; EXPECT the connection to be accepted and 'set <key> 0 60 5' / 'get <key>' / 'version' / 'config get cluster' to be answered with the memcached text-protocol replies listed in the evidence, with each node holding only its own key.

Cause 3 (checks: elasticache-concurrent-incr-on-one-key-loses-no-increments, elasticache-redis-maxmemory-policy-evicts-under-pressure, elasticache-lua-eval-atomicity-and-script-cache):
1. Replay any of the three checks. OBSERVE the per-check ceiling exhausted during control-plane staging — two raise 'the run budget ended first; not graded' from _ready_prober before the endpoint ever answers PING, the third is cut at 'Check timed out after 60.0s' — so no assertion is graded.
2. EXPECT create→available to advance on elapsed time rather than one poll interval per step, the advertised endpoint to answer PING promptly, and each check to then grade its engine legs (INCR loses no increment under concurrency; maxmemory-policy evicts under pressure; SCRIPT LOAD returns the body's SHA1, EVALSHA equals EVAL, an unloaded/flushed digest is refused '-NOSCRIPT', a failing script keeps earlier writes, and no client interleaves during a script).
3. Re-replay all seven check ids listed in trace_ids to confirm.
