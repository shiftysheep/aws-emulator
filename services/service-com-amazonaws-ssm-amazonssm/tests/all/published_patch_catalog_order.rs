// SPDX-License-Identifier: CC0-1.0

//! The ORDER the published patch catalogue is reported in, read through
//! `DescribeAvailablePatches` and `DescribeEffectivePatchesForPatchBaseline`.
//!
//! `all/published_reference_catalogs.rs` pins what each record of that catalogue carries;
//! this suite pins the sequence the two reads of it report: the catalogue is published data,
//! so the order follows from the records themselves — the EARLIEST published release first
//! and, within one release, the record whose catalogue id sorts first — and not from the
//! instant a read is made. That is why the vendor's own published articles lead a read of
//! the product they apply to instead of being displaced by the monthly stand-in records this
//! crate fills the rest of the catalogue with, and why two reads, and the two different
//! reads, agree on the sequence.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router. Nothing reaches into the state struct, so what a read
//! reports is what the wire reports.

use serde_json::{json, Value};

use crate::available_patches::{all_patches, member, request};
use crate::parameter_store::router;
use crate::published_reference_catalogs::{create_baseline, effective_patches};

/// The one operating system an effective-patch read applies to: "Applies to patch baselines
/// for Windows only" (`smithy_query(query="operation",
/// operation="DescribeEffectivePatchesForPatchBaseline")`).
const WINDOWS: &str = "WINDOWS";

/// Where the article a Knowledge Base id names is published: "the URL where more information
/// can be obtained about the patch" (`Patch$ContentUrl`), addressed by the digits of that id.
const KB_ARTICLE_URL: &str = "https://support.microsoft.com/en-us/kb/";

/// The filters one read of the catalogue carries, as `(key, values)` pairs.
type Filters = &'static [(&'static str, &'static [&'static str])];

/// The release instant and catalogue id of one reported record, which is the pair the
/// catalogue's order is taken from.
fn position(case: &str, patch: &Value) -> (f64, String) {
    let released = patch["ReleaseDate"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case}: every record carries its release instant, got {patch}"));
    let id = member(patch, "Id")
        .unwrap_or_else(|| panic!("case {case}: every record names itself, got {patch}"))
        .to_string();
    (released, id)
}

/// Asserts `patches` are in the catalogue's own order: earliest release first and, within one
/// release, by catalogue id.
fn assert_catalogue_order(case: &str, patches: &[Value]) {
    assert!(
        patches.len() > 1,
        "case {case}: the read must report records to be ordered, got {}",
        patches.len()
    );
    for pair in patches.windows(2) {
        let (earlier, earlier_id) = position(case, &pair[0]);
        let (later, later_id) = position(case, &pair[1]);
        assert!(
            earlier <= later,
            "case {case}: expected the earlier release first, got {earlier} before {later} \
             ({earlier_id} before {later_id})"
        );
        if earlier == later {
            assert!(
                earlier_id < later_id,
                "case {case}: expected records of one release in catalogue-id order, got \
                 {earlier_id:?} before {later_id:?}"
            );
        }
    }
}

/// RULE: a catalogue read reports the published records in the catalogue's own order —
/// earliest release first, then by the catalogue id each record is published under —
/// whatever the read is narrowed by.
///
/// The rows differ along what the rule generalises over: how the read is narrowed (not at
/// all for one operating system's own catalogue, by product, by one article, by
/// classification, by a pair of keys), which catalogue is addressed (the Windows operating
/// system, a Microsoft application, a Linux distribution whose records are package updates),
/// and how many records that leaves.
#[tokio::test]
async fn a_catalogue_read_reports_the_records_in_the_catalogues_own_order() {
    let router = router();

    let rows: &[(&str, Filters)] = &[
        ("one Windows product", &[("PRODUCT", &["Windows7"])]),
        (
            "the newest server product",
            &[("PRODUCT", &["WindowsServer2025"])],
        ),
        ("one article", &[("PATCH_ID", &["KB976932"])]),
        (
            "one classification of one product",
            &[
                ("PRODUCT", &["WindowsServer2008R2"]),
                ("CLASSIFICATION", &["ServicePacks"]),
            ],
        ),
        (
            "a Microsoft application",
            &[("PATCH_SET", &["APPLICATION"]), ("PRODUCT", &["Office 2010"])],
        ),
        (
            "a Linux catalogue of package updates",
            &[("PRODUCT", &["AmazonLinux2018.03"])],
        ),
    ];

    for (case, filters) in rows {
        let patches = all_patches(&router, case, &request(filters)).await;
        assert_catalogue_order(case, &patches);

        // The order is the catalogue's rather than one read's, so reading again reports the
        // same sequence.
        let again = all_patches(&router, case, &request(filters)).await;
        let sequence: Vec<(f64, String)> = patches.iter().map(|patch| position(case, patch)).collect();
        let repeated: Vec<(f64, String)> = again.iter().map(|patch| position(case, patch)).collect();
        assert_eq!(
            sequence, repeated,
            "case {case}: expected the same sequence on a second read, got {} records against \
             {}",
            sequence.len(),
            repeated.len()
        );
    }
}

/// RULE, the consequence a client sees: the article the vendor published longest ago for a
/// product LEADS the read of that product — the stand-in records this crate fills the rest of
/// the catalogue with never displace a published one.
///
/// The rows are one product per Windows product line the catalogue holds published articles
/// for, with the article it published earliest for it. Source: the published Windows
/// catalogue this crate seeds (`src/state/published_windows_updates.rs`), whose records carry
/// the vendor's own article ids and release days; the products below span the client and
/// server lines and include entries no recorded read named.
#[tokio::test]
async fn the_earliest_published_article_leads_the_read_of_its_product() {
    let router = router();

    let rows: &[(&str, &str)] = &[
        // The two products whose records a recorded catalogue read reports.
        ("WindowsServer2025", "KB5044030"),
        ("WindowsServer2022", "KB5006364"),
        // The products no recorded catalogue read named, whose earliest published articles
        // are the service pack of 2009, the runtime update of 2015 and the three cumulative
        // updates of 2017.
        ("Windows7", "KB972455"),
        ("WindowsServer2008R2", "KB972455"),
        ("Windows8.1", "KB2999226"),
        ("WindowsServer2012R2", "KB4012216"),
        ("WindowsServer2016", "KB4013429"),
        ("Windows10", "KB4012606"),
    ];

    for (product, article) in rows {
        let case = format!("{product} led by {article}");
        let case = case.as_str();
        let patches = all_patches(&router, case, &request(&[("PRODUCT", &[product])])).await;
        assert_catalogue_order(case, &patches);

        let leading = patches
            .first()
            .unwrap_or_else(|| panic!("case {case}: the product holds records, got none"));
        assert_eq!(
            member(leading, "KbNumber"),
            Some(*article),
            "case {case}: expected the earliest published article to lead the read, got \
             {leading}"
        );
        assert_eq!(
            member(leading, "ContentUrl"),
            Some(format!("{KB_ARTICLE_URL}{}", article.trim_start_matches("KB")).as_str()),
            "case {case}: expected the article URL of {article}, got {leading}"
        );
        let (leading_release, _) = position(case, leading);
        let earliest = patches
            .iter()
            .map(|patch| position(case, patch).0)
            .fold(f64::INFINITY, f64::min);
        assert_eq!(
            leading_release, earliest,
            "case {case}: expected the leading record to carry the earliest release instant \
             the read reports, got {leading_release} against {earliest}"
        );
    }
}

/// RULE, over the OTHER read of the same catalogue: an effective-patch read of a baseline
/// reports its records in that same order, so the two reads agree on the sequence of the
/// records they both report.
#[tokio::test]
async fn a_baseline_read_reports_the_catalogue_in_the_same_order() {
    let router = router();
    let case = "a baseline whose rule selects one product";

    let baseline = create_baseline(
        &router,
        case,
        &json!({
            "Name": "Catalogue.Order.Windows7",
            "OperatingSystem": WINDOWS,
            "ApprovalRules": { "PatchRules": [{
                "PatchFilterGroup": { "PatchFilters": [
                    { "Key": "PRODUCT", "Values": ["Windows7"] },
                ]},
                "ApproveAfterDays": 0,
            }]},
        }),
    )
    .await;

    let effective = effective_patches(&router, case, &baseline).await;
    let records: Vec<Value> = effective
        .iter()
        .map(|entry| entry["Patch"].clone())
        .collect();
    assert_catalogue_order(case, &records);

    // The records the baseline read and the catalogue read both report come out in the same
    // relative order, which is what makes it ONE order rather than one per read.
    let catalogue = all_patches(&router, case, &request(&[("PRODUCT", &["Windows7"])])).await;
    let shared: Vec<String> = records
        .iter()
        .filter_map(|patch| member(patch, "Id").map(str::to_string))
        .collect();
    let in_catalogue: Vec<String> = catalogue
        .iter()
        .filter_map(|patch| member(patch, "Id").map(str::to_string))
        .filter(|id| shared.contains(id))
        .collect();
    assert_eq!(
        shared, in_catalogue,
        "case {case}: expected both reads to report the shared records in one order, got {} \
         against {} ids",
        shared.len(),
        in_catalogue.len()
    );
}
