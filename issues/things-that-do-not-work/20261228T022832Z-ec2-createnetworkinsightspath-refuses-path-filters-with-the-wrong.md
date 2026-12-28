Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-network-insights-path-destination-filter-source-port-bound
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-network-insights-path-destination-filter-source-port-bound ec2-network-insights-path-destination-filter-to-port-range ec2-network-insights-path-destination-port-bound ec2-network-insights-path-filter-at-source-conflicts ec2-network-insights-path-filter-destination-address-length ec2-network-insights-path-filter-destination-from-port-bounds ec2-network-insights-path-source-port-range-upper-bound ec2-network-insights-path-destination-ip-grammar
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateNetworkInsightsPath|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateNetworkInsightsPath|4xx->4xx|$.Response.Errors.Error.Code
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 4ad7a969d9285f934df58be0d4fb1ba64567b4ab

# EC2 CreateNetworkInsightsPath refuses path filters with the wrong error code and an emulator-worded message

> _Note: this issue was identified against the code base at commit `4ad7a969d9285f934df58be0d4fb1ba64567b4ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkInsightsPath

## Description
CreateNetworkInsightsPath refusals of its path-filter parameters diverge from AWS: the emulator words the port-range refusal around the single offending sub-member instead of the whole port-range structure, and it validates the legacy DestinationIp grammar before it checks that a destination was supplied at all, so the wrong error code is returned. Two net-new divergence clusters on ec2 CreateNetworkInsightsPath are bundled here; a fixer must close BOTH.

Cause 1 of 2 (fixture ec2-network-insights-path-destination-filter-source-port-bound, step task#7) - a path filter port range whose port is outside the modelled bound.
  AWS: Smithy com.amazonaws.ec2#CreateNetworkInsightsPath input members FilterAtSource/FilterAtDestination target PathRequestFilter, whose SourcePortRange/DestinationPortRange target RequestFilterPortRange with Port @range min 0 max 65535. The recorded refusal is HTTP 400, Code 'InvalidParameterValue', message '<member path> (FilterPortRange(fromPort=<from>, toPort=<to>)) is not valid'. The fixed text is the parenthesised 'FilterPortRange(fromPort=, toPort=)' rendering and the trailing ' is not valid'; the variable parts are the fully-qualified member path of the offending filter port range (e.g. FilterAtDestination.SourcePortRange, FilterAtSource.DestinationPortRange) and the fromPort/toPort values taken verbatim from the request - AWS echoes the WHOLE range structure, including the in-range endpoint, not just the offending endpoint.
  Emulator: HTTP 400 and Code 'InvalidParameterValue' are right, but the message names only the offending leaf member and its value - '<member path>.ToPort (<value>) is not valid' (for the representative step, 'FilterAtDestination.SourcePortRange.ToPort (65536) is not valid' against the expected 'FilterAtDestination.SourcePortRange (FilterPortRange(fromPort=1024, toPort=65536)) is not valid').
  Why: a client that parses or logs the refusal loses the range AWS reports and sees a member path (`...SourcePortRange.ToPort`) that does not exist in the request it sent; message-matching clients and fixtures recorded against AWS do not match.
  Fix: the CreateNetworkInsightsPath input validation for the PathRequestFilter port ranges - the refusal must be raised at the port-range member with the whole FilterPortRange rendered, not per endpoint.
  Traces: ec2-network-insights-path-destination-filter-source-port-bound#task#7 (cluster of 10 steps, spanning both filters and both from/to endpoints: ec2-network-insights-path-destination-filter-to-port-range#task#7, ec2-network-insights-path-destination-port-bound#task#6/#task#7, ec2-network-insights-path-filter-at-source-conflicts#task#5/#task#6, ec2-network-insights-path-filter-destination-address-length#task#6, ec2-network-insights-path-filter-destination-from-port-bounds#task#7/#task#8, ec2-network-insights-path-source-port-range-upper-bound#task#4).

Cause 2 of 2 (fixture ec2-network-insights-path-destination-ip-grammar, step task#6) - a request that supplies neither Destination nor FilterAtSource.DestinationAddress, carrying a malformed legacy DestinationIp.
  AWS: Destination is optional in the Smithy model (CreateNetworkInsightsPath.Destination targets NetworkInsightsResourceId, not @required) and DestinationIp is the legacy IpAddress member (@length max 15, @pattern '^([0-9]{1,3}.){3}[0-9]{1,3}$'), so the destination requirement is enforced at the service: the recorded refusal is HTTP 400, Code 'MissingParameter', message 'The request must include either the Destination parameter or the FilterAtSource.DestinationAddress parameter. Add the required parameter and retry the request.' - entirely fixed text, with the two member names as named by AWS. The presence check is answered BEFORE any grammar check on DestinationIp.
  Emulator: HTTP 400 with Code 'InvalidParameterValue' and message 'DestinationIp (<value>) is not valid' - it validates the legacy address grammar first and never reports the missing destination.
  Why: a client is told the address it sent is malformed when the actual requirement is that a destination resource or filter destination address is missing; it retries with a corrected DestinationIp and is refused again, and error-code branching on MissingParameter never fires.
  Fix: the CreateNetworkInsightsPath handler's validation ordering - check that Destination or FilterAtSource.DestinationAddress is present (MissingParameter) before validating DestinationIp/SourceIp grammar.
  Traces: ec2-network-insights-path-destination-ip-grammar#task#6.

## Evidence
Cause 1 - ec2-network-insights-path-destination-filter-source-port-bound#task#7: status 400 expected and 400 returned; $.Response.Errors.Error.Message value_mismatch: expected 'FilterAtDestination.SourcePortRange (FilterPortRange(fromPort=1024, toPort=65536)) is not valid', got 'FilterAtDestination.SourcePortRange.ToPort (65536) is not valid'. Cluster affected_count=10 (see Traces in the description).

Cause 2 - ec2-network-insights-path-destination-ip-grammar#task#6: status 400 expected and 400 returned; $.Response.Errors.Error.Code value_mismatch: expected 'MissingParameter', got 'InvalidParameterValue'; $.Response.Errors.Error.Message value_mismatch: expected 'The request must include either the Destination parameter or the FilterAtSource.DestinationAddress parameter. Add the required parameter and retry the request.', got 'DestinationIp (10.20.30.a4) is not valid'. Cluster affected_count=1.

Replayed against the emulator built from this checkout (emulator_up=true, /__admin/health 200); both clusters are reported with empty stub_path and empty owned_by, i.e. no open issue carries their replay keys.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay ec2-network-insights-path-destination-filter-source-port-bound step task#7 - CreateNetworkInsightsPath with FilterAtDestination.SourcePortRange fromPort inside and toPort above the 0-65535 bound. Compare $.Response.Errors.Error.Message: the emulator names '<path>.ToPort (<value>)' instead of rendering the whole 'FilterPortRange(fromPort=..., toPort=...)'.
3. Cause 2: replay ec2-network-insights-path-destination-ip-grammar step task#6 - CreateNetworkInsightsPath with a malformed DestinationIp and no Destination / FilterAtSource.DestinationAddress. Compare $.Response.Errors.Error.Code and .Message: the emulator answers 'InvalidParameterValue' / 'DestinationIp (...) is not valid' instead of 'MissingParameter' and the fixed missing-destination sentence.
