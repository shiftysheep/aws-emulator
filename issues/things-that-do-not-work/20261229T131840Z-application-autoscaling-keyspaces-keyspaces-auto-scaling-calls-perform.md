Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__keyspaces.disable-write-autoscaling-without-application-autoscaling-permissions-rejected application-autoscaling__keyspaces.table-autoscaling-settings-read-without-application-autoscaling-describe-rejected
Issue-Key: application-autoscaling__keyspaces.disable-write-autoscaling-without-application-autoscaling-permissions-rejected|_refusal#33|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: application-autoscaling__keyspaces.table-autoscaling-settings-read-without-application-autoscaling-describe-rejected|_refusal#32|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.keyspaces#KeyspacesService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.keyspaces#KeyspacesService
Issue-Commit: 9482deede1daa983283bb5217171a12bcdc9a2cf

# application-autoscaling__keyspaces: Keyspaces auto-scaling calls perform no application-autoscaling authorization — UpdateTable (disable) and GetTableAutoScalingSettings both succeed for a cassandra:*-only principal (2 causes)

> _Note: this issue was identified against the code base at commit `9482deede1daa983283bb5217171a12bcdc9a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTable

## Description
Amazon Keyspaces implements table auto scaling by calling Application Auto Scaling on the caller's behalf, so the caller must itself hold the application-autoscaling permissions; a principal holding only cassandra:* is refused. The emulator evaluates no such authorization on either the write path or the read path, so both calls succeed where AWS refuses. 2 net-new causes, both in Keyspaces' auto-scaling surface.

Cause 1 of 2: UpdateTable that disables write auto scaling is not authorized against application-autoscaling.
AWS: Smithy: UpdateTable takes autoScalingSpecification (AutoScalingSpecification) and models AccessDeniedException (httpError 403). Recorded behavior: for a session principal whose only identity-based policy is Allow cassandra:* (its Keyspaces permission is proven in effect first by a successful GetTable on the same table), UpdateTable with autoScalingSpecification.writeCapacityAutoScaling.autoScalingDisabled=true is refused with HTTP 403, error code AccessDeniedException and the message `User <caller-arn> has no application-autoscaling:DescribeScalableTargets permission on table <tableName> or any of its parents.` — fixed text is `User `, ` has no application-autoscaling:DescribeScalableTargets permission on table `, ` or any of its parents.`; the variable parts are the assumed-role session ARN of the caller and the tableName from the request. The registered scalable target is left untouched by the refusal. The same call made by a principal that also holds application-autoscaling:* succeeds and deregisters the write dimension.
Emulator: the call returns HTTP 200 with {"resourceArn": "arn:aws:cassandra:<region>:<account>:/keyspace/<ks>/table/<tb>"} — no authorization is evaluated at all, and the disable is applied.
Why: a client that relies on IAM to keep an auto-scaling-unprivileged principal from mutating a table's scaling configuration gets the opposite — the mutation lands. Least-privilege tests and policy-regression suites written against AWS pass here while the same policy would be refused in AWS, and the AccessDeniedException branch of client error handling is never exercised.
Fix: the Keyspaces UpdateTable handler's authorization step — when the request carries autoScalingSpecification, the caller's permission for the Application Auto Scaling actions Keyspaces performs on its behalf must be evaluated before the update is applied, and the refusal rendered as AccessDeniedException/403 with the message above.
Traces: application-autoscaling__keyspaces.disable-write-autoscaling-without-application-autoscaling-permissions-rejected.

Cause 2 of 2: GetTableAutoScalingSettings is not authorized against application-autoscaling either.
AWS: Smithy: GetTableAutoScalingSettings models AccessDeniedException (httpError 403) and returns autoScalingSpecification + replicaSpecifications. Recorded behavior: the same cassandra:*-only session (again with its Keyspaces permission proven by a successful GetTable) is refused with HTTP 403, AccessDeniedException and the message `User <caller-arn> has no application-autoscaling:DescribeScalableTargets permission on table autoscaling or any of its parents.` — note AWS names the resource `table autoscaling` on this path, not the table the request named; the only variable part is the caller's session ARN. Once the role is granted application-autoscaling:DescribeScalableTargets, DescribeScalingPolicies and cloudwatch:DescribeAlarms, the same read returns the settings.
Emulator: the call returns HTTP 200 carrying the full autoScalingSpecification (writeCapacityAutoScaling with autoScalingDisabled/minimumUnits/maximumUnits/scalingPolicy) and replicaSpecifications: [].
Why: scaling bounds and policies are readable by a principal AWS refuses, so the emulator under-reports the permission set an application actually needs and never produces the AccessDeniedException clients must handle.
Fix: the Keyspaces GetTableAutoScalingSettings handler's authorization step, with the same refusal rendering (message naming `table autoscaling`).
Traces: application-autoscaling__keyspaces.table-autoscaling-settings-read-without-application-autoscaling-describe-rejected.

## Evidence
Cause 1 — expected: AccessDeniedException / 403, message `User arn:aws:sts::<account>:assumed-role/<role>/<session> has no application-autoscaling:DescribeScalableTargets permission on table <tableName> or any of its parents.`; actual: HTTP 200, body {'resourceArn': 'arn:aws:cassandra:us-west-2:000000000000:/keyspace/sim2real_xsvc_ks_b701fdc5325c/table/sim2real_xsvc_tb_f4bb8d5c000d'} — harness raised AssertionError: expected a refusal, but the call succeeded.
Cause 2 — expected: AccessDeniedException / 403, message `User arn:aws:sts::<account>:assumed-role/<role>/<session> has no application-autoscaling:DescribeScalableTargets permission on table autoscaling or any of its parents.`; actual: HTTP 200 with {'keyspaceName': ..., 'tableName': ..., 'resourceArn': ..., 'autoScalingSpecification': {'writeCapacityAutoScaling': {'autoScalingDisabled': False, 'minimumUnits': 1, 'maximumUnits': 3, 'scalingPolicy': {...targetValue 40.0}}}, 'replicaSpecifications': []} — AssertionError: expected a refusal, but the call succeeded.
In both checks the denied role's cassandra:* permission is proven in effect first (GetTable succeeds), so the missing refusal is not a propagation artifact.

## Steps to Reproduce
1. CreateKeyspace, then CreateTable (PROVISIONED 1/1) with autoScalingSpecification.writeCapacityAutoScaling {autoScalingDisabled:false, minimumUnits:1, maximumUnits:3, scalingPolicy.targetTrackingScalingPolicyConfiguration.targetValue:40}; wait for status ACTIVE.
2. Create an IAM role trusted by the account root whose only inline policy is Allow cassandra:* on *, and assume it.
3. With those session credentials call GetTable (succeeds — control), then:
   a. UpdateTable(keyspaceName, tableName, autoScalingSpecification={writeCapacityAutoScaling:{autoScalingDisabled:true}}) -> expect AccessDeniedException/403 naming application-autoscaling:DescribeScalableTargets on table <tableName>; observe HTTP 200 and the target deregistered.
   b. GetTableAutoScalingSettings(keyspaceName, tableName) -> expect AccessDeniedException/403 naming `table autoscaling`; observe HTTP 200 with the full specification.
