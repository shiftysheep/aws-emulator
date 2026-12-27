Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-describe-networking-flex-cost-allocation-policies-max-results-range
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-describe-networking-flex-cost-allocation-policies-max-results-range ec2-describe-route-server-endpoints-max-results-range ec2-describe-secondary-interfaces-max-results-bounds ec2-describe-secondary-networks-max-results-range ec2-describe-service-link-virtual-interfaces-max-results-range ec2-describe-vpc-bpa-exclusions-max-results-range ec2-dhcp-options-describe-max-results-range-five-to-one-thousand ec2-get-security-groups-for-vpc-max-results-bounds ec2-image-references-max-results-lower-bound ec2-instance-image-metadata-max-results-bounds
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeNetworkingFlexCostAllocationPolicies|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeRouteServerEndpoints|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeRouteServerEndpoints|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeSecondaryInterfaces|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeSecondaryNetworks|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeServiceLinkVirtualInterfaces|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeServiceLinkVirtualInterfaces|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeVpcBlockPublicAccessExclusions|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeVpcBlockPublicAccessExclusions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeDhcpOptions|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeDhcpOptions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetSecurityGroupsForVpc|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeImageReferences|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeImageReferences|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeInstanceImageMetadata|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeInstanceImageMetadata|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2 pagination refusals carry a canned InvalidMaxResults body instead of each operation's code and wording

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNetworkingFlexCostAllocationPolicies

## Description
10 causes, one fault: every out-of-bounds MaxResults is refused with one canned body -- Error.Code 'InvalidMaxResults' and Error.Message 'Value ( <n> ) for parameter maxResults is invalid. Expecting a value smaller than or equal to <max>.' (or '... greater than or equal to <min>.'). On all ten operations below AWS answers Error.Code 'InvalidParameterValue', and each operation words the sentence its own way. Even where the shapes nearly match, the emulator's wording is wrong in two fixed-text respects: it writes 'smaller than or equal to' where AWS writes 'less than or equal to', and it lower-cases the parameter name where AWS prints 'MaxResults'.

Smithy: the bounds are modelled (DescribeDhcpOptions.MaxResults -> DescribeDhcpOptionsMaxResults @range min 5 max 1000; DescribeInstanceTypeOfferings.MaxResults -> DITOMaxResults @range min 5 max 1000), and the operations declare errors: [] -- so the code and wording are recorded behavior only, read from each fixture's recorded response. In the templates below the fixed text is the sentence frame; the variables are the value as sent, the parameter name as that operation spells it, and the bound.

Cause 1 of 10: DescribeNetworkingFlexCostAllocationPolicies -- AWS 'InvalidParameterValue', emulator 'InvalidMaxResults'. Traces: ec2-describe-networking-flex-cost-allocation-policies-max-results-range#task#3.
Cause 2 of 10: DescribeRouteServerEndpoints -- AWS 'InvalidParameterValue' + 'MaxResults may not be more than 1000.' (fixed text apart from the bound); emulator 'InvalidMaxResults' + the canned sentence. Traces: ec2-describe-route-server-endpoints-max-results-range#task#4.
Cause 3 of 10: DescribeSecondaryInterfaces -- AWS 'InvalidParameterValue' + 'Value ( 1001 ) for parameter maxResults is invalid. Expecting a value less than or equal to 1000.'; emulator 'InvalidMaxResults' + the same sentence with 'smaller than or equal to'. Traces: ec2-describe-secondary-interfaces-max-results-bounds#task#1.
Cause 4 of 10: DescribeSecondaryNetworks -- same divergence as cause 3. Traces: ec2-describe-secondary-networks-max-results-range#task#3.
Cause 5 of 10: DescribeServiceLinkVirtualInterfaces -- AWS 'InvalidParameterValue' + 'Value (1001) for parameter MaxResults is invalid.' (no spaces inside the parentheses, PascalCase parameter name, no bound clause). Traces: ec2-describe-service-link-virtual-interfaces-max-results-range#task#4.
Cause 6 of 10: DescribeVpcBlockPublicAccessExclusions -- AWS 'InvalidParameterValue' + 'Value (4) for parameter MaxResults is invalid. Value must be between [5, 1000].' (AWS prints the whole legal interval). Traces: ec2-describe-vpc-bpa-exclusions-max-results-range#task#4.
Cause 7 of 10: DescribeDhcpOptions -- AWS 'InvalidParameterValue' + 'Value ( 4 ) for parameter MaxResults is invalid. Expecting a value greater than or equal to 5.'; the emulator differs only in lower-casing 'maxResults', plus the wrong code. Traces: ec2-dhcp-options-describe-max-results-range-five-to-one-thousand#task#3.
Cause 8 of 10: GetSecurityGroupsForVpc -- AWS 'InvalidParameterValue'; emulator 'InvalidMaxResults' (+ 'smaller than' wording on the sibling step). Traces: ec2-get-security-groups-for-vpc-max-results-bounds#task#3.
Cause 9 of 10: DescribeImageReferences -- AWS 'InvalidParameterValue' + "The specified maxResults value isn't valid. The value must be 5 or greater." (a wholly different sentence). Traces: ec2-image-references-max-results-lower-bound#task#8.
Cause 10 of 10: DescribeInstanceImageMetadata -- AWS 'InvalidParameterValue' + 'The maximum number of results per page must be in the range [1:1,000].' (again a wholly different sentence, with a thousands separator). Traces: ec2-instance-image-metadata-max-results-bounds#task#2.

Why: a paginating client that walks a Describe loop sees an error class EC2 never returns for a page-size problem, so code that distinguishes 'bad page size, clamp and retry' from 'InvalidMaxResults' (which EC2 does use, but on other operations -- see the companion issue) takes the wrong branch. The wording divergences ('smaller than' vs 'less than', maxResults vs MaxResults) are fixed text of the AWS message, not per-run values.

Fix: the ec2 crate's pagination-input validation -- it must not render one shared refusal for all operations. Each Describe/Get handler's page-size check has to supply its own code and message template.

Related open issues 20261209T142827Z-ec2-describe-pagination-inputs-diverge-on-maxresults-ceilings.md and 20261103T071133Z-ec2-pagination-and-filter-validation-refusals-use-emulator.md own this fault for DescribeLaunchTemplates, DescribeAddressesAttribute, DescribeNatGateways, DescribeRouteTables, DescribeSecurityGroupRules and GetIpamPoolAllocations; the replay reports no owner for any of the ten causes above.

## Evidence
Representative (ec2-describe-networking-flex-cost-allocation-policies-max-results-range#task#3): expected $.Response.Errors.Error.Code 'InvalidParameterValue', actual 'InvalidMaxResults' (status 400 both sides). Message divergences per cause are quoted in the description, e.g. DescribeSecondaryInterfaces expected 'Value ( 1001 ) for parameter maxResults is invalid. Expecting a value less than or equal to 1000.' vs actual '... Expecting a value smaller than or equal to 1000.'; DescribeInstanceImageMetadata expected 'The maximum number of results per page must be in the range [1:1,000].' vs the same canned actual sentence.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Fixture ec2-describe-networking-flex-cost-allocation-policies-max-results-range, step task#3: call the Describe with MaxResults outside its modelled range.
3. Read $.Response.Errors.Error.Code / .Message from the 400 body.
4. Repeat for each fixture#step in trace_ids, which cover both the upper and lower bound of nine further operations.
