Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-secondary-network-client-token-replay
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-secondary-network-client-token-replay ec2-secondary-network-delete-client-token-replay ec2-register-image-architecture-value-outside-enum-refused ec2-recycle-bin-list-images-max-results-over-one-thousand-refused ec2-instance-connect-endpoint-ip-address-type-values ec2-network-insights-analysis-client-token-idempotency ec2-network-insights-access-scope-analysis-client-token-replay ec2-vpc-encryption-blockers-max-results-range
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateSecondaryNetwork|2xx->2xx|$.CreateSecondaryNetworkResponse.secondaryNetwork.ipv4CidrBlockAssociationSet.item.associationId
Issue-Key: ec2|CreateSecondaryNetwork|2xx->2xx|$.CreateSecondaryNetworkResponse.secondaryNetwork.secondaryNetworkArn
Issue-Key: ec2|CreateSecondaryNetwork|2xx->2xx|$.CreateSecondaryNetworkResponse.secondaryNetwork.secondaryNetworkId
Issue-Key: ec2|DeleteSecondaryNetwork|2xx->2xx|$.DeleteSecondaryNetworkResponse.secondaryNetwork.ipv4CidrBlockAssociationSet.item.associationId
Issue-Key: ec2|DescribeSecondaryNetworks|2xx->2xx|$.DescribeSecondaryNetworksResponse.secondaryNetworkSet.item.ipv4CidrBlockAssociationSet.item.associationId
Issue-Key: ec2|DeleteSecondaryNetwork|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DeleteSecondaryNetwork|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|RegisterImage|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|RegisterImage|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ListImagesInRecycleBin|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ListImagesInRecycleBin|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateInstanceConnectEndpoint|2xx->2xx|$.CreateInstanceConnectEndpointResponse.instanceConnectEndpoint.createdAt
Issue-Key: ec2|CreateInstanceConnectEndpoint|2xx->2xx|$.CreateInstanceConnectEndpointResponse.instanceConnectEndpoint.dnsName
Issue-Key: ec2|CreateInstanceConnectEndpoint|2xx->2xx|$.CreateInstanceConnectEndpointResponse.instanceConnectEndpoint.fipsDnsName
Issue-Key: ec2|CreateInstanceConnectEndpoint|2xx->2xx|$.CreateInstanceConnectEndpointResponse.instanceConnectEndpoint.networkInterfaceIdSet
Issue-Key: ec2|CreateInstanceConnectEndpoint|2xx->2xx|$.CreateInstanceConnectEndpointResponse.instanceConnectEndpoint.stateMessage
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*]
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].component.arn
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].component.id
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].component.name
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].inboundHeader
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].outboundHeader
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].securityGroupRule
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].subnet
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].subnet.arn
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].subnet.name
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].vpc
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].vpc.arn
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.forwardPathComponentSet.item[*].vpc.name
Issue-Key: ec2|DescribeNetworkInsightsAnalyses|2xx->2xx|$.DescribeNetworkInsightsAnalysesResponse.networkInsightsAnalysisSet.item.returnPathComponentSet
Issue-Key: ec2|DescribeNetworkInsightsAccessScopeAnalyses|2xx->2xx|$.DescribeNetworkInsightsAccessScopeAnalysesResponse.networkInsightsAccessScopeAnalysisSet.item.statusMessage
Issue-Key: ec2|DescribeNetworkInsightsAccessScopeAnalyses|2xx->2xx|$.DescribeNetworkInsightsAccessScopeAnalysesResponse.networkInsightsAccessScopeAnalysisSet.item.tagSet
Issue-Key: ec2|GetVpcResourcesBlockingEncryptionEnforcement|2xx->2xx|$.GetVpcResourcesBlockingEncryptionEnforcementResponse.nextToken
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 mints wrong resource-id prefixes and reports malformed where AWS reports not-found

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSecondaryNetwork

## Description
10 causes. Resource ids are minted in a shape AWS does not use, a not-found id is reported as malformed, and several responses omit members AWS always sends. The concrete id digits are environment-specific; the PREFIX and the id grammar are the requirement, as is which error class an unknown id falls into.

Cause 1 of 10: CreateSecondaryNetwork id prefixes.
  AWS: secondary networks are 'sn-<17 hex>' (the recorded DeleteSecondaryNetwork refusal names 'sn-0b7a1fc011530dbd5'), and the ARN and CIDR-association id follow that grammar.
  Emulator: 'secnet-<...>' ids, 'secnet-cidr-assoc-<...>' association ids and an ARN built from them.
  Why: a client that validates or re-parses the id (or hands it to another service) rejects it.
  Fix: the id minting for secondary networks.
  Traces: ec2-secondary-network-client-token-replay#task#1

Cause 2 of 10: DeleteSecondaryNetwork echoes the same wrong association id.
  AWS: an association id in AWS's grammar.  Emulator: 'secnet-cidr-assoc-<...>'.
  Fix: as cause 1.
  Traces: ec2-secondary-network-delete-client-token-replay#task#3

Cause 3 of 10: DescribeSecondaryNetworks echoes the same wrong association id.
  Fix: as cause 1.
  Traces: ec2-secondary-network-delete-client-token-replay#task#5

Cause 4 of 10: DeleteSecondaryNetwork on an unknown id.
  AWS: 400 InvalidSecondaryNetworkId.NotFound, "The secondary-network ID '<id>' does not exist".
  Emulator: 400 InvalidSecondaryNetworkId.Malformed, "The secondary-network ID '<id>' is malformed" — a well-formed id it does not hold is called malformed.
  Why: a client distinguishing 'deleted' from 'invalid input' takes the wrong branch.
  Fix: the id lookup/validation order in DeleteSecondaryNetwork.
  Traces: ec2-secondary-network-delete-client-token-replay#task#7

Cause 5 of 10: RegisterImage with an unknown snapshot.
  AWS: 400 InvalidSnapshot.NotFound, "The snapshot '<id>' does not exist."
  Emulator: 400 InvalidSnapshotID.NotFound, "The snapshot ID '<id>' does not exist" (no trailing period).
  Fix: the snapshot-not-found error in RegisterImage.
  Traces: ec2-register-image-architecture-value-outside-enum-refused#task#1

Cause 6 of 10: ListImagesInRecycleBin with both MaxResults and ImageIds.
  AWS: 400 InvalidRequest, 'Invalid parameter combination: You can\'t include both "max-results" and "image-ids" in the same call. Remove either "max-results" or "image-ids", and try again.'
  Emulator: 400 InvalidAMIID.Malformed, "The image ID '<id>' is malformed" — it validates the id instead of refusing the combination.
  Fix: the parameter-combination check in ListImagesInRecycleBin, ahead of id parsing.
  Traces: ec2-recycle-bin-list-images-max-results-over-one-thousand-refused#task#1

Cause 7 of 10: CreateInstanceConnectEndpoint response members and hostnames.
  AWS: instanceConnectEndpoint carries networkInterfaceIdSet and stateMessage (empty on create) and does not publish dnsName/fipsDnsName at this point.
  Emulator: both members absent, and it announces dnsName/fipsDnsName under ec2-instance-connect-endpoint.<region>.amazonaws.com — a host it is not reached on.
  Why: a client resolving the announced name reaches AWS, not the emulator.
  Fix: CreateInstanceConnectEndpoint serializer and its endpoint-hostname construction.
  Traces: ec2-instance-connect-endpoint-ip-address-type-values#task#8

Cause 8 of 10: DescribeNetworkInsightsAnalyses path components.
  AWS: each forwardPathComponentSet item carries component.arn/.name, subnet.arn/.name, vpc.arn/.name, the inbound/outbound headers and the security-group rule, and a returnPathComponentSet is present.
  Emulator: the arns and names are absent, component ids name the wrong resources (a route table where the recording has a security group) and the return path is missing.
  Why: reachability output cannot be interpreted.
  Fix: the analysis-result builder.
  Traces: ec2-network-insights-analysis-client-token-idempotency#task#8

Cause 9 of 10: DescribeNetworkInsightsAccessScopeAnalyses omits statusMessage and tags.
  AWS: statusMessage 'The analysis succeeded.' (fixed text) and the tagSet the scope was created with.
  Emulator: statusMessage absent and tagSet empty.
  Fix: the access-scope analysis record.
  Traces: ec2-network-insights-access-scope-analysis-client-token-replay#task#5

Cause 10 of 10: GetVpcResourcesBlockingEncryptionEnforcement omits nextToken.
  AWS: a nextToken is returned when the page is capped.
  Emulator: the member is absent, so the client cannot page.
  Fix: that operation's pagination.
  Traces: ec2-vpc-encryption-blockers-max-results-range#task#6

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 10 mismatch clusters). Representative: fixture ec2-secondary-network-client-token-replay step task#1 — secondaryNetworkId/secondaryNetworkArn/ipv4CidrBlockAssociationSet.item.associationId all fail the shape assertion, coming back as 'secnet-0000000000000008f', 'arn:...:secondary-network/secnet-...' and 'secnet-cidr-assoc-...'; the same fixture family's not-found recording names 'sn-0b7a1fc011530dbd5'. Also: InvalidSecondaryNetworkId.Malformed vs .NotFound, InvalidSnapshotID.NotFound vs InvalidSnapshot.NotFound, InvalidAMIID.Malformed vs InvalidRequest, dnsName announced under amazonaws.com.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. CreateSecondaryNetwork and read the minted ids; DeleteSecondaryNetwork with an unknown sn- id; RegisterImage with an unknown snapshot id; ListImagesInRecycleBin with both MaxResults and ImageIds; CreateInstanceConnectEndpoint and read dnsName.
