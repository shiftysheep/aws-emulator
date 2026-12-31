Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ds.state-machine-directory-create-active-delete-404 ds.describe-directories-returns-inventory ds.e2e-schema-extension-teardown-flow ds.conditional-forwarder-dns-ip-order-preserved ds.reset-user-password-unknown-user-rejected
Issue-Shape-Id: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Key: ds.state-machine-directory-create-active-delete-404|run#17|AssertionError|assert (code, status) == ("EmptyDescription", 200), (
Issue-Key: directory-service|DescribeDirectories|EntityDoesNotExistException
Issue-Key: directory-service|ListSchemaExtensions|EntityDoesNotExistException
Issue-Finder-Service: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Trace-Services: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Commit: 9ada1a10e680e17d28448cff77ac286a34e34bee

# ds: 3 causes — a once-held, deleted directory id is refused instead of serving an empty page (DescribeDirectories and ListSchemaExtensions), and the CreateMicrosoftAD stage chain still never settles on Active for a polling client

> _Note: this issue was identified against the code base at commit `9ada1a10e680e17d28448cff77ac286a34e34bee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDirectories

## Description
THREE root causes of ONE service (ds), bundled. Each is numbered below with its own failing check ids; all three must be closed before this work item is submitted. Grounded in the behavioral replay simparity-behavioral-aws-v1 against this checkout (184/198 passed, 12 mismatched, 2 errored, bootstrap_signal false). Every other ds / ds__ec2 / ds__logs / ds__secretsmanager failure this run LISTS is marked 'OWNED by ... — already filed; skip it' and was skipped; the four checks below carry no ALREADY FILED and no OWNED marker.

=== Cause 1 of 3: DescribeDirectories filtered by the id of a directory this account HELD and deleted is refused HTTP 400 EntityDoesNotExistException instead of answering HTTP 200 with an EMPTY DirectoryDescriptions list. Failing check ids: ds.state-machine-directory-create-active-delete-404, ds.describe-directories-returns-inventory.

AWS: Smithy (services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json) — DescribeDirectories input {DirectoryIds (list; a FILTER over the account's directories), NextToken, Limit @range min 0}; output {DirectoryDescriptions, NextToken}; paginated items=DirectoryDescriptions; errors ClientException(400), EntityDoesNotExistException(400), InvalidNextTokenException(400), InvalidParameterException(400), ServiceException(500). DeleteDirectory input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$}, output {DirectoryId} and no status member, so the END of a teardown is observable ONLY through DescribeDirectories. The model permits EntityDoesNotExistException but says nothing about WHICH ids earn it; for that boundary there is recorded behavior only, and both checks state it as the recorded contract: once a directory this account held has been torn down, the id-filtered read is SERVED — HTTP 200 with DirectoryDescriptions == [] — and only an id the account was never issued is refused, while a MUTATION on the dead id (a second DeleteDirectory) is still refused EntityDoesNotExistException HTTP 400.

Emulator: the id-filtered read of the torn-down directory is answered HTTP 400 EntityDoesNotExistException with the message "Invalid directory ID(s): <ids>. : RequestId: <request-id>" on every attempt. Fixed text of that message: "Invalid directory ID(s): " + the comma-joined unresolved ids from the request + ". : RequestId: " + the response's request id; the ids and request id of any single run are per-run values filling that template, not part of it. ds.state-machine-directory-create-active-delete-404 asserts the read and fails "DescribeDirectories on the deleted directory must answer an empty list (HTTP 200), got EntityDoesNotExistException HTTP 400"; ds.describe-directories-returns-inventory dies on the same read as an unhandled botocore.errorfactory.EntityDoesNotExistException ("An error occurred (EntityDoesNotExistException) when calling the DescribeDirectories operation: Invalid directory ID(s): <id>. : RequestId: <request-id>"). The handler services/.../src/ops/describe_directories.rs resolves every DirectoryIds value against the directories the store holds NOW and refuses the whole request when any one is absent.

Why: a client that deletes a directory and confirms the teardown by re-reading the id — the documented delete-and-wait flow every waiter and reconciliation loop performs — gets a 400 request error where AWS gives a 200 empty page, so the teardown reads as a bad request rather than as "that directory is gone", and a caller cannot distinguish an id it once held (empty page) from one that was never its own (refusal).

Fix: the ds directory-retirement state together with the DirectoryIds filter resolution in the DescribeDirectories handler — the store must remember an id whose directory this account held and deleted and the filter must treat such an id as resolvable-but-absent (contributing no entry, HTTP 200, DirectoryDescriptions == []); an id never issued to the account stays refused with the existing wording, and the modelled Deleting/Deleted stages stay observable.

NOTE: open issue 20261229T133430Z-ds-describedirectories-refuses-a-deleted-directory-id-instead.md describes this same mechanism from the WIRE corpus (fixture ds-managed-ad-forwarder-and-computer-lifecycle#task#17); this replay did NOT mark either behavioral check as owned by it, so it does not carry their replay keys — close them as ONE work item with this cause.

=== Cause 2 of 3: ListSchemaExtensions for a directory this account HELD and deleted is refused HTTP 400 EntityDoesNotExistException instead of answering HTTP 200 with an EMPTY SchemaExtensionsInfo list. Failing check id: ds.e2e-schema-extension-teardown-flow.

AWS: Smithy — ListSchemaExtensions input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$, NextToken, Limit @range min 0}; output {SchemaExtensionsInfo, NextToken}; paginated items=SchemaExtensionsInfo; errors ClientException(400), EntityDoesNotExistException(400), InvalidNextTokenException(400), ServiceException(500). The model does not say which ids earn the refusal — recorded behavior only, and the check records it: after StartSchemaExtension reaches Completed and DeleteDirectory has removed the directory, ListSchemaExtensions(DirectoryId=<that id>) is SERVED HTTP 200 with SchemaExtensionsInfo == [], proving the extension record went away with the directory.

Emulator: the call is answered HTTP 400 EntityDoesNotExistException with the message "Directory: '<directory-id>' does not exist." (observed as botocore.errorfactory.EntityDoesNotExistException "An error occurred (EntityDoesNotExistException) when calling the ListSchemaExtensions operation: Directory: '<id>' does not exist. : RequestId: <request-id>"). Fixed text: "Directory: '" + the requested directory id + "' does not exist."; the id and request id are per-run values. services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/ops/list_schema_extensions.rs refuses the listing whenever store.holds_directory(&input.directory_id) is false, deliberately collapsing "deleted" and "never minted" onto one refusal.

Why: the post-teardown audit a client performs — list the schema extensions of the id it just deleted and assert the records are gone — fails as a 400 request error instead of returning the empty listing, so the client cannot confirm the teardown and cannot tell a retired id from an id that was never its own.

Fix: the same directory-retirement tombstone, consumed by the ListSchemaExtensions handler's existence gate — an id the account once held must list as an empty page (HTTP 200, SchemaExtensionsInfo == [], no NextToken), while an id never issued stays refused with the existing "Directory: '<id>' does not exist." wording.

=== Cause 3 of 3: a Managed Microsoft AD created with CreateMicrosoftAD never presents a settled Stage='Active' to a client that only polls DescribeDirectories, so the whole Active-gated conditional-forwarder body is unreachable. Failing check id: ds.conditional-forwarder-dns-ip-order-preserved.

AWS: Smithy — CreateMicrosoftAD output {DirectoryId @pattern ^d-[0-9a-f]{10}$} and nothing else, so readiness is observable only by polling DescribeDirectories -> DirectoryDescriptions[].Stage; DirectoryStage = [Requested, Creating, Created, Active, Inoperable, Impaired, Restoring, RestoreFailed, Deleting, Deleted, Failed, Updating], with Active the settled create value and StageLastUpdatedDateTime advancing per transition. For the LENGTH of the create walk there is recorded behavior only: the directory leaves Requested, dwells in Creating/Created and SETTLES on Active, so an ordinary bounded poll observes a settled stage. The gated contract: CreateConditionalForwarder(DirectoryId, RemoteDomainName, DnsIpAddrs=[a1,a2,a3] supplied unsorted) answers 200 with an empty body, and DescribeConditionalForwarders returns exactly one ConditionalForwarder whose DnsIpAddrs equals the submitted list element-for-element in the submitted order (IpAddrs is an ordered list with no @uniqueItems).

Emulator: the check is killed at the suite's 60 s per-check ceiling inside the DescribeDirectories readiness poll ("the check timed out: its process outlived its 60s budget and was killed") with no graded assertion reached — every request is answered 200, nothing is refused, the stage simply never becomes an observably settled Active.

Why: a client that provisions a directory as AWS documents (create, poll until Stage settles, then configure) can never get past provisioning, and every Active-gated operation stays unreachable, so the DnsIpAddrs-order contract goes unverified.

Fix: the ds directory-lifecycle state owning the create chain plus the clock/materialisation pass the reporting handlers run before answering — a created directory must settle on Active for an ordinary bounded poll without collapsing the walk to zero length (Requested/Creating stay observable and the stage-gated DirectoryUnavailableException refusals stay reachable).

NOTE: this cause is ALREADY carried by open issue 20261229T095738Z-ds-a-createmicrosoftad-directory-never-presents-a-settled-04ace4.md (its Issue-Trace-Ids names ds.conditional-forwarder-dns-ip-order-preserved) and by the sibling open issues 20261228T225333Z-ds-a-createmicrosoftad-directory-never-becomes-an-observably.md, 20261227T210848Z-ds-a-createmicrosoftad-directory-never-settles-on-stage-697490.md, 20261227T194931Z-ds-the-createmicrosoftad-directory-stage-chain-never-settles.md, 20261227T145711Z-ds-a-createmicrosoftad-directory-never-presents-a-settled.md, 20261226T223823Z-ds-2-causes-the-createmicrosoftad-directory-stage-chain.md. This replay marked the check neither ALREADY FILED nor OWNED, so it is restated here to keep the finding from being lost; close it as ONE work item with those.

Traces: ds.state-machine-directory-create-active-delete-404, ds.describe-directories-returns-inventory (Cause 1); ds.e2e-schema-extension-teardown-flow (Cause 2); ds.conditional-forwarder-dns-ip-order-preserved (Cause 3).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against this checkout: 184/198 passed (92.9%), mismatched 12, errored 2, skipped 0, unloadable 0, bootstrap_signal false. Per-service: ds 155/164 (95%) 9 failed, ds__ec2 20/21 (95%) 1 failed, ds__iam__rds 1/1 ✓, ds__logs 0/1 (0%) 1 failed, ds__rds 3/3 ✓, ds__secretsmanager 4/7 (57%) 3 failed, ds__sns 1/1 ✓.

Cause 1 — failing checks under heading '### ds':
  [mismatch] ds.state-machine-directory-create-active-delete-404
    AssertionError: DescribeDirectories on the deleted directory must answer an empty list (HTTP 200), got EntityDoesNotExistException HTTP 400
  [error] ds.describe-directories-returns-inventory
    botocore.errorfactory.EntityDoesNotExistException: An error occurred (EntityDoesNotExistException) when calling the DescribeDirectories operation: Invalid directory ID(s): d-003ba5fe5a. : RequestId: 00000000-0000-4000-8000-00000000000a
  Expected (recording / check): HTTP 200, body {"DirectoryDescriptions": []} for the id-filtered read of a directory the account held and deleted; a MUTATION on that id (a second DeleteDirectory) still 400 EntityDoesNotExistException.
  Actual (emulator): HTTP 400, error code EntityDoesNotExistException, message "Invalid directory ID(s): <ids>. : RequestId: <request-id>" — fixed text "Invalid directory ID(s): " + comma-joined unresolved request ids + ". : RequestId: " + request id; d-003ba5fe5a and 00000000-0000-4000-8000-00000000000a are this run's per-run values, not requirements.
  Check source (behavioral): ds.describe-directories-returns-inventory asserts 'DescribeDirectories(DirectoryIds=[<id>]) must report an EMPTY list for a directory that existed and was deleted -- ds does not raise for this id, only for one it never issued'.

Cause 2 — failing check under heading '### ds':
  [error] ds.e2e-schema-extension-teardown-flow
    botocore.errorfactory.EntityDoesNotExistException: An error occurred (EntityDoesNotExistException) when calling the ListSchemaExtensions operation: Directory: 'd-003ba5fe5a' does not exist. : RequestId: 00000000-0000-4000-8000-00000000000e
  Expected (recording / check line: remaining = ds.list_schema_extensions(DirectoryId=<id>)['SchemaExtensionsInfo']; assert remaining == []): HTTP 200 with SchemaExtensionsInfo == [].
  Actual (emulator): HTTP 400, error code EntityDoesNotExistException, message "Directory: '<directory-id>' does not exist." — fixed text "Directory: '" + requested id + "' does not exist."
  Code read this run: services/service-com-amazonaws-directoryservice-directoryservice-20150416/src/ops/list_schema_extensions.rs lines 180-194 — `if !store.holds_directory(&input.directory_id)` returns EntityDoesNotExistException via crate::state::no_such_directory(...); the comment states the intent, that the teardown "took the directory's own records with it, and this service keeps no memory of an id it once minted", collapsing deleted and never-minted onto one refusal. Lines 195-233 then project the directory's extensions, so a tombstoned id could legitimately contribute an empty page.

Cause 3 — failing check under heading '### ds':
  [mismatch] ds.conditional-forwarder-dns-ip-order-preserved
    Error: the check timed out: its process outlived its 60s budget and was killed
  The check calls CreateMicrosoftAD(Name=<fqdn>, Password=<strong>, Edition='Standard', VpcSettings={VpcId, SubnetIds=[one available subnet in each of two Managed-AD-capable AZs]}) -> HTTP 200 with a well-formed DirectoryId, then polls DescribeDirectories(DirectoryIds=[<id>]) on a 20 s interval with terminal_ok={'Active'} / terminal_bad={'Failed'} (_wait_directory_stage). A settled Active never becomes observable, so CreateConditionalForwarder / DescribeConditionalForwarders are never reached and the DnsIpAddrs-order assertion is never graded. No status, error-code, message or shape divergence is reported for this check — only the timeout.

Model evidence (smithy_query query='operation', model_path=services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json):
  DescribeDirectories: input {DirectoryIds (list filter), NextToken, Limit @range min 0}; output {DirectoryDescriptions, NextToken}; paginated items=DirectoryDescriptions; errors ClientException(400), EntityDoesNotExistException(400), InvalidNextTokenException(400), InvalidParameterException(400), ServiceException(500).
  ListSchemaExtensions: input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$, NextToken, Limit @range min 0}; output {SchemaExtensionsInfo, NextToken}; paginated items=SchemaExtensionsInfo; errors ClientException(400), EntityDoesNotExistException(400), InvalidNextTokenException(400), ServiceException(500).
  DeleteDirectory: input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$}; output {DirectoryId} — no status member, so teardown completion is observable only through the reads above.

Per-run values (generated directory ids, domain labels, VPC/subnet ids, request ids, timestamps and the harness's own 60 s budget) are not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and point botocore clients for 'sts', 'ec2' and 'ds' at it.
2. Build the substrate: a VPC with one available subnet in each of two Managed-AD-capable Availability Zones.
3. ds.create_microsoft_ad(Name='<label>.example.com', Password='<strong password>', Edition='Standard', VpcSettings={'VpcId': <vpc>, 'SubnetIds': [<subnet-az-a>, <subnet-az-b>]}) -> HTTP 200 with DirectoryId matching ^d-[0-9a-f]{10}$.
4. Cause 3: poll ds.describe_directories(DirectoryIds=[<id>]) on a 20 s interval. Observed: the Stage never becomes a settled 'Active', so an Active-gated scenario is killed at its per-check budget. Expected: it leaves 'Requested', passes through 'Creating'/'Created' and settles on 'Active' with StageLastUpdatedDateTime advancing, without collapsing the walk to zero length (the stage-gated DirectoryUnavailableException refusals must stay reachable).
5. With the directory Active, ds.start_schema_extension(DirectoryId=<id>, CreateSnapshotBeforeSchemaExtension=False, LdifContent=<ldif>, Description='...') and poll ds.list_schema_extensions(DirectoryId=<id>) until the extension reports SchemaExtensionStatus 'Completed'.
6. ds.delete_directory(DirectoryId=<id>) -> HTTP 200, then let the teardown chain run out (Deleting -> Deleted -> the record is removed).
7. Cause 1: ds.describe_directories(DirectoryIds=[<id>]).
   Observed: HTTP 400 EntityDoesNotExistException "Invalid directory ID(s): <id>. : RequestId: <request-id>".
   Expected: HTTP 200 with DirectoryDescriptions == [] (and no NextToken); the unfiltered ds.describe_directories() must also omit the id.
8. Cause 2: ds.list_schema_extensions(DirectoryId=<id>).
   Observed: HTTP 400 EntityDoesNotExistException "Directory: '<id>' does not exist.".
   Expected: HTTP 200 with SchemaExtensionsInfo == [] (and no NextToken).
9. Confirm the boundaries are preserved after the fix: an id the account was NEVER issued is still refused HTTP 400 EntityDoesNotExistException by both reads with their existing wording, and a MUTATION on the dead id (a second ds.delete_directory(DirectoryId=<id>)) is still refused HTTP 400 EntityDoesNotExistException.
10. Re-replay ds.state-machine-directory-create-active-delete-404, ds.describe-directories-returns-inventory, ds.e2e-schema-extension-teardown-flow and ds.conditional-forwarder-dns-ip-order-preserved and confirm all four reach a verdict and pass.
