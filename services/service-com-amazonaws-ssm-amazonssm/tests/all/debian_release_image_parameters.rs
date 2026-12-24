// SPDX-License-Identifier: CC0-1.0

//! The DEBIAN namespace of AWS's published `/aws/service` hierarchy, end to end over both
//! front doors.
//!
//! RULE under test: the id of every image AWS publishes a public Systems Manager parameter for
//! resolves through Parameter Store under the path that publisher publishes it at, and the id
//! it resolves to names an image Amazon EC2 itself serves. For a Debian cloud build that path
//! is `/aws/service/debian/release/<release>/latest/<architecture>`, under either token the
//! release is published by — its number or its codename — so a read of it answers HTTP 200 with
//! the path echoed verbatim, `Type` `String`, the `text` data type its publisher records and an
//! `ami-`-prefixed `Value`, and `DescribeImages` of that value serves exactly one available,
//! public image of that architecture whose own name names the release. A path whose release or
//! architecture that publisher never published resolves nothing, and is refused
//! `ParameterNotFound` rather than served.
//!
//! The hierarchy read serves the same namespace a level at a time: a read of a release's level
//! enumerates what is published under it and pages it at the size the request asks for, which
//! is how a client discovers the architectures a release is published for without knowing the
//! leaf names.
//!
//! Every case goes through the wire a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body for Parameter Store, and an
//! `ec2Query` form POST for the Amazon EC2 read (`OPERATIONS.md`, "Wire protocol"). Nothing
//! reaches into a state struct, and the harness is this crate's own
//! ([`super::public_parameter_catalog`]).
//!
//! The rows span what the rule generalises over — the release, which of its two tokens the path
//! names it by, and the architecture — rather than the one path a template happened to pin; the
//! namespace's own population is read off the hierarchy read, so the table and the catalog
//! cannot disagree about what is published.

use serde_json::json;

use super::parameter_store::{call, error_code, error_message};
use super::public_parameter_catalog::{
    describe_image, element, emulator, is_ami_id, names, read_published, recursive_listing,
    PUBLISHED_DATA_TYPE, PUBLISHED_TYPE,
};

/// The level of AWS's published hierarchy the Debian project publishes its releases under.
const DEBIAN_RELEASE_NAMESPACE: &str = "/aws/service/debian/release";

/// The levels a published Debian path carries, counting from the root separator:
/// `aws/service/debian/release/<release>/latest/<architecture>`.
const PUBLISHED_PATH_LEVELS: usize = 7;

/// The `Image$Name` prefix the Debian project publishes its cloud builds under, which is what a
/// client filtering a describe by name anchors on.
const DEBIAN_IMAGE_NAME_PREFIX: &str = "debian-";

/// One published path to read.
struct Published {
    /// What it is, for a case label.
    case: &'static str,
    /// The token the path names the release by: its number or its codename.
    release_token: &'static str,
    /// The release the build is of, as its own name spells it — the number, whichever token the
    /// path named it by.
    release: &'static str,
    /// The architecture token the path carries (`amd64`, `arm64`).
    architecture_token: &'static str,
    /// The `Image$Architecture` that token names, which is a different word for the same
    /// machine.
    architecture: &'static str,
}

/// The published paths the suites below read.
///
/// SOURCE: the path form the Debian project publishes a release's current AMI id under
/// (`/aws/service/debian/release/<release>/latest/<architecture>`), over the releases and
/// architectures this emulator's published image catalog holds. The rows differ along every
/// level of that path the rule generalises over: both published releases, both tokens a release
/// is named by, and both architectures.
const PUBLISHED: &[Published] = &[
    Published {
        case: "the current stable release by number, 64-bit x86",
        release_token: "13",
        release: "13",
        architecture_token: "amd64",
        architecture: "x86_64",
    },
    Published {
        case: "the same release by its codename, 64-bit Arm",
        release_token: "trixie",
        release: "13",
        architecture_token: "arm64",
        architecture: "arm64",
    },
    Published {
        case: "the previous release by number, 64-bit x86",
        release_token: "12",
        release: "12",
        architecture_token: "amd64",
        architecture: "x86_64",
    },
    Published {
        case: "the previous release by its codename, 64-bit x86",
        release_token: "bookworm",
        release: "12",
        architecture_token: "amd64",
        architecture: "x86_64",
    },
    Published {
        case: "the previous release by number, 64-bit Arm",
        release_token: "12",
        release: "12",
        architecture_token: "arm64",
        architecture: "arm64",
    },
];

/// The published path `/aws/service/debian/release/<release>/latest/<architecture>`.
fn path(release_token: &str, architecture_token: &str) -> String {
    format!("{DEBIAN_RELEASE_NAMESPACE}/{release_token}/latest/{architecture_token}")
}

/// The path of one row.
fn published_path(row: &Published) -> String {
    path(row.release_token, row.architecture_token)
}

/// RULE: every published Debian path resolves through the single read, reported as the `String`
/// parameter its publisher published — the path echoed verbatim, the default data type that
/// publisher records, and an AMI id as its value.
#[tokio::test]
async fn every_published_debian_path_resolves_to_an_image_id() {
    let router = emulator();

    for row in PUBLISHED {
        let case = row.case;
        let asked = published_path(row);
        let reported = read_published(&router, &asked).await;
        assert_eq!(
            reported["Name"].as_str(),
            Some(asked.as_str()),
            "case {case:?}: expected the name asked for, got {reported}"
        );
        assert_eq!(
            reported["Type"].as_str(),
            Some(PUBLISHED_TYPE),
            "case {case:?}: expected Type {PUBLISHED_TYPE}, got {reported}"
        );
        assert_eq!(
            reported["DataType"].as_str(),
            Some(PUBLISHED_DATA_TYPE),
            "case {case:?}: expected the data type its publisher records, got {reported}"
        );
        let value = reported["Value"].as_str().unwrap_or_default();
        assert!(
            is_ami_id(value),
            "case {case:?}: expected an AMI id as the value, got {value:?}"
        );
        // A parameter AWS publishes belongs to no account, so its ARN names none.
        let arn = reported["ARN"].as_str().unwrap_or_default();
        assert!(
            arn.ends_with(asked.trim_start_matches('/')) && arn.contains("::parameter/"),
            "case {case:?}: expected the account-less ARN of a published parameter, got {arn:?}"
        );
    }
}

/// RULE: the id a published path resolves to names an image Amazon EC2 serves — exactly one
/// available, public machine image of the architecture the path names, whose own name names the
/// release it was published for.
#[tokio::test]
async fn the_resolved_id_names_an_image_ec2_serves_for_that_release() {
    let router = emulator();

    for row in PUBLISHED {
        let case = row.case;
        let parameter = read_published(&router, &published_path(row)).await;
        let image_id = parameter["Value"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the read reports a value: {parameter}"))
            .to_string();

        let (status, body) = describe_image(&router, &image_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeImages for {image_id}, got {status} \
             with {body}"
        );
        let reported = |tag: &str| -> String {
            element(&body, tag).unwrap_or_else(|| {
                panic!("case {case:?}: the described image reports {tag}: {body}")
            })
        };
        assert_eq!(
            body.matches("<imageId>").count(),
            1,
            "case {case:?}: expected exactly one image for {image_id}, got {body}"
        );
        for (tag, expected) in [
            ("imageId", image_id.as_str()),
            ("imageState", "available"),
            ("imageType", "machine"),
            ("architecture", row.architecture),
            ("rootDeviceType", "ebs"),
            ("isPublic", "true"),
        ] {
            assert_eq!(
                reported(tag),
                expected,
                "case {case:?}: expected {tag} {expected:?} for {image_id}, got {body}"
            );
        }
        let name = reported("name");
        assert!(
            name.starts_with(DEBIAN_IMAGE_NAME_PREFIX)
                && name.contains(&format!("-{}-", row.release))
                && name.contains(&format!("-{}-", row.architecture_token)),
            "case {case:?}: expected a published Debian name carrying release {:?} and \
             architecture {:?}, got {name:?}",
            row.release,
            row.architecture_token
        );
    }
}

/// RULE: both tokens one release is published under name the SAME build — a client that pins a
/// release by number and one that pins it by codename launch one image, not two — while two
/// releases resolve to different images.
#[tokio::test]
async fn both_release_tokens_resolve_to_the_same_image() {
    let router = emulator();
    let mut resolved_per_release: Vec<(String, String)> = Vec::new();

    // (the number, the codename, the architecture token) of every published release, in each
    // architecture it is published for.
    for (number, codename, architecture_token) in [
        ("13", "trixie", "amd64"),
        ("13", "trixie", "arm64"),
        ("12", "bookworm", "amd64"),
        ("12", "bookworm", "arm64"),
    ] {
        let case = format!("{number} and {codename} on {architecture_token}");
        let by_number = read_published(&router, &path(number, architecture_token)).await;
        let by_codename = read_published(&router, &path(codename, architecture_token)).await;
        let (one, other) = (
            by_number["Value"].as_str().unwrap_or_default().to_string(),
            by_codename["Value"].as_str().unwrap_or_default().to_string(),
        );
        assert_eq!(
            one, other,
            "case {case:?}: expected both release tokens to resolve to one image, got {one:?} \
             and {other:?}"
        );
        resolved_per_release.push((case, one));
    }

    for (left, right) in resolved_per_release
        .iter()
        .zip(resolved_per_release.iter().skip(1))
    {
        assert_ne!(
            left.1, right.1,
            "case {:?} and {:?}: two published builds are two images",
            left.0, right.0
        );
    }
}

/// RULE: a single read of a path this namespace publishes nothing under is refused
/// `ParameterNotFound`, whose message is the empty text the service sends for a name it holds no
/// parameter for — whatever level of the path is the unpublished one.
#[tokio::test]
async fn an_unpublished_debian_path_is_refused_parameter_not_found() {
    let router = emulator();

    let rows: &[(&str, String)] = &[
        (
            "a release the project never published here",
            path("7", "amd64"),
        ),
        (
            "a codename the project never published here",
            path("fictional", "amd64"),
        ),
        (
            "an architecture no build of that release is published for",
            path("12", "sparc64"),
        ),
        (
            "a build level the project publishes nothing at",
            format!("{DEBIAN_RELEASE_NAMESPACE}/12/previous/amd64"),
        ),
    ];

    for (case, name) in rows {
        let (status, body) = call(&router, "GetParameter", &json!({ "Name": name })).await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ParameterNotFound".to_string()),
            "case {case:?}: expected ParameterNotFound for {name}, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            "",
            "case {case:?}: expected no message for {name}, got {body}"
        );
    }
}

/// RULE, read off the namespace itself rather than off the table above: the hierarchy read
/// serves every level of the published tree — the namespace, one release's level, and the level
/// a release publishes its current build at — enumerating what is published under it in the
/// published path form, and pages it at the size the request asks for rather than refusing the
/// path as one no caller may read.
#[tokio::test]
async fn the_namespace_is_served_and_paged_by_path() {
    let router = emulator();
    let case = "the Debian release namespace";
    let enumerated = names(&recursive_listing(&router, case, DEBIAN_RELEASE_NAMESPACE).await);
    assert!(
        !enumerated.is_empty(),
        "case {case:?}: expected the namespace to publish Debian paths, got an empty page"
    );

    for name in &enumerated {
        let levels: Vec<&str> = name.trim_start_matches('/').split('/').collect();
        assert_eq!(
            levels.len(),
            PUBLISHED_PATH_LEVELS,
            "case {case:?}: expected the published path form, got {name:?}"
        );
        let (release, architecture) = (levels[4], levels[6]);
        assert_eq!(
            *name,
            path(release, architecture),
            "case {case:?}: expected the published path form, got {name:?}"
        );
    }

    for row in PUBLISHED {
        let asked = published_path(row);
        assert!(
            enumerated.contains(&asked),
            "case {:?}: expected {asked:?} among the enumerated paths, got {enumerated:?}",
            row.case
        );
    }

    // Every level of the tree is a path the read SERVES: a release's own level reports what is
    // published under it, and nothing published under another release.
    for release_token in ["13", "trixie", "12", "bookworm"] {
        let case = format!("the level of release {release_token}");
        let level = format!("{DEBIAN_RELEASE_NAMESPACE}/{release_token}");
        let under = names(&recursive_listing(&router, &case, &level).await);
        assert!(
            !under.is_empty() && under.iter().all(|name| name.starts_with(&level)),
            "case {case:?}: expected the paths published under {level:?}, got {under:?}"
        );

        // And it pages at the size the request asks for: a page of one hands out a token, and
        // the pages it hands out walk the level without repeating or losing a path.
        let mut paged: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut body = json!({ "Path": level, "Recursive": true, "MaxResults": 1 });
            if let Some(next) = &token {
                body["NextToken"] = json!(next);
            }
            let (status, page) = call(&router, "GetParametersByPath", &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from a page of {level:?}, got {status} with \
                 {page}"
            );
            let reported = page["Parameters"].as_array().cloned().unwrap_or_default();
            assert!(
                reported.len() <= 1,
                "case {case:?}: expected at most one parameter per page, got {page}"
            );
            paged.extend(names(&reported));
            match page["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
            assert!(
                paged.len() <= under.len(),
                "case {case:?}: the pages kept handing out tokens past {} paths",
                under.len()
            );
        }
        assert_eq!(
            paged, under,
            "case {case:?}: expected the paged walk to report the level's paths once each, got \
             {paged:?}"
        );
    }
}
