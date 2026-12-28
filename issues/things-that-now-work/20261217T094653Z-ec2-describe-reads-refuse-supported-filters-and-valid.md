Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-describe-addresses-domain-filter
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-describe-addresses-domain-filter ec2-describe-vpcs-cidr-block-filter ec2-describe-tgw-route-tables-unused-tag-filters-empty ec2-declarative-policies-reports-max-results-range ec2-describe-application-status-max-results-bound ec2-image-findings-page-size-bounds ec2-application-status-check-associations-max-results-range ec2-application-status-check-ip-scope-off-enum-refused ec2-create-fleet-launch-template-name-pattern
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeAddresses|2xx->4xx|$
Issue-Key: ec2|DescribeAddresses|2xx->4xx|$.DescribeAddressesResponse
Issue-Key: ec2|DescribeAddresses|2xx->4xx|status
Issue-Key: ec2|DescribeVpcs|2xx->4xx|$.DescribeVpcsResponse
Issue-Key: ec2|DescribeVpcs|2xx->4xx|status
Issue-Key: ec2|DescribeTransitGatewayRouteTables|2xx->4xx|$.DescribeTransitGatewayRouteTablesResponse
Issue-Key: ec2|DescribeTransitGatewayRouteTables|2xx->4xx|status
Issue-Key: ec2|DescribeDeclarativePoliciesReports|2xx->4xx|$.DescribeDeclarativePoliciesReportsResponse
Issue-Key: ec2|DescribeDeclarativePoliciesReports|2xx->4xx|status
Issue-Key: ec2|DescribeApplicationStatus|2xx->4xx|$.DescribeApplicationStatusResponse
Issue-Key: ec2|DescribeApplicationStatus|2xx->4xx|status
Issue-Key: ec2|GetImageFindings|2xx->4xx|$.GetImageFindingsResponse
Issue-Key: ec2|GetImageFindings|2xx->4xx|status
Issue-Key: ec2|DescribeApplicationStatusCheckAssociations|2xx->4xx|$.DescribeApplicationStatusCheckAssociationsResponse
Issue-Key: ec2|DescribeApplicationStatusCheckAssociations|2xx->4xx|status
Issue-Key: ec2|DescribeApplicationStatusChecks|2xx->4xx|$.DescribeApplicationStatusChecksResponse
Issue-Key: ec2|DescribeApplicationStatusChecks|2xx->4xx|status
Issue-Key: ec2|DescribeFleets|2xx->4xx|$.DescribeFleetsResponse
Issue-Key: ec2|DescribeFleets|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 Describe reads refuse supported filters and valid follow-up calls with 400

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAddresses

## Description
10 causes. Describe operations refuse, with 400 and no response element, calls that AWS answers 200 — either because a documented filter name is rejected as unknown, or because a read that follows an earlier refused step is itself refused. The requirement is the 200 and the presence of the response's collection element (empty or populated); the ids inside it are environment-specific.

Cause 1 of 10: DescribeAddresses with Filter.Name='domain'.
  AWS: 200; 'domain' is a documented DescribeAddresses filter.
  Emulator: 400 InvalidParameterValue, "The filter 'domain' is invalid".
  Why: a client filtering addresses by domain (vpc/standard) cannot list its addresses at all.
  Fix: the DescribeAddresses filter table.
  Traces: ec2-describe-addresses-domain-filter#task#2

Cause 2 of 10: DescribeAddresses, the follow-up read in the same fixture.
  AWS: 200 with addressesSet present and empty.  Emulator: 400.
  Fix: same filter table.
  Traces: ec2-describe-addresses-domain-filter#task#3

Cause 3 of 10: DescribeVpcs with the cidr-block filter.
  AWS: 200 with the matching vpcSet item.  Emulator: 400, no DescribeVpcsResponse.
  Fix: the DescribeVpcs filter table.
  Traces: ec2-describe-vpcs-cidr-block-filter#task#3

Cause 4 of 10: DescribeTransitGatewayRouteTables with tag filters that match nothing.
  AWS: 200 with transitGatewayRouteTables present and empty.  Emulator: 400.
  Why: an unused tag filter must yield an empty list, not an error.
  Fix: the DescribeTransitGatewayRouteTables filter table.
  Traces: ec2-describe-tgw-route-tables-unused-tag-filters-empty#task#1

Cause 5 of 10: DescribeDeclarativePoliciesReports after a refused page-size probe.
  AWS: 200 with just requestId.  Emulator: 400.
  Fix: DescribeDeclarativePoliciesReports handler.
  Traces: ec2-declarative-policies-reports-max-results-range#task#4

Cause 6 of 10: DescribeApplicationStatus.
  AWS: 200 with applicationStatusesResponseType.instanceSet present and empty.  Emulator: 400.
  Fix: DescribeApplicationStatus handler.
  Traces: ec2-describe-application-status-max-results-bound#task#1

Cause 7 of 10: GetImageFindings.
  AWS: 200 with imageFindingSet present and empty.  Emulator: 400.
  Fix: GetImageFindings handler.
  Traces: ec2-image-findings-page-size-bounds#task#9

Cause 8 of 10: DescribeApplicationStatusCheckAssociations.
  AWS: 200 with associationSet present and empty.  Emulator: 400.
  Fix: DescribeApplicationStatusCheckAssociations handler.
  Traces: ec2-application-status-check-associations-max-results-range#task#1

Cause 9 of 10: DescribeApplicationStatusChecks.
  AWS: 200 with applicationStatusCheckSet present and empty.  Emulator: 400.
  Fix: DescribeApplicationStatusChecks handler.
  Traces: ec2-application-status-check-ip-scope-off-enum-refused#task#3

Cause 10 of 10: DescribeFleets after a refused CreateFleet.
  AWS: 200 with fleetSet present and empty.  Emulator: 400.
  Why: the refusal of the create leaks into the read, so a client cannot confirm that nothing was created.
  Fix: DescribeFleets handler.
  Traces: ec2-create-fleet-launch-template-name-pattern#task#4

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 10 mismatch clusters). Representative: fixture ec2-describe-addresses-domain-filter step task#2 — expected 200 with $.DescribeAddressesResponse.addressesSet populated; actual 400 with Code 'InvalidParameterValue' and Message "The filter 'domain' is invalid" (the step's poll also exhausted 20 attempts on the same 400). Nine further clusters show expected 200 / actual 400 with the response element missing.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. Call DescribeAddresses with Filter.1.Name=domain (and the other nine reads as their steps do) and observe the 400 where the recording has 200.
