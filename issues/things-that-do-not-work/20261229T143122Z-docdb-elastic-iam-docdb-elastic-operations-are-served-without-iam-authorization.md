Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: docdb-elastic__iam.delete-cluster-explicit-deny-on-one-arn-rejected-beside-allow-all docdb-elastic__iam.update-cluster-role-scoped-to-one-cluster-arn-rejected-on-another docdb-elastic__iam.update-cluster-missing-cluster-refused-before-shard-capacity-is-validated
Issue-Key: docdb-elastic__iam.delete-cluster-explicit-deny-on-one-arn-rejected-beside-allow-all|run#26|AssertionError|assert denied == (
Issue-Key: docdb-elastic__iam.update-cluster-role-scoped-to-one-cluster-arn-rejected-on-another|run#15|AssertionError|assert denied == (
Issue-Key: docdb-elastic__iam.update-cluster-missing-cluster-refused-before-shard-capacity-is-validated|run#22|AssertionError|assert denied == (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# DocDB Elastic operations are served without IAM authorization, so denials surface as ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCluster, UpdateCluster

## Description
Cause 1 of 1: docdb-elastic:DeleteCluster and docdb-elastic:UpdateCluster never consult the caller's identity policies — an explicit Deny on one cluster ARN, and an Allow that does not cover the requested ARN, both fall through to the service's lookup and answer ResourceNotFoundException.

AWS: recorded behavior only — IAM authorization is not expressed in the Smithy model. AWS authorizes the request against the clusterArn BEFORE resolving the resource, so a Deny naming that ARN wins over a broader Allow and the call is refused with AccessDeniedException whose message is 'User: <caller-arn> is not authorized to perform: docdb-elastic:DeleteCluster on resource: <cluster-arn> with an explicit deny in an identity-based policy' (and '... because no identity-based policy allows the docdb-elastic:UpdateCluster action' for an ARN no Allow covers) — fixed text with the caller ARN, the action and the request's clusterArn. Only an ARN the policy DOES cover reaches the service and may answer ResourceNotFoundException. Ordering matters: IAM refusals precede both the existence check and input validation (the shard-capacity check in one trace).

Emulator: all three calls answer ('ResourceNotFoundException', 'Unable to find the cluster') — the Deny and the resource scoping are ignored, and the refusal the caller must see is replaced by a not-found.

Why: a client cannot distinguish 'you may not touch this cluster' from 'this cluster does not exist'; an explicit Deny protecting a production cluster has no effect, and the 403/AccessDeniedException path is never exercised.

Fix: the authorization step shared by the docdb-elastic handlers — evaluate the request's clusterArn against the caller's policies before the cluster lookup and before input validation.

Traces: docdb-elastic__iam.delete-cluster-explicit-deny-on-one-arn-rejected-beside-allow-all, docdb-elastic__iam.update-cluster-role-scoped-to-one-cluster-arn-rejected-on-another, docdb-elastic__iam.update-cluster-missing-cluster-refused-before-shard-capacity-is-validated.

## Evidence
Expected ('AccessDeniedException', 'User: <session-arn> is not authorized to perform: docdb-elastic:DeleteCluster on resource: <cluster-arn> with an explicit deny in an identity-based policy').
Actual, all three checks: ('ResourceNotFoundException', 'Unable to find the cluster').

## Steps to Reproduce
1. Create a role with Allow docdb-elastic:* on * plus an explicit Deny on docdb-elastic:DeleteCluster for one cluster ARN; assume it.
2. Call DeleteCluster with that ARN.
3. Observe ResourceNotFoundException instead of the explicit-deny AccessDeniedException. Repeat with UpdateCluster on an ARN outside a narrow Allow.
