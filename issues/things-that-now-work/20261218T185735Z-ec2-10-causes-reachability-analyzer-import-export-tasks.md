Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.access-scope-analysis-finds-only-paths-security-groups-admit ec2.access-scope-finding-components-trace-the-path-in-sequence-order ec2.network-insights-path-describe-returns-each-member-the-create-set ec2.network-insights-path-without-destination-takes-its-filter-destination-address ec2.import-snapshot-raw-and-vhd-disks-complete-as-snapshots ec2.import-snapshot-raw-disk-completes-with-task-detail-and-snapshot ec2.import-image-unknown-license-type-rejected ec2.export-image-disk-format-outside-vhd-vmdk-raw-rejected ec2.network-interface-connection-tracking-timeout-out-of-range-rejected ec2.network-interface-connection-tracking-timeouts-persist-and-modify ec2.ena-express-attach-leaves-udp-off-unless-requested ec2.ena-express-modify-without-a-supporting-attachment-rejected ec2.ipam-allocations-read-of-pool-localed-to-another-region-rejected ec2.ipam-vpc-from-pool-localed-to-another-operating-region-rejected ec2.ipam-pool-reaches-create-complete-and-allocates-only-after-a-cidr-is-provisioned ec2.ipam-verification-token-not-after-is-14-days-after-creation
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.access-scope-analysis-finds-only-paths-security-groups-admit|run#23|AssertionError|assert paths == want, (
Issue-Key: ec2.access-scope-finding-components-trace-the-path-in-sequence-order|run#30|AssertionError|assert open_sg in ids, f"the path does not pass the security group that admits it: {ids!r}"
Issue-Key: ec2.network-insights-path-describe-returns-each-member-the-create-set|run#38|AssertionError|assert seen.get("FilterAtSource") == {
Issue-Key: ec2.network-insights-path-without-destination-takes-its-filter-destination-address|_refused#8|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: ec2.import-snapshot-raw-and-vhd-disks-complete-as-snapshots|run#18|KeyError|assert detail["DiskImageSize"] == float(len(body)), (
Issue-Key: ec2.import-snapshot-raw-disk-completes-with-task-detail-and-snapshot|run#22|KeyError|assert (done["Format"], done["UserBucket"], done["DiskImageSize"]) == (
Issue-Key: ec2.import-image-unknown-license-type-rejected|run#15|AssertionError|assert got == role_refusal, (
Issue-Key: ec2.export-image-disk-format-outside-vhd-vmdk-raw-rejected|run#9|AssertionError|assert got == role_refusal, f"DiskImageFormat {fmt!r} answered {got!r}, expected the role refusal"
Issue-Key: ec2.network-interface-connection-tracking-timeout-out-of-range-rejected|run#15|AssertionError|assert got == (
Issue-Key: ec2|CreateNetworkInterface|NotImplemented
Issue-Key: ec2.ena-express-attach-leaves-udp-off-unless-requested|run#27|AssertionError|assert tcp_spec.get("EnaSrdUdpSpecification", {}).get("EnaSrdUdpEnabled") is False, (
Issue-Key: ec2.ena-express-modify-without-a-supporting-attachment-rejected|run#18|AssertionError|assert detached == ("OperationNotPermitted", "Interface is not attached"), (
Issue-Key: ec2.ipam-allocations-read-of-pool-localed-to-another-region-rejected|run#26|AssertionError|raise AssertionError(f"allocations of a pool localed to {remote} were read here: {rows!r}")
Issue-Key: ec2.ipam-vpc-from-pool-localed-to-another-operating-region-rejected|run#31|AssertionError|assert got == expected, f"CreateVpc from the away pool returned {got!r}, expected {expected!r}"
Issue-Key: ec2.ipam-pool-reaches-create-complete-and-allocates-only-after-a-cidr-is-provisioned|run#20|AssertionError|assert msg == want_msg, (
Issue-Key: ec2.ipam-verification-token-not-after-is-14-days-after-creation|run#9|AssertionError|assert first_id.startswith("ipam-ext-res-ver-token-"), f"token id has shape {first_id!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2 — 10 causes: reachability analyzer, import/export tasks, ENI connection tracking, ENA Express and IPAM

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartNetworkInsightsAccessScopeAnalysis

## Description
Ten net-new root causes across the reachability-analyzer surface, snapshot/image import and export tasks, ENI connection tracking, ENA Express, and IPAM pool locales. Two of them are scaffold stubs reached through documented request shapes.

Cause 1 of 10: access-scope analysis admits paths the security groups deny.
AWS: the analysis returns only the paths the security groups admit — in the recording, only the admitted interface on port 443.
Emulator: returns a path for the interface whose group admits nothing, with an empty port list: [('eni-…a1', 'eni-…a2', [])].
Why: a client using Reachability Analyzer to prove isolation gets a false positive.
Fix: the access-scope analysis engine's security-group evaluation.
Checks: ec2.access-scope-analysis-finds-only-paths-security-groups-admit.

Cause 2 of 10: access-scope findings do not trace the security group in the path.
AWS: the finding's components list the security group that admits the path, in sequence order.
Emulator: the component list holds only ENIs, a route table and a duplicated ACL (['eni-…9f', 'rtb-…93', 'acl-…92', 'acl-…92', 'eni-…a0']) — the group is absent and the ACL is repeated.
Why: the finding cannot be used to explain why a path is open.
Fix: the finding-component builder.
Checks: ec2.access-scope-finding-components-trace-the-path-in-sequence-order.

Cause 3 of 10: CreateNetworkInsightsPath members are not mirrored on describe.
AWS: DescribeNetworkInsightsPaths returns every member the create set, including SourceIp and DestinationPort mirrored into FilterAtSource; a path created without Destination takes its filter's destination address.
Emulator: FilterAtSource is None and the destination is not derived from the filter.
Why: a client cannot read back what it created.
Fix: the network-insights path state and serializer.
Checks: ec2.network-insights-path-describe-returns-each-member-the-create-set, ec2.network-insights-path-without-destination-takes-its-filter-destination-address.

Cause 4 of 10: ImportSnapshot never completes.
AWS: a RAW or VHD import task reaches completed and produces a snapshot, with SnapshotTaskDetail describing it.
Emulator: the task does not complete (the checks error out waiting).
Why: an import-based workflow never finishes.
Fix: the ImportSnapshot task state machine.
Checks: ec2.import-snapshot-raw-and-vhd-disks-complete-as-snapshots, ec2.import-snapshot-raw-disk-completes-with-task-detail-and-snapshot.

Cause 5 of 10: ImportImage LicenseType is not validated.
AWS: refuses an unknown LicenseType.
Emulator: accepts it.
Why: an invalid license type becomes a live import task.
Fix: ImportImage validation.
Checks: ec2.import-image-unknown-license-type-rejected.

Cause 6 of 10: ExportImage refuses with an id error instead of the role refusal.
AWS: with a valid image and an unsupported DiskImageFormat (or a missing export role), AWS answers the role/format refusal; it does not report the ImageId as invalid.
Emulator: ('InvalidParameter', 'Invalid id: "ami-00000000000000000"') — it fails to resolve the image at all.
Why: the real cause of the refusal is hidden.
Fix: ExportImage image resolution and validation ordering.
Checks: ec2.export-image-disk-format-outside-vhd-vmdk-raw-rejected.

Cause 7 of 10: ENI connection tracking is an unimplemented scaffold on a documented request shape.
AWS: CreateNetworkInterface with a ConnectionTrackingSpecification refuses an out-of-range UdpTimeout with InvalidParameterValue, and the timeouts persist and can be modified.
Emulator: ('NotImplemented', 'operation CreateNetworkInterface with a connection tracking specification is scaffolded but not implemented in this emulator') — HTTP 501 where AWS answers 400 or 200.
Why: a documented request shape is unusable and the refusal code is not an EC2 error.
Fix: the CreateNetworkInterface / ModifyNetworkInterfaceAttribute connection-tracking path.
Checks: ec2.network-interface-connection-tracking-timeout-out-of-range-rejected, ec2.network-interface-connection-tracking-timeouts-persist-and-modify.

Cause 8 of 10: ENA Express defaults and refusal wording.
AWS: attaching an interface with ENA Express but without UDP leaves EnaSrdUdpEnabled off; modifying ENA Express on an interface that is not attached is refused with AWS's own text.
Emulator: the first attachment reads {'EnaSrdEnabled': True} although UDP was not requested, and the detached-interface refusal is the emulator's own ('InvalidParameterCombination', "The network interface 'eni-…' is not attached to an instance, so its ENA Express configuration cannot be updated").
Why: an option the client did not ask for is on, and the refusal is unmatched.
Fix: the ENA Express attachment defaults and the modify validation message.
Checks: ec2.ena-express-attach-leaves-udp-off-unless-requested, ec2.ena-express-modify-without-a-supporting-attachment-rejected.

Cause 9 of 10: IPAM pool locale is not enforced.
AWS: reading allocations of a pool localed to another Region is refused, and a VPC cannot be created from a pool localed to another operating Region.
Emulator: both are accepted.
Why: IPAM's regional scoping is not real; address space is allocated from the wrong Region.
Fix: IPAM pool locale checks in GetIpamPoolAllocations and the VPC-from-pool path.
Checks: ec2.ipam-allocations-read-of-pool-localed-to-another-region-rejected, ec2.ipam-vpc-from-pool-localed-to-another-operating-region-rejected.

Cause 10 of 10: IPAM pool-without-CIDR refusal wording, and verification-token id shape.
AWS: allocating from a pool with no provisioned CIDR is refused with "The pool <ipam-pool-id> does not have any pool cidrs provisioned." (fixed text; the pool id is the variable part). An IPAM verification token id has AWS's token id shape.
Emulator: refuses with "Invalid value '28' for netmaskLength. The IPAM pool 'ipam-pool-…' has no free CIDR of that size", and mints the token id as 'ipam-ervt-…'.
Why: wrong message for the empty-pool case and an id shape clients pattern-match on.
Fix: the IPAM allocation validation message and the verification-token id minting.
Checks: ec2.ipam-pool-reaches-create-complete-and-allocates-only-after-a-cidr-is-provisioned, ec2.ipam-verification-token-not-after-is-14-days-after-creation.

## Evidence
Replay excerpts:
- access-scope-analysis-finds-only-paths-security-groups-admit: "first analysis paths (source, destination, ports) were [('eni-000000000000000a1', 'eni-000000000000000a2', [])]; expected only the admitted interface on port 443"
- access-scope-finding-components-trace-the-path-in-sequence-order: "the path does not pass the security group that admits it: ['eni-0000000000000009f', 'rtb-00000000000000093', 'acl-00000000000000092', 'acl-00000000000000092', 'eni-000000000000000a0']"
- network-insights-path-describe-returns-each-member-the-create-set: "SourceIp and DestinationPort are not mirrored in FilterAtSource: None"
- export-image-disk-format-outside-vhd-vmdk-raw-rejected: "DiskImageFormat 'VHD' answered ('InvalidParameter', 'Invalid id: \"ami-00000000000000000\"'), expected the role refusal"
- network-interface-connection-tracking-timeout-out-of-range-rejected: "CreateNetworkInterface with UdpTimeout 61 answered ('NotImplemented', 'operation CreateNetworkInterface with a connection tracking specification is scaffolded but not implemented in this emulator')"
- ena-express-attach-leaves-udp-off-unless-requested: "UDP was not requested yet the first attachment reads {'EnaSrdEnabled': True}"
- ena-express-modify-without-a-supporting-attachment-rejected: refused as ('InvalidParameterCombination', "The network interface 'eni-0000000000000009a' is not attached to an instance, so its ENA Express configuration cannot be updated")
- ipam-pool-reaches-create-complete-and-allocates-only-after-a-cidr-is-provisioned: refused with "Invalid value '28' for netmaskLength. The IPAM pool 'ipam-pool-00000000000000094' has no free CIDR of that size", expected 'The pool ipam-pool-00000000000000094 does not have any pool cidrs provisioned.'
- ipam-verification-token-not-after-is-14-days-after-creation: "token id has shape 'ipam-ervt-00000000000000094'"

## Steps to Reproduce
Boot the emulator and replay the suite. Causes 1-3 run a Reachability Analyzer scope/path and read the findings; cause 4 starts an ImportSnapshot and polls to completion; causes 5-10 send one request each and read back the result.
