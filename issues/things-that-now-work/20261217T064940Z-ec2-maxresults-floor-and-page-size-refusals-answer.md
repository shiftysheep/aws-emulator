Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-describe-instance-connect-endpoints-max-results-range
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-describe-instance-connect-endpoints-max-results-range ec2-managed-prefix-list-entries-max-results-bounds ec2-principal-id-format-max-results-range ec2-public-ipv4-pool-describe-max-results-bounds ec2-locked-snapshot-describe-page-size-bounds ec2-store-image-tasks-page-size-bounds
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceConnectEndpoints|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeInstanceConnectEndpoints|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetManagedPrefixListEntries|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|GetManagedPrefixListEntries|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribePrincipalIdFormat|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribePrincipalIdFormat|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribePublicIpv4Pools|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribePublicIpv4Pools|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeLockedSnapshots|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeLockedSnapshots|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeStoreImageTasks|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeStoreImageTasks|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2 maxResults floor and page-size refusals answer InvalidParameter where AWS answers InvalidMaxResults or InvalidRequest

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceConnectEndpoints

## Description
6 causes, the mirror image of the companion pagination issue: on these operations AWS does NOT answer 'InvalidParameterValue', and the emulator still answers from its own canned set. Two separate wrong bodies appear.

Smithy: the page-size bounds are modelled per operation, and all bound operations declare errors: [] -- codes and wording are recorded behavior only, read from each fixture's recorded response.

Cause 1 of 6: DescribeInstanceConnectEndpoints with MaxResults=0. AWS: 400, 'InvalidMaxResults', 'The requested max results 0 must be between 1 and 50.' -- fixed text 'The requested max results ', ' must be between ', ' and ', '.'; variables are the value as sent and the operation's bounds. Emulator: 400, 'InvalidParameter', 'value 0 for MaxResults is less than required minimum 1' -- an emulator-authored sentence. Traces: ec2-describe-instance-connect-endpoints-max-results-range#task#4.

Cause 2 of 6: GetManagedPrefixListEntries with MaxResults=0. AWS: 400, 'InvalidMaxResults', 'The requested max results (0) is larger than limit (1000).'. Emulator: 'InvalidParameter' + 'value 0 for MaxResults is less than required minimum 1'. Traces: ec2-managed-prefix-list-entries-max-results-bounds#task#7.

Cause 3 of 6: DescribePrincipalIdFormat with MaxResults=0. AWS: 400, 'InvalidMaxResults', 'MaxResults should be in the range of 1 to 1000'. Emulator: the same 'InvalidParameter' body as above. Traces: ec2-principal-id-format-max-results-range#task#3.

Cause 4 of 6: DescribePublicIpv4Pools with MaxResults=0. AWS: 400, 'InvalidMaxResults', 'Value ( 0 ) for parameter maxResults is invalid. Expecting a value greater than or equal to 1.'. Emulator: the same 'InvalidParameter' body. Traces: ec2-public-ipv4-pool-describe-max-results-bounds#task#6.

Cause 5 of 6: DescribeLockedSnapshots with MaxResults below its floor. AWS: 400, Error.Code 'InvalidRequest', and it keeps the Smithy-style clause: "1 validation error detected: Value '4' at 'pageSize' failed to satisfy constraint: Member must have value greater than or equal to 5" -- note AWS names the member 'pageSize', not 'maxResults'. Emulator: 'InvalidMaxResults' + 'Value ( 4 ) for parameter maxResults is invalid. Expecting a value greater than or equal to 5.'. Traces: ec2-locked-snapshot-describe-page-size-bounds#task#8 (cluster of 2).

Cause 6 of 6: DescribeStoreImageTasks with MaxResults above its ceiling. AWS: 400, 'InvalidRequest', "The value for 'max-results' is not valid. Specify a value between 1 and 200.201" -- AWS names the parameter in its CLI form 'max-results'. Emulator: 'InvalidMaxResults' + the canned 'smaller than or equal to 200' sentence. Traces: ec2-store-image-tasks-page-size-bounds#task#3 (cluster of 2).

Why: taken with the companion issue, the emulator answers two canned pagination bodies regardless of operation, so NO operation's page-size refusal is reproduced faithfully: operations that should answer 'InvalidParameterValue' get 'InvalidMaxResults', and the four here that should answer 'InvalidMaxResults' or 'InvalidRequest' get 'InvalidParameter' or 'InvalidMaxResults' with the wrong text. A client cannot key on the code at all.

Fix: the ec2 crate's pagination-input validation -- the floor check currently emits a generic 'InvalidParameter' numeric-minimum message; each operation's page-size check must emit that operation's own code ('InvalidMaxResults' or 'InvalidRequest') and message template, including AWS's member naming ('pageSize', 'max-results').

## Evidence
Representative (ec2-describe-instance-connect-endpoints-max-results-range#task#4): expected 400 Code 'InvalidMaxResults' / Message 'The requested max results 0 must be between 1 and 50.'; actual 400 Code 'InvalidParameter' / Message 'value 0 for MaxResults is less than required minimum 1'. GetManagedPrefixListEntries, DescribePrincipalIdFormat and DescribePublicIpv4Pools return that identical emulator sentence against three different AWS sentences; DescribeLockedSnapshots expected Code 'InvalidRequest' with "...Value '4' at 'pageSize'..." and DescribeStoreImageTasks expected 'InvalidRequest' with "The value for 'max-results' is not valid. Specify a value between 1 and 200.201".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Fixture ec2-describe-instance-connect-endpoints-max-results-range, step task#4: DescribeInstanceConnectEndpoints with MaxResults=0.
3. Read $.Response.Errors.Error.Code / .Message from the 400 body.
4. Repeat for each fixture#step in trace_ids (three further floor cases and two page-size cases that AWS refuses as InvalidRequest).
