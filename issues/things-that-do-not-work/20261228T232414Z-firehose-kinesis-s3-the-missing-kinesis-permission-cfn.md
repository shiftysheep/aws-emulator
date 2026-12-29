Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative|run#19|Timeout|time.sleep(10)
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.s3#AmazonS3
Issue-Commit: 1f078abb12baf3927683f5a2563e0cffbc78de10

# firehose__kinesis__s3: the missing-kinesis-permission CFN scenario now reaches no verdict at all — the stack never reaches a terminal StackStatus, so the whole deploy consumes the check's budget

> _Note: this issue was identified against the code base at commit `1f078abb12baf3927683f5a2563e0cffbc78de10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
ONE net-new root cause on service `firehose__kinesis__s3`, grounded in the single failing check the suite report lists under `### firehose__kinesis__s3` and marks neither ALREADY FILED nor OWNED.

Relation to an open issue (named so this is not read as a duplicate, and so a fixer closes them together rather than assuming one covers the other): 20261227T121631Z-firehose-kinesis-s3-all-five-kinesis-firehose-s3.md lists this check id among its trace ids, but it is keyed on a DIFFERENT failure — `_deploy_cfn#2 | AssertionError | Stack <name> ended in <StackStatus>`, i.e. the stack settling ROLLBACK_COMPLETE promptly because the template's AWS::S3::Bucket is refused with 400 AuthorizationHeaderMalformed. This replay no longer produces that failure: the check now never reaches that assertion at all, which is why the replay did not mark it owned. The failure mode below is therefore filed on its own.

=== Cause 1 of 1: a CreateStack for the Kinesis→Firehose→S3 template never reaches a terminal StackStatus, so neither the deploy nor the negative delivery contract behind it is ever graded ===
Failing check: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative.
AWS: recorded behavior only for the settling — the Smithy model does not model stack lifecycle timing. On AWS, CreateStack for a template of {AWS::S3::Bucket sink, AWS::Kinesis::Stream source, AWS::Logs::LogGroup + two log streams, two AWS::IAM::Roles (one carrying the full Kinesis action set, one deliberately missing kinesis:GetRecords), two AWS::KinesisFirehose::DeliveryStream resources of DeliveryStreamType KinesisStreamAsSource} settles in a TERMINAL StackStatus — CREATE_COMPLETE for a valid template, or CREATE_FAILED/ROLLBACK_COMPLETE/ROLLBACK_FAILED if a resource fails — and DescribeStacks reports that terminal status; it never remains in a `*_IN_PROGRESS` status indefinitely. With the stack complete, the behavior under test is: the fully-permissioned sibling delivers a record put to the shared Kinesis stream under `good/`; the role missing only kinesis:GetRecords delivers nothing under `bad/` and its Firehose CloudWatch error log carries errorCode "Kinesis.AccessDenied"; and granting that same role kinesis:GetRecords in place restores delivery under `bad/` for a subsequently-put record.
Emulator: the check is cut by its harness budget before any assertion is reached — `Check timed out after 60.0s`. The cut is inside `_deploy_cfn`'s terminal-status wait, which is the check's FIRST action and whose `_poll_until` is called with `ctx=None`, so its deadline is its own `timeout_s=300.0` and is NOT shortened by the remaining run budget. A timeout there therefore means exactly one thing: across the whole window, DescribeStacks(StackName=<stack>)["Stacks"][0]["StackStatus"] never reported any of CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE or ROLLBACK_FAILED — the stack stayed in a non-terminal status. (Note that ROLLBACK_COMPLETE is one of the accepted terminal values, so the previously-recorded fast rollback would have ENDED this wait and produced the `ended in ROLLBACK_COMPLETE` assertion instead; it did not.)
Why: a client cannot deploy the standard KDS→Firehose→S3 estate from a template, and worse, cannot even learn that the deploy failed — a CreateStack that never settles leaves every client that waits on DescribeStacks (the AWS CLI's `cloudformation wait`, CDK, Terraform, any SDK waiter) blocked indefinitely rather than returning a failure it can act on. Unobservable as a result: the KinesisStreamAsSource delivery streams reaching ACTIVE, records put to the Kinesis stream landing under `good/`, the Kinesis.AccessDenied delivery-error log for the under-permissioned role, the absence of any object under `bad/` while the permission is missing, and the restoration of delivery after kinesis:GetRecords is granted in place.
Fix: the CloudFormation stack-lifecycle driver for this template — a create whose resource provisioning cannot complete must advance the stack to a terminal status (CREATE_FAILED, then ROLLBACK_COMPLETE or ROLLBACK_FAILED) and report it from DescribeStacks, rather than leaving the stack in a `*_IN_PROGRESS` status; the resource handler whose failure the rollback must be driven from is the one named by the related issue above (the AWS::S3::Bucket handler's own S3 call).
Honest scope note for the fixer: because the check was cut inside its very first wait, NO response of this scenario was compared against a recording. The only emulator-side fact is that the stack reported no terminal StackStatus. The exact non-terminal status it rested in, and whether the Firehose/Kinesis/S3/logs behavior behind the deploy also diverges, are UNKNOWN and must be re-checked once the stack settles. Treat the related issue's AuthorizationHeaderMalformed bucket cause as still in scope: it is the most likely reason the create cannot complete, and this issue is the requirement that whatever the reason, the stack must still reach a terminal status.
Traces: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 375/391 passed (95.9%); service `firehose__kinesis__s3` 24/25 (96%), 1 failed.

firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative — verdict `mismatch`.
  Error: Check timed out after 60.0s
  No traceback frame and no assertion: the check produced no response comparison at all.

Where the cut lands, from the check source the report quotes:
  - `run(ctx)` line 3 calls `stack = _deploy_cfn(ctx, template)` as its first action, before any put_record, any S3 read and any log read.
  - `_deploy_cfn` (check lines 3779-3823 of the report listing) issues `cfn.create_stack(StackName=<sim2real-xsvc-stk-*>, TemplateBody=..., Tags=[{sim2real:managed=true}, {sim2real:prefix=sim2real-xsvc}], Capabilities=[CAPABILITY_IAM, CAPABILITY_NAMED_IAM])`, registers the stack delete as cleanup, then waits:
      `_poll_until(lambda: cfn.describe_stacks(StackName=name)["Stacks"][0]["StackStatus"], lambda s: s in {"CREATE_COMPLETE", "CREATE_FAILED", "ROLLBACK_COMPLETE", "ROLLBACK_FAILED"}, timeout_s=300.0, interval_s=5.0, description=f"CFN stack {name}")`
    — called WITHOUT `ctx=`, so `_poll_until`'s `left = None` branch applies and the deadline is the full 300 s; the harness's 60 s cut therefore fires while that predicate is still false.
  - Only after that wait returns does `_deploy_cfn` raise `AssertionError(f"Stack {name} ended in {stack['StackStatus']}")` for a non-CREATE_COMPLETE terminal status. That assertion is the key the open issue 20261227T121631Z-firehose-kinesis-s3-all-five-kinesis-firehose-s3.md carries (`_deploy_cfn#2|AssertionError|raise AssertionError(f"Stack {name} ended in {stack['StackStatus']}")`) and it was NOT reached in this replay — ROLLBACK_COMPLETE would have satisfied the predicate and reached it.

Expected (requirement): DescribeStacks for the created stack reports a terminal StackStatus. For this template that is CREATE_COMPLETE with Outputs BucketName, StreamName, LogGroupName, BadLogStreamName, BadRoleName; a failing resource is permitted to yield CREATE_FAILED → ROLLBACK_COMPLETE/ROLLBACK_FAILED, but SOME terminal status must be reported.
Actual: no terminal StackStatus reported for the lifetime of the wait. Stack names, request ids and the generated markers are this run's values and are not part of the requirement.

Never reached, and therefore never compared:
  - PutRecord to the stack's Kinesis stream and a `good/`-prefixed object in the stack's bucket containing the good marker;
  - GetLogEvents on the stack's log group / bad log stream yielding an event whose `"errorCode"` is exactly "Kinesis.AccessDenied";
  - the absence of any `bad/`-prefixed object carrying the bad marker while the role lacks kinesis:GetRecords;
  - after PutRolePolicy grants the same role the full Kinesis action set in place, a newly-put record appearing under `bad/`.

## Steps to Reproduce
1. git_clone the repo, then run run_behavioral_suite so the emulator is built and serving.
2. Point a CloudFormation client at the emulator in the Region it serves and CreateStack with a template declaring: an AWS::S3::Bucket sink; an AWS::Kinesis::Stream source; an AWS::Logs::LogGroup with a good and a bad log stream; two AWS::IAM::Roles trusting firehose.amazonaws.com, one with the full Kinesis read action set (DescribeStream, DescribeStreamSummary, GetShardIterator, GetRecords, ListShards) and one with that set MINUS kinesis:GetRecords, both with s3:PutObject on the bucket and logs:PutLogEvents; and two AWS::KinesisFirehose::DeliveryStream resources of DeliveryStreamType KinesisStreamAsSource reading the same Kinesis stream and writing under prefixes good/ and bad/. Pass Capabilities [CAPABILITY_IAM, CAPABILITY_NAMED_IAM] and Outputs BucketName, StreamName, LogGroupName, BadLogStreamName, BadRoleName.
3. Poll DescribeStacks(StackName=<name>)["Stacks"][0]["StackStatus"] every 5 s. Observe that it never becomes one of CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED — the stack rests in a non-terminal `*_IN_PROGRESS` status and the client's waiter never returns. The requirement is that the stack reach a terminal status (CREATE_COMPLETE for this template; otherwise CREATE_FAILED then ROLLBACK_COMPLETE/ROLLBACK_FAILED) and DescribeStacks report it.
4. Call DescribeStackEvents to see which resource the create is stuck on, and whether the rollback was ever driven.
5. Only once the stack settles does the graded behavior run: PutRecord two records to the Kinesis stream; the good marker must appear in an object under good/; GetLogEvents on the bad log stream must yield an event whose "errorCode" is "Kinesis.AccessDenied"; no object under bad/ may carry the bad marker; then PutRolePolicy granting the bad role the full Kinesis action set in place, PutRecord a third record, and that marker must appear under bad/.
6. Confirm the fix by re-replaying firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative.
