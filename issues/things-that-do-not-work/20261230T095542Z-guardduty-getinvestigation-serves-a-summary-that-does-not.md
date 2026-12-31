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
Issue-Commit: bf92dc84ee211a6b2678c354deb979d100c41c9d

# guardduty: GetInvestigation serves a summary that does not match the recorded Investigation$Summary shape

> _Note: this issue was identified against the code base at commit `bf92dc84ee211a6b2678c354deb979d100c41c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInvestigation

## Description
Cause 1 of 1: GetInvestigation's response body member `investigation.summary` diverges from the recorded AWS value for the same step. HTTP status (200) and every other member of `Investigation` match; only the text of `summary` diverges.

AWS: `GetInvestigation` (GET /detector/{DetectorId}/investigation/{InvestigationId}, success 200) returns the required `Investigation` member, whose `Summary` member (jsonName `summary`, target `InvestigationSummaryText`, @length 0..262144) is documented as "A summary of the investigation results as text, up to 262,144 characters. Returned only when the investigation status is COMPLETED. When you set SummaryFormat to STRUCTURED, the summary is returned in SummaryData instead, unless it isn't available in a structured form, in which case it's returned in this field." (Smithy: com.amazonaws.guardduty#Investigation$Summary; shape InvestigationSummaryText; operation GetInvestigation errors AccessDeniedException 403 / BadRequestException 400 / InternalServerErrorException 500 / ResourceNotFoundException 404). The model states no literal text for this member, so for the text itself this is recorded behavior only: the corpus does not assert the summary's literal characters, it asserts the value's SHAPE, and the recorded step's `investigation.summary` carries a value matching that shape (the replay reports the expectation as `<shaped-not-asserted>`, i.e. shape asserted, exact text not asserted, because the text is generated per investigation).

Emulator: for the same step the emulator answers 200 with `investigation.summary` set to a single flat multi-paragraph prose narrative it renders itself, joined with blank lines and carrying no structure a reader can parse — concretely, sentences of the form "GuardDuty investigated the findings of account <accountId> in the <region> Region, in answer to the request \"<triggerPrompt>\".", then "The investigation analysed no findings: GuardDuty had produced none for the subject over the window the pass queried.", then "No resource was implicated: ...", then "GuardDuty assessed the activity as <riskLevel> risk with <confidence> confidence: <title>. <narrative>", then "GuardDuty recommends the following. <title> <rationale> The priority of this action is <priority>. Its category is <category>.". In that template only the account id, Region, trigger prompt, risk level, confidence and recommendation fields are values from the request and from state; the surrounding sentences are the emulator's own fixed wording. That rendered value does not satisfy the shape the corpus asserts for the recorded `summary`, so the step is reported as a value mismatch on `$.investigation.summary` while every sibling member passes. Hypothesis: the emulator deliberately renders the text summary as unstructured sentences — its renderer's own documentation states "no headings, no bullet list and no numbered list, nothing a reader has to parse as markup" — whereas the recorded AWS summary for this step is a shaped value, so the shape assertion fails rather than the literal text.

Why: a client that reads `Investigation$Summary` and parses or displays it the way AWS's investigation summaries are shaped gets text in a different shape from the emulator. Anything that keys off the summary's structure (section extraction, rendering, downstream summarisation, assertions in a customer's own test suite recorded against AWS) behaves differently against the emulator than against GuardDuty, even though the status code and all other `Investigation` members are correct, so the divergence is invisible until the body is actually read.

Fix: the text-summary renderer behind this operation's output — the state component that builds `Investigation$Summary` from the stored analysis pass (`investigation_summary_text`, rendered from `investigation_summary_data`) — not the handler's control flow, which already selects `Summary` versus `SummaryData` correctly from `SummaryFormat` and already reports the member only for a settled pass. The rendered summary must come out in the shape the recorded AWS value has, with its variable parts (account id, Region, trigger prompt, finding counts, risk level, confidence, recommendations) still taken from the request and the stored investigation record rather than from any recording's literal values.

Traces: guardduty-tagging-created-with-tags#setup#4 (representative) and guardduty-tagging-round-trip#setup#4 — both GetInvestigation, both 200/200, both diverging only on `$.investigation.summary`.

## Evidence
Replay cluster divergence_key `service=guardduty|GetInvestigation|status=200->200|keys=$.investigation.summary`, verdict `mismatch`, expected_status 200, actual_status 200, affected_count 2.

Detail as returned by the replay:
  $.investigation.summary: value_mismatch (expected '<shaped-not-asserted>', got 'GuardDuty investigated the findings of account 000000000000 in the us-west-2 Region, in answer to the request "Analyze findings in my account".\n\nThe investigation analysed no findings: GuardDuty had produced none for the subject over the window the pass queried.\n\nNo resource was implicated: the investigation analysed no findings, so there was nothing for them to affect.\n\nGuardDuty assessed the activity as Info risk with Unknown confidence: No findings available to investigate. No GuardDuty findings had been produced for this account and Region when the investigation ran, so no threat activity could be assessed and the risk is Info.\n\nGuardDuty recommends the following. Keep GuardDuty enabled so later activity is analysed. The pass read no findings, so there is nothing to respond to; coverage is what makes later activity analysable. The priority of this action is STRATEGIC. Its category is ENABLE_PROTECTION.')

Expected: `investigation.summary` holding a value of the shape the recording carries for this step (exact text not asserted — it is generated per investigation).
Actual: the flat prose narrative above; no other member of `Investigation` and no header or status diverged.

The account id `000000000000`, the Region `us-west-2`, the prompt `Analyze findings in my account`, the risk level `Info` and the confidence `Unknown` quoted above are this run's values filling the template, not requirements; the surrounding sentences are the emulator's fixed wording.

No open issue covers this: the open guardduty issues concern entity-set 404 classification (20261229T044144Z-guardduty-entity-set-absence-is-never-reported-as.md, 20261229T081051Z-guardduty-getthreatentityset-refuses-a-deleted-entity-set-with--r2.md) and the malware-scan e2e flow (20261215T122122Z-guardduty-the-on-demand-malware-scan-finding-e2e.md); none mentions GetInvestigation or Investigation$Summary.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay the simparity-wire-aws-v1 corpus.
2. Replay fixture `guardduty-tagging-created-with-tags`, step `setup#4` (or `guardduty-tagging-round-trip`, step `setup#4`): the setup creates a detector and an investigation, then calls GetInvestigation for that investigation id without SummaryFormat=STRUCTURED, i.e. GET /detector/{detectorId}/investigation/{investigationId}.
3. The emulator answers 200 and the response's `investigation.summary` is the flat prose narrative shown in the evidence instead of a value of the shape the recorded step carries; every other member of `investigation` matches.
4. Observe the replay reports the step as a mismatch on `$.investigation.summary` only (divergence_key service=guardduty|GetInvestigation|status=200->200|keys=$.investigation.summary).
