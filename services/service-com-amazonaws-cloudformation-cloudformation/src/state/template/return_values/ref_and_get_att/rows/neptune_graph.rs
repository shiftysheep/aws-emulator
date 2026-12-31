// SPDX-License-Identifier: CC0-1.0

//! The two Neptune Analytics rows — the graph an `AWS::NeptuneGraph::Graph` declares and the
//! snapshot an `AWS::NeptuneGraph::GraphSnapshot` declares — carried in a file of their own so
//! that family's rows live together and [`super`] stays inside the line bound this project holds
//! a file to.
//!
//! "Ref returns the graph id" / the snapshot id — each type's primary identifier — and a graph's
//! `Fn::GetAtt` reads [`NEPTUNE_GRAPH_GRAPH_ATTRIBUTES`].
//!
//! That service MINTS both ids — `CreateGraph` and `CreateGraphSnapshot` each take the
//! resource's NAME and answer the id they assigned — so the ids here are STAND-INS of the forms
//! its own model fixes, which `super::super::super::provisioning` re-points at what the create
//! really answered ([`crate::state::provisioner::Provisioner::NeptuneGraphGraph`] and its
//! snapshot sibling). A graph's ARN is built around that id the way its own service builds it,
//! from the one account id this emulator mints; its ENDPOINT is a value only that service
//! produces, so it stands in ([`service_assigned_document`]) until the graph reports it.

use super::*;

/// What `Ref` returns for the graph an `AWS::NeptuneGraph::Graph` declares, and what
/// `Fn::GetAtt` reads off it.
pub(super) fn graph(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let id = generated_service_id(NEPTUNE_GRAPH_ID_PREFIX, name, NEPTUNE_GRAPH_ID_DIGITS);
    attributes.insert(
        "GraphArn".to_string(),
        ::emulator_server::emulator_arn(
            NEPTUNE_GRAPH_ARN_NAMESPACE,
            region,
            &format!("{NEPTUNE_GRAPH_GRAPH_PATH}/{id}"),
        ),
    );
    attributes.insert(
        "Endpoint".to_string(),
        service_assigned_document(name, "Endpoint"),
    );
    attributes.insert("GraphId".to_string(), id.clone());
    (id, attributes)
}

/// The same for the snapshot an `AWS::NeptuneGraph::GraphSnapshot` declares.
pub(super) fn snapshot(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let id = generated_service_id(NEPTUNE_SNAPSHOT_ID_PREFIX, name, NEPTUNE_GRAPH_ID_DIGITS);
    attributes.insert(
        "Arn".to_string(),
        ::emulator_server::emulator_arn(
            NEPTUNE_GRAPH_ARN_NAMESPACE,
            region,
            &format!("{NEPTUNE_GRAPH_SNAPSHOT_PATH}/{id}"),
        ),
    );
    attributes.insert("Id".to_string(), id.clone());
    (id, attributes)
}
