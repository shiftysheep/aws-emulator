Issue-Source: trace-sweep-divergence
Issue-Trace: guardduty-tagging-created-with-tags
Issue-Step: setup#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: guardduty-tagging-created-with-tags guardduty-tagging-round-trip
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty|GetInvestigation|2xx->2xx|$.investigation.summary
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: fb9ba4d1f018e793fa3b1ab5c8365f535249df68

# guardduty GetInvestigation serves a summary text that diverges from the recorded investigation summary

> _Note: this issue was identified against the code base at commit `fb9ba4d1f018e793fa3b1ab5c8365f535249df68`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInvestigation

## Description
Cause 1 of 1: GetInvestigation returns HTTP 200 with the right envelope, but the text it serves in `$.investigation.summary` does not match the summary the recorded response carries for the same investigation state.
  AWS: recorded behavior only for the text itself — the Smithy model (Investigation.Summary, target InvestigationSummaryText, @length 0..262144, jsonName 'summary') documents only that it is 'A summary of the investigation results as text, up to 262,144 characters. Returned only when the investigation status is COMPLETED', and that when SummaryFormat is STRUCTURED the summary is served in SummaryData instead. The recording asserts this member's SHAPE rather than a literal string, and the emulator's value does not satisfy it.
  Emulator: a synthesized multi-paragraph report built by the service's own summary renderer (services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state/investigation_summary_text.rs, served via ops/get_investigation.rs:265-268) — 'GuardDuty investigated the findings of account <accountId> in the <region> Region, in answer to the request "<triggerPrompt>" ... The investigation analysed no findings ... GuardDuty assessed the activity as Info risk with Unknown confidence ... GuardDuty recommends the following. Keep GuardDuty enabled so later activity is analysed ... The priority of this action is STRATEGIC. Its category is ENABLE_PROTECTION.' The account id, Region and prompt in it are per-run values and are NOT the divergence; the divergence is that the rendered report itself is not the summary shape the recorded response has for this investigation state.
  Why: a client that reads, displays or parses the AI-analyst summary (the operation's whole payload of value) gets a report GuardDuty would not have produced for the same investigation, so anything keyed off the summary's content — a UI, a triage rule, a test asserting on the investigated subject — is driven off text that does not reflect real GuardDuty output.
  Fix: the investigation summary renderer behind GetInvestigation — `crate::state::investigation_summary_text` and the analysis record it renders (`InvestigationAnalysis::summary`), not GetInvestigation's serializer, which frames the field correctly.
  Traces: guardduty-tagging-created-with-tags#setup#4; same cluster guardduty-tagging-round-trip#setup#4.

No open guardduty issue covers GetInvestigation's summary content.

## Evidence
Replay of trace set simparity-wire-aws-v1, divergence cluster service=guardduty|GetInvestigation|status=200->200|keys=$.investigation.summary (2 affected steps).

guardduty-tagging-created-with-tags#setup#4, GetInvestigation, HTTP 200 as expected. $.investigation.summary: value_mismatch — expected '<shaped-not-asserted>' (the recording asserts the member's shape, not a literal string), got 'GuardDuty investigated the findings of account 000000000000 in the us-west-2 Region, in answer to the request "Analyze findings in my account".\n\nThe investigation analysed no findings: GuardDuty had produced none for the subject over the window the pass queried.\n\nNo resource was implicated: the investigation analysed no findings, so there was nothing for them to affect.\n\nGuardDuty assessed the activity as Info risk with Unknown confidence: No findings available to investigate. No GuardDuty findings had been produced for this account and Region when the investigation ran, so no threat activity could be assessed and the risk is Info.\n\nGuardDuty recommends the following. Keep GuardDuty enabled so later activity is analysed. The pass read no findings, so there is nothing to respond to; coverage is what makes later activity analysable. The priority of this action is STRATEGIC. Its category is ENABLE_PROTECTION.' (account id, Region and prompt in that text are this run's values, not requirements). Also affected: guardduty-tagging-round-trip#setup#4.

All other members of the Investigation structure at this step matched, so the envelope, status and field framing are right and only the summary text diverges.

## Steps to Reproduce
1. Create a detector in a Region where investigations are available (us-west-2).
2. CreateInvestigation with a natural-language prompt, then let the investigation reach COMPLETED.
3. GET /detector/{DetectorId}/investigation/{InvestigationId} with no SummaryFormat (or SummaryFormat=STRING).
4. Compare `$.investigation.summary` against the recorded response: status, envelope and every other Investigation member match; only the summary text diverges.
5. Re-replay fixtures guardduty-tagging-created-with-tags (setup#4) and guardduty-tagging-round-trip (setup#4).
