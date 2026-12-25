Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.notebook-update-then-delete-removes-access
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.notebook-update-then-delete-removes-access|run#24|AssertionError|assert unknown == want, f"{op} of an id no notebook had answered {unknown!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: faa9da76cae0b0257f2e2a1e8fb8e6415b321c98

# datazone: GetNotebook/UpdateNotebook on a notebook id the domain does not hold answer 404 ResourceNotFoundException "Notebook not found" instead of AWS's 403 AccessDeniedException "User is not authorized to perform <Op>"

> _Note: this issue was identified against the code base at commit `faa9da76cae0b0257f2e2a1e8fb8e6415b321c98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNotebook

## Description
1 net-new root cause.

Cause 1 of 1: a notebook identifier that the addressed domain holds no notebook for — one never minted, or one a prior DeleteNotebook removed — is refused by the emulator as a resource miss instead of as an authorization refusal. Failing check id: datazone.notebook-update-then-delete-removes-access.

AWS:      DataZone does not disclose the existence of a notebook to a caller that holds no permission on it, and a permission is granted per notebook, so an identifier that resolves to no notebook of the domain grants the caller nothing. The recorded behaviour for both reads and mutations of such an id is HTTP 403 `AccessDeniedException` with the message `User is not authorized to perform <OperationName>` — fixed text `User is not authorized to perform ` followed by the name of the operation being called (`GetNotebook`, `UpdateNotebook`), and nothing taken from the request: no domain id, no notebook id, no name. The Smithy model admits exactly this: `GetNotebook` errors = AccessDeniedException (403), InternalServerException (500), ResourceNotFoundException (404), ThrottlingException (429), ValidationException (400), UnauthorizedException (401); `UpdateNotebook` adds ConflictException (409). Both AccessDeniedException and ResourceNotFoundException are modeled, so the model does not pick between them — the recording does, and it picks AccessDeniedException. A deleted notebook id and an id no notebook ever had are indistinguishable to the client: the SAME code and the SAME message. Recorded behaviour only for which of the two modeled errors applies.

Emulator: `GetNotebook` of an id the domain holds no notebook for answers HTTP 404 `ResourceNotFoundException` with message `Notebook not found`. `UpdateNotebook` takes the same path. The emulator already produces AWS's wording for the neighbouring case — when the caller holds nothing on the DOMAIN it answers `AccessDeniedException` built from `not_permitted_message(Self::NAME)`, which yields exactly `User is not authorized to perform GetNotebook` — but once the domain resolves, the per-notebook lookup miss falls through to a not-found refusal rather than reusing that refusal. So the emulator hides the existence of a notebook only at domain granularity, never at notebook granularity.

Why:     a client is told, with an authoritative 404, that a notebook does not exist — on an id it may have no right to ask about at all. That inverts DataZone's disclosure contract: existence becomes probeable, so a caller can enumerate which notebook ids are real in a domain it can address. It also breaks error handling in both directions: code that catches `AccessDeniedException` to detect "gone or never mine" (the pattern AWS's identical code/message for deleted and never-existing ids forces clients into) sees an uncaught `ResourceNotFoundException` and crashes, while code that retries or re-authenticates on 403 never fires. A delete-then-read sequence, the normal way to confirm a notebook was removed, diverges on both the status (404 vs 403) and the code.

Fix:     in the GetNotebook handler's notebook lookup and in UpdateNotebook's, a notebook identifier the live domain holds no entry for must be refused through the same authorization refusal the domain-level check already raises — the modeled `AccessDeniedException` carrying `not_permitted_message(<OperationName>)` — not through `ResourceKind::Notebook.not_found_message()`. The domain-level miss (an identifier serving no domain at all) is unchanged. Apply it uniformly so the deleted-id and never-existed-id paths are identical, which is what the check asserts after DeleteNotebook.

Traces:  datazone.notebook-update-then-delete-removes-access asserts `(code, message) == ("AccessDeniedException", "User is not authorized to perform GetNotebook")` for an unknown id and the same for a deleted id, then repeats it for `UpdateNotebook`; it fails on the first of those four. Handler: services/service-com-amazonaws-datazone-datazone/src/ops/get_notebook.rs lines 190-212 (domain-level AccessDenied at 190-197, notebook-level ResourceNotFound at 206-212) and the corresponding lookup in services/service-com-amazonaws-datazone-datazone/src/ops/update_notebook.rs.

## Evidence
Check datazone.notebook-update-then-delete-removes-access, assertion at check_datazone_notebook_update_then_delete_removes_access.py line 79:

  AssertionError: GetNotebook of an id no notebook had answered ('ResourceNotFoundException', 'Notebook not found'), expected ('AccessDeniedException', 'User is not authorized to perform GetNotebook')

Expected (AWS): HTTP 403, code `AccessDeniedException`, message `User is not authorized to perform GetNotebook` (fixed text `User is not authorized to perform ` + the operation name; no request or state values interpolated).
Actual (emulator): HTTP 404, code `ResourceNotFoundException`, message `Notebook not found`.

The same expectation applies to the deleted notebook id and to `UpdateNotebook` (`User is not authorized to perform UpdateNotebook`); the check fails before reaching those, but they share the one lookup path.

The emulator's own domain-level branch already emits AWS's wording via `crate::state::not_permitted_message(Self::NAME)` (get_notebook.rs:190-197), so the correct message text is present in the service and merely not reached for a per-notebook miss (get_notebook.rs:206-212).

## Steps to Reproduce
1. CreateDomain with a DataZone-assumable execution role; wait for status AVAILABLE. CreateProject in it.
2. CreateNotebook in that project; note its id.
3. Call GetNotebook with domainIdentifier = that domain and identifier = a 14-char id no notebook was ever minted with (e.g. the first 14 hex chars of a sha256).
   Expected: HTTP 403 AccessDeniedException, message "User is not authorized to perform GetNotebook".
   Actual:   HTTP 404 ResourceNotFoundException, message "Notebook not found".
4. Call UpdateNotebook with the same unknown identifier and any name.
   Expected: HTTP 403 AccessDeniedException, message "User is not authorized to perform UpdateNotebook".
5. DeleteNotebook the notebook from step 2, then repeat steps 3 and 4 with ITS id: both must answer the identical 403/AccessDeniedException code and message as the never-existing id.
