Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb__dynamodbstreams__iam__sts.stream-resource-policy-alone-lets-a-role-read-change-records dynamodb__dynamodbstreams__iam__sts.stream-resource-policy-without-get-records-read-denied
Issue-Key: dynamodb__dynamodbstreams__iam__sts.stream-resource-policy-alone-lets-a-role-read-change-records|_denial#29|AssertionError|raise AssertionError(f"expected an access denial, but the call returned {out!r}")
Issue-Key: dynamodb__dynamodbstreams__iam__sts.stream-resource-policy-without-get-records-read-denied|_denial#24|AssertionError|raise AssertionError(f"expected an access denial, but the call returned {out!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.dynamodbstreams#DynamoDBStreams_20120810 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# dynamodbstreams reads are not authorized: DescribeStream and GetRecords are served to a role the stream's resource policy and identity policy do not admit

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRecords

## Description
Cause 1 of 1 — DynamoDB Streams data-plane reads perform no authorization at all.
AWS: every DynamoDB Streams call is authorized against the caller's identity policy and the stream's resource policy. A role that holds neither an identity-based grant nor an admitting stream resource policy statement is refused with AccessDeniedException ("User: <session arn> is not authorized to perform: dynamodb:DescribeStream / dynamodb:GetRecords on resource: <stream arn> because no identity-based policy allows the <action> action", or the resource-policy equivalent), and no stream description or change record is returned. In particular a stream resource policy that omits dynamodb:GetRecords does not authorize GetRecords even when it authorizes the sibling read actions. Recorded behavior only (authorization is not expressed in the Smithy model).
Emulator: both reads are served. DescribeStream answers 200 with the full StreamDescription (StreamArn, StreamLabel, StreamStatus, StreamViewType, KeySchema, Shards), and GetRecords answers 200 with the change records (eventID/eventName/dynamodb.NewImage) plus a NextShardIterator, for a principal that should be refused.
Why: change-data capture — the full item images of every write — is readable by any principal that can reach the endpoint, and a client cannot verify the per-action scoping of a stream resource policy (the resource-policy half of the contract is untestable because the unauthorized half succeeds too).
Fix: the dynamodbstreams handlers (DescribeStream, GetRecords, and the sibling GetShardIterator/ListStreams paths) — evaluate the caller's identity policy and the stream's resource policy per action before answering.
Traces: dynamodb__dynamodbstreams__iam__sts.stream-resource-policy-alone-lets-a-role-read-change-records, dynamodb__dynamodbstreams__iam__sts.stream-resource-policy-without-get-records-read-denied

## Evidence
- stream-resource-policy-alone...: AssertionError: expected an access denial, but the call returned {'StreamDescription': {'StreamArn': 'arn:aws:dynamodb:<region>:<account>:table/<table>/stream/<label>', 'StreamStatus': 'ENABLED', 'StreamViewType': 'NEW_IMAGE', 'Shards': [...]}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
- stream-resource-policy-without-get-records-read-denied: AssertionError: expected an access denial, but the call returned {'Records': [{'eventID': ..., 'eventName': 'INSERT', 'dynamodb': {'Keys': {...}, 'NewImage': {...}}}], 'NextShardIterator': '...'} with HTTP 200.

## Steps to Reproduce
1. Create a table with StreamSpecification NEW_IMAGE and write an item.
2. Put a stream resource policy that does not admit the test role (or admits it without dynamodb:GetRecords), and create a role with no identity-based grant on the stream.
3. As that role session call DescribeStream, then GetShardIterator + GetRecords — observe HTTP 200 and change records instead of AccessDeniedException.
