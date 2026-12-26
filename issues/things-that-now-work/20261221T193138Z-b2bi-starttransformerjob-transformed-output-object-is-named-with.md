Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: b2bi.start-transformer-job-input-key-names-prefix-rejected
Issue-Shape-Id: com.amazonaws.b2bi#B2BI
Issue-Key: b2bi.start-transformer-job-input-key-names-prefix-rejected|run#28|AssertionError|assert not stray, f"output keys not named after the input document under {_OUT!r}: {stray!r}"
Issue-Finder-Service: com.amazonaws.b2bi#B2BI
Issue-Trace-Services: com.amazonaws.b2bi#B2BI
Issue-Commit: 081714e7eaa228ebc8212b7c804ceeadc65b12e1

# b2bi StartTransformerJob: transformed output object is named with an opaque hex token instead of <input file name>.<timestamp>.<format>

> _Note: this issue was identified against the code base at commit `081714e7eaa228ebc8212b7c804ceeadc65b12e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTransformerJob

## Description
Cause 1 of 1: a succeeded transformer job writes its transformed document under a generated opaque name, so the output object is not named after the input document it was converted from.

AWS: recorded behavior only — the Smithy model constrains neither the output key nor its shape (StartTransformerJob input `inputFile`/`outputLocation` are both @required S3Location; GetTransformerJob output `outputFiles` is an S3LocationList with no naming trait), so the requirement is the recorded naming rule: a succeeded job names the transformed object `<input file name>.<UTC timestamp with milliseconds>.<output format>` — the LAST PATH SEGMENT of the request's `inputFile.key`, then a `yyyy-MM-ddTHH:mm:ss.SSSZ` stamp, then the output-format suffix (`json` for a JSONATA mapping) — all written under the job's `outputLocation.key` prefix. The file-name segment and the stamp are variable parts taken from the request and from the service clock; the dot separators and the format suffix are the fixed shape. The same key is what GetTransformerJob reports back in `outputFiles[].key`.

Emulator: GetTransformerJob reports an output key consisting of the `outputLocation` prefix plus a bare ~24-hex-character token plus `.json` — the input document's name and the timestamp segment are absent entirely. One replay of a job whose `inputFile.key` was `drop/2024-02/order-5120.x12` and whose `outputLocation.key` was `parsed/` reported `parsed/ae908e9e4b9a9ca1769963706.json` instead of a key beginning `parsed/order-5120.x12.` (the hex value itself is per-run; the SHAPE — no input name, no timestamp — is the defect).

Why: a consumer that correlates a delivered output object back to the interchange it was converted from, or that sorts deliveries by the timestamp embedded in the key, can do neither; every output object is an unattributable opaque blob.

Fix: the transformer-job runner's output-key construction (it must derive the key from the request's `inputFile.key` basename, the job's completion timestamp and the transformer's output format, rather than minting a random token), and the `outputFiles` value GetTransformerJob serializes from it.

NOTE: this is the same root cause as Cause 2 of the open issue 20261217T035410Z-b2bi-s3-b2bi-3-net-new-causes-starttransformerjob-validation-message.md (filed under service `b2bi__s3`); the suite did not mark this check as owned by it, so it is filed here under service `b2bi` with its own failing check id. Fixing the output-key construction should close both.

Traces: b2bi.start-transformer-job-input-key-names-prefix-rejected (the check's earlier assertions — the ValidationException refusal of a folder-shaped `inputFile` key, and the job on the real document reaching `succeeded` — all passed; it fails only on the output name).

## Evidence
Check b2bi.start-transformer-job-input-key-names-prefix-rejected, final assertion:

  assert not stray, f"output keys not named after the input document under {_OUT!r}: {stray!r}"
  AssertionError: output keys not named after the input document under 'parsed/': ['parsed/ae908e9e4b9a9ca1769963706.json']

Expected: every key in GetTransformerJob's `outputFiles` starts with `parsed/order-5120.x12.` (i.e. `<outputLocation key><input basename>.<yyyy-MM-ddTHH:mm:ss.SSSZ>.json`), given `inputFile.key = drop/2024-02/order-5120.x12` and `outputLocation.key = parsed/`.
Actual: `parsed/ae908e9e4b9a9ca1769963706.json` — a 24-hex-character token with no input basename and no timestamp segment.

The job itself succeeded (status `succeeded`) and the object exists in the bucket, so the divergence is purely in how the output key is composed.

## Steps to Reproduce
1. Create an S3 bucket and put one X12 4010 850 interchange at `drop/2024-02/order-5120.x12`.
2. CreateTransformer with inputConversion {fromFormat: X12, formatOptions.x12: {transactionSet: X12_850, version: VERSION_4010}} and mapping {templateLanguage: JSONATA, template: "$"}; then UpdateTransformer status=active.
3. StartTransformerJob with inputFile={bucketName, key: 'drop/2024-02/order-5120.x12'}, outputLocation={bucketName, key: 'parsed/'}, transformerId=<tr-...>.
4. Poll GetTransformerJob until status == 'succeeded' and read `outputFiles[].key`.
5. Observe the key is `parsed/<24 hex chars>.json` rather than `parsed/order-5120.x12.<yyyy-MM-ddTHH:mm:ss.SSSZ>.json`. Listing `parsed/` in S3 shows the same opaque name.
