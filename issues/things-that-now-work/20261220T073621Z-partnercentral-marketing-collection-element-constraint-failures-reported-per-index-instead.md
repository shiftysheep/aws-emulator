Issue-Source: trace-sweep-divergence
Issue-Trace: partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds partnercentral-marketing-list-campaigns-identifier-forms partnercentral-marketing-list-campaigns-identifier-length-bounds partnercentral-marketing-list-campaigns-state-filter-values partnercentral-marketing-search-campaign-templates-language-filter-enum partnercentral-marketing-search-campaign-templates-theme-filter-enum partnercentral-marketing-search-templates-customer-segment-values partnercentral-marketing-search-templates-industry-values partnercentral-marketing-template-and-campaign-read-input-bounds
Issue-Shape-Id: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Key: partnercentral-marketing|ListCampaigns|4xx->4xx|$.FieldList[*]
Issue-Key: partnercentral-marketing|ListCampaigns|4xx->4xx|$.FieldList[*].Name
Issue-Key: partnercentral-marketing|SearchCampaignTemplates|4xx->4xx|$.FieldList[*]
Issue-Related: 20261217T114115Z-partnercentral-marketing-template-read-list-and-search-operations-return-validationexception.md
Issue-Related: 20261220T073621Z-partnercentral-marketing-validationexception-enum-value-set-lists-rendered-in-model.md
Issue-Finder-Service: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Trace-Services: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Commit: ff883235c9af1f3f63a8835ce62b814bae3ce0fd

# Collection element constraint failures reported per index instead of aggregated on the list member

> _Note: this issue was identified against the code base at commit `ff883235c9af1f3f63a8835ce62b814bae3ce0fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCampaigns

## Description
When an ELEMENT of a modeled list input violates a constraint declared on the list's member target, partnercentral-marketing reports the failure against the LIST member as a single aggregated entry. The emulator instead reports it against an indexed element path, one entry per violated constraint, and attaches a Code. So the FieldList entry's Name, its Message, its Code and the error COUNT in Message all diverge, on every operation that takes a filter list.

Shared grounding for all four causes. Smithy: ValidationException models FieldList as ValidationExceptionField{Name REQUIRED -- documented as "the member of the request that failed, as the request names it" -- Message REQUIRED, Code: ValidationExceptionFieldCode} and Message as REQUIRED prose; protocol rpcv2Cbor, no jsonName. Recorded behavior for the collection shape: AWS emits exactly ONE entry whose Name is the request's list member (no index, no '.Member' suffix), whose Message is the fixed text "Member must satisfy constraint: [" + every constraint declared on the member target, each as its own clause, + ", Member must not be null]", and which carries NO Code member at all; Message then counts that aggregate as ONE validation error: "1 validation error detected: Value at '<ListMember>' failed to satisfy constraint: Member must satisfy constraint: [...]". The fixed text is that scaffolding; the variable parts are the list member's name from the request and the clause set derived from the model (length bounds, pattern source without the ^ and $ anchors, or enum value set). The rejected element's value and its index never appear. Note this holds regardless of WHICH constraint the element actually broke -- the aggregate is the same sentence for a bad pattern, a short value or a bad enum member -- which is exactly what the emulator's per-violation entries cannot express.

There are 4 causes; all 4 must be closed before this issue is resolved.

--------------------------------------------------
Cause 1 of 4: ListCampaigns reports a CampaignIdentifiers element that fails the identifier pattern at an indexed path.

AWS: 400 ValidationException with FieldList = [{Name 'CampaignIdentifiers', Message 'Member must satisfy constraint: [Member must have length less than or equal to 200, Member must have length greater than or equal to 18, Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}, Member must not be null]'}] -- no Code -- and Message "1 validation error detected: Value at 'CampaignIdentifiers' failed to satisfy constraint: Member must satisfy constraint: [...same clause set...]". Smithy: ListCampaigns.CampaignIdentifiers -> CampaignIdentifierList (@length 1..100) whose member targets CampaignIdentifier (@length 18..200, @pattern ^(arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}$); the clause order within the brackets (max length, then min length, then pattern, then not-null) and the dropping of the regex anchors are recorded behavior only.

Emulator: FieldList = [{Name 'CampaignIdentifiers.2.Member', Message 'Member must satisfy regular expression pattern: (arn:...)?camp-[A-Za-z0-9]{13}', Code 'PATTERN_MISMATCH'}] and Message "1 validation error detected: Value at 'CampaignIdentifiers.2.Member' failed to satisfy constraint: Member must satisfy regular expression pattern: ...".

Why: ValidationExceptionField.Name is documented as the member as the request names it, and a partner UI highlights the field by that name -- 'CampaignIdentifiers.2.Member' matches no request member, so the UI highlights nothing. The emulator also leaks the element index, which AWS never discloses, and sets a Code where AWS sends none, so a client branching on Code sees a value the service does not send for this class.

Fix: the shared request-validation layer's collection walk -- a member-target constraint failure inside a list must be folded into one aggregate entry keyed on the list member, with the full modeled clause set and no Code, instead of being emitted per element and per constraint.

Traces: partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds#task#4 (cluster also covers partnercentral-marketing-list-campaigns-identifier-forms#task#1, -identifier-length-bounds#task#3 and -state-filter-values#task#1).

--------------------------------------------------
Cause 2 of 4: a CampaignIdentifiers element that breaks TWO constraints is reported as two indexed errors instead of one aggregate.

AWS: still exactly one entry {Name 'CampaignIdentifiers', Message 'Member must satisfy constraint: [Member must have length less than or equal to 200, Member must have length greater than or equal to 18, Member must satisfy regular expression pattern: (arn:...)?camp-[A-Za-z0-9]{13}, Member must not be null]'} and Message "1 validation error detected: ..." -- the count is 1 however many constraints the element breaks, because the aggregate is per list member, not per violation.

Emulator: two entries, both Name 'CampaignIdentifiers.1.Member' (one Message 'Member must have length greater than or equal to 18' Code 'VALUE_TOO_SHORT', one Message 'Member must satisfy regular expression pattern: ...' Code 'PATTERN_MISMATCH'), and Message "2 validation errors detected: ...; ...".

Why: the leading count in Message is part of the error text, so a client (or an assertion) reading "2 validation errors detected" is told the request has two problems when the service reports one; FieldList length also differs, which breaks any client iterating it.

Fix: same collection walk -- stop emitting one entry per violated constraint for list elements.

Traces: partnercentral-marketing-list-campaigns-identifier-length-bounds#task#4.

--------------------------------------------------
Cause 3 of 4: SearchCampaignTemplates reports a bad Language filter element at an indexed path.

AWS: FieldList = [{Name 'Language', Message 'Member must satisfy constraint: [Member must satisfy enum value set: [de, ko, en, it, fr, es, ar, ja, pt-BR, id, zh-Hans, es-419, zh-Hant, tr], Member must not be null]'}] -- no Code -- and Message "1 validation error detected: Value at 'Language' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [...], Member must not be null]". Smithy: SearchCampaignTemplates.Language -> LanguageFilterList (@length 1..50) whose member targets enum AssetLanguage; the enum's emitted ORDER here is recorded behavior only (the model declares en, es, es-419, fr, de, it, pt-BR, id, tr, ja, ko, zh-Hans, zh-Hant, ar) and is the same per-enum order problem filed separately as "ValidationException enum value-set lists rendered in model declaration order".

Emulator: FieldList = [{Name 'Language.1.Member', Message 'Member must satisfy enum value set: [en, es, es-419, fr, de, it, pt-BR, id, tr, ja, ko, zh-Hans, zh-Hant, ar]', Code 'INVALID_VALUE'}] with the matching indexed Message -- so the entry is nested one level too deep, carries a Code AWS omits, and lacks both the "Member must satisfy constraint: [" wrapper and the ", Member must not be null" clause.

Why: this is the same structural defect on a search filter -- the member a search client must repair ('Language') is not named anywhere in the response.

Fix: same collection walk, enum-element branch (the aggregate wrapper must be applied to enum member targets too).

Traces: partnercentral-marketing-search-campaign-templates-language-filter-enum#task#1 (cluster also covers that fixture's task#2, -theme-filter-enum#task#1 and #task#2, -search-templates-customer-segment-values#task#1, -search-templates-industry-values#task#1 and -template-and-campaign-read-input-bounds#task#1 and #task#3 -- 8 steps).

--------------------------------------------------
Cause 4 of 4: when a scalar failure and a collection failure co-occur, SearchCampaignTemplates also orders the two FieldList entries the wrong way round.

AWS: with both MaxResults below its @range minimum and a bad Language element, FieldList = [{Name 'MaxResults', Message 'Member must have value greater than or equal to 1'}, {Name 'Language', Message 'Member must satisfy constraint: [Member must satisfy enum value set: [...], Member must not be null]'}] and Message "2 validation errors detected: Value at 'MaxResults' failed to satisfy constraint: Member must have value greater than or equal to 1; Value at 'Language' failed to satisfy constraint: Member must satisfy constraint: [...]" -- the scalar range entry FIRST, the collection aggregate second, with Message's clause order matching FieldList's. Smithy: SearchCampaignTemplates.MaxResults -> MaxResults @range 1..100; Language -> LanguageFilterList. Recorded behavior only for the relative order. Hypothesis: collection aggregates are appended after the scalar member entries rather than in request-member order.

Emulator: the Language entry first and MaxResults second, in both FieldList and Message, in addition to the indexed-path/Code/wrapper divergence of cause 3.

Why: FieldList[0] is what a client reports first and what golden comparisons key on, so the ordering is observable; combined with cause 3 it means neither entry matches the service's.

Fix: same collection walk plus the FieldList assembly order in the shared ValidationException builder; Message must be rendered from the same ordered list so the two never disagree.

Traces: partnercentral-marketing-search-campaign-templates-language-filter-enum#task#4.

--------------------------------------------------
Related open issues, which do NOT cover these causes: the two "... return ValidationException with no Message, Reason or FieldList" issues report the members being absent entirely; here they are present but structured against the wrong member. Clusters already owned by those issues (partnercentral-marketing-campaign-asset-identifier-pattern-validation#task#1, partnercentral-marketing-list-campaigns-sort-key-enum#task#7) are not bundled here.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up: /__admin/health 200, data listener accepting): 84 steps, 57 passed, 27 mismatched, score 67.9%, 12 clusters, all partnercentral-marketing. Status 400 -> 400 throughout; the divergences are in $.FieldList and $.Message.

Cause 1 -- partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds#task#4, ListCampaigns (4 steps in cluster):
  $.FieldList[0] expected {'Name': 'CampaignIdentifiers', 'Message': 'Member must satisfy constraint: [Member must have length less than or equal to 200, Member must have length greater than or equal to 18, Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}, Member must not be null]'}
                 actual   {'Name': 'CampaignIdentifiers.2.Member', 'Message': 'Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}', 'Code': 'PATTERN_MISMATCH'}
  $.Message expected "1 validation error detected: Value at 'CampaignIdentifiers' failed to satisfy constraint: Member must satisfy constraint: [...]"
            actual   "1 validation error detected: Value at 'CampaignIdentifiers.2.Member' failed to satisfy constraint: Member must satisfy regular expression pattern: ..."

Cause 2 -- partnercentral-marketing-list-campaigns-identifier-length-bounds#task#4, ListCampaigns:
  $.FieldList[0].Name expected 'CampaignIdentifiers', actual 'CampaignIdentifiers.1.Member'
  $.FieldList[0].Message expected the aggregate clause set, actual 'Member must have length greater than or equal to 18'
  $.FieldList[1] expected None (one entry only), actual {'Name': 'CampaignIdentifiers.1.Member', 'Message': 'Member must satisfy regular expression pattern: (arn:...)?camp-[A-Za-z0-9]{13}', 'Code': 'PATTERN_MISMATCH'}
  $.Message expected "1 validation error detected: ...", actual "2 validation errors detected: Value at 'CampaignIdentifiers.1.Member' ...; Value at 'CampaignIdentifiers.1.Member' ..."

Cause 3 -- partnercentral-marketing-search-campaign-templates-language-filter-enum#task#1, SearchCampaignTemplates (8 steps in cluster, incl. -theme-filter-enum, -customer-segment-values, -industry-values, -template-and-campaign-read-input-bounds):
  $.FieldList[0] expected {'Name': 'Language', 'Message': 'Member must satisfy constraint: [Member must satisfy enum value set: [de, ko, en, it, fr, es, ar, ja, pt-BR, id, zh-Hans, es-419, zh-Hant, tr], Member must not be null]'}
                 actual   {'Name': 'Language.1.Member', 'Message': 'Member must satisfy enum value set: [en, es, es-419, fr, de, it, pt-BR, id, tr, ja, ko, zh-Hans, zh-Hant, ar]', 'Code': 'INVALID_VALUE'}
  $.Message diverges the same way (indexed path, no aggregate wrapper).

Cause 4 -- partnercentral-marketing-search-campaign-templates-language-filter-enum#task#4, SearchCampaignTemplates:
  $.FieldList[0] expected {'Name': 'MaxResults', 'Message': 'Member must have value greater than or equal to 1'}, actual the Language.1.Member entry
  $.FieldList[1] expected the 'Language' aggregate entry, actual {'Name': 'MaxResults', 'Message': 'Member must have value greater than or equal to 1', 'Code': 'INVALID_VALUE'}
  $.Message expected "2 validation errors detected: Value at 'MaxResults' ...; Value at 'Language' ...", actual "2 validation errors detected: Value at 'Language.1.Member' ...; Value at 'MaxResults' ..."

Smithy evidence (services/service-com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator/smithy-model/com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator.json): CampaignIdentifierList = list @length 1..100 of CampaignIdentifier (@length 18..200, @pattern ^(arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}$); LanguageFilterList = list @length 1..50 of enum AssetLanguage; SearchCampaignTemplates.MaxResults @range 1..100; ValidationExceptionField.Name documented "The member of the request that failed, as the request names it"; ValidationExceptionFieldCode includes PATTERN_MISMATCH, VALUE_TOO_SHORT and INVALID_VALUE -- none of which AWS sets on a collection aggregate entry.

## Steps to Reproduce
Against the emulator with any rpcv2Cbor PartnerCentral Marketing client (us-east-1). Each call is refused HTTP 400 / ValidationException; deserialize the body and inspect FieldList[*].Name, FieldList[*].Code, FieldList length and the leading error count in Message.

1. ListCampaigns with a valid Catalog and CampaignIdentifiers containing one well-formed id plus one element that matches the identifier pattern nowhere (e.g. 'not-a-campaign-id-value'). Expect ONE entry named 'CampaignIdentifiers' with the bracketed aggregate clause list and no Code; observed one entry named 'CampaignIdentifiers.<index>.Member' with a single pattern clause and Code 'PATTERN_MISMATCH'.
2. ListCampaigns with a CampaignIdentifiers element shorter than 18 characters (fails both the min length and the pattern). Expect FieldList length 1 and Message beginning "1 validation error detected:"; observed FieldList length 2 and "2 validation errors detected:".
3. SearchCampaignTemplates with Language=['xx'] (not an AssetLanguage value). Expect ONE entry named 'Language' whose Message is 'Member must satisfy constraint: [Member must satisfy enum value set: [...], Member must not be null]' with no Code; observed 'Language.1.Member' with the bare enum clause and Code 'INVALID_VALUE'.
4. SearchCampaignTemplates with MaxResults=0 AND Language=['xx']. Expect FieldList[0] = the MaxResults range entry and FieldList[1] = the Language aggregate, with Message listing MaxResults first; observed the reverse order in both.

To confirm a fix, re-replay partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds#task#4 and every binding in Issue-Trace-Ids.
