Issue-Source: trace-sweep-divergence
Issue-Trace: kinesisanalyticsv2-application-maintenance-and-config-deletes-rejected
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesisanalyticsv2-application-maintenance-and-config-deletes-rejected
Issue-Shape-Id: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Key: kinesisanalyticsv2|DescribeApplicationOperation|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Trace-Services: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: 39f55a134a18c3f2c7deaccded25c1fe2d820a72

# DescribeApplicationOperation ResourceNotFoundException message omits the quoted application name and account id

> _Note: this issue was identified against the code base at commit `39f55a134a18c3f2c7deaccded25c1fe2d820a72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeApplicationOperation

## Description
Cause 1 of 1: DescribeApplicationOperation's not-found error message is worded differently from AWS's, so the status and error type are right but the message body is not.

AWS: Smithy (com-amazonaws-kinesisanalyticsv2-kinesisanalytics-20180523): DescribeApplicationOperation takes required ApplicationName (@length 1-128, pattern ^[a-zA-Z0-9_.-]+$) and required OperationId (@length 1-64), and models ResourceNotFoundException (client, httpError 400) among its errors. The model does not fix the message text, so the requirement comes from the recorded response: for an OperationId that names no operation of an existing application, AWS answers HTTP 400 with the error type recorded in the fixture and the message
  Application operation '<OperationId>' does not exist for app '<ApplicationName>' under account <accountId>
Fixed text: "Application operation '", "' does not exist for app '", "' under account " — no trailing period. Variable parts: <OperationId> taken from the request (single-quoted), <ApplicationName> taken from the request (single-quoted), and <accountId> the caller's 12-digit account id from the emulator's state. The recording's '1.1', 'sim2real-probe-kdav2-app-853c100e' and 000000000000 are that run's values filling the template, not part of it.

Emulator: answers HTTP 400 with the same error type, but the message
  Application operation '<OperationId>' does not exist for application <ApplicationName>.
It says "for application" instead of "for app", leaves the application name unquoted, drops the " under account <accountId>" clause entirely, and appends a trailing period. Replay reports $.Message value_mismatch (expected "Application operation '1.1' does not exist for app 'sim2real-probe-kdav2-app-853c100e' under account 000000000000", got "Application operation '1.1' does not exist for application sim2real-probe-kdav2-app-853c100e.").

Why: a client that matches on, logs or surfaces the service's error text gets a string AWS never emits. The account id is the part of AWS's message that disambiguates a cross-account lookup, so tooling and operators that read it out of the error (and tests asserting the documented wording) see nothing where AWS puts the account, and any string comparison against the real service's message fails even though the status and error code are correct.

Fix: the DescribeApplicationOperation handler's not-found path for the kinesisanalyticsv2 service — the place that formats the ResourceNotFoundException message when the requested OperationId is absent from an existing application. It must build AWS's template from the request's OperationId and ApplicationName plus the account id held in state, rather than its own "for application <name>." phrasing.

Traces: kinesisanalyticsv2-application-maintenance-and-config-deletes-rejected#task#5 (the only member of this cluster).

## Evidence
Fixture kinesisanalyticsv2-application-maintenance-and-config-deletes-rejected, step task#5, operation DescribeApplicationOperation.
Expected status 400, actual status 400 (status and error type agree).
Diverging field $.Message:
  expected: "Application operation '1.1' does not exist for app 'sim2real-probe-kdav2-app-853c100e' under account 000000000000"
  actual:   "Application operation '1.1' does not exist for application sim2real-probe-kdav2-app-853c100e."
Differences: "for app '<name>'" vs "for application <name>" (quoting and wording), missing " under account <accountId>" clause, and an extra trailing period.
Smithy reference: DescribeApplicationOperation errors = InvalidArgumentException | ResourceNotFoundException | UnsupportedOperationException, all client errors with httpError 400; inputs ApplicationName (required) and OperationId (required).

## Steps to Reproduce
1. Replay fixture kinesisanalyticsv2-application-maintenance-and-config-deletes-rejected against the emulator.
2. At step task#5 the fixture calls DescribeApplicationOperation with an existing ApplicationName and an OperationId that does not name any operation of that application.
3. Observe the HTTP 400 response body: $.Message reads "Application operation '<OperationId>' does not exist for application <ApplicationName>." instead of AWS's "Application operation '<OperationId>' does not exist for app '<ApplicationName>' under account <accountId>".
