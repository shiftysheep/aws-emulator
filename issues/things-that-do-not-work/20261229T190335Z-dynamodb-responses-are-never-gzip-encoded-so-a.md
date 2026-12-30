Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.gzip-accepted-query-answer-crc32-covers-the-compressed-bytes dynamodb.transact-write-condition-failure-gzip-answer-carries-every-stored-item-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.gzip-accepted-query-answer-crc32-covers-the-compressed-bytes|run#14|AssertionError|assert encoding == "gzip", (
Issue-Key: dynamodb.transact-write-condition-failure-gzip-answer-carries-every-stored-item-rejected|run#14|AssertionError|assert encoding == "gzip", f"refusal answered Content-Encoding {encoding!r}, {len(wire)} bytes"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# dynamodb: responses are never gzip-encoded, so a client that accepts gzip receives an identity body with no Content-Encoding

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Query

## Description
Cause 1 of 1: DynamoDB never applies response compression, on success or on refusal.
AWS: recorded behaviour only — the Smithy model says nothing about transfer encoding. When a request carries Accept-Encoding: gzip, the service answers the body gzip-compressed: the response carries Content-Encoding: gzip beside Content-Type application/x-amz-json-1.0, the x-amz-crc32 header is the CRC32 of the COMPRESSED bytes on the wire (this is what the SDK CRC32 validators check, e.g. Aws::DynamoDB::Plugins::CRC32Validation), the compressed body is smaller than its decoded form, and decoding it yields byte-for-byte the same JSON the same request answers under Accept-Encoding: identity. The same holds for a 400 refusal body: a TransactWriteItems cancelled on a condition check, whose CancellationReasons carry every stored item, is also returned gzip-encoded when gzip is accepted. Under Accept-Encoding: identity the answer carries no Content-Encoding and x-amz-crc32 covers the plain bytes.
Emulator: both the 200 Query answer and the 400 transaction-refusal body come back with Content-Encoding absent (None) and an uncompressed payload (16278 bytes for the Query, 5401 bytes for the refusal), i.e. the emulator ignores Accept-Encoding: gzip entirely and always answers identity.
Why: a client that negotiates gzip — the default for several AWS SDKs on large result sets — receives no compression, so bandwidth behaviour, and any client-side assertion that the answer decodes from gzip, diverges from the service. Because x-amz-crc32 is specified over the bytes actually on the wire, a client cannot exercise the compressed-body CRC32 path at all against the emulator, which is exactly where CRC mismatches are caught in production.
Fix: the service's HTTP response serializer/front door — honour Accept-Encoding: gzip for both success and error bodies, and compute x-amz-crc32 over the encoded bytes that are sent.
Traces: dynamodb.gzip-accepted-query-answer-crc32-covers-the-compressed-bytes, dynamodb.transact-write-condition-failure-gzip-answer-carries-every-stored-item-rejected

## Evidence
Expected vs actual, as replayed:

1) Query (HTTP 200) sent to the DescribeEndpoints address with Accept-Encoding: gzip
   Expected: status 200, Content-Encoding: gzip, Content-Type application/x-amz-json-1.0, x-amz-crc32 matching the CRC32 of the compressed bytes, len(compressed) < len(decoded), and the decoded body equal to {"Items": [...], "Count": N, "ScannedCount": N}; the same request with Accept-Encoding: identity carries no Content-Encoding and the identical JSON.
   Actual: "gzip-accepting Query answered Content-Encoding None, 16278 bytes".

2) TransactWriteItems cancelled by a condition check (HTTP 400) with Accept-Encoding: gzip
   Expected: the refusal body gzip-encoded, Content-Encoding: gzip.
   Actual: "refusal answered Content-Encoding None, 5401 bytes".

References cited by the checks: https://docs.aws.amazon.com/amazondynamodb/latest/developerguide/Programming.LowLevelAPI.html and the SDK CRC32 validation handler (https://docs.aws.amazon.com/sdk-for-ruby/v3/api/Aws/DynamoDB/Plugins/CRC32Validation/Handler.html).

## Steps to Reproduce
1. CreateTable PAY_PER_REQUEST with KeySchema sensor(HASH, S) + minute(RANGE, N) and PutItem enough items with a long string attribute that the Query answer is several KB.
2. Take the address from DescribeEndpoints and POST a raw DynamoDB_20120810.Query request to it with Content-Type application/x-amz-json-1.0 and Accept-Encoding: gzip, body {TableName, KeyConditionExpression: 'sensor = :s', ExpressionAttributeValues, ConsistentRead: true} -> inspect the response headers for Content-Encoding and compare x-amz-crc32 against the CRC32 of the bytes received.
3. Repeat the same request with Accept-Encoding: identity and compare.
4. Issue a TransactWriteItems whose condition check fails, again with Accept-Encoding: gzip, and inspect the 400 response's Content-Encoding.
