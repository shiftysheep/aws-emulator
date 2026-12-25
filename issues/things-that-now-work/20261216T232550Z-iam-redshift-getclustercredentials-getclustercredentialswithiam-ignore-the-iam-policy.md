Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__redshift.get-cluster-credentials-dbuser-outside-policy-resource-denied iam__redshift.get-cluster-credentials-with-iam-dbname-outside-policy-resource-denied iam__redshift.get-cluster-credentials-with-iam-without-grant-denied-until-policy-allows iam__redshift.get-cluster-credentials-without-iam-grant-denied-until-policy-allows
Issue-Key: iam__redshift.get-cluster-credentials-dbuser-outside-policy-resource-denied|_refusal#24|AssertionError|raise AssertionError(f"expected an authorization refusal, the call returned {sorted(out)!r}")
Issue-Key: iam__redshift.get-cluster-credentials-with-iam-dbname-outside-policy-resource-denied|_refusal#21|AssertionError|raise AssertionError(f"expected an authorization refusal, the call returned {sorted(out)!r}")
Issue-Key: iam__redshift.get-cluster-credentials-with-iam-without-grant-denied-until-policy-allows|run#22|AssertionError|assert f"is not authorized to perform: redshift:GetClusterCredentialsWithIAM on resource: {dbname_arn} " in message, (
Issue-Key: iam__redshift.get-cluster-credentials-without-iam-grant-denied-until-policy-allows|run#22|AssertionError|assert f"is not authorized to perform: redshift:GetClusterCredentials on resource: {dbuser_arn} " in message, (
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# iam__redshift: GetClusterCredentials/GetClusterCredentialsWithIAM ignore the IAM policy's dbuser/dbname Resource scoping, and the AccessDenied message does not name the action on the refused resource (2 causes)

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetClusterCredentials

## Description
Two net-new causes in how the emulator authorizes the Redshift credential-vending operations against an IAM identity-based policy. Numbered below with their own failing check ids; both must be closed.

Cause 1 of 2: a policy that Allows the action only on one dbuser/dbname resource ARN is treated as allowing every dbuser/dbname — the out-of-scope call succeeds.
  AWS: Smithy: GetClusterCredentials takes a required DbUser and an optional DbName; GetClusterCredentialsWithIAM takes an optional DbName. Neither models an authorization error, because the refusal is IAM's: AWS evaluates the caller's identity-based policy against the resource ARN arn:aws:redshift:<region>:<account>:dbuser:<cluster>/<dbuser> (and :dbname:<cluster>/<dbname> for the WithIAM variant), so a policy whose Resource names only the granted dbuser (or dbname) refuses a request for any OTHER dbuser/dbname with HTTP 403 and error code AccessDenied — no credentials are issued.
  Emulator: both calls SUCCEED for the resource the policy does not cover. GetClusterCredentials for a dbuser outside the policy's Resource returned DbUser, DbPassword and Expiration; GetClusterCredentialsWithIAM for a dbname outside the policy's Resource returned DbUser, DbPassword, Expiration and NextRefreshTime. The emulator evidently authorizes on the action alone (or on the cluster) and never builds the dbuser/dbname resource ARN.
  Why: this is a privilege-escalation divergence. A client that scopes a role to exactly one database user or one database — the documented way to limit Redshift credential vending — is handed working credentials for users and databases it was explicitly denied, and its least-privilege policy cannot be validated against the emulator at all. Anything built or tested on this behavior ships a policy that looks effective here and is effective on AWS only by luck.
  Fix: the authorization check in the GetClusterCredentials and GetClusterCredentialsWithIAM handlers — construct the dbuser:/dbname: resource ARN for the request and evaluate the caller's identity-based policy against it, not just against the action.
  Traces: iam__redshift.get-cluster-credentials-dbuser-outside-policy-resource-denied, iam__redshift.get-cluster-credentials-with-iam-dbname-outside-policy-resource-denied

Cause 2 of 2: when the call IS refused for want of a grant, the AccessDenied message omits the action-on-resource clause.
  AWS: recorded behavior only — IAM's implicit-deny message for these operations is "User: <caller principal ARN> is not authorized to perform: redshift:GetClusterCredentials on resource: <dbuser ARN> because no identity-based policy allows the redshift:GetClusterCredentials action" (and the same template with redshift:GetClusterCredentialsWithIAM and the dbname ARN). The fixed text is "User: ", " is not authorized to perform: ", " on resource: " and " because no identity-based policy allows the <action> action"; the variable parts are the caller's principal ARN, the action name, and the resource ARN built from the request's cluster and dbuser/dbname.
  Emulator: the code is AccessDenied and the message does begin "User: " and end " because no identity-based policy allows the redshift:GetClusterCredentials[WithIAM] action" (those assertions pass), but the substring "is not authorized to perform: redshift:GetClusterCredentials[WithIAM] on resource: <dbuser/dbname ARN> " is absent — the middle clause either omits the resource or names a different one (the cluster ARN rather than the dbuser:/dbname: ARN).
  Why: the resource ARN in this clause is how a caller discovers WHICH resource its policy failed to cover; without it an operator cannot tell from the error which Resource entry to add, and tooling that parses the action-on-resource clause out of an AccessDenied message gets nothing.
  Fix: the AccessDenied message construction for these two operations — interpolate the action and the dbuser:/dbname: resource ARN into IAM's template.
  Traces: iam__redshift.get-cluster-credentials-with-iam-without-grant-denied-until-policy-allows, iam__redshift.get-cluster-credentials-without-iam-grant-denied-until-policy-allows

## Evidence
Cause 1 — "AssertionError: expected an authorization refusal, the call returned ['DbPassword', 'DbUser', 'Expiration', 'ResponseMetadata']" (check_iam__redshift_get_cluster_credentials_dbuser_outside_policy_resource_denied.py line 241/30, policy 'scoped-db-credentials' allows the action only on the ledger_writer dbuser ARN while the call asks for audit_viewer). And "AssertionError: expected an authorization refusal, the call returned ['DbPassword', 'DbUser', 'Expiration', 'NextRefreshTime', 'ResponseMetadata']" (check_iam__redshift_get_cluster_credentials_with_iam_dbname_outside_policy_resource_denied.py line 236/30, policy 'scoped-iam-db-credentials' allows only DbName 'dev' while the call asks for 'finance'). Expected in both: 403 AccessDenied and no credentials.

Cause 2 — "AssertionError: GetClusterCredentials without a grant: the message does not name the action on the refused resource" (check line 229, asserting f"is not authorized to perform: redshift:GetClusterCredentials on resource: {dbuser_arn} " in message) and the same for GetClusterCredentialsWithIAM (check line 235, dbname_arn). The sibling assertions confirm the code is AccessDenied, the message starts "User: " and ends " because no identity-based policy allows the redshift:GetClusterCredentials[WithIAM] action".

## Steps to Reproduce
1. CreateCluster a single-node cluster and wait for available. Create an IAM role the test can assume.
2. Cause 1: PutRolePolicy allowing Action redshift:GetClusterCredentials on Resource arn:aws:redshift:<region>:<acct>:dbuser:<cluster>/ledger_writer only. Assume the role and call GetClusterCredentials(ClusterIdentifier=<cluster>, DbUser='audit_viewer') — the emulator returns DbUser/DbPassword/Expiration instead of refusing with AccessDenied. Repeat with redshift:GetClusterCredentialsWithIAM scoped to Resource ...:dbname:<cluster>/dev and call GetClusterCredentialsWithIAM(DbName='finance') — it likewise succeeds.
3. Cause 2: PutRolePolicy granting only redshift:DescribeClusters (no credential grant). Assume the role and call GetClusterCredentials(ClusterIdentifier=<cluster>, DbUser=<user>) — the AccessDenied message returned does not contain "is not authorized to perform: redshift:GetClusterCredentials on resource: arn:aws:redshift:<region>:<acct>:dbuser:<cluster>/<user> ". Same for GetClusterCredentialsWithIAM with the dbname ARN.
