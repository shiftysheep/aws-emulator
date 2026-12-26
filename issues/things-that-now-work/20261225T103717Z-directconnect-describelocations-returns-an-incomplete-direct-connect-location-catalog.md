Issue-Source: trace-sweep-divergence
Issue-Trace: directconnect-catalog-describe-locations
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: directconnect-catalog-describe-locations
Issue-Shape-Id: com.amazonaws.directconnect#OvertureService
Issue-Key: directconnect|DescribeLocations|2xx->2xx|$.locations[*]
Issue-Finder-Service: com.amazonaws.directconnect#OvertureService
Issue-Trace-Services: com.amazonaws.directconnect#OvertureService
Issue-Commit: 4bdbd4c518e13fc3a9b3e41479d93c783931c7f1

# DescribeLocations returns an incomplete Direct Connect location catalog

> _Note: this issue was identified against the code base at commit `4bdbd4c518e13fc3a9b3e41479d93c783931c7f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLocations

## Description
Cause 1 of 1: DescribeLocations serves a location catalog whose membership does not match the Direct Connect location catalog AWS returns, so the `locations` list diverges element-for-element from the recorded response.

AWS: Smithy: DescribeLocations has an empty input (input shape `Unit`) and returns `Locations` with a single member `locations: LocationList`; errors are `DirectConnectClientException` (400) and `DirectConnectServerException` (500). Each `Location` carries `locationCode`, `locationName`, `region`, `availablePortSpeeds`, `availableProviders`, `availableMacSecPortSpeeds` and `availableBillingModes` (each `AvailableBillingMode` being `billingMode` plus `availablePortSpeeds` and, for flat-rate tiers, `includedRegions`). The model does not enumerate which colocation facilities exist, so the catalog contents are recorded behavior only: the recording shows DescribeLocations answering HTTP 200 with the full set of Direct Connect colocation facilities, one `Location` per facility, each with the port speeds, providers, MACsec speeds and billing-mode tiers published for that facility. In the recorded response the element at `$.locations[9]` is the facility `locationCode: "ALN91"`, `locationName: "AlohaNap, Kapolei, HI"`, `region: "us-west-2"`, `availablePortSpeeds: ["100G","10G"]`, `availableProviders: ["Hawaii Telecom","Lumen"]`, `availableMacSecPortSpeeds: ["100G","10G"]`, with billing modes PayAsYouGo and FlatRateTier1..FlatRateTier5 and their `includedRegions`.

Emulator: the emulator answers HTTP 200 (status matches, so this is a body divergence only) but its `locations` list does not contain that facility at all: at `$.locations[9]` the replay reports `missing (expected {...'locationCode': 'ALN91', 'locationName': 'AlohaNap, Kapolei, HI'...}, got {'locationCode': 'T5PDX', 'locationName': 'T5@Portland, Hillsboro, OR', 'region': 'us-west-2', 'availablePortSpeeds': ['100G','1G','10G'], ...})`. The emulator's catalog is a different, shorter seed set, so the facility recorded at that position is absent and a different facility occupies the slot. The divergence key is `service=directconnect|DescribeLocations|status=200->200|keys=$.locations[9]`.

Why: DescribeLocations is the discovery call a client makes before CreateConnection / CreateInterconnect / CreateLag, all of which take a `location` that must be a `locationCode` returned by DescribeLocations. A client that enumerates the catalog and then provisions at a facility it found there gets a correct answer only for the facilities the emulator happens to seed; any code path exercising a facility AWS publishes but the emulator omits (for example selecting a MACsec-capable facility in a given region, or filtering by `availableBillingModes[].includedRegions`) finds no candidate and either picks the wrong facility or fails outright, and a client that indexes or snapshots the list sees a catalog of the wrong membership and length. Nothing about the shape is wrong — only which facilities exist.

Fix: the DescribeLocations handler's seed catalog (the static location data it serves), not its serializer: the response envelope, the `Location` member set and the `availableBillingModes` nesting all match the recording. The seed set must carry one `Location` per facility the recorded catalog publishes, each with that facility's own `availablePortSpeeds`, `availableProviders`, `availableMacSecPortSpeeds` and billing-mode tiers (including `includedRegions` for the flat-rate tiers), rather than a reduced sample. Note the facility codes, names, providers and port-speed sets below are the recording's values, which fill the template — the requirement is that the catalog's membership and per-facility attributes match the published catalog, not that these particular literals appear.

Related open issues `cloudformation__directconnect__ec2` and `cloudformation__directconnect` concern CloudFormation resource handling and the PROPERTY_VALIDATION message; neither covers the DescribeLocations catalog, so this is filed separately.

## Evidence
Fixture directconnect-catalog-describe-locations, step task#1, operation DescribeLocations.

Expected status: 200. Actual status: 200 (status and error code do not diverge; the body does).

Diverging key: $.locations[9]

Expected (recorded) element:
  {'locationCode': 'ALN91',
   'locationName': 'AlohaNap, Kapolei, HI',
   'region': 'us-west-2',
   'availablePortSpeeds': ['100G', '10G'],
   'availableProviders': ['Hawaii Telecom', 'Lumen'],
   'availableMacSecPortSpeeds': ['100G', '10G'],
   'availableBillingModes': [
     {'billingMode': 'PayAsYouGo', 'availablePortSpeeds': ['100G', '10G']},
     {'billingMode': 'FlatRateTier1', 'availablePortSpeeds': ['10G', '100G'], 'includedRegions': ['us-west-1']},
     {'billingMode': 'FlatRateTier2', 'availablePortSpeeds': ['10G', '100G'], 'includedRegions': ['us-east-2', 'eu-west-1', 'us-east-1', 'us-west-2']},
     {'billingMode': 'FlatRateTier3', ...},
     {'billingMode': 'FlatRateTier4', ...},
     {'billingMode': 'FlatRateTier5', ...}]}

Actual (emulator) element at the same index:
  {'locationCode': 'T5PDX',
   'locationName': 'T5@Portland, Hillsboro, OR',
   'region': 'us-west-2',
   'availablePortSpeeds': ['100G', '1G', '10G'],
   'availableProviders': ['Megaport', 'Zayo Group', 'CenturyLink', 'PacketFabric'],
   'availableMacSecPortSpeeds': ['100G', '10G'],
   'availableBillingModes': [{'billingMode': 'PayAsYouGo', ...}, {'billingMode': 'FlatRateTier1', 'includedRegions': ['us-west-2']}, ...]}

Replay verdict: mismatch. Divergence key: service=directconnect|DescribeLocations|status=200->200|keys=$.locations[9]
The recorded facility ALN91 is reported 'missing' from the emulator's catalog entirely, not merely reordered.

Smithy consulted: DescribeLocations (input Unit, output Locations{locations: LocationList}, errors DirectConnectClientException/400, DirectConnectServerException/500) and shape Location (locationCode, locationName, region, availablePortSpeeds, availableProviders, availableMacSecPortSpeeds, availableBillingModes). The model does not enumerate facilities — catalog membership is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay wire fixture `directconnect-catalog-describe-locations`, step `task#1` (trace set simparity-wire-aws-v1), which issues DescribeLocations with an empty body against the directconnect endpoint.
3. Compare the returned `locations` array against the recorded one: the response is HTTP 200, but `$.locations[9]` does not match. The recorded catalog has facility `ALN91` ("AlohaNap, Kapolei, HI") there; the emulator's catalog does not contain that facility at all and serves `T5PDX` ("T5@Portland, Hillsboro, OR") instead.
4. Equivalently, call DescribeLocations directly and check whether every `locationCode` published by the recorded catalog is present in the response; the emulator's seed catalog is a reduced subset, so facilities such as ALN91 are absent.
