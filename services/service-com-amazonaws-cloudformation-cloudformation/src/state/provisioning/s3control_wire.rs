// SPDX-License-Identifier: CC0-1.0

//! The WIRE both Amazon S3 Control provisioners write on, and the declared values they read.
//!
//! S3 Control is a `restXml` service whose operations live under one path space and which signs
//! as `s3`, and every one of its requests carries the account in the header its model binds
//! `AccountId` to and names that model's XML namespace on the document's root. Two modules make
//! such calls — [`super::s3_access_point`] for the access point a bucket is fronted by, and
//! [`super::s3control_resources`] for the other six types — so what is the SAME for both lives
//! here rather than in each: a namespace, a header or a flag spelled differently in one of them
//! is a call that service reads differently from the other's.

use ::serde_json::Value;

/// The signing name Amazon S3 Control shares with Amazon S3, and the path space its own model
/// publishes every operation under — which is what tells the two services apart.
pub(super) const S3_SIGNING_NAME: &str = "s3";
pub(super) const VERSION_PATH: &str = "/v20180820";

/// The header that model binds every operation's `AccountId` to.
pub(super) const ACCOUNT_ID_HEADER: &str = "x-amz-account-id";

/// The XML namespace Amazon S3 Control's own documents are written in, which its model declares
/// and which a request document names on its root element.
pub(super) const XML_NAMESPACE: &str = "http://awss3control.amazonaws.com/doc/2018-08-20/";

/// The bucket a resource of this service is made over, and the account that bucket lives under:
/// the two members `Region` declares and an access point's declaration states, spelled as both
/// sides spell them.
pub(super) const BUCKET: &str = "Bucket";
pub(super) const BUCKET_ACCOUNT_ID: &str = "BucketAccountId";

/// The property a declaration states its Block Public Access settings under, and the four flags
/// `PublicAccessBlockConfiguration` carries — in the order that structure declares them.
pub(super) const PUBLIC_ACCESS_BLOCK_CONFIGURATION: &str = "PublicAccessBlockConfiguration";
pub(super) const PUBLIC_ACCESS_BLOCK_FLAGS: [&str; 4] = [
    "BlockPublicAcls",
    "IgnorePublicAcls",
    "BlockPublicPolicy",
    "RestrictPublicBuckets",
];

/// The property a declaration states a taggable resource's own tags in, which is the member
/// every create of this service takes a tag set under.
pub(super) const TAGS: &str = "Tags";

/// One tag set as the element S3 Control's `TagList` travels as: each entry a `<Tag>` carrying
/// a `Key` and a `Value` (`TagList`'s member declares `@xmlName("Tag")`, and `Tag` declares
/// those two members), and NOTHING at all for an empty set, there being no tag to state.
///
/// Both provisioners of this service write a tag set this way — a create's own `Tags` and the
/// `TagResource` that brings the set of a resource that already exists into line — so the
/// element is written here once rather than in each.
pub(super) fn tag_set_element(tags: &[(String, String)]) -> String {
    if tags.is_empty() {
        return String::new();
    }
    let written: String = tags
        .iter()
        .map(|(key, value)| {
            format!(
                "<Tag>{}{}</Tag>",
                super::xml_leaf("Key", key),
                super::xml_leaf("Value", value)
            )
        })
        .collect();
    format!("<{TAGS}>{written}</{TAGS}>")
}

/// One property of a declaration as the text an S3 Control member takes, or `None` where the
/// declaration states it as nothing, as the empty string or as a composite.
pub(super) fn declared_text(properties: &Value, property: &str) -> Option<String> {
    properties
        .get(property)
        .and_then(crate::state::scalar_text)
        .filter(|text| !text.is_empty())
}

/// The four Block Public Access flags a declaration states, as the members of the element
/// `element` — and nothing at all for a declaration that states none, which leaves the resource
/// on the settings S3 Control creates one with.
///
/// A flag is the boolean the model declares, taken as the template states it: as a JSON boolean,
/// or as the text of one, which is how a parameter-substituted value arrives.
pub(super) fn declared_public_access_block(properties: &Value, element: &str) -> String {
    let Some(block) = properties.get(PUBLIC_ACCESS_BLOCK_CONFIGURATION) else {
        return String::new();
    };
    let flags: String = PUBLIC_ACCESS_BLOCK_FLAGS
        .iter()
        .filter_map(|flag| {
            let stated = block.get(*flag)?;
            let stated = stated
                .as_bool()
                .or_else(|| stated.as_str().and_then(|text| text.parse().ok()))?;
            Some(super::xml_leaf(flag, &stated.to_string()))
        })
        .collect();
    format!("<{element}>{flags}</{element}>")
}
