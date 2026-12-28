Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op databrew__kms.update-recipe-job-to-sse-kms-seals-the-next-run-output-under-its-key
Issue-Key: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op|run#29|AssertionError|assert _RUN_ID.fullmatch(run_id), f"StartJobRun returned a run id of length {len(run_id)}"
Issue-Key: databrew__kms.update-recipe-job-to-sse-kms-seals-the-next-run-output-under-its-key|_run_and_read#23|AssertionError|assert re.fullmatch(r"db_[0-9a-f]+", run_id), f"RunId has an unexpected shape: {run_id!r}"
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew com.amazonaws.kms#TrentService
Issue-Commit: 8cc0625f5c17b83eddbc3d5a2e511f1a3c6ff779

# databrew: StartJobRun mints RunIds with a 'jr_' prefix instead of DataBrew's 'db_' prefix, so every client-side RunId shape check and every id echoed into run output fails

> _Note: this issue was identified against the code base at commit `8cc0625f5c17b83eddbc3d5a2e511f1a3c6ff779`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartJobRun

## Description
Cause 1 of 1: the run id AWS Glue DataBrew mints for a job run is rendered with the wrong fixed prefix.

AWS: StartJobRun returns `RunId` (shape `JobRunId`, `@length min 1 max 255`); the Smithy model states no `@pattern`, so this is recorded behavior only — a DataBrew `RunId`, for both PROFILE and RECIPE jobs, is the fixed literal `db_` followed by exactly 64 lowercase hexadecimal characters (total length 67). The same token is what `DescribeJobRun`/`ListJobRuns` report in `RunId` and what a profile run records as `jobRunId` inside the profile JSON it writes to S3. Only the 64 hex characters are a per-run value; the leading `db_` is fixed text and is part of the contract clients match on. Smithy: StartJobRun -> StartJobRunResponse.RunId : JobRunId (len 1..255), HTTP 200 POST /jobs/{Name}/startJobRun.

Emulator: StartJobRun answers HTTP 200 with a well-formed-looking but wrongly-prefixed id, e.g. `jr_d7ce8d11f34bb321693d7c30beb15bcbeaf0170d3738ce2b89e440835c8d5fbc` — the literal prefix is `jr_`, not `db_`. The hex body and the length (3 + 64 = 67) are right; only the fixed prefix diverges. The prefix is hard-coded in the service state: `services/service-com-amazonaws-databrew-awsgluedatabrew/src/state.rs` declares `const RUN_ID_PREFIX: &str = "jr_";` (~line 1429) and `ComAmazonawsDatabrewAwsgluedatabrewState::mint_run_id` (~line 1476) formats `{RUN_ID_PREFIX}{hex(32 random bytes)}`. Because the id is minted once and threaded everywhere, the wrong prefix also appears in `DescribeJobRun.RunId`, `ListJobRuns`, the echoed `StopJobRun.RunId`, and in the `jobRunId` field of the profile document the run writes to S3.

Why: a client that validates or parses a DataBrew run id (the documented/observed `db_<64 hex>` form), or that correlates the id in a run's S3 profile output with the id StartJobRun returned against that form, rejects every id this emulator hands out. Both replayed checks fail on exactly that assertion the moment the run id is received, so nothing downstream of StartJobRun (run polling, profile statistics, SSE-KMS output verification) is ever exercised — the divergence masks the rest of the data-plane behavior.

Fix: the run-id generator in this service's state — `RUN_ID_PREFIX` / `mint_run_id` in the DataBrew service state module. The constant must be DataBrew's `db_` prefix; the 64-lowercase-hex variable part and the collision redraw are already correct, and the StartJobRun handler itself needs no change since it serves whatever `mint_run_id` returns.

Traces: databrew.profile-job-run-statistics-land-in-s3-and-stop-after-finish-is-a-no-op (asserts `db_[0-9a-f]{64}`; fails "StartJobRun returned a run id of length 67") and databrew__kms.update-recipe-job-to-sse-kms-seals-the-next-run-output-under-its-key (asserts `db_[0-9a-f]+`; fails "RunId has an unexpected shape: 'jr_d7ce…5fbc'"). The second check is listed under the cross-service heading databrew__kms but its failing call is databrew StartJobRun, so it is the same cause and is listed here rather than filed twice.

## Evidence
Expected (real AWS DataBrew): StartJobRun -> HTTP 200, RunId matching the fixed prefix `db_` + 64 lowercase hex chars, e.g. `db_<64 hex>`; the same token reported by DescribeJobRun/ListJobRuns and written as `jobRunId` in the profile JSON.
Actual (emulator): StartJobRun -> HTTP 200, RunId `jr_` + 64 lowercase hex chars, e.g. `jr_d7ce8d11f34bb321693d7c30beb15bcbeaf0170d3738ce2b89e440835c8d5fbc` (length 67, wrong fixed prefix).
Failing assertions:
  check_databrew_profile_job_run_statistics_land_in_s3_and_stop_after_finish_is_a_no_op.py:181 — `assert _RUN_ID.fullmatch(run_id)` with `_RUN_ID = re.compile(r"db_[0-9a-f]{64}")` -> AssertionError: StartJobRun returned a run id of length 67
  check_databrew__kms_update_recipe_job_to_sse_kms_seals_the_next_run_output_under_its_key.py:89 — `assert re.fullmatch(r"db_[0-9a-f]+", run_id)` -> AssertionError: RunId has an unexpected shape: 'jr_d7ce8d11f34bb321693d7c30beb15bcbeaf0170d3738ce2b89e440835c8d5fbc'
Source: services/service-com-amazonaws-databrew-awsgluedatabrew/src/state.rs — `const RUN_ID_PREFIX: &str = "jr_";` (~line 1429), consumed by `mint_run_id` (~line 1476), called from services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs line 220. Note the comment above the constant asserts `jr_` is "the recorded one" — that is the defect; the recorded DataBrew form is `db_`.
Only the fixed prefix is a requirement here; the 64 hex characters are a per-run value and are not asserted literally.

## Steps to Reproduce
1. Create a dataset over an S3 CSV object (CreateDataset with S3InputDefinition).
2. Create a job over it — either CreateProfileJob with an S3 OutputLocation, or CreateRecipeJob with an S3 Output.
3. Call StartJobRun(Name=<job>).
4. Read `RunId` from the response: the emulator returns `jr_<64 lowercase hex>`; real DataBrew returns `db_<64 lowercase hex>`.
5. Match it against `^db_[0-9a-f]{64}$` — it fails on the prefix. The same wrong prefix is then visible in DescribeJobRun(Name=<job>, RunId=<id>).RunId, in ListJobRuns, and (for a profile job) in the `jobRunId` field of the JSON object the run writes under the profile prefix in S3.
