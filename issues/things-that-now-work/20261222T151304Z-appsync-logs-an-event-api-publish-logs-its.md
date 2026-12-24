Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__logs.event-api-logging-role-granting-only-its-log-group-logs-publish
Issue-Key: appsync__logs.event-api-logging-role-granting-only-its-log-group-logs-publish|run#41|AssertionError|assert (handler.get("logType"), handler.get("channel"), handler.get("errors")) == (
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 2be6886feb14418e9f3600a0ebb79d42fda1b489

# appsync__logs: an Event API publish logs its Handler Summary with logType 'HandlerSummary' instead of the handler's name 'OnPublishHandler'

> _Note: this issue was identified against the code base at commit `2be6886feb14418e9f3600a0ebb79d42fda1b489`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApi

## Description
THIS BUNDLE CONTAINS 1 CAUSE. It must be closed before submitting. The failing check below is not marked ALREADY FILED and is not OWNED by any open issue.

Cause 1 of 1: the `Handler Summary: ` line an Event API publish writes to CloudWatch Logs carries `logType` "HandlerSummary" — a restatement of the line's own label — where AWS names the handler that ran, "OnPublishHandler".
Failing check ids: appsync__logs.event-api-logging-role-granting-only-its-log-group-logs-publish.

AWS: recorded behavior only — Event API request logging is a data-plane log payload and is not described by the appsync Smithy model (the model carries CreateApi/UpdateApi/GetApi with EventConfig.logConfig {logLevel, cloudWatchLogsRoleArn}, but nothing about the log lines themselves). The documented contract is the Event API monitoring reference (https://docs.aws.amazon.com/appsync/latest/eventapi/event-api-monitoring.html): with logLevel ALL and a logging role granting writes to /aws/appsync/apis/{apiId}, each publish writes lines to that group prefixed by the publish response's x-amzn-RequestId, among them a `Handler Summary: ` line whose JSON body names the handler that processed the request. The fixed part of that body is the key `logType` and the value naming the handler for the operation that ran — `OnPublishHandler` for a publish (the subscribe path names its own handler) — together with `channel` and `errors`; the variable parts are the channel path taken from the request and the error list taken from the handler's outcome (empty on success).
Emulator: the Handler Summary line is emitted with logType "HandlerSummary". Replay output: `AssertionError: Handler Summary was logType 'HandlerSummary' on channel 'the published one' with errors []` — the channel matched the published channel and errors was the expected empty list, so logType is the only member that diverges. Everything before that point is correct: the publish answers HTTP 200 with failed [] and one successful event and an x-amzn-RequestId header, exactly one group /aws/appsync/apis/{apiId} is created under the API's prefix, every logged line begins with that request id, a `Begin Execution - Operation: Publish - Channel <channel>` line is present, and the `Request Summary: ` line reports statusCode 200, the apiId, the request id, inEvents 1 and outEvents 1.
Why: logType is the field a consumer filters and routes on — a CloudWatch Logs Insights query, a metric filter or a subscription filter selecting `{ $.logType = "OnPublishHandler" }` to count or alarm on publish-handler executions and errors matches nothing against the emulator, while the same query works against AWS. Worse, the emulator collapses the publish and subscribe handler executions into one indistinguishable value, so a dashboard cannot tell which handler ran or attribute an error to it: the one field that identifies the handler now identifies only the line's own kind, which the label already gave.
Fix: the Event API request-logging component in the appsync service crate — the emitter that formats the `Handler Summary: ` line for a publish (and for a subscribe) must set logType to the name of the handler that executed, `OnPublishHandler` for the publish path, rather than restating the summary's own label. The channel and errors members, the request-id prefix on every line, the Begin Execution line and the Request Summary fields the same check asserts must be preserved.
Traces: the failing check id above, as an example.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 923/958 passed (96.3%); 35 mismatched, 0 errored, 0 skipped, bootstrap_signal false. The `### appsync__logs` heading answers 2/3 checks, so this is a fidelity defect, not a service that is down. The grounding check carries verdict 'mismatch' and is neither ALREADY FILED nor OWNED.

check appsync__logs.event-api-logging-role-granting-only-its-log-group-logs-publish
  Setup: an IAM role trusted by appsync.amazonaws.com; CreateApi with an eventConfig whose authProviders/connectionAuthModes/defaultPublishAuthModes/defaultSubscribeAuthModes are all API_KEY; PutRolePolicy granting logs:CreateLogGroup, logs:CreateLogStream and logs:PutLogEvents on arn:<partition>:logs:<region>:<account>:log-group:/aws/appsync/apis/<apiId> and its :* children, and nothing else; CreateChannelNamespace 'orders'; CreateApiKey; UpdateApi adding logConfig {logLevel 'ALL', cloudWatchLogsRoleArn <role>}.
  These legs PASS and must keep passing: UpdateApi stores and GetApi returns that logConfig; the HTTP POST of one event to /event answers 200 with failed [] and one successful entry and an x-amzn-RequestId header; FilterLogEvents on /aws/appsync/apis/<apiId> for that request id returns lines that ALL begin with '<requestId> '; one line reads 'Begin Execution - Operation: Publish - Channel <channel>'; exactly one 'Request Summary: ' line is present and its statusCode/apiId/requestId/inEvents/outEvents are 200/<apiId>/<requestId>/1/1.
  expected the single 'Handler Summary: ' line's (logType, channel, errors): ('OnPublishHandler', <the published channel>, [])
  actual   ('HandlerSummary', <the published channel>, [])
  AssertionError (check line 229): Handler Summary was logType 'HandlerSummary' on channel 'the published one' with errors []
  Not reached, so not claimed either way: the assertions that DescribeLogGroups under the API's prefix lists exactly that one group and that every stream holding the publish's lines is listed by DescribeLogStreams.

Model: services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/smithy-model/com-amazonaws-appsync-awsdeepdishcontrolplaneservice.json carries the control-plane EventConfig.logConfig members (logLevel, cloudWatchLogsRoleArn) that this check already reads back correctly, and nothing describing the log lines, so the requirement is the recorded log payload plus the Event API monitoring reference.

Generated API ids, role names, channel names, event markers, request ids, log stream names and the region/account segments of the group ARN in any line above are this run's values filling a template; they are not part of any requirement. The request-id value is per-run; the requirement is only that the Handler Summary's logType names the handler.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1). The check is listed under the `### appsync__logs` heading.

1. CreateRole with a trust policy allowing sts:AssumeRole to Service appsync.amazonaws.com.
2. CreateApi(name=<n>, eventConfig={authProviders:[{authType:'API_KEY'}], connectionAuthModes:[{authType:'API_KEY'}], defaultPublishAuthModes:[{authType:'API_KEY'}], defaultSubscribeAuthModes:[{authType:'API_KEY'}]}); note apiId and the group name /aws/appsync/apis/<apiId>.
3. PutRolePolicy on that role allowing logs:CreateLogGroup, logs:CreateLogStream, logs:PutLogEvents on the group ARN for exactly that group and its ':*' children.
4. CreateChannelNamespace(apiId, name='orders'); CreateApiKey(apiId).
5. UpdateApi(apiId, name=<n>, eventConfig=<same> + logConfig {logLevel:'ALL', cloudWatchLogsRoleArn:<role arn>}); assert UpdateApi and GetApi both return that logConfig (already correct).
6. POST {"channel": "/orders/<ch>", "events": ["{\"marker\":\"<m>\"}"]} to <api.dns.HTTP>/event with headers content-type: application/json and x-api-key: <key>. Assert HTTP 200, failed [], one successful entry, and capture the x-amzn-RequestId response header (already correct).
7. FilterLogEvents(logGroupName='/aws/appsync/apis/<apiId>', filterPattern='"<requestId>"') until a line containing ' Request Summary: ' appears. Assert every returned message begins with '<requestId> ' and that one line reads 'Begin Execution - Operation: Publish - Channel /orders/<ch>' (already correct).
8. Assert exactly one line starts with 'Request Summary: ' and its JSON has statusCode 200, apiId <apiId>, requestId <requestId>, inEvents 1, outEvents 1 (already correct).
9. Assert exactly one line starts with 'Handler Summary: ' and its JSON has logType 'OnPublishHandler', channel '/orders/<ch>' and errors []. The emulator reports logType 'HandlerSummary'; channel and errors are already correct.
10. Assert DescribeLogGroups(logGroupNamePrefix='/aws/appsync/apis/<apiId>') lists exactly that one group, and that every logStreamName holding the publish's lines is among those DescribeLogStreams lists for the group.
11. Regression guard: the subscribe path's Handler Summary must name its own handler, not be given the publish handler's name.
12. Or replay the check id in trace_ids.
