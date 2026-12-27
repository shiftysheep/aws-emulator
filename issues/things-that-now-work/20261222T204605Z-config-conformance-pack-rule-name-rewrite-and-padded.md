Issue-Source: trace-sweep-divergence
Issue-Trace: config-process-check-external-evaluation-and-result-deletion
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-process-check-external-evaluation-and-result-deletion remediation-configuration-delete-rule-name-whitespace-pattern
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|DescribeConformancePackCompliance|2xx->2xx|$.ConformancePackRuleComplianceList[*].ConfigRuleName
Issue-Key: config|DeleteRemediationConfiguration|4xx->4xx|$.__type
Issue-Related: 20261216T214057Z-config-configrulename-length-bound-is-64-instead-of-128.md
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: c793a15818dc8166c6caef90b0d98e9d35102cff

# config conformance-pack rule-name rewrite and padded configRuleName refusal (2 causes)

> _Note: this issue was identified against the code base at commit `c793a15818dc8166c6caef90b0d98e9d35102cff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConformancePackCompliance

## Description
This issue bundles 2 net-new causes in the AWS Config emulator. They share one fault: the emulator SUBSTITUTES a value of its own where the Config wire carries the caller's value through verbatim — once in a conformance-pack rule name it rewrites with the generated pack id, and once in the configRuleName admission rule, where a caller-supplied name that AWS admits is instead refused against a character set the remediation operations do not enforce. Neither cause is covered by the two open issues the replay reports as owners of the other config clusters (20261216T214057Z-config-configrulename-length-bound-is-64-instead-of-128.md and 20261216T214057Z-config-validationexception-messages-render-collection-and-enum-violations-unlike.md), nor by 20261222T025526Z-config-configrulename-character-set-rule-a-za-z0.md; the replay reports owned_by=[] for both clusters below.

Cause 1 of 2: DescribeConformancePackCompliance rewrites the ConfigRuleName of a rule deployed by a conformance pack, expanding a '{{...}}' token in the pack's template into the generated conformance-pack id.
AWS: HTTP 200. ConformancePackRuleComplianceList[i].ConfigRuleName is the rule name as the conformance pack's template body declares it, echoed character-for-character; AWS performs no '{{pack_id}}'-style placeholder expansion on it, so a template whose rule name contains the literal characters '{{pack_id}}' reads back with those characters still present. Smithy (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): DescribeConformancePackCompliance output ConformancePackRuleComplianceList (required, @length 0..1000) whose entries carry ConfigRuleName; the model states no derivation rule for the name — this is recorded behavior only, and the recording shows the un-expanded token surviving into the response.
Emulator: HTTP 200 with the same list shape, but the trailing segment of ConfigRuleName has been replaced by the conformance pack's generated id (the emulator substitutes '<prefix>-{{pack_id}}' -> '<prefix>-conformance-pack-<generated-suffix>'). The divergence is not that the generated suffix differs per run: it is that a substitution happens at all, so the emulator's name does not equal the name the pack template declared and the recording returned.
Hypothesis: the emulator treats '{{...}}' in a conformance-pack template body as an interpolation placeholder when it materialises the pack's rules.
Why: the rule name is the key a client uses to join conformance-pack compliance back to the rule it deployed (and to call GetComplianceDetailsByConfigRule / DescribeConfigRules). A client that looks up the name it put in its template finds nothing, because the emulator renamed the rule; worse, the rewritten name embeds a per-deployment id the client never supplied, so the join is unreproducible.
Fix: the conformance-pack deployment path that derives config-rule names from a template body (and the DescribeConformancePackCompliance projection that reads them back) — echo the declared rule name verbatim, performing no placeholder expansion.
Traces: fixture config-process-check-external-evaluation-and-result-deletion, step task#5.

Cause 2 of 2: DeleteRemediationConfiguration refuses a non-blank, space-padded ConfigRuleName as a ValidationException instead of admitting it and reporting the absent remediation configuration.
AWS: the value satisfies the member's non-blank requirement (it contains a non-whitespace character), so it is ADMITTED, the handler resolves it, and the response is HTTP 400 with error code NoSuchRemediationConfigurationException and message "No RemediationConfiguration for rule <configRuleName> exists". Fixed text: "No RemediationConfiguration for rule " and " exists"; the one variable part is the configRuleName copied from the request EXACTLY as sent, including any leading/trailing spaces (so the recorded sentence shows the double spaces that come from the padded value, not from the template). Smithy: DeleteRemediationConfiguration.ConfigRuleName is required, targets ConfigRuleName (@length 1..128, @pattern "\\S"), and the operation models NoSuchRemediationConfigurationException (client error, httpError 400, defaulted) alongside InvalidParameterValueException, InsufficientPermissionsException and RemediationInProgressException. The model's "\\S" is a non-blank rule, which the padded value satisfies, and the open issue 20261216T214057Z-config-configrulename-length-bound-is-64-instead-of-128.md (its causes 7-10) establishes from the recordings that the REMEDIATION operations render that same rule as `.*\\S.*`.
Emulator: HTTP 400 with error code ValidationException and message "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+" — i.e. it applies a CHARACTER-SET rule this operation does not have, so the value never reaches the lookup.
Why: the error CLASS is wrong. A client branches on NoSuchRemediationConfigurationException to treat a delete as already done (idempotent teardown) and on ValidationException to fix its request; here a perfectly admissible name is reported as malformed, so idempotent teardown aborts and the caller is pointed at a constraint AWS does not enforce for this input.
Fix: DeleteRemediationConfiguration input validation — enforce only the non-blank rule (rendered `.*\\S.*`) on configRuleName and let the handler produce NoSuchRemediationConfigurationException. Note the related open issue above owns the SIBLING cluster on this fixture (step task#1, the whitespace-only value, where the status and code are right and only the quoted regex is wrong); this cause is the admission-side failure on step task#2, which the replay reports with no owner.
Traces: fixture remediation-configuration-delete-rule-name-whitespace-pattern, step task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true (/__admin/health answered 200 and the data listener accepts), 171 fixtures replayed, 774 steps, 734 passed, 39 mismatched, 1 errored, score 94.8%, 17 divergence clusters. 15 clusters are owned by existing open issues and are NOT re-filed here; the 2 clusters below carry owned_by=[] and stub_path="".

Cause 1 — config-process-check-external-evaluation-and-result-deletion#task#5, DescribeConformancePackCompliance, expected 200 / actual 200:
  $.ConformancePackRuleComplianceList[0].ConfigRuleName: value_mismatch — expected 'sim2real-probe-config-pc-14adf731-{{pack_id}}' (the name as declared in the conformance pack template, placeholder token intact), got 'sim2real-probe-config-pc-14adf731-conformance-pack-rpkeyp0dn' (the same prefix with the token replaced by the emulator's generated conformance-pack id). divergence_key: service=config|DescribeConformancePackCompliance|status=200->200|keys=$.ConformancePackRuleComplianceList[0].ConfigRuleName

Cause 2 — remediation-configuration-delete-rule-name-whitespace-pattern#task#2, DeleteRemediationConfiguration, expected 400 / actual 400:
  $.__type: value_mismatch — expected 'NoSuchRemediationConfigurationException', got 'ValidationException'
  $.message: value_mismatch — expected 'No RemediationConfiguration for rule  q  exists', got "1 validation error detected: Value ' q ' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+"
  divergence_key: service=config|DeleteRemediationConfiguration|status=400->400|keys=$.__type,$.message
  (In the recorded sentence, "No RemediationConfiguration for rule " and " exists" are fixed text; the value between them is the request's configRuleName echoed verbatim — the padded ' q ' of this recording is a request value filling the template, not part of it.)

Model evidence (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): DeleteRemediationConfiguration input = { ConfigRuleName (required, target ConfigRuleName, @length 1..128, @pattern "\\S"), ResourceType } with errors InsufficientPermissionsException, InvalidParameterValueException, NoSuchRemediationConfigurationException, RemediationInProgressException (all client, httpError 400 defaulted). DescribeConformancePackCompliance output = { ConformancePackName (required), ConformancePackRuleComplianceList (required, @length 0..1000), NextToken }; nothing in the model derives a rule name from the pack id.

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture config-process-check-external-evaluation-and-result-deletion, step task#5 — put a conformance pack whose template declares a config rule whose name contains a '{{pack_id}}' token, then call DescribeConformancePackCompliance for that pack and compare ConformancePackRuleComplianceList[0].ConfigRuleName with the name the template declared: it must be echoed verbatim, with no expansion of the token into the generated conformance-pack id.
4. Cause 2: fixture remediation-configuration-delete-rule-name-whitespace-pattern, step task#2 — call DeleteRemediationConfiguration with ConfigRuleName=' q ' (a non-blank value padded with spaces) for which no remediation configuration exists; expect HTTP 400 NoSuchRemediationConfigurationException with message 'No RemediationConfiguration for rule <the value as sent> exists', not a ValidationException quoting the [A-Za-z0-9_-]+ character set.
5. Step task#1 of that same fixture (whitespace-only name) is the sibling cluster already owned by 20261216T214057Z-config-configrulename-length-bound-is-64-instead-of-128.md and is not part of this issue.
