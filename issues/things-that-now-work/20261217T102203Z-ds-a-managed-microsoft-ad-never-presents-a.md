Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ds.conditional-forwarder-dns-ip-order-preserved ds.delete-directory-twice-not-found ds.reset-user-password-unknown-user-rejected
Issue-Shape-Id: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Finder-Service: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Trace-Services: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ds: a Managed Microsoft AD never presents a settled Stage 'Active' to a polling DescribeDirectories client, so the conditional-forwarder DnsIpAddrs order-preservation contract reaches no verdict

## Resolution (cause 1 of 1: DECLINED — not a defect of this service)

The reported cause does not exist. A created Managed Microsoft AD leaves `Requested`, dwells in
`Creating` and settles on `Active` about six seconds after the create — one
`DIRECTORY_REQUESTED_SPAN` then one `DIRECTORY_BUILD_SPAN`, walked by
`state::directory_stage_chain::walk`, materialised by `advance_clock` on every read and projected
by `DescribeDirectories` with `StageLastUpdatedDateTime` set to the instant each step fell due.
The polled walk and the graded `DnsIpAddrs` order round-trip are pinned by
`tests/all/conditional_forwarders.rs`, `tests/all/directory_build_stages.rs` and
`tests/all/polled_lifecycles.rs`.

What the check's 60 s budget actually goes on, measured by bisecting the replayed scenario: the
scenario's OWN network teardown. It mints a per-run VPC with two subnets, creates the shared
directory in them, and at the end deletes those subnets and that VPC while the directory is still
live; EC2 refuses both with `DependencyViolation` — the directory's server interfaces are in those
subnets and its domain controller security group is in that VPC — and the client retries that
doomed delete until it is killed. Setting both legs of the stage chain to zero changes nothing;
skipping the create's EC2 placement, or releasing it again, makes the check pass; bypassing only
EC2's `vpc_dependencies`/`subnet_dependencies` gates makes it pass with the stage chain untouched.
AWS refuses those same deletes for the same reason (`DeleteVpc`: "you must … delete all security
groups associated with the VPC (except the default one)"), so no faithful change to this emulator
makes that teardown succeed.

Still open against the replay: the three check ids remain unverdicted for that reason, and nothing
of this service is refused or diverges in them. What this resolution adds is the regression guard
the teardown depends on — `tests/all/directory_network_release.rs`'s
`a_caller_gets_its_network_back_when_the_directory_in_it_is_deleted`, which asserts end to end that
a live directory holds the caller's subnets and VPC and that `DeleteDirectory` releases every one
of them, after which the caller's own deletes are served.

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDirectories

## Description
One net-new root cause, grounded in the ONE failing check of this replay that the report marks neither ALREADY FILED nor OWNED by an open issue. All 11 other failures under ### ds and every failure under ds__ec2, ds__iam__rds, ds__logs, ds__rds and ds__secretsmanager carry an 'OWNED by ...' or 'ALREADY FILED' marker and are excluded here.

Not a refusal reopen: nothing in this scenario is refused — CreateMicrosoftAD answers 200 and every DescribeDirectories read answers 200. The directory simply never settles, so the graded body of the check is never reached.

Open issues that the replay report did NOT mark as owning this check, and which therefore do not cover it, but which carry the same directory-lifecycle mechanism for OTHER check ids (resolve together, re-replay their ids too): 20261217T053024Z-ds-a-managed-microsoft-ad-created-with-createmicrosoftad-dcdff3.md, 20261216T183948Z-ds-the-shared-managed-microsoft-ad-never-settles.md, 20261215T110307Z-ds-a-managed-microsoft-ad-created-with-createmicrosoftad--r3.md, 20261212T074739Z-ds-2-net-new-causes-the-directory-create.md, 20261113T164150Z-ds-3-net-new-causes-the-msad-stage.md, 20261215T201520Z-ds-a-managed-microsoft-ad-never-publishes-dnsipv6addrs.md.

Cause 1 of 1: the create-stage chain of a Managed Microsoft AD is not observable to a client that does nothing but poll DescribeDirectories, so the CreateConditionalForwarder / DescribeConditionalForwarders order-preservation scenario is left ungraded. Failing check id: ds.conditional-forwarder-dns-ip-order-preserved.

AWS: Smithy (services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json) — CreateMicrosoftAD input {Name @required @pattern ^([a-zA-Z0-9]+[\.-])+([a-zA-Z0-9])+$, Password @required @sensitive, VpcSettings @required, ShortName, Description, Edition, Tags, NetworkType}, output {DirectoryId @pattern ^d-[0-9a-f]{10}$} and nothing else; errors ClientException / DirectoryLimitExceededException / InvalidParameterException / UnsupportedOperationException (400), ServiceException (500). Because the create reports no status, readiness is exposed ONLY through DescribeDirectories -> DirectoryDescriptions[].Stage, whose target enum DirectoryStage = [Requested, Creating, Created, Active, Inoperable, Impaired, Restoring, RestoreFailed, Deleting, Deleted, Failed, Updating]; 'Requested' is the transient first value and is never terminal. For the wall-clock length of the walk there is recorded behavior only: a real directory leaves 'Requested', dwells in 'Creating'/'Created' and settles on 'Active', so a client that only polls DescribeDirectories always reaches a settled stage; the suite's per-check ceiling belongs to this environment, not to the recording, so what AWS requires is that the settled stage be observable inside an ordinary bounded poll. Once Active the graded contract is representational: CreateConditionalForwarder(DirectoryId @required @pattern ^d-[0-9a-f]{10}$, RemoteDomainName @required @length 0..1024 @pattern ^([a-zA-Z0-9]+[\.-])+([a-zA-Z0-9])+[.]?$, DnsIpAddrs list of IpAddr default []) answers an empty CreateConditionalForwarderResult, and DescribeConditionalForwarders(DirectoryId @required, RemoteDomainNames) returns exactly one ConditionalForwarder whose RemoteDomainName equals the submitted FQDN and whose DnsIpAddrs holds the submitted addresses in the SAME ORDER they were supplied — DnsIpAddrs is a plain @list with no @uniqueItems, so member order is part of the stored representation and must round-trip rather than be sorted or re-ordered.

Emulator: the check is killed when its process outlives its 60s budget having made no graded assertion ('the check timed out: its process outlived its 60s budget and was killed'). It adopts the shared VPC/subnets, calls CreateMicrosoftAD for the shared directory (200, well-formed DirectoryId), then polls ds.describe_directories(DirectoryIds=[<id>]) at a 20s interval waiting for Stage in {Active} (bad set {Failed}). The stage never reaches 'Active' for the whole span the poll affords, so CreateConditionalForwarder and DescribeConditionalForwarders are never called and the ordering assertion is never evaluated. The crate's own declared clock contradicts the observed behaviour: TRANSITION_SPAN = 3s with DIRECTORY_REQUESTED_SPAN = DIRECTORY_BUILD_SPAN = TRANSITION_SPAN, i.e. 'Active' is intended roughly six seconds after the create, so the defect is in whether/when that chain is materialised and projected onto the Stage DescribeDirectories reports, not in the declared spans. No status, error-code, message or shape divergence is reported for any conditional-forwarder call, because no such call is ever made.

Why: a client that provisions a Managed AD the way AWS documents — create, poll DescribeDirectories until the stage settles, then configure — can never get past provisioning against this emulator, and every Active-gated operation (CreateConditionalForwarder, DescribeConditionalForwarders, trust and RADIUS configuration) is unreachable. Because the scenario reaches no verdict, the representation contract it grades is unverified and a regression in it passes silently: that DescribeConditionalForwarders(DirectoryId, RemoteDomainNames=[<fqdn>]) returns exactly one ConditionalForwarder, that its RemoteDomainName equals the FQDN submitted to CreateConditionalForwarder, and that its DnsIpAddrs equals the submitted address list element-for-element in the submitted order. The generated directory id, the generated remote-domain label and the particular IP addresses are per-run values filling that template; the order-preservation rule is the requirement.

Fix: the ds directory-lifecycle state machine that owns the create stage chain (Requested -> Creating -> Created -> Active) and the clock-owed spans of its legs, the materialisation point every reporting handler calls (store.advance_clock), and the DescribeDirectories projection that reads Stage off the lifecycle record — a created directory must present a settled 'Active' that an ordinary polling client observes inside a bounded poll, with StageLastUpdatedDateTime moving on each transition. Do NOT fix it by collapsing the walk to zero length: an instantly-'Active' directory contradicts the model (Requested and Creating are declared stages and the create reports no status) and removes the stage-gated ClientException / DirectoryUnavailableException refusals that sibling scenarios grade. The DnsIpAddrs ordering itself belongs in the conditional-forwarder state record and the DescribeConditionalForwarders serializer, which must preserve insertion order.

Traces: ds.conditional-forwarder-dns-ip-order-preserved (verdict mismatch; killed inside the check's _wait_directory_stage/_get_or_create_shared_microsoft_ad helper). Clock citations: services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/state.rs lines 190-259 (TRANSITION_SPAN, STAGE_REQUESTED, DIRECTORY_REQUESTED_SPAN, STAGE_CREATING, DIRECTORY_BUILD_SPAN).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against this checkout: 174/198 passed (87.9%); mismatched 23, errored 1, skipped 0, unloadable 0. Per-service: ds 151/164 (92%, 13 failed), ds__ec2 20/21 (95%, 1 failed), ds__iam__rds 0/1, ds__logs 0/1, ds__rds 0/3, ds__secretsmanager 2/7 (5 failed), ds__sns 1/1 ✓. Every listed failing check except the one below carries an 'OWNED by ... — already filed; skip it' or an 'ALREADY FILED' marker and is excluded here.

### ds
[mismatch] ds.conditional-forwarder-dns-ip-order-preserved
  Error: the check timed out: its process outlived its 60s budget and was killed

Check shape (from the replayed source): run() calls _get_or_create_shared_microsoft_ad(ctx), which looks the shared directory up by Name through paginated DescribeDirectories, creates it with CreateMicrosoftAD(Name='<shared mad fqdn>', Password=<strong>, Edition='Standard', VpcSettings={VpcId, SubnetIds:[one available subnet in each of two Managed-AD-capable AZs]}) when absent, then calls _wait_directory_stage(ctx, directory_id, terminal_ok={'Active'}, terminal_bad={'Failed'}, timeout_s=2700, interval_s=20) — a loop whose only call is ds.describe_directories(DirectoryIds=[<id>]) followed by time.sleep(20). Only after that wait returns does it assert Stage == 'Active' and proceed to CreateConditionalForwarder (wrapped in _retry_directory_busy: 10 attempts at 12s on DirectoryUnavailableException/ServiceException) and DescribeConditionalForwarders. The process is killed inside that wait, so no body assertion ever runs.

Expected (AWS): after CreateMicrosoftAD, successive DescribeDirectories reads report Stage leaving 'Requested', dwelling in 'Creating'/'Created' and settling on 'Active' with StageLastUpdatedDateTime advancing at each transition, within what an ordinary bounded client poll affords. With the directory Active:
  - CreateConditionalForwarder(DirectoryId=<d-xxxxxxxxxx>, RemoteDomainName='<label>.example.com', DnsIpAddrs=[<addr1>, <addr2>, <addr3>] supplied deliberately out of sorted order) -> HTTP 200, empty result body.
  - DescribeConditionalForwarders(DirectoryId=<d-xxxxxxxxxx>, RemoteDomainNames=['<label>.example.com']) -> HTTP 200 with exactly one ConditionalForwarder, RemoteDomainName == the submitted FQDN, DnsIpAddrs == the submitted list in the SUBMITTED ORDER (a sorted or re-ordered projection is a defect).

Actual (emulator): no conditional-forwarder call is made at all. The check is killed while polling DescribeDirectories for a Stage that never reaches 'Active'; the replay reports no status, error-code, message or shape divergence for this id — only the timeout.

Model evidence (via smithy_query on services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json):
  - DirectoryStage enum = [Requested, Creating, Created, Active, Inoperable, Impaired, Restoring, RestoreFailed, Deleting, Deleted, Failed, Updating].
  - CreateMicrosoftAD: output {DirectoryId @pattern ^d-[0-9a-f]{10}$} only; errors ClientException / DirectoryLimitExceededException / InvalidParameterException / UnsupportedOperationException (400), ServiceException (500).
  - DescribeDirectories: input {DirectoryIds, NextToken, Limit @range min 0}, output {DirectoryDescriptions, NextToken}, paginated on DirectoryDescriptions; errors include EntityDoesNotExistException (400) and InvalidNextTokenException (400).
  - CreateConditionalForwarder: input {DirectoryId @required, RemoteDomainName @required @length 0..1024, DnsIpAddrs (list, default []), DnsIpv6Addrs}, output {} empty; errors ClientException / DirectoryUnavailableException / EntityAlreadyExistsException / EntityDoesNotExistException / InvalidParameterException / UnsupportedOperationException (400), ServiceException (500).
  - DescribeConditionalForwarders: input {DirectoryId @required, RemoteDomainNames}, output {ConditionalForwarders}; DnsIpAddrs is a plain list with no @uniqueItems, so order is part of the representation.

Code evidence: services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/state.rs lines 190-259 declare TRANSITION_SPAN = Duration::from_secs(3) with DIRECTORY_REQUESTED_SPAN = DIRECTORY_BUILD_SPAN = TRANSITION_SPAN and document that 'the whole chain a create owes has therefore run out two spans after the create' — the crate intends 'Active' roughly six seconds after the create, yet a client polling for the whole budget never observes it. The same mechanism shows directly elsewhere in this run: eight further ds / ds__* checks die in the same kind of poll loop (all OWNED by earlier issues).

Per-run values (the generated directory id, the generated remote-domain label, VPC/subnet ids, timestamps, request ids and the harness's own budget) are not requirements; the requirements are that the stage settles to 'Active' for a polling client and that DnsIpAddrs round-trips in submitted order.

## Steps to Reproduce
1. Boot the emulator and create botocore clients for 'sts', 'ec2' and 'ds' against it.
2. Ensure a VPC with one available subnet in each of two Managed-AD-capable Availability Zones exists (ec2.describe_vpcs / describe_subnets, or create_vpc + create_subnet with the vpc_available / subnet_available waiters).
3. Call ds.create_microsoft_ad(Name='<shared mad fqdn>', Password='<strong password>', Edition='Standard', VpcSettings={'VpcId': <vpc>, 'SubnetIds': [<subnet-az-a>, <subnet-az-b>]}). Confirm HTTP 200 with a DirectoryId matching ^d-[0-9a-f]{10}$ (it does).
4. Poll ds.describe_directories(DirectoryIds=[<id>]) every 20s and read DirectoryDescriptions[0]['Stage']. Observe it never reaches 'Active' for the whole span a bounded client poll affords, although src/state.rs intends 'Active' about six seconds after the create and the rest of the DirectoryDescription is already populated.
5. Make the settled 'Active' observable to an ordinary polling client without collapsing the walk to zero length: keep Requested -> Creating -> Created -> Active as observable legs, keep the Stage the DescribeDirectories projection reports consistent with the lifecycle record, and move StageLastUpdatedDateTime at each transition, so the stage-gated ClientException / DirectoryUnavailableException refusals sibling scenarios grade remain reachable.
6. With the directory Active, call ds.create_conditional_forwarder(DirectoryId=<id>, RemoteDomainName='<label>.example.com', DnsIpAddrs=[<addr1>, <addr2>, <addr3>] in a deliberately unsorted order) and confirm HTTP 200 with an empty result.
7. Call ds.describe_conditional_forwarders(DirectoryId=<id>, RemoteDomainNames=['<label>.example.com']) and confirm exactly one ConditionalForwarder is returned, its RemoteDomainName equals the submitted FQDN, and its DnsIpAddrs equals the submitted list element-for-element in exactly the submitted order (not sorted, not re-ordered).
8. Clean up with ds.delete_conditional_forwarder(DirectoryId=<id>, RemoteDomainName='<label>.example.com').
9. Re-replay ds.conditional-forwarder-dns-ip-order-preserved and confirm it reaches a verdict on step 7 instead of being killed in the directory-stage wait. Resolve together with the related open ds lifecycle issues named in the description and re-replay their check ids too.
