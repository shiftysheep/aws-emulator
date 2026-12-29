// SPDX-License-Identifier: CC0-1.0

//! The published style document states each layer's definition PER LAYER and
//! PER FEATURE CLASS, and this suite asserts that reading over the whole
//! catalogue rather than over one layer.
//!
//! Three rules, each over a set of inputs:
//!
//! * a layer whose classes the release tells apart in paint states its colour
//!   as a data-driven `match` over the class attribute, with a branch per
//!   distinguished group and a fallback for the rest, so a renderer paints each
//!   feature from the class it carries instead of painting the layer one
//!   constant;
//! * an administrative boundary is drawn in the scheme's DETAIL colour, stated
//!   over zoom from the zoom the boundary comes in at, while the administrative
//!   NAME is what the label colour paints;
//! * a way carried at more than one GRADE states the grade clauses before the
//!   class it draws, whatever family carries it — a waterway runs through
//!   culverts and over aqueducts exactly as a road runs through tunnels.
//!
//! Every row is checked against every published style and colour scheme that
//! declares vector layers, which is what keeps a rule from being satisfied by
//! one document.

use std::collections::{BTreeMap, BTreeSet};

use service_com_amazonaws_geomaps_mapsservice::state::style_layers::{
    self, LayerRole, StyleLayerSpec, BASEMAP_LAYERS,
};
use service_com_amazonaws_geomaps_mapsservice::state::{ColorSchemeKind, MapStyleKind};

use crate::map_assets::{assert_ok, body_text, Emulator};

/// The class attribute a published filter and a published class-driven paint
/// value both read, which is the attribute the tiles carry a feature's class
/// under.
const KIND: &str = "kind";

/// One layer whose classes the published documents tell apart in paint: the
/// layer id, and the groups of its classes the release draws apart, in the
/// order it states them.
///
/// The rows span what the rule generalizes over: a layer that tells TWO groups
/// apart (one of them a group of several classes), a layer that tells ONE
/// apart, and the second surface of that same family, which states the same
/// distinction at another zoom band.
const DISTINGUISHED: &[(&str, &[&[&str]])] = &[
    (
        "landuse_misc",
        &[&["commercial", "retail"], &["military"]],
    ),
    ("landuse_public-complex", &[&["hospital"]]),
    ("landuse_public-complex-above", &[&["hospital"]]),
];

/// The layers that tell no class apart, whatever classes they draw: the
/// controls, which must keep the colour value their own definition states —
/// one literal, or an interpolation over zoom.
const UNDISTINGUISHED: &[&str] = &[
    "landuse_glacier",
    "landuse_desert",
    "landuse_urban",
    "landuse_greenspace",
    "water_fill",
];

/// One case per published style and colour scheme: the case name, the
/// descriptor path, and whether the scheme can show a tint at all — a
/// desaturated release is one ramp, so it tells no class apart.
fn style_cases() -> Vec<(String, String, bool)> {
    let mut rows = Vec::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            rows.push((
                format!("{}/{}", style.as_wire(), scheme.as_wire()),
                format!(
                    "/v2/styles/{}/descriptor?color-scheme={}",
                    style.as_wire(),
                    scheme.as_wire()
                ),
                style != MapStyleKind::Monochrome,
            ));
        }
    }
    rows
}

async fn document(emulator: &Emulator, case: &str, path: &str) -> serde_json::Value {
    let response = emulator.get(path).await;
    assert_ok(case, &response);
    serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: a style descriptor must be JSON, got {error} for {}",
            body_text(&response)
        )
    })
}

/// Every layer of one document, by id.
fn layers_by_id(document: &serde_json::Value) -> BTreeMap<String, serde_json::Value> {
    document["layers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|layer| {
            layer["id"]
                .as_str()
                .map(|id| (id.to_string(), layer.clone()))
        })
        .collect()
}

/// Whether a value is a colour literal of the notation the published documents
/// are written in.
fn is_colour(value: &serde_json::Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| text.starts_with("hsl(") || text.starts_with("hsla("))
}

/// The `(zoom, value)` stops of an `interpolate` over zoom, or `None` when the
/// value is not one.
fn zoom_stops(value: &serde_json::Value) -> Option<Vec<(f64, serde_json::Value)>> {
    let items = value.as_array()?;
    if items.first()?.as_str() != Some("interpolate")
        || items.get(1)? != &serde_json::json!(["linear"])
        || items.get(2)? != &serde_json::json!(["zoom"])
    {
        return None;
    }
    let mut stops = Vec::new();
    for pair in items[3..].chunks(2) {
        let [zoom, stop] = pair else {
            return None;
        };
        stops.push((zoom.as_f64()?, stop.clone()));
    }
    Some(stops)
}

/// A layer whose feature classes the release tells apart paints each feature
/// from the class it carries: the value is a `match` over the class attribute
/// with one branch per distinguished group, in the order the release states
/// them, each branch its own colour, and a fallback carrying the layer's own
/// surface. A layer that tells no class apart keeps the value its definition
/// states, and a scheme that can show no tint tells none apart.
#[tokio::test]
async fn a_layer_paints_the_classes_the_release_tells_apart_from_each_features_class() {
    let emulator = Emulator::new();
    let mut checked: BTreeSet<String> = BTreeSet::new();

    for (case, path, tinted) in style_cases() {
        let document = document(&emulator, &case, &path).await;
        let by_id = layers_by_id(&document);

        for (id, groups) in DISTINGUISHED {
            // A style whose tiles are imagery declares no vector layer at all,
            // so each row is checked on the documents that carry it.
            let Some(layer) = by_id.get(*id) else {
                continue;
            };
            let fill = &layer["paint"]["fill-color"];
            checked.insert(format!("{case} {id}"));
            if !tinted {
                assert!(
                    is_colour(fill) || zoom_stops(fill).is_some(),
                    "case {case:?}: layer {id} is drawn in a scheme that tells no class apart, \
                     so it states the colour of its own surface, got {fill}"
                );
                continue;
            }
            let items = fill.as_array().cloned().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: layer {id} tells {groups:?} apart, so its fill is a match \
                     over the class attribute, got {fill}"
                )
            });
            assert_eq!(
                items.first().and_then(serde_json::Value::as_str),
                Some("match"),
                "case {case:?}: layer {id} must state its fill as a match, got {fill}"
            );
            assert_eq!(
                items.get(1),
                Some(&serde_json::json!(["get", KIND])),
                "case {case:?}: layer {id} must match on the class attribute, got {fill}"
            );
            let branches: Vec<serde_json::Value> = items[2..]
                .chunks(2)
                .filter(|pair| pair.len() == 2)
                .map(|pair| pair[0].clone())
                .collect();
            let expected: Vec<serde_json::Value> = groups
                .iter()
                .map(|classes| match classes {
                    // One class is named as the scalar it is, several as the
                    // value list — the operator form a published match states.
                    [only] => serde_json::json!(only),
                    several => serde_json::json!(several),
                })
                .collect();
            assert_eq!(
                branches, expected,
                "case {case:?}: layer {id} must carry one branch per distinguished group, \
                 got {fill}"
            );
            let colours: Vec<serde_json::Value> = items[2..]
                .chunks(2)
                .filter(|pair| pair.len() == 2)
                .map(|pair| pair[1].clone())
                .chain(items.last().cloned())
                .collect();
            for colour in &colours {
                assert!(
                    is_colour(colour) || zoom_stops(colour).is_some(),
                    "case {case:?}: layer {id} must paint every branch a colour, got {colour}"
                );
            }
            let distinct: BTreeSet<String> = colours.iter().map(ToString::to_string).collect();
            assert_eq!(
                distinct.len(),
                groups.len() + 1,
                "case {case:?}: layer {id} must paint each distinguished class its own colour, \
                 got {fill}"
            );
            // Every class a branch names is one the layer actually draws, so no
            // branch paints a class its filter never selects.
            let spec = BASEMAP_LAYERS
                .iter()
                .find(|spec| spec.id == *id)
                .unwrap_or_else(|| panic!("case {case:?}: {id} must be a catalogue layer"));
            let drawn = style_layers::feature_kinds(spec);
            for class in groups.iter().flat_map(|group| group.iter().copied()) {
                assert!(
                    drawn.contains(&class),
                    "case {case:?}: layer {id} paints {class} apart, so its filter must select \
                     it, got {drawn:?}"
                );
            }
        }

        for id in UNDISTINGUISHED {
            let Some(layer) = by_id.get(*id) else {
                continue;
            };
            let fill = &layer["paint"]["fill-color"];
            assert!(
                is_colour(fill) || zoom_stops(fill).is_some(),
                "case {case:?}: layer {id} tells no class apart, so it states one colour value, \
                 got {fill}"
            );
            checked.insert(format!("{case} {id}"));
        }
    }

    assert!(
        checked.len() >= DISTINGUISHED.len() + UNDISTINGUISHED.len(),
        "every row must be checked on the documents that declare it, checked {checked:?}"
    );
}

/// An administrative BOUNDARY is drawn in the scheme's detail colour, stated
/// over zoom from the zoom the boundary comes in at and deepening as the map
/// closes in on it — while the administrative NAME of the same tile layer is
/// painted in the label colour. A boundary the political view MASKS is the one
/// exception: it hides what is under it, so it is drawn in the ground's colour.
#[tokio::test]
async fn a_boundary_is_drawn_in_the_detail_colour_over_zoom() {
    let emulator = Emulator::new();
    let mut checked: BTreeSet<String> = BTreeSet::new();

    for (case, path, _) in style_cases() {
        let document = document(&emulator, &case, &path).await;
        let by_id = layers_by_id(&document);
        for spec in BASEMAP_LAYERS {
            let Some(layer) = by_id.get(spec.id) else {
                continue;
            };
            if style_layers::is_boundary(spec) && !style_layers::is_mask(spec) {
                let colour = &layer["paint"]["line-color"];
                let stops = zoom_stops(colour).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: boundary {} states its colour over zoom, got {colour}",
                        spec.id
                    )
                });
                assert!(
                    stops.len() >= 2,
                    "case {case:?}: boundary {} must state at least two stops, got {colour}",
                    spec.id
                );
                let first = stops.first().map(|(zoom, _)| *zoom).unwrap_or_default();
                let from = f64::from(style_layers::published_min_zoom(spec).unwrap_or_default());
                assert!(
                    (first - from).abs() < 1e-9,
                    "case {case:?}: boundary {} is stated from the zoom it is drawn from \
                     ({from}), got {first}",
                    spec.id
                );
                let mut previous = f64::MIN;
                for (zoom, stop) in &stops {
                    assert!(
                        *zoom > previous,
                        "case {case:?}: boundary {}'s stops must ascend, got {zoom} after \
                         {previous}",
                        spec.id
                    );
                    previous = *zoom;
                    assert!(
                        is_colour(stop),
                        "case {case:?}: boundary {}'s stop at {zoom} must be a colour, got {stop}",
                        spec.id
                    );
                }
                // The line deepens: the colour it ends at is not the colour it
                // comes in at, which is what the ramp is for.
                assert_ne!(
                    stops.first().map(|(_, colour)| colour.to_string()),
                    stops.last().map(|(_, colour)| colour.to_string()),
                    "case {case:?}: boundary {} must deepen across its ramp, got {colour}",
                    spec.id
                );
                checked.insert(format!("{case} {}", spec.id));
            }
            // The administrative NAME is painted in the label colour, not in
            // the boundary's detail colour.
            if spec.source_layer == boundary_tile_layer() && spec.role == LayerRole::Label {
                let text = &layer["paint"]["text-color"];
                assert!(
                    is_colour(text),
                    "case {case:?}: the name layer {} is painted in the label colour, got {text}",
                    spec.id
                );
                let boundary = by_id
                    .get("admin_country")
                    .and_then(|layer| zoom_stops(&layer["paint"]["line-color"]))
                    .and_then(|stops| stops.first().map(|(_, colour)| colour.clone()))
                    .unwrap_or_default();
                assert_ne!(
                    &boundary, text,
                    "case {case:?}: the name layer {} is painted in the label colour, not in the \
                     boundary's detail colour, got {text}",
                    spec.id
                );
                checked.insert(format!("{case} {}", spec.id));
            }
        }
    }

    assert!(
        !checked.is_empty(),
        "the boundary layers must be checked on the documents that declare them"
    );
}

/// The tile layer the boundaries are carried in, read off the catalogue rather
/// than written out again here.
fn boundary_tile_layer() -> &'static str {
    BASEMAP_LAYERS
        .iter()
        .find(|spec| style_layers::is_boundary(spec))
        .map_or("", |spec| spec.source_layer)
}

/// A way carried at more than one grade states its GRADE before the class it
/// draws: the alignment under the ground requires the tunnel attribute, the one
/// over it the bridge attribute, and the one on it excludes both — so the
/// layers of one family draw disjoint sets of ways. A layer that draws no
/// graded way states no grade clause at all.
///
/// Asserted over the WHOLE catalogue, in every published style and colour
/// scheme, so the rule cannot be satisfied for one family and missed for
/// another.
#[tokio::test]
async fn a_graded_way_states_its_grade_before_its_class() {
    let emulator = Emulator::new();
    let mut graded: BTreeSet<&str> = BTreeSet::new();
    let mut plain: BTreeSet<&str> = BTreeSet::new();

    for (case, path, _) in style_cases() {
        let document = document(&emulator, &case, &path).await;
        let by_id = layers_by_id(&document);
        for spec in BASEMAP_LAYERS {
            let Some(layer) = by_id.get(spec.id) else {
                continue;
            };
            let clauses = layer["filter"].as_array().cloned().unwrap_or_default();
            let stated: Vec<serde_json::Value> = clauses.into_iter().skip(1).collect();
            let expected = expected_grade_clauses(spec);
            let leading: Vec<serde_json::Value> =
                stated.iter().take(expected.len()).cloned().collect();
            assert_eq!(
                leading, expected,
                "case {case:?}: layer {} must state {expected:?} before the class it draws, \
                 got {}",
                spec.id, layer["filter"]
            );
            if expected.is_empty() {
                // A layer with no grade of its own names no grade attribute
                // anywhere in its filter.
                let written = serde_json::Value::Array(stated).to_string();
                assert!(
                    !written.contains(TUNNEL_ATTRIBUTE) && !written.contains(BRIDGE_ATTRIBUTE),
                    "case {case:?}: layer {} draws no graded way, so it states no grade, got {}",
                    spec.id,
                    layer["filter"]
                );
                plain.insert(spec.id);
            } else {
                graded.insert(spec.id);
            }
        }
    }

    assert!(
        graded.len() >= 3 && plain.len() >= 3,
        "both sides of the rule must be exercised, got {} graded and {} ungraded layers",
        graded.len(),
        plain.len()
    );
}

/// The grade attributes the tiles carry, which a published grade clause names.
const TUNNEL_ATTRIBUTE: &str = "is_tunnel";
const BRIDGE_ATTRIBUTE: &str = "is_bridge";

/// The clauses one layer's grade states, in the order a published filter writes
/// them, and `[]` for a layer that draws no graded way.
fn expected_grade_clauses(spec: &StyleLayerSpec) -> Vec<serde_json::Value> {
    if !style_layers::draws_graded_ways(spec) {
        return Vec::new();
    }
    match style_layers::grade(spec) {
        style_layers::LayerGrade::Tunnel => {
            vec![serde_json::json!(["has", TUNNEL_ATTRIBUTE])]
        }
        style_layers::LayerGrade::Bridge => {
            vec![serde_json::json!(["has", BRIDGE_ATTRIBUTE])]
        }
        style_layers::LayerGrade::Surface => vec![
            serde_json::json!(["!", ["has", TUNNEL_ATTRIBUTE]]),
            serde_json::json!(["!", ["has", BRIDGE_ATTRIBUTE]]),
        ],
    }
}
