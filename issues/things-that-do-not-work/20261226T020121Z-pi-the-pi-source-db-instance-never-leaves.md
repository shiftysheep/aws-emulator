Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pi.get-resource-metrics-answers-every-query-whatever-the-token pi.list-available-resource-dimensions-metric-other-than-db-load-rejected pi.list-available-resource-metrics-answers-one-page-whatever-the-token
Issue-Shape-Id: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Key: pi.get-resource-metrics-answers-every-query-whatever-the-token|_source_instance#1|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Key: pi.list-available-resource-dimensions-metric-other-than-db-load-rejected|_source_instance#1|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Key: pi.list-available-resource-metrics-answers-one-page-whatever-the-token|_source_instance#2|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Finder-Service: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Trace-Services: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Commit: 6e7fa626ab3412265c0a72d84e8096ee4def7b51

# pi: the PI source DB instance never leaves DBInstanceStatus 'creating', so three pi checks (GetResourceMetrics / ListAvailableResourceMetrics / ListAvailableResourceDimensions) reach no verdict

> _Note: this issue was identified against the code base at commit `6e7fa626ab3412265c0a72d84e8096ee4def7b51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: a DB instance created with EnablePerformanceInsights=true never converges to an available state, so every pi check that first provisions its own Performance Insights source instance is killed at its provisioning deadline and the pi operation it exists to grade is never called.

AWS: Smithy (com-amazonaws-rds-amazonrdsv19) — DBInstance.DBInstanceStatus is documented as "The current state of this database" (see "Viewing DB instance status" in the Amazon RDS User Guide). CreateDBInstance is asynchronous: it returns the instance in status 'creating', and the instance then advances through 'backing-up'/'modifying' to the terminal status 'available', at which point DescribeDBInstances reports DBInstanceStatus == 'available' and PerformanceInsightsEnabled == true. The transition is unconditional for a healthy request — real AWS reaches 'available' for a single-AZ db.t3.medium mysql instance well inside the checks' 1500 s provisioning budget (and an emulator, which provisions nothing, should settle in seconds). The modelled terminal failure statuses ('failed', 'incompatible-parameters', 'incompatible-network', 'storage-full') are the only other outcomes; the recording shows none of them.

Emulator: DescribeDBInstances(DBInstanceIdentifier=<name>) keeps answering DBInstanceStatus 'creating' for the whole provisioning budget. The instance is accepted (CreateDBInstance succeeds, DescribeDBInstances finds it — no DBInstanceNotFound), but it never advances to 'available' and never lands in any terminal failure status either. The three checks poll DescribeDBInstances with exponential backoff capped at 30 s until their deadline and then abort with `AssertionError: the source instance was still 'creating' at its deadline`.

Why: a client that follows AWS's documented lifecycle — create, then wait for 'available' before using the instance — waits forever. Every waiter built on DescribeDBInstances (botocore's `db_instance_available`, CloudFormation's AWS::RDS::DBInstance create, and any PI consumer that needs a DbiResourceId of a live instance) hangs instead of completing, and no amount of client retrying rescues it because the emulator reports neither success nor failure. The downstream effect visible here is that the whole Performance Insights data plane is ungradable: GetResourceMetrics' MaxResults/forged-NextToken behavior, ListAvailableResourceMetrics' single-page/forged-NextToken behavior and ListAvailableResourceDimensions' non-db.load metric refusal are all never exercised, because the source they address can never become available.

Fix: the RDS DB-instance lifecycle — the CreateDBInstance handler and the state that backs DescribeDBInstances must advance a newly created instance out of 'creating' to 'available' (and set PerformanceInsightsEnabled on it), rather than leaving it parked in the transient status indefinitely. Note the three already-open pi/rds endpoint issues (20261221T164135Z-pi-the-pi-source-db-instance-publishes-endpoint.md and 20261120T153000Z-pi-rds-the-published-db-instance-endpoint-is-unreachable-from-the-replay-client.md) are about the ADDRESS an available instance publishes; they do not cover an instance that never becomes available, and none of the open 'stuck in CREATING' issues (dynamodb, firehose, kafka/MSK, athena, route53resolver) covers RDS.

Traces: the three failing pi checks listed below; all three abort inside their `_source_instance` helper with the identical assertion text.

## Evidence
Expected (AWS): after CreateDBInstance(DBInstanceIdentifier=sim2real-pi-src-<id>, Engine=mysql, DBInstanceClass=db.t3.medium, EnablePerformanceInsights=true, PubliclyAccessible=false), polling DescribeDBInstances(DBInstanceIdentifier=<same>) reports DBInstanceStatus 'creating' briefly and then 'available', with PerformanceInsightsEnabled true and a DbiResourceId usable as the PI Identifier.

Actual (emulator): DescribeDBInstances returns HTTP 200 with DBInstanceStatus 'creating' on every poll for the entire budget (polling backs off 2s -> 30s up to 1500s). No terminal status is ever reached and no error is returned. Each of the three checks then fails with:

  AssertionError: the source instance was still 'creating' at its deadline

raised at `_source_instance` (check_pi_get_resource_metrics_answers_every_query_whatever_the_token.py:122; check_pi_list_available_resource_dimensions_metric_other_than_db_load_rejected.py:138; check_pi_list_available_resource_metrics_answers_one_page_whatever_the_token.py:131), i.e. before any pi API call is made. The assertion text is the harness's own wording; the requirement it encodes is the status value: 'creating' where AWS would report 'available'. Note the same run's pi.describe-dimension-keys-sorted-by-load-descending check got past provisioning, so the emulator's instance lifecycle is not merely slow in a single case — it fails to converge for these sources.

## Steps to Reproduce
1. ec2:CreateSecurityGroup in the harness VPC; rds:CreateDBSubnetGroup over its subnets.
2. rds:CreateDBInstance with DBInstanceIdentifier=<unique>, DBInstanceClass=db.t3.medium, Engine=mysql, MasterUsername=piadmin, AllocatedStorage=20, StorageType=gp2, BackupRetentionPeriod=0, MultiAZ=false, PubliclyAccessible=false, EnablePerformanceInsights=true, PerformanceInsightsRetentionPeriod=7, the subnet group and the security group.
3. Poll rds:DescribeDBInstances(DBInstanceIdentifier=<unique>) and read DBInstances[0].DBInstanceStatus.
   Expected: it becomes 'available' (then PerformanceInsightsEnabled is true and DbiResourceId is set).
   Actual: it stays 'creating' indefinitely; no terminal status and no error ever appear.
4. Consequently pi:GetResourceMetrics / pi:ListAvailableResourceMetrics / pi:ListAvailableResourceDimensions for ServiceType=RDS against that instance's DbiResourceId are never reached.
