// SPDX-License-Identifier: CC0-1.0

//! The JOB CONFIG SCHEMA slice of this service's state: the schemas a model-customization
//! job's `JobConfigDocument` has to conform to, the ones `DescribeJobSchemaVersion` reports
//! and `CreateJob` admits a document against, under the versions `ListJobSchemaVersions`
//! lists for a job category.
//!
//! `CreateJob`'s own doc: "Before creating a job, call `ListJobSchemaVersions` and
//! `DescribeJobSchemaVersion` to retrieve the configuration schema for your job category.
//! The `JobConfigDocument` must conform to the schema specified by
//! `JobConfigSchemaVersion`." So a schema is addressed by the PAIR a request carries — the
//! job category and the version within it, which is why both readers take `JobCategory` as a
//! required member — and it is stated once here: the listing publishes a category's
//! versions, the reader reports the schema of one pair and the create judges a document
//! against the schema of the pair its own request names, so no two of them can describe
//! different schemas.
//!
//! # What a schema is
//!
//! A schema is a JSON-Schema DOCUMENT, stored here as the service publishes it: the object a
//! conforming `JobConfigDocument` is, each configuration section it carries DESCRIBED BY A
//! SUBSCHEMA OF ITS OWN — the section's type, the members it holds with their own types, the
//! object or array those members nest into and the constraints on them — and whether the
//! document may carry a section the schema does not name. A caller is told to "use this schema
//! to validate your JobConfigDocument before calling CreateJob", so what the document says
//! about a section is what decides a client-side verdict: a section published as the empty
//! schema would admit any content at all, which is a verdict about nothing.
//!
//! The documents are stored rather than generated, so the reader reports the schema the
//! service holds for the pair a request names and not one re-derived from the property names.
//! Each section's members are the ones this service itself reads out of a configuration
//! document ([`super::job_run`] names them) or that a conforming document is recorded
//! carrying, and the constraints are the modelled ones (`S3Uri`'s pattern and length,
//! `HubContentArn`'s length); nothing claims a member is REQUIRED inside a section, since a
//! category's real schema names more members than this service resolves and a document is
//! judged against what it DOES name.
//!
//! What the create judges a document by is read OFF the stored document — its `required` set
//! and its `additionalProperties` — so the schema a caller validates against and the schema
//! the create applies cannot drift apart. Those are the document's claims about the TOP level;
//! a section's own value is not judged by the create, which is why a section's subschema names
//! no required member.

/// One job configuration schema this service publishes: the version it is published under
/// and the JSON-Schema document it is.
#[derive(Clone, Copy, Debug)]
pub struct PublishedSchema {
    /// The `JobSchemaVersion` the schema is published under (`pattern ^\d+\.\d+\.\d+$`).
    pub version: &'static str,
    /// The JSON-Schema document itself, as this service holds it — what
    /// `DescribeJobSchemaVersion` reports ([`PublishedSchema::document`]) and what the create
    /// reads the document's own claims off ([`PublishedSchema::required_properties`],
    /// [`PublishedSchema::allows_other_properties`]), so there is ONE statement of a schema
    /// rather than a reported one and an applied one.
    ///
    /// Stored laid out for a reader of this crate and reported compacted, which is the same
    /// document: it is read through the maintained JSON parser rather than pasted onto the
    /// wire.
    pub stored_document: &'static str,
}

/// The schema a FINE-TUNING category publishes: the agent the job customizes, the prompts it
/// reads, the model package the customization starts from, where its artifacts go and the
/// training settings it runs under — each a described section, and no other section allowed.
///
/// The required set and the closedness are read off the recorded schema diagnostic for such a
/// category; each section's members are the ones a conforming configuration document is
/// recorded carrying, and the constraints on a location are `S3Uri`'s modelled pattern and
/// length (`smithy_query(query="shape", shape="S3Uri")`).
const FINE_TUNING_DOCUMENT: &str = r#"{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "Agent reinforcement fine-tuning job configuration",
  "type": "object",
  "properties": {
    "AgentConfig": {
      "type": "object",
      "description": "The agent the job customizes and how far one rollout runs.",
      "properties": {
        "MaxTurns": { "type": "integer", "minimum": 1 }
      },
      "additionalProperties": true
    },
    "InputDataConfig": {
      "type": "object",
      "description": "Where the job reads the prompts it trains on.",
      "properties": {
        "S3Uri": {
          "type": "string",
          "pattern": "^(https|s3)://([^/]+)/?(.*)$",
          "maxLength": 1024
        }
      },
      "additionalProperties": true
    },
    "ModelPackageConfig": {
      "type": "object",
      "description": "The model package the customization starts from.",
      "properties": {
        "BaseModel": { "type": "string", "minLength": 1 }
      },
      "additionalProperties": true
    },
    "OutputDataConfig": {
      "type": "object",
      "description": "Where the job writes the artifacts it produces.",
      "properties": {
        "S3Uri": {
          "type": "string",
          "pattern": "^(https|s3)://([^/]+)/?(.*)$",
          "maxLength": 1024
        }
      },
      "additionalProperties": true
    },
    "TrainingConfig": {
      "type": "object",
      "description": "The training settings the customization runs under.",
      "properties": {
        "Epochs": { "type": "integer", "minimum": 1 }
      },
      "additionalProperties": true
    }
  },
  "required": [
    "AgentConfig",
    "InputDataConfig",
    "ModelPackageConfig",
    "OutputDataConfig",
    "TrainingConfig"
  ],
  "additionalProperties": false
}"#;

/// The schema `DataQualityEvaluation` publishes: the evaluation to perform, the datasets it
/// reads and where its reports go.
///
/// Every member named inside a section is one THIS SERVICE resolves out of a configuration
/// document of that category when it performs the evaluation ([`super::job_run`]): the
/// operations and their operator, the columns one operation is measured over, the dataset each
/// input entry names and the prefix the reports are written under. The constraints are the
/// modelled ones — `S3Uri`'s pattern and length, and `HubContentArn`'s length, which is what a
/// `DatasetArn` is.
const DATA_QUALITY_DOCUMENT: &str = r#"{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "Data quality evaluation job configuration",
  "type": "object",
  "properties": {
    "EvaluationConfig": {
      "type": "object",
      "description": "The evaluation the job performs over the data it reads.",
      "properties": {
        "Operations": {
          "type": "array",
          "description": "The operations the evaluation performs, in the order it performs them.",
          "items": {
            "type": "object",
            "properties": {
              "Operator": { "type": "string", "minLength": 1 },
              "Config": {
                "type": "object",
                "properties": {
                  "View": {
                    "type": "array",
                    "description": "The dataset columns the operation is measured over.",
                    "items": {
                      "type": "object",
                      "properties": {
                        "Column": { "type": "string", "minLength": 1 },
                        "Role": { "type": "string", "minLength": 1 }
                      },
                      "additionalProperties": true
                    }
                  }
                },
                "additionalProperties": true
              }
            },
            "additionalProperties": true
          }
        }
      },
      "additionalProperties": true
    },
    "InputDataConfig": {
      "type": "array",
      "description": "The datasets the evaluation reads, one entry per dataset.",
      "items": {
        "type": "object",
        "properties": {
          "DatasetArn": { "type": "string", "maxLength": 255 }
        },
        "additionalProperties": true
      }
    },
    "OutputDataConfig": {
      "type": "object",
      "description": "Where the job writes the reports it produced.",
      "properties": {
        "S3OutputPath": {
          "type": "string",
          "pattern": "^(https|s3)://([^/]+)/?(.*)$",
          "maxLength": 1024
        }
      },
      "additionalProperties": true
    }
  },
  "required": [
    "EvaluationConfig",
    "InputDataConfig",
    "OutputDataConfig"
  ],
  "additionalProperties": true
}"#;

/// The schema a category whose own document no recording covers publishes: the two sections
/// every evidenced schema requires — a job reads input data and writes output data whatever
/// workload its category runs — and whatever else that category's own schema declares.
///
/// The input section is described in BOTH the forms the evidenced documents take it in, one
/// location or one entry per input, because which of them a category uses is exactly what no
/// recording says: a document written against that category's real schema is then not refused
/// for a section this service never saw published.
const WORKLOAD_CORE_DOCUMENT: &str = r#"{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "Job configuration",
  "type": "object",
  "properties": {
    "InputDataConfig": {
      "type": ["object", "array"],
      "description": "Where the job reads its input data: one location, or one entry per input.",
      "properties": {
        "S3Uri": {
          "type": "string",
          "pattern": "^(https|s3)://([^/]+)/?(.*)$",
          "maxLength": 1024
        },
        "DatasetArn": { "type": "string", "maxLength": 255 }
      },
      "items": {
        "type": "object",
        "properties": {
          "S3Uri": {
            "type": "string",
            "pattern": "^(https|s3)://([^/]+)/?(.*)$",
            "maxLength": 1024
          },
          "DatasetArn": { "type": "string", "maxLength": 255 }
        },
        "additionalProperties": true
      },
      "additionalProperties": true
    },
    "OutputDataConfig": {
      "type": "object",
      "description": "Where the job writes what it produced.",
      "properties": {
        "S3Uri": {
          "type": "string",
          "pattern": "^(https|s3)://([^/]+)/?(.*)$",
          "maxLength": 1024
        },
        "S3OutputPath": {
          "type": "string",
          "pattern": "^(https|s3)://([^/]+)/?(.*)$",
          "maxLength": 1024
        }
      },
      "additionalProperties": true
    }
  },
  "required": [
    "InputDataConfig",
    "OutputDataConfig"
  ],
  "additionalProperties": true
}"#;

/// The schemas published for the fine-tuning categories, LATEST FIRST.
const FINE_TUNING_SCHEMAS: [PublishedSchema; 1] = [PublishedSchema {
    version: "1.0.0",
    stored_document: FINE_TUNING_DOCUMENT,
}];

/// The schemas published for `DataQualityEvaluation`, LATEST FIRST. Its published version is
/// the one a recorded `CreateJob` of that category is accepted under.
const DATA_QUALITY_SCHEMAS: [PublishedSchema; 1] = [PublishedSchema {
    version: "3.0.0",
    stored_document: DATA_QUALITY_DOCUMENT,
}];

/// The schemas published for a category whose own schema no recording covers, LATEST FIRST.
const WORKLOAD_CORE_SCHEMAS: [PublishedSchema; 1] = [PublishedSchema {
    version: "1.0.0",
    stored_document: WORKLOAD_CORE_DOCUMENT,
}];

/// The catalogue, keyed by `JobCategory`: which schemas this service publishes for each
/// category the model declares, LATEST FIRST — the order `ListJobSchemaVersions` walks them
/// in, so the first entry is the schema `DescribeJobSchemaVersion` answers a request that
/// names no version with.
///
/// Category source: `smithy_query(query="shape", shape="JobCategory")`.
const CATALOGUE: [(&str, &[PublishedSchema]); 7] = [
    ("AgentRFT", &FINE_TUNING_SCHEMAS),
    ("AgentRFTEvaluation", &FINE_TUNING_SCHEMAS),
    ("DataQualityEvaluation", &DATA_QUALITY_SCHEMAS),
    ("SyntheticDataGeneration", &WORKLOAD_CORE_SCHEMAS),
    ("GenAIEvaluation", &WORKLOAD_CORE_SCHEMAS),
    ("GapAnalysis", &WORKLOAD_CORE_SCHEMAS),
    ("DataTransformation", &WORKLOAD_CORE_SCHEMAS),
];

/// The schemas this service publishes for `job_category`, LATEST FIRST — the one catalogue
/// the listing, the reader and the create all resolve a version against, so none of them can
/// publish a version another does not.
///
/// Every category the model declares has an entry; a value outside the `JobCategory` enum
/// never reaches a handler (the boundary validator refuses it), and is answered with the
/// schema of a category no recording covers rather than with no catalogue at all.
#[must_use]
pub fn published_schemas(job_category: &str) -> &'static [PublishedSchema] {
    CATALOGUE
        .iter()
        .find(|(category, _)| *category == job_category)
        .map_or(&WORKLOAD_CORE_SCHEMAS, |(_, schemas)| *schemas)
}

/// The versions this service publishes for `job_category`, LATEST FIRST.
#[must_use]
pub fn published_versions(job_category: &str) -> Vec<&'static str> {
    published_schemas(job_category)
        .iter()
        .map(|schema| schema.version)
        .collect()
}

/// The LATEST version this service publishes for `job_category`: the first of its
/// catalogue, which is the version `DescribeJobSchemaVersion` answers a request naming none
/// with.
#[must_use]
pub fn latest_version(job_category: &str) -> &'static str {
    published_schemas(job_category)
        .first()
        .map_or(WORKLOAD_CORE_SCHEMAS[0].version, |schema| schema.version)
}

/// The schema this service publishes for the (`job_category`, `version`) PAIR, or `None`
/// where it publishes none — which names a schema the service does not hold, the fact every
/// job operation reports as `ResourceNotFound`.
#[must_use]
pub fn published_schema(job_category: &str, version: &str) -> Option<&'static PublishedSchema> {
    published_schemas(job_category)
        .iter()
        .find(|schema| schema.version == version)
}

/// Whether this service publishes a schema for the (`job_category`, `version`) pair.
#[must_use]
pub fn is_published(job_category: &str, version: &str) -> bool {
    published_schema(job_category, version).is_some()
}

/// How this service states that it publishes no schema under the version a request named:
/// the version AS THE CALLER SENT IT, then the job category the version was looked up
/// under.
///
/// A schema is addressed by BOTH halves — a job category and a version within it — so the
/// refusal names both: a caller probing several categories for one version tells from the
/// sentence alone which pair the service holds no schema for. Both values come from the
/// request, and the sentence carries nothing else.
#[must_use]
pub fn version_not_found(version: &str, job_category: &str) -> String {
    format!("Schema version {version} not found for job category {job_category}")
}

/// How many schema versions one page of `ListJobSchemaVersions` carries when the request
/// names no `MaxResults`: that member's own doc ("The maximum number of schema versions to
/// return in the response. The default value is 5.").
pub const DEFAULT_PAGE_SIZE: i32 = 5;

/// One page of `versions`, and the token that resumes after it — the service's one page walk
/// ([`super::name_page`]) over this listing's own documented default.
#[must_use]
pub fn version_page(
    versions: &[&str],
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Option<(Vec<String>, Option<String>)> {
    super::name_page(versions, max_results, next_token, DEFAULT_PAGE_SIZE)
}

/// The fixed text the refusal of a non-conforming document opens with, before the schema
/// layer's own findings.
const SCHEMA_VALIDATION_FAILED: &str = "Job config document failed schema validation: ";

/// How the schema layer separates the findings of one refusal.
const FINDING_SEPARATOR: &str = "; ";

/// How many properties the schema layer's unknown-property finding lists before it stops.
///
/// A configuration document is a caller-supplied value of up to `JobConfigDocument`'s
/// modelled 262144 bytes, so the properties it can carry are bounded only by its own size:
/// without this, one request could size the refusal it is answered with. The findings
/// themselves are read off the document's TOP LEVEL only — nothing here recurses into a
/// property's value, and the document is read by the maintained JSON parser, which bounds
/// its own nesting — so this is the only growth this check has.
const MAX_REPORTED_PROPERTIES: usize = 10;

/// The property a JSON-Schema document names its required members under.
const REQUIRED: &str = "required";

/// The property a JSON-Schema document says whether it admits a member it does not name
/// under.
const ADDITIONAL_PROPERTIES: &str = "additionalProperties";

impl PublishedSchema {
    /// This schema as a JSON-Schema document: the one this service HOLDS for the pair, which
    /// is what `DescribeJobSchemaVersion` reports.
    ///
    /// The document is the service's own ([`Self::stored_document`]) — the object a conforming
    /// configuration is, with every section described by a subschema of its own — and is
    /// reported compacted, as one JSON document on the wire rather than the layout this crate
    /// stores it in. A document this crate stored unparseable (which its own tests rule out)
    /// is reported as stored rather than not at all.
    #[must_use]
    pub fn document(&self) -> String {
        self.parsed()
            .map_or_else(|| self.stored_document.to_string(), |value| value.to_string())
    }

    /// The stored document, read by the maintained JSON parser.
    fn parsed(&self) -> Option<::serde_json::Value> {
        ::serde_json::from_str(self.stored_document).ok()
    }

    /// The properties a conforming document has to carry, as the STORED document's own
    /// `required` names them and in the order it lists them — a total order on the names, so
    /// one document is refused with one sentence however its own members happened to be
    /// ordered.
    ///
    /// Read off the published document rather than held beside it, so what the create requires
    /// is what the caller was told to validate against.
    #[must_use]
    pub fn required_properties(&self) -> Vec<String> {
        self.parsed()
            .as_ref()
            .and_then(|schema| schema.get(REQUIRED))
            .and_then(::serde_json::Value::as_array)
            .map(|required| {
                required
                    .iter()
                    .filter_map(::serde_json::Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether this schema admits a property it does not name, as the STORED document's own
    /// `additionalProperties` states it — read off the published document for the same reason
    /// [`Self::required_properties`] is.
    #[must_use]
    pub fn allows_other_properties(&self) -> bool {
        self.parsed()
            .as_ref()
            .and_then(|schema| schema.get(ADDITIONAL_PROPERTIES))
            .and_then(::serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    /// Why `document` does not conform to this schema, or `None` when it does.
    ///
    /// The sentence is the schema layer's: the fixed opening, then each finding in the
    /// order that layer reports them — the properties the schema does not allow, then the
    /// required properties the document is missing. A document that is not a JSON object
    /// carries none of the schema's properties at all, so that is the one finding reported
    /// for it.
    #[must_use]
    pub fn document_refusal(&self, document: &str) -> Option<String> {
        let findings = self.findings(document);
        (!findings.is_empty())
            .then(|| format!("{SCHEMA_VALIDATION_FAILED}{}", findings.join(FINDING_SEPARATOR)))
    }

    /// The schema layer's findings against `document`, in the order it reports them. Empty
    /// for a document that conforms.
    ///
    /// What is judged are the claims the published document makes about the document as a
    /// WHOLE — that it is a JSON object — and about its TOP-LEVEL properties: the ones its
    /// `required` names have to be there, and a property it does not name is refused where its
    /// `additionalProperties` is false. Both are read off the very document the caller was told
    /// to validate against, so the verdict a client reaches locally against the top level is
    /// the verdict reached here.
    fn findings(&self, document: &str) -> Vec<String> {
        let Ok(value) = ::serde_json::from_str::<::serde_json::Value>(document) else {
            return vec![type_finding("string")];
        };
        let Some(members) = value.as_object() else {
            return vec![type_finding(primitive_type(&value))];
        };
        let required = self.required_properties();
        let mut findings = Vec::new();
        if !self.allows_other_properties() {
            let unknown: Vec<&String> = members
                .keys()
                .filter(|name| !required.contains(name))
                .take(MAX_REPORTED_PROPERTIES)
                .collect();
            if !unknown.is_empty() {
                findings.push(format!(
                    "object instance has properties which are not allowed by the schema: {}",
                    quoted_list(unknown.into_iter().map(String::as_str))
                ));
            }
        }
        let missing: Vec<&str> = required
            .iter()
            .map(String::as_str)
            .filter(|property| !members.contains_key(*property))
            .collect();
        if !missing.is_empty() {
            findings.push(format!(
                "object has missing required properties ({})",
                quoted_list(missing.into_iter())
            ));
        }
        findings
    }
}

/// The finding the schema layer reports for a document of the wrong type: the type it
/// found, against the one the schema allows.
fn type_finding(found: &str) -> String {
    format!(
        "instance type ({found}) does not match any allowed primitive type (allowed: {})",
        quoted_list(::std::iter::once("object"))
    )
}

/// The JSON primitive type `value` is, as the schema layer names one.
fn primitive_type(value: &::serde_json::Value) -> &'static str {
    match value {
        ::serde_json::Value::Null => "null",
        ::serde_json::Value::Bool(_) => "boolean",
        ::serde_json::Value::Number(number) if number.is_f64() => "number",
        ::serde_json::Value::Number(_) => "integer",
        ::serde_json::Value::String(_) => "string",
        ::serde_json::Value::Array(_) => "array",
        ::serde_json::Value::Object(_) => "object",
    }
}

/// A list of names as the schema layer renders one: each quoted, comma-separated, in
/// brackets.
fn quoted_list<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let quoted: Vec<String> = names.map(|name| format!("\"{name}\"")).collect();
    format!("[{}]", quoted.join(","))
}

#[cfg(test)]
mod tests {
    use super::{
        is_published, latest_version, published_schema, published_schemas, published_versions,
        version_page, DEFAULT_PAGE_SIZE,
    };

    /// Every member of the `JobCategory` enum.
    ///
    /// Catalog source: `smithy_query(query="shape", shape="JobCategory")`.
    const JOB_CATEGORIES: [&str; 7] = [
        "AgentRFT",
        "SyntheticDataGeneration",
        "DataQualityEvaluation",
        "AgentRFTEvaluation",
        "GenAIEvaluation",
        "GapAnalysis",
        "DataTransformation",
    ];

    /// A catalogue of `count` distinct `JobSchemaVersion`s, latest first, as the published
    /// one is ordered.
    fn catalogue(count: usize) -> Vec<String> {
        (0..count).map(|minor| format!("1.{minor}.0")).rev().collect()
    }

    /// RULE: one page carries at most the page size the request asked for (the documented
    /// default where it named none, the service ceiling where it asked for more), and the
    /// token resumes after the page — so walking from the first page reports every
    /// published version exactly once, in the catalogue's order.
    #[test]
    fn walking_the_token_reports_every_version_once_whatever_the_page_size() {
        // Rows differ along the number of versions published and the page size asked for:
        // absent (the documented default), each bound of `MaxResults`' modelled 1..100
        // range, and sizes either side of a catalogue's length.
        for count in [0_usize, 1, 2, 5, 6, 13] {
            let owned = catalogue(count);
            let versions: Vec<&str> = owned.iter().map(String::as_str).collect();
            for max_results in [None, Some(1), Some(2), Some(5), Some(7), Some(100)] {
                let case = format!("count={count}/max_results={max_results:?}");
                let expected_page = usize::try_from(
                    max_results
                        .unwrap_or(DEFAULT_PAGE_SIZE)
                        .min(super::super::MAX_PAGE_SIZE),
                )
                .expect("a positive page size");

                let mut seen: Vec<String> = Vec::new();
                let mut token: Option<String> = None;
                let mut pages = 0_usize;
                loop {
                    let (page, next) =
                        version_page(&versions, max_results, token.as_deref()).unwrap_or_else(|| {
                            panic!("case {case:?}: expected page {pages} to resolve, got no page")
                        });
                    assert!(
                        page.len() <= expected_page,
                        "case {case:?}: expected at most {expected_page} per page, got \
                         {:?}",
                        page.len()
                    );
                    seen.extend(page.iter().cloned());
                    pages += 1;
                    assert!(
                        pages <= count + 1,
                        "case {case:?}: expected the walk to stop, got {pages} pages and \
                         {seen:?}"
                    );
                    match next {
                        None => break,
                        Some(next) => {
                            assert!(
                                seen.len() < count,
                                "case {case:?}: expected no token on the last page, got \
                                 {next:?} after {seen:?}"
                            );
                            token = Some(next);
                        }
                    }
                }
                assert_eq!(
                    seen, owned,
                    "case {case:?}: expected the catalogue in order, got {seen:?}"
                );
            }
        }
    }

    /// RULE: a token that names no boundary of the result set is unusable — one this
    /// service never minted and one minted for a version the catalogue no longer holds
    /// alike.
    #[test]
    fn a_token_naming_no_boundary_resolves_to_no_page() {
        let owned = catalogue(3);
        let versions: Vec<&str> = owned.iter().map(String::as_str).collect();
        // (case, the token offered)
        let rows = [
            ("not hex at all", "not-a-token".to_string()),
            ("empty", String::new()),
            (
                "a version the catalogue does not hold",
                super::super::encode_page_token("9.9.9"),
            ),
            (
                "hex of something that is no version",
                super::super::encode_page_token("AgentRFT"),
            ),
        ];
        for (case, token) in rows {
            let resolved = version_page(&versions, None, Some(&token));
            assert!(
                resolved.is_none(),
                "case {case:?}: expected an unusable token, got {resolved:?}"
            );
        }
        // The token the listing itself mints for a boundary the set holds resumes after it.
        let (page, next) = version_page(&versions, Some(1), None).expect("the first page resolves");
        let next = next.expect("a further page exists");
        let (second, _) =
            version_page(&versions, Some(1), Some(&next)).expect("the minted token resolves");
        assert_eq!(
            (page.as_slice(), second.as_slice()),
            (&owned[..1], &owned[1..2]),
            "case minted-token: expected the second page to follow the first, got \
             {page:?} then {second:?}"
        );
    }

    /// RULE: every modelled job category has a catalogue of its own, led by the version the
    /// reader answers a request naming none with, and a pair the catalogue does not hold
    /// resolves to no schema.
    #[test]
    fn every_category_publishes_a_catalogue_led_by_its_latest_version() {
        for category in JOB_CATEGORIES {
            let published = published_versions(category);
            assert!(
                !published.is_empty(),
                "case {category:?}: expected a published catalogue, got {published:?}"
            );
            assert_eq!(
                published.first().copied(),
                Some(latest_version(category)),
                "case {category:?}: expected the latest version first, got {published:?}"
            );
            for version in &published {
                assert!(
                    is_published(category, version),
                    "case {category:?}: expected {version:?} to be published, got {published:?}"
                );
            }
            assert!(
                !is_published(category, "9.9.9"),
                "case {category:?}: expected an unpublished version to resolve to no schema, \
                 got {published:?}"
            );
        }
    }

    /// RULE: the schema a pair resolves to is the one a document is judged against — every
    /// property it names is in the document it publishes, a document carrying exactly those
    /// properties conforms, and a property it does not name is refused only where that
    /// schema allows no other.
    #[test]
    fn the_published_schema_is_the_one_a_document_is_judged_against() {
        for category in JOB_CATEGORIES {
            for version in published_versions(category) {
                let case = format!("{category}/{version}");
                let schema =
                    published_schema(category, version).expect("a published version resolves");
                let document = schema.document();
                let parsed: ::serde_json::Value = ::serde_json::from_str(&document)
                    .unwrap_or_else(|error| panic!("case {case:?}: schema must be JSON: {error}"));
                let required = schema.required_properties();
                for property in &required {
                    assert!(
                        parsed["properties"].get(property).is_some(),
                        "case {case:?}: expected the published schema to declare \
                         {property:?}, got {document}"
                    );
                }

                // A document of exactly the required properties conforms.
                let conforming = document_of(&borrowed(&required));
                let refusal = schema.document_refusal(&conforming);
                assert!(
                    refusal.is_none(),
                    "case {case:?}: expected a document of every required property to \
                     conform, got {refusal:?}"
                );

                // One further property is refused exactly where the schema allows no other.
                let extended: Vec<&str> = borrowed(&required)
                    .into_iter()
                    .chain(::std::iter::once("SomeOtherConfig"))
                    .collect();
                let refusal = schema.document_refusal(&document_of(&extended));
                assert_eq!(
                    refusal.is_none(),
                    schema.allows_other_properties(),
                    "case {case:?}: expected a further property to be allowed=\
                     {}, got {refusal:?}",
                    schema.allows_other_properties()
                );
            }
        }
    }

    /// RULE: a published schema DESCRIBES each configuration section it names — the section's
    /// own type, the members it carries with their types, and the object or array those
    /// members nest into — rather than naming the section and claiming nothing about it, so a
    /// client validating a configuration against the published document reaches a verdict about
    /// that section's content.
    #[test]
    fn every_published_schema_describes_each_section_it_names() {
        // Rows are every (category, version) pair the catalogue publishes, so no category's
        // document can be a name-only skeleton.
        for category in JOB_CATEGORIES {
            for version in published_versions(category) {
                let case = format!("{category}/{version}");
                let schema =
                    published_schema(category, version).expect("a published version resolves");
                let document = schema.document();
                let parsed: ::serde_json::Value = ::serde_json::from_str(&document)
                    .unwrap_or_else(|error| panic!("case {case:?}: schema must be JSON: {error}"));
                for property in schema.required_properties() {
                    let section = &parsed["properties"][&property];
                    let case = format!("{case}: {property}");
                    assert!(
                        section.get("type").is_some(),
                        "case {case:?}: expected the section to declare its type, got {section}"
                    );
                    // The members the section nests, whichever way it nests them: an object
                    // names them under `properties`, an array under its items' `properties`.
                    let members = section
                        .get("properties")
                        .or_else(|| section.get("items").and_then(|items| items.get("properties")))
                        .and_then(::serde_json::Value::as_object)
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: expected described members, got {section}")
                        });
                    assert!(
                        !members.is_empty(),
                        "case {case:?}: expected at least one described member, got {section}"
                    );
                    for (member, declared) in members {
                        assert!(
                            declared.get("type").is_some(),
                            "case {case:?}/{member}: expected the member's type, got {declared}"
                        );
                    }
                }
            }
        }
    }

    /// RULE: the schema is selected by the PAIR, so a document conforming to one category's
    /// schema is judged against THAT schema and is refused under a category whose schema
    /// requires a property the document does not carry.
    #[test]
    fn a_document_is_judged_against_its_own_categorys_schema() {
        // Rows are every ordered pair of categories' latest schemas: the document is built
        // from the first's required set and judged against the second's schema.
        for written_for in JOB_CATEGORIES {
            let required = published_schema(written_for, latest_version(written_for))
                .expect("the latest version resolves")
                .required_properties();
            let document = document_of(&borrowed(&required));
            for judged_by in JOB_CATEGORIES {
                let case = format!("written for {written_for}, judged by {judged_by}");
                let schema = published_schema(judged_by, latest_version(judged_by))
                    .expect("the latest version resolves");
                let refusal = schema.document_refusal(&document);
                if judged_by == written_for {
                    assert!(
                        refusal.is_none(),
                        "case {case:?}: expected the category's own document to conform, got \
                         {refusal:?}"
                    );
                    continue;
                }
                let missing_a_required_property = schema
                    .required_properties()
                    .iter()
                    .any(|property| !document.contains(property));
                assert_eq!(
                    refusal.is_some(),
                    missing_a_required_property,
                    "case {case:?}: expected refused={missing_a_required_property}, got \
                     {refusal:?}"
                );
            }
        }
    }

    /// `names` as borrowed strings, for the helpers below that take a slice of them.
    fn borrowed(names: &[String]) -> Vec<&str> {
        names.iter().map(String::as_str).collect()
    }

    /// A configuration document carrying exactly `properties`, each as an empty object.
    fn document_of(properties: &[&str]) -> String {
        let members: Vec<String> = properties
            .iter()
            .map(|property| format!("\"{property}\":{{}}"))
            .collect();
        format!("{{{}}}", members.join(","))
    }

    /// RULE: a category the catalogue does not name is still answered with a catalogue
    /// rather than with none — the boundary validator refuses such a value before a handler
    /// sees it, so no caller reaches this.
    #[test]
    fn an_unmodelled_category_still_resolves_to_a_catalogue() {
        let schemas = published_schemas("AgentRFTTraining");
        assert!(
            !schemas.is_empty(),
            "expected an unmodelled category to resolve to a catalogue, got {schemas:?}"
        );
    }
}
