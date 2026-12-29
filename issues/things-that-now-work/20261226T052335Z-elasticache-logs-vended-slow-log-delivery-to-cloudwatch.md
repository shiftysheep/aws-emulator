Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs
Issue-Key: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs|_body#1|Timeout|time.sleep(_POLL_S)
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8

> _Fixed on the mechanism this report names in step 4 (see `## Resolution` at the end); the
> check id in `Issue-Trace-Ids` still does NOT reach a verdict inside the suite's 60 s per-check
> ceiling, so do not read this file's location as that check passing._

# elasticache__logs: vended slow-log delivery to CloudWatch Logs still reaches no verdict — the check is cut at the 60 s ceiling before the first delivered record is graded

> _Note: this issue was identified against the code base at commit `5e9fbd9bf02a0e23ecb0d8137157438b8628ecd8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCacheCluster

## Description
THIS BUNDLE CARRIES 1 CAUSE (Cause 1 of 1); it must be closed before submitting.

Cause 1 of 1 — ElastiCache vended slow-log delivery to a CloudWatch Logs destination produces no gradable observation at all: the emulator's progression through CreateCacheCluster -> CacheClusterStatus 'available' -> the slow-log LogDeliveryConfiguration reaching Status 'active' -> the first delivered record consumes the entire per-check budget, so the check is killed with not one of its three legs (deliver / withhold while disabled / re-deliver after re-enable) evaluated. Failing check: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs.

  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) — CreateCacheCluster and ModifyCacheCluster accept LogDeliveryConfigurations of LogDeliveryConfigurationRequest{LogType ('slow-log'|'engine-log'), DestinationType ('cloudwatch-logs'|'kinesis-firehose'), DestinationDetails{CloudWatchLogsDetails{LogGroup}}, LogFormat ('json'|'text'), Enabled (default true)}; CacheCluster reports LogDeliveryConfigurations whose Status is one of active|enabling|modifying|disabling|error (enum LogDeliveryConfigurationStatus) with an optional Message. The model says nothing about record emission itself, so for the delivery: recorded behavior only — with slow-log delivery enabled in 'json' format to a CloudWatch Logs group and the engine configured to record every command (slowlog-log-slower-than=0, slowlog-max-len raised), a RESP read executed against the cache node's Endpoint is delivered into that log group as a JSON slow-log record carrying CacheClusterId, CacheNodeId, Id, Timestamp, 'Duration (us)', Command, ClientAddress and ClientName; a ModifyCacheCluster disable that names ONLY the log type ({LogType:'slow-log', Enabled:false}, ApplyImmediately=true) stops the stream, so for three times the measured delivery latency no NEW record for that cluster arrives; re-enabling with the full request returns the configuration to Status='active' and a later command is delivered again. CreateCacheCluster echoes the requested CacheClusterId with CacheClusterStatus='creating'.

  Emulator: no HTTP status, error code or error message is produced for any graded part — the replay reports exactly 'Error: Check timed out after 60.0s' with no frame of the check's own, i.e. the whole per-check ceiling is spent in staging and the emulator is never asked to produce a delivered record, a quiet window, or a restored stream. Checks that do reach their assertions finish inside the same ceiling, so this is the emulator's convergence, not the runner's. The mechanism this checkout declares is that a status transition is scheduled but never waited for: CLUSTER_TRANSITION = Duration::from_secs(3) (services/service-com-amazonaws-elasticache-amazonelasticachev9/src/state.rs:486) and the surrounding contract (src/state.rs:465-485: 'no call waits for it: every later call materialises the change once it has fallen due') mean each sequential wait in the flow — create -> 'available', the log-delivery configuration -> 'active', after each ModifyCacheCluster back to 'available'/'active' — is issued while the record still carries its transient status and then costs the client its full poll interval, several times over, against the 60 s ceiling.

  Why: a client gets NO signal locally about ElastiCache vended slow logs. Nothing pins that configuring a cloudwatch-logs destination actually produces records in that group, that a disable with ApplyImmediately stops them, or that a re-enable resumes them. An application that wires ElastiCache slow logs into CloudWatch Logs (for latency triage or audit) passes against the emulator and discovers only on AWS that the stream is empty or never stops. It also masks the delivered record's shape, so the separately filed record-content defect cannot be re-confirmed from this check.

  Fix: the ElastiCache cache-cluster status state machine and the log-delivery configuration's enabling->active / disabling transitions (a transition must become DUE at the first report issued after the work it represents is finished, so a polling client converges on its next poll, while the lifecycle state gates still refuse a second mutating call inside the phase), together with the slow-log delivery path that must then emit JSON records into the configured CloudWatch Logs group promptly enough for a client to observe them — not request validation or serialization: every control-plane call in this flow is accepted.

  PRIOR HISTORY, named because a resolved issue never covers a failure: 20261225T131416Z-elasticache-logs-the-slow-log-cloudwatch-logs-vended-7807b8.md and 20261220T033506Z-elasticache-logs-the-slow-log-cloudwatch-logs-delivery--r2.md are both RESOLVED and both carried this same scenario; the replay on this checkout shows it still reaching no verdict, so the capability is still undemonstrated and is reported again rather than treated as closed. Open issue 20261220T063521Z-elasticache-logs-the-slow-log-cloudwatch-logs-vended.md describes the same scenario but the suite binds this check id to NO open issue (it is listed under '### elasticache__logs' with no OWNED/ALREADY FILED marker), so its replay key does not carry this failure. Open issue 20261119T003525Z-elasticache-logs-delivered-slow-log-records-are-synthesised.md concerns the CONTENT of a delivered record (ClientAddress placeholder '?:0', empty ClientName); this failure is that no record is reached at all. A fixer who concludes a second time that the convergence cannot be reached must say so against the due-instant mechanism above and must still show, by re-replaying the check id in trace_ids, which part of the flow the emulator does serve.

  Traces: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs ('Check timed out after 60.0s').

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 211/232 passed (90.9%); 14 mismatched, 7 errored, 0 skipped, 0 unloadable. Per service: cloudformation__elasticache 1/10 (9 failed), dynamodb__ec2__elasticache 2/2, ec2__ecs__elasticache 2/2, ec2__elasticache 15/15, elasticache 189/199 (10 failed), elasticache__logs 1/2 (1 failed), elasticache__sns 1/2 (1 failed). Every one of the other 20 failures is marked 'OWNED by' an open issue and was skipped; this is the ONLY failing check in the whole report that the suite binds to no open issue and does not mark ALREADY FILED.

Under the report heading `### elasticache__logs`:
  [mismatch] elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs
    Error: Check timed out after 60.0s

What the check stages, in order (from the replayed check body; GROUP 'e2e', tags axis:happy-path, cap:c2, cap:c4, concern:data-plane, concern:metrics, dp:native, plane:data): an in-VPC Lambda RESP executor reachable on the redis port and a cache subnet group / security group over the run's randomized VPC CIDR; a CloudWatch Logs log group '/aws/elasticache/<generated>'; CreateCacheParameterGroup for the engine's CacheParameterGroupFamily followed by ModifyCacheParameterGroup setting slowlog-log-slower-than=0 and slowlog-max-len=1000 so the engine records every command; CreateCacheCluster(Engine='redis', CacheNodeType='cache.t3.micro', NumCacheNodes=1, Port=<redis port>, that parameter group and subnet group, TransitEncryptionEnabled=False, LogDeliveryConfigurations=[{LogType:'slow-log', DestinationType:'cloudwatch-logs', DestinationDetails:{CloudWatchLogsDetails:{LogGroup:<group>}}, LogFormat:'json', Enabled:True}]); DescribeCacheClusters polled to CacheClusterStatus='available' and the slow-log LogDeliveryConfiguration polled to Status='active'; DescribeCacheClusters(ShowCacheNodeInfo=True) for CacheNodes[0].Endpoint; then one marker verb per arm (GETRANGE delivered, STRLEN withheld while disabled, TYPE delivered again) with FilterLogEvents over the group between them.

Expected (AWS): CreateCacheCluster echoes the requested CacheClusterId with CacheClusterStatus='creating'; the cluster reaches 'available' reporting a slow-log LogDeliveryConfiguration with DestinationType='cloudwatch-logs', CloudWatchLogsDetails.LogGroup equal to the group passed in, LogFormat='json' and Status='active'; the executed GETRANGE appears in that group as a JSON slow-log record whose CacheClusterId is the cluster, whose ClientAddress lies inside the executor VPC's CIDR, and which carries CacheNodeId, Id, Timestamp and 'Duration (us)'; after ModifyCacheCluster(ApplyImmediately=True, LogDeliveryConfigurations=[{LogType:'slow-log', Enabled:False}]) the configuration leaves 'active' and the delivered-record count for the cluster does not grow and no STRLEN record arrives for three times the measured delivery latency; after re-enabling with the full request the configuration returns to Status='active' and a later TYPE is delivered again.

Observed: the check is cut at the 60 s per-check ceiling ('Check timed out after 60.0s') before ANY of those assertions is evaluated — no delivered record, no quiet window, no re-enable leg is graded.

Mechanism this checkout declares: CLUSTER_TRANSITION = Duration::from_secs(3) (services/service-com-amazonaws-elasticache-amazonelasticachev9/src/state.rs:486); the surrounding doc comment (src/state.rs:465-485) states that a handler samples one instant and uses it for the whole call, that inside the call which schedules a transition the record still carries the transient status, and that 'no call waits for it'. Each sequential wait of this flow is therefore issued while the record is still transient and then costs the client a whole poll interval.

The generated log-group, parameter-group and cluster names, the randomized VPC CIDR, the node endpoint host/port, the probe key and the measured delivery latencies are this run's values and are not requirements.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (run_behavioral_suite) and observe elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs cut at 'Check timed out after 60.0s' with no assertion of its own graded.
1. Create a VPC with a private subnet, a cache subnet group over it, a security group admitting the redis port from an in-VPC client, and a CloudWatch Logs log group.
2. CreateCacheParameterGroup for the redis engine's CacheParameterGroupFamily, then ModifyCacheParameterGroup with slowlog-log-slower-than=0 and slowlog-max-len=1000 so the engine records every command.
3. CreateCacheCluster(Engine='redis', CacheNodeType='cache.t3.micro', NumCacheNodes=1, that parameter group and subnet group, TransitEncryptionEnabled=False) with LogDeliveryConfigurations=[{LogType:'slow-log', DestinationType:'cloudwatch-logs', DestinationDetails:{CloudWatchLogsDetails:{LogGroup:<group>}}, LogFormat:'json', Enabled:True}]. EXPECT CacheClusterStatus='creating' echoed back.
4. Poll DescribeCacheClusters until CacheClusterStatus='available' and the slow-log LogDeliveryConfiguration reports Status='active'; record how many polls and how much wall clock each transition costs. OBSERVE: these sequential waits consume the whole per-check ceiling. EXPECT each transition to be DUE at the first report issued after the work it represents is finished, so a polling client converges on its next poll while the lifecycle gates still refuse a mutating call inside the phase.
5. EXPECT then, reachable inside the budget: from inside the VPC run a read command (e.g. GETRANGE) against CacheNodes[0].Endpoint and find it in the log group via FilterLogEvents as a JSON slow-log record carrying CacheClusterId, CacheNodeId, Id, Timestamp and 'Duration (us)', with ClientAddress inside the VPC's CIDR.
6. ModifyCacheCluster(CacheClusterId, ApplyImmediately=True, LogDeliveryConfigurations=[{LogType:'slow-log', Enabled:False}]) (log type ONLY — a disable that also names the destination is refused) and poll until the configuration leaves 'active' and the cluster is 'available' again; run another read command and EXPECT no record for it, and no growth in the cluster's delivered-record count, for three times the latency measured in step 5.
7. Re-enable with the full request, poll until Status='active' again, run a third read command and EXPECT it delivered into the group with that verb in Command.
8. Re-replay elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs to confirm it reaches a verdict.

## Resolution

The defect this report names in step 4 is fixed: a log-delivery configuration's settled status
is now owed from the call that asked for the change, so the client's FIRST report answers it
(`services/service-com-amazonaws-elasticache-amazonelasticachev9/src/state/log_delivery.rs`,
`LOG_DELIVERY_TRANSITION`), while a cache's own `CacheClusterStatus` keeps the span its lifecycle
state gates need. Pinned by
`services/service-com-amazonaws-elasticache-amazonelasticachev9/tests/all/log_delivery_settles_on_the_first_report.rs`.

Step 8 is NOT satisfied, and a later reader should not take it as satisfied: the replayed check
is still cut at the harness's 60 s per-check ceiling. Measured from inside the running emulator
while this was traced, every leg of the flow IS served — the configuration reaches `active`
against the group the request named; the in-VPC function's RESP connection is established at the
published node endpoint from the private address EC2 holds for its interface, inside the run's
randomized VPC CIDR; the cache's parameter group is in force so every command is recorded; the
marker command's record is delivered into the group and read back through `FilterLogEvents`; and
after the log-type-only disable the next command produces no record. What does not fit the
ceiling is the rest of the run: about 14 s of cross-service staging before the cluster is created
(VPC, subnet, security group, log group, cache subnet group, cache parameter group, the in-VPC
function) and about 30 s inside the check's own wait for the delivery stream to go quiet, which
together leave under 15 s for the three graded arms and the teardown. The same caveat the sibling
report for `elasticache.e2e-*` records therefore applies to this check id as well.

