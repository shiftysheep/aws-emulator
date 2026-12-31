// SPDX-License-Identifier: CC0-1.0

//! The Amazon Detective row — the behavior graph an `AWS::Detective::Graph` declares — carried
//! in a file of its own so [`super`] stays inside the line bound this project holds a file to.
//!
//! "Ref returns the ARN of the behavior graph" — the type's primary identifier — and
//! `Fn::GetAtt` reads that SAME ARN under [`DETECTIVE_GRAPH_ARN_ATTRIBUTE`], so the two readers
//! of a graph's identity carry one string rather than a name and an ARN built around it.
//!
//! Detective DRAWS that ARN: `CreateGraph` takes no identifier at all — its one member is the
//! tag map — and answers the `GraphArn` it assigned, whose resource field is `graph:` and
//! [`DETECTIVE_GRAPH_ID_DIGITS`] hexadecimal characters. So the value here is a STAND-IN of
//! that form, which `super::super::super::provisioning` re-points at the ARN the create really
//! answered ([`crate::state::provisioner::Provisioner::DetectiveGraph`]).

use super::*;

/// What `Ref` returns for the behavior graph an `AWS::Detective::Graph` declares, and what
/// `Fn::GetAtt` reads off it.
pub(super) fn row(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let arn = ::emulator_server::emulator_arn(
        DETECTIVE_ARN_NAMESPACE,
        region,
        &format!(
            "{DETECTIVE_GRAPH_PATH}:{}",
            derived_digits(
                DETECTIVE_GRAPH,
                name,
                DETECTIVE_GRAPH_ID_DIGITS,
                Alphabet::Lower,
            )
        ),
    );
    attributes.insert(DETECTIVE_GRAPH_ARN_ATTRIBUTE.to_string(), arn.clone());
    (arn, attributes)
}
