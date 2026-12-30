Issue-Source: trace-sweep-divergence
Issue-Trace: route53domains-update-domain-contact-member-bounds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53domains-update-domain-contact-member-bounds
Issue-Shape-Id: com.amazonaws.route53domains#Route53Domains_v20140515
Issue-Key: route53domains|UpdateDomainContact|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.route53domains#Route53Domains_v20140515
Issue-Trace-Services: com.amazonaws.route53domains#Route53Domains_v20140515
Issue-Commit: 29528e51943b134459deac5d1be3c668a1139717

# route53domains ExtraParamName enum validation message omits three AU_ELIGIBILITY values

> _Note: this issue was identified against the code base at commit `29528e51943b134459deac5d1be3c668a1139717`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDomainContact

## Description
Cause 1 of 1: the constraint-violation message the emulator emits when an ExtraParam.Name is not a member of the ExtraParamName enum enumerates an INCOMPLETE value set, dropping three members that AWS still enumerates.

AWS: Route 53 Domains rejects an unrecognized ExtraParam name on UpdateDomainContact with HTTP 400 and an AWS-standard constraint-violation body whose message is `1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [<comma-separated enum members>]`. In that template the fixed text is `1 validation error detected: Value at '`, `' failed to satisfy constraint: Member must satisfy enum value set: [`, and `]`; the variable parts are the member path taken from the request (here the path of the offending ExtraParam's Name member inside the contact being updated, e.g. `registrantContact.extraParams.<i>.member.name`) and the enum value set, which is a property of the service's API, not of the request. The recorded response shows AWS enumerating 37 members, i.e. the 34 members modelled on disk PLUS `AU_ELIGIBILITY_ID_TYPE`, `AU_ELIGIBILITY_NAME` and `AU_ELIGIBILITY_ID_NUMBER`. Smithy (on-disk model, services/service-com-amazonaws-route53domains-route53domains-v20140515/smithy-model/com-amazonaws-route53domains-route53domains-v20140515.json): ExtraParam.Name is required and targets the enum ExtraParamName, whose `values` list carries only 34 members and does NOT include those three — so the on-disk model LAGS the live service here, and the recorded response is the authority for the wire. Hypothesis: those three are legacy .au eligibility parameter names that the live service still accepts and still advertises, but that were dropped from the published model when AU_ELIGIBILITY_TYPE / AU_REGISTRANT_NAME superseded them.

Emulator: returns the right status (400) and the right message template, but renders the enum value set from the on-disk enum only, emitting the 34-member list and omitting `AU_ELIGIBILITY_ID_TYPE`, `AU_ELIGIBILITY_NAME` and `AU_ELIGIBILITY_ID_NUMBER`. Member order is otherwise identical to the recording, so the sole divergence is the three absent members (and, by implication, whether those three names are accepted as valid at all).

Why: a client that submits one of the three legacy .au eligibility parameter names gets a hard 400 from the emulator where AWS accepts it, so .au domain-contact updates that work in production fail against the emulator. Even for a genuinely bad name, a client or test that asserts on the advertised enum value set — or that parses the message to show a user which names are permitted — reads a value set three members short of AWS's and will reject input AWS honours.

Fix: the ExtraParamName enum value set used by UpdateDomainContact's input validation (and the shared constraint-violation message builder that renders `Member must satisfy enum value set: [...]`) must carry the three additional members, since the on-disk Smithy enum is not a faithful source for this service. Any other operation taking ExtraParam (RegisterDomain, UpdateDomainContact, and the contact members of the domain-transfer operations) shares that value set and must change with it.

Traces: route53domains-update-domain-contact-member-bounds#task#5.

## Evidence
Fixture route53domains-update-domain-contact-member-bounds, step task#5, operation UpdateDomainContact.
Verdict: mismatch. Expected status 400, actual status 400 — the divergence is confined to $.message (value_mismatch).

Expected (recorded AWS) $.message:
  "1 validation error detected: Value at 'registrantContact.extraParams.1.member.name' failed to satisfy constraint: Member must satisfy enum value set: [SE_ID_NUMBER, FI_NATIONALITY, AU_ELIGIBILITY_ID_TYPE, IT_PIN, CA_LEGAL_TYPE, BRAND_NUMBER, UK_CONTACT_TYPE, SG_ID_NUMBER, AU_ID_NUMBER, CA_LEGAL_REPRESENTATIVE, AU_POLICY_REASON, AU_ELIGIBILITY_NAME, IT_NATIONALITY, AU_PRIORITY_TOKEN, BIRTH_DATE_IN_YYYY_MM_DD, FI_ORGANIZATION_TYPE, BIRTH_CITY, FI_BUSINESS_NUMBER, DOCUMENT_NUMBER, AU_ELIGIBILITY_ID_NUMBER, FI_ID_NUMBER, BIRTH_DEPARTMENT, DUNS_NUMBER, AU_ID_TYPE, AU_REGISTRANT_NAME, EU_COUNTRY_OF_CITIZENSHIP, UK_COMPANY_NUMBER, CA_LEGAL_REPRESENTATIVE_CAPACITY, IT_REGISTRANT_ENTITY_TYPE, BIRTH_COUNTRY, AU_ELIGIBILITY_TYPE, CA_BUSINESS_ENTITY_TYPE, ES_IDENTIFICATION_TYPE, RU_PASSPORT_DATA, ES_LEGAL_FORM, VAT_NUMBER, ES_IDENTIFICATION]"  (37 members)

Actual (emulator) $.message: the same string with AU_ELIGIBILITY_ID_TYPE, AU_ELIGIBILITY_NAME and AU_ELIGIBILITY_ID_NUMBER removed (34 members); every other member and the member ordering match.

Diff = {AU_ELIGIBILITY_ID_TYPE, AU_ELIGIBILITY_NAME, AU_ELIGIBILITY_ID_NUMBER} present in AWS, absent in the emulator.

Corroboration: smithy_query query=shape shape=ExtraParamName on the on-disk model returns exactly the emulator's 34 values, confirming the emulator renders the set straight from the model while the live service advertises 37. The member path and the index `1` in the recorded message are request-derived values, not part of the requirement; the enum value set is.

Note: replay_wire_corpus reported no stub_path and no owned_by for this cluster, and list_existing_issues(query='route53domains') returned no issues, so nothing already covers it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture route53domains-update-domain-contact-member-bounds, step task#5, drives UpdateDomainContact with a RegistrantContact whose ExtraParams list contains an entry (index 1) whose Name is not a member of ExtraParamName.
3. Observe HTTP 400 with a constraint-violation body, as AWS returns.
4. Compare $.message against the recording: the emulator's `Member must satisfy enum value set: [...]` list contains 34 members; AWS's contains 37, additionally listing AU_ELIGIBILITY_ID_TYPE, AU_ELIGIBILITY_NAME and AU_ELIGIBILITY_ID_NUMBER.
5. Equivalently: send UpdateDomainContact with ExtraParams[].Name = "AU_ELIGIBILITY_ID_TYPE" (a name AWS accepts) and observe the emulator reject it as an invalid enum member.
