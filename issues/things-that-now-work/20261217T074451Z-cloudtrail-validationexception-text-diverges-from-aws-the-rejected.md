Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-get-channel-identifier-length-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-get-channel-identifier-length-bounds cloudtrail-deregister-delegated-admin-account-id-digits-only cloudtrail-list-channels-next-token-length-bounds cloudtrail-list-channels-page-size-and-token-length-bounds cloudtrail-list-insights-metric-data-source-and-name-length-edges list-insights-metric-data-error-code-length-bound cloudtrail-put-event-configuration-context-key-equals-count-on-trail cloudtrail-put-event-configuration-list-length-bounds cloudtrail-put-event-configuration-max-event-size-enum-refusal put-event-configuration-aggregation-templates-count-bounds cloudtrail-put-resource-policy-length-edges cloudtrail-put-resource-policy-resource-arn-length-bounds list-insights-data-dimension-value-length-bound
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|GetChannel|4xx->4xx|$.message
Issue-Key: cloudtrail|DeregisterOrganizationDelegatedAdmin|4xx->4xx|$.message
Issue-Key: cloudtrail|ListChannels|4xx->4xx|$.message
Issue-Key: cloudtrail|ListInsightsMetricData|4xx->4xx|$.message
Issue-Key: cloudtrail|PutEventConfiguration|4xx->4xx|$.message
Issue-Key: cloudtrail|PutResourcePolicy|4xx->4xx|$.message
Issue-Key: cloudtrail|ListInsightsData|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 9d0ba5c251f503c7ed4cd97900a03cbce9ba20e2

# CloudTrail ValidationException text diverges from AWS: the rejected value is interpolated, pattern anchors are kept, and map-value constraints are not bundled

> _Note: this issue was identified against the code base at commit `9d0ba5c251f503c7ed4cd97900a03cbce9ba20e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetChannel

## Description
Seven net-new root causes, all in how CloudTrail renders the standard AWS constraint-violation body. The status (400) and the error type (ValidationException) are right on every one of them; only the `message` text diverges, and it diverges in three repeating ways: the emulator interpolates the rejected value into the slot AWS leaves empty, it prints a modelled @pattern with its ^...$ anchors instead of the anchor-stripped form AWS emits, and it reports a map-value violation against the concrete map entry with a single constraint instead of against the map member with its member constraints bundled. Each cause must be closed before submitting.

The AWS rendering for these members is: "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: <constraint>". The fixed text is "1 validation error detected: Value at '", "' failed to satisfy constraint: " and the constraint sentence itself ("Member must have length greater than or equal to <min>" / "Member must have length less than or equal to <max>" / "Member must satisfy regular expression pattern: <pattern>"); the variable parts are the member path and the bound/pattern, both taken from the model, and the leading count ("1 validation error detected") which is the number of failing members in the request. The rejected value is NOT part of the template for these members.

Cause 1 of 7: GetChannel echoes the rejected channel identifier.
AWS: Smithy: GetChannel.Channel targets ChannelArn, @length min 3 max 256, @pattern ^[a-zA-Z0-9._/\-:]+$; the modelled refusal is ValidationException / HTTP 400 with "1 validation error detected: Value at 'channel' failed to satisfy constraint: Member must have length greater than or equal to 3".
Emulator: same status and type, but the message inserts the value: "1 validation error detected: Value 'yy' at 'channel' failed to satisfy constraint: Member must have length greater than or equal to 3".
Why: a client that matches or surfaces the documented validation text sees a message AWS never sends, and the request's own data is leaked back into an error surface AWS keeps value-free for this member.
Fix: the GetChannel input-validation ValidationException message renderer (the shared constraint-violation formatter).
Traces: cloudtrail-get-channel-identifier-length-bounds#task#1 and #task#4.

Cause 2 of 7: DeregisterOrganizationDelegatedAdmin prints the @pattern with its anchors.
AWS: the delegatedAdminAccountId pattern violation is reported as "1 validation error detected: Value at 'delegatedAdminAccountId' failed to satisfy constraint: Member must satisfy regular expression pattern: \\d+" — AWS renders the modelled pattern with the leading ^ and trailing $ stripped.
Emulator: the same message but with the raw modelled pattern, "... Member must satisfy regular expression pattern: ^\\d+$".
Why: the pattern is the actionable part of the message; a client (or a human) comparing it against the documented pattern mismatches on every anchored member in the service. This is the same anchor defect already filed for cloudtrail-data PutAuditEvents (20261028T004339Z-cloudtrail-data-putauditevents-validationexception-renders-the-modelled-pattern.md), which does not cover this service.
Fix: the constraint-violation formatter's pattern rendering — strip ^ and $ before interpolating.
Traces: cloudtrail-deregister-delegated-admin-account-id-digits-only#task#1 and #task#2.

Cause 3 of 7: ListChannels echoes the rejected NextToken.
AWS: Smithy: ListChannels.NextToken targets PaginationToken, @length min 4 max 1000; the refusal message is "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 4".
Emulator: "1 validation error detected: Value 'tk3' at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 4".
Why: same as cause 1, and here the echoed value is a pagination token.
Fix: the ListChannels input validation / shared constraint-violation formatter.
Traces: cloudtrail-list-channels-next-token-length-bounds#task#1 and #task#4, cloudtrail-list-channels-page-size-and-token-length-bounds#task#4.

Cause 4 of 7: ListInsightsMetricData echoes (and truncates) the rejected eventSource.
AWS: Smithy: ListInsightsMetricData.EventSource targets EventSource, @length min 0 max 256; the refusal is "1 validation error detected: Value at 'eventSource' failed to satisfy constraint: Member must have length less than or equal to 256".
Emulator: it interpolates the whole over-long value and then abbreviates it with its own "... [<n> bytes]" suffix — "1 validation error detected: Value 'qqq...amazonaws.co... [257 bytes]' at 'eventSource' failed to satisfy constraint: Member must have length less than or equal to 256". The "[<n> bytes]" notation is an emulator invention; AWS has no such form.
Why: the message is neither AWS's text nor a stable one, since its length depends on the request.
Fix: the constraint-violation formatter — drop the value echo entirely rather than echoing-and-truncating.
Traces: cloudtrail-list-insights-metric-data-source-and-name-length-edges#task#1 and #task#5, list-insights-metric-data-error-code-length-bound#task#2.

Cause 5 of 7: PutEventConfiguration injects an item count for a list-length violation.
AWS: Smithy: ContextKeySelector.Equals is a list with @length max 50; the refusal is "1 validation error detected: Value at 'contextKeySelectors.1.member.equals' failed to satisfy constraint: Member must have length less than or equal to 50" — for a list-length failure AWS leaves the value slot empty.
Emulator: "1 validation error detected: Value '51 items' at 'contextKeySelectors.1.member.equals' failed to satisfy constraint: Member must have length less than or equal to 50" — it synthesises "'<n> items'" into that slot.
Why: any client asserting on the standard rendering mismatches. The same "'<n> items'" defect is filed for AggregationConfigurations from the behavioral corpus (20261216T202136Z-cloudtrail-refusal-messages-diverge-from-aws-on-six.md, cause 6); that issue does not carry this fixture's replay key and does not cover the contextKeySelectors / tagsList paths.
Fix: the constraint-violation formatter's list-length branch.
Traces: cloudtrail-put-event-configuration-context-key-equals-count-on-trail#task#4 and #task#6, cloudtrail-put-event-configuration-list-length-bounds#task#2 and #task#4, cloudtrail-put-event-configuration-max-event-size-enum-refusal#task#2, put-event-configuration-aggregation-templates-count-bounds#task#5 and #task#10.

Cause 6 of 7: PutResourcePolicy echoes the rejected resourceArn.
AWS: Smithy: PutResourcePolicy.ResourceArn targets ResourceArn, @length min 3 max 256; the refusal is "1 validation error detected: Value at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 256".
Emulator: the message interpolates the over-long ARN and abbreviates it with the same invented "... [257 bytes]" suffix.
Why: same as causes 1 and 4.
Fix: the PutResourcePolicy input validation / shared constraint-violation formatter.
Traces: cloudtrail-put-resource-policy-length-edges#task#1, cloudtrail-put-resource-policy-resource-arn-length-bounds#task#1 and #task#4.

Cause 7 of 7: ListInsightsData reports a map-value violation on the entry instead of the map member, and does not bundle the map value's constraints.
AWS: when a value of the `dimensions` map violates its value shape's constraints, the violation is reported against the map member with every constraint of the value shape bundled in brackets: "1 validation error detected: Value at 'dimensions' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 2000, Member must have length greater than or equal to 1]". The fixed text is "Map value must satisfy constraint: [" plus the comma-joined constraint sentences; the member path is 'dimensions', and the bounds come from the model.
Emulator: it reports the concrete entry and only the one constraint that failed, with the value echoed: "1 validation error detected: Value 'PutObjectzzz... [2001 bytes]' at 'dimensions.EventName' failed to satisfy constraint: Member must have length less than or equal to 2000".
Why: the member path AWS reports for a map-value failure is the map, not the key; a client keying off the path cannot locate the violation the way it does against AWS, and the bundled constraint list is missing.
Fix: the constraint-violation formatter's map-value branch in the ListInsightsData input validation.
Traces: list-insights-data-dimension-value-length-bound#task#5 and #task#6.

## Evidence
All seven are 400->400 ValidationException mismatches on $.message only.
Cause 1 (cloudtrail-get-channel-identifier-length-bounds#task#1) — expected "1 validation error detected: Value at 'channel' failed to satisfy constraint: Member must have length greater than or equal to 3"; actual "1 validation error detected: Value 'yy' at 'channel' failed to satisfy constraint: Member must have length greater than or equal to 3".
Cause 2 (cloudtrail-deregister-delegated-admin-account-id-digits-only#task#1) — expected "... Member must satisfy regular expression pattern: \\d+"; actual "... Member must satisfy regular expression pattern: ^\\d+$".
Cause 3 (cloudtrail-list-channels-next-token-length-bounds#task#1) — expected "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 4"; actual "... Value 'tk3' at 'nextToken' ...".
Cause 4 (cloudtrail-list-insights-metric-data-source-and-name-length-edges#task#1) — expected "1 validation error detected: Value at 'eventSource' failed to satisfy constraint: Member must have length less than or equal to 256"; actual the same with "Value 'qqq....amazonaws.co... [257 bytes]' at 'eventSource'".
Cause 5 (cloudtrail-put-event-configuration-context-key-equals-count-on-trail#task#4) — expected "1 validation error detected: Value at 'contextKeySelectors.1.member.equals' failed to satisfy constraint: Member must have length less than or equal to 50"; actual "... Value '51 items' at 'contextKeySelectors.1.member.equals' ...".
Cause 6 (cloudtrail-put-resource-policy-length-edges#task#1) — expected "1 validation error detected: Value at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 256"; actual "... Value 'sim2real-probe-ct-arn-aaaa... [257 bytes]' at 'resourceArn' ...".
Cause 7 (list-insights-data-dimension-value-length-bound#task#5) — expected "1 validation error detected: Value at 'dimensions' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 2000, Member must have length greater than or equal to 1]"; actual "1 validation error detected: Value 'PutObjectzzz... [2001 bytes]' at 'dimensions.EventName' failed to satisfy constraint: Member must have length less than or equal to 2000".

## Steps to Reproduce
Replay the simparity-wire-aws-v1 fixtures against the emulator and compare the ValidationException `message` field.
Cause 1: GetChannel(Channel="yy").
Cause 2: DeregisterOrganizationDelegatedAdmin(DelegatedAdminAccountId=<non-digits>).
Cause 3: ListChannels(NextToken="tk3").
Cause 4: ListInsightsMetricData with an EventSource of 257 characters.
Cause 5: PutEventConfiguration with a ContextKeySelectors entry whose Equals list has 51 members.
Cause 6: PutResourcePolicy with a ResourceArn of 257 characters.
Cause 7: ListInsightsData with a `dimensions` entry whose value is 2001 characters.
