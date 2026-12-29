Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-refarch-s3ev-stack-lookup-from-bucket
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-refarch-s3ev-stack-lookup-from-bucket cloudformation-cfns3cnt-bucket-side-reverse-lookup cloudformation-cfns3cnt-deleted-bucket-stack-handles
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: s3|GetBucketTagging|2xx->4xx|$
Issue-Key: s3|GetBucketTagging|2xx->4xx|$.Tagging
Issue-Key: s3|GetBucketTagging|2xx->4xx|status
Issue-Key: s3|ListObjectsV2|4xx->2xx|$.Error
Issue-Key: s3|ListObjectsV2|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# s3: buckets provisioned by CloudFormation carry no aws:cloudformation tag set and survive stack deletion

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBucketTagging

## Description
3 causes. A bucket created as an AWS::S3::Bucket resource does not carry the stack-provenance tag set AWS attaches, so the bucket-side reverse lookup from a bucket back to its stack is impossible; and a bucket the stack deleted is still served as live. No open issue carries these replay keys.

Cause 1 of 3: GetBucketTagging on a stack-provisioned bucket answers 404 NoSuchTagSet instead of returning the stack-provenance tags.
AWS: recorded behavior — AWS attaches three reserved tags to every resource CloudFormation provisions, and for an S3 bucket they are readable through GetBucketTagging as a 200 with Tagging.TagSet.Tag containing Key 'aws:cloudformation:stack-id' with the stack's ARN, Key 'aws:cloudformation:stack-name' with the stack's name, and Key 'aws:cloudformation:logical-id' with the resource's logical id in the template, alongside any Tags the template declared (here 'team'). The Key strings are fixed; the Values come from the stack and the template. NoSuchTagSet ('The TagSet does not exist') is AWS's answer only for a bucket that genuinely has no tags.
Emulator: status 404 with Error {Code 'NoSuchTagSet', Message 'The TagSet does not exist', BucketName, RequestId, HostId}; a poll waiting for 200 gives up after 20 attempts.
Why: the documented way to answer 'which stack owns this bucket?' returns nothing, so every reverse-lookup and tag-based cost/ownership attribution over CloudFormation-managed buckets fails.
Fix: the AWS::S3::Bucket resource handler must write the aws:cloudformation:stack-id / stack-name / logical-id tags (plus the template's own Tags) into the bucket's tagging state at create time; the GetBucketTagging handler then reads them.
Traces: cloudformation-refarch-s3ev-stack-lookup-from-bucket#task#3.

Cause 2 of 3: the same omission on the bucket-side reverse-lookup fixture, where only the three reserved tags are expected.
AWS: 200 with Tagging.TagSet.Tag = the three aws:cloudformation:* entries for a bucket declared with no template Tags.
Emulator: status 404, the Tagging element absent.
Why: as Cause 1.
Fix: as Cause 1.
Traces: cloudformation-cfns3cnt-bucket-side-reverse-lookup#task#11.

Cause 3 of 3: ListObjectsV2 on a bucket the stack deleted answers 200 instead of NoSuchBucket.
AWS: once the stack that owned the bucket has deleted it, AWS answers ListObjectsV2 with 404 and Error {Code 'NoSuchBucket', Message 'The specified bucket does not exist', BucketName, RequestId, HostId} — fixed text 'The specified bucket does not exist', variable part the BucketName from the request.
Emulator: status 200 with no Error element — the bucket is still served as live after the stack deleted it.
Why: a client that checks for bucket absence to confirm teardown concludes the delete failed, and a later create of the same name behaves inconsistently; stale buckets accumulate.
Fix: the AWS::S3::Bucket delete handler must actually remove the bucket from S3 state, and ListObjectsV2 must refuse an absent bucket with NoSuchBucket.
Traces: cloudformation-cfns3cnt-deleted-bucket-stack-handles#task#17.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator.

Cause 1 — GetBucketTagging: status expected 200, got 404; $.Tagging missing (expected TagSet.Tag = [{'Key': 'aws:cloudformation:stack-id', 'Value': <stack ARN>}, {'Key': 'aws:cloudformation:stack-name', 'Value': <stack name>}, {'Key': 'aws:cloudformation:logical-id', 'Value': 'EventNotificationBucket'}, {'Key': 'team', 'Value': 'refarch-s3ev'}]); poll: status 404 not in [200] after 20 attempt(s); actual body {'Error': {'Code': 'NoSuchTagSet', 'Message': 'The TagSet does not exist', 'BucketName': ..., 'RequestId': ..., 'HostId': ...}}.

Cause 2 — GetBucketTagging: status expected 200, got 404; $.Tagging missing (expected TagSet.Tag = the aws:cloudformation:stack-id / stack-name / logical-id triple, logical id 'Reg').

Cause 3 — ListObjectsV2: status expected 404, got 200; $.Error missing (expected {'Code': 'NoSuchBucket', 'Message': 'The specified bucket does not exist', 'BucketName': <deleted bucket>, 'RequestId': ..., 'HostId': ...}).

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket (optionally with its own Tags) and wait for the resource to be created.
2. Call GetBucketTagging on the resulting bucket — observe 404 NoSuchTagSet instead of 200 with the aws:cloudformation:stack-id / stack-name / logical-id tags plus any template Tags.
3. DeleteStack and wait for DELETE_COMPLETE, then call ListObjectsV2 on the bucket the stack owned — observe 200 instead of 404 NoSuchBucket 'The specified bucket does not exist'.
4. Replay fixture cloudformation-refarch-s3ev-stack-lookup-from-bucket step task#3 plus the fixture#step bindings in trace_ids.
