Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.copy-invalid-utf8-rejected-unless-acceptinvchars-replaces-it redshift.copy-loads-a-64000000-byte-record-and-refuses-a-64-mib-record
Issue-Key: redshift.copy-invalid-utf8-rejected-unless-acceptinvchars-replaces-it|run#38|AssertionError|assert logged == want_log, f"stl_load_errors must hold {want_log!r}; got {logged!r}"
Issue-Key: redshift|PutObject|413
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e
Issue-Resolution: PARTIAL — cause 1 (the invalid-UTF8 load error) is fixed and its replay key reports `fixed`; cause 2 (S3 `PutObject` answering 413 for a 64,000,000-byte body) stays still_failing and is blocked in the read-only core at `vendor/server/src/lib.rs:913` / `:993-1018` (see "Resolution" below)

# redshift COPY: an invalid-UTF8 row is logged as 'Input line contained no data', and a 64,000,000-byte record cannot be staged because S3 PutObject answers 413 (2 causes)

## Resolution — one cause fixed, one blocked in the core

* **Cause 1 (an invalid-UTF8 row logged as an empty line) — fixed.** `COPY` now reads each source
  object's BYTES and decodes every field from them
  (`src/state/copy_load/source_text.rs`), instead of handing the CSV reader a text decode whose
  failure made the whole record look like a record with no fields. A field whose bytes are not
  valid UTF-8 is rejected under err_code 1220 with the engine's reason naming the offending
  sequence in hexadecimal and which of the four ways the bytes fail UTF-8, against the target
  column the field maps onto (`src/state/copy_load.rs::row`). `ACCEPTINVCHARS [AS]
  ['replacement_char']` is now read (`src/state/warehouse_statements.rs::copy_option`) and loads
  the row with one replacement character per invalid sequence, logging each replaced field in the
  `STL_REPLACEMENTS` system table (`src/state/system_tables.rs`), which this engine did not serve
  before. Suites `tests/all/copy_source_encoding.rs` and the unit table in
  `src/state/copy_load/source_text.rs` carry the rows.
* **Cause 2 (a 64,000,000-byte `PutObject` answered 413) — NOT fixed, blocked in `vendor/`.** The
  refusal is produced by the core before any service sees the request: `read_production_body` /
  `refused_unread` in `vendor/server/src/lib.rs:993-1018` answer
  `http::StatusCode::PAYLOAD_TOO_LARGE` for every body above the private
  `const MAX_PRODUCTION_BODY_BYTES = 16 * 1024 * 1024` (`vendor/server/src/lib.rs:913`), which has
  no per-service override. `vendor/` is read-only, so no edit under `services/` can raise the cap
  or change the shape of that refusal, and Amazon S3's own `PutObject` handler never runs for such
  a body. **Required core change:** raise that cap above the largest single-object write the
  emulated services publish (Amazon S3's own single-PUT limit is 5 GiB), and/or expose the cap and
  its response writer per service so an over-cap write is refused with the service's modelled
  error. The same core cap is already on record as a blocker in
  `issues/things-that-do-not-work/20261118T090000Z-s3-2-causes-left-open-a-32-mib-putobject-and-the-v1-metadata-table-sentence.md`
  (cause 1) and in `issues/things-that-now-work/20261216T114935Z-dynamodb-3-net-new-causes-the-16-mib.md`.

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Two net-new causes on the COPY ingest path. Numbered below with their own failing check ids; both must be closed.

Cause 1 of 2: a row whose bytes are not valid UTF-8 is logged in stl_load_errors as an empty-line error rather than a UTF-8 error.
  AWS: recorded behavior only — a COPY of a row containing a bad UTF-8 byte sequence (without ACCEPTINVCHARS) fails and writes one stl_load_errors row whose err_code is 1220 and whose err_reason is "String contains invalid or unsupported UTF8 codepoints. Bad UTF8 hex sequence: <hex> (error <n>)". The fixed text is "String contains invalid or unsupported UTF8 codepoints. Bad UTF8 hex sequence: " and " (error " / ")"; the variable parts are the offending byte sequence in hex and the error ordinal, both taken from the staged data. The row also names the failing line number and the column ("val") taken from the target table.
  Emulator: the single logged row is err_code 1211 with err_reason 'Input line contained no data', line 1, and an EMPTY column name. Replay detail: expected [[1220, 'String contains invalid or unsupported UTF8 codepoints. Bad UTF8 hex sequence: ff (error 1)', 1, 'val']]; got [[1211, 'Input line contained no data', 1, '']].
  Why: a client diagnosing a failed load reads a completely wrong cause — it is told the line was empty, so it will look for a delimiter/blank-line problem rather than an encoding problem, and it cannot discover which column or which byte sequence was at fault. It also cannot distinguish this case from the ACCEPTINVCHARS path the same check exercises.
  Fix: the COPY loader's row decoder and the stl_load_errors writer — classify an invalid UTF-8 sequence as err_code 1220 with the UTF-8 reason text, and record the target column name.
  Traces: redshift.copy-invalid-utf8-rejected-unless-acceptinvchars-replaces-it

Cause 2 of 2: staging the record COPY must accept is impossible — S3 PutObject refuses the object with HTTP 413.
  AWS: recorded behavior only — Redshift documents a 64,000,000-byte (decimal 64 MB) single-record limit, so the check stages one 64,000,000-byte object and then a 64 MiB (67,108,864-byte) object to S3 to prove COPY loads the first and refuses the second. S3 PutObject accepts both (S3's single-PUT limit is 5 GiB) and answers 200 with an ETag.
  Emulator: PutObject answers HTTP 413 'Request Entity Too Large'. Replay detail: botocore.exceptions.ClientError: An error occurred (413) when calling the PutObject operation: Request Entity Too Large. The check errors before COPY is ever reached, so the emulator's 64 MB record limit is wholly unexercised.
  Why: no client can store an object of the size real S3 accepts, so any large-object workflow (loads, backups, media) is blocked outright; the 413 is also not an AWS error shape — S3 refuses an oversize single PUT with EntityTooLarge, not a bare 413.
  Fix: the S3 PutObject request-body size limit in the emulator's HTTP layer/handler — it must not cap a single PUT below S3's own limit, and any refusal must be S3's modeled error rather than a bare 413.
  Traces: redshift.copy-loads-a-64000000-byte-record-and-refuses-a-64-mib-record

## Evidence
Cause 1 — "AssertionError: stl_load_errors must hold [[1220, 'String contains invalid or unsupported UTF8 codepoints. Bad UTF8 hex sequence: ff (error 1)', 1, 'val']]; got [[1211, 'Input line contained no data', 1, '']]" (check_redshift_copy_invalid_utf8_rejected_unless_acceptinvchars_replaces_it.py line 286).

Cause 2 — "botocore.exceptions.ClientError: An error occurred (413) when calling the PutObject operation: Request Entity Too Large" while staging the 64,000,000-byte record; the check aborts before any COPY runs.

## Steps to Reproduce
1. CreateCluster a single-node ra3 cluster, wait for available, and create a target table with a VARCHAR column named val.
2. Stage an object to S3 whose single row contains a bare 0xff byte, then COPY it (no ACCEPTINVCHARS) and read stl_load_errors — the emulator logs err_code 1211 'Input line contained no data' with no column name instead of 1220 with the UTF-8 reason.
3. Call PutObject with a 64,000,000-byte body — the emulator answers HTTP 413 'Request Entity Too Large' instead of accepting the object, so the 64 MB single-record COPY limit can never be reached.
