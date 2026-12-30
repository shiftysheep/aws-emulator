Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dms.modify-absent-subnet-group-rejected-and-not-created dms.modify-subnet-group-rejects-a-deleted-subnet dms.modify-subnet-group-rejects-single-zone-subnet-set dms.modify-subnet-group-rejects-subnet-of-another-vpc dms.modify-subnet-group-swaps-subnets-and-keeps-omitted-description
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms.modify-absent-subnet-group-rejected-and-not-created|run#18|AssertionError|assert got == expected, (
Issue-Key: dms.modify-subnet-group-rejects-a-deleted-subnet|run#21|AssertionError|assert listed, f"a deleted subnet was refused with message {message!r}"
Issue-Key: dms.modify-subnet-group-rejects-single-zone-subnet-set|run#19|AssertionError|assert sorted(listed) == zones, (
Issue-Key: dms.modify-subnet-group-rejects-subnet-of-another-vpc|run#15|AssertionError|assert got == expected, (
Issue-Key: database-migration-service|ModifyReplicationSubnetGroup|NotImplemented
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 1c1c9d0721c2b0b1e1629cb76d20c6683c756531

# Implement dms ModifyReplicationSubnetGroup: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `1c1c9d0721c2b0b1e1629cb76d20c6683c756531`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyReplicationSubnetGroup

## Description
`ModifyReplicationSubnetGroup` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/ops/modify_replication_subnet_group.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

5 recorded unit(s) fail on their `ModifyReplicationSubnetGroup` call, so each one unblocks only when `ModifyReplicationSubnetGroup` works: `dms.modify-absent-subnet-group-rejected-and-not-created`, `dms.modify-subnet-group-rejects-a-deleted-subnet`, `dms.modify-subnet-group-rejects-single-zone-subnet-set`, `dms.modify-subnet-group-rejects-subnet-of-another-vpc`, `dms.modify-subnet-group-swaps-subnets-and-keeps-omitted-description`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/src/ops/modify_replication_subnet_group.rs`. Replaying the corpus, the emulator refused the `ModifyReplicationSubnetGroup` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_dms_modify_absent_subnet_group_rejected_and_not_created.py", line 175, in run
    assert got == expected, (
           ^^^^^^^^^^^^^^^
AssertionError: modifying an absent group was refused as ('NotImplemented', 'operation ModifyReplicationSubnetGroup is scaffolded but not implemented in this emulator'), expected ('ResourceNotFoundFault', "Replication Subnet Group 'sim2real-behav-dms-none-2fa0b39dfb5c' does not exist.")

## Steps to Reproduce
Boot the dms emulator
Call ModifyReplicationSubnetGroup and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
