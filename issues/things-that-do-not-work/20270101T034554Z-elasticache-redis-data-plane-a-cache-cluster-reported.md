Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.elasticache-concurrent-incr-on-one-key-loses-no-increments elasticache.elasticache-redis-maxmemory-policy-evicts-under-pressure elasticache.elasticache-lua-eval-atomicity-and-script-cache
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.elasticache-concurrent-incr-on-one-key-loses-no-increments|_ready_prober#10|TimeoutError|raise TimeoutError(f"a RESP connection to {subject} at {host}:{port}: the run budget ended first; not graded")
Issue-Key: elasticache.elasticache-redis-maxmemory-policy-evicts-under-pressure|_ready_prober#18|TimeoutError|raise TimeoutError(f"a RESP connection to {subject} at {host}:{port}: the run budget ended first; not graded")
Issue-Key: elasticache.elasticache-lua-eval-atomicity-and-script-cache|_invoke#9|Timeout|resp = lam.invoke(FunctionName=fn, InvocationType="RequestResponse",
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 94b0e073713f678d9d20123f0ea60606a3dd57eb

# ElastiCache redis data plane: a cache cluster reported 'available' never accepts a RESP connection on its advertised node endpoint, and the Lua EVAL/script-cache scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `94b0e073713f678d9d20123f0ea60606a3dd57eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCacheCluster

## Description
THIS BUNDLE CARRIES 2 CAUSES (Cause 1 of 2, Cause 2 of 2); both must be closed before submitting.

Cause 1 of 2 — A redis cache cluster that the control plane has taken to CacheClusterStatus='available' never accepts a RESP connection on the endpoint it advertises: an in-VPC client that polls PING against the advertised <host>:<port> never gets a reply, in either of the two independent scenarios that reach that point, until the whole check budget is consumed. Failing checks: elasticache.elasticache-concurrent-incr-on-one-key-loses-no-increments, elasticache.elasticache-redis-maxmemory-policy-evicts-under-pressure.
  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) — CreateCacheCluster returns CacheCluster with CacheClusterStatus 'creating', and CacheCluster.CacheClusterStatus is documented as one of available|creating|deleted|deleting|incompatible-network|modifying|rebooting cluster nodes|restore-failed|snapshotting; CacheCluster.CacheNodes[].Endpoint is Endpoint{Address: "The DNS hostname of the cache node", Port: "The port number that the cache engine is listening on"}, declared read-only information "required for client programs to connect to a cache node". Recorded behavior only for the data plane itself (the model describes no wire protocol): on AWS, once the cluster reports 'available', the address/port published in CacheNodes[].Endpoint is reachable from inside the cluster's VPC and the engine answers RESP2 — PING returns +PONG, INCR on a missing key returns :1 and serialises concurrent single-key mutations, GET returns the decimal string, OBJECT ENCODING on an INCR-built key returns 'int', INFO memory reports the parameter group's maxmemory_policy and a non-zero maxmemory.
  Emulator: both checks stage their VPC, cache subnet group and cluster, assert CacheClusterStatus='creating', poll DescribeCacheClusters to 'available', read the node endpoint, and then poll PING on it every 2 s until the budget ends. Neither ever gets a reply: `TimeoutError: a RESP connection to cache cluster <cluster-id> at <host>:6379: the run budget ended first; not graded`. No INCR, GET, INFO or eviction assertion is ever evaluated, so the emulator is never asked for a single data-plane answer. The port in the advertised endpoint is 6379 (the Port the cluster was created with) in these runs, so this is not the already-filed port-rewrite defect.
  Why: a client cannot use the emulator for anything that touches an ElastiCache redis cache cluster's data. The control plane says the cache is available and hands out an endpoint, and every connection to that endpoint hangs or is refused, so an application that connects after polling for 'available' — which is exactly what AWS's own guidance prescribes — blocks forever locally while it works against AWS. It also silently hides every engine-semantics requirement behind it (atomic INCR, integer encoding, maxmemory policy, eviction accounting).
  Fix: the ElastiCache cache-cluster data plane — the RESP listener that must be bound and serving on the address/port published in CacheNodes[].Endpoint (and CacheCluster.ConfigurationEndpoint) by the time DescribeCacheClusters reports CacheClusterStatus='available', plus whatever in the cache-cluster state machine marks a cluster available before its node is actually listening. Related but, per the replay report, NOT covering these checks: open issue 20261225T035041Z-elasticache-in-vpc-endpoint-dns-answers-127-0.md (which address is published), 20261225T173402Z-elasticache-publishes-endpoint-addresses-under-a-cache-localhost.md (the published host is not served), 20261230T234839Z-elasticache-cache-cluster-and-replication-group-endpoints-publish.md (the published port) and 20261220T163319Z-elasticache-redis-data-plane-two-concurrent-connections-from.md (two concurrent sessions are not both served) — those are about what is published or about a second connection; this is that no FIRST connection is ever accepted at all.
  Traces: elasticache.elasticache-concurrent-incr-on-one-key-loses-no-increments, elasticache.elasticache-redis-maxmemory-policy-evicts-under-pressure.

Cause 2 of 2 — The Lua scripting scenario on a redis cache cluster (EVAL/EVALSHA/SCRIPT LOAD/SCRIPT EXISTS/SCRIPT FLUSH, the Lua→RESP type mapping and script-error non-rollback) reaches no verdict: the check is cut at the 60 s per-check ceiling before any assertion is graded. Failing check: elasticache.elasticache-lua-eval-atomicity-and-script-cache.
  AWS: Smithy — the model covers only the control-plane staging the check performs (CreateCacheCluster/DescribeCacheClusters as in Cause 1); the scripting surface is recorded behavior only. Recorded behavior: against an available redis cache cluster, SCRIPT LOAD returns the script's SHA1 as a bulk string and SCRIPT EXISTS reports it; EVALSHA of an unloaded digest is refused with the error frame `-NOSCRIPT` and leaves no effect; EVALSHA and EVAL of the same body return byte-identical replies; a script returning the Lua table {1, 'two', {err='boom'}} serialises to `*3\r\n:1\r\n$3\r\ntwo\r\n-boom\r\n` (the error frame nested INSIDE the array); `return 3.7` truncates to `:3`, `return false` is the null bulk `$-1` (not `$0\r\n\r\n`), `return true` is `:1`, redis.status_reply('CUSTOM') is `+CUSTOM`, redis.error_reply('MYERR bad') is an error frame named MYERR; writing a key not declared in KEYS still succeeds; and a script that errors part-way does NOT roll back the write it made first.
  Emulator: the check ends with `Error: Check timed out after 60.0s` and no traceback — not one of those legs is evaluated. Checks that do reach their assertions finish inside the same ceiling, so this is the emulator's progression through CreateCacheCluster→available→a node endpoint that answers PING (the same staging Cause 1 never completes), not the runner.
  Why: a client gets no signal at all about Lua scripting against ElastiCache locally; the NOSCRIPT fallback every redis client library depends on, and the null-vs-empty bulk distinction, are completely unpinned.
  Fix: the same cache-cluster data plane as Cause 1, plus the RESP command surface for EVAL/EVALSHA/SCRIPT and the Lua→RESP reply conversion it must serve once the endpoint accepts connections.
  Traces: elasticache.elasticache-lua-eval-atomicity-and-script-cache.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 223/247 passed (90.3%); 16 mismatched, 8 errored, 0 skipped, 0 unloadable. Service elasticache: 201/213 (94%), 12 failed — 9 of those 12 the suite marked 'OWNED by' an open issue and skipped; the three below are the ones it did not.

Under the report heading `### elasticache`:

  [error] elasticache.elasticache-concurrent-incr-on-one-key-loses-no-increments
    File "check_...concurrent_incr_on_one_key_loses_no_increments.py", line 820, in run
      probe = _ready_prober(ctx, host, port, tls=False,
    File "...", line 548, in _ready_prober
      raise TimeoutError(f"a RESP connection to {subject} at {host}:{port}: the run budget ended first; not graded")
    TimeoutError: a RESP connection to cache cluster sim2real-behav-ecinc-<suffix> at <host>:6379: the run budget ended first; not graded

  [error] elasticache.elasticache-redis-maxmemory-policy-evicts-under-pressure
    File "check_...redis_maxmemory_policy_evicts_under_pressure.py", line 909, in run
      probe = _ready_prober(ctx, host, port, tls=False,
    File "...", line 561, in _ready_prober
      raise TimeoutError(f"a RESP connection to {subject} at {host}:{port}: the run budget ended first; not graded")
    TimeoutError: a RESP connection to cache cluster sim2real-behav-ecevict-<suffix> at <host>:6379: the run budget ended first; not graded

  [mismatch] elasticache.elasticache-lua-eval-atomicity-and-script-cache
    Error: Check timed out after 60.0s

_ready_prober's contract, from the check source: "The in-VPC runner's prober once host:port answers a PING, or the data-plane failure that it never does; polled, because a cache reports 'available' before its endpoint accepts." It sends [["PING"]] every 2 s until the reply is ok or the budget ends; its non-budget failure message is "the ElastiCache control plane provisioned <subject> and advertised <host>:<port> (tls=False), but nothing there accepted a RESP connection from inside its own VPC in N attempts over Ns. An endpoint that cannot be connected to is not a data plane."

Expected (AWS): after CreateCacheCluster(Engine='redis', CacheNodeType='cache.t3.micro', NumCacheNodes=1, Port=6379, TransitEncryptionEnabled=false) returns CacheClusterStatus='creating' and DescribeCacheClusters reports 'available', a PING to the address/port in CacheNodes[0].Endpoint from inside the cluster's VPC returns +PONG; the concurrent-INCR check then sees the 200 replies be exactly the sequence 1..200 with the key left at 200, STRLEN 3, INCRBY 100 returning :300 and OBJECT ENCODING 'int'; the eviction check sees INFO memory report maxmemory_policy=allkeys-lru (the value its parameter group set) and maxmemory > 0; the Lua check sees the NOSCRIPT/EVAL/EVALSHA/type-mapping replies listed in the description.
Observed: the endpoint never answers a PING in either endpoint-reaching check, and the Lua check never reaches the prober's success at all within the 60 s ceiling. Cluster ids, the generated VPC CIDR, the advertised 127.0.0.0/8 host and the measured latencies are per-run values and are not requirements; the requirement is that the advertised endpoint accepts a RESP connection once the cluster reports 'available'.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).
1. Create a VPC with a private subnet, a cache subnet group over it, and a security group admitting TCP 6379 from an in-VPC client.
2. CreateCacheCluster(CacheClusterId=<id>, Engine='redis', CacheNodeType='cache.t3.micro', NumCacheNodes=1, Port=6379, CacheSubnetGroupName=<group>, SecurityGroupIds=[<sg>], TransitEncryptionEnabled=false) and confirm CacheClusterStatus='creating'.
3. Poll DescribeCacheClusters(CacheClusterId=<id>, ShowCacheNodeInfo=true) until CacheClusterStatus='available', then read CacheNodes[0].Endpoint.Address/Port.
4. OBSERVE (Cause 1): from inside the VPC, open a TCP connection to that address:port and send RESP `*1\r\n$4\r\nPING\r\n`. Nothing accepts the connection / no reply arrives, however long it is retried. EXPECT `+PONG\r\n`.
5. EXPECT then, on that same connection: INCR on a fresh key returns :1 and 200 concurrent INCRs over 4 connections return exactly 1..200 with GET returning the bulk string '200', STRLEN 3, INCRBY 100 returning :300 and OBJECT ENCODING 'int'; with the cluster bound to a parameter group setting maxmemory-policy=allkeys-lru, INFO memory reports maxmemory_policy:allkeys-lru and maxmemory>0 and writing past maxmemory raises evicted_keys and drops the oldest keys.
6. OBSERVE (Cause 2): repeat step 2-4 for the Lua scenario — it does not even reach a served endpoint inside the 60 s ceiling. EXPECT, once it does: SCRIPT LOAD returns the SHA1 bulk string, EVALSHA of an unloaded digest returns `-NOSCRIPT` with no side effect, EVALSHA and EVAL of one body return identical bytes, `{1,'two',{err='boom'}}` serialises to `*3\r\n:1\r\n$3\r\ntwo\r\n-boom\r\n`, `return 3.7`→`:3`, `return false`→`$-1`, `return true`→`:1`, and a mid-script error leaves the earlier write in place.
7. Re-replay elasticache.elasticache-concurrent-incr-on-one-key-loses-no-increments, elasticache.elasticache-redis-maxmemory-policy-evicts-under-pressure and elasticache.elasticache-lua-eval-atomicity-and-script-cache to confirm all three reach a verdict and pass.
