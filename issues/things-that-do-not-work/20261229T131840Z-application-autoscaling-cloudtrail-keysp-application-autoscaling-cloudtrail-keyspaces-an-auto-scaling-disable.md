Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudtrail__keyspaces.refused-autoscaling-disable-is-logged-with-its-access-denied-rejected
Issue-Key: application-autoscaling__cloudtrail__keyspaces.refused-autoscaling-disable-is-logged-with-its-access-denied-rejected|_refusal#31|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.keyspaces#KeyspacesService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.keyspaces#KeyspacesService
Issue-Commit: 9482deede1daa983283bb5217171a12bcdc9a2cf

# application-autoscaling__cloudtrail__keyspaces: an auto-scaling disable by a principal without application-autoscaling permission is applied instead of refused, so no AccessDenied audit record can exist

> _Note: this issue was identified against the code base at commit `9482deede1daa983283bb5217171a12bcdc9a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTable

## Description
Cause 1 of 1: Keyspaces UpdateTable applies an auto-scaling disable for a principal that holds no application-autoscaling permission, so the refusal this check audits never happens.
AWS: Smithy: UpdateTable accepts autoScalingSpecification and models AccessDeniedException (httpError 403). Recorded behavior: a session principal whose only policy is Allow cassandra:* (Keyspaces permission proven in effect by a prior successful GetTable) calling UpdateTable with autoScalingSpecification.writeCapacityAutoScaling.autoScalingDisabled=true is refused with HTTP 403 / AccessDeniedException and the message `User <caller-arn> has no application-autoscaling:DescribeScalableTargets permission on table <tableName> or any of its parents.` (fixed text `User `, ` has no application-autoscaling:DescribeScalableTargets permission on table `, ` or any of its parents.`; variable parts are the caller's assumed-role session ARN and the request's tableName). The registered scalable target survives the refusal, and CloudTrail event history then holds an AlterTable record from eventSource cassandra.amazonaws.com carrying errorCode `AccessDenied` and that same errorMessage, attributed to the denied session's ARN; the permitted principal's later successful disable produces DeregisterScalableTarget records with invokedBy cassandra.<region>.amazonaws.com.
Emulator: the refused call instead returns HTTP 200 with {"resourceArn": "arn:aws:cassandra:<region>:<account>:/keyspace/<ks>/table/<tb>"}; the disable is applied, so the check never reaches the audit assertions and no AccessDenied AlterTable record can be produced.
Why: an auditing client cannot see denied control-plane attempts on Keyspaces auto scaling at all — the denial does not occur and no errorCode-bearing record is written — and the privileged mutation it was supposed to block succeeds.
Fix: the Keyspaces UpdateTable handler's authorization step (evaluate the Application Auto Scaling actions Keyspaces performs on the caller's behalf before applying autoScalingSpecification), and the Keyspaces audit emitter that records the refused call as AlterTable with errorCode AccessDenied. Related but not covering this: open issue 20261108T081736Z-autoscaling-cloudtrail-auto-scaling-control-plane-calls-are-never-auditable.md (Auto Scaling control-plane calls not auditable) and 20261031T171713Z-cloudtrail-audit-records-are-attributed-to-the-ambient.md.
Traces: application-autoscaling__cloudtrail__keyspaces.refused-autoscaling-disable-is-logged-with-its-access-denied-rejected.

## Evidence
Expected: AccessDeniedException / HTTP 403 with message `User arn:aws:sts::<account>:assumed-role/<role>/<session> has no application-autoscaling:DescribeScalableTargets permission on table <tableName> or any of its parents.`, followed by a cassandra.amazonaws.com AlterTable event-history record with errorCode 'AccessDenied' and that errorMessage.
Actual: HTTP 200, body {'resourceArn': 'arn:aws:cassandra:us-west-2:000000000000:/keyspace/sim2real_xsvc_ks_85803a4d2936/table/sim2real_xsvc_tb_0eaa6ec01180'} — AssertionError: expected a refusal, but the call succeeded. The denied role's cassandra:* permission was confirmed first by a successful GetTable, so this is not permission propagation.

## Steps to Reproduce
1. CreateKeyspace + CreateTable (PROVISIONED) with writeCapacityAutoScaling enabled (min 1, max 2, targetValue 55); wait for ACTIVE and for DescribeScalableTargets(ServiceNamespace='cassandra', ResourceIds=['keyspace/<ks>/table/<tb>']) to report cassandra:table:WriteCapacityUnits.
2. Assume a role whose only inline policy is Allow cassandra:* on *; confirm GetTable succeeds with those credentials.
3. Call UpdateTable(keyspaceName, tableName, autoScalingSpecification={writeCapacityAutoScaling:{autoScalingDisabled:true}}) with those credentials.
4. Expect AccessDeniedException/403 and an unchanged registered scalable target, then an AlterTable record in CloudTrail LookupEvents with errorCode 'AccessDenied'; observe HTTP 200 and the target deregistered.
