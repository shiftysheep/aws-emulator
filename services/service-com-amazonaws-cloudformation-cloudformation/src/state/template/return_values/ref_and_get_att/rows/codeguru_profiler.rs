// SPDX-License-Identifier: CC0-1.0

//! The Amazon CodeGuru Profiler row — the profiling group an
//! `AWS::CodeGuruProfiler::ProfilingGroup` declares — carried in a file of its own so [`super`]
//! stays inside the line bound this project holds a file to.

use super::*;

/// What `Ref` returns for the profiling group an `AWS::CodeGuruProfiler::ProfilingGroup`
/// declares, and what `Fn::GetAtt` reads off it.
///
/// "Ref returns the profiling group name", which is the `profilingGroupName` every later call of
/// that service on a group binds as its URI label, so the NAME is the physical id — nothing
/// about the group's identity is that service's to mint. Its one published attribute is the ARN
/// Amazon CodeGuru Profiler identifies the group by, built from the account this emulator mints,
/// the Region and that name — the same ARN
/// [`crate::state::provisioner::codeguruprofiler_profiling_groups`] reads off the create's own
/// answer, since that service mints it the same way.
pub(super) fn row(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    attributes.insert(
        CODEGURUPROFILER_PROFILING_GROUP_ARN_ATTRIBUTE.to_string(),
        ::emulator_server::emulator_arn(
            CODEGURUPROFILER_ARN_NAMESPACE,
            region,
            &format!("{CODEGURUPROFILER_PROFILING_GROUP_PATH}/{name}"),
        ),
    );
    (name.to_string(), attributes)
}
