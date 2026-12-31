Issue-Source: trace-sweep-divergence
Issue-Trace: route53globalresolver-associate-hosted-zone-resource-arn-pattern
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53globalresolver-associate-hosted-zone-resource-arn-pattern route53globalresolver-batch-delete-firewall-rule-id-length-bound route53globalresolver-create-core-network-endpoint-arn-service-segment-pattern route53globalresolver-create-core-network-endpoint-region-over-length
Issue-Shape-Id: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Key: route53globalresolver|AssociateHostedZone|4xx->4xx|$.fieldList
Issue-Key: route53globalresolver|AssociateHostedZone|4xx->4xx|$.message
Issue-Key: route53globalresolver|AssociateHostedZone|4xx->4xx|$.reason
Issue-Key: route53globalresolver|AssociateHostedZone|4xx->4xx|$.Message
Issue-Key: route53globalresolver|AssociateHostedZone|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: route53globalresolver|BatchDeleteFirewallRule|4xx->4xx|$.message
Issue-Key: route53globalresolver|CreateCoreNetworkEndpoint|4xx->4xx|$.message
Issue-Key: route53globalresolver|CreateCoreNetworkEndpoint|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: route53globalresolver|CreateCoreNetworkEndpoint|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Trace-Services: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Commit: 626ee6ef8b92e41f3968bcc3c7fd2f9f6e272da4

# Route 53 Global Resolver refusal responses diverge: ValidationException body, message text and refusal stage

> _Note: this issue was identified against the code base at commit `626ee6ef8b92e41f3968bcc3c7fd2f9f6e272da4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateHostedZone

## Description
Five distinct causes, all in how the route53globalresolver emulator REFUSES a request: four render a refusal body that is not the one AWS returns (wrong message text, missing modeled members, wrong constraint-violation rendering and ordering) and one refuses at the wrong stage of the request walk. All five are reached by replaying the wire corpus against the emulator; all five are route53globalresolver, which get_bootstrap_status reports as bootstrapped.

Cause 1 of 5: AssociateHostedZone renders a `resourceArn` pattern violation as a generic constraint report instead of the service's own field-validation ValidationException.
AWS: Smithy: AssociateHostedZone (POST /hosted-zone-associations/{hostedZoneId}), input member `resourceArn` targets ResourceArn with @required, @length min 1 max 2048 and @pattern ^arn:[-.a-z0-9]{1,63}:[-.a-z0-9]{1,63}:[-.a-z0-9]{0,63}:[-.a-z0-9]{0,63}:[^/].{0,1023}$; modeled error ValidationException HTTP 400, whose shape has `message` @required, `reason` @required targeting ValidationExceptionReason (UNKNOWN_OPERATION | CANNOT_PARSE | FIELD_VALIDATION_FAILED | OTHER) and `fieldList` targeting ValidationExceptionFieldList of ValidationExceptionField {name @required, message @required}. Recorded behavior: an ARN that does not satisfy that pattern is refused with HTTP 400 ValidationException carrying `reason` = "FIELD_VALIDATION_FAILED", `message` = "[GR-ERR03001] Unable to process request. Please verify the resource ARN and your permissions.", and a `fieldList` of exactly one entry whose `name` is the offending input member ("resourceArn") and whose `message` repeats that same text. The whole message here is FIXED text — the service deliberately does not echo the rejected ARN; the only variable part of the response is `fieldList[].name`, which is the member name taken from the request.
Emulator: returns HTTP 400 but with the generic smithy-constraint report in `message` — "1 validation error detected: Value '<arn>' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[-.a-z0-9]{1,63}:..." — and omits `reason` and `fieldList` entirely (both reported missing/None by the replay), so the body is not even a valid ValidationException per the model (`reason` is @required).
Why: a client cannot branch on the refusal. `reason` is required by the model, so a strict SDK deserializer fails on the body or surfaces a null enum; code that reads `fieldList` to point a user at the bad field sees nothing; and the GR-ERR03001 error code that operators and runbooks key on never appears. The emulator also leaks the raw regex and the rejected ARN, which AWS deliberately does not return for this error class.
Fix: the AssociateHostedZone request validation / ValidationException serializer for this service — ARN-shape violations on `resourceArn` must be raised as the service's field-validation ValidationException (reason FIELD_VALIDATION_FAILED + a one-entry fieldList naming the member) rather than falling through to the generic constraint reporter, and the serializer must emit `reason` and `fieldList`.
Traces: route53globalresolver-associate-hosted-zone-resource-arn-pattern#task#2, plus task#3, task#4 and task#5 of the same fixture (4 steps in this cluster).

Cause 2 of 5: a JSON type error in the request body is reported with the emulator's own wording and typed as ValidationException.
AWS: recorded behavior only (the model describes member types, not deserializer failures). When a member modeled as a string is sent as a JSON number, the request fails during deserialization, before member validation, and the response body is the deserializer's report with a capital-M `Message` member whose text is the fixed string "NUMBER_VALUE can not be converted to a String" — fixed text with no request values in it — and an x-amzn-errortype header that is NOT the ValidationException the emulator sends (the fixture asserts the shape of that header, and the emulator's value fails it).
Emulator: answers HTTP 400 with `Message` = "expected string, got number" and `x-amzn-errortype: ValidationException`.
Why: the deserialization failure is indistinguishable from an input-validation failure, so a client retries/repairs the wrong thing, and any assertion on AWS's fixed deserializer text fails. The wording is the emulator's internal phrasing rather than AWS's.
Fix: the service's JSON request deserializer (the shared body-decode path, not the operation handler) — emit AWS's fixed deserializer message and the deserialization error type, keeping ValidationException for post-decode member validation only.
Traces: route53globalresolver-associate-hosted-zone-resource-arn-pattern#task#6.

Cause 3 of 5: when one member violates two constraints, BatchDeleteFirewallRule reports them in the wrong order.
AWS: Smithy: BatchDeleteFirewallRule (POST /firewall-rules/batch-delete), input `firewallRules` @required list of BatchDeleteFirewallRuleInputItem whose `firewallRuleId` is @required with @length min 1 max 64 and @pattern ^[-.a-zA-Z0-9]+$; error ValidationException HTTP 400. Recorded behavior: an empty-string firewallRuleId violates BOTH constraints and the refusal reports them in a fixed order — the PATTERN clause first, then the LENGTH clause: "2 validation errors detected: Value '<value>' at '<path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value '<value>' at '<path>' failed to satisfy constraint: Member must have length greater than or equal to <min>". Fixed text is the "N validation errors detected: ", "Value '", "' at '", "' failed to satisfy constraint: " framing and the two constraint clauses; the variable parts are the rejected value, the member path (built from the request's own list indices, e.g. firewallRules.1.member.firewallRuleId), the pattern and the bound, all taken from the request and the model.
Emulator: emits the same two clauses with the LENGTH clause first and the PATTERN clause second.
Why: the validation message is a requirement, and clients, snapshot tests and log-scrapers match on it whole; a reordered message is a different message, so every equality check on an AWS-recorded refusal fails even though the emulator found the same two violations.
Fix: the shared constraint-validation reporter for this service — fix the emission order of multiple violations on a single member so pattern precedes length-minimum, matching AWS's fixed ordering.
Traces: route53globalresolver-batch-delete-firewall-rule-id-length-bound#task#4.

Cause 4 of 5: CreateCoreNetworkEndpoint never resolves `coreNetworkArn` and refuses on the globalResolverId lookup instead, returning 404 where AWS returns 400.
AWS: Smithy: CreateCoreNetworkEndpoint (POST /core-network-endpoints), input `coreNetworkArn` ResourceArn @required, `globalResolverId` ResourceId @required, `ipAddresses` @required; errors ValidationException HTTP 400 and ResourceNotFoundException HTTP 404. Recorded behavior: a `coreNetworkArn` that names no core network is refused with HTTP 400 ValidationException and the message "[GR-ERR11000] Core network not found for ARN: <coreNetworkArn>." — fixed text "[GR-ERR11000] Core network not found for ARN: " and the trailing ".", with the ARN taken verbatim from the request member. This refusal is reached even when the `globalResolverId` in the same request names no resolver, i.e. core-network resolution precedes the resolver lookup.
Emulator: returns HTTP 404 with `x-amzn-errortype: ResourceNotFoundException` and the message "[GR-ERR00309] No GlobalResolver found with the ID: <globalResolverId>"; `coreNetworkArn` is never resolved, so GR-ERR11000 is unreachable on any path.
Why: the status class itself is wrong (404 vs 400) as well as the code and message, so SDK error branching, retry classification and CloudFormation handler mapping all take the wrong path, and the real "ARN names no core network" condition cannot be detected at all. Note the existing OPEN behavioral issue "Route 53 Global Resolver: core network endpoint refusals come from the wrong stage ..." (20261229T180506Z-route53globalresolver-route-53-global-resolver-core-network-endpoint-refusals.md) describes the same handler defect from the behavioral suite; the replay did not report this wire cluster as owned by it, so the wire binding is recorded here.
Fix: the CreateCoreNetworkEndpoint handler — resolve `coreNetworkArn` against the core-network store and raise the GR-ERR11000 ValidationException, ordered ahead of the globalResolverId lookup.
Traces: route53globalresolver-create-core-network-endpoint-arn-service-segment-pattern#task#1.

Cause 5 of 5: an over-length region is reported against the wrong member path and with only half the constraint.
AWS: Smithy: CreateCoreNetworkEndpoint input `ipAddresses` is a list of entries carrying a `regions` member targeting Regions, a list whose member Region is a string with @length min 0 max 32; error ValidationException HTTP 400. Recorded behavior: when an element of `regions` is longer than 32 characters, the violation is reported against the LIST member — path "ipAddresses.<n>.member.regions" — with the whole list rendered as the value ("[<element>, ...]") and a COMPOSED constraint clause naming both bounds: "1 validation error detected: Value '[<regions list>]' at 'ipAddresses.<n>.member.regions' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 32, Member must have length greater than or equal to 0]". Fixed text is that framing and the bracketed two-clause constraint; the variable parts are the rendered list value, the list index in the path, and the bounds from the model.
Emulator: reports the violation against the individual ELEMENT — "Value '<element>' at 'ipAddresses.1.member.regions.1.member' failed to satisfy constraint: Member must have length less than or equal to 32" — i.e. a different member path, a different value rendering, and only the max clause.
Why: the message is a requirement; a client parsing the member path to highlight the offending input is pointed at a path AWS never emits, and tooling that matches AWS's recorded refusal text fails on an otherwise correct rejection.
Fix: the shared constraint-validation reporter — for @length constraints on a list's member shape, report at the list member's path with the list rendered as the value and both bounds composed into the single bracketed constraint clause, as AWS does.
Traces: route53globalresolver-create-core-network-endpoint-region-over-length#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200): 52 steps, 23 passed, 29 mismatched, 5 divergence clusters, score 44.2%. All 5 clusters are service=route53globalresolver, none carrying stub_path or owned_by.

Cause 1 — fixture route53globalresolver-associate-hosted-zone-resource-arn-pattern, step task#2 (cluster also covers task#3, task#4, task#5), AssociateHostedZone, status 400 -> 400:
  $.reason:    expected 'FIELD_VALIDATION_FAILED', got None (missing)
  $.fieldList: expected [{'name': 'resourceArn', 'message': '[GR-ERR03001] Unable to process request. Please verify the resource ARN and your permissions.'}], got None (missing)
  $.message:   expected '[GR-ERR03001] Unable to process request. Please verify the resource ARN and your permissions.'
               got      "1 validation error detected: Value '<resourceArn>' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[-.a-z0-9]{1,63}:[-.a-z0-9]{1,63}:[-.a-z0-9]{0,63}:[-.a-z0-9]{0,63}:[^/].{0,1023}"

Cause 2 — fixture route53globalresolver-associate-hosted-zone-resource-arn-pattern, step task#6, AssociateHostedZone, status 400 -> 400:
  $.Message: expected 'NUMBER_VALUE can not be converted to a String', got 'expected string, got number'
  $headers.x-amzn-errortype: shape_mismatch, got 'ValidationException'

Cause 3 — fixture route53globalresolver-batch-delete-firewall-rule-id-length-bound, step task#4, BatchDeleteFirewallRule, status 400 -> 400:
  $.message expected: "2 validation errors detected: Value '' at 'firewallRules.1.member.firewallRuleId' failed to satisfy constraint: Member must satisfy regular expression pattern: [-.a-zA-Z0-9]+; Value '' at 'firewallRules.1.member.firewallRuleId' failed to satisfy constraint: Member must have length greater than or equal to 1"
  $.message actual:   "2 validation errors detected: Value '' at 'firewallRules.1.member.firewallRuleId' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'firewallRules.1.member.firewallRuleId' failed to satisfy constraint: Member must satisfy regular expression pattern: [-.a-zA-Z0-9]+"
  (same two violations, clause order inverted)

Cause 4 — fixture route53globalresolver-create-core-network-endpoint-arn-service-segment-pattern, step task#1, CreateCoreNetworkEndpoint:
  status: expected 400, got 404
  $.message: expected '[GR-ERR11000] Core network not found for ARN: <coreNetworkArn>.'
             got      '[GR-ERR00309] No GlobalResolver found with the ID: <globalResolverId>'
  $headers.x-amzn-errortype: shape_mismatch, got 'ResourceNotFoundException'

Cause 5 — fixture route53globalresolver-create-core-network-endpoint-region-over-length, step task#1, CreateCoreNetworkEndpoint, status 400 -> 400:
  $.message expected: "1 validation error detected: Value '[<region>]' at 'ipAddresses.1.member.regions' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 32, Member must have length greater than or equal to 0]"
  $.message actual:   "1 validation error detected: Value '<region>' at 'ipAddresses.1.member.regions.1.member' failed to satisfy constraint: Member must have length less than or equal to 32"

Model references used (services/service-com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi/smithy-model/com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi.json): AssociateHostedZone.resourceArn @required @length(1,2048) @pattern ^arn:...$; ValidationException {message @required, reason @required -> ValidationExceptionReason [UNKNOWN_OPERATION, CANNOT_PARSE, FIELD_VALIDATION_FAILED, OTHER], fieldList -> ValidationExceptionField {name @required, message @required}} httpError 400; BatchDeleteFirewallRuleInputItem.firewallRuleId @required @length(1,64) @pattern ^[-.a-zA-Z0-9]+$; CreateCoreNetworkEndpoint {coreNetworkArn @required ResourceArn, globalResolverId @required ResourceId, ipAddresses @required} errors ValidationException 400 / ResourceNotFoundException 404; Regions = list<Region>, Region = string @length(0,32).

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus), or drive the operations directly against the emulator's route53globalresolver endpoint:

Cause 1: AssociateHostedZone(hostedZoneId=<any>, name=<any valid name>, resourceArn=<a string that does not match ^arn:[-.a-z0-9]{1,63}:[-.a-z0-9]{1,63}:[-.a-z0-9]{0,63}:[-.a-z0-9]{0,63}:[^/].{0,1023}$, e.g. an ARN whose resource part begins with '/'>). Expect HTTP 400 ValidationException with reason='FIELD_VALIDATION_FAILED', message='[GR-ERR03001] Unable to process request. Please verify the resource ARN and your permissions.' and fieldList=[{name:'resourceArn', message:<same text>}]; observe a 400 whose body has only the generic 'N validation error detected: ...' message and no reason/fieldList. Replay fixture route53globalresolver-associate-hosted-zone-resource-arn-pattern steps task#2..task#5.

Cause 2: send the same AssociateHostedZone request with a JSON number where a string member is modeled. Expect body {"Message": "NUMBER_VALUE can not be converted to a String"} and the deserialization error type; observe {"Message": "expected string, got number"} with x-amzn-errortype: ValidationException. Replay fixture route53globalresolver-associate-hosted-zone-resource-arn-pattern step task#6.

Cause 3: BatchDeleteFirewallRule(firewallRules=[{firewallRuleId: ''}]). Expect the pattern clause before the length clause in the '2 validation errors detected: ...' message; observe the two clauses in the opposite order. Replay fixture route53globalresolver-batch-delete-firewall-rule-id-length-bound step task#4.

Cause 4: CreateCoreNetworkEndpoint(globalResolverId=<an id that does not exist>, coreNetworkArn=<a well-formed networkmanager core-network ARN that names no core network>, ipAddresses=[<one valid entry>]). Expect HTTP 400 ValidationException '[GR-ERR11000] Core network not found for ARN: <arn>.'; observe HTTP 404 ResourceNotFoundException '[GR-ERR00309] No GlobalResolver found with the ID: <id>'. Replay fixture route53globalresolver-create-core-network-endpoint-arn-service-segment-pattern step task#1.

Cause 5: CreateCoreNetworkEndpoint(..., ipAddresses=[{..., regionScope: 'REGIONAL', regions: ['<a string longer than 32 characters>']}]). Expect the violation at 'ipAddresses.1.member.regions' with the list rendered as the value and the bracketed two-bound constraint; observe it at 'ipAddresses.1.member.regions.1.member' with only the max-length clause. Replay fixture route53globalresolver-create-core-network-endpoint-region-over-length step task#1.
