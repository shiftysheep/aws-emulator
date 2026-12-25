Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-create-desired-state-over-modelled-length-accepted
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-create-desired-state-over-modelled-length-accepted update-resource-patch-ops-on-absent-paths
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: logs|DescribeLogGroups|2xx->2xx|$.logGroups[*]
Issue-Key: logs|DescribeLogGroups|2xx->2xx|$.logGroups[*].retentionInDays
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 747c8eeab8fd2ce1445eb1642e5c84472a9ce8c9

# logs: CloudWatch Logs state does not reflect resource mutations made through Cloud Control

> _Note: this issue was identified against the code base at commit `747c8eeab8fd2ce1445eb1642e5c84472a9ce8c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLogGroups

## Description
Two CloudWatch Logs read-back defects with one shared fault: DescribeLogGroups does not report the log-group state that a Cloud Control mutation of AWS::Logs::LogGroup established, so the Logs API and the Cloud Control view of the same resource disagree. A fixer must close BOTH before submitting.

Cause 1 of 2: a log group created through Cloud Control is not returned by DescribeLogGroups.
  AWS: Smithy: DescribeLogGroups returns logGroups, a list of LogGroup structures; the LogGroup shape's members are logGroupName @length(1,512) @pattern ^[\.\-_/#A-Za-z0-9]+$, arn (the ARN form WITH the trailing ':*'), logGroupArn (the form WITHOUT it), creationTime, retentionInDays, metricFilterCount, storedBytes, logGroupClass, dataProtectionStatus, deletionProtectionEnabled, bearerTokenAuthenticationEnabled. AWS::Logs::LogGroup is backed by the CloudWatch Logs API itself, so a log group created by CloudControl CreateResource is an ordinary log group: DescribeLogGroups filtered on its name answers HTTP 200 with exactly one entry, logGroupName equal to the created name, arn/logGroupArn derived from region, account and name, logGroupClass STANDARD, metricFilterCount 0 and storedBytes 0 when nothing has been written. (The recorded region/account/name are per-run values, not requirements.)
  Emulator: the response is HTTP 200 but logGroups is empty — $.logGroups[0] is absent entirely.
  Why: a client that provisions through Cloud Control and then reads or tails the log group through the Logs API finds nothing there, so the resource appears not to exist to every CloudWatch Logs consumer (PutLogEvents, DescribeLogStreams, subscription filters) even though Cloud Control is supposed to have created it.
  Fix: the AWS::Logs::LogGroup Cloud Control handler must create the log group in the shared CloudWatch Logs state that DescribeLogGroups reads, rather than in handler-private state. NOTE: in this fixture the preceding CreateResource is itself refused (filed separately for service cloudcontrolapi, fixture cloudcontrol-create-desired-state-over-modelled-length-accepted#task#1), so this step must be re-replayed once that refusal is fixed and any remaining Logs-side absence chased from there.
  Traces: cloudcontrol-create-desired-state-over-modelled-length-accepted#task#4.

Cause 2 of 2: a retention period set by a Cloud Control UpdateResource patch is not reflected in DescribeLogGroups.
  AWS: Smithy: LogGroup.retentionInDays targets Days (integer); it is present only when a retention policy applies to the log group. A JSON-Patch 'add' of /RetentionInDays onto a log group that has no retention set adds that property, so after the update DescribeLogGroups reports retentionInDays equal to the value the patch supplied (the recording's 14 is the request's value, not a requirement).
  Emulator: the response is HTTP 200 and the log group is present, but retentionInDays is absent from it — the patched value was never applied to the Logs-side record.
  Why: a client that sets retention through Cloud Control and verifies or relies on it through the Logs API sees an unbounded-retention log group, so retention/compliance checks and cost controls silently read the wrong value.
  Fix: the AWS::Logs::LogGroup update handler's write path into CloudWatch Logs state — apply the patched RetentionInDays to the log-group record that DescribeLogGroups serves (equivalent to PutRetentionPolicy).
  Traces: update-resource-patch-ops-on-absent-paths#task#7.

Related open issues that do NOT cover these: 20261219T092614Z-cloudcontrolapi-3-net-new-causes-updateresource-ignores-the.md owns the Cloud Control UpdateResource refusal in this same fixture (update-resource-patch-ops-on-absent-paths#task#5) but is filed against cloudcontrolapi and says nothing about the CloudWatch Logs read-back; 20261217T020047Z-cloudcontrol-logs-four-net-new-causes-unsupported-list.md covers unsupported LIST/UPDATE refusals, generated log-stream names and a log group ARN, not these two read-backs.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 53 fixtures, 261 steps, 229 passed, 30 mismatched, score 87.7%.

Cause 1 — DescribeLogGroups, fixture cloudcontrol-create-desired-state-over-modelled-length-accepted step task#4: status 200 expected and 200 got; $.logGroups[0] missing — expected {'arn': 'arn:aws:logs:<region>:<account>:log-group:<name>:*', 'bearerTokenAuthenticationEnabled': False, 'creationTime': '<shaped-not-asserted>', 'deletionProtectionEnabled': False, 'logGroupArn': 'arn:aws:logs:<region>:<account>:log-group:<name>', 'logGroupClass': 'STANDARD', 'logGroupName': '<name>', 'metricFilterCount': 0, 'storedBytes': 0}, got None.

Cause 2 — DescribeLogGroups, fixture update-resource-patch-ops-on-absent-paths step task#7: status 200 expected and 200 got; $.logGroups[0].retentionInDays missing (expected 14, got None) — the log group itself is present, only the patched retention is not.

Smithy (com.amazonaws.cloudwatchlogs#LogGroup): members logGroupName, arn (trailing ':*'), logGroupArn (no trailing ':*'), creationTime, retentionInDays, metricFilterCount, storedBytes, logGroupClass, deletionProtectionEnabled, bearerTokenAuthenticationEnabled.

## Steps to Reproduce
1. Clone the repository and boot the emulator built from it.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay fixture cloudcontrol-create-desired-state-over-modelled-length-accepted — create an AWS::Logs::LogGroup via Cloud Control CreateResource, then call DescribeLogGroups for that name (step task#4); expect one LogGroup entry for it, observe an empty logGroups list.
4. Cause 2: replay fixture update-resource-patch-ops-on-absent-paths — Cloud Control UpdateResource with a JSON-Patch 'add' of /RetentionInDays on a log group that has none, then call DescribeLogGroups for that name (step task#7); expect retentionInDays equal to the patched value, observe the member absent.
