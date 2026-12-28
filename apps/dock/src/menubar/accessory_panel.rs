//! The accessory battery card (issue #278), opened from the icons on the bar.
//! It shows the reader's last snapshot; opening it queries no device.

use anyhow::Result;
use muelle_shell::{
    accessories::{Kind, Link, Snapshot, State},
    system,
};
use windows::{UI::Composition::VisualCollection, core::Interface};

use super::{
    Island, Look, MenuBar, PANEL_GAP, PANEL_RADIUS, Span, glyph,
    island::{IslandGeometry, popup_surface},
    paint::add_visual,
    render::animate_volume_enter,
};
use crate::{
    gfx::{Gfx, LabelBrush},
    strings::{self, Strings},
};

const WIDTH: f32 = 340.0;
const ROW: f32 = 62.0;
const PADDING: f32 = 6.0;
/// Capsules on the bar; the card lists the rest.
pub(super) const MAX_CAPSULES: usize = 4;
/// Keeps the card within a small screen.
const MAX_ROWS: usize = 7;
/// For the last reading of an accessory that stopped answering.
pub(super) const HELD_OPACITY: f32 = 0.45;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) kind: Kind,
    name: String,
    pub(super) percent: Option<u8>,
    link: Link,
    charging: Option<bool>,
    pub(super) held: bool,
    measured_at: Option<u64>,
    /// Whole minutes since the reading, while this bar's card is open.
    minutes: Option<u64>,
}

impl Row {
    pub(super) fn is_charging(&self) -> bool {
        self.charging == Some(true) && !self.held
    }

    #[cfg(test)]
    pub(super) fn is_aged(&self) -> bool {
        self.minutes.is_some()
    }

    fn details(&self, text: &Strings) -> String {
        let link = match self.link {
            Link::Bluetooth => "Bluetooth",
            Link::Receiver => text.accessory_receiver,
        };
        // An old reading cannot say whether it is still charging.
        let state = if self.held {
            Some(text.accessory_held)
        } else {
            self.is_charging().then_some(text.accessory_charging)
        };
        state.map_or_else(|| link.to_owned(), |state| format!("{link} · {state}"))
    }

    fn measured(&self, text: &Strings) -> Option<String> {
        self.percent?;
        Some(match self.minutes? {
            0 => text.accessory_measured_now.to_owned(),
            minutes => text
                .accessory_measured
                .replace("{minutes}", &minutes.to_string()),
        })
    }
}

/// Ages the rows for a bar whose card is open at Unix time `now`. A closed card
/// has no ages, so it never redraws the bar as minutes pass.
pub(super) fn set_ages(rows: &mut [Row], now: Option<u64>) {
    for row in rows {
        row.minutes = now
            .zip(row.measured_at)
            .map(|(now, at)| now.saturating_sub(at) / 60);
    }
}

pub(super) fn rows(snapshot: &Snapshot) -> Vec<Row> {
    if snapshot.state != State::Ready {
        return Vec::new();
    }
    snapshot
        .devices
        .iter()
        .take(MAX_ROWS)
        .map(|device| Row {
            kind: device.kind,
            name: device.name.clone(),
            percent: device.percent,
            link: device.link,
            charging: device.charging,
            held: device.held,
            measured_at: device.measured_at,
            minutes: None,
        })
        .collect()
}

pub(super) fn height(rows: usize) -> f32 {
    PADDING * 2.0 + ROW * rows as f32
}

pub(super) const fn icon(kind: Kind) -> char {
    match kind {
        Kind::Mouse => glyph::MOUSE,
        Kind::Keyboard => glyph::KEYBOARD,
        Kind::Headset => glyph::HEADSET,
    }
}

/// The card centred under `icons`, kept on a screen `width` wide.
fn card_span(icons: Span, width: f32, scale: f32) -> Span {
    let margin = (8.0 * scale).round();
    let card = (WIDTH * scale).round().min((width - margin * 2.0).max(0.0));
    let left = ((icons.left + icons.right - card) / 2.0)
        .round()
        .clamp(margin, (width - margin - card).max(margin));
    Span {
        left,
        right: left + card,
    }
}

impl MenuBar {
    pub(super) fn draw_accessory_card(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        layers: &VisualCollection,
        icons: Span,
        width: f32,
        bar_height: f32,
    ) -> Result<()> {
        let px = |v: f32| (v * look.scale).round();
        let span = card_span(icons, width, look.scale);
        let geometry = IslandGeometry::new(span, bar_height + px(PANEL_GAP), look);
        let group = gfx.compositor.CreateContainerVisual()?;
        let content = popup_surface(
            gfx,
            look.popup_theme(),
            &group.Children()?,
            geometry,
            px(look.panel_height()),
            px(PANEL_RADIUS),
        )?;
        for (index, row) in look.accessory_rows.iter().enumerate() {
            let top = px(PADDING + ROW * index as f32);
            draw_row(gfx, &content, geometry, row, top)?;
        }
        layers.InsertAtTop(&group)?;
        let before = self.look.as_ref().and_then(|look| look.panel);
        if before != Some(Island::Accessories) && system::animations_enabled() {
            let anchor = ((icons.left + icons.right) / 2.0).clamp(span.left, span.right);
            let _ = animate_volume_enter(gfx, &group, anchor, bar_height, px(6.0), true);
        }
        self.panel_visual = Some(group);
        self.panel_span = span;
        self.icon_row_span = Span {
            left: span.left.min(icons.left),
            right: span.right.max(icons.right),
        };
        Ok(())
    }
}

fn draw_row(
    gfx: &Gfx,
    layers: &VisualCollection,
    geometry: IslandGeometry,
    row: &Row,
    top: f32,
) -> Result<()> {
    let px = |v: f32| geometry.px(v);
    let (scale, ink) = (geometry.scale, geometry.ink());
    let shown = if row.held { HELD_OPACITY } else { 1.0 };
    let put = |item: &LabelBrush, left: f32, middle: f32, opacity: f32| -> Result<()> {
        add_visual(
            &gfx.compositor,
            layers,
            &item.brush.cast()?,
            left.round(),
            (middle - item.height / 2.0).round(),
            item.width,
            item.height,
        )?
        .SetOpacity(opacity)?;
        Ok(())
    };

    let text = strings::text();
    let (left, right) = (px(14.0), geometry.width - px(14.0));
    let (first, second) = (top + px(18.0), top + px(36.0));

    // Icons differ in width, so each is centred in a fixed slot.
    let symbol = gfx.accessory_glyph_brush(icon(row.kind), row.percent, scale * 1.15, ink)?;
    let slot = left + (px(20.0) - symbol.width) / 2.0;
    put(&symbol, slot, first, shown)?;
    let level = row
        .percent
        .map_or_else(|| "—".to_owned(), |percent| format!("{percent}%"));
    let level = gfx.text_brush_sized(&level, scale, 20.0, true, ink)?;
    put(&level, right - level.width, first, shown)?;
    let after_icon = px(44.0);
    let room = (right - level.width - px(10.0) - after_icon).max(px(1.0));
    let name = gfx.text_brush_fitted(&row.name, scale, 13.0, true, ink, room)?;
    put(&name, after_icon, first, 1.0)?;

    let mut room = right - after_icon;
    if let Some(measured) = row.measured(text) {
        let measured = gfx.text_brush_sized(&measured, scale, 11.0, false, ink)?;
        put(&measured, right - measured.width, second, 0.6)?;
        room -= measured.width + px(10.0);
    }
    let details = row.details(text);
    let details = gfx.text_brush_fitted(&details, scale, 11.0, false, ink, room.max(px(1.0)))?;
    put(&details, after_icon, second, 0.6)?;

    let bar = gfx.level_bar_brush(row.percent, row.is_charging(), right - left, scale, ink)?;
    put(&bar, left, top + px(51.0), shown)
}

#[cfg(test)]
pub(super) fn sample() -> Vec<Row> {
    let row = |kind, name: &str, percent, link, charging, held| Row {
        kind,
        name: name.into(),
        percent,
        link,
        charging,
        held,
        measured_at: (link == Link::Receiver).then_some(1000),
        minutes: None,
    };
    let (bluetooth, receiver) = (Link::Bluetooth, Link::Receiver);
    vec![
        row(Kind::Mouse, "Mouse", Some(76), receiver, Some(false), true),
        row(
            Kind::Headset,
            "Headset with a name too long for its row",
            Some(12),
            receiver,
            Some(true),
            false,
        ),
        row(Kind::Keyboard, "Keyboard", None, bluetooth, None, false),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use muelle_shell::accessories::Device;

    #[test]
    fn details_tell_the_connection_and_only_what_is_known() {
        let text = strings::text();
        let receiver = |state| format!("{} · {state}", text.accessory_receiver);
        let details: Vec<String> = sample().iter().map(|row| row.details(text)).collect();
        assert_eq!(
            details,
            [
                receiver(text.accessory_held),
                receiver(text.accessory_charging),
                "Bluetooth".to_owned(),
            ]
        );
        let mut row = sample().remove(1);
        row.held = true;
        assert_eq!(row.details(text), receiver(text.accessory_held));
    }

    #[test]
    fn the_card_stays_on_screen_under_its_icons() {
        let icons = |left: f32| Span {
            left,
            right: left + 60.0,
        };
        let middle = card_span(icons(970.0), 1920.0, 1.0);
        assert_eq!((middle.left, middle.right), (830.0, 1170.0));
        assert_eq!(card_span(icons(1850.0), 1920.0, 1.0).right, 1912.0);
        assert_eq!(card_span(icons(0.0), 1920.0, 1.0).left, 8.0);
        // The screen is narrower than the card.
        let narrow = card_span(icons(0.0), 400.0, 2.0);
        assert_eq!((narrow.left, narrow.right), (16.0, 384.0));
    }

    #[test]
    fn a_reading_tells_its_age_only_while_the_card_is_open() {
        let device = |measured_at| Device {
            id: "a".into(),
            name: "Mouse".into(),
            kind: Kind::Mouse,
            percent: Some(50),
            conflicting: false,
            active_audio: false,
            link: Link::Receiver,
            charging: None,
            held: false,
            measured_at,
        };
        let measured = |at, now| {
            let snapshot = Snapshot {
                state: State::Ready,
                devices: vec![device(at)],
                received_at: None,
            };
            let mut rows = rows(&snapshot);
            set_ages(&mut rows, now);
            rows[0].measured(strings::text())
        };
        let text = strings::text();
        let just_now = Some(text.accessory_measured_now.to_owned());
        assert_eq!(measured(Some(1000), Some(1059)), just_now);
        // The clock was set back.
        assert_eq!(measured(Some(1000), Some(10)), just_now);
        assert_eq!(
            measured(Some(1000), Some(1200)),
            Some(text.accessory_measured.replace("{minutes}", "3"))
        );
        assert_eq!(measured(Some(1000), None), None);
        // Bluetooth does not tell when it was measured.
        assert_eq!(measured(None, Some(1200)), None);
        // Without a level there is nothing measured.
        let mut unknown = sample().remove(0);
        set_ages(std::slice::from_mut(&mut unknown), Some(1200));
        assert!(unknown.measured(text).is_some());
        unknown.percent = None;
        assert_eq!(unknown.measured(text), None);
    }

    #[test]
    fn a_reader_without_current_data_has_no_rows() {
        let snapshot = Snapshot {
            state: State::Unavailable,
            ..Snapshot::default()
        };
        assert!(rows(&snapshot).is_empty());
    }
}
