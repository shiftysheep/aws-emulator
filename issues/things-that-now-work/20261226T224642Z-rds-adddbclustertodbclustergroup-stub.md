Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.cluster-leaves-cluster-group-and-stays-standalone rds.delete-member-cluster-rejected-until-removed-from-group
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|AddDBClusterToDBClusterGroup|NotImplemented
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 29beeedc1786337f2b76068035743e743e6d62e9

# Implement rds AddDBClusterToDBClusterGroup: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `29beeedc1786337f2b76068035743e743e6d62e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddDBClusterToDBClusterGroup

## Description
`AddDBClusterToDBClusterGroup` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-rds-amazonrdsv19/src/ops/add_db_cluster_to_db_cluster_group.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `AddDBClusterToDBClusterGroup` call, so each one unblocks only when `AddDBClusterToDBClusterGroup` works: `rds.cluster-leaves-cluster-group-and-stays-standalone`, `rds.delete-member-cluster-rejected-until-removed-from-group`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-rds-amazonrdsv19/src/ops/add_db_cluster_to_db_cluster_group.rs`. Replaying the corpus, the emulator refused the `AddDBClusterToDBClusterGroup` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the AddDBClusterToDBClusterGroup operation: operation AddDBClusterToDBClusterGroup is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the rds emulator
Call AddDBClusterToDBClusterGroup and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
