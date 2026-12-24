Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-describe-reserved-nodes-oversized-filters
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-describe-reserved-nodes-oversized-filters redshift-delete-authentication-profile-name-edges redshift-describe-authentication-profile-name-length-edge redshift-describe-authentication-profile-name-pattern-edge redshift-node-configuration-action-type-enum-edge redshift-describe-cluster-db-revisions-identifier-and-marker-edges redshift-describe-orderable-options-oversized-filters redshift-tag-key-and-value-length-edges redshift-tag-key-and-value-length-limits
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|DescribeReservedNodes|4xx->2xx|$.ErrorResponse
Issue-Key: redshift|DescribeReservedNodes|4xx->2xx|status
Issue-Key: redshift|DescribeOrderableClusterOptions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|CreateTags|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261217T060837Z-redshift-cluster-operations-skip-the-clusteridentifier-length-check.md
Issue-Related: 20261217T060837Z-redshift-constraint-violation-messages-echo-an-unanchored-regular.md
Issue-Related: 20261217T060837Z-redshift-enum-validation-reports-the-wrong-value-set.md
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 4170033812428dc023f4bb1838c9cb103c070f22

# redshift refusal sentences are reworded and one unplaceable Marker is served as an empty page instead of refused

> _Note: this issue was identified against the code base at commit `4170033812428dc023f4bb1838c9cb103c070f22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReservedNodes

## Description
Six net-new root causes on the Redshift error channel: one request AWS REFUSES is served successfully, and five refusals carry the emulator's own wording where AWS's sentence is a requirement. An error message is part of the contract — its fixed text must match AWS's exactly, with only the request- or state-derived parts substituted.

=== Cause 1 of 6: DescribeReservedNodes serves an unplaceable Marker as an empty page instead of refusing it ===
AWS: Smithy: DescribeReservedNodes$Marker -> String, @paginated(inputToken Marker, outputToken Marker, items ReservedNodes, pageSize MaxRecords); errors ReservedNodeNotFoundFault (404) and DependentServiceUnavailableFault (400). Recorded behavior: a Marker the service cannot place is REFUSED with HTTP 400, Error.Type Sender, Error.Code 'InvalidParameterValue', Error.Message 'Invalid marker: <marker>' — fixed prefix 'Invalid marker: ' with the submitted marker as its one variable part.
Emulator: HTTP 200 with a well-formed, empty page and no error at all.
Why: a client that passes a corrupted, truncated or foreign cursor is told the page is simply empty, so a pagination loop terminates normally and silently reports 'no reserved nodes' instead of surfacing the bad cursor. This is the worst kind of divergence: a refusal turned into a success.
Fix: the shared pagination rule in the Redshift crate's state (page_bounds / page_bounds_within), which deliberately treats an unplaceable marker as a position past the end of the sequence and returns an empty page; a marker that is not one this service issued must raise InvalidParameterValue with the 'Invalid marker: <marker>' sentence.

=== Cause 2 of 6: the authentication-profile not-found sentence is shortened ===
AWS: Smithy: AuthenticationProfileNotFoundFault (404, awsQuery AuthenticationProfileNotFoundFault) on DescribeAuthenticationProfiles / DeleteAuthenticationProfile / ModifyAuthenticationProfile. Recorded message: 'The authentication profile does not exist. Check the name of the authentication profile and try the operation again.' — the whole sentence pair is fixed text with no variable part (it names neither the profile nor anything else from the request).
Emulator: 'The authentication profile does not exist. Check the name and try the operation again.' — the clause 'of the authentication profile' is dropped (constant AUTHENTICATION_PROFILE_NOT_FOUND in the Redshift crate's state).
Why: clients and tests that match AWS's text do not match. Status 404 and the error code are correct.
Fix: the AUTHENTICATION_PROFILE_NOT_FOUND constant in the crate's state module, used by every authentication-profile path.

=== Cause 3 of 6: DescribeNodeConfigurationOptions' cluster-not-found sentence ===
AWS: Smithy: DescribeNodeConfigurationOptions models ClusterNotFoundFault (404, ClusterNotFound). Recorded message for this operation: 'The cluster <ClusterIdentifier> was not found.' — fixed text 'The cluster ' ... ' was not found.' with the requested identifier as its one variable part.
Emulator: 'Cluster <ClusterIdentifier> not found.' — the IdentifierThenNotFound wording, not this operation's.
Why: the Redshift error channel words the same fault differently per operation, and clients keyed on the text see the wrong sentence. Status and code match.
Fix: the ClusterNotFoundWording selected by the DescribeNodeConfigurationOptions handler — it must use the 'The cluster <id> was not found.' variant (ClusterNotFoundWording::TheClusterWasNotFound already exists in the crate's state).

=== Cause 4 of 6: DescribeClusterDbRevisions' mutual-exclusion sentence ===
AWS: Smithy: DescribeClusterDbRevisions takes both ClusterIdentifier and Marker; passing both is refused (HTTP 400, InvalidParameterValue). Recorded message: 'ClusterIdentifier and Marker cannot both be provided.' — entirely fixed text naming the two parameters.
Emulator: 'You can specify either the ClusterIdentifier parameter or the Marker parameter, but not both.'
Why: as cause 2 — same status and code, different sentence.
Fix: the mutual-exclusion refusal in the DescribeClusterDbRevisions handler's validation.

=== Cause 5 of 6: DescribeOrderableClusterOptions' unknown-version sentence ===
AWS: Smithy: DescribeOrderableClusterOptions$ClusterVersion — 'Constraints: Must be one of the version returned from DescribeClusterVersions'. Recorded refusal: HTTP 400 / InvalidParameterValue / 'Cannot find version <ClusterVersion>' — fixed prefix 'Cannot find version ' with the requested version as its one variable part.
Emulator: 'Cannot find Cluster version <ClusterVersion>' — the extra word 'Cluster' (crate::state::cluster_version_not_found_message, src/state.rs, the formatter the handler calls at src/ops/describe_orderable_cluster_options.rs when the version is not in the seeded catalog).
Why: as cause 2.
Fix: cluster_version_not_found_message in the crate's state module.

=== Cause 6 of 6: CreateTags' tag-key length sentence ===
AWS: Smithy: CreateTags$Tags -> TagList of Tag{Key, Value}; errors InvalidTagFault (400, InvalidTagFault), ResourceNotFoundFault (404), TagLimitExceededFault (400). The 1-128 character key limit and its wording are recorded behavior only: 'Tag key(s) must have a length of 1 to 128 unicode characters. Received key of length <n>.' — fixed text with the documented bounds, and the LENGTH OF THE SUBMITTED KEY as its one variable part; the key itself is not echoed.
Emulator: "Invalid tag key '<key>': a tag key cannot be longer than 128 characters." — a different sentence that echoes the whole key instead of reporting its length.
Why: as cause 2, and the emulator's variant leaks an arbitrarily long key into the message where AWS reports a number.
Fix: the tag validation shared by CreateTags (and the tag inputs of the create/restore paths), which must report the length rather than the key.

Traces: cause 1 redshift-describe-reserved-nodes-oversized-filters#task#3; cause 2 redshift-delete-authentication-profile-name-edges#task#5 (cluster also covers redshift-describe-authentication-profile-name-length-edge#task#2 and redshift-describe-authentication-profile-name-pattern-edge#task#2); cause 3 redshift-node-configuration-action-type-enum-edge#task#2; cause 4 redshift-describe-cluster-db-revisions-identifier-and-marker-edges#task#3; cause 5 redshift-describe-orderable-options-oversized-filters#task#2; cause 6 redshift-tag-key-and-value-length-edges#task#3 (cluster also covers task#4 of that fixture and redshift-tag-key-and-value-length-limits#task#4 and #task#5).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, 622 steps, 572 passed, 50 mismatched, score 92.0%).

Cause 1 (redshift-describe-reserved-nodes-oversized-filters#task#3, DescribeReservedNodes):
  status: expected 400, got 200
  $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidParameterValue', 'Message': 'Invalid marker: 6834032c550101eb...'}} — the probe marker is a several-kilobyte hex string, reproduced in the message verbatim)
  Source read: crate::state::page_bounds_within (src/state.rs) documents 'a cursor nothing handed out ... names a position PAST the end of the sequence, so the page it resumes carries no records' and returns Ok((total, total, None)).

Cause 2 (redshift-delete-authentication-profile-name-edges#task#5, DescribeAuthenticationProfiles), expected 404 / actual 404:
  $.ErrorResponse.Error.Message: expected 'The authentication profile does not exist. Check the name of the authentication profile and try the operation again.', got 'The authentication profile does not exist. Check the name and try the operation again.'
  Cluster members: redshift-delete-authentication-profile-name-edges#task#5, redshift-describe-authentication-profile-name-length-edge#task#2, redshift-describe-authentication-profile-name-pattern-edge#task#2.
  Source read: AUTHENTICATION_PROFILE_NOT_FOUND in src/state.rs is the shortened sentence.

Cause 3 (redshift-node-configuration-action-type-enum-edge#task#2, DescribeNodeConfigurationOptions), 404/404:
  expected 'The cluster sim2real-probe-rs-bbfbe2f2 was not found.', got 'Cluster sim2real-probe-rs-bbfbe2f2 not found.' (the identifier is this run's probe value and fills the template's one variable slot in both)

Cause 4 (redshift-describe-cluster-db-revisions-identifier-and-marker-edges#task#3, DescribeClusterDbRevisions), 400/400:
  expected 'ClusterIdentifier and Marker cannot both be provided.', got 'You can specify either the ClusterIdentifier parameter or the Marker parameter, but not both.'

Cause 5 (redshift-describe-orderable-options-oversized-filters#task#2, DescribeOrderableClusterOptions), 400/400:
  expected 'Cannot find version 1.089c39364bea8b83c45c61df...' (an oversized ClusterVersion probe value); the emulator's formatter crate::state::cluster_version_not_found_message produces 'Cannot find Cluster version {cluster_version}' (src/state.rs), i.e. the word 'Cluster' is inserted into AWS's fixed prefix. Error code and status match.

Cause 6 (redshift-tag-key-and-value-length-edges#task#3, CreateTags), 400/400:
  expected 'Tag key(s) must have a length of 1 to 128 unicode characters. Received key of length 129.'
  got      "Invalid tag key 'kkkk...(129 k's)': a tag key cannot be longer than 128 characters."
  Cluster members: redshift-tag-key-and-value-length-edges#task#3 and #task#4, redshift-tag-key-and-value-length-limits#task#4 and #task#5. The '129' is the submitted key's length — the template's variable part — not a literal requirement.

## Steps to Reproduce
1. DescribeReservedNodes(Marker='<a long hex string this service never issued>') — expect 400 / InvalidParameterValue / 'Invalid marker: <marker>'; observe 200 with an empty ReservedNodes list.
2. DescribeAuthenticationProfiles(AuthenticationProfileName='<a valid but unknown name>') — expect 404 with 'The authentication profile does not exist. Check the name of the authentication profile and try the operation again.'; observe the shortened sentence. Same for DeleteAuthenticationProfile.
3. DescribeNodeConfigurationOptions(ActionType='resize-cluster', ClusterIdentifier='<unknown cluster>') — expect 404 'The cluster <id> was not found.'; observe 'Cluster <id> not found.'
4. DescribeClusterDbRevisions(ClusterIdentifier=<any>, Marker=<any>) — expect 400 'ClusterIdentifier and Marker cannot both be provided.'; observe the 'You can specify either...' sentence.
5. DescribeOrderableClusterOptions(ClusterVersion='<a version not in DescribeClusterVersions>') — expect 400 'Cannot find version <version>'; observe 'Cannot find Cluster version <version>'.
6. CreateTags(ResourceName=<an existing cluster ARN>, Tags=[{Key: 'k' x 129, Value: 'v'}]) — expect 400 'Tag key(s) must have a length of 1 to 128 unicode characters. Received key of length 129.'; observe "Invalid tag key '<key>': a tag key cannot be longer than 128 characters."
7. Re-replay redshift-describe-reserved-nodes-oversized-filters#task#3, redshift-delete-authentication-profile-name-edges#task#5, redshift-node-configuration-action-type-enum-edge#task#2, redshift-describe-cluster-db-revisions-identifier-and-marker-edges#task#3, redshift-describe-orderable-options-oversized-filters#task#2 and redshift-tag-key-and-value-length-edges#task#3 to confirm.
