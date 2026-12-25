Issue-Source: trace-sweep-divergence
Issue-Trace: partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds partnercentral-marketing-list-campaigns-identifier-forms partnercentral-marketing-list-campaigns-identifier-length-bounds partnercentral-marketing-list-campaigns-state-filter-values partnercentral-marketing-get-campaign-template-identifier-letter-case partnercentral-marketing-template-and-campaign-read-input-bounds partnercentral-marketing-list-campaigns-sort-key-enum partnercentral-marketing-list-social-connections-platform-enum partnercentral-marketing-search-campaign-templates-language-filter-enum partnercentral-marketing-search-campaign-templates-theme-filter-enum partnercentral-marketing-search-templates-customer-segment-values partnercentral-marketing-search-templates-industry-values
Issue-Shape-Id: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Key: partnercentral-marketing|ListCampaigns|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|GetCampaignTemplate|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|ListSocialConnections|4xx->4xx|$.Message
Issue-Key: partnercentral-marketing|SearchCampaignTemplates|4xx->4xx|$.Message
Issue-Related: 20261220T073621Z-partnercentral-marketing-collection-element-constraint-failures-reported-per-index-instead.md
Issue-Related: 20261220T073621Z-partnercentral-marketing-validationexception-enum-value-set-lists-rendered-in-model.md
Issue-Finder-Service: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Trace-Services: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Commit: c7d28bd7b1860d3dc62529ba4c6e9ae8666cf779

# ValidationException Message and FieldList diverge on enum, collection and null constraint failures

> _Note: this issue was identified against the code base at commit `c7d28bd7b1860d3dc62529ba4c6e9ae8666cf779`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCampaigns

## Description
Every partnercentral-marketing input refusal in this replay returns the right HTTP status (400) and the right error class (ValidationException), but the TEXT the service is required to produce is wrong in three distinct ways: the accepted-value list inside an enum clause is rendered in a different order than the service renders it; a constraint failure on an ELEMENT of a modeled list is reported against an indexed element path (with a Code, one entry per violated constraint) instead of as one aggregate entry keyed on the list member; and a null required member is described with an extra 'null' token in the sentence. All three live in the same shared ValidationException builder / request-validation layer, which is why they are bundled.

Shared grounding. Smithy (services/service-com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator/smithy-model/com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator.json): ValidationException is errorKind client, httpError 400, with Message (ErrorMessage, @required, @length 1..1024) and FieldList (list of ValidationExceptionField{Name @required - documented "The member of the request that failed, as the request names it" -, FieldId, Message @required, Code: ValidationExceptionFieldCode}); protocol rpcv2Cbor, no jsonName on any member. The recorded message template is fixed text "<N> validation error[s] detected: " + one clause per failed field of the form "Value at '<MemberPath>' failed to satisfy constraint: <FieldList entry Message>", joined with "; ", and FieldList carries one entry per failed field in the SAME order as the clauses in Message. The VARIABLE parts are the member path taken from the request (Catalog, Platform, Sort.SortBy, CampaignIdentifiers, Language, MaxResults), the modeled constraint text for that member, and N; the rejected VALUE never appears. Everything below is a divergence in that text only - status and error class already match.

There are 8 causes; all 8 must be closed before this issue is resolved.

--------------------------------------------------
Cause 1 of 8: ListCampaigns reports a CampaignIdentifiers ELEMENT failure at an indexed path instead of aggregating it on the list member.

AWS: 400 ValidationException, FieldList = exactly one entry {Name 'CampaignIdentifiers', Message 'Member must satisfy constraint: [Member must have length less than or equal to 200, Member must have length greater than or equal to 18, Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}, Member must not be null]'} with NO Code member, and Message "1 validation error detected: Value at 'CampaignIdentifiers' failed to satisfy constraint: " + that same clause. Fixed text: "Member must satisfy constraint: [", the clause separators, ", Member must not be null]" and the counting scaffolding; variable: the list member's name from the request and the clause set derived from the model. Smithy: ListCampaigns.CampaignIdentifiers -> CampaignIdentifierList (@length 1..100) whose member targets CampaignIdentifier (@length 18..200, @pattern ^(arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}$). The clause ORDER inside the brackets (max length, min length, pattern, not-null) and the stripping of the ^ and $ anchors are recorded behavior only.

Emulator: FieldList = [{Name 'CampaignIdentifiers.2.Member', Message 'Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}', Code 'PATTERN_MISMATCH'}] and Message "1 validation error detected: Value at 'CampaignIdentifiers.2.Member' failed to satisfy constraint: Member must satisfy regular expression pattern: ...".

Why: ValidationExceptionField.Name is documented as the member as the request names it, so a client highlighting the offending input field looks up 'CampaignIdentifiers.2.Member', which matches no request member, and highlights nothing. The emulator also discloses the element index, which the service never does, and sets a Code where the service sends none, so a client branching on Code sees a value the service does not emit for this class.

Fix: the shared request-validation layer's collection walk - a member-target constraint failure inside a list must be folded into ONE aggregate entry keyed on the list member, carrying the full modeled clause set and no Code, instead of being emitted per element and per constraint.

Traces: partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds#task#4 (cluster also covers partnercentral-marketing-list-campaigns-identifier-forms#task#1, partnercentral-marketing-list-campaigns-identifier-length-bounds#task#3 and partnercentral-marketing-list-campaigns-state-filter-values#task#1).

--------------------------------------------------
Cause 2 of 8: an element breaking TWO constraints is counted as two validation errors instead of one aggregate.

AWS: still exactly one FieldList entry {Name 'CampaignIdentifiers', Message 'Member must satisfy constraint: [Member must have length less than or equal to 200, Member must have length greater than or equal to 18, Member must satisfy regular expression pattern: (arn:...)?camp-[A-Za-z0-9]{13}, Member must not be null]'} and Message beginning "1 validation error detected: " - the count is 1 however many constraints the element breaks, because the aggregate is per list member, not per violation (recorded behavior; the model only declares the constraints).

Emulator: two entries, both Name 'CampaignIdentifiers.1.Member' (one Message 'Member must satisfy regular expression pattern: ...' Code 'PATTERN_MISMATCH', one Message 'Member must have length greater than or equal to 18' Code 'VALUE_TOO_SHORT'), and Message "2 validation errors detected: Value at 'CampaignIdentifiers.1.Member' ...; Value at 'CampaignIdentifiers.1.Member' ...".

Why: the leading count is part of the required error text, so a client (or a golden comparison) is told the request has two problems where the service reports one, and FieldList's length differs, breaking any client that iterates it.

Fix: same collection walk - stop emitting one entry per violated constraint for list elements.

Traces: partnercentral-marketing-list-campaigns-identifier-length-bounds#task#4.

--------------------------------------------------
Cause 3 of 8: SearchCampaignTemplates reports a bad Language filter element at an indexed path instead of the aggregate on 'Language'.

AWS: FieldList = [{Name 'Language', Message 'Member must satisfy constraint: [Member must satisfy enum value set: [de, ko, en, it, fr, es, ar, ja, pt-BR, id, zh-Hans, es-419, zh-Hant, tr], Member must not be null]'}] with no Code, and Message "1 validation error detected: Value at 'Language' failed to satisfy constraint: " + that clause. Smithy: SearchCampaignTemplates.Language -> LanguageFilterList (@length 1..50) whose member targets enum AssetLanguage; the emitted value ORDER is recorded behavior only (the model declares en, es, es-419, fr, de, it, pt-BR, id, tr, ja, ko, zh-Hans, zh-Hant, ar) and is the same per-enum order fault as causes 5-7.

Emulator: FieldList = [{Name 'Language.1.Member', Message 'Member must satisfy enum value set: [en, es, es-419, fr, de, it, pt-BR, id, tr, ja, ko, zh-Hans, zh-Hant, ar]', Code 'INVALID_VALUE'}] with the matching indexed Message - nested one level too deep, carrying a Code the service omits, and missing both the "Member must satisfy constraint: [" wrapper and the ", Member must not be null" clause.

Why: the member a search client must repair ('Language') is named nowhere in the response, so the error cannot be attributed to an input field.

Fix: same collection walk, enum-element branch - the aggregate wrapper must be applied to enum member targets too.

Traces: partnercentral-marketing-search-campaign-templates-language-filter-enum#task#1 (cluster also covers that fixture's task#2, partnercentral-marketing-search-campaign-templates-theme-filter-enum#task#1 and #task#2, partnercentral-marketing-search-templates-customer-segment-values#task#1, partnercentral-marketing-search-templates-industry-values#task#1, partnercentral-marketing-template-and-campaign-read-input-bounds#task#1 and #task#3 - 8 steps).

--------------------------------------------------
Cause 4 of 8: when a scalar failure and a collection failure co-occur, the two FieldList entries are ordered the wrong way round.

AWS: with MaxResults below its @range minimum AND a bad Language element, FieldList = [{Name 'MaxResults', Message 'Member must have value greater than or equal to 1'}, {Name 'Language', Message 'Member must satisfy constraint: [Member must satisfy enum value set: [...], Member must not be null]'}] and Message "2 validation errors detected: Value at 'MaxResults' failed to satisfy constraint: Member must have value greater than or equal to 1; Value at 'Language' failed to satisfy constraint: Member must satisfy constraint: [...]" - the scalar range entry FIRST, the collection aggregate second, with Message's clause order matching FieldList's. Smithy: SearchCampaignTemplates.MaxResults -> MaxResults @range 1..100; Language -> LanguageFilterList. The relative order is recorded behavior only. Hypothesis: the service appends collection aggregates after the scalar member entries rather than in request-member order.

Emulator: the Language entry first and MaxResults second in both FieldList and Message, on top of the indexed-path/Code/wrapper divergence of cause 3.

Why: FieldList[0] is the entry a client reports first and the one golden comparisons key on, so the order is observable; combined with cause 3 neither entry matches the service's.

Fix: same collection walk plus the FieldList assembly order in the shared ValidationException builder; Message must be rendered from the same ordered list so the two can never disagree.

Traces: partnercentral-marketing-search-campaign-templates-language-filter-enum#task#4.

--------------------------------------------------
Cause 5 of 8: GetCampaignTemplate renders the Catalog enum value set in model declaration order.

AWS: FieldList[0].Message 'Member must satisfy enum value set: [Sandbox, AWS]' and Message "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [Sandbox, AWS]". Fixed text: "Member must satisfy enum value set: [" ... "]"; variable: the member path from the request and the enum's emitted value list. Smithy: GetCampaignTemplate.Catalog -> enum Catalog @required, whose members are declared AWS then Sandbox - so the emitted order is the reverse of declaration order (recorded behavior only; it is not alphabetical either, so sorting is not the fix).

Emulator: '[AWS, Sandbox]' in both FieldList[0].Message and Message - i.e. the model's declaration order.

Why: Message is documented as prose a partner can be shown directly, and a client that parses the accepted-values list to offer a retry is shown an ordering the service never emits, so the error text does not compare equal to AWS's.

Fix: the shared ValidationException builder, enum branch - render a per-enum emitted value order instead of iterating the model's member list.

Traces: partnercentral-marketing-get-campaign-template-identifier-letter-case#task#1 (cluster also covers partnercentral-marketing-template-and-campaign-read-input-bounds#task#8).

--------------------------------------------------
Cause 6 of 8: ListCampaigns renders the CampaignSortName value set for Sort.SortBy in declaration order.

AWS: FieldList[0].Message 'Member must satisfy enum value set: [CREATED_AT, NAME, STATE, START_ON]' and Message "1 validation error detected: Value at 'Sort.SortBy' failed to satisfy constraint: Member must satisfy enum value set: [CREATED_AT, NAME, STATE, START_ON]". Smithy: ListCampaigns.Sort -> CampaignSort{SortBy: CampaignSortName @required, SortOrder @required}; CampaignSortName declares NAME, STATE, START_ON, CREATED_AT. The dotted member path 'Sort.SortBy' for a nested structure member is already correct in the emulator and is not part of this divergence.

Emulator: '[NAME, STATE, START_ON, CREATED_AT]' - declaration order, with CREATED_AT emitted last where the service emits it first.

Why: a client repairing a bad sort key reads that list to pick a valid value and is shown text that differs from the service's.

Fix: same shared builder (enum branch), nested member paths included.

Traces: partnercentral-marketing-list-campaigns-sort-key-enum#task#5 (cluster also covers that fixture's task#6 and partnercentral-marketing-template-and-campaign-read-input-bounds#task#4).

--------------------------------------------------
Cause 7 of 8: ListSocialConnections renders the Platform value set in declaration order.

AWS: FieldList[0].Message 'Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]' and Message "1 validation error detected: Value at 'Platform' failed to satisfy constraint: Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]". Smithy: ListSocialConnections.Platform -> enum Platform (optional), declared FACEBOOK, LINKEDIN, X.

Emulator: '[FACEBOOK, LINKEDIN, X]' in both places - X and LINKEDIN transposed relative to the service.

Why: same as causes 5 and 6; this one also shows the service's order is neither declaration order nor alphabetical, so the builder needs a per-enum order table.

Fix: same shared builder (enum branch).

Traces: partnercentral-marketing-list-social-connections-platform-enum#task#1 (cluster also covers that fixture's task#2).

--------------------------------------------------
Cause 8 of 8: a null required member is described as "Value null at '<Member>'" instead of "Value at '<Member>'".

AWS: when Sort is supplied with SortBy absent, Message is "1 validation error detected: Value at 'Sort.SortBy' failed to satisfy constraint: Member must not be null" - the same "Value at '<MemberPath>' failed to satisfy constraint: " scaffolding used for every other clause, with 'Member must not be null' as the clause. Smithy: CampaignSort.SortBy is @required, so its absence is a not-null failure; the sentence form is recorded behavior only.

Emulator: "1 validation error detected: Value null at 'Sort.SortBy' failed to satisfy constraint: Member must not be null" - it injects the rejected value ('null') into the clause, which the service's text never contains.

Why: the error message is a requirement, and this makes the not-null clause the only clause whose sentence shape differs from every other one, so any client or test matching the service's wording fails on exactly the missing-required-member case.

Fix: the shared ValidationException builder's clause renderer - the null branch must use the same "Value at '<MemberPath>'" prefix as every other constraint branch and must not interpolate the rejected value.

Traces: partnercentral-marketing-list-campaigns-sort-key-enum#task#7.

--------------------------------------------------
Related open issues, which the replay does NOT record as owning these clusters (only partnercentral-marketing-campaign-request-validation-errors#task#5 came back owned, and it is deliberately excluded here): '20261220T073621Z-partnercentral-marketing-validationexception-enum-value-set-lists-rendered-in-model.md' describes the same enum-order fault but owns only its DeleteCampaign representative, so causes 5-7 are still live; '20261220T073621Z-partnercentral-marketing-collection-element-constraint-failures-reported-per-index-instead.md' describes the same collection-aggregate fault but no cluster in this replay is reported as owned by it, so causes 1-4 are still live and re-measured at the current commit; and '20261217T114115Z-partnercentral-marketing-campaign-and-tagging-operations-return-validationexception-with-no.md' reports Message/Reason/FieldList being ABSENT entirely, which is not what any cause here shows - the members are present and only their text is wrong (cause 8 in particular now returns a Message, just the wrong sentence).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up: /__admin/health answered 200 and the data listener accepts): 24 fixtures, 84 steps, 61 passed, 23 mismatched, 0 errored, 0 blocked, score 72.6%, 9 divergence clusters - all 9 on service partnercentral-marketing, all status 400 -> 400, every divergence in $.Message and/or $.FieldList.

Cause 1 - partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds#task#4, ListCampaigns (4 steps in cluster):
  $.FieldList[0] expected {'Name': 'CampaignIdentifiers', 'Message': 'Member must satisfy constraint: [Member must have length less than or equal to 200, Member must have length greater than or equal to 18, Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}, Member must not be null]'}
                 actual   {'Name': 'CampaignIdentifiers.2.Member', 'Message': 'Member must satisfy regular expression pattern: (arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}', 'Code': 'PATTERN_MISMATCH'}
  $.Message expected "1 validation error detected: Value at 'CampaignIdentifiers' failed to satisfy constraint: Member must satisfy constraint: [...]"
            actual   "1 validation error detected: Value at 'CampaignIdentifiers.2.Member' failed to satisfy constraint: Member must satisfy regular expression pattern: ..."

Cause 2 - partnercentral-marketing-list-campaigns-identifier-length-bounds#task#4, ListCampaigns:
  $.FieldList[0].Name expected 'CampaignIdentifiers', actual 'CampaignIdentifiers.1.Member'
  $.FieldList[0].Message expected the bracketed aggregate clause set, actual 'Member must satisfy regular expression pattern: (arn:...)?camp-[A-Za-z0-9]{13}'
  $.FieldList[1] expected None (one entry only), actual {'Name': 'CampaignIdentifiers.1.Member', 'Message': 'Member must have length greater than or equal to 18', 'Code': 'VALUE_TOO_SHORT'}
  $.Message expected "1 validation error detected: Value at 'CampaignIdentifiers' failed to satisfy constraint: Member must satisfy constraint: [...]", actual "2 validation errors detected: Value at 'CampaignIdentifiers.1.Member' ...; Value at 'CampaignIdentifiers.1.Member' ..."

Cause 3 - partnercentral-marketing-search-campaign-templates-language-filter-enum#task#1, SearchCampaignTemplates (8 steps in cluster: that fixture's task#2, -theme-filter-enum#task#1 and #task#2, -search-templates-customer-segment-values#task#1, -search-templates-industry-values#task#1, -template-and-campaign-read-input-bounds#task#1 and #task#3):
  $.FieldList[0] expected {'Name': 'Language', 'Message': 'Member must satisfy constraint: [Member must satisfy enum value set: [de, ko, en, it, fr, es, ar, ja, pt-BR, id, zh-Hans, es-419, zh-Hant, tr], Member must not be null]'}
                 actual   {'Name': 'Language.1.Member', 'Message': 'Member must satisfy enum value set: [en, es, es-419, fr, de, it, pt-BR, id, tr, ja, ko, zh-Hans, zh-Hant, ar]', 'Code': 'INVALID_VALUE'}
  $.Message diverges identically (indexed path, no aggregate wrapper).

Cause 4 - partnercentral-marketing-search-campaign-templates-language-filter-enum#task#4, SearchCampaignTemplates:
  $.FieldList[0] expected {'Name': 'MaxResults', 'Message': 'Member must have value greater than or equal to 1'}, actual the 'Language.1.Member' entry
  $.FieldList[1] expected the 'Language' aggregate entry, actual {'Name': 'MaxResults', 'Message': 'Member must have value greater than or equal to 1'}
  $.Message expected "2 validation errors detected: Value at 'MaxResults' failed to satisfy constraint: Member must have value greater than or equal to 1; Value at 'Language' failed to satisfy constraint: Member must satisfy constraint: [...]", actual "2 validation errors detected: Value at 'Language.1.Member' ...; Value at 'MaxResults' ..."

Cause 5 - partnercentral-marketing-get-campaign-template-identifier-letter-case#task#1, GetCampaignTemplate (2 steps in cluster, also -template-and-campaign-read-input-bounds#task#8):
  $.FieldList[0].Message expected 'Member must satisfy enum value set: [Sandbox, AWS]', actual 'Member must satisfy enum value set: [AWS, Sandbox]'
  $.Message expected "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [Sandbox, AWS]", actual the same sentence with '[AWS, Sandbox]'

Cause 6 - partnercentral-marketing-list-campaigns-sort-key-enum#task#5, ListCampaigns (3 steps in cluster, also task#6 and -template-and-campaign-read-input-bounds#task#4):
  $.FieldList[0].Message expected 'Member must satisfy enum value set: [CREATED_AT, NAME, STATE, START_ON]', actual 'Member must satisfy enum value set: [NAME, STATE, START_ON, CREATED_AT]'
  $.Message expected "1 validation error detected: Value at 'Sort.SortBy' failed to satisfy constraint: Member must satisfy enum value set: [CREATED_AT, NAME, STATE, START_ON]", actual the same sentence with the rotated set

Cause 7 - partnercentral-marketing-list-social-connections-platform-enum#task#1, ListSocialConnections (2 steps in cluster, also task#2):
  $.FieldList[0].Message expected 'Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]', actual 'Member must satisfy enum value set: [FACEBOOK, LINKEDIN, X]'
  $.Message expected "1 validation error detected: Value at 'Platform' failed to satisfy constraint: Member must satisfy enum value set: [FACEBOOK, X, LINKEDIN]", actual the same sentence with LINKEDIN and X transposed

Cause 8 - partnercentral-marketing-list-campaigns-sort-key-enum#task#7, ListCampaigns:
  $.Message expected "1 validation error detected: Value at 'Sort.SortBy' failed to satisfy constraint: Member must not be null"
            actual   "1 validation error detected: Value null at 'Sort.SortBy' failed to satisfy constraint: Member must not be null"

Smithy evidence (services/service-com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator/smithy-model/com-amazonaws-partnercentralmarketing-awspartnerdemandgenerator.json): enum Catalog values [AWS, Sandbox]; enum Platform values [FACEBOOK, LINKEDIN, X]; enum CampaignSortName values [NAME, STATE, START_ON, CREATED_AT]; enum AssetLanguage values [en, es, es-419, fr, de, it, pt-BR, id, tr, ja, ko, zh-Hans, zh-Hant, ar]; CampaignSort{SortBy @required -> CampaignSortName}; CampaignIdentifierList @length 1..100 of CampaignIdentifier (@length 18..200, @pattern ^(arn:[a-z-]+:partnercentral:[a-z0-9-]+:[0-9]{12}:catalog/[A-Za-z]+/campaign/)?camp-[A-Za-z0-9]{13}$); LanguageFilterList @length 1..50 of AssetLanguage; SearchCampaignTemplates.MaxResults @range 1..100; ValidationException httpError 400 with Message @required and FieldList; ValidationExceptionField.Name documented "The member of the request that failed, as the request names it"; ValidationExceptionFieldCode includes PATTERN_MISMATCH, VALUE_TOO_SHORT and INVALID_VALUE - none of which the service sets on a collection aggregate entry. In every enum cause the emulator's emitted order equals the model's declaration order exactly, which is the signature of the builder iterating the model's member list.

## Steps to Reproduce
Against the emulator with any rpcv2Cbor PartnerCentral Marketing client (us-east-1, endpointPrefix partnercentral-marketing). Every call below is refused HTTP 400 / ValidationException; deserialize the body and compare $.Message character for character plus FieldList[*].Name, FieldList[*].Code, FieldList length and the leading error count.

1. (cause 1) ListCampaigns with a valid Catalog and CampaignIdentifiers containing one well-formed id plus one element matching the identifier pattern nowhere. Expect ONE entry named 'CampaignIdentifiers' with the bracketed aggregate clause list and no Code; observed one entry named 'CampaignIdentifiers.<index>.Member' with a single pattern clause and Code 'PATTERN_MISMATCH'.
2. (cause 2) ListCampaigns with a CampaignIdentifiers element shorter than 18 characters (fails both min length and the pattern). Expect FieldList length 1 and Message beginning "1 validation error detected:"; observed FieldList length 2 and "2 validation errors detected:".
3. (cause 3) SearchCampaignTemplates with Language=['xx']. Expect ONE entry named 'Language' whose Message is 'Member must satisfy constraint: [Member must satisfy enum value set: [...], Member must not be null]' with no Code; observed 'Language.1.Member' with the bare enum clause and Code 'INVALID_VALUE'.
4. (cause 4) SearchCampaignTemplates with MaxResults=0 AND Language=['xx']. Expect FieldList[0] = the MaxResults range entry and FieldList[1] = the Language aggregate, Message listing MaxResults first; observed the reverse order in both.
5. (cause 5) GetCampaignTemplate with Catalog outside the enum (e.g. 'SANDBOX') and a valid tmpl- identifier. Expect the set written '[Sandbox, AWS]'; observed '[AWS, Sandbox]'.
6. (cause 6) ListCampaigns with a valid Catalog and Sort={SortBy:'<not an enum value>', SortOrder:'ASCENDING'}. Expect '[CREATED_AT, NAME, STATE, START_ON]'; observed '[NAME, STATE, START_ON, CREATED_AT]'.
7. (cause 7) ListSocialConnections with Platform outside the enum. Expect '[FACEBOOK, X, LINKEDIN]'; observed '[FACEBOOK, LINKEDIN, X]'.
8. (cause 8) ListCampaigns with a valid Catalog and Sort supplied with SortBy omitted (SortOrder only). Expect "1 validation error detected: Value at 'Sort.SortBy' failed to satisfy constraint: Member must not be null"; observed "... Value null at 'Sort.SortBy' ...".

To confirm a fix, re-replay partnercentral-marketing-list-campaigns-campaign-identifiers-count-bounds#task#4 and every binding listed in trace_ids.
