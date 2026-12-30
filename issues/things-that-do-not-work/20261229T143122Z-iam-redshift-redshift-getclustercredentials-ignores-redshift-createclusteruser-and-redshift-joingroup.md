Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__redshift.get-cluster-credentials-autocreate-without-create-cluster-user-denied iam__redshift.get-cluster-credentials-db-groups-without-join-group-denied
Issue-Key: iam__redshift.get-cluster-credentials-autocreate-without-create-cluster-user-denied|_denied#20|AssertionError|raise AssertionError(f"the call was expected to be denied but returned keys {sorted(answer)!r}")
Issue-Key: iam__redshift.get-cluster-credentials-db-groups-without-join-group-denied|_denied#21|AssertionError|raise AssertionError(f"the call was expected to be denied but returned keys {sorted(answer)!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Redshift GetClusterCredentials ignores redshift:CreateClusterUser and redshift:JoinGroup

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetClusterCredentials

## Description
Cause 1 of 1: GetClusterCredentials vends credentials for AutoCreate and for DbGroups without authorizing the additional actions those options require.

AWS: recorded behavior only — these per-option authorizations are not expressed in the Smithy model. Per https://docs.aws.amazon.com/redshift/latest/mgmt/generating-iam-credentials-role-permissions.html, AutoCreate=true additionally requires redshift:CreateClusterUser on the dbuser resource, and DbGroups additionally requires redshift:JoinGroup on each named dbgroup resource. Without them the call is refused with AccessDenied/AccessDeniedException naming the caller, the missing action and the dbuser/dbgroup resource ARN, and no DbUser/DbPassword is returned.

Emulator: both calls return credentials — the response carries DbPassword, DbUser and Expiration — so neither extra permission is evaluated.

Why: a role intended only to use existing users and groups can silently create database users and join privileged groups; the database-side privilege boundary AWS enforces through IAM is absent.

Fix: the GetClusterCredentials handler's authorization step — evaluate redshift:CreateClusterUser when AutoCreate is set and redshift:JoinGroup for every DbGroups entry before minting credentials.

Traces: iam__redshift.get-cluster-credentials-autocreate-without-create-cluster-user-denied, iam__redshift.get-cluster-credentials-db-groups-without-join-group-denied.

## Evidence
"the call was expected to be denied but returned keys ['DbPassword', 'DbUser', 'Expiration', 'ResponseMetadata']" — for AutoCreate without redshift:CreateClusterUser and for DbGroups without redshift:JoinGroup.

## Steps to Reproduce
1. Grant a role redshift:GetClusterCredentials on the dbuser ARN only.
2. Call GetClusterCredentials with AutoCreate=true, then with DbGroups=[<group>].
3. Both return credentials instead of being refused.
