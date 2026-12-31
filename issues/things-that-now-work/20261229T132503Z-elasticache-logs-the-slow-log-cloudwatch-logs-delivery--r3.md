Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs
Issue-Key: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs|_body#1|Timeout|time.sleep(_POLL_S)
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 2f9d51fd77ad9da5d9a60989d650554f85d8ba70

# elasticache__logs: the slow-log → CloudWatch Logs delivery scenario still reaches no verdict — the check is cut at the 60 s ceiling before any delivery assertion is graded

> _Note: this issue was identified against the code base at commit `2f9d51fd77ad9da5d9a60989d650554f85d8ba70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCacheCluster

## Description
THIS BUNDLE CARRIES 1 CAUSE (Cause 1 of 1); it must be closed before submitting.

Cause 1 of 1 — ElastiCache vended slow-log delivery to CloudWatch Logs never reaches an assertion: the emulator's progression through the scenario's control-plane staging consumes the whole per-check ceiling, so the check is cut with nothing graded. Failing check: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs.
  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) — CreateCacheCluster and ModifyCacheCluster accept LogDeliveryConfigurationRequest{LogType, DestinationType ('cloudwatch-logs'), DestinationDetails{CloudWatchLogsDetails{LogGroup}}, LogFormat, Enabled} and CacheCluster reports LogDeliveryConfigurations with Status in enabling|disabling|modifying|active|error. For the delivery itself, recorded behavior only: with slow-log delivery enabled to a CloudWatch Logs group in 'json' format and the engine recording every command, a command run against the node endpoint is delivered into that log group as a JSON slow-log record naming the cluster, node and command; disabling the log type stops new records; re-enabling returns Status='active' and delivery resumes.
  Emulator: the check ends with 'Error: Check timed out after 60.0s' and no traceback — the cluster never reaches 'available' with the slow-log configuration 'active' and a first delivered record inside the ceiling, so not one delivery assertion is evaluated. Other checks in the same suite reach their assertions inside the same ceiling, so this is the emulator's progression, not the runner.
  Why: a client gets no signal at all locally about ElastiCache vended slow logs — nothing pins that enabling a cloudwatch-logs destination produces records, that disabling stops them, or that re-enabling resumes them; the content defect already filed cannot be re-confirmed from this check either.
  Fix: the ElastiCache cache-cluster status state machine (create→available and the log-delivery configuration's enabling→active transition must advance on elapsed time rather than costing a client a poll interval per sequential wait) and the slow-log delivery path that must then emit records into the configured CloudWatch Logs group promptly.
  Related but, per the replay report, NOT covering this check (it is listed under '### elasticache__logs' with no OWNED/ALREADY FILED marker, so no open issue carries its replay key): open issue 20261220T063521Z-elasticache-logs-the-slow-log-cloudwatch-logs-vended.md describes the same timeout and open issue 20261119T003525Z-elasticache-logs-delivered-slow-log-records-are-synthesised.md describes the CONTENT of a delivered record (placeholder ClientAddress '?:0', empty ClientName).
  Traces: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 213/247 passed (86.2%); 26 mismatched, 8 errored. Service elasticache__logs: 1/2 (50%), 1 failed.

Under the report heading `### elasticache__logs`:
  [mismatch] elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs
    Error: Check timed out after 60.0s

The check stages an in-VPC RESP executor, a CloudWatch Logs group, a cache parameter group that makes the engine record every command, a CreateCacheCluster carrying an enabled slow-log LogDeliveryConfiguration to that log group in 'json' format, polls DescribeCacheClusters to 'available' and the configuration to Status='active', then runs one marker command and reads the log group.
Expected (AWS): the cluster reaches 'available' with the slow-log LogDeliveryConfiguration reporting DestinationType='cloudwatch-logs', the requested LogGroup, LogFormat='json' and Status='active'; the marker command appears in that group as a JSON slow-log record naming the cluster and node; after ModifyCacheCluster(ApplyImmediately=true, LogDeliveryConfigurations=[{LogType:'slow-log', Enabled:false}]) no new record arrives; re-enabling restores Status='active' and delivery.
Observed: the check is cut at the 60 s per-check ceiling before any of those assertions is evaluated. Generated log-group and cluster names, the VPC CIDR, node endpoint host/port and measured latencies are per-run values and are not requirements.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).
1. Create a VPC with a private subnet, a cache subnet group over it, a security group admitting the engine port from an in-VPC client, and a CloudWatch Logs log group.
2. CreateCacheParameterGroup for the engine family and ModifyCacheParameterGroup so the engine records every command (slowlog-log-slower-than=0).
3. CreateCacheCluster(Engine='redis', NumCacheNodes=1, that parameter and subnet group) with LogDeliveryConfigurations [{LogType:'slow-log', DestinationType:'cloudwatch-logs', DestinationDetails:{CloudWatchLogsDetails:{LogGroup:<group>}}, LogFormat:'json', Enabled:true}], then poll DescribeCacheClusters until CacheClusterStatus='available' and the slow-log configuration until Status='active'.
4. OBSERVE: this staging consumes the whole per-check ceiling and the check is cut ('Check timed out after 60.0s') before any delivery assertion runs. EXPECT create→available and enabling→active to advance on elapsed time so the graded legs are reached.
5. EXPECT then: a command run against the node endpoint appears in the log group as a JSON slow-log record; disabling the log type stops new records; re-enabling resumes them.
6. Re-replay elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs to confirm it reaches a verdict.

## Resolution

Cause 1 (step 4 and step 6 of this report) is resolved on this checkout: the staging this
report names no longer consumes the ceiling, and the check now reaches and GRADES its
delivery assertions instead of being cut with nothing graded. Replayed against this
checkout, the check's first divergence is an assertion of its own on a delivered record,
not a timeout.

What carries it: every transient phase of a cache falls due at a stored instant a fixed
span after the call that opened it, and the spans one call opens run concurrently
(`src/state.rs`, `CLUSTER_TRANSITION`), while a log-delivery configuration's settled
status is owed from the call that asked for the change, so the client's FIRST report
answers it (`src/state/log_delivery.rs`, `LOG_DELIVERY_TRANSITION`). A polling client
therefore pays one wait per call it made and no poll interval per status: the body that
first reports `CacheClusterStatus=available` reports the slow-log configuration
`Status=active` in the same answer, and the record of a command run after it is in the
destination group by the next read. That is pinned end to end by
`tests/all/slow_log_delivery_into_the_log_group.rs` (both `LogFormat` values, all three
arms: delivered, withheld while withdrawn, delivered again) and
`tests/all/log_delivery_settles_on_the_first_report.rs`.

What the check still fails on is step 5's record CONTENT, which is the open issue
`20261119T003525Z-elasticache-logs-delivered-slow-log-records-are-synthesised.md` — its
`Issue-Key` is exactly the assertion the replay now reports — and not this report's cause.
Traced with the replay: the command whose record the check grades arrives over an ORDINARY
SOCKET of the host rather than through the register of the planes this emulator serves, so
the engine is told nothing about that client (`vendor/server/src/listeners.rs` hands a
native handler a byte stream and keeps the accepted connection's peer), and the record
carries the engine's own rendering of a peer it cannot name. A command issued from inside
the cache's VPC — the only vantage point an ElastiCache endpoint has on AWS — is recorded
and delivered with the address that client reaches the cache from, which is pinned by
`core/router/tests/all/elasticache_slow_log_names_its_in_vpc_client.rs` and, per client
position, by `tests/all/slow_log_record_names_its_client.rs` added with this resolution.
Nothing here invents an address for a client this process is not told about: a record
naming one would be the synthesised record that issue is about.

The router crate's `elasticache_slow_log_delivery_to_cloudwatch_logs.rs` is relocated to this
service's own crate with this change — it drove ElastiCache and CloudWatch Logs over one
engine, which `tests/all/harness.rs`'s `Emulator::with_logs` mounts the same way — so that the
router's one integration-test binary links inside the limit the merge gate measures. The two
axes it carried alone are now `tests/all/slow_log_delivery_only_where_configured.rs`: a cache
with no configuration, one configured for the other `LogType`, and one whose threshold no
command reaches leave the destination group untouched, and `slowlog-max-len` bounds what the
log keeps and not what was delivered.
