Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-import-file-enrichment-job
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-import-file-enrichment-job
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: s3|GetObject|2xx->2xx|$
Issue-Key: s3|GetObject|2xx->2xx|$headers.x-amz-checksum-sha256
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 956b018af42ed8c79fc4f9ca3cdbd7cbbe5e1e1d

# s3 GetObject serves the mgn enrichment output with unpopulated rows, a mis-named NIC column and CRLF line endings

> _Note: this issue was identified against the code base at commit `956b018af42ed8c79fc4f9ca3cdbd7cbbe5e1e1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1 - the object served for the mgn import-file-enrichment output carries the wrong CSV payload, and its checksum header follows the wrong bytes (fixture mgn-import-file-enrichment-job, step task#5; the same read repeats at task#8).
AWS: Recorded behavior only - S3 GetObject returns the stored object bytes verbatim with HTTP 200 and, for an object stored with SHA-256, the base64 digest of those bytes in `x-amz-checksum-sha256` (Smithy: com.amazonaws.s3#GetObject -> GetObjectOutput.ChecksumSHA256, httpHeader x-amz-checksum-sha256; Body is a streaming blob returned as-is). The recorded enrichment output is a CSV whose header names one column per NIC-indexed attribute - including the per-address form `mgn:launch:nic:0:private-ip:0` (NIC index AND address index) beside `mgn:server:user-provided-id`, `launch:nic:0:remarks` and `mgn:launch:nic:0:subnet-id` - whose data rows echo the private IP supplied for each server in the import file, and whose remarks cell carries the subnet-resolution finding for that address: the fixed text `Unable to find a subnet that matches the private IP <ip>.` / `Check your subnet CIDR reservations.` / `For more information, see https://docs.aws.amazon.com/vpc/latest/userguide/subnet-sizing.html#subnet-sizing-ipv4.` where only `<ip>` is a value taken from the request (the subnet-id cell is empty precisely because no subnet matched). Records are terminated with LF (\n), and multi-line remarks are embedded inside the quoted field.
Emulator: serves 200 with a structurally different body - the header column is `mgn:launch:nic:0:private-ip` (the per-address `:0` suffix is dropped), every data cell after the user-provided-id is empty (no private IP echoed, no remarks text, no finding at all), and records are terminated with CRLF (\r\n) instead of LF. Because the body differs, the derived `x-amz-checksum-sha256` differs too (it matches the emulator's own wrong bytes, so the header itself is computed consistently - the defect is the content).
Why: the enrichment output file IS the product of the operation - a client downloads it to learn which rows failed network mapping and why. With empty cells it reads as "every server enriched cleanly", so the subnet-resolution failures are silently lost; with the NIC column renamed, a consumer that keys on `mgn:launch:nic:<n>:private-ip:<m>` finds no such column and drops the address entirely; and the CRLF terminators plus the changed bytes make every checksum/round-trip comparison against the job's reported checksum fail.
Fix: the mgn import-file-enrichment job's output writer - the component that renders the enrichment CSV and stores it to the target bucket - must emit the NIC-indexed per-address column name, carry each server's supplied private IP through to the output row, write the subnet-resolution finding into the remarks cell with AWS's fixed wording and the request's IP interpolated, and terminate records with LF; S3's GetObject then serves those bytes and the derived x-amz-checksum-sha256 follows.
Traces: mgn-import-file-enrichment-job#task#5, mgn-import-file-enrichment-job#task#8.

No existing open issue covers this: the open s3 issues concern the SigV4 'expecting us-east-1' region gate on CloudFormation-driven bucket creates (e.g. 20261227T133756Z-s3-5-net-new-causes...), CreateBucket request validation (20261227T171109Z) and CloudFormation bucket tagging (20261227T135645Z) - none touches the enrichment output object's content.

## Evidence
Replay cluster service=s3|GetObject|status=200->200 (affected_count 2: mgn-import-file-enrichment-job#task#5, mgn-import-file-enrichment-job#task#8).
Expected HTTP 200 / actual HTTP 200, body and checksum header diverge:
  $: value_mismatch
    expected: "mgn:server:user-provided-id","mgn:launch:nic:0:private-ip:0","launch:nic:0:remarks","mgn:launch:nic:0:subnet-id"\n"app-01","192.0.2.30","Unable to find a subnet that matches the private IP 192.0.2.30.\nCheck your subnet CIDR reservations.\nFor more information, see https://docs.aws.amazon.com/vpc/latest/userguide/subnet-sizing.html#subnet-sizing-ipv4.\n",""\n"app-02","198.51.100.40","Unable to find a subnet that matches the private IP 198.51.100.40.\n...",""\n
    actual:   "mgn:server:user-provided-id","mgn:launch:nic:0:private-ip","launch:nic:0:remarks","mgn:launch:nic:0:subnet-id"\r\n"app-01","","",""\r\n"app-02","","",""\r\n
  $headers.x-amz-checksum-sha256: value_mismatch (expected 'sem60YqZuMeR5/CukDztFiv5n5/NDlKWNS9rCj7JawI=', got '2WbFHo+HMvl4FPfjAHcVhD0Tncp1W1SOGNoOPBHowQ0=')
Fixed text of the remarks cell: "Unable to find a subnet that matches the private IP <ip>.", "Check your subnet CIDR reservations.", "For more information, see https://docs.aws.amazon.com/vpc/latest/userguide/subnet-sizing.html#subnet-sizing-ipv4."; variable parts: <ip> (the private IP from the import file) and the user-provided-id column value. The server ids, IP addresses and the digest above are this recording's values, not requirements.

## Steps to Reproduce
1. Replay fixture mgn-import-file-enrichment-job against the emulator (trace set simparity-wire-aws-v1).
2. Start an import-file-enrichment job whose import file supplies private IPs that match no subnet, and let it reach a terminal status.
3. GET the output object named by the job's s3BucketTarget (step task#5; repeated at task#8).
4. Observe the 200 body: the NIC column is named `mgn:launch:nic:0:private-ip` instead of `mgn:launch:nic:0:private-ip:0`, the private-ip/remarks/subnet-id cells are empty for every row instead of echoing the IP and carrying the subnet-resolution finding, and records end with \r\n instead of \n; x-amz-checksum-sha256 consequently differs from the digest the job reports in ListImportFileEnrichments.
