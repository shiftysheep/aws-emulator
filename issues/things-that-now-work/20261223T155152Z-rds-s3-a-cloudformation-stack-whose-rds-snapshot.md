Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 5e5e19ef37206b4258273ca124c670336974f1f7

## Fix record

- Cause 1 of 1: DECLINED — the reported behaviour is not this emulator's, measured against the
  ASSEMBLED emulator (`aws_emulator_router::build_router`, every service on one engine) at this
  commit. A `CreateStack` for the estate an RDS snapshot export needs — an `AWS::S3::Bucket`, an
  `AWS::IAM::Role` trusted by the export service principal, an `AWS::KMS::Key` and an
  `AWS::RDS::DBInstance`, each declared `DependsOn` the one before it — reaches the TERMINAL
  `CREATE_COMPLETE` and publishes every declared output, and a client polling on an interval of
  its own finds it settled on its FIRST read, both in process and on the BINARY a client starts
  (`core/router/tests/all/cloudformation_rds_stack_settles_without_being_read.rs`, both tests
  pass). The rest of the chain this check exercises — Amazon RDS reporting the declared instance
  `available`, a manual snapshot leaving `creating` for `available` within two client reads,
  `StartExportTask` against a destination the object store holds nothing under refused
  `InvalidS3BucketFault` (HTTP 400) with no task recorded, and the export to the bucket the stack
  created accepted and reaching a terminal `ExportTask$Status` within two reads — passes end to
  end in 16 s of a suite that reads on a 5 s interval
  (`core/router/tests/all/cloudformation_rds_s3_export_estate_chain.rs`).
- The terminal status the report says is never produced for a REFUSED RDS snapshot resource is
  produced: that half of the rule had no suite, and this change adds it —
  `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/rds_snapshot_absent_source_refusals.rs`
  deploys an `AWS::RDS::DBSnapshot` and an `AWS::RDS::ClusterSnapshot` over a source Amazon RDS
  does not hold, and holds the deployment to `ROLLBACK_COMPLETE` with that service's own refusal
  quoted on the resource's `CREATE_FAILED` event and no snapshot left in Amazon RDS.
- What exhausts the check's 60 s process budget is its own poll sleeps, as the fix records of
  `20261125T121533Z-rds-s3-2-net-new-causes-startexporttask-refuses.md`,
  `20261220T042132Z-rds-s3-a-cloudformation-stack-containing-an-aws.md` and
  `20261222T223826Z-rds-s3-a-cloudformation-stack-carrying-an-rds.md` already measured: it waits
  on statuses AWS itself reports non-terminal on a caller's first read — the stack's
  `CREATE_IN_PROGRESS`, the manual snapshot's `creating` and the export task's `STARTING` — and
  each costs the client one interval of its own (5 s for the deploy helper, 20–30 s for the status
  polls). Every span behind those statuses is already the shortest this emulator can give one and
  still have a caller acting straight after the call observe it (CloudFormation 500 ms, Amazon RDS
  300 ms, a whole export progression 500 ms), so each costs exactly ONE of the client's intervals;
  reporting any of them terminal on the client's first read would announce an outcome before the
  work it stands for was due, which both the recording and the suites pinning those transitions
  rule out.


# rds__s3: a CloudFormation stack whose RDS snapshot-export destination bucket is missing never reaches a terminal status, so the negative export deployment gets no verdict

> _Note: this issue was identified against the code base at commit `5e5e19ef37206b4258273ca124c670336974f1f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack deployment that declares an RDS snapshot export whose S3 destination bucket does not exist never reaches a terminal stack status, so the refusal AWS produces is never observed.

AWS: recorded behavior only for the settling itself. Smithy (services/service-com-amazonaws-cloudformation-cloudformation): a stack's status is reported over the modelled StackStatus enum, whose terminal members include CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE and ROLLBACK_FAILED alongside the in-progress ones (CREATE_IN_PROGRESS, ROLLBACK_IN_PROGRESS); the model states no timing contract, so the settling itself is recorded behavior only. The recording shows the stack leaving CREATE_IN_PROGRESS well inside the check's budget: the RDS export resource is refused because its destination bucket does not exist, that resource goes CREATE_FAILED and the stack rolls back to ROLLBACK_COMPLETE, after which DescribeStacks/DescribeStackEvents can be read for the resource's failure reason naming the missing bucket.

Emulator: the stack never leaves an in-progress StackStatus. The check's process was still polling when it outlived its budget and was killed — `Error: the check timed out: its process outlived its 60s budget and was killed`. No terminal status, and therefore no failure reason for the missing export bucket, is ever produced.

Why: a client deploying an RDS snapshot export through CloudFormation gets neither success nor failure — an `aws cloudformation deploy` / `cdk deploy` waiter blocks forever instead of returning the CREATE_FAILED/ROLLBACK_COMPLETE that tells it the destination bucket is missing. Any pipeline that waits on such a stack hangs indefinitely, and the negative case (a bad bucket name) is indistinguishable from a slow success.

Fix: the CloudFormation stack-reconciliation path for RDS resources — the RDS DB-instance/snapshot-export resource providers must drive their resources to a terminal state and surface the destination-bucket refusal as the resource's failure reason, instead of leaving the stack in an in-progress status. Open issues 20261223T094533Z-rds-s3-rds-a-cloudformation-stack-whose-rds-snapshot-export.md and 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md report the same non-settling for RDS-bearing stacks, but the replay report did not mark this run's check as owned by either, so it is filed here and those issues are named rather than duplicated silently.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected (recording): the stack reaches a terminal StackStatus (CREATE_FAILED, then ROLLBACK_COMPLETE) inside the check's budget, with the export resource's failure reason naming the missing destination bucket.

Actual (emulator): `Error: the check timed out: its process outlived its 60s budget and was killed` — the stack was still in an in-progress StackStatus when the check's process was killed, so neither a terminal status nor any resource failure reason was ever read back. Verdict: mismatch.

## Steps to Reproduce
1. CreateStack with a template holding an S3 bucket, an RDS export role, an AWS::RDS::DBInstance and an RDS snapshot-export resource whose S3 destination bucket name does not exist.
2. Poll DescribeStacks for a terminal StackStatus and DescribeStackEvents for the failing resource's reason.
3. Observe the stack stays in an in-progress StackStatus indefinitely; AWS fails the export resource (CREATE_FAILED) and rolls the stack back to ROLLBACK_COMPLETE with a reason naming the missing bucket.
