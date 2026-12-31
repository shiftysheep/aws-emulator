Issue-Source: trace-sweep-divergence
Issue-Trace: mailmanager-archive-in-use-by-rule-set-delete
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mailmanager-archive-in-use-by-rule-set-delete mailmanager-relay-in-use-by-rule-set-delete-refused mailmanager-rule-set-dmarc-value-enum mailmanager-rule-set-qbusiness-role-arn-character-set mailmanager-rule-set-qbusiness-role-arn-length-bounds mailmanager-rule-set-replace-recipient-address-pattern mailmanager-rule-set-sns-action-failure-policy-enum mailmanager-rule-set-sns-role-arn-length-bounds mailmanager-rule-set-sns-topic-arn-length-bound mailmanager-rule-set-update-replaces-rules-and-keeps-omitted-ones mailmanager-address-list-in-use-by-traffic-policy-delete mailmanager-traffic-policy-ipv6-cidr-pattern mailmanager-traffic-policy-update-changes-only-the-members-it-names mailmanager-traffic-policy-update-replaces-statements mailmanager-ingress-point-id-length-bounds mailmanager-relay-name-pattern-refuses-a-dot mailmanager-archive-search-boolean-attribute-enum mailmanager-delete-addon-instance-id-length-bounds mailmanager-public-auth-ingress-point-tls-policy-is-fixed
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager|GetRuleSet|4xx->4xx|status
Issue-Key: mailmanager|GetTrafficPolicy|4xx->4xx|status
Issue-Key: mailmanager|GetIngressPoint|4xx->4xx|$.Message
Issue-Key: mailmanager|GetIngressPoint|4xx->4xx|status
Issue-Key: mailmanager|GetRelay|4xx->4xx|status
Issue-Key: mailmanager|StartArchiveSearch|4xx->2xx|$.__type
Issue-Key: mailmanager|StartArchiveSearch|4xx->2xx|$.message
Issue-Key: mailmanager|StartArchiveSearch|4xx->2xx|status
Issue-Key: mailmanager|DeleteAddonInstance|4xx->4xx|$.Message
Issue-Key: mailmanager|CreateRuleSet|4xx->4xx|$.Message
Issue-Key: mailmanager|CreateRuleSet|4xx->2xx|$.Message
Issue-Key: mailmanager|CreateRuleSet|4xx->2xx|$.__type
Issue-Key: mailmanager|CreateRuleSet|4xx->2xx|status
Issue-Key: mailmanager|CreateIngressPoint|4xx->2xx|$.Message
Issue-Key: mailmanager|CreateIngressPoint|4xx->2xx|$.__type
Issue-Key: mailmanager|CreateIngressPoint|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: e94606dc946d6fb803e5904f2ab98121e895f6f7

# mailmanager refusal surface: not-found answered 404 instead of the recorded 400, and four unenforced validations

> _Note: this issue was identified against the code base at commit `e94606dc946d6fb803e5904f2ab98121e895f6f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRuleSet

## Description
Five defects in how the Mail Manager emulator refuses a request: one in the status/wording of every not-found read, and four requests it accepts that AWS refuses. A fixer must close ALL FIVE before submitting.

Cause 1 of 5: a read of an absent resource is answered with HTTP 404 instead of the status Mail Manager records, and GetIngressPoint words the message itself.
AWS: reading an id that does not exist is refused with ResourceNotFoundException carried on HTTP 400 — the Smithy model declares com.amazonaws.mailmanager#ResourceNotFoundException with @httpError 404 (GetRuleSet, GetIngressPoint, GetRelay, GetTrafficPolicy all list it), but every recorded Mail Manager response for this class is HTTP 400 with `__type` `com.amazon.pancetta#ResourceNotFoundException`, so 400 is the wire requirement. The recorded message for an absent ingress point is `Resource <<ingressPointId>> does not exist` — fixed text `Resource <` and `> does not exist`, with the id taken from the request.
Emulator: answers HTTP 404 for GetRuleSet, GetTrafficPolicy, GetRelay and GetIngressPoint, and for GetIngressPoint words the body `Ingress point does not exist: <id>` instead of AWS's sentence.
Why: a client that branches on the HTTP status (a 4xx retry/err classification layer, or any SDK that distinguishes 400-class validation from 404-class not-found) takes the wrong branch, and a client matching the documented message does not recognise the refusal. This same status mapping also mis-serves ConflictException (409 where the recording shows 400), see the companion in-use-delete issue.
Fix: the error-to-HTTP-status mapping for mailmanager's modelled errors (the error channel in src/scaffolded.rs / the service's error serialization), plus the message builder in src/ops/get_ingress_point.rs.
Traces: mailmanager-archive-in-use-by-rule-set-delete#task#7 (GetRuleSet; same cluster covers 9 more rule-set fixtures), mailmanager-address-list-in-use-by-traffic-policy-delete#task#8 (GetTrafficPolicy), mailmanager-relay-in-use-by-rule-set-delete-refused#task#9 (GetRelay), mailmanager-ingress-point-id-length-bounds#task#2 (GetIngressPoint, status + message).

Cause 2 of 5: StartArchiveSearch does not validate the boolean-attribute enum inside its filters.
AWS: ValidationException on HTTP 400 with `1 validation error detected: Value at 'filters.include.1.member.booleanExpression.evaluate.attribute' failed to satisfy constraint: Member must satisfy enum value set: [HAS_ATTACHMENTS]` (Smithy: com.amazonaws.mailmanager#ArchiveBooleanEmailAttribute has the single value HAS_ATTACHMENTS, reached through StartArchiveSearch.Filters -> ArchiveFilters -> ArchiveBooleanExpression.Evaluate). The member path is taken from the request; the value set is fixed text.
Emulator: accepts the request and answers 200 with a SearchId.
Why: a search filtering on an attribute the service does not know is silently run, so the client gets results for a filter AWS would have rejected and never learns its request was malformed.
Fix: validation of the nested filter tree in src/ops/start_archive_search.rs (the enum member inside ArchiveBooleanExpression is not being walked).
Traces: mailmanager-archive-search-boolean-attribute-enum#task#2.

Cause 3 of 5: DeleteAddonInstance's invalid-id refusal carries no message.
AWS: ValidationException on HTTP 400 whose body carries `Message` = `Invalid resource id` — the whole message is fixed text and carries no id (this is the refusal for a syntactically valid but non-conforming addonInstanceId; a length/pattern violation instead produces the `N validation errors detected: ...` sentence, cf. Smithy DeleteAddonInstance.AddonInstanceId @length max 67 @pattern ^ai-[a-zA-Z0-9]{1,64}$).
Emulator: answers 400 with no `Message` member at all.
Why: the client gets a refusal it cannot explain or display; error-message assertions and user-facing surfaces see an empty reason.
Fix: the invalid-id branch of src/ops/delete_addon_instance.rs, which must populate the error's Message.
Traces: mailmanager-delete-addon-instance-id-length-bounds#task#1.

Cause 4 of 5: CreateRuleSet does not validate the role ARNs its actions carry.
AWS: a rule action whose role member is not an ARN is refused with ValidationException on HTTP 400 (`__type` `com.amazon.pancetta#ValidationException`) and `Message` = `Invalid Role ARN: <the submitted value>` — fixed text `Invalid Role ARN: ` followed by the value from the request. This applies to the role members of the Q Business and SNS publish actions (Smithy: com.amazonaws.mailmanager#IamRoleArn, reached from the rule action shapes); a value that also breaks @length/@pattern gets the `validation error detected` sentence instead, but a well-formed non-ARN string gets this one.
Emulator: for one shape of the input it answers 400 with no `Message`; for another it accepts the rule set outright and answers 200 — so a rule set whose action names a non-ARN role is created.
Why: a client creates a rule set whose action can never execute, and gets no diagnosis of the member at fault.
Fix: role-ARN validation in src/ops/create_rule_set.rs (and the matching update path), emitting the `Invalid Role ARN: <value>` refusal.
Traces: mailmanager-rule-set-qbusiness-role-arn-length-bounds#task#4 (400 with no Message) and #task#5 (accepted with 200; the same cluster covers the SNS role/topic variants in mailmanager-rule-set-sns-role-arn-length-bounds and mailmanager-rule-set-sns-topic-arn-length-bound).

Cause 5 of 5: CreateIngressPoint accepts an AUTH (public password auth) ingress point with TlsPolicy OPTIONAL.
AWS: refused with ValidationException on HTTP 400, `__type` `com.amazon.pancetta#ValidationException`, `Message` = `Public Auth IngressPoint is not compatible with TlsPolicy Optional` — the whole message is fixed text (Smithy: CreateIngressPoint takes Type -> IngressPointType and TlsPolicy -> TlsPolicy; the cross-member rule is recorded behavior, not a modelled constraint). An AUTH ingress point is TLS-required.
Emulator: answers 200 and creates the ingress point.
Why: a client can stand up a password-authenticating SMTP endpoint that accepts plaintext sessions — the exact configuration AWS forbids — and discovers the difference only against the real service.
Fix: the cross-member validation in src/ops/create_ingress_point.rs (Type=AUTH combined with TlsPolicy=OPTIONAL).
Traces: mailmanager-public-auth-ingress-point-tls-policy-is-fixed#task#9.

## Evidence
Cause 1 — GetRuleSet: expected status 400, actual 404 (cluster of 10 fixture steps). GetTrafficPolicy: expected 400, actual 404 (4 steps). GetRelay: expected 400, actual 404 (2 steps). GetIngressPoint: expected 400 with Message 'Resource <inp-00000000000000000000000000> does not exist'; actual 404 with Message 'Ingress point does not exist: inp-00000000000000000000000000' (the id is the request's value).

Cause 2 — StartArchiveSearch: expected 400 with {'__type': 'com.amazon.coral.validate#ValidationException', 'message': "1 validation error detected: Value at 'filters.include.1.member.booleanExpression.evaluate.attribute' failed to satisfy constraint: Member must satisfy enum value set: [HAS_ATTACHMENTS]"}; actual 200.

Cause 3 — DeleteAddonInstance: expected 400 with Message 'Invalid resource id'; actual 400 with Message absent.

Cause 4 — CreateRuleSet: expected 400 with Message 'Invalid Role ARN: <submitted value>'; actual 400 with Message absent (one input shape) and actual 200 with no error at all (another), where expected was 400 '__type' 'com.amazon.pancetta#ValidationException' plus that Message.

Cause 5 — CreateIngressPoint: expected 400 {'__type': 'com.amazon.pancetta#ValidationException', 'Message': 'Public Auth IngressPoint is not compatible with TlsPolicy Optional'}; actual 200.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a botocore `mailmanager` client at it.
2. Cause 1: call get_rule_set / get_traffic_policy / get_relay / get_ingress_point with an id that does not exist — observe HTTP 404 instead of 400, and GetIngressPoint's non-AWS message wording.
3. Cause 2: start_archive_search(ArchiveId=<valid>, Filters={'Include': [{'BooleanExpression': {'Evaluate': {'Attribute': 'HAS_LINKS'}, 'Operator': 'IS_TRUE'}}]}, FromTimestamp=..., ToTimestamp=..., MaxResults=10) — observe 200.
4. Cause 3: delete_addon_instance(AddonInstanceId=<a syntactically acceptable but invalid id>) — observe a 400 with no Message.
5. Cause 4: create_rule_set with an action carrying a role member set to a bare name such as 'sim2real-probe-role' — observe 200 (or a 400 with no Message) instead of 'Invalid Role ARN: sim2real-probe-role'.
6. Cause 5: create_ingress_point(Type='AUTH', TlsPolicy='OPTIONAL', ...) — observe 200.
7. Re-replay the fixture steps listed in trace_ids to confirm.
