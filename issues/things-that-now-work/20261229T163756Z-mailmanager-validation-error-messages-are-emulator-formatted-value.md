Issue-Source: trace-sweep-divergence
Issue-Trace: mailmanager-archive-search-max-results-range
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mailmanager-archive-search-max-results-range mailmanager-delete-addon-instance-id-length-bounds mailmanager-ingress-point-id-length-bounds mailmanager-ingress-point-public-ip-type-outside-enum mailmanager-ingress-point-status-to-update-outside-enum mailmanager-relay-name-pattern-refuses-a-dot mailmanager-rule-set-dmarc-value-enum mailmanager-rule-set-ip-operator-enum mailmanager-rule-set-qbusiness-role-arn-character-set mailmanager-rule-set-replace-recipient-address-pattern mailmanager-rule-set-sns-action-failure-policy-enum mailmanager-rule-set-sns-topic-arn-length-bound mailmanager-traffic-policy-ipv6-cidr-pattern
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager|StartArchiveSearch|4xx->4xx|$.message
Issue-Key: mailmanager|DeleteAddonInstance|4xx->4xx|$.message
Issue-Key: mailmanager|DeleteIngressPoint|4xx->4xx|$.message
Issue-Key: mailmanager|CreateIngressPoint|4xx->4xx|$.message
Issue-Key: mailmanager|UpdateIngressPoint|4xx->4xx|$.message
Issue-Key: mailmanager|CreateRelay|4xx->4xx|$.message
Issue-Key: mailmanager|CreateRuleSet|4xx->4xx|$.message
Issue-Key: mailmanager|UpdateRuleSet|4xx->4xx|$.message
Issue-Key: mailmanager|CreateTrafficPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: e94606dc946d6fb803e5904f2ab98121e895f6f7

# mailmanager validation-error messages are emulator-formatted: value echoed, regex anchored, collection paths and value-set order wrong

> _Note: this issue was identified against the code base at commit `e94606dc946d6fb803e5904f2ab98121e895f6f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartArchiveSearch

## Description
The Mail Manager emulator refuses constraint violations with the right HTTP status (400) and the right error code (ValidationException), but it builds the message body itself instead of AWS's sentence. Four distinct formatter defects show up across nine replayed clusters covering seven operations (StartArchiveSearch, DeleteAddonInstance, DeleteIngressPoint, CreateIngressPoint, UpdateIngressPoint, CreateRelay, CreateRuleSet, UpdateRuleSet, CreateTrafficPolicy). A fixer must close ALL FOUR before submitting.

Cause 1 of 4: the message echoes the rejected value in a `Value '<value>'` clause that AWS does not emit.
AWS: ValidationException, HTTP 400 (Smithy: com.amazonaws.mailmanager#ValidationException, @httpError 400; the recorded wire body uses `__type` `com.amazon.coral.validate#ValidationException` and the lower-case `message` key). The sentence is `1 validation error detected: Value at '<member path>' failed to satisfy constraint: <constraint sentence>`. Fixed text: `<n> validation error(s) detected: Value at '`, `' failed to satisfy constraint: `. Variable parts: the count, the member path taken from the request, and the constraint sentence derived from the model trait (`Member must have value less than or equal to <max>`, `Member must have length less than or equal to <max>`, `Member must satisfy enum value set: [...]`, `Member must satisfy regular expression pattern: <pattern>`); the limits come from the model (e.g. Smithy: StartArchiveSearch.MaxResults -> SearchMaxResults @range min 0 max 1000; DeleteAddonInstance.addonInstanceId @length max 67 @pattern ai-[a-zA-Z0-9]{1,64}; DeleteIngressPoint.ingressPointId @length max 100). AWS never inserts the offending value for these members.
Emulator: it inserts `Value '<the offending value>' at '...'`, e.g. `1 validation error detected: Value '1001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000`.
Why: a client or error surface that matches or parses the documented refusal sentence does not recognise the refusal, and the emulator leaks the submitted value into a message AWS keeps value-free (a real concern when the member is sensitive).
Fix: the shared constraint-violation message formatter used by mailmanager request validation (the validate stage reached from the ops in services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/): drop the `Value '<value>'` clause.
Traces: mailmanager-archive-search-max-results-range#task#6 (and task#7), mailmanager-delete-addon-instance-id-length-bounds#task#4, mailmanager-ingress-point-id-length-bounds#task#5, mailmanager-ingress-point-public-ip-type-outside-enum#task#1 (and task#2), mailmanager-ingress-point-status-to-update-outside-enum#task#1, mailmanager-relay-name-pattern-refuses-a-dot#task#1, mailmanager-rule-set-ip-operator-enum#task#3.

Cause 2 of 4: a @pattern constraint is quoted with its anchors.
AWS: the pattern is printed WITHOUT the leading `^` and trailing `$`, e.g. `Member must satisfy regular expression pattern: [a-zA-Z0-9-_]+` for CreateRelay.relayName and `ai-[a-zA-Z0-9]{1,64}` for addonInstanceId, although the model traits are written anchored (Smithy: com.amazonaws.mailmanager#RelayName @pattern ^[a-zA-Z0-9-_]+$).
Emulator: it quotes the anchored model trait verbatim: `... pattern: ^[a-zA-Z0-9-_]+$`.
Why: the message differs from the documented refusal for every pattern violation in the service, so sentence-level comparison fails even when the diagnosis is right.
Fix: same formatter, @pattern branch — strip the anchors from the quoted pattern.
Traces: mailmanager-relay-name-pattern-refuses-a-dot#task#1, mailmanager-delete-addon-instance-id-length-bounds#task#4, mailmanager-traffic-policy-ipv6-cidr-pattern#task#1.

Cause 3 of 4: a violation reached THROUGH a list is reported at the element path and without AWS's nested-constraint wrapper.
AWS: when the violated constraint belongs to a list's member, AWS names the LIST and wraps the inner constraints: `Value at '<list path>' failed to satisfy constraint: Member must satisfy constraint: [<inner constraint>, <inner constraint>, ...]`. Fixed text: `' failed to satisfy constraint: Member must satisfy constraint: [`, `]`; the variable parts are the collection path from the request and the full list of the element's constraints, in the recorded order. Recorded examples: `rules.1.member.conditions.1.member.dmarcExpression.values` -> `[Member must satisfy enum value set: [QUARANTINE, NONE, REJECT]]` (Smithy: com.amazonaws.mailmanager#RuleDmarcPolicy), and `policyStatements.1.member.conditions.1.member.ipv6Expression.values` -> `[Member must have length less than or equal to 49, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: <ipv6 cidr pattern>]` — note AWS reports EVERY constraint of the element shape, not just the one that failed.
Emulator: it points at the element (`...values.2.member`, `...values.1.member`), emits only the single failing constraint, and omits the `Member must satisfy constraint: [...]` wrapper entirely.
Why: a client cannot locate the offending field from the message (the element index AWS does not report vs. the collection AWS does), and the refusal text for every collection-member violation in the service differs from AWS's.
Fix: same formatter, collection branch — report the collection path and wrap the element shape's constraint list.
Traces: mailmanager-rule-set-dmarc-value-enum#task#1, mailmanager-traffic-policy-ipv6-cidr-pattern#task#1.

Cause 4 of 4: the accepted enum value set is printed in model-declaration order rather than the order AWS reports.
AWS: `Member must satisfy enum value set: [DUAL_STACK, IPV4]` for networkConfiguration.publicNetworkConfiguration.ipType and `[QUARANTINE, NONE, REJECT]` for a DMARC policy value — the bracketed list is fixed text for that member.
Emulator: `[IPV4, DUAL_STACK]` and `[NONE, QUARANTINE, REJECT]` respectively, i.e. the order the Smithy enum declares (Smithy: com.amazonaws.mailmanager#IpType values IPV4, DUAL_STACK; #RuleDmarcPolicy values NONE, QUARANTINE, REJECT).
Why: byte-for-byte comparison of the refusal message fails; the set is part of the message's fixed text, not a per-run value.
Fix: same formatter, enum branch — emit the value set in the order AWS reports for that member rather than the model order.
Traces: mailmanager-ingress-point-public-ip-type-outside-enum#task#1, mailmanager-rule-set-dmarc-value-enum#task#1.

## Evidence
Cause 1 — StartArchiveSearch, expected message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000"; actual "1 validation error detected: Value '1001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000" (status 400 and ValidationException agree; '1001' is the request's value and is a per-run filler of the template, not part of it). Same shape of divergence on DeleteIngressPoint ('inp-000...' echoed), UpdateIngressPoint ('PAUSED' echoed), CreateIngressPoint ('IPV6' echoed), CreateRelay ('sim2real-probe-mm-rly_9904ce73.v1' echoed), UpdateRuleSet ('CIDR_IN' echoed), DeleteAddonInstance (value echoed in BOTH of the two reported errors).

Cause 2 — DeleteAddonInstance, expected "... Member must satisfy regular expression pattern: ai-[a-zA-Z0-9]{1,64}"; actual "... Member must satisfy regular expression pattern: ^ai-[a-zA-Z0-9]{1,64}$". CreateRelay, expected "... pattern: [a-zA-Z0-9-_]+"; actual "... pattern: ^[a-zA-Z0-9-_]+$".

Cause 3 — CreateRuleSet, expected "1 validation error detected: Value at 'rules.1.member.conditions.1.member.dmarcExpression.values' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [QUARANTINE, NONE, REJECT]]"; actual "1 validation error detected: Value 'SPAM' at 'rules.1.member.conditions.1.member.dmarcExpression.values.2.member' failed to satisfy constraint: Member must satisfy enum value set: [NONE, QUARANTINE, REJECT]". CreateTrafficPolicy, expected the ipv6Expression.values collection path with the three-constraint wrapper (length <= 49, length >= 0, pattern); actual the `...values.1.member` element path with only the pattern constraint, anchored.

Cause 4 — CreateIngressPoint, expected "... enum value set: [DUAL_STACK, IPV4]"; actual "... enum value set: [IPV4, DUAL_STACK]".

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a botocore `mailmanager` client at it.
2. Cause 1: call start_archive_search(ArchiveId=<a valid archive>, FromTimestamp=..., ToTimestamp=..., MaxResults=1001) and compare the ValidationException message with AWS's.
3. Cause 2: call create_relay(RelayName='x.y', ServerName='smtp.example.com', ServerPort=587, Authentication={'NoAuthentication': {}}) and inspect the quoted pattern.
4. Cause 3: call create_rule_set with a rule whose Conditions[0].DmarcExpression.Values contains a value outside [NONE, QUARANTINE, REJECT], and create_traffic_policy with a PolicyStatements[0].Conditions[0].Ipv6Expression.Values entry that is a bare address with no /prefix — inspect the reported member path and the constraint wrapper.
5. Cause 4: call create_ingress_point(..., NetworkConfiguration={'PublicNetworkConfiguration': {'IpType': 'IPV6'}}) and inspect the bracketed value set.
6. Re-replay the fixture steps listed in trace_ids to confirm.
