Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-flow-log-athena-integration-template
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-flow-log-athena-integration-template
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents.Key
Issue-Related: 20261117T042544Z-s3-listobjectsv2-reports-checksumalgorithm-crc32-for-a-firehose.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 105e7e79d0f8ad9edb876ce942240b732ad60ce6

# s3 ListObjectsV2 reports CRC64NVME and the wrong template object key

> _Note: this issue was identified against the code base at commit `105e7e79d0f8ad9edb876ce942240b732ad60ce6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
ONE net-new cause for this service: the ListObjectsV2 listing of the bucket the EC2 flow-logs integration template was written into diverges in two members of the same Contents entry. Replay reports stub_path empty and owned_by empty for this cluster, so it is not carried by any open issue — note in particular 20261117T042544Z-s3-listobjectsv2-reports-checksumalgorithm-crc32-for-a-firehose.md, which is the MIRROR IMAGE of the checksum half of this divergence (there the emulator answered CRC32 where AWS recorded CRC64NVME; here it answers CRC64NVME where AWS recorded CRC32), i.e. the algorithm is being chosen by a fixed default rather than by how the object was written.

Cause 1 of 1: ListObjectsV2 Contents.ChecksumAlgorithm (and Contents.Key) for a service-written object (fixture ec2-flow-log-athena-integration-template, step task#6).
AWS: recorded behavior only. Smithy: ListObjectsV2 output Contents is a list of Object, whose ChecksumAlgorithm is a list of ChecksumAlgorithm enum values and whose Key is an ObjectKey string; the model fixes neither which algorithm a given object carries nor the key a service-written object gets. The recorded listing of the destination bucket reports exactly one object, with Key 'templates/VPCFlowLogsIntegrationTemplate_<flow-log-id>_<EEE MMM d HH:mm:ss UTC yyyy>.yml' and ChecksumAlgorithm 'CRC32' — the algorithm that was actually used to checksum that upload, not a service-wide default.
Emulator: answers 200 and lists one object whose ChecksumAlgorithm is 'CRC64NVME' and whose Key carries a compact ISO-8601 timestamp segment instead of AWS's form.
Why: a client that reads Contents.ChecksumAlgorithm to decide which x-amz-checksum-* header to request on the subsequent GetObject, or to verify an object it did not upload, asks for an algorithm the object was never checksummed with; and a client that locates the generated template by the documented key cannot find it in the listing.
Fix: two components. (a) The checksum half belongs in the S3 object store / ListObjectsV2 projection: the algorithm reported for an object must be the one recorded when that object was written (including objects written by other emulated services), not a constant default — services/service-com-amazonaws-s3-amazons3/src/ops/list_objects_v2.rs and the object record it reads. (b) The Key half is a consequence of the EC2 defect filed separately as 'ec2 service-generated template key timestamp and status-check id formats diverge' (fixture ec2-flow-log-athena-integration-template#task#5): the EC2 handler writes the object under a key whose timestamp segment is formatted wrongly, and this listing merely reports it. Fixing (b) alone will NOT make this step pass; the ChecksumAlgorithm must be corrected too. The object's own bucket name, host and instant are per-run values and are not requirements.
Traces: ec2-flow-log-athena-integration-template#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 82.1%); cluster service=s3, operation ListObjectsV2, verdict=mismatch, status 200 vs 200, stub_path empty, owned_by empty.

fixture ec2-flow-log-athena-integration-template, step task#6:
  $.ListBucketResult.Contents.Key: value_mismatch
    expected 'templates/VPCFlowLogsIntegrationTemplate_fl-00000000000000098_Mon Nov 30 21:31:27 UTC 2026.yml'
    got      'templates/VPCFlowLogsIntegrationTemplate_fl-00000000000000098_20261223T072232Z.yml'
  $.ListBucketResult.Contents.ChecksumAlgorithm: value_mismatch (expected 'CRC32', got 'CRC64NVME')

In the Key, the fixed text is 'templates/VPCFlowLogsIntegrationTemplate_', '_' and '.yml'; the flow log id and the generation instant are values taken from the request and the emulator's state, and only the instant's RENDERING diverges ('EEE MMM d HH:mm:ss UTC yyyy' vs 'yyyyMMddTHHmmssZ'). The ChecksumAlgorithm divergence is independent of the key and does not depend on any per-run value.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture ec2-flow-log-athena-integration-template through step task#6: the fixture creates a flow log, calls GetFlowLogsIntegrationTemplate (which writes the generated CloudFormation template object into the configured S3 bucket), then calls ListObjectsV2 on that bucket with the 'templates/' prefix.
3. Compare the single ListBucketResult.Contents entry with the recorded response: ChecksumAlgorithm is CRC64NVME instead of CRC32, and Key carries '20261223T072232Z' instead of AWS's 'Mon Nov 30 21:31:27 UTC 2026' timestamp rendering.
