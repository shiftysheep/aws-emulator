Issue-Source: trace-sweep-divergence
Issue-Trace: acm-inventory-certificate-lookups-refused-outside-management
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-inventory-certificate-lookups-refused-outside-management acm-acme-endpoint-certificate-tags-count-bounds list-inventory-related-resources-max-results-range acm-inventory-insights-refused-outside-management inventory-insights-requested-aggregates-length-bound acm-inventory-search-refused-outside-management acm-inventory-usages-next-token-length-bounds acm-search-certificates-next-token-character-range acm-search-certificates-page-size-and-token-length-edges acme-eab-expiration-time-unit-enum
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ListInventoryFindings|4xx->4xx|$.message
Issue-Key: acm|CreateAcmeEndpoint|4xx->4xx|$.message
Issue-Key: acm|ListInventoryRelatedResources|4xx->4xx|$.message
Issue-Key: acm|GetInventoryInsights|4xx->4xx|$.message
Issue-Key: acm|SearchInventory|4xx->4xx|$.message
Issue-Key: acm|ListInventoryUsages|4xx->4xx|$.message
Issue-Key: acm|SearchCertificates|4xx->4xx|$.message
Issue-Key: acm|CreateAcmeExternalAccountBinding|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: bc8b625f1f3b1b063daeb9945a737bde908b5219

# ACM validation-error messages diverge from AWS wording in eight refusal paths

> _Note: this issue was identified against the code base at commit `bc8b625f1f3b1b063daeb9945a737bde908b5219`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInventoryRelatedResources

## Description
Eight independent root causes in ACM's refusal layer. In every one the HTTP status (400) and the error code are right and the effect is correctly absent, but the MESSAGE text the emulator serves is not the text AWS serves for that error class. The error message is part of the contract: a client that matches, logs or surfaces AWS's sentence does not recognise the emulator's. All eight must be closed before this issue is submitted.

Cause 1 of 8: a shape-constraint refusal on a scalar member renders the locator phrase as "Value of the input at '<member>'" where AWS renders "Value at '<member>'" — seen on ListInventoryRelatedResources' certificateIdentifier pattern constraint.
AWS: Smithy: ListInventoryRelatedResources input member certificateIdentifier, pattern [a-z0-9]{1,64}; the operation models ValidationException (httpError 400). Recorded response: HTTP 400, message "1 validation error detected: Value at 'certificateIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{1,64}". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; the variable parts are the member name from the request path and the pattern from the model. Note AWS does NOT echo the offending value for this member.
Emulator: same status and code, message "1 validation error detected: Value of the input at 'certificateIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{1,64}" — the locator phrase is "Value of the input at" instead of "Value at".
Why: a client matching AWS's rendered sentence (or parsing the locator out of it) never matches; the two renderings differ for every member this path refuses.
Fix: the constraint-violation message renderer shared by the acm input-validation layer — the locator-phrase branch it picks for this member class.
Traces: acm-inventory-certificate-lookups-refused-outside-management#task#2.

Cause 2 of 8: a missing-required-member refusal renders "Value null at '<member>'" where AWS renders "Value at '<member>'".
AWS: Smithy: ListInventoryRelatedResources / SearchInventory-family inputs declare certificateIdentifier required. Recorded response: HTTP 400, message "1 validation error detected: Value at 'certificateIdentifier' failed to satisfy constraint: Member must not be null". Fixed text is the whole sentence apart from the member name, which comes from the request; AWS inserts no rendering of the absent value.
Emulator: message "1 validation error detected: Value null at 'certificateIdentifier' failed to satisfy constraint: Member must not be null" — it interpolates the literal "null" as the value.
Why: as cause 1; the emulator invents a value token AWS never emits for an absent member.
Fix: the null/absent-member branch of the same constraint-violation message renderer.
Traces: acm-inventory-certificate-lookups-refused-outside-management#task#4, acm-inventory-certificate-lookups-refused-outside-management#task#5, list-inventory-related-resources-max-results-range#task#1, list-inventory-related-resources-max-results-range#task#2.

Cause 3 of 8: an empty-collection refusal renders the value as "'0 items'" where AWS renders the collection literal "'[]'".
AWS: Smithy: AcmeEndpoint.CertificateTags targets TagList with @length min 1, max 50; CreateAcmeEndpoint models ValidationException (400). Recorded response: HTTP 400, message "1 validation error detected: Value '[]' at 'certificateTags' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length greater than or equal to "; the variable parts are the rendered collection value, the member name from the request and the minimum from the model.
Emulator: message "1 validation error detected: Value '0 items' at 'certificateTags' failed to satisfy constraint: Member must have length greater than or equal to 1" — it renders a count summary instead of the collection literal.
Why: as cause 1 — the rendered value is part of the sentence AWS serves, and "0 items" appears nowhere in AWS's rendering.
Fix: the collection-value rendering in the same constraint-violation message renderer.
Traces: acm-acme-endpoint-certificate-tags-count-bounds#task#1, acm-acme-endpoint-certificate-tags-count-bounds#task#4.

Cause 4 of 8: a range refusal on an integer member uses the same wrong locator phrase as cause 1, on SearchInventory's maxResults.
AWS: Smithy: SearchInventory input maxResults with a @range minimum of 1; ValidationException (400) is modeled. Recorded response: HTTP 400, message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" — fixed text apart from the member name and the bound from the model.
Emulator: "1 validation error detected: Value of the input at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Why: as cause 1.
Fix: the range-constraint path of the constraint-violation message renderer.
Traces: acm-inventory-search-refused-outside-management#task#2, acm-inventory-search-refused-outside-management#task#3.

Cause 5 of 8: a string-length refusal uses the same wrong locator phrase, on ListInventoryUsages' nextToken.
AWS: Smithy: nextToken targets NextToken with @length min 1 (max 10000); ValidationException (400) is modeled. Recorded response: HTTP 400, message "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1" — fixed text apart from the member name and the modeled minimum.
Emulator: "1 validation error detected: Value of the input at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: as cause 1.
Fix: the length-constraint path of the constraint-violation message renderer.
Traces: acm-inventory-usages-next-token-length-bounds#task#1, acm-inventory-usages-next-token-length-bounds#task#4.

Cause 6 of 8: an enum-constraint refusal lists the permitted values in a different order from AWS.
AWS: recorded behavior only for the ordering — the model declares the ACME external-account-binding expiration unit enum, and AWS renders its members in a fixed order in the message. Recorded response: HTTP 400, message "1 validation error detected: Value 'WEEKS' at 'expiration.type' failed to satisfy constraint: Member must satisfy enum value set: [HOURS, DAYS, MINUTES]". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]"; the variable parts are the rejected value and the member path from the request, and the enum members with AWS's ordering.
Emulator: same status and code, but renders the set as "[MINUTES, HOURS, DAYS]".
Why: the message is matched verbatim by clients and shown to users; the reordered set is a different sentence.
Fix: the enum-value-set rendering in the CreateAcmeExternalAccountBinding validation path (the ordering must be the modeled member order AWS serves, not a re-sorted one).
Traces: acme-eab-expiration-time-unit-enum#task#4.

Cause 7 of 8: a union with no member set is refused with an emulator-authored sentence instead of AWS's invalid-members envelope.
AWS: Smithy: GetInventoryInsights.RequestedAggregates (required) targets InventoryAggregateRequestList of InventoryAggregateRequest, a union whose members are ExpiryWindow, IssuanceType, Region, InUse, KeyAlgorithm, HighestFindingSeverity; ValidationException (400) is modeled. Recorded response: HTTP 400, message "The request has one or more invalid members: /RequestedAggregates/0 REQUIRED_FIELD_MISSING: Must set exactly one of ExpiryWindow, IssuanceType, Region, InUse, KeyAlgorithm or HighestFindingSeverity". Fixed text: "The request has one or more invalid members: ", " REQUIRED_FIELD_MISSING: Must set exactly one of " and the union's member list as modeled; the variable part is the JSON pointer to the offending element, whose index comes from the request.
Emulator: message "union 'InventoryAggregateRequest' had no member set" — a serializer-internal sentence that names the Smithy shape rather than the request member, carries no pointer and does not name the alternatives.
Why: a client cannot tell WHICH element of RequestedAggregates was rejected, and sees none of the alternatives AWS enumerates; the message is unmatched and unactionable.
Fix: the union-validation path feeding GetInventoryInsights' request validation — it must raise the invalid-members envelope with the element pointer and the modeled alternatives rather than the deserializer's internal error.
Traces: acm-inventory-insights-refused-outside-management#task#3, inventory-insights-requested-aggregates-length-bound#task#2.

Cause 8 of 8: a foreign/unissued pagination token is refused with the emulator's own sentence instead of AWS's.
AWS: Smithy: SearchCertificates.NextToken targets NextToken (@length 1..10000, pattern ^[\u0009\u000A\u000D\u0020-\u00FF]*$) and the operation models ValidationException (400). Recorded response: HTTP 400 with message "Invalid Next Token received" — the entire sentence is fixed text, with no request values interpolated.
Emulator: HTTP 400 with message "NextToken is not a token this service issued".
Why: the sentence is the only thing distinguishing a bad-token refusal from the shape-constraint refusals above; a client matching AWS's text treats the emulator's as an unknown failure.
Fix: the NextToken decoding/ownership check in the SearchCertificates handler — the refusal it raises must carry AWS's fixed message.
Traces: acm-search-certificates-next-token-character-range#task#1, acm-search-certificates-page-size-and-token-length-edges#task#3.

Related open issues that do NOT cover these: 20261216T212303Z-acm-requestcertificate-n2-validation-and-importcertificate-refusals-answer.md (RequestCertificate N2 and ImportCertificate refusals), 20261214T080001Z-acm-input-validation-wrong-refusal-class-for-invalid.md (invalid ARNs), and 20261217T045355Z-acm-pca-aws-private-ca-constraint-violation-messages-render-null.md (a different service, acm-pca).

## Evidence
Cause 1 — ListInventoryRelatedResources, status 400 both sides; $.message expected "1 validation error detected: Value at 'certificateIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{1,64}", got "1 validation error detected: Value of the input at 'certificateIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{1,64}".
Cause 2 — status 400 both sides; expected "1 validation error detected: Value at 'certificateIdentifier' failed to satisfy constraint: Member must not be null", got "1 validation error detected: Value null at 'certificateIdentifier' failed to satisfy constraint: Member must not be null" (4 steps in cluster).
Cause 3 — CreateAcmeEndpoint, status 400 both sides; expected "1 validation error detected: Value '[]' at 'certificateTags' failed to satisfy constraint: Member must have length greater than or equal to 1", got "1 validation error detected: Value '0 items' at 'certificateTags' failed to satisfy constraint: Member must have length greater than or equal to 1".
Cause 4 — SearchInventory, status 400 both sides; expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1", got "1 validation error detected: Value of the input at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Cause 5 — ListInventoryUsages, status 400 both sides; expected "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1", got "1 validation error detected: Value of the input at 'nextToken' failed to satisfy constraint: Member must have length greater than or equal to 1".
Cause 6 — CreateAcmeExternalAccountBinding, status 400 both sides; expected "...Value 'WEEKS' at 'expiration.type' failed to satisfy constraint: Member must satisfy enum value set: [HOURS, DAYS, MINUTES]", got "...[MINUTES, HOURS, DAYS]".
Cause 7 — GetInventoryInsights, status 400 both sides; expected 'The request has one or more invalid members: /RequestedAggregates/0 REQUIRED_FIELD_MISSING: Must set exactly one of ExpiryWindow, IssuanceType, Region, InUse, KeyAlgorithm or HighestFindingSeverity', got "union 'InventoryAggregateRequest' had no member set".
Cause 8 — SearchCertificates, status 400 both sides; expected 'Invalid Next Token received', got 'NextToken is not a token this service issued'.

## Steps to Reproduce
1. Replay fixture acm-inventory-certificate-lookups-refused-outside-management step task#2: ListInventoryRelatedResources with a certificateIdentifier that violates [a-z0-9]{1,64}; compare $.message (cause 1).
2. Replay acm-inventory-certificate-lookups-refused-outside-management task#4/task#5 and list-inventory-related-resources-max-results-range task#1/task#2: omit the required certificateIdentifier (cause 2).
3. Replay acm-acme-endpoint-certificate-tags-count-bounds task#1/task#4: CreateAcmeEndpoint with CertificateTags=[] (cause 3).
4. Replay acm-inventory-search-refused-outside-management task#2/task#3: SearchInventory with maxResults=0 (cause 4).
5. Replay acm-inventory-usages-next-token-length-bounds task#1/task#4: ListInventoryUsages with nextToken="" (cause 5).
6. Replay acme-eab-expiration-time-unit-enum task#4: CreateAcmeExternalAccountBinding with expiration.type=WEEKS (cause 6).
7. Replay acm-inventory-insights-refused-outside-management task#3 and inventory-insights-requested-aggregates-length-bound task#2: GetInventoryInsights with RequestedAggregates=[{}] (cause 7).
8. Replay acm-search-certificates-next-token-character-range task#1 and acm-search-certificates-page-size-and-token-length-edges task#3: SearchCertificates with a NextToken this service did not issue (cause 8).
