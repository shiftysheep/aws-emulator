Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.redshift-sql-varchar-overflow-of-only-trailing-blanks-is-truncated-to-the-width redshift.copy-varchar-width-counts-bytes-and-multibyte-overflow-rejected
Issue-Key: redshift.redshift-sql-varchar-overflow-of-only-trailing-blanks-is-truncated-to-the-width|run#8|AssertionError|assert same == [(1,)], f"the three stored forms compare equal to 'ab'; counted {same!r}"
Issue-Key: redshift.copy-varchar-width-counts-bytes-and-multibyte-overflow-rejected|run#38|AssertionError|assert logged == want_log, f"stl_load_errors must hold {want_log!r}; got {logged!r}"
Issue-Finder-Service: com.amazonaws.redshiftdata#RedshiftData
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: ad55c7a809a75ded2d100045659dccc36ff6003d

# redshift SQL/COPY data-plane: VARCHAR comparison counts trailing blanks, and stl_load_errors.raw_field_value is not byte-dotted (2 causes)

> _Note: this issue was identified against the code base at commit `ad55c7a809a75ded2d100045659dccc36ff6003d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Two net-new causes in the Redshift data plane the emulator serves behind the Redshift Data API (the SQL engine and its COPY error logging). Numbered below with their own failing check ids; both must be closed. Neither is covered by the open issue 20261216T232550Z-redshift-sql-engine-surface-gaps-pg-constraint-and.md (missing pg_constraint / information_schema.columns / CREATE USER) nor by 20261216T232550Z-redshift-copy-an-invalid-utf8-row-is-logged.md (invalid-UTF8 err_reason and the 64 MB staging refusal) — those are different causes in the same area, and the two below are reached only after their checks' earlier assertions pass.

Cause 1 of 2: VARCHAR equality comparison does not ignore trailing blanks.
  AWS: Redshift documents (r_Character_types.html, "Significance of trailing blanks") that trailing blanks in VARCHAR values are insignificant when values are compared, so two VARCHAR values that differ only by a blank tail compare equal. The Smithy model says nothing about SQL semantics (recorded behavior only for the wire shape): with a row holding narrow VARCHAR(2)='ab', wide VARCHAR(4)='ab  ' and roomy VARCHAR(8)='ab    ', the statement SELECT COUNT(*) ... WHERE narrow = wide AND wide = roomy AND roomy = 'ab' finishes with a count of 1.
  Emulator: the same statement finishes with a count of 0 — the engine compares the stored bytes exactly, so a value padded with blanks never equals its unpadded form. The preceding assertion in the same check passes, so storage and width truncation are right; only the comparison is wrong.
  Why: a client whose predicates, joins or GROUP BY keys involve CHAR/VARCHAR values that were padded or truncated to different declared widths silently loses rows against the emulator that AWS would return. Nothing errors — the result set is simply wrong, which is the hardest class of divergence to notice.
  Fix: the SQL engine's comparison/equality semantics for the character types (and the predicates, joins and grouping built on them): strip the trailing-blank tail when comparing VARCHAR/CHAR operands rather than comparing raw bytes.
  Traces: redshift.redshift-sql-varchar-overflow-of-only-trailing-blanks-is-truncated-to-the-width

Cause 2 of 2: stl_load_errors.raw_field_value stores the field's characters verbatim instead of Redshift's byte-dotted rendering.
  AWS: recorded behavior only — when COPY refuses a field, stl_load_errors logs the offending field in raw_field_value with every byte outside ASCII rendered as a single '.' dot, so the logged text spells out the field's BYTE count, not its character count. For a field of four U+00E9 characters followed by 'a' loaded into VARCHAR(8), the row is err_code 1204, err_reason 'String length exceeds DDL length', line_number 1, colname 'val', raw_field_value '........a' (eight dots, one per UTF-8 byte of the four two-byte characters, then the ASCII 'a'). The fixed parts here are the dot-per-non-ASCII-byte rendering and the err_reason text; the dots' count and the surviving ASCII characters come from the request's own data.
  Emulator: the same row is logged with raw_field_value 'ééééa' — the characters as submitted, five characters instead of nine positions. err_code, err_reason, line_number and colname all match; only the raw field rendering diverges.
  Why: the whole purpose of raw_field_value for a 1204 'String length exceeds DDL length' error is to show the operator how many BYTES the field occupied against a byte-counted DDL width. A client (or a human) reading the emulator's log concludes the value was five bytes and that a VARCHAR(8) column should have held it, i.e. that the refusal was spurious.
  Fix: the COPY error-logging path that writes stl_load_errors rows — render raw_field_value byte-wise, substituting '.' for each byte >= 0x80, before storing it.
  Traces: redshift.copy-varchar-width-counts-bytes-and-multibyte-overflow-rejected

## Evidence
Cause 1 — check_redshift_redshift_sql_varchar_overflow_of_only_trailing_blanks_is_truncated_to_the_width.py line 203: 'AssertionError: the three stored forms compare equal to 'ab'; counted [(0,)]'. Expected [(1,)] from SELECT COUNT(*) FROM blank_tail WHERE narrow = wide AND wide = roomy AND roomy = 'ab'; the emulator answered [(0,)]. The earlier assertion (line ~195) that the 6-byte value 'ab    ' is stored as 'ab'/2 bytes, 'ab  '/4 bytes and 'ab    '/6 bytes in VARCHAR(2)/(4)/(8) passed, isolating the divergence to comparison.

Cause 2 — check_redshift_copy_varchar_width_counts_bytes_and_multibyte_overflow_rejected.py line 290: "AssertionError: stl_load_errors must hold [[1204, 'String length exceeds DDL length', 1, 'val', '........a']]; got [[1204, 'String length exceeds DDL length', 1, 'val', 'ééééa']]". All earlier assertions of that check passed: the 8-byte value loads whole (4 characters / 8 bytes), the 9-byte value fails COPY with "ERROR: Load into table 'width_overflows' failed.  Check 'stl_load_errors' system table for details.", the table is left empty, and err_code/err_reason/line_number/colname are correct.

## Steps to Reproduce
Cause 1:
1. CreateCluster a single-node cluster and wait for 'available'.
2. Via Redshift Data API ExecuteStatement: CREATE TABLE blank_tail (id INT NOT NULL, narrow VARCHAR(2), wide VARCHAR(4), roomy VARCHAR(8)).
3. INSERT INTO blank_tail VALUES (1, 'ab    ', 'ab    ', 'ab    ')  -- 'ab' plus four blanks.
4. SELECT COUNT(*) FROM blank_tail WHERE narrow = wide AND wide = roomy AND roomy = 'ab' -- AWS returns 1, the emulator returns 0.

Cause 2:
1. Stage an S3 object whose single field is four U+00E9 characters followed by 'a' (9 bytes, 5 characters).
2. CREATE TABLE width_overflows (val VARCHAR(8)) and COPY it from that prefix with an IAM_ROLE.
3. The COPY ends FAILED (correct). Then: SELECT err_code, TRIM(err_reason), line_number, TRIM(colname), TRIM(raw_field_value) FROM stl_load_errors WHERE TRIM(filename) LIKE '%/overflows/value.txt' -- AWS logs raw_field_value '........a'; the emulator logs 'ééééa'.
