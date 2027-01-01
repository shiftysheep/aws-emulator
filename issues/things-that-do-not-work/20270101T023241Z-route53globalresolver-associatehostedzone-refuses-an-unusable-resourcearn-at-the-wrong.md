Issue-Source: trace-sweep-divergence
Issue-Trace: route53globalresolver-associate-hosted-zone-resource-arn-pattern
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53globalresolver-associate-hosted-zone-resource-arn-pattern
Issue-Shape-Id: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Key: route53globalresolver|AssociateHostedZone|4xx->4xx|$.fieldList
Issue-Key: route53globalresolver|AssociateHostedZone|4xx->4xx|$.message
Issue-Key: route53globalresolver|AssociateHostedZone|4xx->4xx|$.reason
Issue-Key: route53globalresolver|AssociateHostedZone|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: route53globalresolver|AssociateHostedZone|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Trace-Services: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Commit: 05d7cf5ef04d469b3171916e466860fd0658a610

# AssociateHostedZone refuses an unusable resourceArn at the wrong stage and with the wrong error

> _Note: this issue was identified against the code base at commit `05d7cf5ef04d469b3171916e466860fd0658a610`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateHostedZone

## Description
One root cause in the route53globalresolver AssociateHostedZone handler, with two facets that both have to be closed before the recorded step passes: the refusal of an unusable `resourceArn` is reached at the wrong stage of the request walk, and when it is reached it carries a different error code and message than the service states.

Cause 1 of 1: an AssociateHostedZone request whose `resourceArn` this service cannot tie a hosted zone to must be refused by field validation BEFORE `hostedZoneId` is resolved, with the service's `[GR-ERR03001]` ValidationException.

AWS: AssociateHostedZone (POST /hosted-zone-associations/{hostedZoneId}; Smithy: input `hostedZoneId` HostedZoneId @httpLabel @required @length 1..32, `resourceArn` ResourceArn @required @length 1..2048 @pattern `^arn:[-.a-z0-9]{1,63}:[-.a-z0-9]{1,63}:[-.a-z0-9]{0,63}:[-.a-z0-9]{0,63}:[^/].{0,1023}$`, `name` ResourceName @required; errors ValidationException HTTP 400, ResourceNotFoundException HTTP 404, ConflictException 409, ServiceQuotaExceededException 402, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500. ValidationException members: `message` @required, `reason` ValidationExceptionReason @required (UNKNOWN_OPERATION | CANNOT_PARSE | FIELD_VALIDATION_FAILED | OTHER), `fieldList` ValidationExceptionFieldList of {name @required, message @required}). Recorded behavior: a request carrying a `resourceArn` that does not satisfy that ResourceArn form — i.e. one this service cannot read a resolution scope out of — is refused by request/field validation, reached BEFORE the `hostedZoneId` path label is resolved against Route 53's zones, with HTTP 400, `reason` `FIELD_VALIDATION_FAILED`, exactly one `fieldList` entry whose `name` is the member the value arrived on (`resourceArn`) and whose `message` repeats the top-level message, and the message `[GR-ERR03001] Unable to process request. Please verify the resource ARN and your permissions.` That message is ENTIRELY fixed text — it names neither the value supplied nor the form it had to take, and contains no request or state value at all; the only variable part of the whole body is the `fieldList` entry's `name`, which is the member name taken from the request shape. Because validation precedes the lookup, this refusal is returned whether or not the account holds the zone named by `hostedZoneId`.

Emulator: services/service-com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi/src/ops/associate_hosted_zone.rs resolves the hosted zone FIRST (its module doc states this ordering deliberately: "an id the account holds no zone under is the modelled 404 ... settled BEFORE the resource the zone is tied to is resolved") and only afterwards reads `resourceArn` via `crate::state::associated_resource`. For the recorded request it therefore answers HTTP 404 `ResourceNotFoundException` with `x-amzn-errortype: ResourceNotFoundException` and the body `{"message": "[GR-ERR03600] Hosted zone not found: <hostedZoneId>"}` — no `reason`, no `fieldList` — and the `resourceArn` refusal is never reached. Separately, the refusal that WOULD be reached is worded wrongly: `crate::state::unassociable_resource()` produces `[GR-ERR03102] Unable to associate hosted zone. Please verify the resource ARN and your permissions.`, not the `[GR-ERR03001] Unable to process request. Please verify the resource ARN and your permissions.` the recording requires; the sibling helper `crate::state::unusable_resource_reference` already carries the correct `[GR-ERR03001]` sentence, reason and per-member fieldList for the tag-family operations. The request/validate stage also does not enforce ResourceArn's `@pattern` on this member, so a malformed ARN reaches `handle` at all.

Why: a client that sends a bad or foreign `resourceArn` is told the hosted zone does not exist. The status class differs (400 vs 404), so SDK retry/branching logic treats a permanent input error as a missing-resource error; the error code differs (ValidationException vs ResourceNotFoundException), so code-based branching and CloudFormation handler mapping take the wrong path; and the two required ValidationException members a client reads to locate the bad input — `reason` `FIELD_VALIDATION_FAILED` and the `fieldList` entry naming `resourceArn` — are absent entirely, so the caller cannot tell which member to correct. Even after the ordering is fixed, a client branching on the bracketed `[GR-ERRnnnnn]` code this service documents would see `GR-ERR03102` where AWS states `GR-ERR03001`.

Fix: the AssociateHostedZone handler's stage ordering — read and refuse `resourceArn` (the `associated_resource` reading) ahead of the `account_hosted_zone` lookup, and enforce ResourceArn's modeled `@pattern` in the validate stage — together with the wording of the association's refusal in the hosted-zone-association state module, which must state the `[GR-ERR03001]` sentence with `reason` FIELD_VALIDATION_FAILED and one `fieldList` entry naming `resourceArn`. No open issue covers this: the only other open route53globalresolver fidelity issue (20261229T180506Z-route53globalresolver-route-53-global-resolver-core-network-endpoint-refusals) is about CreateCoreNetworkEndpoint/UpdateCoreNetworkEndpoint/GetAccessToken, and the two stub issues cover DisassociateHostedZone and ListHostedZoneAssociations only.

Traces: route53globalresolver-associate-hosted-zone-resource-arn-pattern#task#1.

## Evidence
Fixture route53globalresolver-associate-hosted-zone-resource-arn-pattern, step task#1 (AssociateHostedZone):
  status: expected 400, got 404
  $.message: expected '[GR-ERR03001] Unable to process request. Please verify the resource ARN and your permissions.', got '[GR-ERR03600] Hosted zone not found: Z0SIM2REAL915899112261' (the recorded zone id is this run's value, not a requirement — the requirement is that no hosted-zone lookup happens on this path at all)
  $.reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
  $.fieldList: missing (expected [{'name': 'resourceArn', 'message': '[GR-ERR03001] Unable to process request. Please verify the resource ARN and your permissions.'}], got None)
  $headers.x-amzn-errortype: expected the ValidationException shape, got 'ResourceNotFoundException'
Message anatomy: '[GR-ERR03001] Unable to process request. Please verify the resource ARN and your permissions.' is wholly fixed text; the only value drawn from the request is the fieldList entry's name, 'resourceArn'.
Code: src/ops/associate_hosted_zone.rs lines 195-207 resolve the hosted zone and return hosted_zone_not_found (404) before lines 209-219 read resource_arn via associated_resource; src/state/hosted_zone_associations.rs lines 162-173 define unassociable_resource() with the '[GR-ERR03102] Unable to associate hosted zone. ...' message, while src/state.rs lines ~954-967 (unusable_resource_reference) already carries the required '[GR-ERR03001] Unable to process request. ...' wording with reason FIELD_VALIDATION_FAILED and a per-member fieldList.

## Steps to Reproduce
Against a client for region us-east-2 pointed at the emulator's route53globalresolver endpoint:
1. Call AssociateHostedZone with a `resourceArn` that this service cannot read a resolution scope from (a value that does not satisfy ResourceArn's @pattern, e.g. one whose resource segment begins with '/', or an ARN naming another vendor's resource), any valid `name`, and a `hostedZoneId` the account holds no zone under.
2. Expect HTTP 400 ValidationException with message '[GR-ERR03001] Unable to process request. Please verify the resource ARN and your permissions.', reason 'FIELD_VALIDATION_FAILED' and fieldList [{name: 'resourceArn', message: <same sentence>}].
3. Observe HTTP 404 ResourceNotFoundException with message '[GR-ERR03600] Hosted zone not found: <hostedZoneId>' and no reason/fieldList.
4. Repeat with a hostedZoneId the account DOES hold: the emulator then answers 400 but with '[GR-ERR03102] Unable to associate hosted zone. Please verify the resource ARN and your permissions.', still not the '[GR-ERR03001]' sentence AWS states.
