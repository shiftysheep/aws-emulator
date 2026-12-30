Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__keyspacesstreams.get-records-call-is-delivered-as-a-data-event-naming-table-and-stream cloudtrail__keyspacesstreams.get-shard-iterator-refused-call-is-delivered-as-a-data-event-rejected cloudtrail__keyspacesstreams.get-stream-refused-call-is-recorded-with-its-error-code-rejected cloudtrail__keyspacesstreams.list-streams-call-appears-in-event-history-as-a-management-event
Issue-Key: cloudtrail__keyspacesstreams.get-records-call-is-delivered-as-a-data-event-naming-table-and-stream|one_round#19|KeyError|return {"read": page["ResponseMetadata"]["RequestId"], "iterator": start}
Issue-Key: cloudtrail__keyspacesstreams.get-shard-iterator-refused-call-is-delivered-as-a-data-event-rejected|one_round#20|KeyError|return {"accepted": accepted["ResponseMetadata"]["RequestId"],
Issue-Key: cloudtrail__keyspacesstreams.get-stream-refused-call-is-recorded-with-its-error-code-rejected|run#22|KeyError|good = _history_event(ct, "GetStream", accepted["ResponseMetadata"]["RequestId"], since, budget)
Issue-Key: cloudtrail__keyspacesstreams.list-streams-call-appears-in-event-history-as-a-management-event|run#14|KeyError|request_id = listed["ResponseMetadata"]["RequestId"]
Issue-Finder-Service: com.amazonaws.keyspacesstreams#KeyspacesStreams
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.keyspacesstreams#KeyspacesStreams
Issue-Commit: 9482deede1daa983283bb5217171a12bcdc9a2cf

# cloudtrail__keyspacesstreams: KeyspacesStreams responses carry no x-amzn-RequestId, so ResponseMetadata.RequestId is absent on every success and every refusal

> _Note: this issue was identified against the code base at commit `9482deede1daa983283bb5217171a12bcdc9a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStreams

## Description
Cause 1 of 1: the whole Amazon Keyspaces Streams (KeyspacesStreams) surface serves no request id, so a caller cannot correlate a call with its CloudTrail record. The four failing checks are listed by the suite under the heading `cloudtrail__keyspacesstreams`; the emulator defect itself is in the KeyspacesStreams response path (the CloudTrail half of each check is never reached).

AWS: KeyspacesStreams is an awsJson1_0 service (Smithy: sdkId `KeyspacesStreams`, protocol awsJson1_0, sigv4 signing name `cassandra`, operations GetRecords, GetShardIterator, GetStream, ListStreams). Every AWS response for such a service — a 200 and a modelled 4xx alike — carries the `x-amzn-RequestId` response header, which botocore surfaces as `response["ResponseMetadata"]["RequestId"]` on a success and as `exc.response["ResponseMetadata"]["RequestId"]` on a ClientError. The recorded behavior shows that value is a lowercase UUID of the form `[0-9a-f]{8}-([0-9a-f]{4}-){3}[0-9a-f]{12}`, and that the SAME value appears as the `requestID` of the CloudTrail event the call produces (eventSource `cassandra.amazonaws.com`). The id's literal value is a per-run value and is NOT a requirement; the PRESENCE of the header on every response, and its form, are.

Emulator: no KeyspacesStreams response carries the header at all. Reading `ResponseMetadata["RequestId"]` raises `KeyError: 'RequestId'` on an accepted ListStreams 200, on an accepted GetStream 200, on an accepted GetShardIterator 200 and on a GetRecords 200 — four checks die on exactly that KeyError, each on the first response it reads, before any CloudTrail assertion runs. The same two checks go on to read the id off a refused GetShardIterator / GetStream (`ResourceNotFoundException`, "Requested resource not found"), so the refusal path is equally uncorrelatable. It is the whole surface, not one operation.

Why: a client that logs, traces or retries by request id gets nothing to log, and any workflow that joins an API call to its audit record — the normal way a caller proves which call a CloudTrail event or an AWS Support case belongs to — cannot be written against the emulator. Every SDK's ResponseMetadata contract is broken for this service, so even generic client middleware (retry logging, tracing) silently loses the correlation key, and no CloudTrail data-event or management-event lookup by requestID can succeed.

Fix: the service's response framing — the shared serializer/response middleware that writes response headers for the operations of services/service-com-amazonaws-keyspacesstreams-keyspacesstreams, on both the success path and the modelled-error path — must emit `x-amzn-RequestId` with a freshly generated lowercase UUID per request, and the CloudTrail event recorded for that call must report the same id as its `requestID`.

Traces: cloudtrail__keyspacesstreams.list-streams-call-appears-in-event-history-as-a-management-event (KeyError reading `listed["ResponseMetadata"]["RequestId"]` after a ListStreams 200); cloudtrail__keyspacesstreams.get-records-call-is-delivered-as-a-data-event-naming-table-and-stream (KeyError on the GetRecords 200); cloudtrail__keyspacesstreams.get-shard-iterator-refused-call-is-delivered-as-a-data-event-rejected (KeyError on the accepted GetShardIterator, and the refused one is read on the next line); cloudtrail__keyspacesstreams.get-stream-refused-call-is-recorded-with-its-error-code-rejected (KeyError on the accepted GetStream, refused one on the next line).

## Evidence
Expected: every KeyspacesStreams response, success or refusal, carries an `x-amzn-RequestId` header whose value is a lowercase UUID, so botocore exposes `ResponseMetadata.RequestId`; the CloudTrail event for the call reports that same value as its requestID.
Actual: the header is absent on every KeyspacesStreams response. `page["ResponseMetadata"]["RequestId"]` (GetRecords 200), `accepted["ResponseMetadata"]["RequestId"]` (GetShardIterator 200, GetStream 200) and `listed["ResponseMetadata"]["RequestId"]` (ListStreams 200) all raise `KeyError: 'RequestId'`; ResponseMetadata holds only HTTPStatusCode / HTTPHeaders (content-type, content-length, date) / RetryAttempts, with no `x-amzn-requestid` among the headers. All four cloudtrail__keyspacesstreams checks fail on that KeyError and never get to assert anything about the audit trail.

## Steps to Reproduce
1. kc = client('keyspaces'); create a keyspace and a table with cdcSpecification={'status':'ENABLED','viewType':'NEW_IMAGE'}; poll GetTable until status ACTIVE and read latestStreamArn.
2. kss = client('keyspacesstreams'); resp = kss.list_streams(keyspaceName=<ks>, tableName=<table>).
3. Read resp['ResponseMetadata']['RequestId'] — KeyError: 'RequestId'.
4. Repeat with kss.get_stream(streamArn=<arn>), kss.get_shard_iterator(streamArn=<arn>, shardId=<shard>, shardIteratorType='TRIM_HORIZON') and kss.get_records(shardIterator=<it>, maxResults=5) — same KeyError on each 200.
5. Refuse a call, e.g. kss.get_shard_iterator(streamArn=<arn>, shardId='shardId-00000000000000000000', shardIteratorType='TRIM_HORIZON') -> ResourceNotFoundException, and read exc.response['ResponseMetadata']['RequestId'] — also absent.
6. Inspect resp['ResponseMetadata']['HTTPHeaders'] in both cases: only content-type, content-length and date are present; x-amzn-requestid is missing.
