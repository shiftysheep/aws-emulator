Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-license-version-stale-source-refused
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-license-version-stale-source-refused
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|GetLicense|2xx->2xx|$.License.Entitlements[*].MaxCount
Issue-Key: license-manager|GetLicense|2xx->2xx|$.License.Version
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: d187cd762d4e36d5493388cdb91e1009fda10cd0

# license-manager keeps no license version history, so GetLicense reports the first version after a version was created

> _Note: this issue was identified against the code base at commit `d187cd762d4e36d5493388cdb91e1009fda10cd0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLicense

## Description
Cause 1 of 1: after a license version has been created, GetLicense still reports the body and version number of the FIRST version (fixture license-manager-license-version-stale-source-refused, step task#3).
AWS: Smithy: CreateLicenseVersion takes the license ARN plus the full license body (LicenseName, Issuer, HomeRegion, Validity, Entitlements, ConsumptionConfiguration, Status, ClientToken) and an optional SourceVersion, and returns the NEW Version; License.Version and License.Entitlements are then read off that new version, and a CreateLicenseVersion naming a stale SourceVersion is refused (ConflictException). The recording shows GetLicense, taken after the version-creating call succeeded, reporting $.License.Version '2' and $.License.Entitlements[0].MaxCount 9 — the values the version carried, not the ones the license was minted with.
Emulator: GetLicense answers 200 but reports $.License.Version '1' and $.License.Entitlements[0].MaxCount 4 — the record as CreateLicense minted it. The stored license carries a single `version` field (crate::state::StoredLicense.version, seeded from FIRST_LICENSE_VERSION) and no version history, and CreateLicenseVersion is still the scaffold stub, so nothing ever advances the record. The version-creating step in this same fixture is therefore blocked as unimplemented and is covered by that stub's own filed issue; what is filed HERE is the state gap GetLicense exposes — a license that can only ever report its first version, and a stale-SourceVersion refusal that can never be reached.
Why: a client that creates a license version and then reads the license back silently gets the pre-update entitlements and version number — it believes its update landed while every subsequent checkout, grant or read is made against stale entitlement counts. This is a wrong successful answer, not a refusal, so nothing tells the client it is reading stale state.
Fix: the license store's state (a license needs a version history keyed by version number, with the current version advancing when a version is created) plus the CreateLicenseVersion handler that writes it and the SourceVersion conflict check it gates; GetLicense then selects by the requested Version rather than refusing anything but the current one.
Traces: license-manager-license-version-stale-source-refused#task#3.

## Evidence
Fixture license-manager-license-version-stale-source-refused, step task#3, GetLicense, expected 200 / actual 200:
  $.License.Version: expected '2', got '1'
  $.License.Entitlements[0].MaxCount: expected 9, got 4
  (The numbers 9/4 and the version strings are this fixture's values; the requirement is that GetLicense reports the body and version number of the latest created version.)
Model: smithy_query operation=CreateLicenseVersion — input carries SourceVersion + the full body, output carries Version; errors include ConflictException (409) and ResourceNotFoundException (400). GetLicense output License carries Version and Entitlements.
Code: services/service-com-amazonaws-licensemanager-awslicensemanager/src/ops/create_license_version.rs lines 183-197 — handle() returns crate::scaffolded::Scaffolded::not_implemented("CreateLicenseVersion"); src/ops/create_license.rs line 234 seeds StoredLicense.version from crate::state::FIRST_LICENSE_VERSION and src/ops/get_license.rs lines 174-189 refuse any Version other than license.current_version(), so the record has exactly one version for its whole life.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture license-manager-license-version-stale-source-refused through step task#3: CreateLicense (entitlement MaxCount 4), CreateLicenseVersion raising that entitlement's MaxCount to 9, then GetLicense on the license ARN.
3. Observe $.License.Version = '1' and $.License.Entitlements[0].MaxCount = 4 instead of '2' and 9; the later step that must refuse a stale SourceVersion cannot be reached at all.
