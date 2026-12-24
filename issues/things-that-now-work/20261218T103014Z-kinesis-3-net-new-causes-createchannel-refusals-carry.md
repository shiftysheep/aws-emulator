Issue-Source: trace-sweep-divergence
Issue-Trace: create-channel-partition-source-name-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-channel-partition-source-name-length-bounds create-channel-s3-tables-bucket-arn-length-bounds kinesis-json-protocol-wrong-type-and-malformed-base64-rejected
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|CreateChannel|4xx->4xx|$.message
Issue-Key: kinesis|CreateChannel|4xx->4xx|$.__type
Issue-Key: kinesis|DescribeStreamSummary|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# kinesis: 3 net-new causes — CreateChannel refusals carry the wrong code and an interpolated value, and the JSON wrong-type message names CharSequence

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
This issue bundles 3 net-new root causes in how the Kinesis emulator words and classifies its refusals. All three answer with the correct HTTP status; what diverges is the error code and/or the error message text, which are part of the error contract.

Cause 1 of 3: CreateChannel's nested S3-Tables partition-field constraint message interpolates the offending value.
  AWS:      400 ValidationException. Smithy (services/service-com-amazonaws-kinesis-kinesis-20131202): PartitionField.SourceName targets PartitionSourceName with @length min 1 / max 255 and @pattern ^[a-zA-Z0-9\.\_]+$; ValidationException is a modelled client error of CreateChannel (httpError 400, defaulted) and declares no message text, so the wording is recorded behavior only. The recorded refusal is "1 validation error detected: Value at '<member-path>' failed to satisfy constraint: Member must have length less than or equal to <max>". Fixed text: "1 validation error detected: Value at '" ... "' failed to satisfy constraint: Member must have length less than or equal to ". Variable parts: the member path (here the nested path s3TablesDestinationConfiguration.s3TablesConfigurationList.<i>.member.partitionSpec.partitionFields.<j>.member.sourceName, built from the request) and the limit 255, which comes from the model's own @length max. AWS does NOT echo the rejected value.
  Emulator: the same status, the same code, the same member path and the same constraint sentence, but prefixed "Value '<the whole rejected string>' at '<member-path>'" — the caller's oversized value is interpolated into user-visible error text.
  Why:      a client or harness that matches AWS's refusal text never matches the emulator's, and a caller-supplied blob AWS deliberately suppresses is reflected back into the response and into anything that logs it.
  Fix:      the constraint-violation message builder in the Kinesis request-validation layer, on the path that walks nested structures/lists (S3TablesDestinationConfiguration -> PartitionSpec -> PartitionFields): emit the "Value at '<path>'" prefix and never interpolate the member's value. Open issue 20261217T044347Z-kinesis-validationexception-constraint-messages-interpolate-the-offending-value-where.md reports the same class on CreateQueue/DeleteQueue/DescribeQueue/ListChannels/ListQueues/UpdateQueue/UpdateStreamRecordDistributionStrategy, but it does not carry this replay key and this nested CreateChannel path is net-new, so it is filed here and must be re-replayed separately.
  Traces:   create-channel-partition-source-name-length-bounds#task#1.

Cause 2 of 3: CreateChannel naming a stream that does not exist is refused as an un-assumable service execution role instead of ResourceNotFoundException.
  AWS:      400 ResourceNotFoundException. Smithy: CreateChannel.StreamConfigurationList is required (ChannelStreamConfigurationList, @length 1..10000) and each ChannelStreamConfiguration.StreamARN is a required StreamARN; ResourceNotFoundException is a modelled client error of CreateChannel (httpError 400, defaulted). The model declares no message text, so the wording is recorded behavior only: "Stream <streamName> under account <accountId> not found." Fixed text: "Stream " + " under account " + " not found."; the stream name is taken from the StreamARN in the request and the account id from the caller's account in emulator state (the recording's concrete name and all-zeros account are that run's values, not part of the requirement).
  Emulator: 400 ValidationException with "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions." — the role-assumption check runs and fails before the source stream is resolved, so the missing stream is never reported.
  Why:      the error code is the part clients branch on. A caller that catches ResourceNotFoundException to create the stream and retry instead sees a ValidationException about IAM, so it neither retries nor fixes anything, and the emulator sends it to debug a trust policy that is not the problem. Hypothesis: the handler validates ServiceExecutionRoleARN against local IAM state ahead of any resource lookup and, with no such role in state, short-circuits every CreateChannel whose role was not separately created.
  Fix:      the CreateChannel handler's precondition ordering — resolve every StreamConfigurationList[].StreamARN against stream state and raise ResourceNotFoundException with AWS's sentence before the service-execution-role assumption check.
  Traces:   create-channel-partition-source-name-length-bounds#task#2 (cluster of 2; also create-channel-s3-tables-bucket-arn-length-bounds#task#3).

Cause 3 of 3: the JSON-protocol wrong-type deserialization message names the Java type and echoes the value instead of AWS's token-class wording.
  AWS:      400 with the serialization error code the emulator already matches, message "NUMBER_VALUE can not be converted to a String". Smithy: DescribeStreamSummary.StreamName targets StreamName (string, @length 1..128, @pattern ^[a-zA-Z0-9_.-]+$); the model declares no deserialization message, so the wording is recorded behavior only. Fixed text: " can not be converted to a "; the variable parts are the JSON token CLASS of the offending node (NUMBER_VALUE for a numeric literal, and the analogous token name for other node kinds) and the target type as AWS names it (String for a string member). The offending value itself never appears.
  Emulator: 400 with the same code but "'12' can not be converted to a CharSequence" — it interpolates the literal value in place of the token class and names the internal type CharSequence instead of String.
  Why:      wire-level deserialization failures are exactly what SDK and harness tests assert on textually; the emulator's message matches no AWS refusal, and "CharSequence" leaks an implementation type that appears nowhere in AWS's protocol surface.
  Fix:      the Kinesis JSON (AWS JSON 1.1) request deserializer's type-coercion error path — report the JSON token class and the modelled target type (String), not the node's value and not the host language's type name. Related but distinct: 20261217T044347Z-kinesis-cbor-body-coercion-no-longer-refuses-wrong-typed.md covers the CBOR body path failing to refuse at all; this cause is the JSON path refusing with the wrong text.
  Traces:   kinesis-json-protocol-wrong-type-and-malformed-base64-rejected#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, 134 fixtures replayed, 1061 steps (936 passed, 125 mismatched, 0 errored, 0 blocked), score 88.2%, 43 divergence clusters. 40 of the 43 clusters are already owned by open issues; the 3 below carry owned_by [] and stub_path "".

Cause 1 — fixture create-channel-partition-source-name-length-bounds, step task#1, divergence_key service=kinesis|CreateChannel|status=400->400|keys=$.message, verdict mismatch, expected_status 400 / actual_status 400, affected_count 1:
  expected $.message "1 validation error detected: Value at 's3TablesDestinationConfiguration.s3TablesConfigurationList.1.member.partitionSpec.partitionFields.1.member.sourceName' failed to satisfy constraint: Member must have length less than or equal to 255"
  got      $.message "1 validation error detected: Value 'tttt...<256 t's>' at 's3TablesDestinationConfiguration.s3TablesConfigurationList.1.member.partitionSpec.partitionFields.1.member.sourceName' failed to satisfy constraint: Member must have length less than or equal to 255"
  The 256-character 't' run is this recording's request value and is not part of the requirement; the requirement is that AWS omits the value and emits "Value at '<path>'".

Cause 2 — fixture create-channel-partition-source-name-length-bounds, step task#2, divergence_key service=kinesis|CreateChannel|status=400->400|keys=$.__type,$.message, verdict mismatch, expected_status 400 / actual_status 400, affected_count 2 (also create-channel-s3-tables-bucket-arn-length-bounds#task#3):
  expected $.__type "ResourceNotFoundException", $.message "Stream sim2real-probe-kinesis-psns-db906fe8 under account 000000000000 not found."
  got      $.__type "ValidationException", $.message "Unable to assume the service execution role. Verify that the role exists and the trust policy allows Kinesis service principal and sts:AssumeRole permissions."
  The stream name and the account id are this run's values; the requirement is the code ResourceNotFoundException and the sentence "Stream <name> under account <account> not found."

Cause 3 — fixture kinesis-json-protocol-wrong-type-and-malformed-base64-rejected, step task#3, divergence_key service=kinesis|DescribeStreamSummary|status=400->400|keys=$.Message, verdict mismatch, expected_status 400 / actual_status 400, affected_count 1:
  expected $.Message "NUMBER_VALUE can not be converted to a String"
  got      $.Message "'12' can not be converted to a CharSequence"
  '12' is this recording's request value; the requirement is the token class NUMBER_VALUE and the target type String.

Model evidence: smithy_query query=operation operation=CreateChannel,DescribeStreamSummary and query=shape shape=PartitionField,ChannelStreamConfiguration on services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json — CreateChannel models both ValidationException and ResourceNotFoundException as client errors (httpError 400, defaulted); PartitionField.SourceName @length 1..255; ChannelStreamConfiguration.StreamARN required; DescribeStreamSummary.StreamName is a string member.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from this checkout, and replay trace set simparity-wire-aws-v1.
2. Cause 1: call CreateChannel with an S3TablesDestinationConfiguration whose partitionSpec.partitionFields[].sourceName is 256 characters long. Expect 400 ValidationException "1 validation error detected: Value at '<nested member path>' failed to satisfy constraint: Member must have length less than or equal to 255"; observe the same sentence with the 256-character value interpolated after "Value ". Equivalently replay fixture create-channel-partition-source-name-length-bounds, step task#1.
3. Cause 2: call CreateChannel with a well-formed StreamConfigurationList whose StreamARN names a stream that does not exist. Expect 400 ResourceNotFoundException "Stream <name> under account <account-id> not found."; observe 400 ValidationException "Unable to assume the service execution role. ...". Equivalently replay create-channel-partition-source-name-length-bounds, step task#2 (and create-channel-s3-tables-bucket-arn-length-bounds, step task#3).
4. Cause 3: send a DescribeStreamSummary AWS JSON 1.1 request whose StreamName member is a JSON number (e.g. 12). Expect 400 with message "NUMBER_VALUE can not be converted to a String"; observe "'12' can not be converted to a CharSequence". Equivalently replay kinesis-json-protocol-wrong-type-and-malformed-base64-rejected, step task#3.
5. All three must be re-replayed after the fix: the bundle is closed only when every one of the three fixture/step bindings passes.
