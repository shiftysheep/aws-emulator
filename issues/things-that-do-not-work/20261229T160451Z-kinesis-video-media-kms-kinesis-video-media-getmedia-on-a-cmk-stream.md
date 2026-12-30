Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis-video-media__kms.get-media-without-kms-permission-on-stream-key-rejected
Issue-Key: kinesis-video-media__kms.get-media-without-kms-permission-on-stream-key-rejected|run#45|AssertionError|assert _error_tags(denied) == (_KMS_DENIED_ID, _KMS_DENIED_CODE), (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kinesisvideomedia#AWSAcuityInletService com.amazonaws.kms#TrentService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# kinesis-video-media: GetMedia on a CMK stream the caller cannot decrypt carries no KMS_KEY_ACCESS_DENIED error tags in the returned payload

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMedia

## Description
Cause 1 of 1: a GetMedia payload for a stream whose customer managed key the reader may not use omits the error tags that report the KMS denial.
AWS: recorded behavior only — when the key cannot be used to decrypt the fragments, the GetMedia payload carries the error id 4500 with the error code KMS_KEY_ACCESS_DENIED (the pair ('4500','KMS_KEY_ACCESS_DENIED') the check reads out of the returned stream), which is how a media client learns the read failed for a KMS reason rather than for lack of data.
Emulator: the payload carries neither tag — the pair reads (None, None) — so the denial is indistinguishable from an empty stream.
Why: KVS clients key their retry/alarm behavior off these in-band error tags; with them missing, a key-policy denial looks like a stream with no fragments and the client waits or reports no data instead of a permissions failure.
Fix: the GetMedia handler's payload construction (emit the error id/code tags when the stream's KMS key cannot be used).
Traces: kinesis-video-media__kms.get-media-without-kms-permission-on-stream-key-rejected

## Evidence
Expected: GetMedia payload error tags ('4500', 'KMS_KEY_ACCESS_DENIED').
Actual: (None, None) — harness: "GetMedia without kms:Decrypt carried error tags (None, None), expected ('4500', 'KMS_KEY_ACCESS_DENIED')".

## Steps to Reproduce
1. kms:CreateKey and create a Kinesis Video stream whose KmsKeyId is that key; put media into it.
2. Remove/deny kms:Decrypt for the reading principal on that key.
3. kinesis-video-media:GetMedia on the stream and read the payload's error id/code tags — both are absent instead of 4500 / KMS_KEY_ACCESS_DENIED.
