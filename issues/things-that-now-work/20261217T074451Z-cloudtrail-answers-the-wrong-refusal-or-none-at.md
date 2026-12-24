Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-list-channels-next-token-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-list-channels-next-token-length-bounds cloudtrail-list-channels-next-token-line-break-grammar cloudtrail-list-channels-next-token-line-break-refusal cloudtrail-list-channels-page-size-and-token-length-bounds add-tags-tags-list-entry-count-bounds cloudtrail-get-insight-selectors-event-data-store-length-bound cloudtrail-get-insight-selectors-event-data-store-length-edge cloudtrail-get-insight-selectors-event-data-store-pattern-edge cloudtrail-insights-metric-data-period-granularity cloudtrail-insights-metric-data-period-retention-cutoffs cloudtrail-list-insights-metric-data-source-and-name-length-edges cloudtrail-lookup-events-attribute-value-length-not-enforced get-channel-identifier-underscore-outside-pattern
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|ListChannels|4xx->4xx|$.Message
Issue-Key: cloudtrail|AddTags|4xx->2xx|$
Issue-Key: cloudtrail|AddTags|4xx->2xx|status
Issue-Key: cloudtrail|ListInsightsMetricData|4xx->4xx|$.Message
Issue-Key: cloudtrail|ListInsightsMetricData|4xx->2xx|$.Message
Issue-Key: cloudtrail|ListInsightsMetricData|4xx->2xx|$.__type
Issue-Key: cloudtrail|ListInsightsMetricData|4xx->2xx|status
Issue-Key: cloudtrail|ListChannels|4xx->4xx|$.__type
Issue-Key: cloudtrail|LookupEvents|2xx->4xx|$.Events
Issue-Key: cloudtrail|LookupEvents|2xx->4xx|status
Issue-Key: cloudtrail|GetChannel|4xx->4xx|$.Message
Issue-Key: cloudtrail|GetChannel|4xx->4xx|$.__type
Issue-Related: 20261217T074451Z-cloudtrail-answers-a-modelled-constraint-validationexception-where-aws.md
Issue-Related: 20261217T074451Z-cloudtrail-validationexception-text-diverges-from-aws-the-rejected.md
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 9d0ba5c251f503c7ed4cd97900a03cbce9ba20e2

# CloudTrail answers the wrong refusal, or none at all, across eight request-validation paths

> _Note: this issue was identified against the code base at commit `9d0ba5c251f503c7ed4cd97900a03cbce9ba20e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChannels

## Description
Eight net-new root causes in which CloudTrail's refusal decision itself diverges: two requests AWS refuses are accepted with 200, one request AWS accepts is refused with 400, two carry the wrong error type, and three carry invented refusal text. Each cause must be closed before submitting. The open behavioral issue 20261216T202136Z-cloudtrail-accepts-seven-classes-of-request-aws-refuses.md and 20261216T202136Z-cloudtrail-refusal-messages-diverge-from-aws-on-six.md describe neighbouring faults on other checks; neither carries these fixtures' replay keys and neither covers these paths.

Cause 1 of 8: ListChannels' invalid-pagination-token refusal uses invented text.
AWS: Smithy: ListChannels models InvalidNextTokenException (client, HTTP 400). A NextToken the service did not issue is refused with InvalidNextTokenException / 400 and the fixed message "The NextToken is not valid." — wholly fixed text, with no token value and no operation name in it.
Emulator: the same type and status with "Invalid NextToken '<token>': it was not issued by ListChannels" — invented wording that additionally echoes the caller's token and names the operation.
Why: clients that surface or match the documented text diverge, and an opaque token is reflected into an error body AWS keeps free of it.
Fix: the ListChannels pagination-token validation's message.
Traces: cloudtrail-list-channels-next-token-length-bounds#task#2 and #task#3, cloudtrail-list-channels-next-token-line-break-grammar#task#2, cloudtrail-list-channels-next-token-line-break-refusal#task#1, cloudtrail-list-channels-page-size-and-token-length-bounds#task#3.

Cause 2 of 8: ListChannels classifies a NextToken containing a line break as a token mismatch rather than a @pattern violation.
AWS: Smithy: ListChannels.NextToken targets PaginationToken with @pattern ".*" — a value containing a newline does not match ("." excludes the line terminator), so the request is refused at modelled validation with ValidationException / 400 and "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: .*" (the anchor-stripped pattern is the only variable part besides the member path). Modelled validation precedes the service's token lookup.
Emulator: InvalidNextTokenException / 400 with "Invalid NextToken 'zq7\nmw4p': it was not issued by ListChannels" — it skips the pattern check and reaches the token store.
Why: the rejection order is inverted; a client branching on ValidationException vs InvalidNextTokenException takes the wrong branch, and a malformed token is reported as merely stale.
Fix: ListChannels' input validation — apply the NextToken @pattern constraint before the token-store lookup.
Traces: cloudtrail-list-channels-next-token-line-break-grammar#task#1, cloudtrail-list-channels-next-token-line-break-refusal#task#2.

Cause 3 of 8: AddTags accepts an empty TagsList that AWS refuses.
AWS: Smithy: AddTags.TagsList is required with @length min 0, so an empty list passes modelled validation; AddTags then refuses it semantically with InvalidTagParameterException (client, HTTP 400) and the fixed message "Please provide at least one tag."
Emulator: HTTP 200 with an empty body — the request is accepted and no refusal is produced at all.
Why: a caller that sends no tags gets a success it did not earn, so a tag-management flow silently no-ops instead of failing.
Fix: AddTags' handler — refuse an empty TagsList with the modelled InvalidTagParameterException.
Traces: add-tags-tags-list-entry-count-bounds#task#4.

Cause 4 of 8: GetInsightSelectors' event-data-store-not-found message is invented.
AWS: a syntactically valid EventDataStore ARN that names nothing is refused with "The event data store <arn> was not found." — fixed text "The event data store " + " was not found." around the ARN from the request.
Emulator: same status and type, message "EventDataStore <arn> does not name an event data store." — invented wording.
Why: message-matching clients and user-facing surfaces diverge; the message is also inconsistent with the identical not-found wording AWS uses on sibling operations.
Fix: GetInsightSelectors' event-data-store resolution message.
Traces: cloudtrail-get-insight-selectors-event-data-store-length-bound#task#5, cloudtrail-get-insight-selectors-event-data-store-length-edge#task#3, cloudtrail-get-insight-selectors-event-data-store-pattern-edge#task#3 and #task#4.

Cause 5 of 8: ListInsightsMetricData's non-granular-Period refusal is invented text that lists the allowed values.
AWS: Smithy: ListInsightsMetricData.Period targets InsightsMetricPeriod @range min 60 max 3600; a value inside the range but not a supported granularity is refused by the service (InvalidParameterException is modelled, client/HTTP 400) with "The Period <value> is not valid." — fixed text "The Period " + " is not valid." around the Period the caller sent.
Emulator: same status and type, message "Period must be one of 60, 300, 3600 seconds, not <value>." — invented wording that enumerates the granularities.
Why: clients matching the documented text diverge.
Fix: ListInsightsMetricData's Period validation message.
Traces: cloudtrail-insights-metric-data-period-granularity#task#1.

Cause 6 of 8: ListInsightsMetricData accepts a Period/StartTime combination outside the retention window for that granularity.
AWS: a Period is only available for a bounded look-back; a StartTime older than that window is refused with InvalidParameterException (Smithy: modelled on ListInsightsMetricData, client, HTTP 400) and the message "The Period <value> is not available for this time range. Please specify a later StartTime to use this Period." — fixed text apart from the Period value from the request.
Emulator: HTTP 200 with a metric-data body and no __type/Message at all — the retention cutoff is not modelled.
Why: a caller querying a fine granularity far back gets fabricated success instead of being told to widen the Period or move the StartTime; the per-granularity retention rule is not observable at all.
Fix: ListInsightsMetricData's handler — enforce the per-Period retention window against StartTime.
Traces: cloudtrail-insights-metric-data-period-retention-cutoffs#task#1 and #task#3, cloudtrail-list-insights-metric-data-source-and-name-length-edges#task#2 and #task#3.

Cause 7 of 8: LookupEvents refuses an over-length LookupAttributes value that AWS accepts.
AWS: this request is not refused — AWS returns HTTP 200 with an empty Events list, because the attribute-value length limit is not enforced on this path (recorded behavior only; the recorded response is 200 with "Events": []).
Emulator: HTTP 400 with no Events member.
Why: the refusal is spurious — a lookup that AWS answers (with no matches) fails outright, so a client's audit query errors instead of returning zero results.
Fix: LookupEvents' LookupAttributes validation — do not refuse on this value length; return an empty Events page.
Traces: cloudtrail-lookup-events-attribute-value-length-not-enforced#task#2.

Cause 8 of 8: GetChannel reports a malformed channel ARN as not-found instead of as invalid.
AWS: Smithy: GetChannel.Channel targets ChannelArn with @pattern ^[a-zA-Z0-9._/\-:]+$, and GetChannel models ChannelARNInvalidException (client, HTTP 400). A channel ARN whose identifier carries a character outside that set (e.g. '_') is refused with ChannelARNInvalidException and "The format of the channel ARN <arn> is not valid." — fixed text "The format of the channel ARN " + " is not valid." around the caller's Channel value.
Emulator: ChannelNotFoundException with "The channel <arn> was not found." — it treats a malformed ARN as a lookup miss.
Why: ChannelARNInvalidException and ChannelNotFoundException mean different things to a caller (fix your input vs create the channel); the emulator collapses them, and in AWS ChannelNotFoundException is a 404-classed error while this path must stay a 400 ARN-format refusal.
Fix: GetChannel's handler — validate the channel ARN's shape before resolving it in state.
Traces: get-channel-identifier-underscore-outside-pattern#task#1.

## Evidence
Cause 1 (cloudtrail-list-channels-next-token-length-bounds#task#2, 5 steps) — expected Message 'The NextToken is not valid.'; actual "Invalid NextToken 'tok4': it was not issued by ListChannels".
Cause 2 (cloudtrail-list-channels-next-token-line-break-grammar#task#1, 2 steps) — expected __type 'ValidationException' and "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: .*"; actual __type 'InvalidNextTokenException' and "Invalid NextToken 'zq7\\nmw4p': it was not issued by ListChannels".
Cause 3 (add-tags-tags-list-entry-count-bounds#task#4) — expected status 400 with {'__type':'InvalidTagParameterException','Message':'Please provide at least one tag.'}; actual status 200 with an empty body {}.
Cause 4 (cloudtrail-get-insight-selectors-event-data-store-length-bound#task#5, 4 steps) — expected 'The event data store <arn> was not found.'; actual 'EventDataStore <arn> does not name an event data store.'
Cause 5 (cloudtrail-insights-metric-data-period-granularity#task#1) — expected 'The Period 120 is not valid.'; actual 'Period must be one of 60, 300, 3600 seconds, not 120.'
Cause 6 (cloudtrail-insights-metric-data-period-retention-cutoffs#task#1, 4 steps) — expected status 400 with __type 'InvalidParameterException' and 'The Period 60 is not available for this time range. Please specify a later StartTime to use this Period.'; actual status 200 with __type and Message absent.
Cause 7 (cloudtrail-lookup-events-attribute-value-length-not-enforced#task#2) — expected status 200 with Events []; actual status 400 with Events absent.
Cause 8 (get-channel-identifier-underscore-outside-pattern#task#1) — expected ('ChannelARNInvalidException','The format of the channel ARN <arn> is not valid.'); actual ('ChannelNotFoundException','The channel <arn> was not found.').

## Steps to Reproduce
Replay the simparity-wire-aws-v1 fixtures against the emulator.
Cause 1: ListChannels(NextToken="tok4") — a token the service never issued.
Cause 2: ListChannels with a NextToken containing a newline (e.g. "zq7\nmw4p").
Cause 3: AddTags(ResourceId=<existing trail ARN>, TagsList=[]).
Cause 4: GetInsightSelectors with a well-formed event-data-store ARN that names nothing.
Cause 5: ListInsightsMetricData(..., Period=120).
Cause 6: ListInsightsMetricData(..., Period=60, StartTime older than the 60-second retention window).
Cause 7: LookupEvents with a LookupAttributes AttributeValue longer than the attribute-value limit.
Cause 8: GetChannel with a channel ARN whose identifier contains '_'.
