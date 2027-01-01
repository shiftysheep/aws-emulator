Issue-Source: trace-sweep-divergence
Issue-Trace: guardduty-tagging-created-with-tags
Issue-Step: setup#4
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: guardduty-tagging-created-with-tags guardduty-tagging-round-trip
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty|GetInvestigation|2xx->2xx|$.investigation.summary
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: 0292265cc2e9294f6c5beac027099d5c90ca8aa7

# guardduty: GetInvestigation serves a text Summary whose shape diverges from the recorded GuardDuty summary

> _Note: this issue was identified against the code base at commit `0292265cc2e9294f6c5beac027099d5c90ca8aa7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInvestigation

## Description
One cause.

Cause 1 of 1 - the text Summary GetInvestigation serves for a COMPLETED investigation does not have the shape GuardDuty's summary has: the emulator synthesizes a multi-paragraph narrative that reads out the STRUCTURED projection's enum members in prose.
  AWS: recorded behavior only for the text itself. Smithy: GetInvestigation (GET /detector/{DetectorId}/investigation/{InvestigationId}, success 200, query member SummaryFormat of enum STRING|STRUCTURED) returns Investigation (jsonName 'investigation'); Investigation$Summary (jsonName 'summary', target InvestigationSummaryText, @length 0..262144) is documented as "A summary of the investigation results as text, up to 262,144 characters. Returned only when the investigation status is COMPLETED. When you set SummaryFormat to STRUCTURED, the summary is returned in SummaryData instead". The model constrains only the member's type and length, and the recorded prose is non-deterministic, so the corpus pins the field's SHAPE rather than its literal text (expected '<shaped-not-asserted>'); the recording is what states what that shape is. The status for this step is HTTP 200 and no error is involved - only the value of $.investigation.summary diverges.
  Emulator: HTTP 200, but $.investigation.summary fails the recorded shape assertion. The served value is a five-paragraph generated narrative: an opening sentence naming the account and Region and quoting the trigger prompt back ('GuardDuty investigated the findings of account <accountId> in the <region> Region, in answer to the request "<triggerPrompt>".'), a findings-count paragraph, a resource-implication paragraph, a risk paragraph restating RiskLevel/Confidence/Risk, and a recommendations paragraph that flattens the structured recommendation fields into sentences ('The priority of this action is STRATEGIC. Its category is ENABLE_PROTECTION.'). The account id, Region and prompt in that text are values taken from the request and from state and are NOT part of any requirement; what diverges is the template itself - the emulator emits the STRUCTURED projection's enum member names (priority/category) and its own narrative scaffolding inside the STRING projection, which is the format documented to carry the text report alone.
  Hypothesis: the text Summary is built by stringifying the same analysis record the structured SummaryData projection is built from, rather than being its own text report, which is why enum member names and per-recommendation fields appear in prose.
  Why: a client that surfaces the investigation summary to an operator, or that parses it for the assessment, is shown emulator-shaped prose rather than a GuardDuty-shaped summary, so console-style renderings and any text post-processing developed against the emulator behave differently against AWS. The divergence is confined to an informational text member - no status, error code or structural member is affected - hence LOW.
  Fix: the investigation analysis summary-text builder in the guardduty service crate's state (the `summary` the analysis record carries, produced when the pass ends in `InvestigationAnalysis::of_evidence` and read back unchanged by the GetInvestigation handler) - the text projection must be generated as GuardDuty's text report, not as a prose rendering of the structured summary's members.
  Traces: guardduty-tagging-created-with-tags#setup#4 (cluster also covers guardduty-tagging-round-trip#setup#4).

## Evidence
Replay of trace set simparity-wire-aws-v1: 88 fixtures, 562 steps, 555 passed, 7 mismatched, score 98.8%.

Fixture guardduty-tagging-created-with-tags, step setup#4, operation GetInvestigation, verdict mismatch, expected_status 200, actual_status 200 (affected_count 2; cluster also covers guardduty-tagging-round-trip#setup#4).
  divergence_key: service=guardduty|GetInvestigation|status=200->200|keys=$.investigation.summary
  $.investigation.summary: value_mismatch (expected '<shaped-not-asserted>', got:)
    'GuardDuty investigated the findings of account 000000000000 in the us-west-2 Region, in answer to the request "Analyze findings in my account".\n\nThe investigation analysed no findings: GuardDuty had produced none for the subject over the window the pass queried.\n\nNo resource was implicated: the investigation analysed no findings, so there was nothing for them to affect.\n\nGuardDuty assessed the activity as Info risk with Unknown confidence: No findings available to investigate. No GuardDuty findings had been produced for this account and Region when the investigation ran, so no threat activity could be assessed and the risk is Info.\n\nGuardDuty recommends the following. Keep GuardDuty enabled so later activity is analysed. The pass read no findings, so there is nothing to respond to; coverage is what makes later activity analysable. The priority of this action is STRATEGIC. Its category is ENABLE_PROTECTION.'
  (The account id 000000000000, the Region us-west-2 and the quoted prompt are per-environment values filling the template, not requirements; the template is what diverges.)

Every other member of the response matched - the divergence is limited to $.investigation.summary; no status, error code, header or structural member differs.

Model evidence (services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json): GetInvestigation input {DetectorId (httpLabel, len 1..300), InvestigationId (httpLabel, len 1..64, pattern ^[a-fA-F0-9\-]+$), SummaryFormat (httpQuery 'summaryFormat', enum STRING|STRUCTURED)}; output Investigation (jsonName 'investigation'); Investigation$Summary jsonName 'summary', target InvestigationSummaryText, length 0..262144, doc "Returned only when the investigation status is COMPLETED. When you set SummaryFormat to STRUCTURED, the summary is returned in SummaryData instead"; Investigation$SummaryData doc "GuardDuty returns this field only when you set SummaryFormat to STRUCTURED ... When this field is returned, Summary isn't returned". The model places no constraint on the text's wording, so the recording is the only statement of its shape.

Code evidence: services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/get_investigation.rs:265-268 serves `analysis.summary` verbatim for the non-STRUCTURED format; services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state/investigations.rs:460-466 is where that summary is produced, once, when the pass settles (`InvestigationAnalysis::of_evidence(&covered, &scope, &self.trigger_prompt, &self.triggered_by, &self.region)`) - the same call that produces the structured projection's inputs.

## Steps to Reproduce
1. Boot the emulator and point a GuardDuty client at an Investigation-enabled Region (e.g. us-west-2).
2. detector_id = CreateDetector(Enable=true) with the AI_ANALYST feature enabled.
3. CreateInvestigation(DetectorId=detector_id, TriggerPrompt='Analyze findings in my account'); capture InvestigationId.
4. Wait for the investigation to reach status COMPLETED, then GET /detector/{DetectorId}/investigation/{InvestigationId} with no summaryFormat (or summaryFormat=STRING).
5. Inspect $.investigation.summary.
   Expected: HTTP 200 with a summary of the shape GuardDuty's text report has (the corpus asserts the shape, not the literal prose).
   Observed: HTTP 200 with the emulator's five-paragraph generated narrative, which restates the structured projection's recommendation enum members ('The priority of this action is STRATEGIC. Its category is ENABLE_PROTECTION.') in prose and fails the shape assertion.
6. Re-replay to confirm: guardduty-tagging-created-with-tags setup#4 and the clustered guardduty-tagging-round-trip#setup#4.
