Issue-Source: trace-sweep-divergence
Issue-Trace: cluster-group-admin-credentials-without-routing
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cluster-group-admin-credentials-without-routing rds-db-shard-group-cluster-lookup-before-capacity-validation
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|CreateDBClusterGroup|4xx->2xx|$.ErrorResponse
Issue-Key: rds|CreateDBClusterGroup|4xx->2xx|status
Issue-Key: rds|DescribeDBClusterGroups|4xx->2xx|$.ErrorResponse
Issue-Key: rds|DescribeDBClusterGroups|4xx->2xx|status
Issue-Key: rds|CreateDBShardGroup|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|CreateDBShardGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|CreateDBShardGroup|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 441cb91ec7a9446989755e29c04c9a79a9c37f91

# rds create paths skip their precondition checks and admit resources AWS refuses (3 causes)

> _Note: this issue was identified against the code base at commit `441cb91ec7a9446989755e29c04c9a79a9c37f91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBClusterGroup

## Description
Two RDS create operations answer 200/400 from their own local shape checks without running the preconditions AWS checks first, so a request AWS refuses is admitted (and the refusal that should have come out is replaced by an unrelated one).

Cause 1 of 3: CreateDBClusterGroup with AdminUsername/AdminUserPassword but EnableRouting unset.
AWS: 400, Error.Type 'Sender', Error.Code 'InvalidParameterValue', Message "Aurora can't create the DB cluster group with admin user credentials because routing isn't enabled. Enable routing for the new DB cluster group, or omit the admin user credentials." — the whole sentence is fixed text; nothing in it is request-derived (Smithy: CreateDBClusterGroup input carries EnableRouting (BooleanOptional), RoutingEndpointConfiguration, AdminUsername and AdminUserPassword (SensitiveString); the modelled errors are DBClusterGroupAlreadyExists/QuotaExceeded/InsufficientAvailableIPsInSubnet/InvalidSubnet, so the pairing refusal is the service-common InvalidParameterValue — recorded behavior for the wording).
Emulator: 200, and the DB cluster group is created with admin credentials and no routing.
Why: the client believes it provisioned an admin-credentialed cluster group; on AWS no group exists at all, so every later call in the workflow is aimed at a resource the real service never created, and the configuration rule (admin credentials require routing) is silently unenforced.
Fix: CreateDBClusterGroup's input validation — reject AdminUsername/AdminUserPassword when EnableRouting is not true, before any state is written.
Traces: cluster-group-admin-credentials-without-routing#task#1.

Cause 2 of 3: DescribeDBClusterGroups for that identifier afterwards.
AWS: 404, Error.Code 'DBClusterGroupNotFound' (Smithy: DescribeDBClusterGroups errors = DBClusterGroupNotFoundFault, errorKind client, httpError 404, awsQueryError code 'DBClusterGroupNotFound'), Message "Aurora can't find the specified cluster group. Verify that the resource exists and is available in your Region." — entirely fixed text.
Emulator: 200, describing the group the refused create left behind.
Why: a client cannot distinguish 'created' from 'refused' anywhere in the workflow; a cleanup or idempotency path keyed on the 404 never runs. This follows from cause 1 but is a second graded wire answer, and it also shows DescribeDBClusterGroups has no not-found path exercised here.
Fix: once cause 1 refuses the create, DescribeDBClusterGroups must answer DBClusterGroupNotFound with the sentence above for an identifier that holds no group.
Traces: cluster-group-admin-credentials-without-routing#task#2.

Cause 3 of 3: CreateDBShardGroup naming a DB cluster that does not exist, with MinACU greater than MaxACU.
AWS: resolves the DBClusterIdentifier first and answers 404, Error.Code 'DBClusterNotFoundFault', Message "The DB cluster doesn't exist." — fixed text, no request values (Smithy: CreateDBShardGroup errors include DBClusterNotFoundFault, errorKind client, httpError 404, awsQueryError code 'DBClusterNotFoundFault'; input members DBClusterIdentifier (required), MaxACU (required), MinACU).
Emulator: 400, Error.Code 'InvalidParameterCombination', Message 'MinACU (64) must not exceed MaxACU (16): the minimum capacity of a DB shard group cannot be above its maximum' — the capacity comparison runs before the cluster lookup, and its wording is the emulator's own.
Why: the client is told its capacity numbers are wrong when the real fault is a missing cluster; retrying with corrected ACUs still fails on AWS, and a caller that branches on DBClusterNotFoundFault (create-the-cluster-then-retry) never takes that branch. Status is 400 instead of 404 as well.
Fix: CreateDBShardGroup's handler — resolve DBClusterIdentifier and raise DBClusterNotFoundFault before validating MinACU/MaxACU.
Traces: rds-db-shard-group-cluster-lookup-before-capacity-validation#task#3.

## Evidence
Replay, 3 clusters:
- CreateDBClusterGroup: status expected 400, got 200; $.ErrorResponse missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidParameterValue', 'Message': "Aurora can't create the DB cluster group with admin user credentials because routing isn't enabled. Enable routing for the new DB cluster group, or omit the admin user credentials."}, 'RequestId': '<shaped-not-asserted>'}, got None).
- DescribeDBClusterGroups: status expected 404, got 200; $.ErrorResponse missing (expected Code 'DBClusterGroupNotFound', Message "Aurora can't find the specified cluster group. Verify that the resource exists and is available in your Region.").
- CreateDBShardGroup: status expected 404, got 400; Error.Code expected 'DBClusterNotFoundFault', got 'InvalidParameterCombination'; Error.Message expected "The DB cluster doesn't exist.", got 'MinACU (64) must not exceed MaxACU (16): the minimum capacity of a DB shard group cannot be above its maximum'.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateDBClusterGroup with DBClusterGroupIdentifier=<name>, Engine=aurora-postgresql, AdminUsername/AdminUserPassword set and EnableRouting omitted -> 200 instead of 400 InvalidParameterValue.
3. DescribeDBClusterGroups with that same DBClusterGroupIdentifier -> 200 instead of 404 DBClusterGroupNotFound.
4. CreateDBShardGroup with a DBClusterIdentifier that was never created and MinACU=64, MaxACU=16 -> 400 InvalidParameterCombination about the ACUs instead of 404 DBClusterNotFoundFault "The DB cluster doesn't exist.".
5. Re-replay cluster-group-admin-credentials-without-routing (task#1, task#2) and rds-db-shard-group-cluster-lookup-before-capacity-validation (task#3).
