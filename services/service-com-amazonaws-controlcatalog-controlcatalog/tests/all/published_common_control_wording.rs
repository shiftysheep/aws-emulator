// SPDX-License-Identifier: CC0-1.0

//! The paragraph each common control is served with, and the whole set an objective
//! publishes.
//!
//! The rule under test: a common control's `Description` is the paragraph the Control
//! Catalog publishes for the identifier its ARN carries — `CommonControlSummary` requires
//! `Name` "The name of the common control" and `Description` "The description of the
//! common control", and neither has a request- or state-derived part
//! (`smithy_query(query="shape", shape="CommonControlSummary",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`)
//! — and a listing narrowed to an objective carries every common control published under
//! it and no record of the emulator's own making. A paraphrase of the published paragraph
//! makes a client re-publish control text the catalog never published, and a record served
//! under an identifier this project derived is a reference no other call of the catalog
//! resolves, so both are visible only by matching an element on its `Arn` and reading the
//! record.
//!
//! Each test is a TABLE rather than one entry picked by hand. The wording rows span seven
//! objectives and three owning domains, and differ in the LENGTH and the form of the
//! published paragraph (one sentence, two, three, and a single long sentence); the set rows
//! differ in the SIZE of the published set (two, three and seven). Rows the issues this
//! suite closes did not cite — the asset-inventory, backup and retention entries — are
//! covered beside the ones they did.
//!
//! The key-management rows live here rather than in
//! `published_catalog_identity::PUBLISHED_ENTRIES`, which is where a recorded entry's
//! published text otherwise belongs: a common-control row of that table is cross-checked
//! against the WHOLE published set of its objective, naming every record in it, and these
//! rows are read back one identifier at a time.

use std::collections::BTreeSet;

use crate::control_catalog::{at_path, catalog_kind_arn, drain, Emulator};

/// The `common-control` kind, as a catalog ARN spells it.
const COMMON_CONTROL: &str = "common-control";
/// The `objective` kind, as a catalog ARN spells it.
const OBJECTIVE: &str = "objective";

/// One common control, by the identity the catalog publishes it under.
///
/// Source: the Control Catalog's own published common-control library, which a recorded
/// `ListCommonControls` page quotes for each identifier below (the provenance
/// `src/state/published_ontology.rs`'s header records for the same entries).
struct PublishedWording {
    identifier: &'static str,
    name: &'static str,
    description: &'static str,
}

/// The common controls whose published name AND paragraph the catalog records, spanning
/// six objectives of three domains and paragraphs of one, two and three sentences.
const PUBLISHED_WORDING: &[PublishedWording] = &[
    // The three the catalog publishes under the data-encryption objective.
    PublishedWording {
        identifier: "8h6ihjjoy6hwwk7sba1ex4yr4",
        name: "Encrypt data at rest",
        description: "Define, document, and implement encryption processes and solutions \
                      to protect data at rest with appropriate cryptographic methods, \
                      strengths, and key management practices. This includes the use of \
                      both logical and disk-level encryption mechanisms.",
    },
    PublishedWording {
        identifier: "9z28p820q5jdcbs4l6u0jrbjs",
        name: "Encrypt data in transit",
        description: "Define, document, and implement encryption policies, processes, and \
                      solutions to secure data in transit via any communication \
                      mechanisms, and enforce the use of secure platforms, applications, \
                      and tools when transmitting or sharing data between systems and \
                      parties, and over trusted and untrusted networks.",
    },
    PublishedWording {
        identifier: "6mn0c6gjithof5ehkf20ot45",
        name: "Secure encryption protocols",
        description: "Define appropriate standards and algorithms for encrypting and \
                      decrypting data. This involves identification of authorized \
                      encryption protocols based on data sensitivity, security \
                      requirements, and implementation considerations.",
    },
    // All seven the catalog publishes under the cryptographic-key-management objective, in
    // the order the key lifecycle runs: each keyed to the identifier a recorded page for
    // the objective carries it under — a record is never read under a neighbouring
    // record's identifier.
    PublishedWording {
        identifier: "c2h49as2hqd6saatmiba3zle8",
        name: "Key generation",
        description: "Create new cryptographic keys based on established criteria, such as \
                      key length and randomness. Use appropriate cryptographic methods to \
                      generate strong and unique keys.",
    },
    PublishedWording {
        identifier: "1iqk9nq631bzekw37u2lltruq",
        name: "Key distribution",
        description: "Securely distribute cryptographic keys to authorized users and \
                      devices. Select appropriate key distribution methods including secure \
                      protocols to prevent unauthorized access.",
    },
    PublishedWording {
        identifier: "415gx5sriza6sq2jtmxdkby1u",
        name: "Key storage",
        description: "Store cryptographic keys securely to prevent loss or theft. Select \
                      appropriate key storage mechanisms, such as hardware security \
                      modules or key management systems, and implement access controls to \
                      protect keys from unauthorized access.",
    },
    PublishedWording {
        identifier: "6t8w2wjlti9bo06g9ouomz7al",
        name: "Key rotation",
        description: "Replace old or expired cryptographic keys with new ones to prevent \
                      unauthorized data access or compromise. Establish key rotation \
                      policies and procedures and selecting appropriate key rotation \
                      methods and schedule.",
    },
    PublishedWording {
        identifier: "avq8a325v0wcin32ggdolysoc",
        name: "Key destruction",
        description: "Securely destroy cryptographic keys when they are expired, no longer \
                      needed, or have been compromised. Implement appropriate key \
                      destruction methods, such as physical destruction or cryptographic \
                      erasure.",
    },
    PublishedWording {
        identifier: "2yc35ur3imug41z6r0vzz6oap",
        name: "Key and certificate management and documentation",
        description: "Implement key and certificate management policies and procedures \
                      including inventory tracking, protection, handling, generation, \
                      distribution, substitution, storage, rotation, destruction, \
                      recovery, usage and sharing of cryptographic keys. Outline custodian \
                      responsibilities and acknowledgement requirements.",
    },
    PublishedWording {
        identifier: "e3f0gb7mtp8fs0b81vqx882w1",
        name: "Key recovery",
        description: "Define, document, and implement procedures for recovering \
                      cryptographic keys that have been lost or compromised.",
    },
    // Two entries of the same domain under other objectives, and one of the asset
    // management domain: the rule is the library's, not these three objectives'.
    PublishedWording {
        identifier: "69j1wukdrzz7wubby8863bwed",
        name: "Data backup procedures",
        description: "Define, document, and implement processes for data backup, including \
                      determining what type of data to back up and how often. Test as part \
                      of organization backup and recovery plans.",
    },
    PublishedWording {
        identifier: "2x8lnap9dmj8q5mw1d7eig0d1",
        name: "Secure disposal of data",
        description: "Define, document, and implement procedures for secure deletion of \
                      data from media, printed and digitally stored. This involves \
                      rendering the data unreadable via wiping, clearing, degaussing, \
                      shredding, etc. Ensure data disposal aligns with asset management \
                      and disposal procedures.",
    },
    PublishedWording {
        identifier: "1ukpmkewk4i92tjmhsvewi4y7",
        name: "Inventory of authorized assets and automated discovery",
        description: "Maintain an asset inventory of organization authorized and existing \
                      hardware, software, and media. Where possible, utilize automated \
                      tools to facilitate the discovery and ongoing tracking of such \
                      assets.",
    },
    // Three records of the identity-management objective, of the identity and access
    // management domain — a third domain, and an objective whose records a recorded page
    // for it quotes under identifiers that neighbour each other on the same page, which is
    // where a record read off its neighbour's row is invisible to a count or an ARN check.
    PublishedWording {
        identifier: "c7bwq3g3wz18ex8m2xqgr77lj",
        name: "Temporary and just-in-time (JIT) access provisioning",
        description: "Grant temporary, minimally necessary access to resources only when \
                      explicitly requested and approved for each use. Automate the access \
                      request and approval process based on defined rules and policies \
                      where possible. Log all requests for access and user activity while \
                      in use.",
    },
    PublishedWording {
        identifier: "4gywlbmv92f1ni0q3bs9xhmfp",
        name: "Role-based access control (RBAC)",
        description: "Restrict access to sensitive information and resources based on an \
                      individual's role within the organization.",
    },
    PublishedWording {
        identifier: "70b0wfs9xvqey2um7ev7ipm5i",
        name: "Identity federation and single sign-on",
        description: "Enable users to access multiple applications and resources using a \
                      single set of login credentials using identify federation or single \
                      sign-on solutions.",
    },
    // A record of the authentication objective — a seventh objective of the same domain —
    // whose published paragraph is a single sentence naming the two subjects it covers.
    // This is the shape of row a paraphrase hides behind: the subject is recognisable in a
    // rewrite, so only a character-for-character read of the paragraph shows it.
    PublishedWording {
        identifier: "ae752lw2nxmap2m7cr6j3pygu",
        name: "Secure session management",
        description: "Manage user sessions securely, including the length of time a \
                      session can remain active, and how often users must re-authenticate.",
    },
];

/// One objective, with the WHOLE common-control set the catalog publishes under it.
///
/// Source: the Control Catalog's own published ontology, as a recorded
/// `ListCommonControls` page narrowed to each objective ARN enumerates it.
struct PublishedSet {
    objective: &'static str,
    common_controls: &'static [&'static str],
}

/// Three objectives of the data protection domain whose whole published set the catalog
/// records, of three different sizes.
const PUBLISHED_SETS: &[PublishedSet] = &[
    // The data-encryption objective: stored data, data on the wire, and the standards and
    // algorithms either is carried out with.
    PublishedSet {
        objective: "6zexoeom75aipfqx1qfamrld7",
        common_controls: &[
            "6mn0c6gjithof5ehkf20ot45",
            "8h6ihjjoy6hwwk7sba1ex4yr4",
            "9z28p820q5jdcbs4l6u0jrbjs",
        ],
    },
    // The cryptographic-key-management objective: the seven records the catalog publishes
    // under it, which is what fixes that NOTHING else is served there.
    PublishedSet {
        objective: "bfdbiwlvw3h0qvaeom9s1hrha",
        common_controls: &[
            "1iqk9nq631bzekw37u2lltruq",
            "2yc35ur3imug41z6r0vzz6oap",
            "415gx5sriza6sq2jtmxdkby1u",
            "6t8w2wjlti9bo06g9ouomz7al",
            "avq8a325v0wcin32ggdolysoc",
            "c2h49as2hqd6saatmiba3zle8",
            "e3f0gb7mtp8fs0b81vqx882w1",
        ],
    },
    // The data-backup-and-recovery objective: backing data up, and restoring it.
    PublishedSet {
        objective: "520c82jer41cccy0v1yk0y2b4",
        common_controls: &["69j1wukdrzz7wubby8863bwed", "jqoy5yap29a2hykfswp7t5ka"],
    },
];

/// The names the catalog publishes for the key-management records it names in a recorded
/// page: `(identifier, published name)`.
const PUBLISHED_KEY_MANAGEMENT_NAMES: &[(&str, &str)] = &[
    ("c2h49as2hqd6saatmiba3zle8", "Key generation"),
    ("1iqk9nq631bzekw37u2lltruq", "Key distribution"),
    ("415gx5sriza6sq2jtmxdkby1u", "Key storage"),
    ("6t8w2wjlti9bo06g9ouomz7al", "Key rotation"),
    ("avq8a325v0wcin32ggdolysoc", "Key destruction"),
    (
        "2yc35ur3imug41z6r0vzz6oap",
        "Key and certificate management and documentation",
    ),
    ("e3f0gb7mtp8fs0b81vqx882w1", "Key recovery"),
];

/// Every page size a set is walked with: the whole set at once, one entry at a time (so
/// the filter's `NextToken` is resumed), and a size that splits the larger set unevenly.
const PAGE_SIZES: [Option<u32>; 3] = [None, Some(1), Some(3)];

/// The common controls an objective filter returns, drained across pages.
async fn common_controls_of(
    emulator: &Emulator,
    objective_arn: &str,
    page_size: Option<u32>,
) -> Vec<serde_json::Value> {
    let body =
        format!(r#"{{"CommonControlFilter":{{"Objectives":[{{"Arn":"{objective_arn}"}}]}}}}"#);
    drain(emulator, "/common-controls", "CommonControls", page_size, &body).await
}

/// A common control is served with the paragraph the catalog publishes for its identifier,
/// character for character, in the unfiltered listing and in the one its objective narrows.
#[tokio::test]
async fn a_common_control_carries_the_published_paragraph_for_its_identifier() {
    let emulator = Emulator::new();
    let whole = drain(&emulator, "/common-controls", "CommonControls", None, "{}").await;

    for row in PUBLISHED_WORDING {
        let arn = catalog_kind_arn(COMMON_CONTROL, row.identifier);
        let case = format!("common control {}", row.identifier);
        let entry = whole
            .iter()
            .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
            .unwrap_or_else(|| panic!("case {case}: the library must publish {arn}"));

        assert_eq!(
            at_path(entry, &["Name"]),
            Some(row.name),
            "case {case}: expected the published name {:?}, got {:?}",
            row.name,
            at_path(entry, &["Name"])
        );
        assert_eq!(
            at_path(entry, &["Description"]),
            Some(row.description),
            "case {case}: expected the published paragraph {:?}, got {:?}",
            row.description,
            at_path(entry, &["Description"])
        );

        // The same record, reached the way a client reaches it: through the objective ARN
        // it harvested, which is where a paraphrase was visible.
        let objective_arn = at_path(entry, &["Objective", "Arn"])
            .unwrap_or_else(|| panic!("case {case}: the record reports its objective"))
            .to_string();
        let narrowed = common_controls_of(&emulator, &objective_arn, None).await;
        let filtered = narrowed
            .iter()
            .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
            .unwrap_or_else(|| {
                panic!("case {case}: the objective's own page must carry {arn}")
            });
        assert_eq!(
            at_path(filtered, &["Description"]),
            Some(row.description),
            "case {case}: the filtered page must carry the published paragraph {:?}, got {:?}",
            row.description,
            at_path(filtered, &["Description"])
        );
    }
}

/// An objective filter enumerates EXACTLY the common controls the catalog publishes under
/// that objective — none of them missing, and no record of the emulator's own making
/// beside them — at every page size.
#[tokio::test]
async fn an_objective_carries_its_whole_published_set_and_nothing_else() {
    let emulator = Emulator::new();

    for row in PUBLISHED_SETS {
        let objective_arn = catalog_kind_arn(OBJECTIVE, row.objective);
        let expected: BTreeSet<String> = row
            .common_controls
            .iter()
            .map(|identifier| catalog_kind_arn(COMMON_CONTROL, identifier))
            .collect();

        for page_size in PAGE_SIZES {
            let case = format!("objective {} maxResults={page_size:?}", row.objective);
            let served = common_controls_of(&emulator, &objective_arn, page_size).await;
            let served_arns: BTreeSet<String> = served
                .iter()
                .filter_map(|item| at_path(item, &["Arn"]))
                .map(str::to_string)
                .collect();
            assert_eq!(
                served_arns, expected,
                "case {case}: expected exactly the published set {expected:?}, got \
                 {served_arns:?}"
            );
        }
    }
}

/// Each key-management record the catalog names in a recorded page is served under THAT
/// name, and reports the objective and the domain that publish it.
#[tokio::test]
async fn the_named_key_management_records_carry_their_published_names() {
    let emulator = Emulator::new();
    let objective_arn = catalog_kind_arn(OBJECTIVE, "bfdbiwlvw3h0qvaeom9s1hrha");
    let served = common_controls_of(&emulator, &objective_arn, None).await;

    for (identifier, name) in PUBLISHED_KEY_MANAGEMENT_NAMES {
        let arn = catalog_kind_arn(COMMON_CONTROL, identifier);
        let case = format!("common control {identifier}");
        let entry = served
            .iter()
            .find(|item| at_path(item, &["Arn"]) == Some(arn.as_str()))
            .unwrap_or_else(|| panic!("case {case}: the objective's page must carry {arn}"));
        assert_eq!(
            at_path(entry, &["Name"]),
            Some(*name),
            "case {case}: expected the published name {name:?}, got {:?}",
            at_path(entry, &["Name"])
        );
        assert_eq!(
            at_path(entry, &["Objective", "Name"]),
            Some("Cryptographic key management"),
            "case {case}: expected the objective's published name, got {:?}",
            at_path(entry, &["Objective", "Name"])
        );
        assert_eq!(
            at_path(entry, &["Domain", "Name"]),
            Some("Data protection"),
            "case {case}: expected the owning domain's published name, got {:?}",
            at_path(entry, &["Domain", "Name"])
        );
        assert!(
            at_path(entry, &["Description"]).is_some_and(|text| !text.is_empty()),
            "case {case}: a published common control carries its paragraph, got {:?}",
            at_path(entry, &["Description"])
        );
    }
}

/// A published record's name and paragraph are served under EXACTLY the identifier the
/// catalog publishes that record under, and under no other.
///
/// This is the half of the rule a per-ARN read cannot show on its own: a page whose ARNs,
/// element count and envelope are all right still mislabels the library when a record's
/// text sits on a neighbouring record's ARN, and that shift is only visible by asking
/// which ARN carries a given published name. Each recorded row is one case, so the whole
/// table above — seven key-management records, the encryption and the backup and retention
/// records, and an asset-management one — is checked for it.
#[tokio::test]
async fn a_published_name_and_paragraph_identify_exactly_one_common_control() {
    let emulator = Emulator::new();
    let whole = drain(&emulator, "/common-controls", "CommonControls", None, "{}").await;

    for row in PUBLISHED_WORDING {
        let arn = catalog_kind_arn(COMMON_CONTROL, row.identifier);
        let case = format!("common control {}", row.identifier);

        let carrying_the_name: Vec<&str> = whole
            .iter()
            .filter(|item| at_path(item, &["Name"]) == Some(row.name))
            .filter_map(|item| at_path(item, &["Arn"]))
            .collect();
        assert_eq!(
            carrying_the_name,
            vec![arn.as_str()],
            "case {case}: the published name {:?} belongs to {arn} alone, got {:?}",
            row.name,
            carrying_the_name
        );

        let carrying_the_paragraph: Vec<&str> = whole
            .iter()
            .filter(|item| at_path(item, &["Description"]) == Some(row.description))
            .filter_map(|item| at_path(item, &["Arn"]))
            .collect();
        assert_eq!(
            carrying_the_paragraph,
            vec![arn.as_str()],
            "case {case}: the published paragraph of {arn} belongs to it alone, got {:?}",
            carrying_the_paragraph
        );
    }
}
