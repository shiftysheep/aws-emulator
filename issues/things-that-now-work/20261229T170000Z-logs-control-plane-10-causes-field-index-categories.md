Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.describe-field-indexes-returns-auto-category-only-when-requested logs.field-dropped-from-index-policy-reported-inactive logs.field-indexes-without-categories-list-default-custom-inactive-union logs.create-export-task-from-delivery-class-log-group-rejected logs.describe-export-tasks-unfiltered-lists-newest-task-first logs.delivery-destination-on-a-firehose-stream-reads-back-as-fh logs.role-arn-on-a-log-group-delivery-destination-rejected logs.xray-delivery-destination-with-an-output-format-rejected logs.describe-query-definitions-folder-prefix-slash-forms-rejected logs.start-live-tail-identifier-not-a-log-group-arn-rejected logs.start-live-tail-log-group-arn-outside-region-or-partition-rejected logs.log-group-class-filter-joins-infrequent-access-and-essentials logs.filter-log-events-next-token-keeps-the-direction-of-its-first-page
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.describe-field-indexes-returns-auto-category-only-when-requested|run#21|AssertionError|assert _DEFAULT_EXAMPLES <= {n for n, c in plain_cats.items() if c == "DEFAULT"}, (
Issue-Key: logs.field-dropped-from-index-policy-reported-inactive|_await#17|AssertionError|raise AssertionError(f"wanted {want!r}; DescribeFieldIndexes reported {seen!r}")
Issue-Key: logs.field-indexes-without-categories-list-default-custom-inactive-union|_wait_for#14|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: logs.create-export-task-from-delivery-class-log-group-rejected|run#14|AssertionError|raise AssertionError(f"DELIVERY-class export was accepted: {accepted!r}")
Issue-Key: logs.describe-export-tasks-unfiltered-lists-newest-task-first|_listing_order#23|AssertionError|assert created_at == sorted(created_at, reverse=True), (
Issue-Key: logs.delivery-destination-on-a-firehose-stream-reads-back-as-fh|run#37|AssertionError|assert refused == expected, f"re-putting the destination with {change!r} gave {refused!r}"
Issue-Key: logs.role-arn-on-a-log-group-delivery-destination-rejected|run#12|AssertionError|assert got == ("ValidationException", "roleArn is only supported for XRAY delivery destinations."), (
Issue-Key: logs.xray-delivery-destination-with-an-output-format-rejected|_refused#14|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {answer!r}")
Issue-Key: logs.describe-query-definitions-folder-prefix-slash-forms-rejected|_refused#12|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: logs.start-live-tail-identifier-not-a-log-group-arn-rejected|_refusal#15|AssertionError|raise AssertionError("StartLiveTail opened a session for an identifier it should refuse")
Issue-Key: logs.start-live-tail-log-group-arn-outside-region-or-partition-rejected|_refused#16|AssertionError|raise AssertionError("StartLiveTail opened a session for a log group ARN outside the endpoint")
Issue-Key: logs.log-group-class-filter-joins-infrequent-access-and-essentials|_until#20|AssertionError|raise AssertionError(f"expected {want!r}, the last read was {got!r}")
Issue-Related: 20261229T170000Z-logs-filter-patterns-10-causes-regex-wildcard-bracket.md
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# logs control plane: 10 causes — field-index categories, export-task class check and ordering, delivery-destination re-put/roleArn/outputFormat, query-definition prefix validation, StartLiveTail ARN validation, log-class filtering and FilterLogEvents nextToken

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFieldIndexes

## Description
Ten net-new root causes across the CloudWatch Logs control plane. Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328) is cited per cause.

Cause 1 of 10: DescribeFieldIndexes does not model index categories.
AWS: Smithy DescribeFieldIndexes takes indexCategories (IndexCategories, 0..4) and returns fieldIndexes. Without indexCategories AWS returns the union of the DEFAULT, CUSTOM and INACTIVE categories; with a category it returns only that one; a field dropped from the index policy is reported INACTIVE.
Emulator: only CUSTOM entries are ever produced — without indexCategories the DEFAULT fields came back as {'orderRef': 'CUSTOM'}; a dropped field was reported {'regionKey': 'CUSTOM'} instead of {'tenantKey': 'INACTIVE'}; and the INACTIVE filter returned [].
Fix: the DescribeFieldIndexes handler and the field-index state that records a field's category.
Traces: logs.describe-field-indexes-returns-auto-category-only-when-requested, logs.field-dropped-from-index-policy-reported-inactive, logs.field-indexes-without-categories-list-default-custom-inactive-union.

Cause 2 of 10: CreateExportTask accepts a DELIVERY-class log group.
AWS: refuses with ValidationException, HTTP 400, message `This operation is only supported on the Standard log class.` (entirely fixed text) and records no task for that group.
Emulator: HTTP 200 with {'taskId': '00000000-0000-4000-8000-000000000001'}.
Fix: the log-class gate in the CreateExportTask handler's validation.
Traces: logs.create-export-task-from-delivery-class-log-group-rejected.

Cause 3 of 10: DescribeExportTasks lists tasks oldest-first.
AWS: an unfiltered DescribeExportTasks lists the newest task first.
Emulator: returned creation times ascending ([1798562099936, 1798562106978, 1798562114018]).
Fix: the ordering in the DescribeExportTasks handler.
Traces: logs.describe-export-tasks-unfiltered-lists-newest-task-first.

Cause 4 of 10: PutDeliveryDestination accepts an update that AWS refuses.
AWS: re-putting an existing delivery destination with `tags` is refused with ConflictException and `Tags can only be provided when a resource is being created, not updated.`; re-putting it with a different `outputFormat` is refused with ValidationException and `Update to existing Delivery Destination with new Output Format is not allowed. Please create a new Delivery Destination instead.` (both messages are entirely fixed text). Smithy lists ConflictException and ValidationException on PutDeliveryDestination.
Emulator: the re-put with tags succeeded (no exception at all).
Fix: the update path of the PutDeliveryDestination handler's validation.
Traces: logs.delivery-destination-on-a-firehose-stream-reads-back-as-fh.

Cause 5 of 10: the roleArn refusal message for a log-group delivery destination is re-worded.
AWS: ValidationException, HTTP 400, `roleArn is only supported for XRAY delivery destinations.` (entirely fixed text).
Emulator: ValidationException with `roleArn is supported only for XRAY trace delivery destinations`.
Fix: the message in PutDeliveryDestination's roleArn validation.
Traces: logs.role-arn-on-a-log-group-delivery-destination-rejected.

Cause 6 of 10: an XRAY delivery destination with an outputFormat is accepted.
AWS: refuses with ValidationException and `XRay delivery destination does not support any output format.` (fixed text) and stores nothing.
Emulator: HTTP 200, storing {'name': ..., 'deliveryDestinationType': 'XRAY', 'outputFormat': 'json'}.
Fix: the deliveryDestinationType/outputFormat compatibility check in PutDeliveryDestination.
Traces: logs.xray-delivery-destination-with-an-output-format-rejected.

Cause 7 of 10: DescribeQueryDefinitions does not validate the name prefix's slash form.
AWS: a queryDefinitionNamePrefix that starts or ends with '/' or holds '//' is refused with InvalidParameterException, HTTP 400, message `QueryNamePrefix parameter can not starts or ends with '/' and must not contains consecutive '/'` followed by `(Service: AWSLogs; Status Code: 400; Error Code: InvalidParameterException; Request ID: <request id>; Proxy: null)`; only the request id varies.
Emulator: HTTP 200 listing the query definition.
Fix: the prefix validation in the DescribeQueryDefinitions handler.
Traces: logs.describe-query-definitions-folder-prefix-slash-forms-rejected.

Cause 8 of 10: StartLiveTail does not validate logGroupIdentifiers.
AWS (Smithy StartLiveTail: logGroupIdentifiers required, errors include InvalidParameterException, httpError 400): a bare log group name is refused with `Could not parse LogGroup as a valid ARN.`; a logs ARN of another resource type with `Failed to extract log group name from arn: <arn>`; an ARN in another Region with `Invalid LogGroup ARN. Cross-region requests are not supported. Region must be: <region>`; an ARN in another partition with `Invalid LogGroup ARN. Expected partition: <partition>`. The sentences are fixed; the arn, region and partition come from the request and the endpoint.
Emulator: each of these opens a session instead.
Fix: logGroupIdentifiers parsing/validation in the StartLiveTail handler.
Traces: logs.start-live-tail-identifier-not-a-log-group-arn-rejected, logs.start-live-tail-log-group-arn-outside-region-or-partition-rejected.

Cause 9 of 10: the log-group class filter does not join INFREQUENT_ACCESS and ESSENTIALS.
AWS: INFREQUENT_ACCESS and ESSENTIALS name the same class, so DescribeLogGroups/ListLogGroups filtered by either returns both groups; STANDARD returns only the standard group.
Emulator: each filter returns only the group created under that exact spelling.
Fix: the logGroupClass filter in the DescribeLogGroups/ListLogGroups handlers (class aliasing in state).
Traces: logs.log-group-class-filter-joins-infrequent-access-and-essentials.

Cause 10 of 10: a FilterLogEvents nextToken is rejected when the page direction is kept.
AWS: a nextToken returned by FilterLogEvents is accepted on the follow-up call and keeps the direction of its first page.
Emulator: InvalidParameterException `The specified nextToken is invalid.`
Fix: nextToken encoding/validation in the FilterLogEvents handler.
Traces: logs.filter-log-events-next-token-keeps-the-direction-of-its-first-page.

Why (all causes): reads report the wrong facts (categories, ordering, class membership) and writes AWS refuses are stored, so a client that trusts the control plane builds on state AWS would never have created; where the emulator refuses instead, pagination and Live Tail flows that work against AWS fail outright.

## Evidence
Cause 1: "without indexCategories the DEFAULT fields were {'orderRef': 'CUSTOM'}"; "wanted {'tenantKey': 'INACTIVE'}; DescribeFieldIndexes reported {'regionKey': 'CUSTOM'}"; "'retiredKey' never listed as INACTIVE: the INACTIVE filter returned []".
Cause 2: "DELIVERY-class export was accepted: {'taskId': '00000000-0000-4000-8000-000000000001', ... 'HTTPStatusCode': 200 ...}" (expected ValidationException / 'This operation is only supported on the Standard log class.').
Cause 3: "the listing with filters {} gave creation times [1798562099936, 1798562106978, 1798562114018], not newest first".
Cause 4: "re-putting the destination with {'outputFormat': 'json', 'tags': {...}} gave None" (expected ('ConflictException', 'Tags can only be provided when a resource is being created, not updated.')).
Cause 5: "a log group destination with a roleArn answered ('ValidationException', 'roleArn is supported only for XRAY trace delivery destinations')" (expected 'roleArn is only supported for XRAY delivery destinations.').
Cause 6: "expected a refusal, the call succeeded: {'deliveryDestination': {'name': ..., 'deliveryDestinationType': 'XRAY', 'outputFormat': 'json'}, ... 'HTTPStatusCode': 200 ...}".
Cause 7: "expected a refusal, the call returned {'queryDefinitions': [{'queryLanguage': 'CWLI', 'queryDefinitionId': '00000000-0000-4000-8000-000000000001', 'name': '<prefix>/ops/errors', ...}], ... 'HTTPStatusCode': 200 ...}".
Cause 8: "StartLiveTail opened a session for an identifier it should refuse"; "StartLiveTail opened a session for a log group ARN outside the endpoint".
Cause 9: "expected {'describe INFREQUENT_ACCESS': {'<ia group>': 'INFREQUENT_ACCESS', '<essentials group>': 'ESSENTIALS'}, ...}, the last read was {'describe INFREQUENT_ACCESS': {'<ia group>': 'INFREQUENT_ACCESS'}, ...}".
Cause 10: botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the FilterLogEvents operation: The specified nextToken is invalid.

## Steps to Reproduce
1. PutIndexPolicy on a log group, then DescribeFieldIndexes with and without indexCategories, and after dropping a field from the policy — categories are always CUSTOM.
2. CreateLogGroup with logGroupClass DELIVERY, then CreateExportTask on it — accepted with a taskId.
3. Create three export tasks in sequence and call DescribeExportTasks with no filter — oldest first.
4. PutDeliveryDestination on a Firehose stream ARN, then re-put it with tags (and with a different outputFormat) — the tagged re-put succeeds.
5. PutDeliveryDestination for a log-group destination with roleArn — refused with re-worded text; PutDeliveryDestination XRAY with outputFormat=json — accepted.
6. DescribeQueryDefinitions with queryDefinitionNamePrefix starting/ending with '/' or holding '//' — accepted.
7. StartLiveTail with a bare group name, a logs destination ARN, a cross-Region ARN and a cross-partition ARN — each opens a session.
8. CreateLogGroup with INFREQUENT_ACCESS, ESSENTIALS and STANDARD classes, then DescribeLogGroups/ListLogGroups filtered by each class.
9. FilterLogEvents with a limit to obtain a nextToken, then call again with it — InvalidParameterException.
