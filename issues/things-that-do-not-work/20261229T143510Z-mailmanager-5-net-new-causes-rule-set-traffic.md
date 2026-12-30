Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mailmanager.create-open-ingress-point-returns-the-id-every-read-resolves mailmanager.closed-ingress-point-refuses-smtp-until-reopened mailmanager.create-ingress-point-client-token-replay-rejected mailmanager.create-ingress-point-of-a-type-outside-its-condition-denied mailmanager.create-ingress-point-outside-rule-set-arn-condition-denied mailmanager.create-ingress-point-outside-traffic-policy-arn-condition-denied mailmanager.traffic-policy-update-changes-rcpt-verdict-on-a-live-ingress-point mailmanager.create-ingress-point-naming-a-deleted-rule-set-or-traffic-policy-rejected mailmanager.invoke-lambda-action-rejects-function-arn-off-pattern mailmanager.rule-set-dmarc-value-in-lower-case-rejected mailmanager.auth-ingress-point-smtp-login-with-a-wrong-password-rejected mailmanager.swapping-an-ingress-point-traffic-policy-keeps-its-other-properties
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager.create-open-ingress-point-returns-the-id-every-read-resolves|run#9|AssertionError|assert re.fullmatch(r"inp-[0-9a-z]+", first) and len(first) <= 100, (
Issue-Key: mailmanager.closed-ingress-point-refuses-smtp-until-reopened|run#5|AssertionError|assert re.fullmatch(r"rs-[a-z0-9]+", rule_set_id), f"RuleSetId of {len(rule_set_id)} chars lacks the rs- form"
Issue-Key: mailmanager.create-ingress-point-client-token-replay-rejected|run#5|AssertionError|assert re.fullmatch(r"rs-[a-z0-9]+", rule_set_id), f"RuleSetId of {len(rule_set_id)} chars lacks the rs- form"
Issue-Key: mailmanager.create-ingress-point-of-a-type-outside-its-condition-denied|run#6|AssertionError|assert re.fullmatch(r"tp-[a-z0-9]{1,97}", policy_id), (
Issue-Key: mailmanager.create-ingress-point-outside-rule-set-arn-condition-denied|rule_set#5|AssertionError|assert re.fullmatch(r"rs-[a-z0-9]{1,97}", rid), (
Issue-Key: mailmanager.create-ingress-point-outside-traffic-policy-arn-condition-denied|new_policy#5|AssertionError|assert re.fullmatch(r"tp-[a-z0-9]{1,97}", pid), (
Issue-Key: mailmanager.traffic-policy-update-changes-rcpt-verdict-on-a-live-ingress-point|run#5|AssertionError|assert re.fullmatch(r"rs-[a-z0-9]+", rule_set_id), f"RuleSetId of {len(rule_set_id)} chars lacks the rs- form"
Issue-Key: mailmanager.create-ingress-point-naming-a-deleted-rule-set-or-traffic-policy-rejected|run#11|AssertionError|assert got == ("ValidationException", "RuleSet does not exist"), (
Issue-Key: mailmanager.invoke-lambda-action-rejects-function-arn-off-pattern|run#25|AssertionError|assert got == want, f"off-pattern FunctionArn answered {got!r}, expected {want!r}"
Issue-Key: mailmanager.rule-set-dmarc-value-in-lower-case-rejected|run#11|AssertionError|assert got == ("ValidationException", _REFUSED_MESSAGE), f"the refusal was {got!r}"
Issue-Key: mailmanager.auth-ingress-point-smtp-login-with-a-wrong-password-rejected|_attempt#12|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as session:
Issue-Key: mailmanager.swapping-an-ingress-point-traffic-policy-keeps-its-other-properties|_rcpt_reply#18|EgressRefused|with smtplib.SMTP(host, port, timeout=30) as session:
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: 5070f17343c0da6f5f189cdd6634554ea7fca3f2

# mailmanager: 5 net-new causes — rule set / traffic policy / ingress point ids are minted without their rs-/tp-/inp- prefix, the absent-rule-set refusal is GetRuleSet's wording, two ValidationException messages are emulator-formatted, and an ACTIVE ingress point publishes an unserved EC2-internal host

> _Note: this issue was identified against the code base at commit `5070f17343c0da6f5f189cdd6634554ea7fca3f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIngressPoint

## Description
Five distinct root causes in the Mail Manager emulator, all grounded in failing behavioral checks of this suite. A fixer must close ALL FIVE before submitting.

Cause 1 of 5: CreateRuleSet, CreateTrafficPolicy and CreateIngressPoint mint identifiers with no resource-type prefix.
AWS: recorded behavior only — the Smithy model constrains RuleSetId / TrafficPolicyId / IngressPointId only by @length min 1 max 100 (com.amazonaws.mailmanager#RuleSetId, #TrafficPolicyId, #IngressPointId), so the form is not modeled, but every recording of the real service returns an id of the form `<type-prefix>-<lower-case alphanumerics>`: `rs-` for a rule set, `tp-` for a traffic policy, `inp-` for an ingress point (the recorded iam__mailmanager checks construct absent ids in exactly that form, and the real service's GetRuleSet/GetIngressPoint resolve only such ids).
Emulator: each Create* returns a bare 32-character lower-case hex string with no prefix, e.g. CreateIngressPoint answered IngressPointId '3f890035569d40eb910a2dec89025cc1' and CreateRuleSet answered a 32-char id with no `rs-`.
Why: a client that routes, logs, parses or validates Mail Manager ids by their type prefix (and every console/CLI/CloudFormation consumer that distinguishes a rule-set id from a traffic-policy id by prefix) cannot tell the three resource kinds apart, and any client-side pattern check on `rs-`/`tp-`/`inp-` rejects an id the emulator just minted.
Why the general rule: the prefix is fixed text determined by the resource kind; the suffix is a freshly generated value (never the literal suffix of any one recording).
Fix: the id generator used by the create handlers for rule sets, traffic policies and ingress points (the mailmanager crate's state/id minting, reached from ops/create_rule_set.rs, ops/create_traffic_policy.rs, ops/create_ingress_point.rs).
Traces: mailmanager.create-open-ingress-point-returns-the-id-every-read-resolves, mailmanager.closed-ingress-point-refuses-smtp-until-reopened, mailmanager.create-ingress-point-client-token-replay-rejected, mailmanager.create-ingress-point-of-a-type-outside-its-condition-denied, mailmanager.create-ingress-point-outside-rule-set-arn-condition-denied, mailmanager.create-ingress-point-outside-traffic-policy-arn-condition-denied, mailmanager.traffic-policy-update-changes-rcpt-verdict-on-a-live-ingress-point.

Cause 2 of 5: CreateIngressPoint naming a rule set that does not exist (deleted or never created) is refused with the not-found wording of GetRuleSet instead of AWS's validation sentence.
AWS: ValidationException (modeled com.amazonaws.mailmanager#ValidationException, httpError 400) with the fixed message `RuleSet does not exist` — the whole message is fixed text and carries no id. (For the companion case the recorded wording is `TrafficPolicy <id> does not exist`, where `TrafficPolicy <` and `> does not exist` are fixed and the id comes from the request; and the distinct GetRuleSet/absent-rule-set read is ResourceNotFoundException `Rule set does not exist: <RuleSetId>`.)
Emulator: ValidationException with message `Rule set does not exist: <RuleSetId>` — i.e. the ResourceNotFoundException wording of the read path, with the request's id appended.
Why: a client matching the documented validation sentence (or distinguishing the create-time validation refusal from the read-time not-found refusal by its text) does not recognise the refusal; the two refusal classes become indistinguishable.
Fix: the absent-rule-set branch of CreateIngressPoint's validation in the mailmanager crate's ops/create_ingress_point.rs, which must emit the create-path sentence rather than reuse the GetRuleSet message builder.
Traces: mailmanager.create-ingress-point-naming-a-deleted-rule-set-or-traffic-policy-rejected.

Cause 3 of 5: a @pattern constraint violation inside CreateRuleSet rules is reported with the rejected value echoed and the regex quoted with its anchors.
AWS: ValidationException 400 with message `1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern without ^ and $>` — fixed text is `1 validation error detected: Value at '`, `' failed to satisfy constraint: Member must satisfy regular expression pattern: `; the variable parts are the member path taken from the request (here `rules.1.member.actions.1.member.invokeLambda.functionArn`) and the pattern taken from the model, printed unanchored (`[a-zA-Z0-9:_/+=,@.#-]+`; the model traits are written `^[a-zA-Z0-9:_/+=,@.#-]+$`, cf. com.amazonaws.mailmanager#IamRoleArn / #NameOrArn). AWS does NOT echo the offending value for this member.
Emulator: `1 validation error detected: Value '<the offending ARN>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9:_/+=,@.#-]+$` — it inserts a `Value '<value>'` clause and prints the anchored regex.
Why: a client (or a test harness, or a user-facing error surface) that parses the sentence or compares it to the documented refusal sees a different message, and the leaked value changes the message length and content for the same defect class.
Fix: the shared constraint-violation message formatter used by the mailmanager request validation (pattern branch): drop the value clause for this member class and strip the anchors from the quoted pattern.
Traces: mailmanager.invoke-lambda-action-rejects-function-arn-off-pattern.

Cause 4 of 5: an enum constraint violation on a LIST member is reported against the element path with the value echoed and without AWS's nested-constraint wrapper.
AWS: ValidationException 400 with message `1 validation error detected: Value at '<list path>' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [QUARANTINE, NONE, REJECT]]` — fixed text is `1 validation error detected: Value at '`, `' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [`, `]]`; the variable part is the collection's path from the request (here `rules.1.member.unless.1.member.dmarcExpression.values`) and the accepted value set (recorded order `QUARANTINE, NONE, REJECT`; the model declares com.amazonaws.mailmanager#RuleDmarcPolicy as NONE, QUARANTINE, REJECT). AWS names the LIST, not the element, and echoes no value.
Emulator: `1 validation error detected: Value 'reject' at 'rules.1.member.unless.1.member.dmarcExpression.values.1.member' failed to satisfy constraint: Member must satisfy enum value set: [NONE, QUARANTINE, REJECT]` — it echoes the rejected value, points at `...values.1.member` instead of `...values`, and omits the `Member must satisfy constraint: [...]` wrapper AWS uses for a violation reached through a collection.
Why: the same request yields a different diagnosis path and sentence, so a client cannot locate the offending field from the message or match the documented refusal.
Fix: the same mailmanager constraint-violation formatter, enum/collection branch: report the collection path, wrap the inner constraint, and emit the value set in the recorded order without echoing the value.
Traces: mailmanager.rule-set-dmarc-value-in-lower-case-rejected.

Cause 5 of 5: an ACTIVE ingress point is published on an EC2-internal host the emulator does not serve, so no SMTP conversation with the endpoint is reachable.
AWS: recorded behavior only — GetIngressPoint of an ACTIVE public endpoint publishes an ARecord that resolves to the ingress endpoint and accepts SMTP on port 25/587 (the recordings complete the full AUTH / MAIL FROM / RCPT TO exchange against it).
Emulator: the endpoint host it announces is an EC2-internal name of the form `ip-<private-ip-with-dashes>.<region>.compute.internal`, which is not an address the emulator serves; every check that connects is refused with `CapabilityNotOffered: the target serves no address for ip-10-0-173-241.us-west-2.compute.internal`. The emulator announced an address other than the one it is reached on.
Why: every data-plane behavior of an ingress point (SMTP AUTH rejection, traffic-policy verdicts after a policy swap, archiving) is unobservable to a client that follows the published ARecord.
Fix: the ARecord/endpoint-host projection for an ACTIVE ingress point (mailmanager ops/get_ingress_point.rs and ops/list_ingress_points.rs plus the ingress-point state that records the published host), which must publish the host the emulator's SMTP listener is reachable on.
Related: open issue 20261215T215303Z-mailmanager-getingresspoint-publishes-an-arecord-naming-an-ec2.md describes the same projection but does not carry these two checks' replay keys, so they are filed here; they should be re-replayed with that fix.
Traces: mailmanager.auth-ingress-point-smtp-login-with-a-wrong-password-rejected, mailmanager.swapping-an-ingress-point-traffic-policy-keeps-its-other-properties.

## Evidence
Cause 1 — expected: `IngressPointId` of the form `inp-<lower-case alphanumerics>` (and `rs-…`, `tp-…` for the other two creates); actual: `AssertionError: IngressPointId has shape '3f890035569d40eb910a2dec89025cc1', expected inp- followed by lower-case alphanumerics`; `AssertionError: RuleSetId of 32 chars lacks the rs- form`; `AssertionError: TrafficPolicyId of 32 chars is not in the tp- form`.

Cause 2 — expected: ('ValidationException', 'RuleSet does not exist'); actual: ('ValidationException', 'Rule set does not exist: 37854e8d10f054f8975835de1c9756ce') (`AssertionError: a deleted rule set was refused with …`). The id in the actual message is a per-run value; the divergence is the sentence form, which must be the fixed text `RuleSet does not exist` with no id.

Cause 3 — expected: ('ValidationException', "1 validation error detected: Value at 'rules.1.member.actions.1.member.invokeLambda.functionArn' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9:_/+=,@.#-]+"); actual: ('ValidationException', "1 validation error detected: Value 'arn:aws:lambda:<region>:<account>:function:<name>!1' at 'rules.1.member.actions.1.member.invokeLambda.functionArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9:_/+=,@.#-]+$"). HTTP status and error code agree (400 / ValidationException); the message diverges by the added `Value '<value>'` clause and the `^`/`$` anchors.

Cause 4 — expected: ('ValidationException', "1 validation error detected: Value at 'rules.1.member.unless.1.member.dmarcExpression.values' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [QUARANTINE, NONE, REJECT]]"); actual: ('ValidationException', "1 validation error detected: Value 'reject' at 'rules.1.member.unless.1.member.dmarcExpression.values.1.member' failed to satisfy constraint: Member must satisfy enum value set: [NONE, QUARANTINE, REJECT]").

Cause 5 — expected: a TCP/SMTP conversation with the host GetIngressPoint publishes (recorded checks reach `235`/`250`/`550 5.7.1 Delivery not authorized, message refused`); actual: `CapabilityNotOffered: the target serves no address for ip-10-0-173-241.us-west-2.compute.internal` raised in egress.py before any SMTP command — the published host form `ip-<private-ip>.<region>.compute.internal` is not served by the emulator (the particular IP is a per-run value).

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a botocore `mailmanager` client at it.
2. Cause 1: `create_rule_set(RuleSetName=…, Rules=[…])`, `create_traffic_policy(TrafficPolicyName=…, PolicyStatements=[], DefaultAction='DENY')`, then `create_ingress_point(IngressPointName=…, Type='OPEN', RuleSetId=…, TrafficPolicyId=…)` — observe each returned id is a bare 32-char hex with no `rs-`/`tp-`/`inp-` prefix.
3. Cause 2: create a rule set, `delete_rule_set` it, then `create_ingress_point` naming that RuleSetId — observe ValidationException `Rule set does not exist: <id>` instead of `RuleSet does not exist`.
4. Cause 3: `create_rule_set` with a rule whose `Actions[0].InvokeLambda.FunctionArn` contains a character outside `[a-zA-Z0-9:_/+=,@.#-]` (e.g. a trailing `!1`) — compare the ValidationException message to AWS's.
5. Cause 4: `create_rule_set` with `Rules=[{'Name':…,'Unless':[{'DmarcExpression':{'Operator':'EQUALS','Values':['reject']}}],'Actions':[{'Drop':{}}]}]` — compare the ValidationException message to AWS's.
6. Cause 5: create an OPEN/AUTH ingress point, poll `get_ingress_point` until Status ACTIVE, read `ARecord`, and open an SMTP connection to it — the published host is an `ip-…compute.internal` name the emulator does not serve.
7. Re-replay the behavioral checks listed in trace_ids to confirm.
