Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-automated-reasoning-policy-import-build-and-test-run
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-automated-reasoning-policy-import-build-and-test-run bedrock-automated-reasoning-scenarios-and-test-results
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestResult|2xx->2xx|$.testResult.aggregatedTestFindingsResult
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestResult|2xx->2xx|$.testResult.testFindings[*].valid
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestResult|2xx->2xx|$.testResult.testRunResult
Issue-Key: bedrock|GetAutomatedReasoningPolicyTestResult|2xx->2xx|$.testResult.testFindings[*].invalid
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: b49681a84b4b51157b23f41383eee6d54c2e4745

# GetAutomatedReasoningPolicyTestResult never evaluates the test case: every finding is noTranslations and every run FAILED

> _Note: this issue was identified against the code base at commit `b49681a84b4b51157b23f41383eee6d54c2e4745`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomatedReasoningPolicyTestResult

## Description
The emulator answers GetAutomatedReasoningPolicyTestResult with a constant, non-evaluated result: whatever the policy's rules and the test case's guardContent/expectedAggregatedFindingsResult are, it reports aggregatedTestFindingsResult=NO_TRANSLATION, a testFindings union member of noTranslations, and testRunResult=FAILED. The test-result read is therefore not derived from the built policy or from the test case at all. 2 causes, both on this operation, both after a policy has been built and a test case run:

Cause 1 of 2 — a test case whose claims are implied by the built policy rules is reported as untranslatable instead of valid.
AWS: Smithy: GetAutomatedReasoningPolicyTestResult output testResult -> AutomatedReasoningPolicyTestResult, with aggregatedTestFindingsResult: AutomatedReasoningCheckResult (enum values VALID, INVALID, SATISFIABLE, IMPOSSIBLE, TRANSLATION_AMBIGUOUS, TOO_COMPLEX, NO_TRANSLATION), testFindings: AutomatedReasoningCheckFindingList of the AutomatedReasoningCheckFinding union (members valid/invalid/satisfiable/impossible/translationAmbiguous/tooComplex/noTranslations), and testRunResult: AutomatedReasoningPolicyTestRunResult (PASSED|FAILED). AutomatedReasoningCheckValidFinding carries supportingRules, a AutomatedReasoningCheckRuleList of {id, policyVersionArn} naming 'the automated reasoning policy rules that support why this result is considered valid'; AutomatedReasoningPolicyTestCase carries expectedAggregatedFindingsResult, 'the expected result of the Automated Reasoning check for this test'. AWS runs the check against the policy built by the build workflow: where the guard content's claims are implied by the policy's rules it returns aggregatedTestFindingsResult=VALID with a testFindings[].valid finding whose supportingRules list the rule ids (and their policyVersionArn) of the built policy that imply the claims, and because that equals the test case's expectedAggregatedFindingsResult it sets testRunResult=PASSED. Recorded response for this step: 200 with aggregatedTestFindingsResult VALID, testFindings[0].valid.supportingRules naming a rule of the policy under test, testRunResult PASSED.
Emulator: 200, but aggregatedTestFindingsResult='NO_TRANSLATION', testFindings[0].valid absent (the union is populated with noTranslations instead), testRunResult='FAILED'.
Why: a client that imports a policy, builds it and runs its regression tests to gate a release sees every test case fail with 'nothing could be translated'. It cannot distinguish a genuinely untranslatable input from a passing one, never receives the supportingRules that explain which rules justified the claim, and a release gate keyed on testRunResult==PASSED never opens.
Fix: the GetAutomatedReasoningPolicyTestResult handler / the automated-reasoning test-run evaluation in the bedrock crate's state: the test run must evaluate the test case's guardContent against the rules of the built policy version and derive aggregatedTestFindingsResult, the matching testFindings union member (valid with supportingRules drawn from the policy's own rule ids and version ARN) and testRunResult (PASSED when the aggregated result equals the test case's expectedAggregatedFindingsResult, FAILED otherwise). It must not hard-code NO_TRANSLATION/noTranslations/FAILED.
Traces: bedrock-automated-reasoning-policy-import-build-and-test-run#task#6.

Cause 2 of 2 — a test case whose claims contradict a policy rule is reported as untranslatable instead of invalid, and the translation block is missing.
AWS: Smithy: AutomatedReasoningCheckFinding union member invalid -> AutomatedReasoningCheckInvalidFinding {translation, contradictingRules, logicWarning}, documented as 'Indicates that the claims are logically false and contradictory to the established rules or premises', with contradictingRules 'the automated reasoning policy rules that contradict the claims in the input' and translation -> AutomatedReasoningCheckTranslation carrying the claims/premises and a confidence. Where the guard content's claims contradict a rule of the built policy, AWS returns aggregatedTestFindingsResult=INVALID with testFindings[].invalid naming the contradicting rule id and its policyVersionArn plus the logical translation (claims with their logic and naturalLanguage renderings, premises, untranslatedClaims/untranslatedPremises and a confidence), and testRunResult=PASSED because INVALID is what the test case expected. Recorded response for this step: 200, aggregatedTestFindingsResult INVALID, testFindings[0].invalid with contradictingRules naming a rule of the policy under test and a translation of the asserted claims, testRunResult PASSED.
Emulator: 200, but aggregatedTestFindingsResult='NO_TRANSLATION', testFindings[0].invalid absent, testRunResult='FAILED' — the same constant answer as cause 1, which is why the two causes share a root.
Why: a client validating that its policy actually rejects a known-bad model output gets no contradicting rule and no translation, so it cannot show a reviewer which rule the content violated, and the scenario/test-result workflow reports a failing run for a policy that behaves correctly.
Fix: same component as cause 1 — the test-run evaluation must select the union member that corresponds to the derived check result (invalid -> contradictingRules + translation built from the test case's claims and the policy's rules) rather than always emitting noTranslations.
Traces: bedrock-automated-reasoning-scenarios-and-test-results#task#13.

Neither cause is covered by an existing open issue: 20261216T195316Z-bedrock-automated-reasoning-policies-build-workflow-validation-progression.md covers build-workflow validation, progression, ARN handling and delete semantics, and 20261217T070813Z-bedrock-response-bodies-are-not-derived-from-state.md covers pagination tokens, annotation hashes and the model catalog; neither carries this operation's replay key or the test-result evaluation.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up=true, bootstrap_signal=false).

Cause 1 — fixture bedrock-automated-reasoning-policy-import-build-and-test-run, step task#6, GetAutomatedReasoningPolicyTestResult, expected status 200 / actual 200:
  $.testResult.aggregatedTestFindingsResult: expected 'VALID', got 'NO_TRANSLATION'
  $.testResult.testFindings[0].valid: expected a valid finding carrying supportingRules (a rule id plus that rule's policyVersionArn for the policy under test), got None
  $.testResult.testRunResult: expected 'PASSED', got 'FAILED'

Cause 2 — fixture bedrock-automated-reasoning-scenarios-and-test-results, step task#13, GetAutomatedReasoningPolicyTestResult, expected status 200 / actual 200:
  $.testResult.aggregatedTestFindingsResult: expected 'INVALID', got 'NO_TRANSLATION'
  $.testResult.testFindings[0].invalid: expected an invalid finding carrying contradictingRules (a rule id plus that rule's policyVersionArn) and a translation block (claims with logic + naturalLanguage, premises, untranslatedClaims, untranslatedPremises, confidence), got None
  $.testResult.testRunResult: expected 'PASSED', got 'FAILED'

The concrete rule ids, policy ARNs and confidence values in the recordings are per-run values that fill the template; the requirement is the shape and the derivation: the aggregated result must come from checking the test case against the built policy, the populated union member must correspond to that result, and testRunResult must compare it to the test case's expectedAggregatedFindingsResult. Status 200 and the enum vocabularies (AutomatedReasoningCheckResult, AutomatedReasoningPolicyTestRunResult) are the model's.

## Steps to Reproduce
Cause 1: replay fixture bedrock-automated-reasoning-policy-import-build-and-test-run and stop at step task#6 — create/import an automated-reasoning policy, run its build workflow to completion, register a test case whose guardContent is implied by the built policy's rules with expectedAggregatedFindingsResult=VALID, start the test workflow, then GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/test-cases/{testCaseId}/test-results. Observe aggregatedTestFindingsResult=NO_TRANSLATION, no testFindings[0].valid and testRunResult=FAILED instead of VALID / a valid finding with supportingRules / PASSED.

Cause 2: replay fixture bedrock-automated-reasoning-scenarios-and-test-results and stop at step task#13 — same flow, but with a test case whose guardContent contradicts one of the policy's rules and expectedAggregatedFindingsResult=INVALID. Observe the identical constant answer (NO_TRANSLATION / noTranslations / FAILED) instead of INVALID / an invalid finding with contradictingRules and a translation / PASSED.

After the fix, re-replay both fixtures end to end; both steps must match.
