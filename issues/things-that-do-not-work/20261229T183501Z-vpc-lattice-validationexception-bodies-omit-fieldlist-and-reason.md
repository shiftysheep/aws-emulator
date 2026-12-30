Issue-Source: trace-sweep-divergence
Issue-Trace: vpc-lattice-rule-priority-range-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: vpc-lattice-rule-priority-range-bounds vpclattice-listener-rule-http-method-length batch-update-rule-header-match-count-bound vpc-lattice-access-log-subscription-client-token-pattern vpc-lattice-access-log-subscription-tag-count-bound vpc-lattice-target-group-health-check-path-length-bounds vpclattice-resource-endpoint-association-listing-vpce-id-pattern vpclattice-service-certificate-arn-length-bound vpclattice-target-group-ip-address-type-enum
Issue-Shape-Id: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Key: vpc-lattice|CreateRule|4xx->4xx|$.fieldList
Issue-Key: vpc-lattice|CreateRule|4xx->4xx|$.reason
Issue-Key: vpc-lattice|BatchUpdateRule|4xx->4xx|$.fieldList
Issue-Key: vpc-lattice|BatchUpdateRule|4xx->4xx|$.message
Issue-Key: vpc-lattice|BatchUpdateRule|4xx->4xx|$.reason
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->4xx|$.fieldList
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->4xx|$.message
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->4xx|$.reason
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: vpc-lattice|UpdateTargetGroup|4xx->4xx|$.fieldList
Issue-Key: vpc-lattice|UpdateTargetGroup|4xx->4xx|$.message
Issue-Key: vpc-lattice|UpdateTargetGroup|4xx->4xx|$.reason
Issue-Key: vpc-lattice|ListResourceEndpointAssociations|4xx->4xx|$.fieldList
Issue-Key: vpc-lattice|ListResourceEndpointAssociations|4xx->4xx|$.message
Issue-Key: vpc-lattice|ListResourceEndpointAssociations|4xx->4xx|$.reason
Issue-Key: vpc-lattice|CreateService|4xx->4xx|$.fieldList
Issue-Key: vpc-lattice|CreateService|4xx->4xx|$.message
Issue-Key: vpc-lattice|CreateService|4xx->4xx|$.reason
Issue-Key: vpc-lattice|CreateTargetGroup|4xx->4xx|$.fieldList
Issue-Key: vpc-lattice|CreateTargetGroup|4xx->4xx|$.reason
Issue-Finder-Service: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Trace-Services: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Commit: fd375a270861ac105777fef533f8a553a2122792

# vpc-lattice ValidationException bodies omit fieldList and reason and misrender the offending value

> _Note: this issue was identified against the code base at commit `fd375a270861ac105777fef533f8a553a2122792`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRule

## Description
Six distinct net-new root causes in how the vpc-lattice emulator builds its ValidationException (HTTP 400) responses. All six are in vpc-lattice and each must be closed before submitting. They all live in the shared input-validation/error-serialization path, but each is a separately observable defect.

Cause 1 of 6: the ValidationException body carries only `message` — the required `reason` member and the `fieldList` member are never emitted.
AWS: Smithy: com.amazonaws.vpclattice#ValidationException is an @error("client") with httpError 400 and members `message` (required), `reason` -> ValidationExceptionReason (REQUIRED) and `fieldList` -> ValidationExceptionFieldList; Smithy: ValidationExceptionField has required members `name` and `message`. For a constraint violation on an input member AWS answers 400 with reason `fieldValidationFailed` and a fieldList holding one entry per offending member. That entry's `name` is the dotted member path of the offending member as addressed in the request (for example `priority`, `config.ipAddressType`, `clientToken`, `healthCheck.path`, `certificateArn`, `vpcEndpointId`, `rules.<i>.member.match.httpMatch.headerMatches`), and its `message` is exactly the single-constraint sentence that also appears in the top-level `message` after the "<n> validation error(s) detected: " prefix — i.e. "Value '<offending value>' at '<member path>' failed to satisfy constraint: <constraint text>". Both the member path and the value are taken from the request; the constraint text is fixed per constraint kind.
Emulator: every 400 observed in this corpus is a bare {"message": "..."} — `$.reason` is missing and `$.fieldList` is missing, across CreateRule (priority range), CreateTargetGroup (config.ipAddressType enum), CreateAccessLogSubscription (clientToken pattern, tags length), UpdateTargetGroup (healthCheck.path length), CreateService (certificateArn length), BatchUpdateRule (headerMatches length) and ListResourceEndpointAssociations (vpcEndpointId pattern).
Why: `reason` is a REQUIRED member, so the emulator serializes a shape that does not satisfy its own model — an SDK/client that reads ValidationException.reason to branch (fieldValidationFailed vs the other reasons) gets nothing, and any client that reports or programmatically repairs the specific bad member from fieldList[].name sees an empty list and cannot tell which member of a large request was rejected.
Fix: the shared ValidationException construction/serializer for vpc-lattice — it must populate `reason` and build a `fieldList` entry (name = member path, message = the per-constraint sentence) for every constraint violation it detects.
Traces: vpc-lattice-rule-priority-range-bounds#task#1 (and task#2, vpclattice-listener-rule-http-method-length#task#4), vpclattice-target-group-ip-address-type-enum#task#2.

Cause 2 of 6: long string values are abbreviated in the validation message instead of being echoed in full.
AWS: for a @length violation on a string member AWS echoes the rejected value verbatim inside the message: "1 validation error detected: Value '<the whole submitted string>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>". The fixed text is "<n> validation error detected: Value '" … "' at '" … "' failed to satisfy constraint: Member must have length less than or equal to " plus the limit; the variable parts are the submitted value, the member path and the modelled maximum (Smithy: HealthCheckPath @length max 2048; CertificateArn @length max 2048).
Emulator: truncates the echoed value to a fixed-length prefix and appends a byte-count marker — e.g. "Value '/pppp…pppp... [2049 bytes]' at 'healthCheck.path' …" and "Value 'arn:aws:acm::…000... [2049 bytes]' at 'certificateArn' …". The "... [<n> bytes]" suffix is emulator-invented text that appears nowhere in AWS's message.
Why: a client that echoes the service's message to a user, or that parses the quoted value back out to show which input was rejected, gets a mangled value and a suffix AWS never produces; log-based assertions on the message text do not match.
Fix: the validation-message formatter for @length violations on string members — echo the submitted value as given, do not abbreviate or annotate it.
Traces: vpc-lattice-target-group-health-check-path-length-bounds#task#7, vpclattice-service-certificate-arn-length-bound#task#1 (and task#3).

Cause 3 of 6: a list-valued member's @length violation renders the value as an item count instead of the list's contents.
AWS: Smithy: BatchUpdateRule.rules -> RuleUpdateList, and the nested HeaderMatchList under RuleMatch/HttpMatch.headerMatches is @length max 5. When too many header matches are supplied AWS renders the offending LIST in the message, as its element rendering — "Value '[HeaderMatch(name=x-route-a, match=HeaderMatchType(...)), …]' at 'rules.<i>.member.match.httpMatch.headerMatches' failed to satisfy constraint: Member must have length less than or equal to 5". The fixed text is the "Value '" … "' at '" … "' failed to satisfy constraint: Member must have length less than or equal to 5" frame; the variable parts are the rendered list elements and the index in the dotted path, both from the request.
Emulator: renders the value as a count — "Value '6 items' at 'rules.1.member.match.httpMatch.headerMatches' failed to satisfy constraint: Member must have length less than or equal to 5".
Why: the message no longer identifies WHICH header matches were submitted, so a caller debugging a rejected batch of rules cannot tell the offending entries apart from the message, and text assertions diverge.
Fix: the validation-message formatter's rendering of list-typed values (and the same formatter's fieldList entry from Cause 1).
Traces: batch-update-rule-header-match-count-bound#task#5 (and task#9).

Cause 4 of 6: the tag-map @length violation names the wrong member and renders the map as an entry count.
AWS: Smithy: CreateAccessLogSubscription.tags -> TagMap @length max 200. When more than 200 tags are supplied AWS reports the violation against the internal tag-application member `addedTags`, with the map rendered as its contents: "1 validation error detected: Value '{k000=v, k001=v, …}' at 'addedTags' failed to satisfy constraint: Member must have length less than or equal to 200". Fixed text is that frame and the limit 200; the variable parts are the rendered map entries from the request.
Emulator: reports "1 validation error detected: Value '201 entries' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 200" — member named `tags` rather than `addedTags`, and the value rendered as the count "201 entries" rather than the map contents.
Why: a client keyed on the member name (and on fieldList[].name, see Cause 1) attributes the failure to a member AWS never names, and the rejected tag set is not recoverable from the message.
Fix: the tag-validation path of the create/tag handlers plus the validation-message formatter's rendering of map-typed values.
Traces: vpc-lattice-access-log-subscription-tag-count-bound#task#1.

Cause 5 of 6: the clientToken @pattern violation quotes the wrong regular expression.
AWS: Smithy: ClientToken is @length 1..64 @pattern "[!-~]+", but the service's validation message quotes the anchored-free form it actually enforces: "1 validation error detected: Value '<token>' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: .*[!-~]+.*" (recorded behavior; the recording shows `.*[!-~]+.*`). The fixed text is "… failed to satisfy constraint: Member must satisfy regular expression pattern: .*[!-~]+.*"; the variable part is the submitted token.
Emulator: quotes the raw model pattern instead — "… Member must satisfy regular expression pattern: [!-~]+".
Why: the message is a requirement; a caller shown the pattern (or a test asserting on it) sees a constraint string the service does not use.
Fix: the clientToken validation in the CreateAccessLogSubscription handler (and wherever the shared ClientToken constraint message is produced) must emit the pattern AWS reports.
Traces: vpc-lattice-access-log-subscription-client-token-pattern#task#1 (and task#2).

Cause 6 of 6: ListResourceEndpointAssociations uses the singular "validation error detected" prefix where AWS uses "validation error(s) detected".
AWS: Smithy: ListResourceEndpointAssociations.vpcEndpointId -> VpcEndpointId @length 22..22 @pattern "^vpce-[0-9a-f]{17}$"; it declares ValidationException (httpError 400). For this operation the recorded message prefix is "1 validation error(s) detected: " — "error(s)" with the parenthesised plural — followed by "Value '<id>' at 'vpcEndpointId' failed to satisfy constraint: Member must satisfy regular expression pattern: vpce-[0-9a-f]{17}". The count and the submitted id are the variable parts; the "validation error(s) detected: " wording is fixed for this operation.
Emulator: emits "1 validation error detected: …" (no "(s)") for this operation.
Why: the message is a requirement; clients and tests matching the service's refusal text for this operation do not match.
Fix: the validation-message prefix used by the ListResourceEndpointAssociations handler's query-parameter validation.
Traces: vpclattice-resource-endpoint-association-listing-vpce-id-pattern#task#2 (and task#3).

No open issue covers these: the only other open vpc-lattice fidelity issue, "vpc-lattice: four control-plane fidelity defects …" (20261229T163826Z-vpc-lattice-four-control-plane-fidelity-defects-vpc.md), is a behavioral issue about association uniqueness, ConflictException/ResourceNotFoundException wording and S3 log-delivery grants, and says nothing about ValidationException bodies.

## Evidence
All statuses matched (400 expected, 400 observed); the bodies diverge.

Cause 1 — vpc-lattice-rule-priority-range-bounds#task#1 (CreateRule), expected 400 / got 400:
  $.fieldList: missing — expected [{'name': 'priority', 'message': "Value '0' at 'priority' failed to satisfy constraint: Member must have value greater than or equal to 1"}], got None
  $.reason: missing — expected 'fieldValidationFailed', got None
  same body shape defect at vpclattice-target-group-ip-address-type-enum#task#2 (CreateTargetGroup): expected fieldList [{'name': 'config.ipAddressType', 'message': "Value 'DUALSTACK' at 'config.ipAddressType' failed to satisfy constraint: Member must satisfy enum value set: [IPV4, IPV6]"}] and reason 'fieldValidationFailed', got None for both (the top-level message matched).

Cause 2 — vpc-lattice-target-group-health-check-path-length-bounds#task#7 (UpdateTargetGroup):
  expected $.message: "1 validation error detected: Value '/pppp…<full 2049-char value>…' at 'healthCheck.path' failed to satisfy constraint: Member must have length less than or equal to 2048"
  actual   $.message: "1 validation error detected: Value '/pppp…pppp... [2049 bytes]' at 'healthCheck.path' failed to satisfy constraint: Member must have length less than or equal to 2048"
  vpclattice-service-certificate-arn-length-bound#task#1 (CreateService): same, value replaced by "arn:aws:acm::…000... [2049 bytes]" at 'certificateArn'.

Cause 3 — batch-update-rule-header-match-count-bound#task#5 (BatchUpdateRule):
  expected $.message: "1 validation error detected: Value '[HeaderMatch(name=x-route-a, match=HeaderMatchTyp…' at 'rules.1.member.match.httpMatch.headerMatches' failed to satisfy constraint: Member must have length less than or equal to 5"
  actual   $.message: "1 validation error detected: Value '6 items' at 'rules.1.member.match.httpMatch.headerMatches' failed to satisfy constraint: Member must have length less than or equal to 5"

Cause 4 — vpc-lattice-access-log-subscription-tag-count-bound#task#1 (CreateAccessLogSubscription):
  expected $.message: "1 validation error detected: Value '{k020=v, k141=v, k140=v, …}' at 'addedTags' failed to satisfy constraint: Member must have length less than or equal to 200"
  actual   $.message: "1 validation error detected: Value '201 entries' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 200"

Cause 5 — vpc-lattice-access-log-subscription-client-token-pattern#task#1 (CreateAccessLogSubscription):
  expected $.message: "1 validation error detected: Value '   ' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: .*[!-~]+.*"
  actual   $.message: "1 validation error detected: Value '   ' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [!-~]+"

Cause 6 — vpclattice-resource-endpoint-association-listing-vpce-id-pattern#task#2 (ListResourceEndpointAssociations):
  expected $.message: "1 validation error(s) detected: Value 'vpce-0F1E2D3C4B5A69788' at 'vpcEndpointId' failed to satisfy constraint: Member must satisfy regular expression pattern: vpce-[0-9a-f]{17}"
  actual   $.message: "1 validation error detected: Value 'vpce-0F1E2D3C4B5A69788' at 'vpcEndpointId' failed to satisfy constraint: Member must satisfy regular expression pattern: vpce-[0-9a-f]{17}"

## Steps to Reproduce
Cause 1: POST /services/{svc}/listeners/{listener}/rules with priority=0 (CreateRule) — the 400 body must carry reason='fieldValidationFailed' and a fieldList entry named 'priority'. Likewise POST /targetgroups with config.ipAddressType='DUALSTACK' (CreateTargetGroup) — fieldList entry named 'config.ipAddressType', reason='fieldValidationFailed'.

Cause 2: PATCH /targetgroups/{tg} (UpdateTargetGroup) with healthCheck.path of 2049 characters, and POST /services (CreateService) with a certificateArn of 2049 characters — inspect whether the message echoes the whole value or abbreviates it with "... [<n> bytes]".

Cause 3: PATCH /services/{svc}/listeners/{listener}/rules (BatchUpdateRule) with rules[1].match.httpMatch.headerMatches holding 6 entries — inspect how the offending list is rendered in the message.

Cause 4: POST /accesslogsubscriptions (CreateAccessLogSubscription) with 201 tags — inspect the member name ('addedTags' vs 'tags') and the rendered value in the message.

Cause 5: POST /accesslogsubscriptions with clientToken='   ' (three spaces) — inspect the regular expression quoted in the message.

Cause 6: GET /resourceendpointassociations?resourceConfigurationIdentifier=rcfg-…&vpcEndpointId=vpce-0F1E2D3C4B5A69788 (uppercase hex) — inspect the "validation error(s) detected" prefix.
