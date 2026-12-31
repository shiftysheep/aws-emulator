Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.evaluation-cancel-stops-a-running-recommendation-run glue.recommendation-cancel-stops-a-running-evaluation-run glue.data-quality-model-read-rejects-malformed-and-unissued-profile
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CancelDataQualityRulesetEvaluationRun|EntityNotFoundException
Issue-Key: glue|CancelDataQualityRuleRecommendationRun|EntityNotFoundException
Issue-Key: glue.data-quality-model-read-rejects-malformed-and-unissued-profile|run#36|AssertionError|assert message.startswith("No data profile found with profileId "), (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: ba540ab25a770bce8c57ae51b205c003e3ba3abe

# Glue data-quality run ids are looked up per run type, so CancelDataQualityRulesetEvaluationRun/CancelDataQualityRuleRecommendationRun refuse each other's runs; GetDataQualityModel's unissued-profile message is emulator-authored (2 causes)

> _Note: this issue was identified against the code base at commit `ba540ab25a770bce8c57ae51b205c003e3ba3abe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelDataQualityRulesetEvaluationRun

## Description
Two net-new root causes in the Glue data-quality surface. Both are refusals of calls the recording answers; neither is owned by an open issue (the replay reports all three checks unowned).

Cause 1 of 2: the two data-quality cancel operations resolve a RunId only inside their own run type, so each refuses a run id minted by the other, where AWS resolves any dq run id in the account and cancels it.
AWS: Smithy pins both CancelDataQualityRulesetEvaluationRun.RunId and CancelDataQualityRuleRecommendationRun.RunId to HashString (@required, @length 1..255, the broad printable pattern) — neither constrains the id to a run type — and both declare EntityNotFoundException and InvalidInputException (client, httpError 400). Recorded behavior only for the cross-type acceptance: CancelDataQualityRulesetEvaluationRun called with the RunId of a RUNNING rule-recommendation run answers HTTP 200 with an empty body, and the recommendation run then settles in STOPPED carrying no RecommendedRuleset; the symmetric call (CancelDataQualityRuleRecommendationRun on a running ruleset-evaluation run's id) behaves the same way. The run id space is one account-wide namespace of ids of the form dqrun- followed by 40 hex characters.
Emulator: answers HTTP 400 EntityNotFoundException with the message 'Cannot find Data Quality Run in account <account id> with id <run id>' — correct wording for an id that truly names no run, but served here for an id the service itself minted moments earlier and that the sibling Get operation resolves. The checks error out on that refusal before they can observe the run reaching STOPPED.
Why: a client that cancels a data-quality run through either endpoint (the usual pattern, since one code path drives both run kinds) gets a not-found for a live run, so the run is never stopped, keeps burning its workers until its own Timeout, and the caller's cleanup/abort path reports a nonexistent run instead of a cancelled one.
Fix: the run lookup shared by the two cancel handlers and the data-quality run state — resolve the RunId against the account's whole data-quality run registry rather than the per-type registry, and raise EntityNotFoundException only when no run of ANY type carries that id. Note that the account-wide message text itself was put in place by the open wire issue 20261225T063257Z-glue-partition-statistics-and-data-quality-reads-do.md (its Cause 3); that issue fixed the classification for a genuinely unknown id and does not cover this cross-type lookup.
Traces: glue.evaluation-cancel-stops-a-running-recommendation-run, glue.recommendation-cancel-stops-a-running-evaluation-run.

Cause 2 of 2: GetDataQualityModel with a well-formed but never-issued ProfileId refuses with an emulator-authored message.
AWS: Smithy: GetDataQualityModel.ProfileId targets HashString (@required, @length 1..255) and the operation declares EntityNotFoundException and InvalidInputException (client, httpError 400). Recorded behavior for the text: a ProfileId that satisfies the modeled constraints and carries the dqprofile- prefix but names no profile is refused 400 EntityNotFoundException with a message beginning 'No data profile found with profileId ' followed by the ProfileId taken verbatim from the request. Fixed text: 'No data profile found with profileId '; variable part: the request's ProfileId. (The neighbouring malformed-prefix class is already right: a statistic id passed as ProfileId answers InvalidInputException 'Invalid profileId format. Valid identifiers begin with dqprofile-'.)
Emulator: answers 400 EntityNotFoundException — the code and status are correct — with the message 'Unable to find Model Result', which names neither the profile nor the id that was looked up, and is not AWS's wording.
Why: the message is the only thing distinguishing an absent profile from an absent model under one shared error code, so a client cannot tell 'this profile was never issued' from 'this statistic has no model yet', and cannot log or surface which id failed.
Fix: GetDataQualityModel's profile lookup / refusal path — render AWS's sentence with the requested ProfileId.
Traces: glue.data-quality-model-read-rejects-malformed-and-unissued-profile.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1).

Cause 1, verdict=error on both checks:
- glue.evaluation-cancel-stops-a-running-recommendation-run — StartDataQualityRuleRecommendationRun returned RunId 'dqrun-29199aebb183b0c1ae14c292a687f4e5130d322f' (matching dqrun-[0-9a-f]{40}); the following CancelDataQualityRulesetEvaluationRun(RunId=<that id>) raised botocore.errorfactory.EntityNotFoundException: An error occurred (EntityNotFoundException) when calling the CancelDataQualityRulesetEvaluationRun operation: Cannot find Data Quality Run in account 000000000000 with id dqrun-29199aebb183b0c1ae14c292a687f4e5130d322f. The recording answers 200 and the recommendation run then settles STOPPED with no RecommendedRuleset.
- glue.recommendation-cancel-stops-a-running-evaluation-run — symmetric: CancelDataQualityRuleRecommendationRun on a running ruleset-evaluation run's id raised EntityNotFoundException: Cannot find Data Quality Run in account 000000000000 with id dqrun-aa1d88781525a04ff27889d2f362ef5e639b44f8.
(The account id and run ids are this run's values; the requirement is that a cancel resolves a run id minted by either start operation.)

Cause 2, verdict=mismatch:
- glue.data-quality-model-read-rejects-malformed-and-unissued-profile — after a SUCCEEDED evaluation run issued a real dqprofile- id and its RowCount model trained, GetDataQualityModel(ProfileId='dqprofile-000...0', StatisticId=<a real st- id>) answered EntityNotFoundException with message 'Unable to find Model Result'; the check requires a message starting 'No data profile found with profileId '. The malformed-ProfileId assertion immediately before it passed, so only the unissued-profile wording diverges.

## Steps to Reproduce
Cause 1:
1. Create a Glue database and an EXTERNAL_TABLE over an S3 CSV prefix with a role Glue can assume.
2. run_id = glue.start_data_quality_rule_recommendation_run(DataSource={'GlueTable': {...}}, Role=<role arn>, NumberOfWorkers=2, Timeout=20)['RunId'] — it matches dqrun-[0-9a-f]{40}.
3. While it is RUNNING, call glue.cancel_data_quality_ruleset_evaluation_run(RunId=run_id): AWS answers 200 and the run settles STOPPED; the emulator raises EntityNotFoundException 'Cannot find Data Quality Run in account <acct> with id <run_id>'.
4. Repeat the mirror image: start a ruleset evaluation run and cancel it with cancel_data_quality_rule_recommendation_run.

Cause 2:
1. Run a data-quality ruleset evaluation to SUCCEEDED and read ProfileId from GetDataQualityResult, plus a StatisticId from ListDataQualityStatistics.
2. Call glue.get_data_quality_model(ProfileId='dqprofile-' + '0'*<len of the real suffix>, StatisticId=<the real statistic id>) and read Error.Message — expected a message starting 'No data profile found with profileId ', got 'Unable to find Model Result'.
