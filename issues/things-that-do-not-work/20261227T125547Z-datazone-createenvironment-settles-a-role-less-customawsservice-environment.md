Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.data-source-rerun-after-table-drop-keeps-its-inventory-asset datazone.data-source-rerun-imports-only-new-table-and-keeps-existing-asset datazone.data-source-run-on-deleted-glue-database-fails-with-error-type datazone.start-data-source-run-on-disabled-data-source-rejected datazone.subscription-grant-delete-while-grant-pending-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.data-source-rerun-after-table-drop-keeps-its-inventory-asset|_environment#13|AssertionError|assert settled == "DISABLED", f"the environment without a role settled {settled!r}"
Issue-Key: datazone.data-source-rerun-imports-only-new-table-and-keeps-existing-asset|_environment#12|AssertionError|assert settled == "DISABLED", f"the environment without a role settled {settled!r}"
Issue-Key: datazone.data-source-run-on-deleted-glue-database-fails-with-error-type|_environment#12|AssertionError|assert settled == "DISABLED", f"the environment without a role settled {settled!r}"
Issue-Key: datazone.start-data-source-run-on-disabled-data-source-rejected|_environment#11|AssertionError|assert settled == "DISABLED", f"the environment without a role settled {settled!r}"
Issue-Key: datazone.subscription-grant-delete-while-grant-pending-rejected|_environment#11|AssertionError|assert env["status"] == "DISABLED", f"role-less environment settled on {env['status']!r}"
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 8edf91229610821886d431f1b48c4936ec0a647c

# datazone CreateEnvironment settles a role-less CustomAwsService environment on ACTIVE instead of DISABLED, so AssociateEnvironmentRole is never the transition to ACTIVE

> _Note: this issue was identified against the code base at commit `8edf91229610821886d431f1b48c4936ec0a647c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
1 net-new root cause in this service, grounded in 5 failing checks.

Cause 1 of 1: an environment created from the managed CustomAwsService blueprint with NO environment role associated reaches the ACTIVE terminal status immediately, instead of settling DISABLED and only becoming ACTIVE once AssociateEnvironmentRole has supplied the environment role ARN.

AWS: DataZone models the environment lifecycle in `EnvironmentStatus` (Smithy: com.amazonaws.datazone#EnvironmentStatus, values ACTIVE, CREATING, UPDATING, DELETING, CREATE_FAILED, UPDATE_FAILED, DELETE_FAILED, VALIDATION_FAILED, SUSPENDED, DISABLED, EXPIRED, DELETED, INACCESSIBLE). CreateEnvironment (POST /v2/domains/{domainIdentifier}/environments, 201) against a managed CustomAwsService blueprint takes no environment role, and AssociateEnvironmentRole (PUT /v2/domains/{domainIdentifier}/environments/{environmentIdentifier}/roles/{environmentRoleArn}, 200) exists precisely to attach one afterwards. The recordings show the real service moving the environment CREATING -> DISABLED while it has no environment role, and DISABLED -> UPDATING -> ACTIVE only after AssociateEnvironmentRole; GetEnvironment reports that status. The model states only the enum; the DISABLED-until-role-associated transition is recorded behavior only.

Emulator: GetEnvironment reports status 'ACTIVE' as soon as creation settles, with no environment role associated. The checks poll GetEnvironment until the status leaves CREATING/UPDATING and then assert DISABLED, and every one of them fails with `AssertionError: the environment without a role settled 'ACTIVE'` / `AssertionError: role-less environment settled on 'ACTIVE'` (fixed text is the assertion's; the quoted value is the emulator-reported EnvironmentStatus). Because the environment is already ACTIVE, the DISABLED -> ACTIVE transition that AssociateEnvironmentRole is supposed to drive is unobservable, and the whole downstream setup (data sources, data-source runs, subscription grants) is graded against an environment that should not yet be usable.

Why: a client that waits for DISABLED before calling AssociateEnvironmentRole — the documented sequence for a CustomAwsService environment — waits forever against the emulator, and a client that trusts ACTIVE believes a role-less environment is ready to host Glue data sources and subscription targets. Any reconciliation loop keyed on the status transition (DISABLED -> associate role -> ACTIVE) never fires, and no error is surfaced to explain it.

Fix: the DataZone CreateEnvironment handler's post-creation status transition and the environment state machine it writes into state — an environment with no associated environment role must settle DISABLED, and AssociateEnvironmentRole/DisassociateEnvironmentRole must be what moves it to/from ACTIVE (reported by GetEnvironment and ListEnvironments).

Note: open issue 20261227T121157Z-cloudformation-datazone-a-datazone-environment-declared-without-a.md records a related ACTIVE-instead-of-refused symptom, but it is filed against the cloudformation__datazone service for an Environment declared without a manage-access role in a CFN template; these five failures are direct DataZone API calls in the `datazone` service where the blueprint configuration DOES carry a manageAccessRoleArn and the missing piece is the per-environment role. That issue does not cover them.

Traces: datazone.data-source-rerun-after-table-drop-keeps-its-inventory-asset, datazone.data-source-rerun-imports-only-new-table-and-keeps-existing-asset, datazone.data-source-run-on-deleted-glue-database-fails-with-error-type, datazone.start-data-source-run-on-disabled-data-source-rejected, datazone.subscription-grant-delete-while-grant-pending-rejected

## Evidence
datazone.data-source-rerun-after-table-drop-keeps-its-inventory-asset (and data-source-rerun-imports-only-new-table-and-keeps-existing-asset, data-source-run-on-deleted-glue-database-fails-with-error-type, start-data-source-run-on-disabled-data-source-rejected):
  expected: GetEnvironment().status == 'DISABLED' after CreateEnvironment settles with no environment role associated
  actual:   AssertionError: the environment without a role settled 'ACTIVE'

datazone.subscription-grant-delete-while-grant-pending-rejected:
  expected: GetEnvironment().status == 'DISABLED' before AssociateEnvironmentRole
  actual:   AssertionError: role-less environment settled on 'ACTIVE'

In all five, the failure is in the shared `_environment` setup helper at the first settle-assertion, immediately after CreateEnvironment and before AssociateEnvironmentRole is called, so nothing after it in those checks was exercised.

## Steps to Reproduce
1. CreateDomain with a domainExecutionRole; wait for status AVAILABLE.
2. CreateProject in that domain.
3. ListEnvironmentBlueprints(domainIdentifier, managed=true) and take the single blueprint named 'CustomAwsService'.
4. PutEnvironmentBlueprintConfiguration(domainIdentifier, environmentBlueprintIdentifier=<that id>, enabledRegions=[<region>], manageAccessRoleArn=<a role ARN>).
5. CreateEnvironment(domainIdentifier, projectIdentifier, name=<unique>, environmentBlueprintIdentifier=<that id>, environmentAccountIdentifier=<account>, environmentAccountRegion=<region>) — note no environment role is supplied.
6. Poll GetEnvironment(domainIdentifier, identifier) until status leaves CREATING/UPDATING.
   Expected: 'DISABLED'. Actual: 'ACTIVE'.
7. Call AssociateEnvironmentRole(domainIdentifier, environmentIdentifier, environmentRoleArn=<a role ARN>) and poll again: AWS moves DISABLED -> ACTIVE here; the emulator was already ACTIVE, so the transition is unobservable.
