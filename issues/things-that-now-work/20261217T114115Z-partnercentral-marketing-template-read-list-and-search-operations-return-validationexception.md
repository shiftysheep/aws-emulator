Issue-Source: trace-sweep-divergence
Issue-Trace: partnercentral-marketing-get-campaign-template-identifier-letter-case
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: partnercentral-marketing-get-campaign-template-identifier-letter-case partnercentral-marketing-template-and-campaign-read-input-bounds partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds partnercentral-marketing-list-campaigns-identifier-forms partnercentral-marketing-list-campaigns-identifier-length-bounds partnercentral-marketing-list-campaigns-sort-key-enum partnercentral-marketing-list-campaigns-state-filter-values partnercentral-marketing-list-campaigns-states-count-bounds partnercentral-marketing-list-social-connections-platform-enum partnercentral-marketing-search-campaign-templates-collection-filter-size-bounds partnercentral-marketing-search-campaign-templates-language-filter-enum partnercentral-marketing-search-campaign-templates-language-filter-size-bounds partnercentral-marketing-search-campaign-templates-theme-filter-enum partnercentral-marketing-search-campaign-templates-themes-filter-size-bounds partnercentral-marketing-search-campaign-templates-use-case-filter-size-bounds partnercentral-marketing-search-templates-aws-services-filter-bounds partnercentral-marketing-search-templates-customer-segment-filter-bounds partnercentral-marketing-search-templates-customer-segment-values partnercentral-marketing-search-templates-industry-filter-bounds partnercentral-marketing-search-templates-industry-values partnercentral-marketing-search-templates-search-text-length
Issue-Shape-Id: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Key: partnercentral-marketing|GetCampaignTemplate|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|GetCampaignTemplate|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|GetCampaignTemplate|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|ListCampaigns|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|ListCampaigns|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|ListCampaigns|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|ListSocialConnections|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|ListSocialConnections|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|ListSocialConnections|4xx->4xx|$.Reason
Issue-Key: partnercentral-marketing|SearchCampaignTemplates|4xx->4xx|$.FieldList
Issue-Key: partnercentral-marketing|SearchCampaignTemplates|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|SearchCampaignTemplates|4xx->4xx|$.Reason
Issue-Finder-Service: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Trace-Services: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Commit: 1e201cc24304a972e38fafa66718a8f3e4734d05

# Template read, list and search operations return ValidationException with no Message, Reason or FieldList

> _Note: this issue was identified against the code base at commit `1e201cc24304a972e38fafa66718a8f3e4734d05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCampaignTemplate

## Description
The read, list and search operations of partnercentral-marketing refuse a constraint-violating input with the correct HTTP status 400, but the ValidationException they return carries NONE of the exception's modeled members: the replayed response has nothing at $.Message, nothing at $.Reason and nothing at $.FieldList. These four clusters cover 75 of the corpus's 84 mismatched steps, so this is the dominant shape of the failure.

Shared Smithy grounding for all four causes: ValidationException (errorKind client, httpError 400) models Message (target ErrorMessage, REQUIRED, @length 1..1024), Reason (enum ValidationExceptionReason: FIELD_VALIDATION_FAILED | CANNOT_PARSE | OTHER | CAMPAIGN_INCOMPLETE) and FieldList (ValidationExceptionFieldList of ValidationExceptionField{Name REQUIRED, FieldId, Message REQUIRED, Code: ValidationExceptionFieldCode}). The shape doc states a caller "branches on Reason, and where the rejection is attributable to particular fields it reads FieldList rather than parsing Message, which is prose and may change". The protocol is rpcv2Cbor and none of the three members carries a jsonName, so they serialize under exactly the names Message, Reason and FieldList.

The general requirement, for every cause below: a field-attributable constraint failure must serialize Reason = FIELD_VALIDATION_FAILED, one FieldList entry per failing constraint ({Name = the member as the request names it, Message = the constraint clause, Code = the matching ValidationExceptionFieldCode where one applies}), and a Message of the fixed form "<N> validation error[s] detected: " + "Value at '<Member>' failed to satisfy constraint: <clause>", multiple failures joined with "; ". The fixed text is that scaffolding and the clause stem; the variable parts are the member name from the request and the limit / enum set from the model. The rejected value never appears.

There are 4 causes; all 4 must be closed before this issue is resolved.

--------------------------------------------------
Cause 1 of 4: GetCampaignTemplate does not report the Catalog enum failure.

AWS: Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'Catalog', Code 'INVALID_VALUE', Message 'Member must satisfy enum value set: [Sandbox, AWS]'}]; Message "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [Sandbox, AWS]". The enum set and its order are the model's catalog enum; Code INVALID_VALUE is the ValidationExceptionFieldCode documented as "The value is not one this member accepts".

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: a client cannot discover the accepted catalog values from the refusal, and a partner UI has no Code to branch on and no Name to highlight.

Fix: the shared ValidationException response serializer / constraint-failure response builder used by the generated request walk's `validate` stage (enum branch), not GetCampaignTemplate's handler.

Traces: partnercentral-marketing-get-campaign-template-identifier-letter-case#task#1, plus task#2 of the same fixture and partnercentral-marketing-template-and-campaign-read-input-bounds#task#6, #task#7, #task#8 (5 steps in the cluster).

--------------------------------------------------
Cause 2 of 4: ListCampaigns does not report the CampaignIdentifiers collection-size failure.

AWS: an empty CampaignIdentifiers filter list fails the collection's minimum size. Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'CampaignIdentifiers', Code 'VALUE_TOO_SHORT', Message 'Member must have length greater than or equal to 1'}]; Message "1 validation error detected: Value at 'CampaignIdentifiers' failed to satisfy constraint: Member must have length greater than or equal to 1". A collection-size violation names the list member itself, with the length clause and Code VALUE_TOO_SHORT -- not an indexed element path.

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: a paginating client that over- or under-fills a filter list cannot tell which filter member was refused, so it cannot repair the page request. This is the largest cluster in the corpus (25 steps across the ListCampaigns identifier-forms, identifier-length-bounds, sort-key-enum, state-filter-values and states-count-bounds fixtures), so every ListCampaigns input refusal is unreadable.

Fix: same shared ValidationException response serializer (collection-length branch).

Traces: partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds#task#1 (cluster representative; the cluster also covers that fixture's task#2-#4, partnercentral-marketing-list-campaigns-identifier-forms#task#1-#3, -identifier-length-bounds#task#1-#4, -sort-key-enum#task#1-#7, -state-filter-values#task#1-#2, -states-count-bounds#task#1-#3 and partnercentral-marketing-template-and-campaign-read-input-bounds#task#4-#5).

--------------------------------------------------
Cause 3 of 4: ListSocialConnections does not report the Platform enum failure.

AWS: Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'Platform', Code 'INVALID_VALUE', Message 'Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]'}]; Message "1 validation error detected: Value at 'Platform' failed to satisfy constraint: Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]". The set and its order come from the social-platform enum in the model.

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: a client filtering social connections by platform is given no list of accepted platforms and no indication that Platform is the member at fault.

Fix: same shared ValidationException response serializer (enum branch).

Traces: partnercentral-marketing-list-social-connections-platform-enum#task#1 (cluster also covers task#2 and task#3 of that fixture).

--------------------------------------------------
Cause 4 of 4: SearchCampaignTemplates does not report the MaxResults range failure.

AWS: a MaxResults below the modeled minimum fails the range constraint. Reason 'FIELD_VALIDATION_FAILED'; FieldList [{Name 'MaxResults', Message 'Member must have value greater than or equal to 1'}]; Message "1 validation error detected: Value at 'MaxResults' failed to satisfy constraint: Member must have value greater than or equal to 1". Note, as recorded behavior, that the range entry carries Name and Message but NO Code -- unlike the pattern, length and enum entries above -- so the serializer must leave Code unset for a range failure rather than inventing one; the bound (1) is the model's @range minimum and the only variable part besides the member name.

Emulator: HTTP 400 with $.Message, $.Reason and $.FieldList all absent.

Why: this is the corpus's widest cluster by step count (42 steps across the SearchCampaignTemplates collection-filter, language-filter, theme/themes-filter, use-case-filter and aws-services-filter fixtures): every template search refused for a bad input returns an empty error body, so a search client can neither display nor branch on the reason.

Fix: same shared ValidationException response serializer (range branch), including the no-Code rule for range entries.

Traces: partnercentral-marketing-search-campaign-templates-collection-filter-size-bounds#task#1 (cluster also covers that fixture's task#2-#4, -language-filter-enum#task#1-#4, -language-filter-size-bounds#task#1-#4, -theme-filter-enum#task#1-#3, -themes-filter-size-bounds#task#1-#4, -use-case-filter-size-bounds#task#1-#4 and partnercentral-marketing-search-templates-aws-services-filter-bounds#task#1-#2).

--------------------------------------------------
Related open issue, which does NOT cover these: "ValidationException messages for input-constraint failures are built wrong in three ways" (20261216T192317Z-partnercentral-marketing-validationexception-messages-for-input-constraint-failures-are-built.md) reports mis-assembled Message TEXT and records Reason/FieldList as "not claimed as a cause (never reached)". This issue is the separate, more basic defect: on the wire the exception carries no Message, Reason or FieldList at all. Note also that that issue's recordings advertise the catalog enum set as "[AWS, Sandbox]" while this corpus records "[Sandbox, AWS]"; the requirement is the set and order the service model declares, which the fix must render rather than hard-code.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up: /__admin/health 200, data listener accepting): 84 of 84 steps mismatched, score 0.0%, 13 divergence clusters, all partnercentral-marketing, all with the identical signature "status=400->400 | keys=$.FieldList,$.Message,$.Reason". The four clusters bundled here account for 75 of the 84 steps. Status and error class are correct everywhere; only the body diverges.

Cause 1 -- fixture partnercentral-marketing-get-campaign-template-identifier-letter-case, step task#1, GetCampaignTemplate (5 steps in cluster):
  expected $.Reason    = 'FIELD_VALIDATION_FAILED'                                    actual: None (key absent)
  expected $.FieldList = [{'Code': 'INVALID_VALUE', 'Message': 'Member must satisfy enum value set: [Sandbox, AWS]', 'Name': 'Catalog'}]   actual: None (key absent)
  expected $.Message   = "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [Sandbox, AWS]"                                     actual: None (key absent)

Cause 2 -- partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds#task#1, ListCampaigns (25 steps in cluster):
  expected $.FieldList = [{'Code': 'VALUE_TOO_SHORT', 'Message': 'Member must have length greater than or equal to 1', 'Name': 'CampaignIdentifiers'}]
  expected $.Message   = "1 validation error detected: Value at 'CampaignIdentifiers' failed to satisfy constraint: Member must have length greater than or equal to 1"
  expected $.Reason    = 'FIELD_VALIDATION_FAILED'   -- all three absent in the actual body.

Cause 3 -- partnercentral-marketing-list-social-connections-platform-enum#task#1, ListSocialConnections (3 steps in cluster):
  expected $.FieldList = [{'Code': 'INVALID_VALUE', 'Message': 'Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]', 'Name': 'Platform'}]
  expected $.Message   = "1 validation error detected: Value at 'Platform' failed to satisfy constraint: Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]"
  expected $.Reason    = 'FIELD_VALIDATION_FAILED'   -- all three absent.

Cause 4 -- partnercentral-marketing-search-campaign-templates-collection-filter-size-bounds#task#1, SearchCampaignTemplates (42 steps in cluster):
  expected $.FieldList = [{'Message': 'Member must have value greater than or equal to 1', 'Name': 'MaxResults'}]  (no Code member on a range entry)
  expected $.Message   = "1 validation error detected: Value at 'MaxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"
  expected $.Reason    = 'FIELD_VALIDATION_FAILED'   -- all three absent.

Smithy evidence (services/service-com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator/smithy-model/...): ValidationException$Message REQUIRED (ErrorMessage, @length 1..1024); ValidationException$Reason enum FIELD_VALIDATION_FAILED|CANNOT_PARSE|OTHER|CAMPAIGN_INCOMPLETE, documented as "The single coarse reason the request was rejected"; ValidationException$FieldList a list of ValidationExceptionField{Name REQUIRED, FieldId, Message REQUIRED, Code}, documented "Every field that failed, not just the first"; ValidationExceptionFieldCode includes INVALID_VALUE and VALUE_TOO_SHORT with the meanings used above. Service protocol rpcv2Cbor, authScheme sigv4, endpointPrefix partnercentral-marketing; no jsonName on any of the three members, so the wire keys are Message/Reason/FieldList.

Hypothesis (neither the model nor the recordings state this): since the 400 status and the ValidationException class are produced, the members are most likely dropped or emitted under non-modeled keys by the error serializer, rather than the validation checks failing to fire.

## Steps to Reproduce
Against the emulator in us-east-1 (the only Region partnercentral-marketing publishes), with any rpcv2Cbor PartnerCentral Marketing client. Each call must be refused HTTP 400 / ValidationException; then inspect the DESERIALIZED error body, not just the code.

1. GetCampaignTemplate with Catalog set to a value outside the catalog enum (e.g. wrong letter case). Expect Reason='FIELD_VALIDATION_FAILED', FieldList=[{Name:'Catalog', Code:'INVALID_VALUE', Message:'Member must satisfy enum value set: [Sandbox, AWS]'}] and Message "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [Sandbox, AWS]". Observed: all three members missing from the body.
2. ListCampaigns with CampaignIdentifiers=[] (empty filter list). Expect FieldList=[{Name:'CampaignIdentifiers', Code:'VALUE_TOO_SHORT', Message:'Member must have length greater than or equal to 1'}] and the matching single-error Message. The same empty body is returned for every other ListCampaigns input refusal (identifier forms, identifier length, sort-key enum, state filter values, states count).
3. ListSocialConnections with Platform set outside [FACEBOOK, X, LINKEDIN]. Expect FieldList=[{Name:'Platform', Code:'INVALID_VALUE', Message:'Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]'}].
4. SearchCampaignTemplates with MaxResults=0 (below the model's @range minimum of 1). Expect FieldList=[{Name:'MaxResults', Message:'Member must have value greater than or equal to 1'}] with NO Code member, and Message "1 validation error detected: Value at 'MaxResults' failed to satisfy constraint: Member must have value greater than or equal to 1". The same empty body is returned for the language, theme, use-case, collection and AWS-services filter size/enum refusals.

To confirm a fix, re-replay the representative step (fixture partnercentral-marketing-get-campaign-template-identifier-letter-case, step task#1) and every binding in Issue-Trace-Ids.
