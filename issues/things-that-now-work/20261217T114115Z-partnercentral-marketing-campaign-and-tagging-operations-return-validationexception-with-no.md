Issue-Source: trace-sweep-divergence
Issue-Trace: partnercentral-marketing-campaign-asset-identifier-pattern-validation
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: partnercentral-marketing-campaign-asset-identifier-pattern-validation partnercentral-marketing-campaign-request-validation-errors partnercentral-marketing-campaign-tag-and-social-connection-refusals
Issue-Shape-Id: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Key: partnercentral-marketing|GetCampaignAsset|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|GetCampaignAsset|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|GetCampaignAsset|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|CreateCampaign|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|CreateCampaign|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|CreateCampaign|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|GetCampaign|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|GetCampaign|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|GetCampaign|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|UpdateCampaign|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|UpdateCampaign|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|UpdateCampaign|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|DeleteCampaignAsset|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|DeleteCampaignAsset|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|DeleteCampaignAsset|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|DeleteCampaign|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|DeleteCampaign|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|DeleteCampaign|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|ListTagsForResource|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|ListTagsForResource|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|ListTagsForResource|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|UntagResource|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|UntagResource|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|UntagResource|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|DeleteSocialConnection|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|DeleteSocialConnection|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|DeleteSocialConnection|4xx->4xx|$.Reason
Issue-Finder-Service: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Trace-Services: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Commit: 1e201cc24304a972e38fafa66718a8f3e4734d05

# Campaign and tagging operations return ValidationException with no Message, Reason or FieldList

> _Note: this issue was identified against the code base at commit `1e201cc24304a972e38fafa66718a8f3e4734d05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCampaignAsset

## Description
Every partnercentral-marketing operation in this bundle refuses a constraint-violating input with the correct HTTP status 400, but the ValidationException it returns carries NONE of the exception's modeled members: the replayed response has nothing at $.Message, nothing at $.Reason and nothing at $.FieldList. The status is right and the body is empty of everything a client reads.

Shared Smithy grounding for all nine causes: ValidationException (errorKind client, httpError 400) models Message (target ErrorMessage, REQUIRED, @length 1..1024, "Error message."), Reason (enum ValidationExceptionReason: FIELD_VALIDATION_FAILED | CANNOT_PARSE | OTHER | CAMPAIGN_INCOMPLETE) and FieldList (ValidationExceptionFieldList of ValidationExceptionField{Name REQUIRED, FieldId, Message REQUIRED, Code: ValidationExceptionFieldCode}). The shape doc states a caller "branches on Reason, and where the rejection is attributable to particular fields it reads FieldList rather than parsing Message", and FieldList is documented as "Every field that failed, not just the first." The service's protocol is rpcv2Cbor and no member carries a jsonName, so these three serialize under exactly the member names Message, Reason and FieldList.

The general requirement, for every cause below: a constraint failure attributable to request fields must serialize Reason = FIELD_VALIDATION_FAILED, a FieldList entry per failing constraint ({Name = the member as the request names it, Code = the matching ValidationExceptionFieldCode, Message = the constraint clause}), and a Message of the fixed form "<N> validation error[s] detected: " followed by, joined with "; ", one "Value at '<Member>' failed to satisfy constraint: <constraint clause>" per failure. In that template the fixed text is " validation error(s) detected: ", "Value at '", "' failed to satisfy constraint: " and the clause stem ("Member must satisfy regular expression pattern: ", "Member must have length greater than or equal to ", "Member must satisfy enum value set: ", "Member must have value greater than or equal to "); the variable parts are the member name, taken from the request, and the limit / pattern / enum set, taken from the model. The rejected value is never part of the message. The counts and member names quoted below are the template filled in for each cause's request, not literals to hard-code.

There are 9 causes; all 9 must be closed before this issue is resolved.

--------------------------------------------------
Cause 1 of 9: GetCampaignAsset does not report the two CampaignAssetIdentifier failures.

AWS: an identifier that both mismatches the pattern and is too short fails TWO constraints, and AWS reports both. Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'CampaignAssetIdentifier', Code 'PATTERN_MISMATCH', Message 'Member must satisfy regular expression pattern: ast-[0-9a-z]{13}'}, {Name 'CampaignAssetIdentifier', Code 'VALUE_TOO_SHORT', Message 'Member must have length greater than or equal to 17'}]; Message "2 validation errors detected: Value at 'CampaignAssetIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ast-[0-9a-z]{13}; Value at 'CampaignAssetIdentifier' failed to satisfy constraint: Member must have length greater than or equal to 17". Note the plural head and the "; " join: recorded behavior, consistent with the FieldList doc "Every field that failed, not just the first".

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: a partner UI that highlights the offending field and picks its own wording cannot do so -- there is no Code to branch on and no Name to point at -- and a client that reads Message gets nothing at all, even though Message is a REQUIRED member.

Fix: the ValidationException response serializer / constraint-failure response builder shared by the generated request walk's `validate` stage, not GetCampaignAsset's handler -- it must emit Message, Reason and FieldList under those member names.

Traces: partnercentral-marketing-campaign-asset-identifier-pattern-validation#task#1.

--------------------------------------------------
Cause 2 of 9: CreateCampaign does not report the CampaignTemplateId pattern failure.

AWS: Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'CampaignTemplateId', Code 'PATTERN_MISMATCH', Message 'Member must satisfy regular expression pattern: tmpl-[0-9a-z]{13}'}]; Message "1 validation error detected: Value at 'CampaignTemplateId' failed to satisfy constraint: Member must satisfy regular expression pattern: tmpl-[0-9a-z]{13}" (the pattern is the model's @pattern with its ^ and $ anchors stripped).

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: the caller cannot tell which of CreateCampaign's many members was refused, so it cannot correct the request.

Fix: same shared ValidationException response serializer.

Traces: partnercentral-marketing-campaign-request-validation-errors#task#1.

--------------------------------------------------
Cause 3 of 9: GetCampaign does not report the CampaignIdentifier pattern failure.

AWS: Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'CampaignIdentifier', Code 'PATTERN_MISMATCH', Message 'Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}'}]; Message "1 validation error detected: Value at 'CampaignIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}" -- the clause advertises the full alternation (bare id or ARN), unanchored.

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: a client that compiles or displays the advertised pattern to repair an identifier has nothing to read.

Fix: same shared ValidationException response serializer.

Traces: partnercentral-marketing-campaign-request-validation-errors#task#2.

--------------------------------------------------
Cause 4 of 9: UpdateCampaign does not report the StartOn pattern failure.

AWS: Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'StartOn', Code 'PATTERN_MISMATCH', Message 'Member must satisfy regular expression pattern: \\d{4}-\\d{2}-\\d{2}'}]; Message "1 validation error detected: Value at 'StartOn' failed to satisfy constraint: Member must satisfy regular expression pattern: \\d{4}-\\d{2}-\\d{2}".

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: a caller sending a date in the wrong form is told only that something was wrong, not that StartOn must be YYYY-MM-DD.

Fix: same shared ValidationException response serializer.

Traces: partnercentral-marketing-campaign-request-validation-errors#task#3.

--------------------------------------------------
Cause 5 of 9: DeleteCampaignAsset does not report the CampaignAssetIdentifier pattern failure.

AWS: Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'CampaignAssetIdentifier', Code 'PATTERN_MISMATCH', Message 'Member must satisfy regular expression pattern: ast-[0-9a-z]{13}'}]; Message "1 validation error detected: Value at 'CampaignAssetIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ast-[0-9a-z]{13}".

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: a destructive call is refused with an unreadable reason, so a client cannot distinguish a malformed identifier from a missing asset.

Fix: same shared ValidationException response serializer.

Traces: partnercentral-marketing-campaign-request-validation-errors#task#4.

--------------------------------------------------
Cause 6 of 9: DeleteCampaign does not report the Catalog enum failure.

AWS: Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'Catalog', Code 'INVALID_VALUE', Message 'Member must satisfy enum value set: [Sandbox, AWS]'}]; Message "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [Sandbox, AWS]". The enum set and its order come from the model's catalog enum; Code INVALID_VALUE is the ValidationExceptionFieldCode documented for "The value is not one this member accepts".

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: a client cannot learn the accepted catalog values from the refusal, which is the whole point of the enum clause.

Fix: same shared ValidationException response serializer (enum branch).

Traces: partnercentral-marketing-campaign-request-validation-errors#task#5.

--------------------------------------------------
Cause 7 of 9: ListTagsForResource does not report the ResourceArn pattern failure.

AWS: Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'ResourceArn', Code 'PATTERN_MISMATCH', Message 'Member must satisfy regular expression pattern: arn:[\\w+=/,.@-]+:partnercentral:[\\w+=/,.@-]*:[0-9]{12}:catalog/([a-zA-Z]+)/campaign/[\\w+=,.@-]+'}]; Message "1 validation error detected: Value at 'ResourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\\w+=/,.@-]+:partnercentral:[\\w+=/,.@-]*:[0-9]{12}:catalog/([a-zA-Z]+)/campaign/[\\w+=,.@-]+".

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: a tagging client given a malformed ARN gets no indication that ResourceArn is the member at fault.

Fix: same shared ValidationException response serializer.

Traces: partnercentral-marketing-campaign-tag-and-social-connection-refusals#task#1.

--------------------------------------------------
Cause 8 of 9: UntagResource does not report the TagKeys list-length failure.

AWS: an empty TagKeys list fails the collection's minimum size. Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'TagKeys', Code 'VALUE_TOO_SHORT', Message 'Member must have length greater than or equal to 1'}]; Message "1 validation error detected: Value at 'TagKeys' failed to satisfy constraint: Member must have length greater than or equal to 1". Note that a collection size violation is reported with the length clause and Code VALUE_TOO_SHORT, naming the list member itself (not an index path).

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: a client sending an empty key list cannot distinguish this from any other rejection.

Fix: same shared ValidationException response serializer (collection-length branch).

Traces: partnercentral-marketing-campaign-tag-and-social-connection-refusals#task#2.

--------------------------------------------------
Cause 9 of 9: DeleteSocialConnection does not report the Identifier pattern failure.

AWS: Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'Identifier', Code 'PATTERN_MISMATCH', Message 'Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/social-connection/)?sc-[0-9a-z]{13}'}]; Message "1 validation error detected: Value at 'Identifier' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/social-connection/)?sc-[0-9a-z]{13}".

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: same as above -- the refusal is unattributable to a member.

Fix: same shared ValidationException response serializer.

Traces: partnercentral-marketing-campaign-tag-and-social-connection-refusals#task#3.

--------------------------------------------------
Related open issue, which does NOT cover these: "ValidationException messages for input-constraint failures are built wrong in three ways" (20261216T192317Z-partnercentral-marketing-validationexception-messages-for-input-constraint-failures-are-built.md) reports that the Message TEXT is mis-assembled (rejected value interpolated, wire-cased member name, anchored pattern). That issue explicitly records Reason and FieldList as "not claimed as a cause (never reached)". This issue is the distinct and more basic defect its replay could not reach: on the wire the exception carries no Message, Reason or FieldList at all. Fixing the text template does not populate the members, and populating the members does not fix the template, so both must be closed.

## Evidence
Replay of trace set simparity-wire-aws-v1: 84 of 84 steps mismatched, score 0.0%; 13 divergence clusters, all partnercentral-marketing, all with the identical signature "status=400->400 | keys=$.FieldList,$.Message,$.Reason". The emulator's status is correct in every case; only the body diverges.

Cause 1 -- fixture partnercentral-marketing-campaign-asset-identifier-pattern-validation, step task#1, GetCampaignAsset:
  expected $.Reason    = 'FIELD_VALIDATION_FAILED'                       actual: None (key absent)
  expected $.FieldList = [{'Code': 'PATTERN_MISMATCH', 'Message': 'Member must satisfy regular expression pattern: ast-[0-9a-z]{13}', 'Name': 'CampaignAssetIdentifier'}, {'Code': 'VALUE_TOO_SHORT', 'Message': 'Member must have length greater than or equal to 17', 'Name': 'CampaignAssetIdentifier'}]                                               actual: None (key absent)
  expected $.Message   = "2 validation errors detected: Value at 'CampaignAssetIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ast-[0-9a-z]{13}; Value at 'CampaignAssetIdentifier' failed to satisfy constraint: Member must have length greater than or equal to 17"                                   actual: None (key absent)

Cause 2 -- partnercentral-marketing-campaign-request-validation-errors#task#1, CreateCampaign: expected Reason 'FIELD_VALIDATION_FAILED', FieldList [{Code 'PATTERN_MISMATCH', Name 'CampaignTemplateId', Message 'Member must satisfy regular expression pattern: tmpl-[0-9a-z]{13}'}], Message "1 validation error detected: Value at 'CampaignTemplateId' failed to satisfy constraint: Member must satisfy regular expression pattern: tmpl-[0-9a-z]{13}"; all three absent.

Cause 3 -- partnercentral-marketing-campaign-request-validation-errors#task#2, GetCampaign: expected FieldList [{Code 'PATTERN_MISMATCH', Name 'CampaignIdentifier', Message 'Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}'}] and the matching single-error Message; all three absent.

Cause 4 -- partnercentral-marketing-campaign-request-validation-errors#task#3, UpdateCampaign: expected FieldList [{Code 'PATTERN_MISMATCH', Name 'StartOn', Message 'Member must satisfy regular expression pattern: \\d{4}-\\d{2}-\\d{2}'}]; all three absent.

Cause 5 -- partnercentral-marketing-campaign-request-validation-errors#task#4, DeleteCampaignAsset: expected FieldList [{Code 'PATTERN_MISMATCH', Name 'CampaignAssetIdentifier', Message 'Member must satisfy regular expression pattern: ast-[0-9a-z]{13}'}]; all three absent.

Cause 6 -- partnercentral-marketing-campaign-request-validation-errors#task#5, DeleteCampaign: expected FieldList [{Code 'INVALID_VALUE', Name 'Catalog', Message 'Member must satisfy enum value set: [Sandbox, AWS]'}] and Message "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [Sandbox, AWS]"; all three absent.

Cause 7 -- partnercentral-marketing-campaign-tag-and-social-connection-refusals#task#1, ListTagsForResource: expected FieldList [{Code 'PATTERN_MISMATCH', Name 'ResourceArn', Message 'Member must satisfy regular expression pattern: arn:[\\w+=/,.@-]+:partnercentral:[\\w+=/,.@-]*:[0-9]{12}:catalog/([a-zA-Z]+)/campaign/[\\w+=,.@-]+'}]; all three absent.

Cause 8 -- partnercentral-marketing-campaign-tag-and-social-connection-refusals#task#2, UntagResource: expected FieldList [{Code 'VALUE_TOO_SHORT', Name 'TagKeys', Message 'Member must have length greater than or equal to 1'}]; all three absent.

Cause 9 -- partnercentral-marketing-campaign-tag-and-social-connection-refusals#task#3, DeleteSocialConnection: expected FieldList [{Code 'PATTERN_MISMATCH', Name 'Identifier', Message 'Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/social-connection/)?sc-[0-9a-z]{13}'}]; all three absent.

Smithy evidence (services/service-com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator/smithy-model/...): ValidationException$Message is REQUIRED (ErrorMessage, @length 1..1024); ValidationException$Reason is enum FIELD_VALIDATION_FAILED|CANNOT_PARSE|OTHER|CAMPAIGN_INCOMPLETE; ValidationException$FieldList is a list of ValidationExceptionField{Name REQUIRED, FieldId, Message REQUIRED, Code}; ValidationExceptionFieldCode includes PATTERN_MISMATCH, VALUE_TOO_SHORT and INVALID_VALUE with exactly the meanings used above. Protocol rpcv2Cbor, no jsonName on any of the three, so the wire keys are Message/Reason/FieldList.

Hypothesis (not stated by the model or the recordings): because the status, the error code and -- per the related behavioral issue -- some message text are produced, the exception is probably being serialized under keys other than its modeled member names, or its members are dropped by the error serializer, rather than the validation check failing to fire.

## Steps to Reproduce
Against the emulator in us-east-1 (the only Region partnercentral-marketing publishes), using any rpcv2Cbor client for PartnerCentral Marketing. In each step the call must be refused with HTTP 400 / ValidationException; then inspect the DESERIALIZED error body, not just the code.

1. GetCampaignAsset with a CampaignAssetIdentifier that is both too short and off-pattern (e.g. fewer than 17 characters and not matching ast-[0-9a-z]{13}). Expect Reason='FIELD_VALIDATION_FAILED', a two-entry FieldList (PATTERN_MISMATCH then VALUE_TOO_SHORT, both Name='CampaignAssetIdentifier') and a Message beginning "2 validation errors detected: ". Observed: Message, Reason and FieldList are all missing from the body.
2. CreateCampaign with CampaignTemplateId off @pattern tmpl-[0-9a-z]{13}.
3. GetCampaign with CampaignIdentifier matching neither camp-[A-Za-z0-9]{13} nor the campaign ARN form.
4. UpdateCampaign with StartOn not of the form \\d{4}-\\d{2}-\\d{2}.
5. DeleteCampaignAsset with CampaignAssetIdentifier off @pattern ast-[0-9a-z]{13}.
6. DeleteCampaign with Catalog set to a value outside the catalog enum.
7. ListTagsForResource with a ResourceArn that is not a campaign ARN.
8. UntagResource with TagKeys=[] (empty list).
9. DeleteSocialConnection with Identifier matching neither sc-[0-9a-z]{13} nor the social-connection ARN form.

In all nine the expected body carries Reason, a one-entry FieldList naming the member with its Code and constraint clause, and the "1 validation error detected: Value at '<Member>' failed to satisfy constraint: <clause>" Message; the emulator returns 400 with none of them.

To confirm a fix, re-replay the representative step (fixture partnercentral-marketing-campaign-asset-identifier-pattern-validation, step task#1) and every binding in Issue-Trace-Ids.
