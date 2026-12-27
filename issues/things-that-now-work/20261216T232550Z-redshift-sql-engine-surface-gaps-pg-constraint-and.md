Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.redshift-sql-primary-key-and-unique-are-informational-duplicates-are-stored redshift.redshift-sql-varchar-declared-width-over-65535-rejected redshift.redshift-sql-create-user-password-under-eight-characters-rejected
Issue-Key: redshift.redshift-sql-primary-key-and-unique-are-informational-duplicates-are-stored|_query#4|AssertionError|assert ended["Status"] == "FINISHED", (
Issue-Key: redshift.redshift-sql-varchar-declared-width-over-65535-rejected|_query#4|AssertionError|assert ended["Status"] == "FINISHED", (
Issue-Key: redshift.redshift-sql-create-user-password-under-eight-characters-rejected|run#8|AssertionError|assert got == ("FAILED", "ERROR: password must contain at least 8 characters"), (
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# redshift SQL engine surface gaps: pg_constraint and information_schema.columns do not exist, and CREATE USER is a syntax error (3 causes)

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Three net-new causes, each a piece of the Redshift SQL surface the emulator's engine does not implement at all. Numbered below with their own failing check ids; all three must be closed.

Cause 1 of 3: the pg_constraint catalog relation does not exist.
  AWS: recorded behavior only — Redshift exposes the PostgreSQL system catalog pg_constraint, so SELECT contype::VARCHAR FROM pg_constraint ... runs and the statement ends Status=FINISHED with the constraint rows of the table (PRIMARY KEY and UNIQUE are informational in Redshift but are still catalogued).
  Emulator: the statement ends Status='FAILED' with Error 'ERROR: relation "pg_constraint" does not exist'.
  Why: any client that introspects declared constraints — migration tools, ORMs, schema diffing — gets a hard failure instead of a row set, so introspection cannot be exercised against the emulator at all.
  Fix: the SQL engine's system-catalog surface — register pg_constraint and populate it from the table definitions the engine already holds.
  Traces: redshift.redshift-sql-primary-key-and-unique-are-informational-duplicates-are-stored

Cause 2 of 3: the information_schema.columns view does not exist.
  AWS: recorded behavior only — Redshift exposes information_schema.columns, so SELECT character_maximum_length FROM information_schema.columns WHERE ... ends Status=FINISHED and reports each VARCHAR column's declared width.
  Emulator: the statement ends Status='FAILED' with Error 'ERROR: relation "information_schema.columns" does not exist'.
  Why: the standard, portable way to read a column's declared type and width is unavailable, so a client cannot confirm the schema it just created.
  Fix: the SQL engine's system-catalog surface — register the information_schema views (at minimum columns, with character_maximum_length) over the engine's own table metadata.
  Traces: redshift.redshift-sql-varchar-declared-width-over-65535-rejected

Cause 3 of 3: CREATE USER is not parsed — the statement fails as a syntax error instead of validating the password.
  AWS: recorded behavior only — Redshift accepts CREATE USER <name> PASSWORD '<secret>' and enforces the documented password rule; a password shorter than 8 characters ends the statement Status=FAILED with Error exactly "ERROR: password must contain at least 8 characters" (entirely fixed text, no values interpolated).
  Emulator: the statement ends Status='FAILED' with Error 'ERROR: syntax error at or near "USER"' — the grammar does not know CREATE USER at all, so the password rule is never reached.
  Why: a client cannot create database users at all, and one testing its password policy gets a parse error whose text and cause are unrelated to the rule it is checking. Note that the verdict is coincidentally FAILED, so a naive check on Status alone would mask this.
  Fix: the SQL engine's DDL grammar (CREATE USER / ALTER USER ... PASSWORD) and the password-length validation it must then apply.
  Traces: redshift.redshift-sql-create-user-password-under-eight-characters-rejected

## Evidence
Cause 1 — "AssertionError: statement must finish; it ended 'FAILED' with 'ERROR: relation \"pg_constraint\" does not exist'" (check_redshift_redshift_sql_primary_key_and_unique_are_informational_duplicates_are_stored.py lines 191/149).

Cause 2 — "AssertionError: statement must finish; it ended 'FAILED' with 'ERROR: relation \"information_schema.columns\" does not exist'" (check_redshift_redshift_sql_varchar_declared_width_over_65535_rejected.py lines 193/149).

Cause 3 — expected ('FAILED', 'ERROR: password must contain at least 8 characters'); actual ('FAILED', 'ERROR: syntax error at or near "USER"') (check_redshift_redshift_sql_create_user_password_under_eight_characters_rejected.py line 207).

## Steps to Reproduce
1. CreateCluster a single-node ra3 cluster and wait for available.
2. Via the Redshift Data API ExecuteStatement, run: SELECT contype::VARCHAR FROM pg_constraint WHERE conrelid = '<table>'::regclass — the emulator returns FAILED 'relation "pg_constraint" does not exist'.
3. Run: SELECT character_maximum_length FROM information_schema.columns WHERE table_name = '<table>' — the emulator returns FAILED 'relation "information_schema.columns" does not exist'.
4. Run: CREATE USER probeuser PASSWORD 'Abc123!' (7 characters) — the emulator returns FAILED 'ERROR: syntax error at or near "USER"' instead of the password-length refusal.
