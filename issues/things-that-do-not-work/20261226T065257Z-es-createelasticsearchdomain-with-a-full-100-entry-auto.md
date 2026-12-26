Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: es.autotune-maintenance-schedules-limit-101-rejected-100-stored
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es.autotune-maintenance-schedules-limit-101-rejected-100-stored|_wait_settled#15|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: 5d994d6881eef41bc4071cff84e8ebdb94fecfcb

# es CreateElasticsearchDomain with a full 100-entry Auto-Tune MaintenanceSchedules list consumes the caller's whole create-and-settle budget

> _Note: this issue was identified against the code base at commit `5d994d6881eef41bc4071cff84e8ebdb94fecfcb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateElasticsearchDomain

## Description
Cause 1 of 1: a CreateElasticsearchDomain request carrying the Auto-Tune maintenance-schedule list at (or one past) its modelled bound takes so long to answer that a client has no time left to poll the new domain to a settled state. Failing check id: es.autotune-maintenance-schedules-limit-101-rejected-100-stored.

AWS: Smithy (com.amazonaws.elasticsearchservice) — AutoTuneOptionsInput$MaintenanceSchedules targets AutoTuneMaintenanceScheduleList, a list with @length(min 0, max 100) whose member AutoTuneMaintenanceSchedule carries StartAt / Duration / CronExpressionForRecurrence. A request of 101 entries is refused with ValidationException (HTTP 400) and the message '1 validation error detected: Value '<the rejected list>' at 'autoTuneOptions.maintenanceSchedules' failed to satisfy constraint: Member must have length less than or equal to 100' — fixed text is everything but the echoed list value and the member path, both of which come from the request. A request of exactly 100 entries is accepted. Neither of these calls is slow on AWS: the refusal is a synchronous 400 and the accept is a synchronous 200 whose body reports DomainStatus.Processing=true while the cluster is built (ElasticsearchDomainStatus$Processing — 'The status of the Elasticsearch domain configuration. True if Amazon Elasticsearch Service is processing configuration changes. False if the configuration is active.'). The slow part on AWS is the provisioning that follows, which is why a client is expected to poll DescribeElasticsearchDomain until Processing=false.

Emulator: the two creates in this check are answered CORRECTLY as far as the check inspects them — the 101-entry create is refused ValidationException with the expected message, and the 100-entry create returns a DomainStatus whose DomainName and ARN (arn:aws:es:<region>:<account>:domain/<name>) both match — but by the time the check reaches its polling loop its remaining time has already gone: the loop computes its wait budget as min(1700s, ctx.time_left() - 120s) and got -60s, i.e. only ~60s of the check's whole allowance was left when the first DescribeElasticsearchDomain was issued. The single poll that did run reported Processing=True Created=True and the check aborted with 'AssertionError: domain still processing after -60s: Processing=True Created=True'. Ten other es checks in the same run passed, so the emulator is not globally slow; the one thing this check does that none of the others do is send a 100- and a 101-entry AutoTuneOptions.MaintenanceSchedules list.

Important for whoever picks this up: the assertion text names Processing, but the negative budget means the emulator was never actually given time to settle the domain. The stored clock itself looks right (state.rs models the create's provisioning span and derives Processing/DomainProcessingStatus from it on each read, so Processing=true immediately after a create is the correct answer). The defect to chase is the time spent BEFORE the first poll, not the settle flag. Hypothesis: the cost is per-element work on the large AutoTuneMaintenanceScheduleList — the constraint/boundary walk over 100-101 nested timestamp structures, and/or the rendering of the whole rejected list value into the ValidationException message for the 101-entry request — one of which scales badly enough to burn the caller's budget.

Why: a client that does the ordinary thing after a create — poll DescribeElasticsearchDomain until Processing=false — never gets there within any sane timeout when the domain was created with a full Auto-Tune maintenance-schedule list. Waiters, Terraform/CloudFormation-style provisioners and the service's own paginated poll loops stall or time out on exactly the configuration AWS accepts without delay, and the caller cannot tell a slow create from a hung one.

Fix: the CreateElasticsearchDomain handler's request-validation path in the elasticsearchservice service crate (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/src/ops/create_elasticsearch_domain.rs and the shared constraint walk / ValidationException message construction it goes through for AutoTuneOptions.MaintenanceSchedules). Both the length refusal and the accepted 100-entry create must be answered in time comparable to the service's other control-plane calls, so a client has its polling budget intact when the create returns.

Traces: es.autotune-maintenance-schedules-limit-101-rejected-100-stored.

Not covered by the open es issues: 20261224T172211Z-es-createelasticsearchdomain-reports-domainstatus-created-false-on-the covers DomainStatus.Created being false on the create response (this check's describe reports Created=True, so that flag is not what fails here), and 20261223T034649Z-es-getcompatibleelasticsearchversions-serves-a-stale-upgrade-compatibility-catalog covers the upgrade-compatibility catalog.

## Evidence
Failing check: es.autotune-maintenance-schedules-limit-101-rejected-100-stored (verdict: mismatch).
Replay detail, verbatim:
  File "check_es_autotune_maintenance_schedules_limit_101_rejected_100_stored.py", line 116, in run
    _wait_settled(ctx, es, ok_name)
  File "check_es_autotune_maintenance_schedules_limit_101_rejected_100_stored.py", line 81, in _wait_settled
    raise AssertionError(
  AssertionError: domain still processing after -60s: Processing=True Created=True

Expected (AWS): after CreateElasticsearchDomain returns 200 for a domain carrying 100 Auto-Tune maintenance schedules, the caller still holds its full waiting budget and DescribeElasticsearchDomain reports DomainStatus.Processing=false / Created=true once provisioning completes; the 101-schedule create is refused ValidationException (400) with '1 validation error detected: Value '<list>' at 'autoTuneOptions.maintenanceSchedules' failed to satisfy constraint: Member must have length less than or equal to 100'.
Actual (emulator): the refusal and its message are correct and the 100-schedule create returns the expected DomainName and ARN, but the wait budget the check derives from its remaining time is already negative (min(1700, time_left-120) == -60, i.e. ~60s of the check's allowance left) when the first DescribeElasticsearchDomain is issued; that single poll returns Processing=True, Created=True and the check aborts. The time was consumed by the calls that precede the loop — the only calls in this check that carry a 100/101-entry AutoTuneOptions.MaintenanceSchedules list.
Model citation: AutoTuneMaintenanceScheduleList — list, @length(min 0, max 100), member AutoTuneMaintenanceSchedule{StartAt, Duration, CronExpressionForRecurrence}; ElasticsearchDomainStatus$Processing — 'True if Amazon Elasticsearch Service is processing configuration changes.'
Corroborating code read: services/.../src/state.rs defines PROVISIONING_SPAN = 500ms, Domain::processing(now) = now < active_at and derives DomainProcessingStatus from the same clock, so the settle flag itself is sound — the loss is upstream latency, not the clock.

## Steps to Reproduce
1. Boot the emulator and point an es client at it.
2. Build 101 one-hour, one-time Auto-Tune maintenance windows on distinct future days.
3. Call CreateElasticsearchDomain with ElasticsearchVersion 7.10, a single-node t3.small.elasticsearch cluster, gp3 EBS, and AutoTuneOptions={DesiredState: DISABLED, MaintenanceSchedules: <the 101 windows>}; time the call. Observe it is refused ValidationException as expected.
4. Call CreateElasticsearchDomain again for a fresh name with the first 100 of those windows; time the call. Observe it returns 200 with the expected DomainName and ARN.
5. Measure the wall-clock consumed by steps 3-4: on the emulator it absorbs essentially the whole per-check allowance, leaving ~60s (the check's own wait budget, min(1700s, time_left-120s), evaluates to -60s).
6. Immediately poll DescribeElasticsearchDomain for the second domain until DomainStatus.Processing is false and Created is true. Observed: no budget remains to poll, so the first and only read reports Processing=True / Created=True and the sequence fails. Expected: the two creates answer promptly and the poll observes the domain settled, after which DescribeElasticsearchDomainConfig reports all 100 stored schedules with DesiredState DISABLED.
