Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__events.athena-query-succeeded-event-is-written-to-the-rule-log-group
Issue-Key: athena__events.athena-query-succeeded-event-is-written-to-the-rule-log-group|phase#2|AssertionError|raise AssertionError(f"{tag} {exc}") from exc
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# athena__events: the Athena Query State Change event detail omits versionId, so an EventBridge target receives an incomplete detail payload

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
ONE cause, grounded in one athena__events check the replay report left unmarked (no ALREADY-FILED and no OWNED-by marker). Both services in the chain are bootstrapped and the chain works up to the last hop: the check's 'wire' and 'trigger' phases pass — the workgroup, the default-bus rule and the log-group resource policy are accepted, the query settles SUCCEEDED, and the matching event IS delivered to the log group as one record. Only the record's detail payload diverges.

Cause 1 of 1: the `detail` of the published "Athena Query State Change" event carries no `versionId` member.
Failing check ids for this cause: athena__events.athena-query-succeeded-event-is-written-to-the-rule-log-group
  AWS:      recorded behavior (the Smithy model describes the API, not the event payload); reference https://docs.aws.amazon.com/athena/latest/ug/athena-events.html. An Athena Query State Change event's detail carries, besides currentState / previousState / queryExecutionId / workgroupName / statementType, BOTH a `sequenceNumber` and a `versionId`, each a non-empty STRING (AWS renders them as decimal digits in a string, e.g. versionId "0" — the detail-schema version, a fixed per-event-schema value, not anything derived from the request or from the account; the digits of one recording are not themselves the requirement). The envelope members the check also asserts (source "aws.athena", detail-type "Athena Query State Change", version "0", account, region, id, time, resources []) all match today.
  Emulator: the detail is built by QueryStateChange::detail() in services/service-com-amazonaws-athena-amazonathena/src/state/query_events.rs (lines 136-167), which inserts currentState, previousState, queryExecutionId, workgroupName, statementType and sequenceNumber and nothing else — there is no versionId member anywhere in the struct or the builder. Replay: AssertionError: [phase 3/3 far_end] versionId was None (check _assert_last, the loop asserting each of ("sequenceNumber", "versionId") is a non-empty str). sequenceNumber is present and well-formed, so only versionId is missing.
  Why:      a consumer that reads detail.versionId — to version-gate its parsing of the detail payload, or simply to copy the whole documented detail into a downstream record — reads null for every Athena query event the emulator publishes, and a target or rule input-transformer that references $.detail.versionId resolves to nothing. Every Athena-sourced event in the emulator is affected, not just the SUCCEEDED one this check routes.
  Fix:      the event detail builder in the athena service crate — services/service-com-amazonaws-athena-amazonathena/src/state/query_events.rs: carry the detail-schema version on QueryStateChange and insert it as the string member "versionId" in detail(), for every published transition (SUCCEEDED, FAILED and CANCELLED alike), beside the existing "sequenceNumber".
  Traces:   athena__events.athena-query-succeeded-event-is-written-to-the-rule-log-group

## Evidence
Check: athena__events.athena-query-succeeded-event-is-written-to-the-rule-log-group (verdict: mismatch)
Chain: CreateWorkGroup(Name=<n>, Configuration={ResultConfiguration:{OutputLocation:"s3://<n>/results/"}, EnforceWorkGroupConfiguration:true, PublishCloudWatchMetricsEnabled:true}); logs:CreateLogGroup /aws/events/<n> with a group-scoped resource policy admitting events.amazonaws.com for the rule ARN; events:PutRule on the default bus with pattern {source:["aws.athena"], detail-type:["Athena Query State Change"], detail:{workgroupName:[<n>], currentState:["SUCCEEDED"]}} targeting the log group; then StartQueryExecution("SELECT 1", WorkGroup=<n>).
Expected (AWS): the log record's event.detail contains {currentState:"SUCCEEDED", previousState:"RUNNING", queryExecutionId:<id>, statementType:"DML", workgroupName:<n>} AND non-empty string members sequenceNumber and versionId.
Actual (emulator): the record is delivered and every other asserted member matches; detail.versionId is absent — replay failure: AssertionError: [phase 3/3 far_end] versionId was None. Phases: wire=PASS, trigger=PASS, far_end=MISMATCH.

## Steps to Reproduce
1. s3:CreateBucket <n>; athena:CreateWorkGroup(Name=<n>, Configuration={ResultConfiguration:{OutputLocation:"s3://<n>/results/"}, EnforceWorkGroupConfiguration:true, PublishCloudWatchMetricsEnabled:true}).
2. logs:CreateLogGroup(logGroupName="/aws/events/<n>"); logs:PutResourcePolicy scoped to that group allowing events.amazonaws.com logs:CreateLogStream/logs:PutLogEvents with Condition ArnEquals aws:SourceArn = the rule ARN.
3. events:PutRule(Name="<n>-rule", EventPattern={source:["aws.athena"], detail-type:["Athena Query State Change"], detail:{workgroupName:["<n>"], currentState:["SUCCEEDED"]}}); events:PutTargets with the log group ARN.
4. athena:StartQueryExecution(QueryString="SELECT 1", WorkGroup=<n>) and let it settle SUCCEEDED.
5. logs:FilterLogEvents on /aws/events/<n>, json-decode the record message and inspect event["detail"] — observe sequenceNumber present and versionId absent; AWS's detail carries versionId as a non-empty string.
