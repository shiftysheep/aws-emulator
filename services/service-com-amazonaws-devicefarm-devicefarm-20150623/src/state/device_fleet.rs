// SPDX-License-Identifier: CC0-1.0

//! The device fleet this emulator publishes, and the pages of it a list reports.
//!
//! A Device Farm device is NOT a resource a caller creates: the model binds no operation
//! that adds one, renames one or takes one away, and `ListDevices` ("Gets information about
//! unique device types") and `GetDevice` ("Gets information about a unique device type")
//! only REPORT the fleet the service itself owns. So the fleet is this service's own
//! published catalog — the same devices, with the same attributes and the same ARNs, for
//! every caller and on every call — and every device a list reports resolves through
//! `GetDevice`, because both read this one table.
//!
//! A device's ARN carries the region its fleet is published in, exactly as every other
//! Device Farm ARN does, so the catalog is reported per region and a device is identified
//! by the pair (region, id).
//!
//! The devices below are drawn from the public Device Farm fleet; each member's TYPE and
//! its permitted values are the model's own
//! (`smithy_query(query="shape",shape="Device,DevicePlatform,DeviceFormFactor,DeviceType,DeviceAvailability")`),
//! and the account-owned members (`instances`, `fleetName`) are reported as what this
//! emulator holds for them rather than invented.

use crate::ops::types::{Device, Resolution, CPU};

/// The resource type a device ARN carries:
/// `arn:aws:devicefarm:<region>:<account>:device:<id>`.
pub const DEVICE_RESOURCE_TYPE: &str = "device";

/// The fleet a device of the published catalog belongs to.
///
/// `DeviceFilter$attribute` documents FLEET_TYPE as "The fleet type. Valid values are PUBLIC
/// or PRIVATE": a device the service publishes to every account is PUBLIC, a device an
/// account owns privately is PRIVATE — and this emulator holds no private device.
pub const FLEET_TYPE_PUBLIC: &str = "PUBLIC";

/// The unit `Device$cpu`'s `frequency` names, beside the `clock` number it qualifies.
const CPU_FREQUENCY_UNIT: &str = "Hz";

/// How many devices one `ListDevices` page carries.
///
/// Device Farm's `ListDevices` models no `maxResults`, and AWS documents no page size for
/// it, so this bound is CHOSEN, exactly as [`super::PROJECTS_PAGE_SIZE`] is: it only has to
/// be a fixed positive number, so a truncated page hands back a `nextToken` and a resumed
/// call continues from it.
pub const DEVICES_PAGE_SIZE: usize = 50;

/// One device of the published fleet: the single source of truth every `Device` response is
/// built from.
///
/// Every member is fixed data of the catalog rather than anything a request supplies, so two
/// reads of one device — through a list or through a get — can never disagree.
#[derive(Debug, Clone, Copy)]
pub struct FleetDevice {
    /// The id the device's ARN carries in its resource field.
    pub id: &'static str,
    pub name: &'static str,
    pub manufacturer: &'static str,
    pub model: &'static str,
    pub model_id: &'static str,
    /// One of the `DeviceFormFactor` values (PHONE, TABLET).
    pub form_factor: &'static str,
    /// One of the `DevicePlatform` values (ANDROID, IOS).
    pub platform: &'static str,
    /// One of the `DeviceType` values (PHYSICAL, VIRTUAL).
    pub device_type: &'static str,
    /// The operating system version, as its own numbering spells it ("10.3.2").
    pub os: &'static str,
    pub cpu_architecture: &'static str,
    pub cpu_clock: f64,
    pub resolution_width: i32,
    pub resolution_height: i32,
    /// `Device$heapSize`, in bytes. A platform that publishes no application heap reports 0.
    pub heap_size: i64,
    /// `Device$memory`, in bytes.
    pub memory: i64,
    /// `Device$radio`, or `None` for a device with no radio to report.
    pub radio: Option<&'static str>,
    pub remote_access_enabled: bool,
    /// One of the `DeviceAvailability` values (AVAILABLE, HIGHLY_AVAILABLE, BUSY,
    /// TEMPORARY_NOT_AVAILABLE).
    pub availability: &'static str,
}

impl FleetDevice {
    /// This device's ARN in `region`.
    ///
    /// The resource portion is `device:<id>`, the form a Device Farm device ARN takes, and
    /// the account segment and the ARN frame come from the core's `emulator_arn`, as every
    /// other ARN this service reports does.
    pub fn arn(&self, region: &str) -> String {
        ::emulator_server::emulator_arn(
            "devicefarm",
            region,
            &format!("{DEVICE_RESOURCE_TYPE}:{}", self.id),
        )
    }

    /// The modelled `Device` for this catalog entry, as published in `region`. Every member
    /// is read off the entry, so a response can never carry a value the catalog does not
    /// hold.
    pub fn to_device(&self, region: &str) -> Device {
        Device {
            arn: Some(self.arn(region)),
            name: Some(self.name.to_string()),
            manufacturer: Some(self.manufacturer.to_string()),
            model: Some(self.model.to_string()),
            model_id: Some(self.model_id.to_string()),
            form_factor: Some(self.form_factor.to_string()),
            platform: Some(self.platform.to_string()),
            r#type: Some(self.device_type.to_string()),
            os: Some(self.os.to_string()),
            cpu: Some(CPU {
                frequency: Some(CPU_FREQUENCY_UNIT.to_string()),
                architecture: Some(self.cpu_architecture.to_string()),
                clock: Some(self.cpu_clock),
            }),
            resolution: Some(Resolution {
                width: Some(self.resolution_width),
                height: Some(self.resolution_height),
            }),
            heap_size: Some(self.heap_size),
            memory: Some(self.memory),
            // "The device's image name": this emulator publishes no device image, and a
            // member nothing is held for is reported absent rather than as an empty name.
            image: None,
            carrier: None,
            radio: self.radio.map(str::to_string),
            remote_access_enabled: Some(self.remote_access_enabled),
            // Remote debugging is deprecated ("Direct Device Access is no longer
            // available."), so no device of the fleet is enabled for it.
            remote_debug_enabled: Some(false),
            fleet_type: Some(FLEET_TYPE_PUBLIC.to_string()),
            // The name of a PRIVATE fleet, which a device the service publishes has none of.
            fleet_name: None,
            // "The instances belonging to this device": a private instance is a device an
            // account owns, and this emulator holds none, so every published device reports
            // an empty list rather than instances nothing created.
            instances: Some(Vec::new()),
            availability: Some(self.availability.to_string()),
        }
    }
}

/// The published fleet, one entry per device type.
///
/// The list spans both platforms, both form factors, both device types, all four
/// availabilities and a range of operating-system versions, so the selection a device filter
/// expresses has something to select over.
pub const FLEET: [FleetDevice; 12] = [
    FleetDevice {
        id: "3F5A1C9D4B7E42F0A8C6D1B3E5078A24",
        name: "Apple iPhone 13",
        manufacturer: "Apple",
        model: "iPhone 13",
        model_id: "iPhone14,5",
        form_factor: "PHONE",
        platform: "IOS",
        device_type: "PHYSICAL",
        os: "15.4.1",
        cpu_architecture: "arm64e",
        cpu_clock: 3230.0,
        resolution_width: 1170,
        resolution_height: 2532,
        heap_size: 0,
        memory: 128_000_000_000,
        radio: Some("GSM"),
        remote_access_enabled: true,
        availability: "HIGHLY_AVAILABLE",
    },
    FleetDevice {
        id: "9C2E7B41D0A64F38B5E1C7A20D946F3B",
        name: "Apple iPhone 14 Pro",
        manufacturer: "Apple",
        model: "iPhone 14 Pro",
        model_id: "iPhone15,2",
        form_factor: "PHONE",
        platform: "IOS",
        device_type: "PHYSICAL",
        os: "17.0.3",
        cpu_architecture: "arm64e",
        cpu_clock: 3460.0,
        resolution_width: 1179,
        resolution_height: 2556,
        heap_size: 0,
        memory: 256_000_000_000,
        radio: Some("GSM"),
        remote_access_enabled: true,
        availability: "AVAILABLE",
    },
    FleetDevice {
        id: "5D8F3A2C6B914E07A2D5F8C1B4096E7A",
        name: "Apple iPad (9th generation)",
        manufacturer: "Apple",
        model: "iPad (9th generation)",
        model_id: "iPad12,1",
        form_factor: "TABLET",
        platform: "IOS",
        device_type: "PHYSICAL",
        os: "16.1.1",
        cpu_architecture: "arm64e",
        cpu_clock: 2490.0,
        resolution_width: 1620,
        resolution_height: 2160,
        heap_size: 0,
        memory: 64_000_000_000,
        radio: None,
        remote_access_enabled: false,
        availability: "AVAILABLE",
    },
    FleetDevice {
        id: "B71C4E9A2F0D48536A9CE2B70F14D853",
        name: "Apple iPhone SE (2nd generation)",
        manufacturer: "Apple",
        model: "iPhone SE (2nd generation)",
        model_id: "iPhone12,8",
        form_factor: "PHONE",
        platform: "IOS",
        device_type: "PHYSICAL",
        os: "14.8",
        cpu_architecture: "arm64e",
        cpu_clock: 2650.0,
        resolution_width: 750,
        resolution_height: 1334,
        heap_size: 0,
        memory: 64_000_000_000,
        radio: Some("GSM"),
        remote_access_enabled: true,
        availability: "BUSY",
    },
    FleetDevice {
        id: "2E4D6A8C0B1F39574C8EA1D06B23F957",
        name: "Google Pixel 4",
        manufacturer: "Google",
        model: "Pixel 4",
        model_id: "Pixel 4",
        form_factor: "PHONE",
        platform: "ANDROID",
        device_type: "PHYSICAL",
        os: "10",
        cpu_architecture: "arm64-v8a",
        cpu_clock: 2841.0,
        resolution_width: 1080,
        resolution_height: 2280,
        heap_size: 536_870_912,
        memory: 64_000_000_000,
        radio: Some("GSM"),
        remote_access_enabled: true,
        availability: "HIGHLY_AVAILABLE",
    },
    FleetDevice {
        id: "7A1F5C3E9D2B48061E7C5A9F3D820B64",
        name: "Google Pixel 6 Pro",
        manufacturer: "Google",
        model: "Pixel 6 Pro",
        model_id: "Pixel 6 Pro",
        form_factor: "PHONE",
        platform: "ANDROID",
        device_type: "PHYSICAL",
        os: "13",
        cpu_architecture: "arm64-v8a",
        cpu_clock: 2802.0,
        resolution_width: 1440,
        resolution_height: 3120,
        heap_size: 536_870_912,
        memory: 128_000_000_000,
        radio: Some("GSM"),
        remote_access_enabled: true,
        availability: "AVAILABLE",
    },
    FleetDevice {
        id: "C4096B2D8E1A47F35D0B9C62A8F14E37",
        name: "Samsung Galaxy S21",
        manufacturer: "Samsung",
        model: "Galaxy S21",
        model_id: "SM-G991U",
        form_factor: "PHONE",
        platform: "ANDROID",
        device_type: "PHYSICAL",
        os: "11",
        cpu_architecture: "arm64-v8a",
        cpu_clock: 2900.0,
        resolution_width: 1080,
        resolution_height: 2400,
        heap_size: 536_870_912,
        memory: 128_000_000_000,
        radio: Some("GSM"),
        remote_access_enabled: true,
        availability: "BUSY",
    },
    FleetDevice {
        id: "E83B1D7F2C6A490518D4B3E7C09A26F5",
        name: "Samsung Galaxy S22 Ultra",
        manufacturer: "Samsung",
        model: "Galaxy S22 Ultra",
        model_id: "SM-S908U",
        form_factor: "PHONE",
        platform: "ANDROID",
        device_type: "PHYSICAL",
        os: "12",
        cpu_architecture: "arm64-v8a",
        cpu_clock: 2995.0,
        resolution_width: 1440,
        resolution_height: 3088,
        heap_size: 536_870_912,
        memory: 256_000_000_000,
        radio: Some("GSM"),
        remote_access_enabled: true,
        availability: "HIGHLY_AVAILABLE",
    },
    FleetDevice {
        id: "A09D4F1B6E3C2785D1A0B9F42C68E3D7",
        name: "Samsung Galaxy Tab S6",
        manufacturer: "Samsung",
        model: "Galaxy Tab S6",
        model_id: "SM-T860",
        form_factor: "TABLET",
        platform: "ANDROID",
        device_type: "PHYSICAL",
        os: "10",
        cpu_architecture: "arm64-v8a",
        cpu_clock: 2840.0,
        resolution_width: 1600,
        resolution_height: 2560,
        heap_size: 536_870_912,
        memory: 128_000_000_000,
        radio: None,
        remote_access_enabled: false,
        availability: "TEMPORARY_NOT_AVAILABLE",
    },
    FleetDevice {
        id: "6B2A8E0C4D7F1935A6C3E8B01F574D29",
        name: "Motorola Moto G7",
        manufacturer: "Motorola",
        model: "Moto G7",
        model_id: "moto g(7)",
        form_factor: "PHONE",
        platform: "ANDROID",
        device_type: "PHYSICAL",
        os: "9",
        cpu_architecture: "arm64-v8a",
        cpu_clock: 1800.0,
        resolution_width: 1080,
        resolution_height: 2270,
        heap_size: 268_435_456,
        memory: 64_000_000_000,
        radio: Some("GSM"),
        remote_access_enabled: false,
        availability: "AVAILABLE",
    },
    FleetDevice {
        id: "D5E09A3C1B8F4267E0A1C4D93B65F82A",
        name: "Google Pixel 2",
        manufacturer: "Google",
        model: "Pixel 2",
        model_id: "Pixel 2",
        form_factor: "PHONE",
        platform: "ANDROID",
        device_type: "VIRTUAL",
        os: "8.1.0",
        cpu_architecture: "x86_64",
        cpu_clock: 2300.0,
        resolution_width: 1080,
        resolution_height: 1920,
        heap_size: 268_435_456,
        memory: 16_000_000_000,
        radio: None,
        remote_access_enabled: false,
        availability: "HIGHLY_AVAILABLE",
    },
    FleetDevice {
        id: "4F7C2B9E5A0D136842E9B7C1F05D3A68",
        name: "OnePlus 9",
        manufacturer: "OnePlus",
        model: "OnePlus 9",
        model_id: "LE2115",
        form_factor: "PHONE",
        platform: "ANDROID",
        device_type: "PHYSICAL",
        os: "11",
        cpu_architecture: "arm64-v8a",
        cpu_clock: 2840.0,
        resolution_width: 1080,
        resolution_height: 2400,
        heap_size: 536_870_912,
        memory: 128_000_000_000,
        radio: Some("GSM"),
        remote_access_enabled: true,
        availability: "AVAILABLE",
    },
];

/// The whole fleet as published in `region`, each entry beside its ARN, in ARN order.
///
/// ARN order is what gives a paged list ONE deterministic page sequence, exactly as the
/// ARN-keyed stores give `ListProjects` and `ListUploads` theirs.
pub fn published_fleet(region: &str) -> Vec<(String, FleetDevice)> {
    let mut published: Vec<(String, FleetDevice)> = FLEET
        .iter()
        .map(|device| (device.arn(region), *device))
        .collect();
    published.sort_by(|(left, _), (right, _)| left.cmp(right));
    published
}

/// The fleet device `arn` names, beside the ARN as the fleet publishes it, or `None` when
/// `arn` names no device of the fleet.
///
/// A device is identified by the region its ARN carries and the id in its resource field, so
/// the entry is resolved on the id and then confirmed by rebuilding the ARN the fleet
/// publishes in that region: an ARN whose account segment or frame is not the one this
/// service publishes names no device of it.
pub fn fleet_device_of_arn(arn: &str) -> Option<(String, FleetDevice)> {
    let id = super::devicefarm_resource_id(arn, DEVICE_RESOURCE_TYPE)?;
    let region = arn_region(arn)?;
    let device = FLEET.iter().copied().find(|device| device.id == id)?;
    let published = device.arn(region);
    (published == arn).then_some((published, device))
}

/// Whether `arn` names a device.
pub fn is_device_arn(arn: &str) -> bool {
    super::is_devicefarm_arn_of_type(arn, DEVICE_RESOURCE_TYPE)
}

/// The modelled `Device` the fleet publishes at `arn`, or `None` when `arn` names no device
/// of the fleet.
///
/// The device is reported as published in the region its OWN ARN names — the region whose
/// fleet it belongs to — and never in the region a request happened to be signed for.
pub fn published_device(arn: &str) -> Option<Device> {
    let (_, device) = fleet_device_of_arn(arn)?;
    Some(device.to_device(arn_region(arn)?))
}

/// The region field of `arn`, per the ARN grammar
/// `arn:<partition>:<service>:<region>:<account>:<resource>`.
fn arn_region(arn: &str) -> Option<&str> {
    arn.split(':').nth(3)
}

/// One page of `devices`: the entries from `resume_from` on, at most `page_size` of them,
/// and the ARN the next page resumes from when a further device remains.
///
/// `devices` is in ARN order, so resuming SEEKS to the token's ARN rather than scanning from
/// the front, and a page is emitted with a `nextToken` ONLY when the page it truncated has
/// something after it.
pub fn page_of(
    devices: &[(String, FleetDevice)],
    resume_from: &str,
    page_size: usize,
) -> (Vec<FleetDevice>, Option<String>) {
    let mut page = Vec::new();
    let mut next_token = None;
    for (arn, device) in devices
        .iter()
        .skip_while(|(arn, _)| arn.as_str() < resume_from)
    {
        if page.len() == page_size {
            next_token = Some(arn.clone());
            break;
        }
        page.push(*device);
    }
    (page, next_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The region the cases below publish the fleet in; the catalog is region-independent,
    /// so any one region exercises it.
    const REGION: &str = "us-west-2";

    /// Every published device is identified by its own ARN, and that ARN resolves back to
    /// the very same device — so a device a list reports can always be read individually.
    #[test]
    fn every_published_device_resolves_back_from_its_own_arn() {
        let published = published_fleet(REGION);
        assert_eq!(
            published.len(),
            FLEET.len(),
            "expected every fleet device published, got {} of {}",
            published.len(),
            FLEET.len()
        );
        for (arn, device) in &published {
            let resolved = fleet_device_of_arn(arn);
            let resolved_id = resolved.map(|(_, resolved)| resolved.id);
            assert_eq!(
                resolved_id,
                Some(device.id),
                "case {arn:?}: expected the ARN to resolve to device {:?}, got {resolved_id:?}",
                device.id
            );
            assert!(
                arn.len() >= 32 && arn.len() <= 1011,
                "case {arn:?}: expected the modelled ARN length 32..1011, got {}",
                arn.len()
            );
        }
        let ids: ::std::collections::BTreeSet<&str> =
            FLEET.iter().map(|device| device.id).collect();
        assert_eq!(
            ids.len(),
            FLEET.len(),
            "expected {} distinct device ids, got {}",
            FLEET.len(),
            ids.len()
        );
    }

    /// An ARN that is not one the fleet publishes names no device: a foreign account, a
    /// resource type that is not a device, and an id no entry carries each resolve to
    /// nothing.
    #[test]
    fn an_arn_the_fleet_does_not_publish_names_no_device() {
        let known = FLEET[0].arn(REGION);
        let cases: Vec<(&str, String)> = vec![
            (
                "another account's device",
                known.replace(::engine::EMULATOR_ACCOUNT_ID, "123456789012"),
            ),
            (
                "an id no entry of the fleet carries",
                FLEET[0].arn(REGION).replace(FLEET[0].id, "0".repeat(32).as_str()),
            ),
            (
                "a project ARN",
                ::emulator_server::emulator_arn("devicefarm", REGION, "project:not-a-device"),
            ),
            ("not an ARN at all", "device".to_string()),
        ];
        for (case, arn) in &cases {
            assert!(
                fleet_device_of_arn(arn).is_none(),
                "case {case:?} ({arn:?}): expected no device, got one"
            );
        }
        assert!(
            fleet_device_of_arn(&known).is_some(),
            "case the published ARN itself: expected a device for {known:?}, got none"
        );
    }

    /// A page carries at most `page_size` devices and hands back the ARN the next page
    /// resumes from, so walking the pages reports every device exactly once, in ARN order,
    /// and the last page carries no token.
    #[test]
    fn walking_the_pages_reports_every_device_exactly_once() {
        let published = published_fleet(REGION);
        for page_size in [1_usize, 3, 5, FLEET.len(), FLEET.len() + 1] {
            let mut walked: Vec<&'static str> = Vec::new();
            let mut resume_from = String::new();
            let mut pages = 0;
            loop {
                let (page, next_token) = page_of(&published, &resume_from, page_size);
                pages += 1;
                assert!(
                    page.len() <= page_size,
                    "case page size {page_size} page {pages}: expected at most {page_size} \
                     devices, got {}",
                    page.len()
                );
                walked.extend(page.iter().map(|device| device.id));
                match next_token {
                    Some(token) => {
                        assert!(
                            token > resume_from,
                            "case page size {page_size} page {pages}: expected the token to \
                             advance past {resume_from:?}, got {token:?}"
                        );
                        resume_from = token;
                    }
                    None => break,
                }
                assert!(
                    pages <= FLEET.len() + 1,
                    "case page size {page_size}: expected the walk to end, got {pages} pages"
                );
            }
            let expected: Vec<&'static str> =
                published.iter().map(|(_, device)| device.id).collect();
            assert_eq!(
                walked, expected,
                "case page size {page_size}: expected every device once in ARN order, got \
                 {walked:?}"
            );
        }
    }
}
