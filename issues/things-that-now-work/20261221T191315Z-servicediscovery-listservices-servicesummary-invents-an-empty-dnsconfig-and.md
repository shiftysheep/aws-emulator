Issue-Source: trace-sweep-divergence
Issue-Trace: servicediscovery-http-service-summary-without-dns-config
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicediscovery-http-service-summary-without-dns-config
Issue-Shape-Id: com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Key: servicediscovery|ListServices|2xx->2xx|$.Services[Arn="arn:aws:servicediscovery:us-west-2:000000000000:service/srv-yq12084bbsx4aqko"].CreateDate
Issue-Key: servicediscovery|ListServices|2xx->2xx|$.Services[Arn="arn:aws:servicediscovery:us-west-2:000000000000:service/srv-yq12084bbsx4aqko"].DnsConfig.DnsRecords
Issue-Key: servicediscovery|ListServices|2xx->2xx|$.Services[Arn="arn:aws:servicediscovery:us-west-2:000000000000:service/srv-yq12084bbsx4aqko"].InstanceCount
Issue-Finder-Service: com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Trace-Services: com.amazonaws.servicediscovery#Route53AutoNaming_v20170314
Issue-Commit: 8a36f247744e85a16e325ba920d064f53ba4fff4

# servicediscovery ListServices ServiceSummary invents an empty DnsConfig and a zero InstanceCount and reports a sub-millisecond CreateDate

> _Note: this issue was identified against the code base at commit `8a36f247744e85a16e325ba920d064f53ba4fff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListServices

## Description
Replaying the wire corpus against the emulator produced one net-new divergence cluster on servicediscovery (Cloud Map) ListServices: a 200 response whose ServiceSummary entries carry members AWS does not carry for an HTTP-namespace service with no registered instances, and a timestamp in a precision AWS does not use. There is exactly ONE cause in this issue.

Cause 1 of 1: ListServices renders every ServiceSummary from the same substituting Service view, so an HTTP-namespace service with no DNS configuration and no instances is listed with a synthetic DnsConfig whose DnsRecords is empty, an InstanceCount of 0, and a CreateDate carrying sub-millisecond digits (fixture servicediscovery-http-service-summary-without-dns-config, step task#4).

AWS: Smithy model com.amazonaws.servicediscovery#ServiceSummary carries DnsConfig (target DnsConfig, "Information about the Route 53 DNS records that you want Cloud Map to create when you register an instance"), InstanceCount (target ResourceCount, "The number of instances that are currently associated with the service") and CreateDate (target Timestamp). Neither DnsConfig nor InstanceCount is @required and neither carries a @default, so either may be absent. DnsConfig$DnsRecords IS @required ("An array that contains one DnsRecord object for each Route 53 DNS record ..."), so a DnsConfig value with an empty DnsRecords list is not a value AWS can emit; and CreateService documents that "when you create a service using a namespace that has a type of HTTP, you can't include a DnsConfig element", i.e. an HTTP service HAS no DNS configuration at all. The recorded ListServices response for a service created in an HTTP namespace with no instances carries NEITHER DnsConfig NOR InstanceCount (recorded behavior only for the absence rule; the model simply permits absence). For the timestamp, Smithy model Service$CreateDate — the member ServiceSummary$CreateDate mirrors — is documented "in Unix format and Coordinated Universal Time (UTC). The value of CreateDate is accurate to milliseconds. For example, the value 1516925490.087 represents Friday, January 26, 2018 12:11:30.087 AM", so Cloud Map serialises epoch seconds with AT MOST three fractional digits.

Emulator: the ListServices 200 body carries, for the listed HTTP-namespace service, $.Services[*].DnsConfig.DnsRecords as an empty list where AWS carries no DnsConfig member at all (replay verdict: extra, expected None, got []), $.Services[*].InstanceCount: 0 where AWS sends no InstanceCount member (replay verdict: unexpected_present, expected None, got 0), and $.Services[*].CreateDate as an epoch-seconds number with seven fractional digits where a millisecond-accurate value is required (replay verdict: value_mismatch against the shaped expectation). The particular instant, the service id and the ARN in the recorded step are per-run values and are NOT the requirement; the extra members and the extra fractional digits are.

Why: a client that enumerates services and filters on the PRESENCE of DnsConfig to decide which services are DNS-discoverable (the documented HTTP vs DNS_HTTP distinction) gets every HTTP-only service back as DNS-configured, and with a DnsConfig that is structurally impossible because its @required DnsRecords list is empty — a strict deserialiser rejects it. A client that distinguishes "no instance count reported" from "zero instances" is given a count the real service never sent. And a client that formats or round-trips Cloud Map timestamps on the documented millisecond contract sees a value AWS would never emit, so golden-response comparisons of a listing never match.

Fix: the ServiceSummary view this operation's serializer feeds from in this crate's state/view layer, which must stop inheriting the substituted DnsConfig and the always-present InstanceCount from the Service view (propagate the stored optional DnsConfig as ABSENT when the service registers no records, and leave InstanceCount unset rather than always rendering the derived count), and must truncate the stored instant to millisecond resolution before it becomes the wire timestamp.

Relationship to open issues: the open issue 20261220T231945Z-servicediscovery-3-net-new-causes-http-namespace-service.md describes the same family of defects and its prose mentions ListServices, but its recorded replay keys name a DIFFERENT per-run service ARN (srv-urx7y63stdt40u3q), so this replay reports the present ListServices cluster as unowned (owned_by empty) and it is filed here so a fixer re-replays fixture servicediscovery-http-service-summary-without-dns-config#task#4 explicitly. The other open servicediscovery issue "GetService omits Service.ResourceOwner and Service.CreatedByAccount" concerns MISSING members on GetService and does not cover this. The GetOperation ErrorMessage divergence in this same replay is owned by 20261127T164245Z-servicediscovery-createprivatednsnamespace-absent-vpc-failure-reports-route-53.md and is deliberately not filed here.

Traces: servicediscovery-http-service-summary-without-dns-config#task#4 (ListServices).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: 212 steps, 208 passed, 4 mismatched, score 98.1%, emulator_up true, bootstrap_signal false.

Divergence cluster (verdict mismatch, owned_by empty, stub_path empty):
  fixture servicediscovery-http-service-summary-without-dns-config, step task#4, operation ListServices, service servicediscovery, expected status 200 / actual status 200:
    $.Services[Arn="arn:aws:servicediscovery:<region>:<account>:service/<service-id>"].CreateDate: value_mismatch (expected '<shaped-not-asserted>', got an epoch-seconds number with 7 fractional digits)
    $.Services[Arn="arn:aws:servicediscovery:<region>:<account>:service/<service-id>"].DnsConfig.DnsRecords: extra (expected None, got [])
    $.Services[Arn="arn:aws:servicediscovery:<region>:<account>:service/<service-id>"].InstanceCount: unexpected_present (expected None, got 0)
  (the ARN's region, account and service id, and the particular instant, are per-run values and not part of the requirement)

Expected per the Smithy model and the recording: no DnsConfig member for a service created in an HTTP namespace (DnsConfig$DnsRecords is @required, so an empty-list DnsConfig is not an emittable value), no InstanceCount member for a service with no registered instances, and a CreateDate accurate to milliseconds (<=3 fractional digits) per Service$CreateDate's documented "accurate to milliseconds ... 1516925490.087".

Source evidence in the checkout:
  services/service-com-amazonaws-servicediscovery-route53autonaming-v20170314/src/state.rs:1614-1632 - service_summary_view builds the summary from service_view and copies dns_config / instance_count / create_date straight through, so the listing inherits every substitution.
  services/service-com-amazonaws-servicediscovery-route53autonaming-v20170314/src/state.rs:1592,1600 - service_view sets instance_count: Some(record.instance_count()) and dns_config: Some(record.dns_config.clone().unwrap_or_default()), so a stored dns_config of None is rendered as a default-constructed DnsConfig with an empty DnsRecords list and the count is always present.
  services/service-com-amazonaws-servicediscovery-route53autonaming-v20170314/src/state.rs:1472-1477 - timestamp(at) returns DateTime::from_secs_f64(since_epoch.as_secs_f64()), the full f64 seconds with no millisecond truncation; every *_view feeds it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. CreateHttpNamespace, then poll GetOperation until the operation reports SUCCESS.
3. CreateService with only Name and NamespaceId (no DnsConfig) in that HTTP namespace, and register no instances.
4. Call ListServices (fixture servicediscovery-http-service-summary-without-dns-config, step task#4) and inspect the 200 body's ServiceSummary for that service: DnsConfig is present with DnsRecords: [] and InstanceCount is 0, where AWS omits both members, and CreateDate carries seven fractional digits instead of the documented millisecond accuracy (<=3).
