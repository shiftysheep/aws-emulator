// SPDX-License-Identifier: CC0-1.0

//! The tile layer each `AdditionalFeatures` value adds to a vector tile.
//!
//! A `TileAdditionalFeature` puts ONE more layer in the tiles it is asked for,
//! and that layer's name is the published tileset's own schema — fixed text of
//! the tileset, not a spelling derived from the member that asks for it. These
//! cases pin that over every member the model declares, from both ends: the
//! layer the tile really carries, and the `source-layer` the published style
//! document reads it under, so the two cannot drift apart.

use std::collections::BTreeSet;

use prost::Message as _;
use service_com_amazonaws_geomaps_mapsservice::ops::types::TILE_ADDITIONAL_FEATURE_VALUES;
use service_com_amazonaws_geomaps_mapsservice::state::assets;
use service_com_amazonaws_geomaps_mapsservice::state::vector_tile::Tile;
use service_com_amazonaws_geomaps_mapsservice::state::BASEMAP_SOURCE;

use crate::map_assets::{assert_ok, Emulator};

/// Row = (the `TileAdditionalFeature` member, the tile layer the published
/// basemap tileset carries for it, the style-descriptor query that asks for
/// that feature, one tile address to read it at).
///
/// Source for the members: the model's `TileAdditionalFeature` enum
/// (`smithy_query(query="shape",shape="TileAdditionalFeature")`), whose values
/// this table is checked against below, so a member the model adds fails here
/// rather than silently going untested. Source for the layer names: the layers
/// the published `vector.basemap` tileset carries for those features — the
/// elevation contours are published as `contours`, not under the member's own
/// spelling. The tile addresses differ per row so the rule is asserted across
/// zooms and tiles rather than at one address.
const FEATURE_LAYERS: &[FeatureLayer] = &[
    FeatureLayer {
        member: "ContourLines",
        layer: "contours",
        query: "contour-density=High",
        z: 10,
        x: 165,
        y: 360,
    },
    FeatureLayer {
        member: "Hillshade",
        layer: "hillshade",
        query: "terrain=Hillshade",
        z: 4,
        x: 8,
        y: 5,
    },
    FeatureLayer {
        member: "Logistics",
        layer: "logistics",
        query: "travel-modes=Truck",
        z: 7,
        x: 40,
        y: 60,
    },
    FeatureLayer {
        member: "Transit",
        layer: "transit",
        query: "travel-modes=Transit",
        z: 12,
        x: 1100,
        y: 1500,
    },
];

/// One row of the table above.
#[derive(Debug)]
struct FeatureLayer {
    /// The `TileAdditionalFeature` member a request asks for.
    member: &'static str,
    /// The tile layer the published tileset carries for it.
    layer: &'static str,
    /// A style-descriptor query that asks for that feature.
    query: &'static str,
    z: u32,
    x: u32,
    y: u32,
}

/// The names of the layers the vector tile at `path` carries.
async fn tile_layers(emulator: &Emulator, case: &str, path: &str) -> BTreeSet<String> {
    let response = emulator.get(path).await;
    assert_ok(case, &response);
    let tile = Tile::decode(response.body().as_ref()).unwrap_or_else(|error| {
        panic!("case {case:?}: {path} must decode as a vector tile, got {error}")
    });
    tile.layers.iter().map(|layer| layer.name.clone()).collect()
}

/// Asking for one additional feature adds exactly the layer the tileset
/// publishes for it, and nothing the plain tile does not already carry.
#[tokio::test]
async fn an_additional_feature_adds_the_layer_the_tileset_publishes_for_it() {
    let emulator = Emulator::new();

    // The table above must cover the model's own value list: a member it does
    // not name would otherwise go unasserted.
    let named: BTreeSet<&str> = FEATURE_LAYERS.iter().map(|row| row.member).collect();
    let modeled: BTreeSet<&str> = TILE_ADDITIONAL_FEATURE_VALUES.iter().copied().collect();
    assert_eq!(
        named, modeled,
        "case \"model\": every modeled additional feature must name the layer it adds, \
         expected {modeled:?}, got {named:?}"
    );
    let feature_layers: BTreeSet<&str> = FEATURE_LAYERS.iter().map(|row| row.layer).collect();

    for &FeatureLayer {
        member,
        layer,
        z,
        x,
        y,
        ..
    } in FEATURE_LAYERS
    {
        let case = format!("{member} at vector.basemap {z}/{x}/{y}");
        let plain = tile_layers(
            &emulator,
            &case,
            &format!("/v2/tiles/vector.basemap/{z}/{x}/{y}"),
        )
        .await;
        let served = tile_layers(
            &emulator,
            &case,
            &format!("/v2/tiles/vector.basemap/{z}/{x}/{y}?additional-features={member}"),
        )
        .await;

        // A feature layer is in the tile only because the request asked for it.
        let unasked: Vec<&String> = plain
            .iter()
            .filter(|name| feature_layers.contains(name.as_str()))
            .collect();
        assert!(
            unasked.is_empty(),
            "case {case:?}: a plain tile carries no feature layer, got {unasked:?}"
        );

        assert!(
            served.is_superset(&plain),
            "case {case:?}: the tile must keep every plain layer, got {served:?} against {plain:?}"
        );
        let added: Vec<&String> = served.difference(&plain).collect();
        assert_eq!(
            added,
            vec![&layer.to_string()],
            "case {case:?}: expected the one added layer {layer:?}, got {added:?} \
             (plain: {plain:?})"
        );
        assert_eq!(
            assets::additional_feature_layer(member).as_deref(),
            Some(layer),
            "case {case:?}: the feature maps to the layer the tileset publishes"
        );
    }

    // A value the model does not declare names no layer at all, which is what
    // makes `GetTile` refuse it rather than serve a layer under a made-up name.
    for unknown in ["Contours", "contourlines", "ContourLine", ""] {
        assert_eq!(
            assets::additional_feature_layer(unknown),
            None,
            "case {unknown:?}: an unmodeled feature names no layer"
        );
    }
}

/// The published style reads each feature's layer under the SAME name the tiles
/// carry it under: a `source-layer` the tiles do not carry would draw nothing.
#[tokio::test]
async fn the_published_style_reads_the_feature_layer_the_tiles_carry() {
    let emulator = Emulator::new();

    for &FeatureLayer {
        member,
        layer,
        query,
        z,
        x,
        y,
    } in FEATURE_LAYERS
    {
        let case = format!("Standard?{query}");
        let response = emulator
            .get(&format!("/v2/styles/Standard/descriptor?{query}"))
            .await;
        assert_ok(&case, &response);
        let document: serde_json::Value = serde_json::from_slice(response.body())
            .unwrap_or_else(|error| panic!("case {case:?}: body must be JSON, got {error}"));

        // The tile layers the style's basemap layers read, which the tiles that
        // same document's template fetches have to carry.
        let read: BTreeSet<String> = document["layers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|declared| declared["source"].as_str() == Some(BASEMAP_SOURCE))
            .filter_map(|declared| declared["source-layer"].as_str().map(ToString::to_string))
            .collect();
        assert!(
            read.contains(layer),
            "case {case:?}: the published style must read {layer:?}, got {read:?}"
        );

        let carried = tile_layers(
            &emulator,
            &case,
            &format!("/v2/tiles/vector.basemap/{z}/{x}/{y}?additional-features={member}"),
        )
        .await;
        let absent: Vec<&String> = read.iter().filter(|name| !carried.contains(*name)).collect();
        assert!(
            absent.is_empty(),
            "case {case:?}: every layer the style reads is in the tiles it fetches, \
             but {absent:?} are not among {carried:?}"
        );
    }
}
