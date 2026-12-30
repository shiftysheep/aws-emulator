Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-import-file-enrichment-job
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-import-file-enrichment-job
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: s3|GetObject|2xx->2xx|$
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-checksum-sha256
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 2a51506d5e1e8e85d4184575135dc902cb94393a

# s3 GetObject serves the MGN enrichment CSV with the raw private IP instead of the reset placeholder, and the sha256 checksum follows

> _Note: this issue was identified against the code base at commit `2a51506d5e1e8e85d4184575135dc902cb94393a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1 - the object body returned for the MGN import-file-enrichment output differs from the recorded object, and the checksum header reported for it diverges with it.
AWS: recorded behavior only (the enrichment CSV's content is not described by the S3 Smithy model; GetObject returns the stored bytes and, when checksum mode is requested, x-amz-checksum-sha256 computed over exactly those bytes). The recorded object is a CSV whose header row is 'mgn:server:user-provided-id','mgn:launch:nic:0:private-ip:0','launch:nic:0:remarks','mgn:launch:nic:0:subnet-id'. For every row whose remarks column reports that no subnet matches the requested private IP, the private-ip column of the enriched output holds the fixed placeholder token '[RESET_VALUE]' - the enrichment clears the unusable value rather than echoing it back. The variable parts of a row are the server's user-provided id and the IP quoted inside the remarks sentence, both taken from the submitted import file; the placeholder itself and the remarks sentence ('Unable to find a subnet that matches the private IP <ip>.', 'Check your subnet CIDR reservations.', the docs URL) are fixed text. The recording's '192.0.2.30'/'198.51.100.40' and its base64 digest fill that template for one run and are not the requirement; the requirement is that the digest is the sha256 of whatever bytes are served.
Emulator: serves a body in which the private-ip column still carries the original, rejected IP (e.g. '192.0.2.30' where the recording has '[RESET_VALUE]'), so the reset step of enrichment is not applied. Because the bytes differ, the x-amz-checksum-sha256 header it returns differs from the recorded digest too - the header is self-consistent with the wrong body, so it is a consequence of the body defect, not a second one.
Why: the enriched file is the artifact an operator downloads and re-imports; a client reading it sees the same unusable private IP it submitted instead of a cleared field, so the follow-up import repeats the failure, and any consumer that diffs or checksums the published artifact against the one MGN reports cannot reconcile them.
Fix: the enrichment-output generation that writes this object into S3 state (the MGN import-file-enrichment job's CSV writer) must substitute the '[RESET_VALUE]' placeholder in the private-ip column for every row whose remarks record an unmatched subnet; the S3 GetObject path then serves the corrected bytes and its sha256 header follows automatically.
Traces: mgn-import-file-enrichment-job#task#8.

Related but not covering: the open issue 'mgn ListImportFileEnrichments omits statusDetails and reports a truncated checksum hash' owns the ListImportFileEnrichments divergences in the same fixture (steps task#4 and task#7); this divergence is on the s3 GetObject of the enrichment artifact itself and is not covered by it.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture mgn-import-file-enrichment-job, step task#8 (s3 GetObject), status 200 both sides:

  $: value_mismatch - expected row '"app-01","[RESET_VALUE]","Unable to find a subnet that matches the private IP 192.0.2.30.\nCheck your subnet CIDR reservations.\nFor more information, see https://docs.aws.amazon.com/vpc/latest/userguide/subnet-sizing.html#subnet-sizing-ipv4.\n",""', got '"app-01","192.0.2.30","Unable to find a subnet that matches the private IP 192.0.2.30.\n..."' (same divergence on the app-02 / 198.51.100.40 row)
  $headers.x-amz-checksum-sha256: value_mismatch - expected '221wG3/9alNyy6qd/sB609g/6gzxaQc8ctdxlQgSKTE=', got 'sem60YqZuMeR5/CukDztFiv5n5/NDlKWNS9rCj7JawI=' (digest of the divergent body)

The header row and the remarks text match exactly; the only content divergence is the private-ip column, which the recording resets and the emulator echoes.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Replay fixture mgn-import-file-enrichment-job through step task#8: run the MGN import-file enrichment job over an import file whose server rows carry private IPs that match no subnet, then GET the enrichment output object from S3 with checksum mode enabled.
4. Expect the private-ip column of each unmatched row to read '[RESET_VALUE]' and x-amz-checksum-sha256 to be the sha256 of that body; observe the submitted IP echoed in that column and a digest that differs accordingly.
