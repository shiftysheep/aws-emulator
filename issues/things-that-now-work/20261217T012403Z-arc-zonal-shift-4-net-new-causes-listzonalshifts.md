Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: arc-zonal-shift.list-zonal-shifts-unissued-next-token-rejected arc-zonal-shift.practice-run-outcome-alarm-identifier-length-limit-rejected arc-zonal-shift.start-practice-run-during-customer-shift-rejected arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns
Issue-Shape-Id: com.amazonaws.arczonalshift#PercDataPlane
Issue-Key: arc-zonal-shift.list-zonal-shifts-unissued-next-token-rejected|run#15|AssertionError|assert got == ("ValidationException", "Invalid next-token."), f"an unissued nextToken was answered with {got!r}"
Issue-Key: arc-zonal-shift.practice-run-outcome-alarm-identifier-length-limit-rejected|run#13|AssertionError|assert got == want, f"1025-character identifier: expected {want!r}, got {got!r}"
Issue-Key: arc-zonal-shift.start-practice-run-during-customer-shift-rejected|_refused#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns|run#14|AssertionError|assert re.fullmatch(host_form, host), f"load balancer DNS name has an unexpected form: {host!r}"
Issue-Finder-Service: com.amazonaws.arczonalshift#PercDataPlane
Issue-Trace-Services: com.amazonaws.arczonalshift#PercDataPlane
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# arc-zonal-shift: 4 net-new causes — ListZonalShifts nextToken refusal message, alarmIdentifier length-validation message echoes the value, StartPracticeRun accepted during an active customer shift, and the managed NLB's DNSName is an IP:port literal

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartPracticeRun

## Description
Four independent root causes in the ARC Zonal Shift emulator, each grounded in one failing behavioral check.

Cause 1 of 4: ListZonalShifts answers a nextToken it never issued with the wrong ValidationException message.
AWS: ListZonalShifts takes an optional nextToken (Smithy: ListZonalShiftsRequest.nextToken, httpQuery 'nextToken'; the only modeled error is ValidationException, httpError 400). Recorded behavior: a nextToken the service never issued — a free-form string, and an issued token with a single character changed — is refused with code ValidationException and the message 'Invalid next-token.' That message is fixed text in full: it carries no value from the request or from state, so neither the offending token nor a member path appears in it.
Emulator: the same call is refused with ValidationException but the message 'nextToken is not a token this service issued'.
Why: the status (400) and code match, but the message does not. A client that keys recovery or test assertions on the message text — and anything that surfaces the message to an operator — sees wording AWS never emits, so message-matching logic silently stops matching.
Fix: the message text produced by ListZonalShifts' nextToken validation (the operation's pagination-token validation path), not its status or code.
Traces: arc-zonal-shift.list-zonal-shifts-unissued-next-token-rejected.

Cause 2 of 4: the alarmIdentifier length-validation message echoes the rejected value instead of omitting it.
AWS: Smithy: ControlCondition.alarmIdentifier targets MetricIdentifier with @length min 8, max 1024 (required). Recorded behavior: CreatePracticeRunConfiguration with a 1025-character outcomeAlarms[0].alarmIdentifier is refused with ValidationException and the message "1 validation error detected: Value at 'outcomeAlarms.1.member.alarmIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1024". Fixed text: '1 validation error detected: Value at ', " failed to satisfy constraint: Member must have length less than or equal to ". Variable parts: the member path (from the request's member position, 1-based — hence 'outcomeAlarms.1.member.alarmIdentifier') and the bound from the model (1024; the same template with 'greater than or equal to 8' for the min bound). Notably AWS does NOT interpolate the offending value for this member — the phrase is 'Value at <path>', not "Value '<value>' at <path>".
Emulator: answers "1 validation error detected: Value 'arn:aws:cloudwatch:...aaaa... [1025 bytes]' at 'outcomeAlarms.1.member.alarmIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1024" — it inserts the rejected value (and a locally invented '[N bytes]' truncation marker that AWS never emits) into a message whose AWS form has no value slot at all.
Why: the message differs from AWS's wording for this error class, and the emulator leaks an over-length request value into an error string AWS keeps value-free; clients asserting on or logging the documented message diverge.
Fix: the length-constraint message template used by CreatePracticeRunConfiguration's input validation for ControlCondition.alarmIdentifier — emit 'Value at <path>' with no value and no byte-count marker.
Traces: arc-zonal-shift.practice-run-outcome-alarm-identifier-length-limit-rejected.

Cause 3 of 4: StartPracticeRun is accepted while a customer zonal shift is active on the same resource.
AWS: Smithy: StartPracticeRun declares ConflictException (httpError 409) with required members message and reason, reason targeting ConflictExceptionReason whose values include ZonalShiftAlreadyExists. Recorded behavior: with an ACTIVE customer (non-practice) zonal shift holding a resource, StartPracticeRun on that resource is refused with HTTP 409 ConflictException, reason 'ZonalShiftAlreadyExists', message "There's already an active zonal shift for that resource." — entirely fixed text, no values interpolated — and no practice run is created (ListZonalShifts shows only the customer shift ACTIVE and no PRACTICE_RUN shift in any status). After the customer shift is cancelled the same StartPracticeRun succeeds.
Emulator: returns HTTP 200 with a fully formed practice run (zonalShiftId, status ACTIVE, awayFrom the requested zone, startTime/expiryTime) while the customer shift is still ACTIVE, so two shifts coexist on one resource.
Why: zonal-shift precedence is the point of the API — a customer shift outranks a practice run. A client gets a practice run AWS would have refused, and its state afterwards (two concurrent shifts on one resource, PRACTICE_RUN shifts that AWS would never have recorded) is unreachable on AWS, so error-handling paths for ConflictException are never exercised and cleanup logic sees shifts it cannot explain.
Fix: StartPracticeRun's handler must consult the resource's current shift state before minting a shift and raise ConflictException(reason=ZonalShiftAlreadyExists) when any ACTIVE shift already holds the resource; nothing may be persisted on the refusal.
Traces: arc-zonal-shift.start-practice-run-during-customer-shift-rejected.

Cause 4 of 4: the DNSName of the ARC-managed network load balancer is an IP:port authority, so the shifted zone's address cannot be observed in DNS.
AWS: recorded behavior only (the DNS name is not in the arc-zonal-shift model; it comes from the load balancer the ARC check manages). A network load balancer's DNSName is a resolvable DNS hostname with no port — a name under the regional elb domain — and the zonal names derived from it resolve to the per-AZ node addresses; starting a zonal shift withdraws the shifted zone's address from the load balancer's DNS answer.
Emulator: the emulator serves '127.0.0.1:46525' where the DNS name belongs — an IP literal with a port appended, which is not a DNS name at all, so no zonal name exists under it and the withdrawal of a shifted zone's address cannot be expressed or observed.
Why: a client that resolves the load balancer name (every real traffic client does) has nothing to resolve, and the observable effect of a zonal shift — the shifted AZ's address leaving the DNS answer — is simply absent, so zonal shifts have no data-plane consequence in the emulator.
Fix: the load balancer's DNS-name projection and the DNS answers derived from it (the elbv2 state/serializer the ARC resource is built on, plus the zonal-shift effect on that answer). Note: the concrete host and port of any one run are environment values and are not the requirement — the requirement is that the field is a port-free DNS hostname with resolvable zonal names. Related open issues name the same family but do not carry this check: 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md and 20261207T053635Z-elbv2-the-zonal-name-az-dnsname-of-an.md.
Traces: arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns.

## Evidence
Cause 1: expected ('ValidationException', 'Invalid next-token.'), got ('ValidationException', 'nextToken is not a token this service issued').
Cause 2: expected ('ValidationException', "1 validation error detected: Value at 'outcomeAlarms.1.member.alarmIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1024"), got ('ValidationException', "1 validation error detected: Value 'arn:aws:cloudwatch:us-west-2:...aaaa... [1025 bytes]' at 'outcomeAlarms.1.member.alarmIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1024").
Cause 3: expected a refusal ('ConflictException', "There's already an active zonal shift for that resource.", 'ZonalShiftAlreadyExists'); got HTTP 200 with {'zonalShiftId': ..., 'awayFrom': 'usw2-az1', 'status': 'ACTIVE', 'comment': 'practice during a customer shift'} while the customer shift was still ACTIVE.
Cause 4: AssertionError: load balancer DNS name has an unexpected form: '127.0.0.1:46525' (expected a port-free DNS hostname under the regional elb domain).

## Steps to Reproduce
Cause 1: register an internal NLB with ARC, start and cancel two zonal shifts on it, call ListZonalShifts(resourceIdentifier=<arn>, status='CANCELED', maxResults=1) to obtain a nextToken, then call it again with nextToken='sim2real-never-issued-page-token' (and with the issued token mutated in one character) and inspect the error code and message.
Cause 2: call CreatePracticeRunConfiguration(resourceIdentifier=<managed NLB arn>, outcomeAlarms=[{'type':'CLOUDWATCH','alarmIdentifier': <1025-character string>}]) with client-side parameter validation disabled and inspect the ValidationException message.
Cause 3: on an ARC-managed NLB with a practice run configuration, call StartZonalShift(awayFrom=<az id>, expiresIn='20m'), then call StartPracticeRun(resourceIdentifier=<same arn>, awayFrom=<same az id>); AWS refuses with 409 ConflictException/ZonalShiftAlreadyExists, the emulator returns an ACTIVE practice run.
Cause 4: CreateLoadBalancer (internal, type network, two subnets), enable zonal_shift.config.enabled, read the load balancer's DNS name and try to resolve it and its <az>.<dns-name> zonal names before and after StartZonalShift.
