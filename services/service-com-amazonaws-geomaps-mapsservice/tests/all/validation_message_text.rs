// SPDX-License-Identifier: CC0-1.0

//! The TEXT of the two refusals whose sentence names a rule the model cannot
//! express, over the whole class of inputs each rule covers rather than over one
//! request.
//!
//! The rules these cases pin:
//!
//! * `PoliticalView` is read against TWO independent rules — the value has to be
//!   a country code of the ISO 3166 standards, and it has to name one of the
//!   political views published for the style asked for — so a value that breaks
//!   both is answered with one `fieldList` entry per rule, both naming that
//!   member, in that order, and the first of them is also the exception's
//!   `message`;
//! * a refusal cites the publication that lists the values it refused against:
//!   the standards' own country-code register for a code, this service's
//!   documentation for the views it draws;
//! * a zoom outside the pyramid the addressed tileset serves names the MEMBER
//!   and the interval its value had to land in, with the interval read from the
//!   addressed tileset, so every tileset states its own.

use service_com_amazonaws_geomaps_mapsservice::state::boundaries::supported_views;
use service_com_amazonaws_geomaps_mapsservice::state::MapStyleKind;

use crate::map_assets::{assert_ok, body_text, header, Emulator};

/// A refusal as a client reads it off the wire: the status, the error code, the
/// `message`, the `reason` and every `fieldList` entry in order.
struct Refusal {
    status: u16,
    code: String,
    message: String,
    reason: String,
    field_list: Vec<(String, String)>,
}

/// Read the refusal `path` answers with. The envelope itself (400,
/// `ValidationException`, the three `@required` members present) is pinned by
/// `refusal_envelope.rs`; this reader is about the sentences inside it.
async fn refusal(emulator: &Emulator, case: &str, path: &str) -> Refusal {
    let response = emulator.get(path).await;
    let body = body_text(&response);
    let document: serde_json::Value = serde_json::from_slice(response.body()).unwrap_or_else(
        |error| panic!("case {case:?}: a refusal must be JSON, got {error}: {body}"),
    );
    let text = |node: &serde_json::Value, member: &str| {
        node.get(member)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case:?}: a ValidationException must carry {member}, got {body}")
            })
            .to_string()
    };
    let field_list = document
        .get("fieldList")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a ValidationException must carry fieldList, got {body}")
        })
        .iter()
        .map(|entry| (text(entry, "name"), text(entry, "message")))
        .collect();
    Refusal {
        status: response.status().as_u16(),
        code: header(&response, "x-amzn-errortype"),
        message: text(&document, "message"),
        reason: text(&document, "reason"),
        field_list,
    }
}

/// The sentence a value that is not a country code earns, for `value`.
fn not_a_country_code(value: &str) -> String {
    format!(
        "'PoliticalView' must contain a valid country code in compliance with ISO-3166-1-Alpha-2 \
         or ISO-3166-1-Alpha-3 standards. {value} is not a valid country code. For more \
         information on the supported country codes, see \
         https://www.iso.org/iso-3166-country-codes.html."
    )
}

/// The sentence a code that names no published political view earns, for
/// `value` and the style it was asked for.
fn not_a_published_view(value: &str, style: &str) -> String {
    format!(
        "{value} is not a supported political view for style {style}. For more information about \
         the list of supported political views, see \
         https://docs.aws.amazon.com/location/latest/developerguide/\
         maps-localization-internationalization.html."
    )
}

/// Which of the two `PoliticalView` rules a value breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Broken {
    /// Not a country code of the standards, and so not a published view either.
    Both,
    /// A well-formed country code that names no published view.
    ViewOnly,
}

/// A value outside either rule is refused with one entry per rule it broke, and
/// a value inside both is served.
///
/// Rows span what the rules generalise over: the token's length (below, at and
/// above the two and three characters a code is written in), its case (a
/// published code in the wrong case, which the published set is sensitive to),
/// its characters (digits and punctuation, which no code carries) and whether a
/// well-formed code is one the service draws a view for.
#[tokio::test]
async fn a_political_view_is_refused_once_per_rule_it_breaks() {
    let emulator = Emulator::new();
    // Row = (the value as the client sends it, the rules it breaks). The
    // well-formed-but-unpublished codes are country codes the ISO register
    // carries that the member's documentation does not list as a view.
    let rows: &[(&str, Broken)] = &[
        ("tur", Broken::Both),
        ("ind", Broken::Both),
        ("Tur", Broken::Both),
        ("T", Broken::Both),
        ("TURK", Broken::Both),
        ("TURKEY", Broken::Both),
        ("T1", Broken::Both),
        ("TU-", Broken::Both),
        ("USA", Broken::ViewOnly),
        ("CHN", Broken::ViewOnly),
        ("DE", Broken::ViewOnly),
        ("FR", Broken::ViewOnly),
    ];
    let style = "Standard";
    for (value, broken) in rows {
        let case = format!("political-view={value:?}");
        let refused = refusal(
            &emulator,
            &case,
            &format!("/v2/styles/{style}/descriptor?political-view={value}"),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a validation failure is a 400, got {}",
            refused.status
        );
        assert_eq!(
            refused.code, "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            refused.code
        );
        assert_eq!(
            refused.reason, "FieldValidationFailed",
            "case {case:?}: expected FieldValidationFailed, got {:?}",
            refused.reason
        );
        let expected: Vec<(String, String)> = match broken {
            Broken::Both => vec![
                ("PoliticalView".to_string(), not_a_country_code(value)),
                (
                    "PoliticalView".to_string(),
                    not_a_published_view(value, style),
                ),
            ],
            Broken::ViewOnly => vec![(
                "PoliticalView".to_string(),
                not_a_published_view(value, style),
            )],
        };
        assert_eq!(
            refused.field_list, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.field_list
        );
        // `Message` states the first field that failed, so a client that reads
        // only the message still reads a sentence the field list repeats.
        assert_eq!(
            refused.message, expected[0].1,
            "case {case:?}: expected {:?}, got {:?}",
            expected[0].1, refused.message
        );
    }
}

/// The unpublished-view sentence names the style the request asked for, over
/// every style this service publishes a descriptor for.
#[tokio::test]
async fn the_unpublished_view_sentence_names_the_requested_style() {
    let emulator = Emulator::new();
    // Every map style the service publishes, so a style added later is covered
    // without this list changing.
    let styles: Vec<&str> = MapStyleKind::ALL.iter().map(|style| style.as_wire()).collect();
    assert!(
        styles.len() > 1,
        "the catalogue must publish several styles, got {styles:?}"
    );
    for style in &styles {
        let case = format!("{style} political-view=USA");
        let refused = refusal(
            &emulator,
            &case,
            &format!("/v2/styles/{style}/descriptor?political-view=USA"),
        )
        .await;
        assert_eq!(
            refused.message,
            not_a_published_view("USA", style),
            "case {case:?}: expected {:?}, got {:?}",
            not_a_published_view("USA", style),
            refused.message
        );
    }
}

/// Every published political view is SERVED, in the case it is published in:
/// the other side of the rule above.
#[tokio::test]
async fn every_published_political_view_is_served() {
    let emulator = Emulator::new();
    for view in supported_views() {
        let path = format!("/v2/styles/Standard/descriptor?political-view={view}");
        let response = emulator.get(&path).await;
        assert_ok(&path, &response);
    }
}

/// A zoom outside the interval the addressed tileset serves is refused naming
/// the member and that interval, and the highest zoom it does serve is served.
///
/// Rows are every published tileset, so each states the interval of the tileset
/// the request addressed rather than one shared number.
#[tokio::test]
async fn a_zoom_outside_the_addressed_tileset_states_its_interval() {
    let emulator = Emulator::new();
    let tilesets: Vec<(String, u32, u32)> = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        catalog
            .tilesets
            .values()
            .map(|tileset| (tileset.id.clone(), tileset.min_zoom, tileset.max_zoom))
            .collect()
    };
    assert!(
        tilesets.len() > 1,
        "the catalogue must publish several tilesets, got {tilesets:?}"
    );
    for (id, min_zoom, max_zoom) in tilesets {
        let expected = format!("'Z' must be between {min_zoom} and {max_zoom}.");
        // One past the top of the pyramid, and far past it.
        for z in [max_zoom + 1, max_zoom + 7] {
            let case = format!("{id} z={z}");
            let refused = refusal(&emulator, &case, &format!("/v2/tiles/{id}/{z}/0/0")).await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: a zoom outside the tileset is a 400, got {}",
                refused.status
            );
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
            assert_eq!(
                refused.field_list,
                vec![("Z".to_string(), expected.clone())],
                "case {case:?}: expected one entry naming Z, got {:?}",
                refused.field_list
            );
        }
        // The other side: the ends of the interval ARE served.
        for z in [min_zoom, max_zoom] {
            let path = format!("/v2/tiles/{id}/{z}/0/0");
            let response = emulator.get(&path).await;
            assert_ok(&path, &response);
        }
    }
}
