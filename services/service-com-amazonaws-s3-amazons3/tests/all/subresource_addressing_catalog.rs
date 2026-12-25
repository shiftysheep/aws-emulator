// SPDX-License-Identifier: CC0-1.0

//! The two catalogs the sub-resource addressing rules are read off, held against the model they
//! are derived from.
//!
//! `service::subresource_addressing::SUBRESOURCE_METHODS` says which HTTP methods each
//! sub-resource of this model serves an operation under, and
//! `VERSION_ADDRESSED_SUBRESOURCES` which of them an operation addresses by a `versionId`. The
//! generated routing table carries each operation's routing key and not its URI template or its
//! members, so neither can be walked when a request is routed — which is why both are catalogs
//! in the source and are re-derived HERE, from the model itself, so a model that adds a
//! sub-resource, a method or a version-addressed call cannot quietly leave them behind.

use std::collections::{BTreeMap, BTreeSet};

use service_com_amazonaws_s3_amazons3::service::conflicting_subresources::NAMES_NO_RESOURCE_OF_THE_ADDRESS;
use service_com_amazonaws_s3_amazons3::service::subresource_addressing::{
    SUBRESOURCE_METHODS, VERSION_ADDRESSED_SUBRESOURCES,
};

/// The query parameter every version-addressed operation binds its version from.
const VERSION_ID_QUERY: &str = "versionId";

/// Every operation of the model with the method of its `@http` binding, the query parameter
/// names its URI template carries, and whether its input binds the `versionId` query member.
fn modelled() -> Vec<(String, Vec<String>, bool)> {
    let model_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-s3-amazons3.json"
    );
    let model: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(model_path).expect("the service's Smithy model must be readable"),
    )
    .expect("the Smithy model must parse as JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model must carry a shapes object")
        .clone();

    shapes
        .iter()
        .filter(|(_, shape)| shape["type"] == "operation")
        .filter_map(|(_, shape)| {
            let http = &shape["traits"]["smithy.api#http"];
            let method = http["method"].as_str()?.to_string();
            let uri = http["uri"].as_str()?;
            let names: Vec<String> = uri
                .split_once('?')
                .map(|(_, query)| {
                    query
                        .split('&')
                        .map(|parameter| {
                            parameter
                                .split_once('=')
                                .map_or(parameter, |(name, _)| name)
                                .to_string()
                        })
                        .collect()
                })
                .unwrap_or_default();
            // Whether the operation's INPUT binds `versionId`: the member list of the input
            // shape, each member's `@httpQuery` read off the same model.
            let input = shape["input"]["target"].as_str()?;
            let members = shapes[input]["members"]
                .as_object()
                .cloned()
                .unwrap_or_default();
            let version_addressed = members.values().any(|member| {
                member["traits"]["smithy.api#httpQuery"].as_str() == Some(VERSION_ID_QUERY)
            });
            Some((method, names, version_addressed))
        })
        .collect()
}

#[test]
fn the_methods_each_subresource_serves_are_the_models_own() {
    // The methods each sub-resource selector really is bound under, gathered from every
    // operation's `@http` template.
    let mut derived: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (method, names, _) in modelled() {
        for name in names {
            if NAMES_NO_RESOURCE_OF_THE_ADDRESS.contains(&name.as_str()) {
                continue;
            }
            derived
                .entry(name)
                .or_default()
                .insert(method.clone());
        }
    }

    let catalog: BTreeMap<String, BTreeSet<String>> = SUBRESOURCE_METHODS
        .iter()
        .map(|(selector, methods)| {
            (
                (*selector).to_string(),
                methods.iter().map(|method| (*method).to_string()).collect(),
            )
        })
        .collect();

    assert_eq!(
        catalog.keys().collect::<Vec<_>>(),
        derived.keys().collect::<Vec<_>>(),
        "the catalog must name exactly the sub-resources this model's route templates select"
    );
    for (selector, methods) in &derived {
        let named = catalog.get(selector);
        assert_eq!(
            named,
            Some(methods),
            "case {selector:?}: expected the methods {methods:?} the model binds it under, \
             got {named:?}"
        );
    }
}

#[test]
fn the_version_addressed_subresources_are_the_models_own() {
    // The selectors at least one operation binding a `versionId` is bound under.
    let derived: BTreeSet<String> = modelled()
        .into_iter()
        .filter(|(_, _, version_addressed)| *version_addressed)
        .flat_map(|(_, names, _)| names)
        .filter(|name| !NAMES_NO_RESOURCE_OF_THE_ADDRESS.contains(&name.as_str()))
        .collect();

    let catalog: BTreeSet<String> = VERSION_ADDRESSED_SUBRESOURCES
        .iter()
        .map(|selector| (*selector).to_string())
        .collect();

    assert_eq!(
        catalog, derived,
        "the version-addressed catalog must be exactly the sub-resources an operation binding \
         {VERSION_ID_QUERY:?} is bound under, expected {derived:?}, got {catalog:?}"
    );
}
