Issue-Source: trace-sweep-divergence
Issue-Trace: b2bi-mapping-template-and-test-mapping
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: b2bi-mapping-template-and-test-mapping b2bi-starter-mapping-template-transaction-set-enum-validation
Issue-Shape-Id: com.amazonaws.b2bi#B2BI
Issue-Key: b2bi|CreateStarterMappingTemplate|2xx->2xx|$.mappingTemplate
Issue-Finder-Service: com.amazonaws.b2bi#B2BI
Issue-Trace-Services: com.amazonaws.b2bi#B2BI
Issue-Commit: 2d1bc5d3261afba34c74853db7f69bff2aa08daf

# b2bi CreateStarterMappingTemplate returns a mappingTemplate that diverges from the recorded X12 starter template

> _Note: this issue was identified against the code base at commit `2d1bc5d3261afba34c74853db7f69bff2aa08daf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStarterMappingTemplate

## Description
Cause 1 of 1: the JSON starter mapping template this operation generates for an X12 transaction set is not the document AWS answers with. Every replayed CreateStarterMappingTemplate step diverges on the one response member the operation has, and on nothing else: the HTTP status is 200 on both sides and the only diverging JSON pointer is $.mappingTemplate, so the operation's dispatch, authorization, validation and serialization are right and the generated DOCUMENT is wrong.

AWS: CreateStarterMappingTemplate answers HTTP 200 with a single required member, mappingTemplate, a plain string carrying a whole JSON document as text (Smithy: CreateStarterMappingTemplateResponse$mappingTemplate -> String, required, "Returns a string that represents the mapping template"; input TemplateDetails is a union with one member x12 -> X12Details{transactionSet: X12TransactionSet, version: X12Version}). The template is a pure function of the request: for one (mappingType, templateDetails.x12.transactionSet, templateDetails.x12.version) AWS returns one fixed text, which callers read back and compare byte for byte. The document is an X12 interchange envelope filled in completely, around a transaction whose body elements are the PLACEHOLDER token. For mappingType JSONATA, transactionSet X12_850 and version VERSION_4010 the recording begins (this text is the requirement; the two-space indentation, the space on BOTH sides of each colon and an array opening on its own line are part of it):

  {\n  "interchanges" : [ {\n    "ISA_01_AuthorizationQualifier" : "00",\n    "ISA_02_AuthorizationInformation" : "          ",\n    ... "ISA_11_StandardsId" : "U",\n    "ISA_12_Version" : "00401",\n    "ISA_13_InterchangeControlNumber" : "000015712",\n    "ISA_14_AcknowledgmentRequested" : "0",\n    "ISA_15_TestIndicator" : "P",\n    "functional_groups" : [ {\n      "GS_01_FunctionalIdentifierCode" : "PO", ... "GS_08_Version" : "004010",\n      "transactions" : [ {\n        "ST_01_TransactionSetIdentifierCode" : "850",\n        "ST_02_TransactionSetControlNumber" : "000001",\n        "segments" : [ { "BEG_01".."BEG_12" : "PLACEHOLDER" }, { "CUR_01".. : "PLACEHOLDER" }, ...

Fixed text of the template: the member names (interchanges / functional_groups / transactions / segments), the envelope element keys <SEGMENT>_<two-digit position>_<ElementName>, the body element keys <SEGMENT>_<two-digit position>, the PLACEHOLDER token at every body element position, and the layout. Request-determined parts: ST01 and GS01 from transactionSet, ISA12/GS08 from version, the ISA11 element name from the release, and WHICH segments and how many element positions each one offers (the requested transaction set's X12 table at the requested release). Nothing in it moves with the clock or the caller's account.

Emulator: for the same requests it answers 200 but with a mappingTemplate whose text is not the recorded one - the replay reports "$.mappingTemplate: value_mismatch" for all three recorded CreateStarterMappingTemplate steps (two transaction-set/version combinations across two fixtures), with no other diverging key. The replay report clips the quoted value, so the exact first differing offset is not in the report: the recorded expected text is shown only as far as the "CUR_09" body element of the 850 example, and the divergence is somewhere in the full text. Both the sampled path (outputSampleLocation) and the sample-free path are affected, so the fault is in the document the generator builds, not in the sample derivation alone.

Why: a client that generates a starter template and compares, diffs or edits it against the one AWS returns - the documented workflow, "the starter template contains placeholder values which you can replace with JSONata or XSLT expressions" - gets a template that does not match AWS's for the same transaction set and version. A mapping written against an emulator-generated template addresses element keys or segment positions that the real document does not have (or misses ones it does), so the mapping silently evaluates to nothing for those fields when the same template is used against AWS, and any fixture or golden-file comparison of the template text fails.

Fix: the operation's template generator - the starter document the handler builds and renders, not its validation or its wire serialization (status, error channel and the single output member are already right). The fixer should render the template for the recorded requests and diff it against the recorded mappingTemplate text character by character, then correct whichever part of the generated document disagrees: the envelope element values/names, the segments the generated example body carries and their order, how many element positions each body segment offers at the requested X12 release, the detail-loop grouping and its key, or the JSON layout the text is written in. The recorded template is the authority for every one of those - not the ASC X12 directory as transcribed into the generator, and not the clipped excerpt in the replay report (which stops mid-segment and states no element count).

Note: the only other open b2bi issue (20261109T123922Z-b2bi-cloudformation-...) is about AWS::B2BI::* CloudFormation resource types and does not cover this operation.

## Evidence
Replay of simparity-wire-aws-v1 (67 steps, 64 passed, 3 mismatched, score 95.5%, emulator_up=true, bootstrap_signal=false).

One divergence cluster:
  divergence_key: service=b2bi|CreateStarterMappingTemplate|status=200->200|keys=$.mappingTemplate
  verdict: mismatch, expected_status 200, actual_status 200
  stub_path: "" (not an unimplemented operation), owned_by: [] (not owned by an open issue)
  affected (3): b2bi-mapping-template-and-test-mapping#task#1, b2bi-mapping-template-and-test-mapping#task#2, b2bi-starter-mapping-template-transaction-set-enum-validation#task#3

Expected (recorded) vs actual: identical HTTP status 200; the single diverging key is $.mappingTemplate, reported as value_mismatch. The recorded value, as far as the report quotes it, is the JSON starter template for X12 850 / version 004010 quoted in the description (envelope ISA_01..ISA_15, functional_groups GS_01..GS_08, transactions ST_01/ST_02, then the body segments BEG_01..BEG_12 and CUR_01.. each carrying "PLACEHOLDER"). The emulator's value differs from that text; the report clips both values at a fixed budget, so the differing offset must be obtained by diffing a locally generated template against the fixture's recorded one.

No other key, header or status diverges on these steps, and the other 64 replayed steps - including the b2bi operations that render the same canonical X12 document shape - pass, which is what localizes the fault to this operation's generated template rather than to the shared document renderer or element-name tables.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Fixture b2bi-mapping-template-and-test-mapping, step task#1: POST the recorded CreateStarterMappingTemplate request (mappingType JSONATA, templateDetails.x12 naming the recorded X12 transaction set and version).
3. Compare the response's mappingTemplate string with the fixture's recorded mappingTemplate character by character. The status is 200 as recorded; the text differs, which the replay reports as "$.mappingTemplate: value_mismatch".
4. The same comparison fails for b2bi-mapping-template-and-test-mapping#task#2 (the second recorded template request of that fixture) and for b2bi-starter-mapping-template-transaction-set-enum-validation#task#3 (the successful generation that follows that fixture's rejected transaction-set values).
5. Re-replay both fixtures after the fix: all three steps must pass, i.e. the generated template must equal the recorded text exactly, including its layout.
