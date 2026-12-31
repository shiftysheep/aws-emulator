// SPDX-License-Identifier: CC0-1.0

//! The billing bucket and the cache policy a map response reports.
//!
//! Two rules, each pinned over the set of addresses this service answers rather
//! than over one recorded request:
//!
//! * `PricingBucket` is "the pricing bucket for which the request is charged
//!   at" (`GetTileResponse$PricingBucket`, `@required`, bound to
//!   `@httpHeader("x-amz-geo-pricing-bucket")`), so it names a BILLING CLASS of
//!   the service: a tile read is charged in the tile bucket whichever tileset it
//!   addresses, and every other response in the service's base bucket. It is
//!   never the name of the operation that served the response, nor of the
//!   tileset or asset it served.
//! * `CacheControl` is the "header that instructs caching configuration for the
//!   client", so it reports the WHOLE directive list published for what was
//!   served — a freshness lifetime plus any revalidation directive beside it —
//!   and not a prefix of it: a dropped directive tells a cache it may keep
//!   serving a stale asset.
//!
//! Both are read from the catalog in engine state, so these cases check the
//! wire against that state as well as against the spellings a client reads.

use service_com_amazonaws_geomaps_mapsservice::state::{
    ColorSchemeKind, MapStyleKind, VariantKind,
};

use crate::map_assets::{assert_ok, glyph_address, header, Emulator};

/// The response header `PricingBucket` is bound to on `GetTile` and
/// `GetStaticMap`.
const PRICING_BUCKET_HEADER: &str = "x-amz-geo-pricing-bucket";

/// The service's base billing class, which is what a response outside the tile
/// plane is charged in. Written out here so these cases pin the spelling a cost
/// report reads off the wire.
const PRICING_BUCKET_CORE: &str = "Core";

/// The billing class a tile read is charged in.
const PRICING_BUCKET_TILES: &str = "Tiles";

/// A static-map request that frames a small image by centre and zoom: the
/// cheapest render that still exercises the response headers.
const STATIC_MAP: &str = "/v2/static/map?width=256&height=256&center=0,0&zoom=4";

/// Static-map addresses the pricing-bucket rule is driven over: both
/// `FileName`s the modelled pattern (`^map(@2x)?$`) admits, both colour
/// schemes, both styles the `StaticMapStyle` enum names, and the two other
/// framings (a bounding box and bounded positions) — the bucket is a billing
/// class, so none of them may change it.
const STATIC_MAP_CASES: &[&str] = &[
    STATIC_MAP,
    "/v2/static/map@2x?width=256&height=256&center=0,0&zoom=4",
    "/v2/static/map?width=256&height=256&center=0,0&zoom=4&color-scheme=Dark",
    "/v2/static/map?width=256&height=256&center=0,0&zoom=4&style=Satellite",
    "/v2/static/map?width=256&height=256&center=0,0&zoom=4&style=Standard",
    "/v2/static/map?width=640&height=480&bounding-box=-0.2,51.4,0.1,51.6",
    "/v2/static/map?width=256&height=256&bounded-positions=-0.2,51.4,0.1,51.6",
];

/// The tile coordinate the tile cases read, inside every published tileset's
/// zoom range.
const TILE: (u32, u32, u32) = (4, 5, 6);

/// Every tileset the catalog publishes, read from state so a tileset added
/// later is covered without editing a list here.
fn tilesets(emulator: &Emulator) -> Vec<(String, Option<String>, String)> {
    let catalog = emulator.catalog();
    let catalog = catalog.lock();
    catalog
        .tilesets
        .values()
        .map(|record| {
            (
                record.id.clone(),
                record.pricing_bucket.clone(),
                record.cache_control.clone(),
            )
        })
        .collect()
}

/// Every tile read reports the tile billing class, whichever tileset and
/// whichever encoding it addresses — and never the tileset id or the operation
/// name.
#[tokio::test]
async fn a_tile_read_is_charged_in_the_tile_billing_class() {
    let emulator = Emulator::new();
    let (z, x, y) = TILE;
    let published = tilesets(&emulator);
    assert!(
        published.len() > 1,
        "case \"catalog\": the catalog must publish tilesets to read tiles from, \
         got {published:?}"
    );
    for (id, stated, _) in published {
        let path = format!("/v2/tiles/{id}/{z}/{x}/{y}");
        let response = emulator.get(&path).await;
        assert_ok(&path, &response);
        let bucket = header(&response, PRICING_BUCKET_HEADER);
        assert_eq!(
            bucket, PRICING_BUCKET_TILES,
            "case {path:?}: expected {PRICING_BUCKET_TILES}, got {bucket:?}"
        );
        assert_eq!(
            stated.as_deref(),
            Some(bucket.as_str()),
            "case {path:?}: the bucket must come from the catalog record, which states {stated:?}"
        );
        assert_ne!(
            bucket, id,
            "case {path:?}: the bucket is a billing class, not the tileset it served"
        );
        assert_ne!(
            bucket, "GetTile",
            "case {path:?}: the bucket is a billing class, not the operation name"
        );
    }
}

/// Every static-map render is charged in the service's base billing class, for
/// every framing, scaling, style and colour scheme a request can ask for.
#[tokio::test]
async fn a_static_map_render_is_charged_in_the_base_billing_class() {
    let emulator = Emulator::new();
    let stated = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        catalog.pricing_bucket(catalog.static_maps.pricing_bucket.as_ref())
    };
    assert_eq!(
        stated, PRICING_BUCKET_CORE,
        "case \"catalog\": a static map is charged in {PRICING_BUCKET_CORE}, got {stated:?}"
    );
    for path in STATIC_MAP_CASES {
        let response = emulator.get(path).await;
        assert_ok(path, &response);
        let bucket = header(&response, PRICING_BUCKET_HEADER);
        assert_eq!(
            bucket, PRICING_BUCKET_CORE,
            "case {path:?}: expected {PRICING_BUCKET_CORE}, got {bucket:?}"
        );
        assert_eq!(
            bucket, stated,
            "case {path:?}: the bucket must come from the catalog, which states {stated:?}"
        );
        assert_ne!(
            bucket, "GetStaticMap",
            "case {path:?}: the bucket is a billing class, not the operation name"
        );
        assert_ne!(
            bucket, "StaticMaps",
            "case {path:?}: the bucket is a billing class, not the operation's resource"
        );
    }
}

/// Every response reports the WHOLE cache policy published for what it served:
/// the wire value is the catalog's own directive list, directive for directive,
/// with none dropped.
#[tokio::test]
async fn every_response_reports_its_whole_published_cache_policy() {
    let emulator = Emulator::new();
    let (z, x, y) = TILE;
    // Rows: one address per kind of response this service serves, each with the
    // policy its own catalog record publishes — a sprite file, a glyph range, a
    // style descriptor, a static map and every tileset's tiles.
    let mut cases: Vec<(String, String)> = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        let style = MapStyleKind::Standard;
        let scheme = ColorSchemeKind::Light;
        let variant = VariantKind::Default;
        let sheet = catalog
            .sprites
            .get(&(style, scheme, variant))
            .expect("the catalog publishes a sheet per style, scheme and variant");
        let font = catalog
            .fonts
            .values()
            .next()
            .expect("the catalog publishes font stacks");
        let descriptor = catalog
            .styles
            .get(&(style, scheme))
            .expect("the catalog publishes the Standard Light style");
        let mut rows = vec![
            (
                format!(
                    "/v2/styles/{}/{}/{}/sprites/sprites.png",
                    style.as_wire(),
                    scheme.as_wire(),
                    variant.as_wire()
                ),
                sheet.cache_control.clone(),
            ),
            (
                format!(
                    "/v2/styles/{}/{}/{}/sprites/sprites.json",
                    style.as_wire(),
                    scheme.as_wire(),
                    variant.as_wire()
                ),
                sheet.cache_control.clone(),
            ),
            (glyph_address(&font.name, 0, 255), font.cache_control.clone()),
            (
                format!("/v2/styles/{}/descriptor", style.as_wire()),
                descriptor.cache_control.clone(),
            ),
            (STATIC_MAP.to_string(), catalog.static_maps.cache_control.clone()),
        ];
        for record in catalog.tilesets.values() {
            rows.push((
                format!("/v2/tiles/{}/{z}/{x}/{y}", record.id),
                record.cache_control.clone(),
            ));
        }
        rows
    };
    cases.sort();

    for (path, published) in cases {
        let response = emulator.get(&path).await;
        assert_ok(&path, &response);
        let reported = header(&response, "cache-control");
        assert_eq!(
            reported, published,
            "case {path:?}: expected the published policy {published}, got {reported:?}"
        );
        // Every directive the policy publishes reaches the wire: a cache that is
        // handed a prefix of the list keeps a stale asset.
        for directive in published.split(',').map(str::trim) {
            assert!(
                reported
                    .split(',')
                    .map(str::trim)
                    .any(|reported| reported == directive),
                "case {path:?}: the {directive} directive must reach the wire, got {reported:?}"
            );
        }
        assert!(
            reported.split(',').any(|directive| directive
                .trim()
                .starts_with("max-age=")),
            "case {path:?}: a cache policy states a freshness lifetime, got {reported:?}"
        );
    }
}

/// The discriminating case of the same rule: the sprite asset's published
/// policy carries MORE than one directive, and a response that served a sprite
/// file carries all of them — a revalidation directive beside the freshness
/// lifetime, not the lifetime alone.
#[tokio::test]
async fn a_sprite_file_reports_its_revalidation_directive_too() {
    let emulator = Emulator::new();
    let published: Vec<String> = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        catalog
            .sprites
            .get(&(
                MapStyleKind::Standard,
                ColorSchemeKind::Light,
                VariantKind::Default,
            ))
            .expect("the catalog publishes a sheet per style, scheme and variant")
            .cache_control
            .split(',')
            .map(|directive| directive.trim().to_string())
            .collect()
    };
    assert!(
        published.len() > 1,
        "case \"catalog\": a sprite asset publishes a directive list, got {published:?}"
    );

    // Rows: every sheet the catalog publishes, read as both of its paired files
    // at both pixel ratios — the policy belongs to the asset, so no address of
    // it may report less of the list.
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for variant in VariantKind::ALL {
                for file in [
                    "sprites.png",
                    "sprites@2x.png",
                    "sprites.json",
                    "sprites@2x.json",
                ] {
                    let path = format!(
                        "/v2/styles/{}/{}/{}/sprites/{file}",
                        style.as_wire(),
                        scheme.as_wire(),
                        variant.as_wire()
                    );
                    let response = emulator.get(&path).await;
                    assert_ok(&path, &response);
                    let reported = header(&response, "cache-control");
                    let directives: Vec<String> = reported
                        .split(',')
                        .map(|directive| directive.trim().to_string())
                        .collect();
                    assert_eq!(
                        directives, published,
                        "case {path:?}: expected the published list {published:?}, \
                         got {directives:?}"
                    );
                    assert!(
                        directives.iter().any(|directive| directive == "must-revalidate"),
                        "case {path:?}: a sprite asset must be revalidated once stale, \
                         got {reported:?}"
                    );
                }
            }
        }
    }
}
