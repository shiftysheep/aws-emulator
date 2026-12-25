Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: arc-zonal-shift.practice-run-outcome-alarm-identifier-length-limit-rejected arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns
Issue-Shape-Id: com.amazonaws.arczonalshift#PercDataPlane
Issue-Key: arc-zonal-shift.practice-run-outcome-alarm-identifier-length-limit-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {result!r}")
Issue-Key: arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns|run#14|AssertionError|assert re.fullmatch(host_form, host), f"load balancer DNS name has an unexpected form: {host!r}"
Issue-Finder-Service: com.amazonaws.arczonalshift#PercDataPlane
Issue-Trace-Services: com.amazonaws.arczonalshift#PercDataPlane
Issue-Commit: ecc1b48c0019920f71f60110c5fc023daff2a186

# arc-zonal-shift: 2 net-new causes — CreatePracticeRunConfiguration accepts an alarmIdentifier that names no CloudWatch alarm once it is within the length bounds, and the ARC-managed NLB's DNSName is still an IP:port literal

> _Note: this issue was identified against the code base at commit `ecc1b48c0019920f71f60110c5fc023daff2a186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePracticeRunConfiguration

## Description
Two independent root causes in the ARC Zonal Shift emulator, each grounded in one failing behavioral check. Both surviving failures of this run are bundled here; a fixer must close BOTH before submitting.

Cause 1 of 2: CreatePracticeRunConfiguration accepts an outcome alarmIdentifier that passes the length constraint but is not a valid CloudWatch alarm, and persists it.
Failing check id: arc-zonal-shift.practice-run-outcome-alarm-identifier-length-limit-rejected
  AWS:      Smithy (services/service-com-amazonaws-arczonalshift-percdataplane): CreatePracticeRunConfiguration POST /configuration, success code 201; outcomeAlarms is required, a list of ControlCondition with @length min 1 max 10; ControlCondition.alarmIdentifier targets MetricIdentifier with @length min 8, max 1024 and pattern ^.*$; modeled errors include ValidationException (httpError 400, required members message + reason). The length constraint is only the first gate: an identifier of exactly 1024 characters satisfies it, and AWS then judges the value as an alarm. Recorded behavior: an identifier that is within the bounds but does not resolve to a CloudWatch alarm the account owns is refused with HTTP 400, code ValidationException and the message "Invalid alarm condition: 'Provide a valid Amazon Cloudwatch alarm ARN or other valid supported alarm'". That message is fixed text in full — it carries no value from the request or from state, so neither the offending identifier nor a member path appears in it. The refusal is also total: nothing is persisted, so a subsequent GetManagedResource shows no practiceRunConfiguration.outcomeAlarms for the resource.
  Emulator: the same call is ACCEPTED. It answers HTTP 201 with a complete body — arn, name, zonalAutoshiftStatus 'DISABLED', and practiceRunConfiguration.outcomeAlarms echoing [{'type': 'CLOUDWATCH', 'alarmIdentifier': <the 1024-character identifier>}] with blockedDates [] — and stores that configuration on the managed resource. The emulator's length validation itself is now correct (the 1025-character and 7-character cases in the same check are refused with AWS's wording and pass), so what is missing is the alarm-existence/validity judgement that AWS applies to an identifier once it clears the length bounds.
  Why:      a client that mistypes or stale-copies an alarm ARN is told its practice run configuration was created. The configuration is then live with an outcome alarm that can never be evaluated, so the practice-run safety mechanism the outcome alarm exists to provide silently does not exist, and the client's ValidationException handling path for a bad alarm is never exercised. The emulator also reaches a state unreachable on AWS — a managed resource carrying an outcome alarm with no corresponding alarm — which breaks any cleanup or reconciliation that assumes stored alarms resolve.
  Fix:      CreatePracticeRunConfiguration's input validation / handler: after the ControlCondition.alarmIdentifier length and type checks, validate the identifier as a CloudWatch alarm (it must name an alarm that exists for the account and region) and refuse with ValidationException 400 and the fixed message above; nothing may be persisted on the refusal. Note the related OPEN issue 20261217T012403Z-arc-zonal-shift-cloudwatch-3-net-new-causes.md, which carries the arc-zonal-shift__cloudwatch checks for an absent alarm and a non-CLOUDWATCH type — it does not carry this check's replay key, and this check reaches the same gap from the length-bound direction, but the two will likely be closed by the same validation path. The earlier length-message cause of this same check was filed and fixed as 20261217T012403Z-arc-zonal-shift-4-net-new-causes-listzonalshifts.md Cause 2; this is the next assertion in the check, not a regression of that fix.
  Traces:   arc-zonal-shift.practice-run-outcome-alarm-identifier-length-limit-rejected

Cause 2 of 2: the DNSName the emulator publishes for the ARC-managed network load balancer is an IP:port authority, not a DNS hostname.
Failing check id: arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns
  AWS:      recorded behavior only — the DNS name is not in the arc-zonal-shift model; it comes from the elbv2 load balancer the ARC check manages. CreateLoadBalancer(Scheme='internal', Type='network', two subnets) answers a LoadBalancers[0].DNSName that is a port-free, resolvable DNS hostname whose own labels are '<load-balancer-name>-<hex-id>' followed by '.elb.<region>.' and the endpoint's domain suffix (the suffix itself is environment-specific and is not graded; the name labels and the absence of a port are the requirement). Zonal names are derived under that name and resolve to the per-AZ node addresses, and an ACTIVE zonal shift withdraws the shifted zone's address from the answer.
  Emulator: CreateLoadBalancer publishes DNSName '127.0.0.1:41907' — an IP literal with a port appended, which is not a DNS name at all and has no name labels for the load balancer, so no zonal name can exist under it and the data-plane effect of a zonal shift cannot be expressed. The LoadBalancerArn in the same response has the correct form, so only the DNS-name projection diverges. This exact assertion was filed before and marked fixed as 20261217T012403Z-arc-zonal-shift-4-net-new-causes-listzonalshifts.md Cause 4; the current build still serves an IP:port there, so that fix did not land for this field. The open issue 20261222T093835Z-arc-zonal-shift-the-zonal-shift-dns-data.md is grounded in the same check but keyed to a later timeout failure point, and the suite marked the check neither filed nor owned.
  Why:      a client that does what every traffic client does — read the load balancer's DNSName and resolve it — has nothing resolvable, and the observable consequence of StartZonalShift (the shifted AZ's address leaving the answer) is absent, so a zonal shift is a table entry with no data-plane meaning. Anything that stores, prints or resolves the published name also receives a string that is not a hostname and fails to parse where AWS's value parses.
  Fix:      the elbv2 load balancer's DNS-name projection (the state/serializer that mints DNSName for a network load balancer) must mint a port-free hostname whose labels are '<name>-<hex>' under '.elb.<region>.<suffix>', and the ARC zonal-shift state must make that name's per-AZ answer track the resource's active shifts. The concrete host, port and addresses of any one run are environment values and are not the requirement.
  Traces:   arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns

## Evidence
Cause 1: check arc-zonal-shift.practice-run-outcome-alarm-identifier-length-limit-rejected (verdict: mismatch).
Expected (AWS): a refusal ('ValidationException', "Invalid alarm condition: 'Provide a valid Amazon Cloudwatch alarm ARN or other valid supported alarm'") for an outcomeAlarms[0].alarmIdentifier of exactly 1024 characters that names no alarm, with HTTP 400 and no configuration persisted.
Actual (emulator): "AssertionError: expected a refusal, but the call was accepted" — HTTPStatusCode 201 with body {'arn': 'arn:aws:elasticloadbalancing:<region>:<account>:loadbalancer/net/<name>/<16 hex>', 'name': '<name>', 'zonalAutoshiftStatus': 'DISABLED', 'practiceRunConfiguration': {'outcomeAlarms': [{'type': 'CLOUDWATCH', 'alarmIdentifier': '<1024-character arn:aws:cloudwatch:...:alarm:aaaa...>'}], 'blockedDates': []}}. The 1025-character and 7-character cases earlier in the same check are refused with AWS's exact length wording and pass, so only the alarm-validity gate is missing.

Cause 2: check arc-zonal-shift.zonal-shift-withdraws-the-shifted-zone-address-from-nlb-dns (verdict: mismatch).
Expected (AWS): LoadBalancers[0].DNSName matching '<lb-name>-<hex>.elb.<region>.<suffix>' (port-free hostname; suffix not graded).
Actual (emulator): "AssertionError: load balancer DNS name has an unexpected form: '127.0.0.1:41907'" — raised at the DNSName-form assertion immediately after CreateLoadBalancer, before any waiter, so nothing downstream in the scenario (zonal names, per-AZ A records, the shift's withdrawal) is reached.

## Steps to Reproduce
Cause 1:
1. ec2 DescribeAvailabilityZones, CreateVpc and CreateSubnet in two available zones; elbv2 CreateLoadBalancer(Name=<name>, Subnets=[both], Scheme='internal', Type='network'); ModifyLoadBalancerAttributes(zonal_shift.config.enabled='true') so ARC manages the resource.
2. cloudwatch PutMetricAlarm for a real alarm and read its AlarmArn (used only at the end of the check).
3. With botocore parameter validation disabled, call arc-zonal-shift CreatePracticeRunConfiguration(resourceIdentifier=<lb arn>, outcomeAlarms=[{'type':'CLOUDWATCH','alarmIdentifier': <a 1024-character string of the form 'arn:aws:cloudwatch:<region>:<account>:alarm:' + padding>}]).
   AWS refuses with HTTP 400 ValidationException "Invalid alarm condition: 'Provide a valid Amazon Cloudwatch alarm ARN or other valid supported alarm'"; the emulator answers HTTP 201 and stores the configuration.
4. GetManagedResource(resourceIdentifier=<lb arn>): on AWS practiceRunConfiguration.outcomeAlarms is absent/empty after the refusal; on the emulator the bogus alarm is stored.

Cause 2:
1. ec2 DescribeAvailabilityZones, CreateVpc(CidrBlock='10.77.0.0/16'), CreateSubnet in two of the zones.
2. elbv2 CreateLoadBalancer(Name=<name>, Subnets=[both], Scheme='internal', Type='network') and read LoadBalancers[0].DNSName.
   AWS: a port-free hostname '<name>-<hex>.elb.<region>.<suffix>'. Emulator: '127.0.0.1:<port>'.
3. Attempt to resolve that name (and '<az>.<name>' zonal names) from inside the VPC before and after StartZonalShift(awayFrom=<az id>, expiresIn='30m') — on AWS the shifted zone's address is withdrawn from the answer and restored by CancelZonalShift; on the emulator there is no resolvable name to query.
