Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.describe-images-list-with-one-absent-id-rejected-whole ec2.run-instances-refuses-a-nonexistent-image-and-launches-nothing ec2.create-managed-prefix-list-address-family-cidr-mismatch-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.describe-images-list-with-one-absent-id-rejected-whole|run#19|AssertionError|assert got == expected, f"a list holding one absent id answered {got!r}, expected {expected!r}"
Issue-Key: ec2.run-instances-refuses-a-nonexistent-image-and-launches-nothing|run#6|AssertionError|assert described == _ABSENT, (
Issue-Key: ec2.create-managed-prefix-list-address-family-cidr-mismatch-rejected|run#4|AssertionError|assert code == "InvalidParameterCombination", f"expected InvalidParameterCombination, got {code!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 342bf470752966e46a354847ab54edc8c9c28b57

# ec2: 3 net-new causes — well-formed 17-hex AMI ids are refused InvalidAMIID.Malformed instead of InvalidAMIID.NotFound, CreateManagedPrefixList's address-family/CIDR mismatch answers the wrong error code, and the derived transit-gateway route chain never settles

> _Note: this issue was identified against the code base at commit `342bf470752966e46a354847ab54edc8c9c28b57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeImages, RunInstances, CreateManagedPrefixList, SearchTransitGatewayRoutes

## Description
Three independent EC2 defects surfaced by the behavioral replay. All three are in the EC2 emulator (service-com-amazonaws-ec2-amazonec2), which is bootstrapped and answering.

=== Cause 1 of 3: the AMI-id validator treats a well-formed 17-hex-digit image id as malformed, so an unregistered AMI is never reported not-found ===
Failing checks: ec2.describe-images-list-with-one-absent-id-rejected-whole, ec2.run-instances-refuses-a-nonexistent-image-and-launches-nothing

AWS: an EC2 AMI id is the literal `ami-` followed by EITHER 8 or 17 hexadecimal characters; both forms are syntactically valid. Smithy (com-amazonaws-ec2-amazonec2): DescribeImages.ImageIds targets ImageIdStringList and RunInstances.ImageId targets ImageId; the ec2Query protocol models no errors on either operation (errors: []), so the error identity is recorded behavior only. Recorded behavior: a request naming a syntactically valid but unregistered 17-hex id is refused HTTP 400 with error code `InvalidAMIID.NotFound` and message `The image id '[<image-ids>]' does not exist`. In that message the fixed text is `The image id '[` … `]' does not exist`; the only variable part is the bracketed list of image ids taken verbatim from the request (the recorded runs show `ami-0fedcba9876543210` and `ami-0b7d1c2e3f4a5b6c7` — those are values filling the template, not part of it). The refusal is on NON-EXISTENCE, and it is raised for the whole request even when only one id in the list is absent.

Emulator: both operations answer error code `InvalidAMIID.Malformed` with message `Invalid id: "<image-id>"`. DescribeImages(ImageIds=['ami-0fedcba9876543210']) answered ('InvalidAMIID.Malformed', 'Invalid id: "ami-0fedcba9876543210"') where AWS answers ('InvalidAMIID.NotFound', "The image id '[ami-0fedcba9876543210]' does not exist"); RunInstances(ImageId='ami-0b7d1c2e3f4a5b6c7') answered the same wrong pair. Hypothesis: the shared image-id syntax check accepts only the 8-hex form, so every 17-hex id short-circuits to the malformed refusal before the image lookup runs — no 17-hex id can ever reach the not-found path.

Why: a client cannot distinguish a typo from a deleted or cross-account AMI. Retry/backoff and reconciliation logic keyed on InvalidAMIID.NotFound (the code AWS documents for an absent image) never fires, and tooling that parses the bracketed id list out of the message gets nothing. Since AWS has minted 17-hex resource ids by default for years, this mis-classifies the common case, not the edge case.

Fix: the AMI-id syntax validation shared by the DescribeImages and RunInstances handlers (services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_images.rs, services/service-com-amazonaws-ec2-amazonec2/src/ops/run_instances.rs, plus whatever id-shape helper they call) must accept `ami-` + 8 or 17 hex characters, and the handlers must then raise the not-found refusal with AWS's code and message template when the id resolves to no image. NOTE: open issue 20261203T090000Z-ec2-runinstances-launches-from-an-ami-id-that-names-no-image.md covers the EIGHT-hex id path (check ec2.run-instances-refuses-an-eight-hex-image-id-as-not-found) — it does not cover this one: that id passes the syntax check and fails later, this one never reaches the lookup at all.

=== Cause 2 of 3: CreateManagedPrefixList refuses an address-family/CIDR mismatch with InvalidParameterValue instead of InvalidParameterCombination ===
Failing check: ec2.create-managed-prefix-list-address-family-cidr-mismatch-rejected

AWS: Smithy (com-amazonaws-ec2-amazonec2) CreateManagedPrefixList: AddressFamily, PrefixListName and MaxEntries are required; Entries targets AddPrefixListEntries (@length min 0, max 100); errors: [] (ec2Query models no errors), so the error identity is recorded behavior only. Recorded behavior: an entry whose Cidr is of the other address family than the request's AddressFamily is refused HTTP 400 with error code `InvalidParameterCombination` and message `An (<AddressFamily>) prefix list cannot contain an (<Cidr>) CIDR.` The fixed text is `An (` … `) prefix list cannot contain an (` … `) CIDR.`, including the parentheses and the trailing period; the two variable parts are the request's AddressFamily value and the offending entry's Cidr value. The refusal is a COMBINATION refusal — two individually valid members that cannot be used together — not a bad single value.

Emulator: the same request is refused with error code `InvalidParameterValue`. Replay: expected InvalidParameterCombination, got 'InvalidParameterValue'.

Why: InvalidParameterCombination and InvalidParameterValue are different contracts — the first tells a client which two inputs conflict, the second tells it one input is bad. Clients that branch on the code to decide whether to re-derive the address family or to re-validate a single entry take the wrong branch, and the check could not even reach the message assertion, so the message template is unverified behind the wrong code.

Fix: the CreateManagedPrefixList handler's entry validation (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_managed_prefix_list.rs) must classify an entry whose CIDR family differs from AddressFamily as InvalidParameterCombination and word the message with AWS's template above, taking both parenthesised values from the request. It must also continue to mint no prefix list for the refused request.

=== Cause 3 of 3: the workload→transit-gateway→DMZ route derivation never settles, so the check is killed at its budget ===
Failing check: ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment

AWS: recorded behavior only (the chain is read with DescribeRouteTables, DescribeTransitGatewayAttachments and SearchTransitGatewayRoutes, none of which model errors). On AWS the chain settles: a transit gateway and its route table reach State `available`, each CreateTransitGatewayVpcAttachment reaches State `available`, AssociateTransitGatewayRouteTable leaves each attachment with Association.State `associated` naming the route table, and SearchTransitGatewayRoutes with the `route-search.exact-match` filter on `0.0.0.0/0` returns exactly one route in State `active` carrying the DMZ VPC attachment.

Emulator: the check never produced a verdict — its process outlived its 60 s budget and was killed. The check's own polls each allow 600 s and raise their own assertion on expiry, so none of them expired: one of the awaited states never advanced while the check was still polling. Hypothesis: a transit-gateway resource in this chain (the gateway, its route table, a VPC attachment, or the attachment's route-table association) never leaves its creating/pending state, or SearchTransitGatewayRoutes' exact-match filter never returns the installed `0.0.0.0/0` route as `active` against the DMZ attachment, so the poll spins until the harness kills it.

Why: no client can build on a transit gateway whose attachments and routes never report a terminal state — every create-then-wait flow hangs instead of failing, which is worse than a refusal because it consumes the caller's whole budget and leaves resources behind.

Fix: the transit-gateway state machines and route-search path (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_transit_gateway_vpc_attachment.rs, associate_transit_gateway_route_table.rs, create_transit_gateway_route.rs, search_transit_gateway_routes.rs and the transit-gateway state they share) must advance each resource to its terminal state and surface the installed route as `active` with its attachment.

=== Traces ===
ec2.describe-images-list-with-one-absent-id-rejected-whole (mismatch), ec2.run-instances-refuses-a-nonexistent-image-and-launches-nothing (mismatch), ec2.create-managed-prefix-list-address-family-cidr-mismatch-rejected (mismatch), ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment (mismatch, killed at budget).

## Evidence
Cause 1 — expected vs actual:
  DescribeImages(ImageIds=['ami-0fedcba9876543210'])
    expected: ('InvalidAMIID.NotFound', "The image id '[ami-0fedcba9876543210]' does not exist")
    actual:   ('InvalidAMIID.Malformed', 'Invalid id: "ami-0fedcba9876543210"')
  RunInstances(ImageId='ami-0b7d1c2e3f4a5b6c7', InstanceType='t3.micro', MinCount=1, MaxCount=1)
    expected: ('InvalidAMIID.NotFound', "The image id '[ami-0b7d1c2e3f4a5b6c7]' does not exist")
    actual:   ('InvalidAMIID.Malformed', 'Invalid id: "ami-0b7d1c2e3f4a5b6c7"')
  Both ids are `ami-` + 17 hex characters, i.e. the default AWS id form; the emulator classifies the whole form as malformed.

Cause 2 — expected vs actual:
  CreateManagedPrefixList(PrefixListName=<unique>, AddressFamily='IPv6', MaxEntries=1, Entries=[{'Cidr': '10.50.0.0/24', 'Description': 'wrong-family'}])
    expected code:    InvalidParameterCombination
    expected message: An (IPv6) prefix list cannot contain an (10.50.0.0/24) CIDR.
    actual code:      InvalidParameterValue
  Replay assertion: "expected InvalidParameterCombination, got 'InvalidParameterValue'".

Cause 3 — expected vs actual:
  expected: every hop of the chain answers a terminal state — transit gateway and transit-gateway route table State 'available'; both VPC attachments State 'available'; the workload attachment's Association.State 'associated' naming the route table; SearchTransitGatewayRoutes(route-search.exact-match '0.0.0.0/0') returning exactly {('0.0.0.0/0', 'active', <dmz attachment id>)}.
  actual:   no answer at all — "the check timed out: its process outlived its 60s budget and was killed". The check's internal polls are bounded at 600 s and raise their own AssertionError on expiry, so no poll expired; a state simply never advanced.

## Steps to Reproduce
Cause 1:
1. ec2 describe-images --image-ids ami-0fedcba9876543210 (a syntactically valid `ami-` + 17 hex id that is registered to no account).
   Observe error code InvalidAMIID.Malformed / message 'Invalid id: "ami-0fedcba9876543210"'; AWS answers InvalidAMIID.NotFound / "The image id '[ami-0fedcba9876543210]' does not exist".
2. ec2 run-instances --image-id ami-0b7d1c2e3f4a5b6c7 --instance-type t3.micro --min-count 1 --max-count 1 --subnet-id <subnet>.
   Observe the same wrong code/message pair.
3. Re-replay checks ec2.describe-images-list-with-one-absent-id-rejected-whole and ec2.run-instances-refuses-a-nonexistent-image-and-launches-nothing.

Cause 2:
1. ec2 create-managed-prefix-list --prefix-list-name <unique> --address-family IPv6 --max-entries 1 --entries Cidr=10.50.0.0/24,Description=wrong-family
2. Observe error code InvalidParameterValue; AWS answers InvalidParameterCombination with message 'An (IPv6) prefix list cannot contain an (10.50.0.0/24) CIDR.'
3. Re-replay check ec2.create-managed-prefix-list-address-family-cidr-mismatch-rejected.

Cause 3:
1. Create two VPCs (10.1.0.0/16 workload, 10.2.0.0/16 DMZ) each with one subnet, and a custom route table explicitly associated with the workload subnet.
2. Create a transit gateway with DefaultRouteTableAssociation=disable and DefaultRouteTablePropagation=disable, plus a transit-gateway route table; poll both to State 'available'.
3. Create a VPC attachment for each VPC, poll each to 'available', associate both with the route table, and create routes 0.0.0.0/0 -> DMZ attachment, 10.1.0.0/16 -> workload attachment, 10.2.0.0/16 -> DMZ attachment. Add a 0.0.0.0/0 route in the workload VPC route table targeting the transit gateway.
4. Launch a t3.micro into the workload subnet, then walk the chain: DescribeInstances -> DescribeRouteTables(association.subnet-id) -> DescribeTransitGatewayAttachments(transit-gateway-id + resource-id) -> SearchTransitGatewayRoutes(route-search.exact-match 0.0.0.0/0) -> DescribeTransitGatewayAttachments(by id) -> DescribeVpcs.
5. Observe that the walk never completes; the check is killed at its 60 s process budget with no verdict.
6. Re-replay check ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment.
