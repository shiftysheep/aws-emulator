Issue-Source: trace-sweep-divergence
Issue-Trace: partnercentral-marketing-campaign-request-validation-errors
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: partnercentral-marketing-campaign-request-validation-errors partnercentral-marketing-get-campaign-template-identifier-letter-case partnercentral-marketing-template-and-campaign-read-input-bounds partnercentral-marketing-list-campaigns-sort-key-enum partnercentral-marketing-list-social-connections-platform-enum
Issue-Shape-Id: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Key: partnercentral-marketing|DeleteCampaign|4xx->4xx|$.FieldList[*].Message
Issue-Key: partnercentral-marketing|GetCampaignTemplate|4xx->4xx|$.FieldList[*].Message
Issue-Key: partnercentral-marketing|ListCampaigns|4xx->4xx|$.FieldList[*].Message
Issue-Key: partnercentral-marketing|ListSocialConnections|4xx->4xx|$.FieldList[*].Message
Issue-Related: 20261217T114115Z-partnercentral-marketing-campaign-and-tagging-operations-return-validationexception-with-no.md
Issue-Related: 20261217T114115Z-partnercentral-marketing-template-read-list-and-search-operations-return-validationexception.md
Issue-Finder-Service: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Trace-Services: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Commit: ff883235c9af1f3f63a8835ce62b814bae3ce0fd

# ValidationException enum value-set lists rendered in model declaration order

> _Note: this issue was identified against the code base at commit `ff883235c9af1f3f63a8835ce62b814bae3ce0fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCampaign

## Description
When an input member typed as a modeled enum carries a value outside the enum, partnercentral-marketing now correctly returns HTTP 400 ValidationException with a Message and a FieldList (that part was the subject of the two open issues listed at the end, and is no longer the defect). What is still wrong is the ACCEPTED-VALUES LIST inside the clause: the emulator renders the enum's values in the order the Smithy model declares them, while the service renders a different, fixed per-enum order. Both $.Message and $.FieldList[*].Message carry the list, so both diverge on every enum refusal.

Shared grounding for all four causes. Smithy: ValidationException (errorKind client, httpError 400) models Message (ErrorMessage, REQUIRED, @length 1..1024) and FieldList (ValidationExceptionField{Name REQUIRED, Message REQUIRED, Code: ValidationExceptionFieldCode}); protocol rpcv2Cbor, no jsonName on any member. The enum-failure clause has the fixed text "Member must satisfy enum value set: [" + values + "]", and the Message scaffolding "<N> validation error[s] detected: Value at '<Member>' failed to satisfy constraint: " + clause, multiple failures joined with "; ". The VARIABLE parts are the member path taken from the request (Catalog, Platform, Sort.SortBy) and the enum's value list; the rejected value itself never appears. The ORDER of that value list is recorded behavior only -- the model's declaration order is NOT it, and it is not alphabetical either, so the fix needs a per-enum emitted order rather than iterating the model's member list. Note the rule is general per enum, not per operation: the same enum emits the same order wherever it is referenced (both Catalog causes below show the identical inversion on two different operations).

There are 4 causes; all 4 must be closed before this issue is resolved.

--------------------------------------------------
Cause 1 of 4: DeleteCampaign rejects a bad Catalog with the Catalog enum set inverted.

AWS: 400 ValidationException with FieldList[0].Message 'Member must satisfy enum value set: [Sandbox, AWS]' and Message "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [Sandbox, AWS]". Smithy: DeleteCampaign.Catalog -> enum Catalog, @required; the model declares the members AWS then Sandbox, so the emitted order is the reverse of declaration order (recorded behavior only).

Emulator: same status and error class, but the set is written '[AWS, Sandbox]' in FieldList[0].Message and in Message -- i.e. the model's declaration order.

Why: the exception's own doc tells callers that Message is prose shown to a partner; a partner UI that surfaces it, and any client that parses the accepted-values list to offer a retry, is shown an ordering the service never emits, so byte-comparison of the error text against AWS fails.

Fix: the shared ValidationException message/FieldList builder, enum branch -- it must render a per-enum emitted value order, not iterate the model's declaration order.

Traces: partnercentral-marketing-campaign-request-validation-errors#task#5.

--------------------------------------------------
Cause 2 of 4: GetCampaignTemplate rejects a bad Catalog with the same inverted Catalog set.

AWS: FieldList[0].Message 'Member must satisfy enum value set: [Sandbox, AWS]'; Message "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [Sandbox, AWS]". Smithy: GetCampaignTemplate.Catalog -> enum Catalog, @required.

Emulator: '[AWS, Sandbox]' in both places.

Why: same as cause 1; this cause demonstrates the order is a property of the Catalog enum rather than of one operation, so fixing it only in one handler leaves the other wrong.

Fix: same shared builder (enum branch).

Traces: partnercentral-marketing-get-campaign-template-identifier-letter-case#task#1 (cluster also covers partnercentral-marketing-template-and-campaign-read-input-bounds#task#8).

--------------------------------------------------
Cause 3 of 4: ListCampaigns rejects a bad Sort.SortBy with the CampaignSortName set rotated.

AWS: FieldList[0].Message 'Member must satisfy enum value set: [CREATED_AT, NAME, STATE, START_ON]'; Message "1 validation error detected: Value at 'Sort.SortBy' failed to satisfy constraint: Member must satisfy enum value set: [CREATED_AT, NAME, STATE, START_ON]". Smithy: ListCampaigns.Sort -> CampaignSort{SortBy: CampaignSortName @required, SortOrder @required}; CampaignSortName declares NAME, STATE, START_ON, CREATED_AT. The dotted member path 'Sort.SortBy' for a nested structure member is correct in the emulator and is not part of this divergence.

Emulator: '[NAME, STATE, START_ON, CREATED_AT]' -- declaration order; CREATED_AT is emitted last where the service emits it first.

Why: a client repairing a bad sort key reads the list to pick a valid one and is shown a list whose text differs from the service's.

Fix: same shared builder (enum branch), nested-member path included.

Traces: partnercentral-marketing-list-campaigns-sort-key-enum#task#5 (cluster also covers that fixture's task#6 and partnercentral-marketing-template-and-campaign-read-input-bounds#task#4).

--------------------------------------------------
Cause 4 of 4: ListSocialConnections rejects a bad Platform with the Platform set reordered.

AWS: FieldList[0].Message 'Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]'; Message "1 validation error detected: Value at 'Platform' failed to satisfy constraint: Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]". Smithy: ListSocialConnections.Platform -> enum Platform, declared FACEBOOK, LINKEDIN, X (optional member).

Emulator: '[FACEBOOK, LINKEDIN, X]' -- declaration order, so X and LINKEDIN are transposed relative to the service.

Why: same as above; this one also shows the emitted order is not alphabetical, which rules out sorting as a fix.

Fix: same shared builder (enum branch).

Traces: partnercentral-marketing-list-social-connections-platform-enum#task#1 (cluster also covers that fixture's task#2).

--------------------------------------------------
Related open issues, which do NOT cover these four causes: "Campaign and tagging operations return ValidationException with no Message, Reason or FieldList" and "Template read, list and search operations return ValidationException with no Message, Reason or FieldList" report the members being ABSENT; here they are present and only the enum value list's order is wrong. Two further clusters in this replay (partnercentral-marketing-campaign-asset-identifier-pattern-validation#task#1 and partnercentral-marketing-list-campaigns-sort-key-enum#task#7) are already owned by those issues and are deliberately not bundled here.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up: /__admin/health 200, data listener accepting): 84 steps, 57 passed, 27 mismatched, score 67.9%, 12 divergence clusters, all partnercentral-marketing. Status is 400 -> 400 in every cluster below; only body text diverges.

Cause 1 -- partnercentral-marketing-campaign-request-validation-errors#task#5, DeleteCampaign (status 400 expected, 400 actual):
  $.FieldList[0].Message expected 'Member must satisfy enum value set: [Sandbox, AWS]'
                         actual   'Member must satisfy enum value set: [AWS, Sandbox]'
  $.Message expected "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [Sandbox, AWS]"
            actual   "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [AWS, Sandbox]"

Cause 2 -- partnercentral-marketing-get-campaign-template-identifier-letter-case#task#1, GetCampaignTemplate (2 steps in cluster, also -template-and-campaign-read-input-bounds#task#8): identical expected/actual pair as cause 1 ('[Sandbox, AWS]' vs '[AWS, Sandbox]') in $.FieldList[0].Message and $.Message.

Cause 3 -- partnercentral-marketing-list-campaigns-sort-key-enum#task#5, ListCampaigns (3 steps in cluster, also task#6 and -template-and-campaign-read-input-bounds#task#4):
  $.FieldList[0].Message expected 'Member must satisfy enum value set: [CREATED_AT, NAME, STATE, START_ON]'
                         actual   'Member must satisfy enum value set: [NAME, STATE, START_ON, CREATED_AT]'
  $.Message expected "1 validation error detected: Value at 'Sort.SortBy' failed to satisfy constraint: Member must satisfy enum value set: [CREATED_AT, NAME, STATE, START_ON]" (actual the same sentence with the rotated set).

Cause 4 -- partnercentral-marketing-list-social-connections-platform-enum#task#1, ListSocialConnections (2 steps in cluster, also task#2):
  $.FieldList[0].Message expected 'Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]'
                         actual   'Member must satisfy enum value set: [FACEBOOK, LINKEDIN, X]'
  $.Message expected "1 validation error detected: Value at 'Platform' failed to satisfy constraint: Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]" (actual the same sentence with LINKEDIN and X transposed).

Smithy evidence (services/service-com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator/smithy-model/com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator.json): enum Catalog values [AWS, Sandbox]; enum Platform values [FACEBOOK, LINKEDIN, X]; enum CampaignSortName values [NAME, STATE, START_ON, CREATED_AT]; CampaignSort.SortBy @required -> CampaignSortName. In all three the emulator's emitted order equals the model order exactly, and the recorded service order differs -- which is the signature of the builder iterating the model's member list.

## Steps to Reproduce
Against the emulator with any rpcv2Cbor PartnerCentral Marketing client (us-east-1, endpointPrefix partnercentral-marketing). Each call is refused HTTP 400 / ValidationException; deserialize the body and compare the enum value list inside Message and FieldList[0].Message character for character.

1. DeleteCampaign with Catalog set to a value outside the Catalog enum and a well-formed CampaignIdentifier. Expect the set written '[Sandbox, AWS]'; observed '[AWS, Sandbox]'.
2. GetCampaignTemplate with a bad-case Catalog (e.g. 'SANDBOX') and a valid tmpl- identifier. Expect '[Sandbox, AWS]'; observed '[AWS, Sandbox]'.
3. ListCampaigns with Catalog valid and Sort={SortBy:'<not an enum value>', SortOrder:'ASCENDING'}. Expect '[CREATED_AT, NAME, STATE, START_ON]' and the member path 'Sort.SortBy'; observed '[NAME, STATE, START_ON, CREATED_AT]'.
4. ListSocialConnections with Platform set outside the enum. Expect '[FACEBOOK, X, LINKEDIN]'; observed '[FACEBOOK, LINKEDIN, X]'.

To confirm a fix, re-replay partnercentral-marketing-campaign-request-validation-errors#task#5 and every binding in Issue-Trace-Ids.
