Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.maintenance-window-controls-pending-change-application
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.maintenance-window-controls-pending-change-application|run#19|Timeout|instance = rds.describe_db_instances(DBInstanceIdentifier=instance_id)["DBInstances"][0]
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: abcb16f8281ea292e22e32e7dd624c325e736c9c

# rds: the deferred-modification scenario (ModifyDBInstance with ApplyImmediately=false inside a far-future maintenance window) reaches no verdict — the check is killed at its budget with no response graded

> _Note: this issue was identified against the code base at commit `abcb16f8281ea292e22e32e7dd624c325e736c9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyDBInstance

## Description
Cause 1 of 1: the behavioral check rds.maintenance-window-controls-pending-change-application never reaches any of its assertions — it is killed when its process outlives its budget (`Check timed out after 60.0s`), so the whole deferred-modification contract it grades (live value unchanged, requested value reported only in PendingModifiedValues, and the pending change NOT self-applying outside the declared PreferredMaintenanceWindow) is unverified against the emulator. Failing check: rds.maintenance-window-controls-pending-change-application.

AWS:      Smithy (rds 2014-10-31) ModifyDBInstance$ApplyImmediately — "Specifies whether the modifications in this request and any pending modifications are asynchronously applied as soon as possible, regardless of the PreferredMaintenanceWindow setting for the DB instance. By default, this parameter is disabled. If this parameter is disabled, changes to the DB instance are applied during the next maintenance window." DBInstance$PendingModifiedValues targets PendingModifiedValues, documented as "changes that will be applied during the next maintenance window", and carries the member AllocatedStorage (IntegerOptional). The recorded behavior is: CreateDBInstance(AllocatedStorage=20, StorageType=gp2, PreferredMaintenanceWindow=<ddd:hh:mm-ddd:hh:mm>) settles to DBInstanceStatus 'available' with DBInstance$AllocatedStorage 20 and DBInstance$PreferredMaintenanceWindow echoing the requested window (day names folded to lower case); ModifyDBInstance(AllocatedStorage=30, ApplyImmediately=false) is accepted and, on every DescribeDBInstances read thereafter, reports DBInstance$AllocatedStorage still 20 and PendingModifiedValues$AllocatedStorage 30, and the staged value neither applies nor disappears while the instance's next maintenance-window occurrence is days away. Every one of those reads is answered promptly, so the whole sequence fits inside the caller's budget.
Emulator: no verdict is produced at all. The check's process is killed at 60 s, which means the sequence CreateDBInstance → poll DescribeDBInstances for 'available' → ModifyDBInstance → re-read never completed; no assertion failed (an emulator that applied the change live, or that omitted PendingModifiedValues, would have raised the check's own AssertionError in seconds) and no refusal was returned. Hypothesis (neither the model nor the recording states this): the instance created with a PreferredMaintenanceWindow never reports DBInstanceStatus 'available' to the polling read, so the check stays in _wait_for_instance_status until it is killed; an equally consistent reading is that one of the control-plane calls in this sequence does not return.
Why:      a client that creates a DB instance with a preferred maintenance window and then stages a deferred change gets no answer it can act on: `aws rds wait db-instance-available`, Terraform/CDK and every CI pipeline that polls DescribeDBInstances after a create blocks until its own timeout instead of being told the instance is available, and the deferred-change contract (requested value visible only under PendingModifiedValues, applied at the next window) can never be observed.
Fix:      the DB-instance lifecycle/status-settling path shared by CreateDBInstance and ModifyDBInstance in the rds crate (the instance record's pending-status transition and the DescribeDBInstances projection of DBInstanceStatus / PendingModifiedValues), so that a created instance reaches 'available' and a modification staged with ApplyImmediately=false is reported — promptly — as live-value-unchanged plus PendingModifiedValues$AllocatedStorage.
Traces:   rds.maintenance-window-controls-pending-change-application.

## Evidence
Check rds.maintenance-window-controls-pending-change-application [mismatch]:
  Error: Check timed out after 60.0s
  (the check calls CreateDBInstance(DBInstanceClass=db.t3.micro, Engine=mysql, AllocatedStorage=20, StorageType=gp2, PubliclyAccessible=false, PreferredMaintenanceWindow=<a day three days ahead>:04:00-<same day>:04:30, DBSubnetGroupName=<a group over the run's shared network>), then polls DescribeDBInstances for DBInstanceStatus 'available', then ModifyDBInstance(AllocatedStorage=30, ApplyImmediately=False), then asserts on the read-back.)

Expected: the instance reaches DBInstanceStatus 'available' on a prompt DescribeDBInstances read reporting AllocatedStorage 20 and PreferredMaintenanceWindow equal to the requested window; after ModifyDBInstance(AllocatedStorage=30, ApplyImmediately=false), DescribeDBInstances reports AllocatedStorage 20 and PendingModifiedValues {'AllocatedStorage': 30} and keeps reporting that while the window is days away.
Actual:   no DescribeDBInstances read ever satisfies the first poll inside the budget — the check is killed before ModifyDBInstance is graded, so neither the live value, nor PendingModifiedValues, nor the non-self-application of the staged change is ever observed. No error code and no non-2xx response was returned; the divergence is the absence of a settled, promptly readable instance.

## Steps to Reproduce
1. CreateDBSubnetGroup over two subnets of a VPC.
2. CreateDBInstance(DBInstanceIdentifier=<id>, DBInstanceClass='db.t3.micro', Engine='mysql', MasterUsername=<user>, MasterUserPassword=<pw>, AllocatedStorage=20, StorageType='gp2', PubliclyAccessible=false, PreferredMaintenanceWindow='<ddd>:04:00-<ddd>:04:30' for a day three days ahead, DBSubnetGroupName=<group>).
3. Poll DescribeDBInstances(DBInstanceIdentifier=<id>) for DBInstanceStatus == 'available'. On the real service this is reported and the instance's AllocatedStorage is 20 and PreferredMaintenanceWindow is the requested window, lower-cased. Against the emulator the caller is still polling when its budget expires.
4. ModifyDBInstance(DBInstanceIdentifier=<id>, AllocatedStorage=30, ApplyImmediately=false), then DescribeDBInstances again: expect AllocatedStorage 20 and PendingModifiedValues {'AllocatedStorage': 30}, repeatedly, with no self-application while the preferred maintenance window has not come round.
