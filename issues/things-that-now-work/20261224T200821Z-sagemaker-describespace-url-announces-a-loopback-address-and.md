Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-space-describe-list-delete
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-space-describe-list-delete sagemaker-space-settings-update user-profile-update-execution-role
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeSpace|2xx->2xx|$.Url
Issue-Key: sagemaker|DescribeUserProfile|2xx->2xx|$.UserSettings
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 621213a79b94dcf00d433df92297da3bca31286c

# sagemaker: DescribeSpace Url announces a loopback address and DescribeUserProfile invents UserSettings

> _Note: this issue was identified against the code base at commit `621213a79b94dcf00d433df92297da3bca31286c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSpace

## Description
Two Studio describe handlers project emulator-internal values into their responses instead of what AWS returns: one announces an address the emulator is not reached on, the other synthesizes an input-only setting the caller never set. 2 causes.

Cause 1 of 2 — DescribeSpace.Url is a loopback URL on a port the emulator does not serve (fixture sagemaker-space-describe-list-delete, step task#9; same cluster also sagemaker-space-settings-update#task#9, #task#12, #task#14).
AWS: Smithy: sagemaker DescribeSpace -> DescribeSpaceResponse.Url (target String1024, @length 0..1024); the model does not constrain its form, so recorded behavior only: AWS returns the Studio URL for the space on the service's own Studio host for the domain and region (a public sagemaker.aws Studio endpoint derived from the DomainId and region), i.e. an address a client can actually reach. The host/port are environment-specific and are not themselves the requirement; the requirement is that the Url names the address the service is reached on.
Emulator: returns a Url pointing at the loopback interface with an emulator-internal port — 'https://127.0.0.1:34569/_aws/sagemaker/domain/<domain-id>/studio/space/<space-name>' — which is neither the data listener the emulator is reached on nor any Studio host (reported as host_not_own / value_mismatch on $.Url, status 200 both sides).
Why: a client that follows the Url (opens the space, or hands the URL to a browser or a downstream service) is sent to an address that does not answer. Because the field is otherwise well-formed, the failure appears only at connect time, far from the API call that produced it, and anything outside the emulator's own host can never reach it at all.
Fix: the DescribeSpace handler's response projection (and whatever endpoint/host helper it shares with the other Studio URL producers) must build the Url from the address the emulator is actually served on for this request, not from a hardcoded loopback host and port.
Traces: sagemaker-space-describe-list-delete#task#9, sagemaker-space-settings-update#task#9, sagemaker-space-settings-update#task#12, sagemaker-space-settings-update#task#14.

Cause 2 of 2 — DescribeUserProfile returns a synthesized UserSettings with a default AutoMountHomeEFS (fixture user-profile-update-execution-role, step task#12).
AWS: Smithy: sagemaker DescribeUserProfile -> DescribeUserProfileResponse.UserSettings: UserSettings (an optional member). UserSettings.AutoMountHomeEFS is documented as a caller-supplied setting ("Indicates whether auto-mounting of an EFS volume is supported for the user profile. The DefaultAsDomain value is only supported for user profiles..."), i.e. an input the caller states — the model gives it no default. Recorded behavior: for a user profile whose UserSettings were never set (here, after an UpdateUserProfile that changed only the execution role), AWS omits UserSettings from the response entirely; status 200.
Emulator: answers 200 but includes UserSettings: {"AutoMountHomeEFS": "DefaultAsDomain"} — a member the caller never supplied, reported as unexpected_present on $.UserSettings.
Why: a client that treats the presence of UserSettings as "this profile has explicit settings" — read-modify-write of a profile, or a diff against the configuration it applied — sees a setting it did not set and writes it back as if it were intended, pinning AutoMountHomeEFS on the profile. Absence and an emulator-invented default are not interchangeable.
Fix: the DescribeUserProfile handler's response projection / the user-profile state — emit UserSettings only when the create/update path stored settings for the profile, and never default unset members into the describe output.
Traces: user-profile-update-execution-role#task#12.

## Evidence
Cause 1 — DescribeSpace, expected 200 / got 200: "$.Url: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:34569/_aws/sagemaker/domain/d-<id>/studio/space/<space-name>')", flagged as a host the emulator does not own/serve. Expected: a Url on the address the service is reached on. Actual: loopback host 127.0.0.1 with an emulator-internal port. Cluster covers 4 steps across 2 fixtures.
Cause 2 — DescribeUserProfile, expected 200 / got 200: "$.UserSettings: unexpected_present (expected None, got {'AutoMountHomeEFS': 'DefaultAsDomain'})". Expected: no UserSettings member at all. Actual: UserSettings present carrying an unset member defaulted to DefaultAsDomain.

## Steps to Reproduce
1. Replay fixture sagemaker-space-describe-list-delete; at step task#9 call sagemaker DescribeSpace for the created space and read $.Url — the emulator returns an https URL on 127.0.0.1 with an internal port instead of the address it serves. The same divergence recurs at sagemaker-space-settings-update#task#9, #task#12 and #task#14.
2. Replay fixture user-profile-update-execution-role; at step task#12 call sagemaker DescribeUserProfile for a profile created without UserSettings and updated only in its execution role — the emulator returns UserSettings {"AutoMountHomeEFS": "DefaultAsDomain"} where AWS omits the member.
3. Re-replay sagemaker-space-describe-list-delete#task#9 and user-profile-update-execution-role#task#12 after the fix.
