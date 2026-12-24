Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__s3.codebuild-report-group-exports-the-raw-test-results-to-s3-through-the-service-role codebuild__s3.codebuild-report-group-s3-export-writes-raw-results-while-no-export-writes-none codebuild__s3.codebuild-zip-report-export-through-a-path-scoped-service-role-holds-the-raw-file codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path codebuild__s3.codebuild-report-export-to-a-bucket-the-service-role-cannot-write-is-blocked codebuild__s3.codebuild-minimal-project-stores-its-s3-artifact-under-the-project-name codebuild__s3.codebuild-s3-cache-key-with-other-paths-is-a-distinct-cache-version codebuild__s3.codebuild-start-build-idempotency-token-over-64-characters-rejected codebuild__s3.secondary-source-without-source-identifier-rejected codebuild__s3.update-project-badge-on-s3-source-rejected codebuild__s3.secondary-source-versions-pin-each-secondary-by-its-source-identifier
Issue-Key: codebuild__s3.codebuild-report-group-exports-the-raw-test-results-to-s3-through-the-service-role|run#26|KeyError|dest = report["exportConfig"]["s3Destination"]
Issue-Key: codebuild__s3.codebuild-report-group-s3-export-writes-raw-results-while-no-export-writes-none|run#22|KeyError|dest["packaging"]) == ("S3", bucket, "raw", "NONE"), f"S3 group read back {dest!r}"
Issue-Key: codebuild__s3.codebuild-zip-report-export-through-a-path-scoped-service-role-holds-the-raw-file|run#42|AssertionError|assert keys == [key], f"bucket holds {sorted(keys)!r}; expected the one archive {key!r}"
Issue-Key: codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path|_denial#25|AssertionError|assert len(upload) == 1 and upload[0].get("phaseStatus") == "FAILED", (
Issue-Key: codebuild__s3.codebuild-report-export-to-a-bucket-the-service-role-cannot-write-is-blocked|run#22|AssertionError|assert (first["buildStatus"], upload.get("phaseStatus"), status_codes) == (
Issue-Key: codebuild__s3.codebuild-minimal-project-stores-its-s3-artifact-under-the-project-name|run#24|AssertionError|assert (art["type"], art["location"], art.get("name"), art.get("namespaceType"),
Issue-Key: codebuild__s3.codebuild-s3-cache-key-with-other-paths-is-a-distinct-cache-version|run#14|AssertionError|assert other_paths == "empty", (
Issue-Key: codebuild__s3.codebuild-start-build-idempotency-token-over-64-characters-rejected|_refusal#22|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {result!r}")
Issue-Key: codebuild__s3.secondary-source-without-source-identifier-rejected|_refusal#25|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: codebuild__s3.update-project-badge-on-s3-source-rejected|_refusal#23|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: codebuild__s3.secondary-source-versions-pin-each-secondary-by-its-source-identifier|run#37|AssertionError|assert build["buildStatus"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.s3#AmazonS3
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# codebuild__s3: report-group export configuration, report export to S3, service-role write authorization, artifact defaults, S3 cache versioning, idempotency-token and secondary-source validation all diverge (9 causes)

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReportGroup

## Description
Nine independent causes, all grounded in failing behavioral checks under the codebuild__s3 heading. The open issues 20261029T204615Z-codebuild-s3-builds-fault-at-provisioning-so-declared.md and 20261029T072224Z-codebuild-s3-concurrently-started-builds-all-fault-in.md describe older build-execution symptoms in this service and carry none of the replay keys below.

9 causes.

Cause 1 of 9: a report group's exportConfig is absent from reads.
AWS: Smithy: ReportGroup.exportConfig -> ReportExportConfig {exportConfigType (S3|NO_EXPORT), s3Destination -> S3ReportExportConfig {bucket, bucketOwner, path, packaging, encryptionKey, encryptionDisabled}}. Recorded behavior — CreateReportGroup/BatchGetReportGroups return exportConfig with exportConfigType and, for S3, a fully populated s3Destination (packaging defaulting to NONE when unspecified).
Emulator: the report group read back has no exportConfig member at all (KeyError 'exportConfig'), and where an s3Destination is served it omits packaging (KeyError 'packaging').
Why: a client cannot discover where a report group exports to, nor whether it exports at all, so no export-dependent flow can be configured or verified.
Fix: the report-group state and the ReportGroup serializer (exportConfig/s3Destination projection and its NONE packaging default).
Traces: codebuild__s3.codebuild-report-group-exports-the-raw-test-results-to-s3-through-the-service-role, codebuild__s3.codebuild-report-group-s3-export-writes-raw-results-while-no-export-writes-none.

Cause 2 of 9: nothing is written to the export bucket for a ZIP-packaged report export.
AWS: recorded behavior — when a report group exports with packaging ZIP, the build writes exactly one archive under <path>/<reportGroupName>/<reportType>/<report-id>/<reportGroupName>-raw in the export bucket, through the project's service role.
Emulator: the bucket holds [] after the build — no export object is created.
Fix: the report-export step of the build runtime (S3 write of the raw results).
Traces: codebuild__s3.codebuild-zip-report-export-through-a-path-scoped-service-role-holds-the-raw-file.

Cause 3 of 9: a report export the service role may not write is reported as succeeded.
AWS: recorded behavior — when the project's service role lacks s3:PutObject on the export path (or on one of two export buckets), the build's UPLOAD_ARTIFACTS phase FAILS with a phase context naming the denied write and the build does not end SUCCEEDED.
Emulator: UPLOAD_ARTIFACTS is SUCCEEDED with an empty context ({'statusCode': '', 'message': ''}) and the build ends SUCCEEDED, so an authorization failure is indistinguishable from a clean export.
Why: a permissions regression in a build role is silently invisible; CI believes its reports were exported.
Fix: the report-export step — authorize the write against the service role's policy and fail UPLOAD_ARTIFACTS when it is denied.
Traces: codebuild__s3.codebuild-report-export-rejected-without-service-role-s3-write-on-the-group-path, codebuild__s3.codebuild-report-export-to-a-bucket-the-service-role-cannot-write-is-blocked.

Cause 4 of 9: a minimal project's S3 artifact defaults are wrong.
AWS: Smithy: ProjectArtifacts documents namespaceType NONE and packaging NONE as the defaults when unspecified; recorded behavior — a project created with artifacts {type: S3, location: <bucket>} and no name reads back name = the project's name, namespaceType NONE and packaging NONE.
Emulator: the artifacts block reads {'type': 'S3', 'location': <bucket>, 'name': <a different generated name>, 'packaging': 'NONE', 'encryptionDisabled': False} — namespaceType is missing entirely and name is not the project name.
Fix: CreateProject artifact defaulting and the Project serializer.
Traces: codebuild__s3.codebuild-minimal-project-stores-its-s3-artifact-under-the-project-name.

Cause 5 of 9: an S3 cache's version ignores the cache paths.
AWS: recorded behavior — a project's S3 cache is keyed by its location AND the cache paths declared in the buildspec, so a build with the same cache key but different paths does NOT restore the earlier build's cache.
Emulator: the second build restores the first build's cache entry, so the two distinct cache versions are conflated.
Why: a build can be served a cache it must not see, which is both a correctness and a cross-project isolation problem.
Fix: the cache-version computation in the build runtime (include the declared paths).
Traces: codebuild__s3.codebuild-s3-cache-key-with-other-paths-is-a-distinct-cache-version.

Cause 6 of 9: StartBuild accepts an idempotencyToken over 64 characters.
AWS: Smithy: StartBuild.idempotencyToken -> String (unconstrained in the model); the ceiling is recorded behavior — 400 / InvalidInputException / fixed message "Max idempotency token length is 64", with no build started.
Emulator: 200 and a build id is returned. (The same defect is filed for the codebuild heading from codebuild.start-build-idempotency-token-over-64-characters-rejected; this check is its codebuild__s3 spelling and must be re-replayed here.)
Fix: StartBuild input validation (idempotencyToken length).
Traces: codebuild__s3.codebuild-start-build-idempotency-token-over-64-characters-rejected.

Cause 7 of 9: a secondarySources entry with no sourceIdentifier is accepted.
AWS: Smithy: CreateProject.secondarySources -> ProjectSources @length 0..12 of ProjectSource, whose sourceIdentifier is optional in the model; its necessity for secondary sources is recorded behavior — 400 / InvalidInputException / fixed message "Invalid input: sourceIdentifier is required for secondary sources", and the refused create leaves no project (BatchGetProjects returns ([], [name])).
Emulator: 200, creating a project whose secondarySources entry has no sourceIdentifier, so CODEBUILD_SRC_DIR_<id> can never be formed for it.
Fix: CreateProject/UpdateProject secondary-source validation.
Traces: codebuild__s3.secondary-source-without-source-identifier-rejected.

Cause 8 of 9: UpdateProject enables a build badge on an S3-source project.
AWS: Smithy: UpdateProject.badgeEnabled -> WrapperBoolean; the source-type restriction is recorded behavior — 400 / InvalidInputException / fixed message "Build badges are not supported for S3 source", and the project keeps badge.badgeEnabled false.
Emulator: 200 and the project reads back badge {'badgeEnabled': True} on an S3 source, so a badge URL is advertised for a project that can have none.
Fix: UpdateProject validation (badge vs source type).
Traces: codebuild__s3.update-project-badge-on-s3-source-rejected.

Cause 9 of 9: a build pinned to secondary source versions FAILS in its BUILD phase.
AWS: recorded behavior — a project whose secondarySourceVersions pin each secondary source by its sourceIdentifier runs to SUCCEEDED, with the pinned content visible to the buildspec under CODEBUILD_SRC_DIR_<identifier>.
Emulator: the phases run SUBMITTED..PRE_BUILD SUCCEEDED, then BUILD FAILED (POST_BUILD/UPLOAD_ARTIFACTS/FINALIZING still SUCCEEDED), so the pinned secondary content is not present for the commands that read it.
Fix: the build runtime's secondary-source checkout (per-identifier source version resolution and directory layout).
Traces: codebuild__s3.secondary-source-versions-pin-each-secondary-by-its-source-identifier.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild__s3, 12/23 passed — 11 failures across the 9 causes:
- KeyError: 'exportConfig' (report-group read) and KeyError: 'packaging' (s3Destination read).
- "bucket holds []; expected the one archive 'zipped-results/<group>/TEST/<group>-<id>/<group>-raw'".
- "UPLOAD_ARTIFACTS was [{'phaseType': 'UPLOAD_ARTIFACTS', 'phaseStatus': 'SUCCEEDED', ... 'contexts': [{'statusCode': '', 'message': ''}]}]; expected it FAILED on the withheld export"; "with one export bucket denied the build ended 'SUCCEEDED', UPLOAD_ARTIFACTS 'SUCCEEDED' ['']".
- "artifact defaults were {'type': 'S3', 'location': ..., 'name': ..., 'packaging': 'NONE', 'encryptionDisabled': False}; expected name=project, namespaceType and packaging NONE".
- "a build with the same key but other cache paths restored 'alpha:seed-b515c59398a8'".
- "the call was expected to be refused but answered 'sim2real-xsvc-cbidem-bca209116618:1dd2804f-...'".
- "the request was expected to be refused but returned {... 'secondarySources': [{'type': 'S3', 'location': ...}] ...}" (no sourceIdentifier); the check asserts ('InvalidInputException', 'Invalid input: sourceIdentifier is required for secondary sources').
- "the call was expected to be refused but succeeded: {... 'badge': {'badgeEnabled': True} ...}"; the check asserts ('InvalidInputException', 'Build badges are not supported for S3 source').
- "the project-pinned build ended 'FAILED'; phases [... ('PRE_BUILD', 'SUCCEEDED'), ('BUILD', 'FAILED'), ...]".
Model evidence: smithy_query shapes ReportGroup / ReportExportConfig / S3ReportExportConfig (packaging documented as defaulting to NONE), ProjectArtifacts (namespaceType/packaging NONE defaults), and operation CreateProject (secondarySources -> ProjectSources @length 0..12, InvalidInputException httpError 400), StartBuild.idempotencyToken -> String.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateReportGroup with exportConfig {exportConfigType: 'S3', s3Destination: {bucket, path: 'raw'}} and read it back with BatchGetReportGroups — exportConfig is absent, and where present s3Destination has no packaging (cause 1).
3. Run a build that writes that group's report with packaging ZIP and list the bucket — empty (cause 2).
4. Withhold s3:PutObject on the export path from the project's service role and run the build — UPLOAD_ARTIFACTS still SUCCEEDED (cause 3).
5. CreateProject with artifacts {type:'S3', location:<bucket>} only and BatchGetProjects — name is not the project name and namespaceType is missing (cause 4).
6. Run two builds with the same S3 cache location but different buildspec cache paths — the second restores the first's cache (cause 5).
7. StartBuild with a 65-character idempotencyToken (cause 6); CreateProject with a secondarySources entry lacking sourceIdentifier (cause 7); UpdateProject badgeEnabled=True on an S3-source project (cause 8) — all accepted.
8. Run a build pinned with secondarySourceVersions per identifier — BUILD fails (cause 9).
9. Re-replay the eleven check ids in trace_ids.
