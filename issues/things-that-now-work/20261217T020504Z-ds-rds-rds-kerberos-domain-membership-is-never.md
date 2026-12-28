Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ds__rds.create-cluster-domain-absent-from-directory-service-rejected ds__rds.modify-cluster-domain-without-iam-role-rejected ds__rds.modify-instance-domain-absent-from-directory-service-rejected
Issue-Key: ds__rds.create-cluster-domain-absent-from-directory-service-rejected|_refused#12|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ds__rds.modify-cluster-domain-without-iam-role-rejected|_refused#17|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ds__rds.modify-instance-domain-absent-from-directory-service-rejected|run#16|AssertionError|assert control["DomainMemberships"] == [], (
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.directoryservice#DirectoryService_20150416 com.amazonaws.rds#AmazonRDSv19
Issue-Commit: ac99f90b8f7e21ade2b771a3e552926632cf4b6c

# ds__rds: RDS Kerberos domain membership is never validated — Domain is joined without a Directory Service lookup, without a DomainIAMRoleName, and 'none' is recorded as joined (3 causes)

> _Note: this issue was identified against the code base at commit `ac99f90b8f7e21ade2b771a3e552926632cf4b6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyDBCluster

## Description
Three net-new root causes on the RDS Kerberos-domain surface. The emulator stores whatever Domain string a request carries and never reaches Directory Service or IAM for it.

Cause 1 of 3: CreateDBCluster / ModifyDBCluster / ModifyDBInstance accept a Domain naming a directory that Directory Service does not hold.
AWS: Smithy (com-amazonaws-rds-amazonrdsv19) binds DomainNotFoundFault (awsQueryError code DomainNotFoundFault, HTTP 404) to CreateDBInstance, ModifyDBInstance, CreateDBCluster/ModifyDBCluster and RestoreDBClusterToPointInTime, precisely so a Domain that names no directory is refused. Recorded behavior: the refusal is ('DomainNotFoundFault', 'Requested domain <directory-id> does not exist') — fixed text 'Requested domain ' and ' does not exist', with <directory-id> taken verbatim from the request's Domain member. The refused call creates/changes nothing: the cluster stays 'available' and DomainMemberships stays [].
Emulator: the call succeeds. CreateDBCluster returns a DBCluster envelope with Status 'creating'/'available' for the id that must not exist; ModifyDBCluster returns the modified cluster; ModifyDBInstance records the bogus domain as joined.
Why: a client that provisions a Kerberos-joined database against a mistyped or deleted directory id is told the join succeeded. It then waits forever for a domain membership that will never work, and (for CreateDBCluster) is left holding a cluster AWS would never have created.
Fix: the Domain/DomainFqdn validation step shared by the CreateDBCluster, ModifyDBCluster and ModifyDBInstance handlers — resolve the directory id against the Directory Service state before any mutation, and raise DomainNotFoundFault when it is absent.
Traces: ds__rds.create-cluster-domain-absent-from-directory-service-rejected, ds__rds.modify-cluster-domain-without-iam-role-rejected, ds__rds.modify-instance-domain-absent-from-directory-service-rejected.

Cause 2 of 3: ModifyDBCluster accepts a Domain with no DomainIAMRoleName.
AWS: recorded behavior only (the model types DomainIAMRoleName as a plain optional String, so the pairing rule is not expressible in Smithy). A Domain supplied without a DomainIAMRoleName is refused with ('InvalidParameterCombination', 'IAM role provided is not valid, please check that the role exists and has the correct policies') — the whole message is fixed text, with no variable part. The cluster keeps Status 'available' and DomainMemberships [].
Emulator: the call succeeds and returns the cluster.
Why: the role-pairing precondition AWS enforces before it ever talks to Directory Service is absent, so a client never learns that its join request is incomplete.
Fix: the ModifyDBCluster handler's domain validation — require DomainIAMRoleName whenever Domain is present, and raise InvalidParameterCombination with that message before touching state.
Traces: ds__rds.modify-cluster-domain-without-iam-role-rejected.

Cause 3 of 3: a Domain that joins nothing is reported as a joined DomainMembership.
AWS: recorded behavior only. ModifyDBInstance with Domain='none' leaves an unjoined instance's domain state alone: DescribeDBInstances reports DomainMemberships == [].
Emulator: DescribeDBInstances answers DomainMemberships [{'Domain': 'none', 'Status': 'joined'}] — the request's Domain string is echoed back as a membership with Status 'joined'.
Why: DomainMemberships is how a client checks whether a database is actually Kerberos-joined. Reporting an unconditional 'joined' for an arbitrary string makes that read worthless, and makes the control that proves a refusal left no membership behind unfalsifiable.
Fix: the DBInstance state's domain-membership projection — a membership record must be created only by a join that resolved a real directory, and its Status must track the join's progress rather than being a constant.
Traces: ds__rds.modify-instance-domain-absent-from-directory-service-rejected.

## Evidence
ds__rds.create-cluster-domain-absent-from-directory-service-rejected — AssertionError: expected a refusal, but the call succeeded: None (CreateDBCluster with a Domain Directory Service does not hold); expected ('DomainNotFoundFault', 'Requested domain <directory-id> does not exist').

ds__rds.modify-cluster-domain-without-iam-role-rejected — AssertionError: expected a refusal, but the call succeeded: {'DBCluster': {'DBClusterIdentifier': 'sim2real-rdsdomain-c914b7cb5e21', 'Status': 'available', ...}}; the check expected ('InvalidParameterCombination', 'IAM role provided is not valid, please check that the role exists and has the correct policies') for Domain without DomainIAMRoleName, then ('DomainNotFoundFault', 'Requested domain <directory-id> does not exist') once a valid role is supplied.

ds__rds.modify-instance-domain-absent-from-directory-service-rejected — AssertionError: Domain none gave memberships [{'Domain': 'none', 'Status': 'joined'}]; expected DomainMemberships == [].

Model: CreateDBInstance / ModifyDBInstance / RestoreDBClusterToPointInTime all list DomainNotFoundFault {errorKind: client, httpError: 404, awsQueryError: {code: DomainNotFoundFault, httpResponseCode: 404}}.

## Steps to Reproduce
1. Create an aurora-postgresql DB cluster over a DB subnet group and wait for Status 'available'.
2. Pick a directory id of the form d-<10 chars> that DescribeDirectories does not list.
3. Call ModifyDBCluster(DBClusterIdentifier=<cluster>, Domain=<that id>, ApplyImmediately=True) with no DomainIAMRoleName — observe a 200 with the cluster envelope instead of InvalidParameterCombination 'IAM role provided is not valid, please check that the role exists and has the correct policies'.
4. Repeat with a valid DomainIAMRoleName — observe a 200 instead of DomainNotFoundFault 'Requested domain <that id> does not exist'.
5. Call CreateDBCluster with the same absent Domain — observe the cluster is created.
6. On a DB instance, call ModifyDBInstance(Domain='none', ApplyImmediately=True) and read DescribeDBInstances — observe DomainMemberships [{'Domain': 'none', 'Status': 'joined'}] instead of [].
