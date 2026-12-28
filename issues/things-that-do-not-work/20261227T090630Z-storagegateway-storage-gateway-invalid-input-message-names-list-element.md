Issue-Source: trace-sweep-divergence
Issue-Trace: storagegateway-describe-cached-iscsi-volumes-refusals
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: storagegateway-describe-cached-iscsi-volumes-refusals storagegateway-describe-tape-archives-reads storagegateway-list-tapes-reads
Issue-Shape-Id: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Key: storagegateway|DescribeCachediSCSIVolumes|4xx->4xx|$.message
Issue-Key: storagegateway|DescribeTapeArchives|4xx->4xx|$.message
Issue-Key: storagegateway|ListTapes|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Trace-Services: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Commit: 266eaa330176e23444b929c4d0ed8d6331dc55fe

# Storage Gateway invalid-input message names list element path instead of the member name

> _Note: this issue was identified against the code base at commit `266eaa330176e23444b929c4d0ed8d6331dc55fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCachediSCSIVolumes

## Description
Storage Gateway (awsJson1_1, API version 2013-06-30) rejects a request whose ARN-list member holds an element that violates the element's constraints with the right exception type and HTTP status, but builds the field list in the InvalidGatewayRequestException message out of the JSON path of the offending LIST ELEMENT ('tapeARNs.1.member') instead of the service's name for the input MEMBER itself ('tapeARNs'). The same defect shows on three read operations that take an ARN list, which is three causes in one shared message builder.

Cause 1 of 3: DescribeCachediSCSIVolumes with an invalid element in VolumeARNs (fixture storagegateway-describe-cached-iscsi-volumes-refusals, step task#3).
AWS: Smithy: storagegateway#DescribeCachediSCSIVolumes input VolumeARNs (required, list of VolumeARN, element @length 50..500, element @pattern ^arn:(aws(|-cn|-us-gov|-iso[A-Za-z0-9_-]*|-eusc)):storagegateway:[a-z\-0-9]+:[0-9]+:gateway\/(.+)\/volume\/vol-(\S+)$); its only client error is InvalidGatewayRequestException (httpError 400, members `message` and `error`/StorageGatewayError). The recorded response is HTTP 400 whose `message` is 'The following request fields contain invalid input: volumeARNs.' The fixed text of this message class is 'The following request fields contain invalid input: ' followed by a comma-separated list and a terminating '.'; the variable part is the list of offending INPUT MEMBER names in the service's lower-camel spelling, taken from the request. A constraint violated by an element of a list is attributed to the list member ('volumeARNs'), never to an index or to the synthetic 'member' element name, and an input member is named at most once however many of its elements are bad.
Emulator: answers HTTP 400 with the same prefix but the field list 'volumeARNs.1.member', i.e. 'The following request fields contain invalid input: volumeARNs.1.member.' — it emits the validator's internal JSON path (member name + zero/one-based element index + the literal 'member' segment) rather than the input member's name.
Why: the field list is how a caller discovers which request fields to correct; a client that parses that list and maps the names back to its request parameters finds no parameter called 'volumeARNs.1.member', so it cannot attribute the rejection, and message assertions, log patterns and alarms written against AWS's wording never match. Index-bearing text also makes the message vary with the position of the bad element, so it cannot be matched as a constant.
Fix: the shared InvalidGatewayRequestException message builder used by the Storage Gateway input validation (the field-name collector that renders the aggregated 'following request fields contain invalid input' sentence) — when the violation comes from a list/map element, report the enclosing input member's lower-camel name and de-duplicate, instead of appending the element path.
Traces: storagegateway-describe-cached-iscsi-volumes-refusals#task#3.

Cause 2 of 3: DescribeTapeArchives with an invalid element in TapeARNs (fixture storagegateway-describe-tape-archives-reads, step task#5).
AWS: Smithy: storagegateway#DescribeTapeArchives input TapeARNs (list of TapeARN, element @length 50..500, element @pattern ^arn:(aws(|-cn|-us-gov|-iso[A-Za-z0-9_-]*|-eusc)):storagegateway:[a-z\-0-9]+:[0-9]+:tape\/[0-9A-Z]{5,16}$), error InvalidGatewayRequestException (httpError 400). The recorded response is HTTP 400 with `message` 'The following request fields contain invalid input: tapeARNs.' — fixed text as above, variable part the member name 'tapeARNs' taken from the request.
Emulator: answers HTTP 400 with `message` 'The following request fields contain invalid input: tapeARNs.1.member.'
Why: same as Cause 1 — the named field does not correspond to any request parameter, so the caller cannot tell which input to fix.
Fix: same message builder / Storage Gateway input validation path, reached from the DescribeTapeArchives handler.
Traces: storagegateway-describe-tape-archives-reads#task#5.

Cause 3 of 3: ListTapes with an invalid element in TapeARNs (fixture storagegateway-list-tapes-reads, step task#5).
AWS: Smithy: storagegateway#ListTapes input TapeARNs (list of TapeARN, same element constraints), error InvalidGatewayRequestException (httpError 400). The recorded response is HTTP 400 with `message` 'The following request fields contain invalid input: tapeARNs.'
Emulator: answers HTTP 400 with `message` 'The following request fields contain invalid input: tapeARNs.1.member.'
Why: same as above.
Fix: same message builder / Storage Gateway input validation path, reached from the ListTapes handler.
Traces: storagegateway-list-tapes-reads#task#5.

Related but NOT covering this: the open issue 20261110T034016Z-storagegateway-storage-gateway-error-replies-use-non-aws-exception reports Storage Gateway error replies using non-AWS exception types and wording for CreateTapePool and DescribeGatewayInformation. It carries no replay key for these three fixtures and its Cause 1 is about the generic '1 validation error detected: ...' formatter being used instead of the aggregated sentence; here the aggregated sentence IS produced, but with element paths in place of member names. These three causes must be closed separately.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200, data listener accepting): 3 divergence clusters, all service=storagegateway, verdict=mismatch, expected 400 / actual 400, diverging key $.message in every one.

Cause 1 - DescribeCachediSCSIVolumes, fixture storagegateway-describe-cached-iscsi-volumes-refusals, step task#3:
  $.message expected 'The following request fields contain invalid input: volumeARNs.'
            actual   'The following request fields contain invalid input: volumeARNs.1.member.'
  divergence_key: service=storagegateway|DescribeCachediSCSIVolumes|status=400->400|keys=$.message

Cause 2 - DescribeTapeArchives, fixture storagegateway-describe-tape-archives-reads, step task#5:
  $.message expected 'The following request fields contain invalid input: tapeARNs.'
            actual   'The following request fields contain invalid input: tapeARNs.1.member.'
  divergence_key: service=storagegateway|DescribeTapeArchives|status=400->400|keys=$.message

Cause 3 - ListTapes, fixture storagegateway-list-tapes-reads, step task#5:
  $.message expected 'The following request fields contain invalid input: tapeARNs.'
            actual   'The following request fields contain invalid input: tapeARNs.1.member.'
  divergence_key: service=storagegateway|ListTapes|status=400->400|keys=$.message

Fixed vs variable text: fixed = 'The following request fields contain invalid input: ' ... '.'; variable = the comma-separated list of offending input member names in lower-camel spelling, derived from the request. The '.1.member' suffix the emulator appends is an internal validator path segment (element index + synthetic element name) and is not part of AWS's message for any value.

Model basis: services/service-com-amazonaws-storagegateway-storagegateway-20130630/smithy-model - protocol awsJson1_1; DescribeCachediSCSIVolumes input VolumeARNs (required, list<VolumeARN>); DescribeTapeArchives / ListTapes input TapeARNs (list<TapeARN>); VolumeARN/TapeARN @length 50..500 with ARN @pattern; InvalidGatewayRequestException httpError 400 with members message + error.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (no arguments; the corpus is bound).
2. Cause 1: POST to the Storage Gateway endpoint with X-Amz-Target StorageGateway_20130630.DescribeCachediSCSIVolumes and a body whose VolumeARNs list contains one element that violates the VolumeARN length/pattern constraints (fixture storagegateway-describe-cached-iscsi-volumes-refusals, step task#3). Observe HTTP 400 with message 'The following request fields contain invalid input: volumeARNs.1.member.' instead of '... invalid input: volumeARNs.'
3. Cause 2: same call against StorageGateway_20130630.DescribeTapeArchives with a TapeARNs list containing an element that violates the TapeARN constraints (fixture storagegateway-describe-tape-archives-reads, step task#5). Observe '... invalid input: tapeARNs.1.member.' instead of '... invalid input: tapeARNs.'
4. Cause 3: same call against StorageGateway_20130630.ListTapes with an invalid element in TapeARNs (fixture storagegateway-list-tapes-reads, step task#5). Observe the same 'tapeARNs.1.member' field list.
5. In each case compare the `message` member of the 400 body against the recorded response: the prefix matches and only the field list diverges.
