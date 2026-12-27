Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__sesv2.account-wide-send-metric-counts-sends-without-an-event-destination cloudwatch__sesv2.event-destination-default-dimension-value-outside-charset-rejected cloudwatch__sesv2.send-bulk-email-entry-tag-value-with-exclamation-mark-rejected
Issue-Key: cloudwatch__sesv2.account-wide-send-metric-counts-sends-without-an-event-destination|run#20|AssertionError|assert account is not None and account - baseline >= 1, (
Issue-Key: cloudwatch__sesv2.event-destination-default-dimension-value-outside-charset-rejected|_refusal#14|AssertionError|raise AssertionError(f"the request was accepted, answering {answer!r}")
Issue-Key: sesv2|SendBulkEmail|BadRequestException
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# cloudwatch__sesv2: the account-wide AWS/SES Send metric is never published, an illegal CloudWatch default dimension value is accepted, and SendBulkEmail fails the whole call instead of one entry

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendBulkEmail

## Description
Three net-new root causes in SES v2's CloudWatch event-publishing path. None is marked ALREADY FILED or OWNED by the replay.

Cause 1 of 3: the dimensionless account-wide AWS/SES Send metric is never published.
AWS: the AWS/SES Send metric with NO dimensions counts EVERY send in the account, including a message sent with no ConfigurationSetName — the account-wide sum rises by at least one per send, while the per-configuration-set series (dimension ses:configuration-set=<name>) stays absent until a message is actually routed through that set. (Documented at event-publishing-retrieving-cloudwatch.)
Emulator: after a SendEmail with no configuration set, the account-wide Send sum stays unreadable — GetMetricData returns no value at all (None) against a baseline of 0.0 — so the metric is never published.
Why: account-level sending dashboards and alarms (the standard way to watch an account's send rate and reputation) have no data, and a client cannot tell 'no sends' from 'metric missing'.
Fix: the SES send path's CloudWatch publication — emit the dimensionless AWS/SES Send datapoint for every accepted send, independent of any configuration set or event destination.
Traces: cloudwatch__sesv2.account-wide-send-metric-counts-sends-without-an-event-destination.

Cause 2 of 3: UpdateConfigurationSetEventDestination accepts a DefaultDimensionValue outside the allowed charset.
AWS: a CloudWatch destination's DefaultDimensionValue may hold only alphanumeric ASCII characters plus '_', '@', '.' and '-'; a value containing anything else (here an exclamation mark) is refused with code BadRequestException and message "Invalid default value <<value>> for dimension <<dimension name>>: only alphanumeric ASCII characters, \"_\", \"@\", \".\", and \"-\" are allowed." — fixed text with the offending value and the dimension name copied from the request — and the destination keeps its previous default. The legal neighbour (the same value with '@' and '.') is accepted. (Documented at event-publishing-add-event-destination-cloudwatch.)
Emulator: the update answers HTTP 200 and stores the illegal default.
Why: an illegal dimension value is accepted here and then breaks when the same code runs against AWS; worse, CloudWatch would publish under a dimension value AWS never allows, so the metric estate diverges.
Fix: UpdateConfigurationSetEventDestination's (and CreateConfigurationSetEventDestination's) CloudWatchDestination.DimensionConfigurations validation — enforce the DefaultDimensionValue charset with the modeled message.
Traces: cloudwatch__sesv2.event-destination-default-dimension-value-outside-charset-rejected.

Cause 3 of 3: SendBulkEmail fails the entire request for one bad entry instead of reporting that entry.
AWS: SendBulkEmail reports per-entry outcomes: the entry whose ReplacementTags value holds an illegal character comes back in BulkEmailEntryResults with Status 'INVALID_PARAMETER', Error "Invalid tag value <<value>>: only alphanumeric ASCII characters, '_',  '-' , '.', '@' are allowed." (fixed text with the tag value from the entry) and no MessageId, while the sibling entry with a legal value comes back Status 'SUCCESS' with a MessageId and is counted once under its own tag value. Smithy: BulkEmailEntryResult {Status: BulkEmailStatus (which includes INVALID_PARAMETER), Error, MessageId}.
Emulator: the whole SendBulkEmail call is refused with BadRequestException "Invalid tag value <<value>>: only alphanumeric ASCII characters, '_',  '-' , '.', '@' are allowed.", so no BulkEmailEntryResults are returned and the legal entry is never sent.
Why: the batch is all-or-nothing — one bad recipient entry drops every good one, which is exactly what the per-entry result shape exists to prevent; a client that inspects BulkEmailEntryResults gets an exception instead.
Fix: SendBulkEmail's per-entry validation — validate each BulkEmailEntry's ReplacementTags independently and report the failure in that entry's BulkEmailEntryResult rather than raising for the request.
Traces: cloudwatch__sesv2.send-bulk-email-entry-tag-value-with-exclamation-mark-rejected.

## Evidence
Cause 1: expected the dimensionless AWS/SES Send sum to rise by at least 1 from the 0.0 baseline after a SendEmail with no ConfigurationSetName; actual the sum read None — 'the account-wide Send rose from 0.0 to None after a message sent with no configuration set, not by at least one'.
Cause 2: expected ('BadRequestException', 'Invalid default value <<run-id>!probe> for dimension <<dimension>>: only alphanumeric ASCII characters, "_", "@", ".", and "-" are allowed.'); actual HTTP 200 ({'ResponseMetadata': {'HTTPStatusCode': 200, ... 'content-length': '2'}}).
Cause 3: expected BulkEmailEntryResults [[Status INVALID_PARAMETER, Error "Invalid tag value <...!probe>: only alphanumeric ASCII characters, '_',  '-' , '.', '@' are allowed.", no MessageId], [Status SUCCESS with a MessageId]]; actual the call raised botocore.errorfactory.BadRequestException — (BadRequestException) "Invalid tag value <sim2real-xsvc-<id>!probe>: only alphanumeric ASCII characters, '_',  '-' , '.', '@' are allowed." for the whole SendBulkEmail.
Smithy reference (services/service-com-amazonaws-sesv2-simpleemailservice-v2): BulkEmailEntryResult {Status -> BulkEmailStatus [SUCCESS, MESSAGE_REJECTED, ..., INVALID_PARAMETER, TRANSIENT_FAILURE, FAILED], Error -> ErrorMessage, MessageId -> OutboundMessageId}.

## Steps to Reproduce
1. Replay cloudwatch__sesv2.account-wide-send-metric-counts-sends-without-an-event-destination: verify a domain, create a configuration set with a CloudWatch event destination, then SendEmail with NO ConfigurationSetName and poll GetMetricData for AWS/SES Send with no dimensions — it never returns a value.
2. Replay cloudwatch__sesv2.event-destination-default-dimension-value-outside-charset-rejected: CreateConfigurationSetEventDestination with a legal DefaultDimensionValue, then UpdateConfigurationSetEventDestination with a value containing '!' — the emulator answers 200 instead of BadRequestException, and the stored default changes.
3. Replay cloudwatch__sesv2.send-bulk-email-entry-tag-value-with-exclamation-mark-rejected: SendBulkEmail with two BulkEmailEntries, the first carrying a ReplacementTags value containing '!' and the second a legal '.'/'@' value — the emulator raises BadRequestException for the whole call instead of returning two BulkEmailEntryResults.
