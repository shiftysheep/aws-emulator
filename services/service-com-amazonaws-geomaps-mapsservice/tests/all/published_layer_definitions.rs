// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PER-LAYER definitions the published style document
//! carries: in a published MapLibre style each layer's own definition — the
//! feature classes its filter selects and the clauses that filter carries, the
//! zooms it is drawn between, and the paint values it is drawn with, opacity
//! included and expressions over zoom allowed — is published content keyed by
//! the LAYER ID, so two layers reading one tile layer differ in all of them.
//!
//! The rule is asserted over a TABLE spanning what it generalizes over, not
//! over one layer: the rows vary the class count (one class, two, three, four,
//! nineteen), the clause forms a filter carries (a class selection alone and a
//! `step` over zoom before it), the zoom bounds (unbounded, bounded by the
//! layer's own definition, drawn from the bottom of the range and stating so,
//! and stating no lowest zoom at all), the paint form (one colour at every
//! zoom, an interpolation over zoom, and a stroke that paints no surface) and
//! the opacity form (none, one value, a fade-out ramp and a fade-in ramp) —
//! and include layers whose definition the catalogue does NOT state per layer,
//! which are still read off the layer's id. Every row is checked against every
//! published style and colour scheme that declares vector layers.

use std::collections::{BTreeMap, BTreeSet};

use service_com_amazonaws_geomaps_mapsservice::state::{ColorSchemeKind, MapStyleKind};

use crate::map_assets::{assert_ok, body_text, Emulator};

/// How a layer's fill colour is stated: one colour at every zoom, or an
/// interpolation over zoom stated at the zooms listed.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fill {
    /// One colour, written as a colour literal.
    Flat,
    /// An `interpolate` expression over zoom, stated at these zooms.
    Ramp(&'static [f64]),
    /// A `match` over the feature class: the release tells these groups of the
    /// layer's classes apart in paint, in the order it states them, and paints
    /// every other class it draws from the layer's own surface colour.
    Classes(&'static [&'static [&'static str]]),
}

/// How a layer's opacity is stated: not at all (the layer is drawn opaque), one
/// value at every zoom, or an interpolation stated at these `(zoom, opacity)`
/// stops.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Opacity {
    Unstated,
    Flat(f64),
    Ramp(&'static [(f64, f64)]),
}

/// One row: what the published document states for one layer id.
#[derive(Debug, Clone, Copy)]
struct Row {
    id: &'static str,
    /// The `kind` values its filter selects, in the order the release's own
    /// list carries them.
    kinds: &'static [&'static str],
    /// Whether its filter carries a `step` over zoom before the class clause,
    /// as `(attribute, rank, zoom)`.
    ranked_until: Option<(&'static str, i64, f64)>,
    /// The lowest zoom the document STATES it is drawn from, and `None` for a
    /// layer the document states none for — which is MapLibre's own default,
    /// and so what a release omits for a layer with no lower bound of its own.
    /// A layer whose own definition states the bottom of the range states it
    /// all the same, which is why this is not "zero means unstated".
    min_zoom: Option<u64>,
    /// The zoom it is drawn up to, and `None` for a layer drawn to the top of
    /// the style's range.
    max_zoom: Option<u64>,
    /// How its surface is painted, and `None` for a layer that paints no
    /// surface at all — a stroke, which states a line colour instead.
    fill: Option<Fill>,
    opacity: Opacity,
}

/// The published definitions asserted below.
///
/// Source: the style documents the Maps style-descriptor endpoint publishes for
/// the `Standard` and `Monochrome` styles — the same catalog the layer ids
/// themselves are read from, which the model points at ("Style dynamic maps" in
/// the Amazon Location Service Developer Guide) because it describes the
/// document's body no further than `Blob`.
const ROWS: &[Row] = &[
    // One class, drawn to the top of the zoom range, one colour at every zoom
    // and no opacity: the simplest definition there is.
    Row {
        id: "landuse_glacier",
        kinds: &["glacier"],
        ranked_until: None,
        min_zoom: Some(2),
        max_zoom: None,
        fill: Some(Fill::Flat),
        opacity: Opacity::Unstated,
    },
    // One class drawn from the bottom of the range — which this layer's own
    // definition STATES, so the document writes it — painted by an
    // interpolation and faded out where the detailed surfaces take over.
    Row {
        id: "landuse_desert",
        kinds: &["desert"],
        ranked_until: None,
        min_zoom: Some(0),
        max_zoom: Some(12),
        fill: Some(Fill::Ramp(&[8.0, 12.0])),
        opacity: Opacity::Ramp(&[(11.5, 1.0), (12.0, 0.0)]),
    },
    // One class drawn from the zoom the shore is carried in detail at, faded IN
    // over the half zoom after it.
    Row {
        id: "landuse_beach",
        kinds: &["beach"],
        ranked_until: None,
        min_zoom: Some(9),
        max_zoom: None,
        fill: Some(Fill::Flat),
        opacity: Opacity::Ramp(&[(9.0, 0.0), (9.5, 1.0)]),
    },
    // Two classes, its own zoom bound, its own interpolation and one opacity
    // at every zoom: the translucent cover drawn OVER the ground.
    Row {
        id: "landuse_urban",
        kinds: &["urban", "urban_area"],
        ranked_until: None,
        min_zoom: Some(3),
        max_zoom: Some(9),
        fill: Some(Fill::Ramp(&[3.0, 7.5])),
        opacity: Opacity::Flat(0.7),
    },
    // Five classes its id states none of, drawn from its own zoom and faded in
    // over the band the generalized cover is replaced in — and painted by the
    // class each feature carries, because the release draws a trade parcel and
    // a military reservation apart from the working ground around them.
    Row {
        id: "landuse_misc",
        kinds: &["industrial", "harbour", "commercial", "retail", "military"],
        ranked_until: None,
        min_zoom: Some(9),
        max_zoom: None,
        fill: Some(Fill::Classes(&[&["commercial", "retail"], &["military"]])),
        opacity: Opacity::Ramp(&[(3.0, 0.0), (3.5, 0.8)]),
    },
    // Three classes its id states as neither class nor qualifier: the
    // institutional grounds, which tell the hospital campus apart from the rest
    // and fade in over the quarter zoom after the zoom they come in at.
    Row {
        id: "landuse_public-complex",
        kinds: &["hospital", "university", "school"],
        ranked_until: None,
        min_zoom: Some(12),
        max_zoom: None,
        fill: Some(Fill::Classes(&[&["hospital"]])),
        opacity: Opacity::Ramp(&[(12.0, 0.0), (12.25, 1.0)]),
    },
    // Nineteen classes and a `step` over zoom before them: below the zoom its
    // full detail is carried, only the features the tiles rank highest are
    // drawn. The class list stands in the ORDER the release writes it, which is
    // not alphabetical.
    Row {
        id: "landuse_greenspace",
        kinds: &[
            "allotments",
            "cemetery",
            "forest",
            "golf_course",
            "grass",
            "grassland",
            "meadow",
            "national_park",
            "natural_forest",
            "natural_wood",
            "nature_reserve",
            "park",
            "protected_area",
            "sports_centre",
            "theme_park",
            "water_park",
            "village_green",
            "wood",
            "zoo",
        ],
        ranked_until: Some(("sort_rank", 18, 9.0)),
        min_zoom: Some(6),
        max_zoom: None,
        fill: Some(Fill::Flat),
        opacity: Opacity::Ramp(&[(3.5, 0.4), (6.0, 0.7)]),
    },
    // A STROKE rather than a surface, and two classes its id states one of: the
    // sub-national boundary draws a country's regions and the groupings above
    // them from one layer, from the zoom the regions of a country come in at.
    Row {
        id: "admin_region",
        kinds: &["region", "macroregion"],
        ranked_until: None,
        min_zoom: Some(2),
        max_zoom: None,
        fill: None,
        opacity: Opacity::Unstated,
    },
    // Two layers the catalogue states no definition of its own for, so theirs
    // is still read off their ids: the rule must leave them alone.
    Row {
        id: "landuse_aerodrome",
        kinds: &["aerodrome"],
        ranked_until: None,
        min_zoom: Some(9),
        max_zoom: None,
        fill: Some(Fill::Flat),
        opacity: Opacity::Unstated,
    },
    Row {
        id: "water_fill",
        kinds: &["water"],
        ranked_until: None,
        min_zoom: None,
        max_zoom: None,
        fill: Some(Fill::Flat),
        opacity: Opacity::Unstated,
    },
];

/// One case per published style and colour scheme: the case name and the
/// descriptor path that addresses it.
fn style_cases() -> Vec<(String, String)> {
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
            ));
        }
    }
    rows
}

/// Whether the release a case names tells its layers' feature classes apart in
/// paint at all: a desaturated release is one ramp, so it paints every class of
/// a layer from the layer's own entry.
fn tells_classes_apart(case: &str) -> bool {
    !case.starts_with(MapStyleKind::Monochrome.as_wire())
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

/// A published figure as the JSON number a document writes it as: the integer
/// it is where it is one, so a zoom of 9 is `9` rather than `9.0`.
fn number(value: f64) -> serde_json::Value {
    if value.fract() == 0.0 {
        serde_json::json!(value as i64)
    } else {
        serde_json::json!(value)
    }
}

/// The clause selecting the `kind` values a layer draws, out of its filter.
fn class_clause(layer: &serde_json::Value) -> Option<serde_json::Value> {
    layer["filter"]
        .as_array()?
        .iter()
        .skip(1)
        .find(|clause| {
            matches!(clause[0].as_str(), Some("==" | "match")) && clause[1][1].as_str().is_some()
        })
        .cloned()
}

/// A layer's filter selects exactly the classes its published definition states,
/// in the operator form a published filter states that selection with, and
/// carries the clauses that definition states BEFORE the class clause.
#[tokio::test]
async fn a_layer_selects_the_classes_its_published_definition_states() {
    let emulator = Emulator::new();
    let mut checked = 0_usize;

    for (case, path) in style_cases() {
        let document = document(&emulator, &case, &path).await;
        let by_id = layers_by_id(&document);
        for row in ROWS {
            // A style whose tiles are imagery declares no vector layer at all,
            // so each row is checked on the documents that carry it.
            let Some(layer) = by_id.get(row.id) else {
                continue;
            };
            let expected = match row.kinds {
                [only] => serde_json::json!(["==", ["get", "kind"], only]),
                values => serde_json::json!(["match", ["get", "kind"], values, true, false]),
            };
            let found = class_clause(layer);
            assert_eq!(
                found.as_ref(),
                Some(&expected),
                "case {case:?}: layer {} must select {:?}, got {}",
                row.id,
                row.kinds,
                layer["filter"]
            );
            // The clauses its own definition states come first, so a renderer
            // applies them before the class selection.
            let clauses = layer["filter"].as_array().cloned().unwrap_or_default();
            let position = clauses
                .iter()
                .position(|clause| Some(clause) == found.as_ref())
                .unwrap_or_default();
            match row.ranked_until {
                Some((attribute, rank, zoom)) => {
                    assert_eq!(
                        clauses.get(position - 1),
                        Some(&serde_json::json!([
                            "step",
                            ["zoom"],
                            [">=", ["get", attribute], rank],
                            number(zoom),
                            true
                        ])),
                        "case {case:?}: layer {} must thin its features out below zoom {zoom}, \
                         got {}",
                        row.id,
                        layer["filter"]
                    );
                }
                None => assert_eq!(
                    position, 1,
                    "case {case:?}: layer {} states no clause before its classes, got {}",
                    row.id, layer["filter"]
                ),
            }
            checked += 1;
        }
    }
    assert!(
        checked >= ROWS.len(),
        "every row must be checked on the documents that declare it, checked {checked}"
    );
}

/// A layer is drawn between the zooms its published definition states: the
/// lowest zoom it is drawn at (stated unless it is the bottom of the range,
/// which is MapLibre's own default) and the zoom it is drawn up to, which two
/// layers of one family need not share.
#[tokio::test]
async fn a_layer_is_drawn_between_the_zooms_its_definition_states() {
    let emulator = Emulator::new();
    let mut checked = 0_usize;

    for (case, path) in style_cases() {
        let document = document(&emulator, &case, &path).await;
        let by_id = layers_by_id(&document);
        for row in ROWS {
            let Some(layer) = by_id.get(row.id) else {
                continue;
            };
            let min_zoom = row.min_zoom;
            assert_eq!(
                layer["minzoom"].as_u64(),
                min_zoom,
                "case {case:?}: layer {} must be drawn from {min_zoom:?}, got {}",
                row.id,
                layer["minzoom"]
            );
            assert_eq!(
                layer["maxzoom"].as_u64(),
                row.max_zoom,
                "case {case:?}: layer {} must be drawn up to {:?}, got {}",
                row.id,
                row.max_zoom,
                layer["maxzoom"]
            );
            checked += 1;
        }
    }
    assert!(
        checked >= ROWS.len(),
        "every row must be checked on the documents that declare it, checked {checked}"
    );
}

/// The `(zoom, value)` stops of an `interpolate` expression, or `None` when the
/// value is not one.
fn interpolation_stops(value: &serde_json::Value) -> Option<Vec<(f64, serde_json::Value)>> {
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

/// A layer is painted with the paint values its own definition states: a colour
/// that does not change with zoom as a literal, a colour that does as an
/// `interpolate` expression stated at the layer's own zooms, and the opacity it
/// carries — or no opacity property at all where it is drawn opaque.
#[tokio::test]
async fn a_layer_carries_the_paint_values_its_definition_states() {
    let emulator = Emulator::new();
    let mut forms: BTreeSet<&'static str> = BTreeSet::new();

    for (case, path) in style_cases() {
        let document = document(&emulator, &case, &path).await;
        let by_id = layers_by_id(&document);
        for row in ROWS {
            let Some(layer) = by_id.get(row.id) else {
                continue;
            };
            let fill = &layer["paint"]["fill-color"];
            match row.fill {
                None => {
                    forms.insert("stroke");
                    assert!(
                        fill.is_null(),
                        "case {case:?}: layer {} paints no surface, so it states no fill, \
                         got {fill}",
                        row.id
                    );
                    // The one stroke row is an administrative boundary, whose
                    // colour the release states OVER ZOOM: the detail colour
                    // the boundary comes in at, deepening as the map closes in
                    // on it. Every stop of it is a colour literal.
                    let stroke = &layer["paint"]["line-color"];
                    let stops = interpolation_stops(stroke).unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: layer {} states its stroke colour over zoom, \
                             got {stroke}",
                            row.id
                        )
                    });
                    assert!(
                        stops.len() >= 2
                            && stops.iter().all(|(_, colour)| {
                                colour.as_str().is_some_and(|text| text.starts_with("hsl"))
                            }),
                        "case {case:?}: layer {} is a stroke, so every stop of its colour is a \
                         colour literal, got {stroke}",
                        row.id
                    );
                }
                Some(Fill::Flat) => {
                    forms.insert("flat");
                    assert!(
                        fill.as_str().is_some_and(|text| text.starts_with("hsl")),
                        "case {case:?}: layer {} is painted one colour, so its fill is a literal, \
                         got {fill}",
                        row.id
                    );
                }
                Some(Fill::Classes(groups)) => {
                    forms.insert("class match");
                    // WHICH classes are told apart, in what operator form and
                    // with what fallback is asserted over every style and
                    // scheme in the `class_driven_paint` suite. The row here
                    // pins the form this layer's fill takes in this scheme: a
                    // `match` over the class attribute with one branch per
                    // group where the scheme can tell a class apart, and the
                    // layer's own one colour where it cannot.
                    if tells_classes_apart(&case) {
                        let items = fill.as_array().cloned().unwrap_or_default();
                        let branches = items[2..].chunks(2).filter(|pair| pair.len() == 2).count();
                        assert_eq!(
                            (
                                items.first().and_then(serde_json::Value::as_str),
                                items.get(1),
                                branches
                            ),
                            (
                                Some("match"),
                                Some(&serde_json::json!(["get", "kind"])),
                                groups.len()
                            ),
                            "case {case:?}: layer {} tells {groups:?} apart, so its fill is a \
                             match over the class attribute with one branch each, got {fill}",
                            row.id
                        );
                    } else {
                        assert!(
                            fill.as_str().is_some_and(|text| text.starts_with("hsl")),
                            "case {case:?}: layer {} is drawn in a scheme that tells no class \
                             apart, so its fill is the layer's own colour, got {fill}",
                            row.id
                        );
                    }
                }
                Some(Fill::Ramp(zooms)) => {
                    forms.insert("ramp");
                    let stops = interpolation_stops(fill).unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: layer {} is painted over zoom, so its fill is an \
                             interpolate expression, got {fill}",
                            row.id
                        )
                    });
                    let stated: Vec<f64> = stops.iter().map(|(zoom, _)| *zoom).collect();
                    assert_eq!(
                        stated,
                        zooms.to_vec(),
                        "case {case:?}: layer {} must state its fill at {zooms:?}, got {fill}",
                        row.id
                    );
                    for (zoom, colour) in &stops {
                        assert!(
                            colour.as_str().is_some_and(|text| text.starts_with("hsl")),
                            "case {case:?}: layer {}'s stop at zoom {zoom} must be a colour, \
                             got {colour}",
                            row.id
                        );
                    }
                }
            }
            // The opacity is stated under the property of the layer's own
            // type: `fill-opacity` on a surface, `line-opacity` on a stroke.
            let opacity = match row.fill {
                Some(_) => &layer["paint"]["fill-opacity"],
                None => &layer["paint"]["line-opacity"],
            };
            match row.opacity {
                Opacity::Unstated => {
                    forms.insert("opaque");
                    assert!(
                        opacity.is_null(),
                        "case {case:?}: layer {} is drawn opaque, so it states no opacity, \
                         got {opacity}",
                        row.id
                    );
                }
                Opacity::Flat(value) => {
                    forms.insert("one opacity");
                    assert_eq!(
                        opacity.as_f64(),
                        Some(value),
                        "case {case:?}: layer {} must be drawn at opacity {value}, got {opacity}",
                        row.id
                    );
                }
                Opacity::Ramp(expected) => {
                    forms.insert("opacity ramp");
                    let stops = interpolation_stops(opacity).unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: layer {} fades with zoom, so its opacity is an \
                             interpolate expression, got {opacity}",
                            row.id
                        )
                    });
                    let stated: Vec<(f64, f64)> = stops
                        .iter()
                        .filter_map(|(zoom, value)| value.as_f64().map(|value| (*zoom, value)))
                        .collect();
                    assert_eq!(
                        stated,
                        expected.to_vec(),
                        "case {case:?}: layer {} must fade over {expected:?}, got {opacity}",
                        row.id
                    );
                }
            }
        }
    }
    assert_eq!(
        forms,
        BTreeSet::from([
            "flat",
            "ramp",
            "class match",
            "stroke",
            "opaque",
            "one opacity",
            "opacity ramp"
        ]),
        "every published paint and opacity form must be exercised, got {forms:?}"
    );
}

/// Two layers of ONE family are painted from their own definitions rather than
/// from the family's: the land-cover surfaces whose fill the published style
/// states per layer each carry a distinct colour, so a class the published map
/// distinguishes is not collapsed into its neighbour.
#[tokio::test]
async fn two_layers_of_one_family_are_painted_their_own_colours() {
    let emulator = Emulator::new();
    // The land-cover layers the published documents state a fill for, all of
    // which read the same tile layer and would collapse into one colour if the
    // family decided it.
    let family = ["landuse_glacier", "landuse_desert", "landuse_urban"];
    let mut compared = 0_usize;

    for (case, path) in style_cases() {
        let document = document(&emulator, &case, &path).await;
        let by_id = layers_by_id(&document);
        let mut colours: BTreeMap<&str, String> = BTreeMap::new();
        for id in family {
            let Some(layer) = by_id.get(id) else {
                continue;
            };
            // The colour the surface comes in at: the literal itself, or the
            // first stop of the interpolation it is stated as.
            let fill = &layer["paint"]["fill-color"];
            let colour = fill
                .as_str()
                .map(ToString::to_string)
                .or_else(|| {
                    interpolation_stops(fill)?
                        .first()
                        .and_then(|(_, colour)| colour.as_str().map(ToString::to_string))
                })
                .unwrap_or_else(|| {
                    panic!("case {case:?}: layer {id} must state a fill colour, got {fill}")
                });
            colours.insert(id, colour);
        }
        if colours.is_empty() {
            continue;
        }
        let distinct: BTreeSet<&String> = colours.values().collect();
        assert_eq!(
            distinct.len(),
            colours.len(),
            "case {case:?}: each land-cover surface is painted its own colour, got {colours:?}"
        );
        compared += 1;
    }
    assert!(
        compared > 0,
        "the family must be compared on the documents that declare it, compared {compared}"
    );
}

/// The layers a release states a LAND-COVER fill for, the ones a reader of the
/// published documents must tell apart from the rest of the ground.
const COVER_LAYERS: [&str; 5] = [
    "landuse_glacier",
    "landuse_desert",
    "landuse_beach",
    "landuse_greenspace",
    "landuse_urban",
];

/// The hue and the saturation the Monochrome releases state their land COVER
/// at, and the hue they state the rest of the scheme at. The two notations
/// differ, which is what makes "the cover is painted from the cover entry"
/// readable in the document at all.
///
/// Source: the colour literals the Monochrome style documents the Maps
/// style-descriptor endpoint publishes carry — the same catalog the layer ids
/// are read from, because the model describes the body no further than `Blob`.
const COVER_HUE: u64 = 120;
const COVER_SATURATION: u64 = 1;
const SCHEME_HUE: u64 = 228;

/// A land-cover surface is painted from the cover entry its own (style, colour
/// scheme) pair states for it, keyed by layer — never from the detail colour
/// the rest of the scheme is written at.
///
/// The Monochrome releases are where that is readable: their cover ramp is
/// written at a hue and a saturation of its own, while everything else in the
/// scheme is written at another, so a surface painted from the scheme's detail
/// entry instead of its own cover entry says so in the literal. Both Monochrome
/// schemes are checked, over every cover layer the documents declare, with a
/// surface that is NOT land cover as the control.
#[tokio::test]
async fn a_cover_surface_is_painted_from_its_schemes_cover_entry() {
    let emulator = Emulator::new();
    let mut checked: BTreeSet<String> = BTreeSet::new();

    for scheme in ColorSchemeKind::ALL {
        let case = format!("{}/{}", MapStyleKind::Monochrome.as_wire(), scheme.as_wire());
        let path = format!(
            "/v2/styles/{}/descriptor?color-scheme={}",
            MapStyleKind::Monochrome.as_wire(),
            scheme.as_wire()
        );
        let document = document(&emulator, &case, &path).await;
        let by_id = layers_by_id(&document);
        for id in COVER_LAYERS {
            let Some(layer) = by_id.get(id) else {
                continue;
            };
            let fill = &layer["paint"]["fill-color"];
            for colour in stated_colours(&case, id, fill) {
                let (hue, saturation) = hue_and_saturation(&case, id, &colour);
                assert_eq!(
                    (hue, saturation),
                    (COVER_HUE, COVER_SATURATION),
                    "case {case:?}: layer {id} is land cover, so it is painted from the \
                     scheme's cover entry at hue {COVER_HUE} and saturation \
                     {COVER_SATURATION}%, got {colour}"
                );
            }
            checked.insert(format!("{case} {id}"));
        }
        // The control: a surface that is not land cover is painted from the
        // entry its tile layer gives it, at the hue the rest of the scheme is
        // written at.
        let water = &by_id["water_fill"]["paint"]["fill-color"];
        for colour in stated_colours(&case, "water_fill", water) {
            let (hue, _) = hue_and_saturation(&case, "water_fill", &colour);
            assert_eq!(
                hue, SCHEME_HUE,
                "case {case:?}: water is painted from the scheme's own entry at hue \
                 {SCHEME_HUE}, got {colour}"
            );
        }
    }

    assert_eq!(
        checked.len(),
        COVER_LAYERS.len() * ColorSchemeKind::ALL.len(),
        "every cover layer must be checked in both schemes, checked {checked:?}"
    );
}

/// Every colour a published fill states: the literal itself, or each stop of
/// the interpolation it is stated as.
fn stated_colours(case: &str, id: &str, fill: &serde_json::Value) -> Vec<String> {
    if let Some(colour) = fill.as_str() {
        return vec![colour.to_string()];
    }
    let stops = interpolation_stops(fill)
        .unwrap_or_else(|| panic!("case {case:?}: layer {id} must state a fill, got {fill}"));
    stops
        .iter()
        .filter_map(|(_, colour)| colour.as_str().map(ToString::to_string))
        .collect()
}

/// The hue and the saturation an `hsl(h, s%, l%)` literal is written at.
fn hue_and_saturation(case: &str, id: &str, colour: &str) -> (u64, u64) {
    let fields: Vec<u64> = colour
        .trim_start_matches("hsl(")
        .trim_end_matches(')')
        .split(',')
        .map(|field| {
            field
                .trim()
                .trim_end_matches('%')
                .parse::<u64>()
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: layer {id} must state an hsl colour, got {colour}: {error}")
                })
        })
        .collect();
    let [hue, saturation, _lightness] = fields[..] else {
        panic!("case {case:?}: layer {id} must state hue, saturation and lightness, got {colour}")
    };
    (hue, saturation)
}
