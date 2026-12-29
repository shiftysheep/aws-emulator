Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-batch-get-schema-found-missing-and-removed
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-batch-get-schema-found-missing-and-removed
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|BatchGetSchema|2xx->2xx|$.schemas[*].schemaStatusDetails[*]
Issue-Key: cleanrooms|BatchGetSchema|2xx->2xx|$.schemas[*].schemaStatusDetails[*].reasons[*].message
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 927bb94851b0fb3e5e4e23f59f47b239a9532a66

# BatchGetSchema schema status details omit the ADDITIONAL_ANALYSIS entry and reword the ANALYSIS_RULE_MISSING message

> _Note: this issue was identified against the code base at commit `927bb94851b0fb3e5e4e23f59f47b239a9532a66`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetSchema

## Description
BatchGetSchema returns 200 with a schema whose `schemaStatusDetails` list is both incomplete and carries a reason message the emulator invented. Two causes, both in the schema-status projection for a configured table that has no analysis rule.

Cause 1 of 2: the ANALYSIS_RULE_MISSING reason message is reworded.
  AWS: Smithy: BatchGetSchema -> Schema.schemaStatusDetails : SchemaStatusDetail, whose `reasons` : SchemaStatusReasonList of SchemaStatusReason{code: SchemaStatusReasonCode (required), message: String (required), doc "An explanation of the schema status reason code"}. For code ANALYSIS_RULE_MISSING the recorded AWS response words the explanation as the fixed sentence "The table can't be queried until an analysis rule is configured." — the whole string is fixed text for this reason code; it carries no request- or state-derived values at all, so there is nothing in it to substitute per request. (Message text itself: recorded behavior only — the model documents the member but not the sentence.)
  Emulator: emits code ANALYSIS_RULE_MISSING with message 'The configured table behind this schema has no analysis rule, so no analysis of it is configured.' at $.schemas[0].schemaStatusDetails[0].reasons[0].message.
  Why: an error/reason message is a requirement, not decoration. Clients and consoles that surface or match on the reason text for ANALYSIS_RULE_MISSING render a sentence AWS never emits; any assertion or string match on the documented explanation fails against the emulator even though the reason code is right.
  Fix: the BatchGetSchema handler's schema-status reason construction — the ANALYSIS_RULE_MISSING reason must carry AWS's fixed sentence verbatim rather than a locally phrased one.

Cause 2 of 2: only one SchemaStatusDetail is returned; the ADDITIONAL_ANALYSIS one is missing.
  AWS: Smithy: SchemaStatusDetail.analysisType : AnalysisType (required, enum values DIRECT_ANALYSIS | ADDITIONAL_ANALYSIS) with doc "A schema can have an analysisType of DIRECT_ANALYSIS, ADDITIONAL_ANALYSIS_FOR_AUDIENCE_GENERATION, or both", and SchemaStatusDetail.status : SchemaStatus (required, READY | NOT_READY). AWS evaluates schema readiness per analysis type and returns one SchemaStatusDetail per analysis type the schema supports; for a table with no analysis rule configured, the recording shows the ADDITIONAL_ANALYSIS entry present alongside the first, with status NOT_READY and the same ANALYSIS_RULE_MISSING reason.
  Emulator: $.schemas[0].schemaStatusDetails[1] is absent entirely (expected a detail with analysisType ADDITIONAL_ANALYSIS, status NOT_READY, reasons [{code ANALYSIS_RULE_MISSING, message as in Cause 1}]; got None). The emulator emits a single detail covering one analysis type only.
  Why: a client deciding whether additional analysis can run on the schema reads schemaStatusDetails and finds no entry for ADDITIONAL_ANALYSIS. Absence is not NOT_READY: the client either treats the capability as unknown/unsupported or indexes past the end of the list, so readiness gating for additional analysis silently misbehaves against the emulator while working on AWS.
  Fix: the BatchGetSchema handler's schema-status projection (and the shared schema-status builder it uses, if GetSchema shares it) — it must enumerate every analysis type the schema supports and emit one SchemaStatusDetail per type, not just the first.

Neither cause is covered by the open cleanrooms issues (the DeleteConfiguredTable stub issue, the all-zeros account-id issue, or the cleanroomsml/cloudformation S3 issue); none of those touches schema status details.

Traces: cleanrooms-batch-get-schema-found-missing-and-removed#task#10 (one replayed step exposes both causes).

## Evidence
Fixture cleanrooms-batch-get-schema-found-missing-and-removed, step task#10, operation BatchGetSchema, verdict mismatch. Status matched (expected 200, actual 200); the body diverged in two places:

1) $.schemas[0].schemaStatusDetails[0].reasons[0].message — value_mismatch
   expected: "The table can't be queried until an analysis rule is configured."
   actual:   'The configured table behind this schema has no analysis rule, so no analysis of it is configured.'
   (reason code ANALYSIS_RULE_MISSING matched in both.)

2) $.schemas[0].schemaStatusDetails[1] — missing
   expected: {'analysisType': 'ADDITIONAL_ANALYSIS', 'reasons': [{'code': 'ANALYSIS_RULE_MISSING', 'message': "The table can't be queried until an analysis rule is configured."}], 'status': 'NOT_READY'}
   actual:   None

Model grounding (services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/smithy-model/com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda.json): SchemaStatusDetail requires `status` (SchemaStatus: READY|NOT_READY) and `analysisType` (AnalysisType: DIRECT_ANALYSIS|ADDITIONAL_ANALYSIS); SchemaStatusReason requires `code` (SchemaStatusReasonCode, includes ANALYSIS_RULE_MISSING) and `message`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture cleanrooms-batch-get-schema-found-missing-and-removed up to step task#10: it calls BatchGetSchema for a collaboration whose referenced schema is backed by a configured table with no analysis rule configured (the fixture also covers a missing and a removed schema).
3. Inspect the 200 response body's schemas[0].schemaStatusDetails.
4. Observed: a single detail entry, whose reasons[0].message for code ANALYSIS_RULE_MISSING reads 'The configured table behind this schema has no analysis rule, so no analysis of it is configured.'
5. Expected: two detail entries — the recorded first entry whose ANALYSIS_RULE_MISSING reason message is exactly "The table can't be queried until an analysis rule is configured.", plus a second entry with analysisType ADDITIONAL_ANALYSIS, status NOT_READY and the same reason code and message.
