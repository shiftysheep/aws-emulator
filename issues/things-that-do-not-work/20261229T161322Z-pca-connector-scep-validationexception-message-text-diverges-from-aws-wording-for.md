Issue-Source: trace-sweep-divergence
Issue-Trace: pca-connector-scep-create-connector-intune-domain-pattern
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pca-connector-scep-create-connector-intune-domain-pattern pca-connector-scep-create-connector-vpc-endpoint-id-length pca-connector-scep-list-challenge-metadata-next-token-pattern
Issue-Shape-Id: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Key: pca-connector-scep|CreateConnector|4xx->4xx|$.message
Issue-Key: pca-connector-scep|ListChallengeMetadata|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Trace-Services: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 511b1d820617fb2826069ca12b2dbbfc2cd85776

# ValidationException message text diverges from AWS wording for input-constraint and pagination-token rejections

> _Note: this issue was identified against the code base at commit `511b1d820617fb2826069ca12b2dbbfc2cd85776`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnector

## Description
Two net-new wire divergences in the pca-connector-scep emulator share one fault: the HTTP status (400) and the error shape (ValidationException) are right, but the `message` member carries the emulator's own internal diagnostic text instead of the message AWS words for that error class. Both causes must be closed before this issue is submitted.

Cause 1 of 2 - CreateConnector rejects an input-constraint violation with its regex engine's diagnostic instead of AWS's constraint-violation list (fixture pca-connector-scep-create-connector-intune-domain-pattern, step task#1; same cluster also covers pca-connector-scep-create-connector-vpc-endpoint-id-length steps task#1 and task#2).
  AWS: CreateConnector models ValidationException (httpError 400) and constrains its input members - Smithy: CreateConnectorRequest.MobileDeviceManagement is a union with the single member Intune -> IntuneConfiguration, whose member Domain -> AzureDomain carries @length(min 1, max 256) and @pattern "^[a-zA-Z0-9._-]+$"; CreateConnectorRequest.VpcEndpointId -> VpcEndpointId carries @length(min 13, max 22) and @pattern "^vpce-[0-9a-f]{8}([0-9a-f]{9})?$". The recorded response is HTTP 400 with the ValidationException message "[instance failed to match exactly one schema (matched 0 out of 1)]": AWS reports the violation as a bracketed list of constraint-violation entries phrased against the modelled schema for the member that failed - for a union member it reports that the instance matched none of the union's schemas. Fixed text: the surrounding brackets and the phrase "instance failed to match exactly one schema (matched N out of M)"; the variable parts are the counts, which come from the union's arity and how many of its schemas the request's value satisfied. The constraint value itself (256, 22, the pattern) is a requirement where a violation names it; the particular domain string in any one recording is request data, not part of the template.
  Emulator: answers HTTP 400 with message '[ECMA 262 regex "^[a-zA-Z0-9._-]+$" does not match input string "corp-1.example_test.com!"]' - it leaks the validator's regex-engine wording ("ECMA 262 regex ... does not match input string ...") and echoes the raw request value, rather than emitting AWS's schema-match wording. The two VpcEndpointId-length steps in the same cluster diverge on `$.message` the same way.
  Why: a client that classifies or surfaces validation failures by message - SDK retry/branching helpers, console surfaces, and tests asserting on the documented wording - sees text AWS never emits, and a value echoed back that AWS keeps out of the message. Code and status match, so the mismatch is silent until the string is parsed.
  Fix: CreateConnector's input validation / the shared constraint-violation message formatter for ValidationException - emit AWS's bracketed schema-match wording from the modelled constraints instead of rendering the regex engine's own failure text.
  Traces: pca-connector-scep-create-connector-intune-domain-pattern#task#1 (representative); pca-connector-scep-create-connector-vpc-endpoint-id-length#task#1; pca-connector-scep-create-connector-vpc-endpoint-id-length#task#2.

Cause 2 of 2 - ListChallengeMetadata rejects an unusable pagination token with a generic provenance message instead of AWS's pagination-token exception (fixture pca-connector-scep-list-challenge-metadata-next-token-pattern, step task#2).
  AWS: Smithy: ListChallengeMetadata is @paginated (inputToken/outputToken NextToken, pageSize MaxResults, items Challenges); NextToken carries @length(min 1, max 1000) and @pattern "^(?:[A-Za-z0-9_-]{4})*(?:[A-Za-z0-9_-]{2}==|[A-Za-z0-9_-]{3}=)?$"; ValidationException (httpError 400) is documented as "An input validation error occurred. For example, invalid characters in a name tag, or an invalid pagination token." The recorded response is HTTP 400 with the ValidationException message "Pagination token exception in operation 'ListChallengeMetadata': invalid payload wrapping schema 16706". Fixed text: "Pagination token exception in operation '<Operation>': invalid payload wrapping schema <schema>"; the variable parts are the operation name (taken from the request being served) and the schema identifier decoded from the supplied token's payload - not a per-run value, it is a function of the token the request carried.
  Emulator: answers HTTP 400 with message 'Invalid pagination token: it was not issued by this service' - a provenance claim in wording AWS does not use, with neither the operation name nor the decoded payload-schema detail.
  Why: a client cannot tell from the emulator's reply which operation's token was rejected or why the payload was unusable, and anything matching AWS's documented pagination-token wording fails against the emulator while the status and error code look correct.
  Fix: ListChallengeMetadata's pagination-token decoding/validation path - when a structurally valid NextToken cannot be decoded for this operation, raise ValidationException with AWS's pagination-token exception message, filling the operation name from the request and the schema identifier from the token payload.
  Traces: pca-connector-scep-list-challenge-metadata-next-token-pattern#task#2.

No open issue covers either cause: the open pca-connector-scep issues concern a CreateChallenge 404 doc/assertion contradiction, ListChallengeMetadata refusing a FAILED connector, a randomness-census key-width claim, the SCEP enrolment signature-algorithm path, and TaggableMut's timestamp invariant - none of them touch ValidationException message text, and the replay reported no owner for these clusters.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 31 steps, 27 passed, 4 mismatched, score 87.1%); 2 divergence clusters, both pca-connector-scep, both verdict=mismatch, neither with a stub_path or owned_by.

Cause 1 - fixture pca-connector-scep-create-connector-intune-domain-pattern step task#1, operation CreateConnector, expected_status 400 / actual_status 400:
  expected $.message: [instance failed to match exactly one schema (matched 0 out of 1)]
  actual   $.message: [ECMA 262 regex "^[a-zA-Z0-9._-]+$" does not match input string "corp-1.example_test.com!"]
  affected (same divergence_key service=pca-connector-scep|CreateConnector|status=400->400|keys=$.message): pca-connector-scep-create-connector-vpc-endpoint-id-length#task#1, pca-connector-scep-create-connector-vpc-endpoint-id-length#task#2

Cause 2 - fixture pca-connector-scep-list-challenge-metadata-next-token-pattern step task#2, operation ListChallengeMetadata, expected_status 400 / actual_status 400:
  expected $.message: Pagination token exception in operation 'ListChallengeMetadata': invalid payload wrapping schema 16706
  actual   $.message: Invalid pagination token: it was not issued by this service

Model evidence (services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/smithy-model/com-amazonaws-pcaconnectorscep-pcaconnectorscep.json): IntuneConfiguration.Domain @length 1..256 @pattern ^[a-zA-Z0-9._-]+$; CreateConnectorRequest.VpcEndpointId @length 13..22 @pattern ^vpce-[0-9a-f]{8}([0-9a-f]{9})?$; MobileDeviceManagement is a union with one member (Intune); ListChallengeMetadataRequest.NextToken @length 1..1000 @pattern ^(?:[A-Za-z0-9_-]{4})*(?:[A-Za-z0-9_-]{2}==|[A-Za-z0-9_-]{3}=)?$; ValidationException httpError 400, required Message, optional Reason.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture pca-connector-scep-create-connector-intune-domain-pattern, step task#1 - POST /connectors with MobileDeviceManagement.Intune.Domain set to a value violating the @pattern ^[a-zA-Z0-9._-]+$ (the fixture uses "corp-1.example_test.com!"). Observe HTTP 400 ValidationException whose message is the regex-engine diagnostic '[ECMA 262 regex "..." does not match input string "..."]' instead of the recorded '[instance failed to match exactly one schema (matched 0 out of 1)]'. Repeat with pca-connector-scep-create-connector-vpc-endpoint-id-length steps task#1 and task#2 (VpcEndpointId outside @length 13..22) for the same $.message divergence.
3. Cause 2: replay fixture pca-connector-scep-list-challenge-metadata-next-token-pattern, step task#2 - GET /challengeMetadata?ConnectorArn=<connector>&NextToken=<token matching the NextToken pattern but not decodable for this operation>. Observe HTTP 400 ValidationException with message 'Invalid pagination token: it was not issued by this service' instead of the recorded "Pagination token exception in operation 'ListChallengeMetadata': invalid payload wrapping schema 16706".
4. Compare the emulator's $.message against the recorded AWS response in each step; status 400 and the ValidationException code match, only the message text diverges.
