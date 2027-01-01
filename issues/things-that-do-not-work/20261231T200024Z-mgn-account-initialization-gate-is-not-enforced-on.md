Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn.account-initialization-gate-rejected mgn.create-connector-invalid-ssm-instance-id-pattern-rejected mgn.native-replication-agent-protocol-skipped mgn.update-application-fields-persist
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn.account-initialization-gate-rejected|_expect_rejected#4|AssertionError|raise AssertionError(f"the call must be refused on an uninitialized account, got {result!r}")
Issue-Key: mgn.create-connector-invalid-ssm-instance-id-pattern-rejected|run#15|AssertionError|assert good_code == "UninitializedAccountException", (
Issue-Key: mgn.native-replication-agent-protocol-skipped|run#3|AssertionError|raise AssertionError(
Issue-Key: mgn|UpdateApplication|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 7247ea03c5d43f0a839f5dd8402bd99940f61369

# mgn account-initialization gate is not enforced on the served account: gated creates and reads answer 2xx and UpdateApplication answers 404 instead of 400 UninitializedAccountException (2 causes)

> _Note: this issue was identified against the code base at commit `7247ea03c5d43f0a839f5dd8402bd99940f61369`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Two net-new root causes in the mgn (ApplicationMigrationService) crate, both about MGN's account-initialization precondition. Each must be closed separately; re-replay ALL FOUR checks listed in Issue-Trace-Ids before submitting.

Context on prior work (read before fixing, so this is not flipped back): this gate has oscillated between "always refuses" and "never refuses". The resolved issue 20261227T021038Z-mgn-reopens-mgn-account-initialization-gate-still-never-refuses.md reported this same never-refuses direction and is closed, while the still-open 20261231T152433Z-mgn-create-operations-are-refused-with-400-account.md family and 20261231T152606Z-mgn-s3-reopens-...-r2.md report the OPPOSITE direction from the wire corpus. The fix is not "seed the account initialized" nor "refuse everything": it is a real per-account initialization state that InitializeService establishes and that gated handlers consult, so that the account the behavioral corpus is recorded against (one whose execution role cannot create the service-linked role, hence never initialized) refuses, while an account that was successfully initialized does not. Open issue 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md (its Cause 3) describes the InitializeService half of the same model and should be closed together with this one; it does not cover the checks here (its recorded replay keys no longer match them).

Cause 1 of 2: every operation that models UninitializedAccountException admits the call instead of refusing it, so the account gate is unobservable on creates and on reads.
AWS: Smithy (com.amazonaws.mgn#ApplicationMigrationService) models UninitializedAccountException with httpError 400 on CreateApplication, CreateWave, CreateConnector, DescribeSourceServers, DeleteLaunchConfigurationTemplate, ListConnectors and ListApplications (on ListApplications it is the ONLY modeled error), i.e. the account precondition is part of each operation's contract. ListNetworkMigrationDefinitions models only AccessDeniedException (403) and is deliberately NOT gated. Recorded behavior for the wire values: on an account where Application Migration Service was never initialized, each gated call is refused with HTTP 400, error code UninitializedAccountException and message "Account not initialized" — that message is entirely fixed text for this error class, it carries no request- or state-derived values — while the ungated ListNetworkMigrationDefinitions succeeds with a normal items list.
Emulator: the gated calls succeed. CreateApplication answered HTTP 201 with a full Application body (applicationID 'app-…', applicationAggregatedStatus, tags {} — ids/timestamps are per-run values, the divergence is the 201 itself). CreateConnector answered a 201 and minted a connectorID for a well-formed-but-nonexistent ssmInstanceID ('mi-' + 17 digits, which satisfies the SsmInstanceID pattern) where the gate had to refuse one step after field validation — note the malformed-id half of that check is correct today (BadRequestException / "Invalid request body"), so field validation is right and only the gate is missing. DescribeSourceServers answered HTTP 200 with an empty items list on both its bare and filtered shapes instead of refusing. Because each check aborts on its first refused-call assertion, the gate behavior of CreateWave, DeleteLaunchConfigurationTemplate and ListConnectors was never observed in this run but is in the same code path and must be fixed with them.
Why: a client that bootstraps an MGN account (call InitializeService, catch UninitializedAccountException, retry) never sees the gate, so that whole error path is dead against the emulator. Worse, the emulator reports a created application/connector on an account where real MGN creates nothing, so a caller believes it owns resources that cannot exist, and DescribeSourceServers reporting an empty inventory reads as "no servers replicating" rather than "this account is not onboarded".
Fix: the per-account initialization state in the mgn crate plus the gate check at the head of each handler that models UninitializedAccountException (create_application.rs, create_wave.rs, create_connector.rs, describe_source_servers.rs, delete_launch_configuration_template.rs, list_connectors.rs, list_applications.rs and the remaining gated control-plane ops), refusing with 400 / UninitializedAccountException / "Account not initialized" while the account is uninitialized. Leave ListNetworkMigrationDefinitions ungated.
Traces: mgn.account-initialization-gate-rejected, mgn.create-connector-invalid-ssm-instance-id-pattern-rejected, mgn.native-replication-agent-protocol-skipped (this one expects the gate refusal on bare and filtered DescribeSourceServers; it only fell through into its "no actively replicating source server" branch because the emulator answered 200).

Cause 2 of 2: the account gate does not take precedence over the not-found check on id-bearing operations.
AWS: Smithy models UpdateApplication's errors as ConflictException (409), ResourceNotFoundException (404) and UninitializedAccountException (400); DeleteLaunchConfigurationTemplate likewise models ResourceNotFoundException (404) and UninitializedAccountException (400). Recorded behavior: on an uninitialized account, an id-bearing call for an id that was never created is refused with HTTP 400 UninitializedAccountException "Account not initialized" — the account-level precondition is evaluated BEFORE the resource lookup, so the 404 never surfaces. The message is fixed text with no variable part.
Emulator: UpdateApplication(applicationID='app-00000000000000000') answered error code ResourceNotFoundException (404) — the lookup ran and the gate did not. Replay detail: "UpdateApplication on an uninitialized account must raise UninitializedAccountException even for a nonexistent id, got 'ResourceNotFoundException'". The ListApplications half of the same check was never reached.
Why: the two refusals mean opposite things to a client — 404 says "this id does not exist, your other ids are fine", 400 UninitializedAccountException says "nothing in this account exists yet, onboard it first". Getting the 404 sends error handling down a delete-and-recreate path on an account where no create can ever succeed.
Fix: order the gate check ahead of the resource lookup in the id-bearing handlers (update_application.rs, delete_launch_configuration_template.rs and the other gated ops that also model ResourceNotFoundException), so an uninitialized account answers 400 UninitializedAccountException regardless of whether the id resolves.
Traces: mgn.update-application-fields-persist.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service mgn: 36/43 passed; 4 of the 7 failures are these (the other 3 are marked OWNED by existing issues).

[mismatch] mgn.account-initialization-gate-rejected
  AssertionError: the call must be refused on an uninitialized account, got {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'applicationID': 'app-…', 'arn': 'arn:aws:mgn:<region>:<account>:application/app-…', 'name': 'sim2real-mgn-gate-app-…', 'applicationAggregatedStatus': {...}, 'tags': {}}
  Expected (recorded AWS): HTTP 400, Error.Code 'UninitializedAccountException', Error.Message 'Account not initialized' (fixed text) for CreateApplication, CreateWave, DescribeSourceServers and DeleteLaunchConfigurationTemplate; the ungated ListNetworkMigrationDefinitions succeeds with an items list (it did succeed — the positive control rules out broken credentials).
  Actual (emulator):       CreateApplication -> HTTP 201 Application body. Later assertions unreached.

[mismatch] mgn.create-connector-invalid-ssm-instance-id-pattern-rejected
  AssertionError: a well-formed but nonexistent ssmInstanceID must clear field validation and fail one step later on the account-initialization gate, got None (connectorID='connector-…')
  Expected (recorded AWS): CreateConnector(name=…, ssmInstanceID='mi-00000000000000000') -> 400 UninitializedAccountException 'Account not initialized'; ListConnectors -> the same refusal.
  Actual (emulator):       HTTP 201 with a minted connectorID, no error. (The malformed-ssmInstanceID half passed: BadRequestException / 'Invalid request body'.)

[mismatch] mgn.native-replication-agent-protocol-skipped
  AssertionError: … DescribeSourceServers found no source server with an active dataReplicationState in this account …
  Expected (recorded AWS): DescribeSourceServers (bare AND filters={'isArchived': False}) -> 400 UninitializedAccountException 'Account not initialized', at which point the check completes.
  Actual (emulator):       HTTP 200 with items == [] on every page, so the check fell through to its no-active-server branch.

[mismatch] mgn.update-application-fields-persist
  AssertionError: UpdateApplication on an uninitialized account must raise UninitializedAccountException even for a nonexistent id, got 'ResourceNotFoundException'
  Expected (recorded AWS): UpdateApplication(applicationID='app-00000000000000000', name=…) -> 400 UninitializedAccountException 'Account not initialized'; ListApplications -> the same refusal.
  Actual (emulator):       404 ResourceNotFoundException; the ListApplications assertion was never reached.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json):
  CreateApplication: POST /CreateApplication, success 201; errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400).
  CreateWave: POST /CreateWave, success 201; errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400).
  CreateConnector: POST /CreateConnector, success 201; errors UninitializedAccountException(400), ValidationException(400); ssmInstanceID @pattern (^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$), @length 19..20, required.
  DescribeSourceServers: POST /DescribeSourceServers, 200; errors UninitializedAccountException(400), ValidationException(400).
  DeleteLaunchConfigurationTemplate: POST, 204; errors ConflictException(409), ResourceNotFoundException(404), UninitializedAccountException(400).
  UpdateApplication: POST /UpdateApplication, 200; errors ConflictException(409), ResourceNotFoundException(404), UninitializedAccountException(400).
  ListApplications: errors [UninitializedAccountException(400)] only.  ListConnectors: UninitializedAccountException(400), ValidationException(400).
  ListNetworkMigrationDefinitions: errors [AccessDeniedException(403)] only — not gated.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay the behavioral suite simparity-behavioral-aws-v1, or just the four checks below.
3. mgn.account-initialization-gate-rejected: call ListNetworkMigrationDefinitions (must succeed), then CreateApplication, CreateWave, DescribeSourceServers and DeleteLaunchConfigurationTemplate(launchConfigurationTemplateID='lct-00000000000000000'). CreateApplication answers 201 instead of 400 UninitializedAccountException 'Account not initialized'.
4. mgn.create-connector-invalid-ssm-instance-id-pattern-rejected: call CreateConnector with ssmInstanceID='not-a-valid-ssm-instance-id' (correctly refused today), then with ssmInstanceID='mi-'+'0'*17. The second answers 201 with a connectorID instead of the account-gate refusal; ListConnectors likewise succeeds.
5. mgn.native-replication-agent-protocol-skipped: call DescribeSourceServers bare and with filters={'isArchived': False}. Both answer 200/empty instead of the gate refusal.
6. mgn.update-application-fields-persist: call UpdateApplication(applicationID='app-00000000000000000', name='unreachable'). It answers 404 ResourceNotFoundException instead of 400 UninitializedAccountException; then ListApplications, which must also be refused by the gate.
7. Re-replay mgn.account-initialization-gate-rejected, mgn.create-connector-invalid-ssm-instance-id-pattern-rejected, mgn.native-replication-agent-protocol-skipped and mgn.update-application-fields-persist after the fix; ALL FOUR must pass, and the previously passing mgn checks (36/43) must not regress into the opposite, always-refusing failure mode reported by the open 20261231T152433Z-mgn-* issues.
