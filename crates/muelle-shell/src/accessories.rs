//! Cached accessory data shared by the native reader and the menu bar.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

pub const MAX_DEVICES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Mouse,
    Headset,
    Keyboard,
}

impl Kind {
    pub fn from_categories(categories: &[String]) -> Option<Self> {
        categories.iter().find_map(|category| {
            if category == "Input.Mouse" {
                Some(Self::Mouse)
            } else if category == "Input.Keyboard" {
                Some(Self::Keyboard)
            } else if category == "Audio.Headphones"
                || category.starts_with("Communication.Headset")
            {
                Some(Self::Headset)
            } else {
                None
            }
        })
    }
}

/// How an accessory reaches the PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    Bluetooth,
    Receiver,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub percent: Option<u8>,
    pub conflicting: bool,
    pub active_audio: bool,
    pub link: Link,
    /// `None` when unknown; only some USB receivers report it.
    pub charging: Option<bool>,
    /// It stopped answering: `percent` is its last reading.
    pub held: bool,
    /// Unix time of the reading. `None` over Bluetooth, where Windows does not
    /// tell when it was taken.
    pub measured_at: Option<u64>,
}

/// Unix time in seconds, for `Device::measured_at`.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Loading,
    Ready,
    Unavailable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub state: State,
    pub devices: Vec<Device>,
    /// Time Windows' cached data was received, not a measurement by the peripheral.
    pub received_at: Option<u64>,
}

impl Device {
    /// Adds what a USB receiver says about this Bluetooth accessory. The
    /// receiver's reading brings its own connection, charging and time.
    pub fn merge(&mut self, reading: &Self) {
        if self.conflicting {
            return;
        }
        if self.percent.is_none() || (self.percent == reading.percent && !reading.held) {
            self.percent = reading.percent;
            self.link = reading.link;
            self.charging = reading.charging;
            self.held = reading.held;
            self.measured_at = reading.measured_at;
        } else if reading.percent.is_some() && self.percent != reading.percent {
            self.percent = None;
            self.conflicting = true;
        }
    }
}

impl Snapshot {
    /// Whether `other` only differs in when its data was read.
    pub fn same_but_times(&self, other: &Self) -> bool {
        let untimed = |device: &Device| Device {
            measured_at: None,
            ..device.clone()
        };
        self.state == other.state
            && self.devices.len() == other.devices.len()
            && self
                .devices
                .iter()
                .zip(&other.devices)
                .all(|(a, b)| untimed(a) == untimed(b))
    }

    pub fn valid(&self) -> bool {
        let mut ids = BTreeSet::new();
        self.devices.len() <= MAX_DEVICES
            && self.devices.iter().all(|device| {
                !device.id.is_empty()
                    && device.id.len() <= 512
                    && ids.insert(&device.id)
                    && !device.name.is_empty()
                    && device.name.len() <= 512
                    && device.percent.is_none_or(|percent| percent <= 100)
                    && !(device.conflicting && device.percent.is_some())
            })
    }

    /// Stable representatives, one of each category. A source failure never
    /// presents a previous percentage as a current reading.
    pub fn compact(&self) -> [Option<&Device>; 3] {
        if self.state != State::Ready {
            return [None, None, None];
        }
        [Kind::Mouse, Kind::Headset, Kind::Keyboard].map(|kind| {
            self.devices
                .iter()
                .find(|device| device.kind == kind && device.active_audio)
                .or_else(|| self.devices.iter().find(|device| device.kind == kind))
        })
    }
}

pub struct Endpoint {
    pub id: String,
    /// Empty when Windows has none.
    pub name: String,
    pub kind: Kind,
    pub connected: Option<bool>,
}

pub fn assemble(endpoints: Vec<Endpoint>, levels: BTreeMap<String, BTreeSet<u8>>) -> Vec<Device> {
    let mut devices = BTreeMap::new();
    for endpoint in endpoints {
        if endpoint.connected != Some(true) {
            continue;
        }
        let values: BTreeSet<u8> = levels
            .get(&endpoint.id)
            .into_iter()
            .flatten()
            .copied()
            .filter(|value| *value <= 100)
            .collect();
        let (percent, conflicting) = match values.len() {
            0 => (None, false),
            1 => (values.first().copied(), false),
            // True wireless earbuds can expose separate live battery nodes for
            // left/right buds (or buds + case) under one container. Report the
            // lowest bud level instead of discarding it as a conflict (#234).
            _ if endpoint.kind == Kind::Headset => (values.first().copied(), false),
            _ => (None, true),
        };
        let device = Device {
            id: endpoint.id.clone(),
            name: endpoint.name,
            kind: endpoint.kind,
            percent,
            conflicting,
            active_audio: false,
            link: Link::Bluetooth,
            charging: None,
            held: false,
            measured_at: None,
        };
        // A2DP, hands-free and BLE endpoints may describe the same accessory.
        devices
            .entry(endpoint.id)
            .and_modify(|old: &mut Device| {
                if !device.name.is_empty() && (old.name.is_empty() || device.name < old.name) {
                    old.name.clone_from(&device.name);
                }
            })
            .or_insert(device);
    }
    let mut devices: Vec<_> = devices.into_values().collect();
    for device in devices.iter_mut().filter(|device| device.name.is_empty()) {
        device.name = match device.kind {
            Kind::Mouse => "Bluetooth mouse",
            Kind::Headset => "Bluetooth headset",
            Kind::Keyboard => "Bluetooth keyboard",
        }
        .into();
    }
    devices.sort_by(|a, b| (a.kind, &a.id).cmp(&(b.kind, &b.id)));
    devices.truncate(MAX_DEVICES);
    devices
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(id: &str, connected: Option<bool>) -> Endpoint {
        Endpoint {
            id: id.into(),
            name: "Same name".into(),
            kind: Kind::Mouse,
            connected,
        }
    }
    #[test]
    fn only_confirmed_connections_are_shown() {
        assert!(
            assemble(
                vec![endpoint("off", Some(false)), endpoint("unknown", None)],
                BTreeMap::new()
            )
            .is_empty()
        );
    }
    #[test]
    fn zero_missing_and_conflicting_levels_remain_distinct() {
        let rows = assemble(
            vec![
                endpoint("a", Some(true)),
                endpoint("b", Some(true)),
                endpoint("c", Some(true)),
            ],
            BTreeMap::from([
                ("a".into(), BTreeSet::from([0])),
                ("c".into(), BTreeSet::from([20, 80])),
            ]),
        );
        assert_eq!(rows[0].percent, Some(0));
        assert_eq!(rows[1].percent, None);
        assert!(!rows[1].conflicting);
        assert_eq!(rows[2].percent, None);
        assert!(rows[2].conflicting);
    }
    #[test]
    fn headset_with_multiple_bud_levels_reports_lowest_without_conflict() {
        let headset = Endpoint {
            id: "buds".into(),
            name: "Wireless Earbuds".into(),
            kind: Kind::Headset,
            connected: Some(true),
        };
        let rows = assemble(
            vec![headset],
            BTreeMap::from([("buds".into(), BTreeSet::from([78, 84, 100]))]),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].percent, Some(78));
        assert!(!rows[0].conflicting);
    }
    #[test]
    fn identities_not_names_deduplicate_endpoints() {
        let rows = assemble(
            vec![
                endpoint("a", Some(true)),
                endpoint("a", Some(true)),
                endpoint("b", Some(true)),
            ],
            BTreeMap::new(),
        );
        assert_eq!(rows.len(), 2);
    }
    #[test]
    fn a_nameless_accessory_gets_a_generic_name_unless_another_endpoint_has_one() {
        let named = |name: &str| Endpoint {
            name: name.into(),
            ..endpoint("a", Some(true))
        };
        let name = |endpoints| assemble(endpoints, BTreeMap::new()).remove(0).name;
        assert_eq!(name(vec![named("")]), "Bluetooth mouse");
        assert_eq!(name(vec![named(""), named("MX Master")]), "MX Master");
        assert_eq!(name(vec![named("MX Master"), named("")]), "MX Master");
    }

    #[test]
    fn a_receiver_reading_brings_its_own_connection_and_time() {
        let bluetooth = |percent| Device {
            percent,
            ..assemble(vec![endpoint("a", Some(true))], BTreeMap::new()).remove(0)
        };
        let receiver = |percent, held| Device {
            link: Link::Receiver,
            charging: Some(true),
            held,
            measured_at: Some(1000),
            ..bluetooth(percent)
        };
        let merged = |own, reading: &Device| {
            let mut device = bluetooth(own);
            device.merge(reading);
            device
        };
        let live = receiver(Some(60), false);
        // Without a level of its own, or with the same one.
        assert_eq!(merged(None, &live), live);
        assert_eq!(merged(Some(60), &live), live);
        // An old or empty reading does not replace a live level.
        for old in [receiver(Some(60), true), receiver(None, false)] {
            assert_eq!(merged(Some(60), &old), bluetooth(Some(60)));
        }
        let different = merged(Some(80), &live);
        assert!(different.conflicting && different.percent.is_none());
    }

    #[test]
    fn a_later_reading_with_the_same_values_is_not_a_change() {
        let at = |measured_at, percent| Snapshot {
            state: State::Ready,
            devices: vec![Device {
                measured_at,
                percent: Some(percent),
                ..assemble(vec![endpoint("a", Some(true))], BTreeMap::new()).remove(0)
            }],
            received_at: measured_at,
        };
        assert!(at(Some(1), 50).same_but_times(&at(Some(61), 50)));
        assert!(!at(Some(1), 50).same_but_times(&at(Some(61), 49)));
    }

    #[test]
    fn source_failure_does_not_reuse_compact_percentages() {
        let mut snapshot = Snapshot {
            state: State::Ready,
            devices: assemble(vec![endpoint("a", Some(true))], BTreeMap::new()),
            received_at: Some(1),
        };
        assert_eq!(snapshot.compact().into_iter().flatten().count(), 1);
        snapshot.state = State::Unavailable;
        assert!(
            snapshot
                .compact()
                .into_iter()
                .all(|device| device.is_none())
        );
    }
    #[test]
    fn cached_computers_and_phones_are_not_accessories() {
        assert_eq!(Kind::from_categories(&["Communication.Phone".into()]), None);
        assert_eq!(Kind::from_categories(&["Computer.Laptop".into()]), None);
        assert_eq!(
            Kind::from_categories(&["Input.Mouse".into()]),
            Some(Kind::Mouse)
        );
        assert_eq!(
            Kind::from_categories(&["Input.Keyboard".into()]),
            Some(Kind::Keyboard)
        );
        assert_eq!(
            Kind::from_categories(&["Communication.Headset.Wireless".into()]),
            Some(Kind::Headset)
        );
    }

    #[test]
    fn automatic_selection_prefers_active_audio_and_falls_back_on_disconnect() {
        let mut data = Snapshot {
            state: State::Ready,
            ..Default::default()
        };
        data.devices = ["a", "b"]
            .into_iter()
            .map(|id| Device {
                id: id.into(),
                name: "Same headset name".into(),
                kind: Kind::Headset,
                percent: Some(50),
                conflicting: false,
                active_audio: id == "b",
                link: Link::Bluetooth,
                charging: None,
                held: false,
                measured_at: None,
            })
            .collect();
        assert_eq!(
            data.compact()[1].map(|device| device.id.as_str()),
            Some("b")
        );
        data.devices.retain(|device| device.id != "b");
        assert_eq!(
            data.compact()[1].map(|device| device.id.as_str()),
            Some("a")
        );
        data.devices.clear();
        assert!(data.compact().into_iter().all(|device| device.is_none()));
    }

    #[test]
    fn protocol_rejects_duplicate_ids_and_invalid_levels() {
        let mut data = Snapshot {
            state: State::Ready,
            devices: assemble(vec![endpoint("a", Some(true))], BTreeMap::new()),
            received_at: None,
        };
        assert!(data.valid());
        data.devices[0].percent = Some(101);
        assert!(!data.valid());
        data.devices[0].percent = Some(50);
        data.devices.push(data.devices[0].clone());
        assert!(!data.valid());
    }
}
