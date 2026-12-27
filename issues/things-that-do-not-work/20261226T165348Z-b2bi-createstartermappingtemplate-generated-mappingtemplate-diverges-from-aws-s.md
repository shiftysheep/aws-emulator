Issue-Source: trace-sweep-divergence
Issue-Trace: b2bi-mapping-template-and-test-mapping
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: b2bi-mapping-template-and-test-mapping b2bi-starter-mapping-template-transaction-set-enum-validation
Issue-Shape-Id: com.amazonaws.b2bi#B2BI
Issue-Key: b2bi|CreateStarterMappingTemplate|2xx->2xx|$.mappingTemplate
Issue-Finder-Service: com.amazonaws.b2bi#B2BI
Issue-Trace-Services: com.amazonaws.b2bi#B2BI
Issue-Commit: 700f52ad9dc1fa7154cc143014acd3227be33897

# b2bi CreateStarterMappingTemplate: generated mappingTemplate diverges from AWS's recorded template

> _Note: this issue was identified against the code base at commit `700f52ad9dc1fa7154cc143014acd3227be33897`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStarterMappingTemplate

## Description
Cause 1 of 1: the `mappingTemplate` string CreateStarterMappingTemplate answers with is not the document AWS answers the same request with. The divergence is in the TRANSACTION BODY, not in the envelope: the recorded template and the emulator's agree byte for byte over the interchange header, the functional group header and the transaction set header (the replay report's excerpt of the expected value runs identically through `ISA_01_AuthorizationQualifier` .. `ISA_15_TestIndicator`, `GS_01_FunctionalIdentifierCode` .. `GS_08_Version`, `ST_01_TransactionSetIdentifierCode` / `ST_02_TransactionSetControlNumber` and the first body segment `BEG_01` .. `BEG_12`), and the report's excerpt is clipped partway through the next body segment, so the difference lies at or after that point — in which segments of the requested transaction set's X12 table the template offers, how many element positions each of them offers, and/or how the detail table is grouped.

AWS: recorded behavior only — the Smithy model fixes nothing about the template's content (`smithy_query(operation="CreateStarterMappingTemplate")`: input `templateDetails` (union, member `x12` -> `X12Details{transactionSet,version}`), `mappingType` (`JSONATA|XSLT`), optional `outputSampleLocation`; output is the single required `mappingTemplate` of type `String`, HTTP 200, errors AccessDenied/InternalServer/ResourceNotFound/Validation). The recording is therefore the only statement of what the template holds: a JSON document `interchanges[0].functional_groups[0].transactions[0]`, the envelope elements carrying the worked-example values, and the transaction's `segments` list carrying one object per segment of the requested transaction set's X12 table with `PLACEHOLDER` at every element position. HTTP status in the recording is 200 and no error is involved.

Emulator: answers HTTP 200 with a `mappingTemplate` whose text is not equal to the recorded one — the replay verdict is `mismatch`, `$.mappingTemplate: value_mismatch`, expected status 200 / actual status 200, so the only divergence is the member's value. The body the emulator writes comes from the hand-maintained X12 tables in `services/service-com-amazonaws-b2bi-b2bi/src/ops/create_starter_mapping_template.rs` (`BEGINNING_SEGMENTS`, `BODY_SEGMENTS`, `transaction_set_segments`, `transaction_body`), which is where the generated body segments, their element counts and their detail-loop grouping are decided; the envelope and the JSON layout (two-space indent, ` : ` around each colon, `[ {` on the line the array opens on, via `crate::state::documents::to_document_text`) already reproduce the recording and are not the divergence.

Why: `mappingTemplate` is a whole document carried as a plain string and is consumed verbatim — a caller edits it into the `mappingTemplate` it passes to CreateTransformer/TestMapping, and a mapping written against a template whose body segments or element positions differ from AWS's evaluates into a document whose paths do not exist in the EDI document the service actually builds. A client that diffs the starter template it got against the one it developed against also sees a spurious difference.

Fix: the transaction-body generator for CreateStarterMappingTemplate — the per-transaction-set segment tables and the body walk in `create_starter_mapping_template.rs` (`BODY_SEGMENTS` / `transaction_set_segments` / `transaction_body` / `occurrence_node`) — must reproduce the recorded template's body for the transaction set and version the request names. Re-replay the three bound steps and diff the full expected and actual strings to locate the first differing character; do NOT infer a segment's element count from the replay report's clipped excerpt (the excerpt stops where the report stopped, not where the segment ends — `CUR_ELEMENTS` already carries that warning).

Traces: b2bi-mapping-template-and-test-mapping#task#1 (representative), b2bi-mapping-template-and-test-mapping#task#2, b2bi-starter-mapping-template-transaction-set-enum-validation#task#3 — all one cluster, divergence_key `service=b2bi|CreateStarterMappingTemplate|status=200->200|keys=$.mappingTemplate`. No open issue covers this: the two open b2bi issues are the CloudFormation resource-type registration gap and the StartTransformerJob acknowledgment-status gap.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 67 steps, 64 passed, 3 mismatched, score 95.5%, divergence_count 1, bootstrap_signal false.

Divergence cluster (verdict `mismatch`, service b2bi, operation CreateStarterMappingTemplate, fixture b2bi-mapping-template-and-test-mapping, step task#1, affected_count 3):
  expected_status 200, actual_status 200
  detail: `$.mappingTemplate: value_mismatch (expected '{\n  "interchanges" : [ {\n    "ISA_01_AuthorizationQualifier" : "00", "ISA_02_AuthorizationInformation" : "          ", "ISA_03_SecurityQualifier" : "00", "ISA_04_SecurityInformation" : "          ", "ISA_05_SenderQualifier" : "ZZ", "ISA_06_SenderId" : "04000          ", "ISA_07_ReceiverQualifier" : "ZZ", "ISA_08_ReceiverId" : "58401          ", "ISA_09_Date" : "090122", "ISA_10_Time" : "0519", "ISA_11_StandardsId" : "U", "ISA_12_Version" : "00401", "ISA_13_InterchangeControlNumber" : "000015712", "ISA_14_AcknowledgmentRequested" : "0", "ISA_15_TestIndicator" : "P", "functional_groups" : [ { "GS_01_FunctionalIdentifierCode" : "PO", "GS_02_ApplicationSenderCode" : "11111", "GS_03_ApplicationReceiverCode" : "22222", "GS_04_Date" : "20090122", "GS_05_Time" : "0519", "GS_06_GroupControlNumber" : "000001", "GS_07_ResponsibleAgencyCode" : "X", "GS_08_Version" : "004010", "transactions" : [ { "ST_01_TransactionSetIdentifierCode" : "850", "ST_02_TransactionSetControlNumber" : "000001", "segments" : [ { "BEG_01" : "PLACEHOLDER" ... "BEG_12" : "PLACEHOLDER" }, { "CUR_01" : "PLACEHOLDER" ... "CUR_09" : "PLA` — the report CLIPS the expected value here and reports no actual value.

Expected (AWS, from the recording): the full template text above, continuing through the remaining segments of the X12 850 / version 004010 table.
Actual (emulator): HTTP 200 with a `mappingTemplate` whose text differs from that recorded string; the envelope portion quoted above is reproduced exactly, so the first difference is at or after the clip point, inside the transaction's `segments` list.

The fixed text of the template is its structure and keys (`interchanges`, `functional_groups`, `transactions`, `segments`, `<SEGMENT>_<position>_<ElementName>` for envelope elements, `<SEGMENT>_<position>` for body elements, `PLACEHOLDER` at every body element position); the variable parts are those the request determines — `ST_01`/`GS_01` from the requested transaction set, `GS_08`/`ISA_12` from the requested version, and which segments and element positions that transaction set's table contributes. The example envelope values (`04000`, `58401`, `11111`, `22222`, `20090122`, `0519`, `000015712`, `000001`) are the template's own fixed worked example, not per-run values.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus().
2. Fixture `b2bi-mapping-template-and-test-mapping`, step `task#1`: POST the b2bi `CreateStarterMappingTemplate` call the fixture records — `mappingType` `JSONATA`, `templateDetails.x12.transactionSet` `X12_850`, `templateDetails.x12.version` `VERSION_4010`, no `outputSampleLocation`.
3. The call answers HTTP 200, but the `mappingTemplate` string does not equal the recorded one; the replay reports `$.mappingTemplate: value_mismatch`.
4. The same mismatch reproduces at `b2bi-mapping-template-and-test-mapping#task#2` and `b2bi-starter-mapping-template-transaction-set-enum-validation#task#3`.
5. To localise it, dump the emulator's `mappingTemplate` and the fixture's recorded `mappingTemplate` to files and diff them from the first differing character onward — the divergence is inside `transactions[0].segments`.
