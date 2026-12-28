Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__internetmonitor.deploy-cloudformation-internetmonitor-monitor-round-trip-update-and-delete
Issue-Key: cloudformation__internetmonitor.deploy-cloudformation-internetmonitor-monitor-round-trip-update-and-delete|run#15|AssertionError|assert out["MonitorCreatedAt"] == created["CreatedAt"].strftime("%Y-%m-%dT%H:%M:%SZ"), (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__internetmonitor: Fn::GetAtt CreatedAt on an AWS::InternetMonitor::Monitor is a string with a trailing 'Z' that does not equal GetMonitor's CreatedAt

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMonitor

## Description
1 net-new root cause in this service.

Cause 1 of 1: the CreatedAt attribute CloudFormation publishes for an AWS::InternetMonitor::Monitor does not agree with the timestamp Internet Monitor itself reports.
AWS: Fn::GetAtt <Monitor>.CreatedAt resolves to the same instant GetMonitor returns in its CreatedAt member; Smithy: internetmonitor GetMonitor output member CreatedAt is a timestamp, so an SDK parses it into the same point in time as the stack output, and comparing the two yields equality.
Emulator: the stack output carries the string '<ISO-8601 with microseconds and a literal Z>' while GetMonitor answers a timestamp in the caller's local offset, and the two do not compare equal — the difference is not only the rendering of a clock reading but a mismatch between the two surfaces for one resource.
Why: a client that uses the stack's CreatedAt output to key or correlate a monitor against GetMonitor cannot match them.
Fix: the AWS::InternetMonitor::Monitor resource handler's attribute serialisation, so CreatedAt is published as the same instant GetMonitor returns.
Traces: cloudformation__internetmonitor.deploy-cloudformation-internetmonitor-monitor-round-trip-update-and-delete

## Evidence
deploy-cloudformation-internetmonitor-monitor-round-trip-update-and-delete:
  expected: GetAtt CreatedAt == GetMonitor CreatedAt
  actual:   AssertionError: GetAtt CreatedAt '2026-12-27T11:42:32.101399Z' != GetMonitor CreatedAt datetime.datetime(2026, 12, 27, 11, 42, 32, 101399, tzinfo=tzlocal())

## Steps to Reproduce
1. Point the SDK at the emulator with region us-west-2.
2. CreateStack with an AWS::InternetMonitor::Monitor and an Output of Fn::GetAtt <Monitor>.CreatedAt.
3. DescribeStacks for the output and GetMonitor for the same monitor; the two CreatedAt values do not represent the same instant under SDK parsing.
