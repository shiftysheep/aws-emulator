Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-domain-and-alias-association-error-paths
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-domain-and-alias-association-error-paths
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListConflictingAliases|4xx->2xx|$.ErrorResponse
Issue-Key: cloudfront|ListConflictingAliases|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: cced7b0f9e8dd4fd9c40478efb91229198d767df

# cloudfront ListConflictingAliases accepts an invalid Alias and answers 200 instead of 400 InvalidArgument

> _Note: this issue was identified against the code base at commit `cced7b0f9e8dd4fd9c40478efb91229198d767df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConflictingAliases

## Description
Cause 1 of 1: ListConflictingAliases performs no syntactic validation of the Alias query parameter, so a malformed CNAME is treated as a lookup that simply found nothing instead of being refused.

AWS: ListConflictingAliases validates the required Alias query parameter as a domain name before it searches for conflicting aliases. When the value is not a valid CNAME, the request is refused with HTTP 400 and a REST-XML ErrorResponse whose Error.Type is 'Sender', whose Error.Code is 'InvalidArgument' and whose Error.Message is the fixed text 'The parameter CNAME contains one or more parameters that are not valid.', alongside a RequestId element. The message for this error class is entirely fixed text — it interpolates nothing from the request or from emulator state, so there is no per-run variable part to substitute. Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31): ListConflictingAliases input member Alias -> aliasString, @required, @httpQuery "Alias", @length max 253; DistributionId -> distributionIdString, @required, @length max 25; bound errors InvalidArgument (client, httpError 400, documented 'An argument is invalid.') and NoSuchDistribution (client, httpError 404); http GET /2020-05-31/conflicting-alias with success code 200.

Emulator: the same request is answered with HTTP 200 and a ConflictingAliasesList success payload. The replayed step expected status 400 with $.ErrorResponse = {Error: {Type: 'Sender', Code: 'InvalidArgument', Message: 'The parameter CNAME contains one or more parameters that are not valid.'}, RequestId: <generated>} and got status 200 with $.ErrorResponse missing entirely (got None). No validation error of any kind is produced for the alias argument.

Why: a client probing whether a domain can be associated with a distribution reads the 200 plus an empty conflicting-alias list as 'this alias is unclaimed and safe to associate'. On AWS a typo or an otherwise malformed CNAME is an InvalidArgument the caller must correct; against the emulator it silently looks like a clean, conflict-free answer, so alias-validation and error-handling code paths in an SDK client are never exercised, and the caller proceeds to AssociateAlias/CreateDistribution with a value AWS would have rejected up front.

Fix: input validation for the ListConflictingAliases handler in the cloudfront service crate — the Alias query parameter must be syntax-checked (valid DNS/CNAME form, within the modeled 253-character bound) before the conflict lookup runs, and a failure must be serialized as the service's standard REST-XML ErrorResponse envelope with Type 'Sender', Code 'InvalidArgument' and the fixed message above, returned with HTTP status 400.

## Evidence
Fixture cloudfront-domain-and-alias-association-error-paths, step task#3, operation ListConflictingAliases (service cloudfront).

Expected (recorded AWS response): HTTP 400 with body
  $.ErrorResponse.Error.Type    = 'Sender'
  $.ErrorResponse.Error.Code    = 'InvalidArgument'
  $.ErrorResponse.Error.Message = 'The parameter CNAME contains one or more parameters that are not valid.'
  $.ErrorResponse.RequestId     = <per-run value, not asserted>

Actual (emulator): HTTP 200, $.ErrorResponse missing (None) — a ConflictingAliasesList success body was returned instead.

Replay detail verbatim: "status: expected 400, got 200\n$.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidArgument', 'Message': 'The parameter CNAME contains one or more parameters that are not valid.'}, 'RequestId': '<shaped-not-asserted>'}, got None)". Divergence key: service=cloudfront|ListConflictingAliases|status=400->200|keys=$.ErrorResponse,status. Cluster size 1 (affected: cloudfront-domain-and-alias-association-error-paths#task#3).

Fixed vs variable parts of the required message: the whole sentence 'The parameter CNAME contains one or more parameters that are not valid.' is fixed text for this error class; only RequestId varies per run and is not part of the requirement.

No open issue claims this step — the replay reports owned_by [] and stub_path "" for it. The nearest open cloudfront alias issue, 20261217T122856Z-cloudfront-associatealias-stub.md, covers the unimplemented AssociateAlias operation and does not cover ListConflictingAliases argument validation.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture cloudfront-domain-and-alias-association-error-paths.
2. Step task#3 issues GET /2020-05-31/conflicting-alias?DistributionId=<an existing distribution id>&Alias=<a syntactically invalid CNAME> against the cloudfront endpoint (SigV4-signed, as the fixture records).
3. Observe the emulator answers HTTP 200 with a ConflictingAliasesList body.
4. AWS answers HTTP 400 with the REST-XML ErrorResponse above (Type 'Sender', Code 'InvalidArgument', Message 'The parameter CNAME contains one or more parameters that are not valid.').
5. Re-replay cloudfront-domain-and-alias-association-error-paths#task#3 after the fix to confirm the 400 and the error envelope.
