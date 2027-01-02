//! What the pages show: the fields of `docs/camera-page.md` that come from here. The app adds
//! those about Windows.

use std::time::Instant;

use serde::Serialize;
use tether_frames::Size;
use tether_link::camera::{Device, LensKind, Stands, AUTO, FIRST_RATE, HEIGHTS, WHOLE};
use tether_link::{Fingerprint, PairedPhone};

use super::desk::{Desk, Film};

#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// Somebody has the camera on: the person, an app, or both.
    pub using: bool,
    pub hand: bool,
    pub app: bool,
    pub record: Option<Record>,
    pub sees: Option<String>,
    pub chosen: Option<Fingerprint>,
    pub devices: Vec<Paired>,
    pub controls: Option<Controls>,
}

/// The recording that runs.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    /// In milliseconds of the PC's clock (Unix).
    pub since: u64,
    /// No picture comes: there was none yet, or the phone is away for a moment.
    pub waits: bool,
    /// Files so far.
    pub parts: u32,
    /// Sound comes now.
    pub sound: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    pub id: Fingerprint,
    pub name: String,
    pub tablet: bool,
    pub stands: &'static str,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Controls {
    pub front: bool,
    pub sides: Vec<&'static str>,
    pub lenses: Vec<Lens>,
    pub lens: String,
    pub qualities: Vec<u16>,
    pub quality: u16,
    pub rates: Vec<u8>,
    pub rate: Option<u8>,
    pub rate_most: Option<u16>,
    pub auto: Option<bool>,
    pub zoom: Option<Zoom>,
    pub moves: bool,
    pub part: Option<Part>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Lens {
    pub id: String,
    pub zoom: u16,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zoom {
    pub now: u16,
    pub least: u16,
    pub most: u16,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub upright: bool,
}

impl Page {
    pub(super) fn of(desk: &Desk, paired: &[PairedPhone], card: bool, record: Option<Record>, now: Instant) -> Self {
        let devices = desk.phones.list(paired, desk.user(), now);
        // One that is not paired any more is none.
        let chosen = devices.iter().find(|d| d.chosen);
        let using = desk.using();
        let waits = desk.shown(now).is_some();
        let record = record.filter(|_| desk.film() == Film::Runs);
        Self {
            using,
            hand: desk.hand(),
            app: desk.app(),
            record: record.map(|record| Record { waits: record.waits || waits, ..record }),
            sees: desk.shown(now).filter(|_| using).map(|say| say.text().replace('\n', " ")),
            chosen: chosen.map(|d| d.phone),
            controls: chosen.and_then(|d| d.device.as_ref()).and_then(|d| controls(desk, d, card)),
            devices: devices
                .into_iter()
                .map(|d| Paired {
                    id: d.phone,
                    name: d.name,
                    tablet: d.device.is_some_and(|d| d.tablet),
                    stands: match d.stands {
                        Stands::InUse => "on",
                        Stands::Ready => "ready",
                        Stands::Off => "off",
                        Stands::Away => "away",
                        Stands::Cannot => "old",
                    },
                })
                .collect(),
        }
    }
}

fn controls(desk: &Desk, device: &Device, card: bool) -> Option<Controls> {
    let lens = device.lens()?;
    let view = desk.phones.view(device.phone)?;
    let has = |front: bool| device.lenses.iter().any(|l| l.front == front);
    let mut lenses: Vec<_> =
        device.lenses.iter().filter(|l| l.front == lens.front && l.kind != LensKind::Auto).collect();
    lenses.sort_by_key(|l| l.zoom);
    let now = lens.total(view.zoom);
    let marked = if lens.kind == LensKind::Auto {
        // The one that the zoom is in.
        lenses.iter().rev().find(|l| l.zoom <= now).or(lenses.first()).map_or(lens.id, |l| l.id)
    } else {
        lens.id
    };
    let most = Size::most(u16::MAX, card).height() as u16;
    let qualities: Vec<u16> = HEIGHTS.into_iter().filter(|h| *h <= most && lens.sizes.contains(h)).collect();
    // What the lens has may be none of those that are offered.
    let quality = lens.fit(device.height(lens)?.min(most))?;
    let rate = device.rate(lens);
    // One that tells no rate has nothing to choose, not even "Auto".
    let rates = rate.iter().flat_map(|_| [AUTO].into_iter().chain(lens.rates.iter().map(|r| r.fps))).collect();
    let limit = rate.filter(|rate| *rate > FIRST_RATE).and_then(|rate| lens.most_at(rate));
    let rate_most = limit.and_then(|limit| qualities.iter().rev().find(|h| **h <= limit).copied());
    let [x, y, w, h] = view.part(desk.turn);
    Some(Controls {
        front: lens.front,
        sides: [(true, "front"), (false, "back")].into_iter().filter(|(f, _)| has(*f)).map(|(_, name)| name).collect(),
        lenses: lenses.iter().map(|l| Lens { id: l.id.as_str().into(), zoom: l.zoom }).collect(),
        lens: marked.as_str().into(),
        qualities,
        quality,
        rates,
        rate,
        rate_most,
        auto: device.can_auto().then_some(lens.kind == LensKind::Auto),
        zoom: desk.using().then(|| Zoom { now, least: lens.total(lens.least), most: lens.total(lens.most) }),
        moves: lens.moves,
        part: desk.using().then_some(Part { x, y, w, h, upright: desk.turn % 2 == 1 }),
    })
}

/// Every zoom here is against this.
const _: () = assert!(WHOLE == 100);

#[cfg(test)]
mod tests {
    use tether_link::camera::{CameraKept, CameraReady, CameraView, Lens as Told, LensId, Rate};

    use super::*;

    const PHONE: Fingerprint = Fingerprint([1; 32]);

    fn lens(id: &str, front: bool, kind: LensKind, zoom: u16, sizes: &[u16]) -> Told {
        let (least, most) = if kind == LensKind::Auto { (60, 3000) } else { (100, 800) };
        let moves = kind != LensKind::Auto;
        let rates = [(15, 2160), (24, 2160), (30, 2160), (60, 1080)].map(|(fps, most)| Rate { fps, most }).into();
        Told { id: LensId::new(id).unwrap(), front, kind, zoom, least, most, moves, sizes: sizes.into(), rates }
    }

    fn paired(name: &str, n: u8) -> PairedPhone {
        PairedPhone { fingerprint: Fingerprint([n; 32]), name: name.into(), paired_at: 0, own: None, added_by: None }
    }

    /// The full example of `docs/camera-page.md`, as the page gets it.
    #[test]
    fn the_page_gets_what_is_written() {
        let now = Instant::now();
        let mut desk = Desk::new(CameraKept::default());
        desk.allow(true, now);
        let lenses = vec![
            lens("1", true, LensKind::Front, 100, &[720]),
            lens("3", false, LensKind::Tele, 300, &[720, 1080]),
            lens("2", false, LensKind::Wide, 60, &[720]),
            lens("0", false, LensKind::Main, 100, &[360, 480, 540, 720, 1080, 1440, 2160]),
            lens("a", false, LensKind::Auto, 100, &[720, 1080]),
        ];
        let ready = CameraReady { on: true, lenses, ..CameraReady::default() };
        desk.comes(PHONE, Some(&ready), now);
        let two = [paired("My phone", 1), paired("My tablet", 2)];
        desk.phones.use_side(PHONE, false);
        let page = Page::of(&desk, &two, true, None, now);
        let controls = page.controls.unwrap();
        assert_eq!((controls.zoom, controls.part, page.sees, page.using), (None, None, None, false));
        assert_eq!(page.devices.iter().map(|d| d.stands).collect::<Vec<_>>(), ["ready", "away"]);

        desk.app_opens(Size::P720, now);
        let now_what = |desk: &Desk| {
            let page = Page::of(desk, &two, true, Some(Record { since: 7, waits: false, parts: 1, sound: true }), now);
            (page.using, page.hand, page.app, page.record)
        };
        assert_eq!(now_what(&desk), (true, false, true, None));
        desk.by_hand(true, Size::P1440, now);
        desk.records(true, Size::P1440, now);
        assert_eq!(now_what(&desk), (true, true, true, Some(Record { since: 7, waits: true, parts: 1, sound: true })));
        desk.by_hand(false, Size::P1440, now);
        desk.phones.look(PHONE, CameraView { zoom: 240, x: -589, y: -314 });
        let json = serde_json::to_value(Page::of(&desk, &two, true, None, now)).unwrap();
        let id = json["chosen"].as_str().unwrap();
        assert!(id.len() == 64 && json["devices"][0]["id"] == id);
        assert_eq!(json["sees"], "Connecting to your phone");
        assert_eq!(
            json["controls"],
            serde_json::json!({
                "front": false,
                "sides": ["front", "back"],
                "lenses": [{ "id": "2", "zoom": 60 }, { "id": "0", "zoom": 100 }, { "id": "3", "zoom": 300 }],
                "lens": "0",
                "qualities": [360, 540, 720, 1080, 1440, 2160],
                "quality": 720,
                "rates": [0, 15, 24, 30, 60],
                "rate": 30,
                "rate_most": null,
                "auto": false,
                "zoom": { "now": 240, "least": 100, "most": 800 },
                "moves": true,
                "part": { "x": 120, "y": 200, "w": 417, "h": 417, "upright": false }
            })
        );
        // Without a card that decodes there is no 4K, and none is said to be chosen.
        desk.phones.use_height(PHONE, LensId::new("0").unwrap(), 2160);
        let quality =
            |card| Page::of(&desk, &two, card, None, now).controls.map(|c| (c.quality, c.qualities.len())).unwrap();
        assert_eq!((quality(true), quality(false)), ((2160, 6), (1440, 5)));
        // 60 and the largest pictures take turns, and it is said how large they are at 60.
        let rate = |desk: &Desk, card| {
            Page::of(desk, &two, card, None, now).controls.map(|c| (c.quality, c.rate, c.rate_most)).unwrap()
        };
        let main = LensId::new("0").unwrap();
        desk.phones.use_rate(PHONE, main, 60);
        assert_eq!(
            (rate(&desk, true), rate(&desk, false)),
            ((1080, Some(60), Some(1080)), (1080, Some(60), Some(1080)))
        );
        desk.phones.use_rate(PHONE, main, 0);
        assert_eq!(rate(&desk, true), (1080, Some(0), None));
        desk.phones.use_rate(PHONE, main, 60);
        desk.phones.use_height(PHONE, main, 1440);
        assert_eq!(rate(&desk, true), (1440, Some(30), None));
        // The phone changes the lens by itself: the one that the zoom is in is marked.
        desk.phones.use_auto(PHONE, true);
        desk.turn = 1;
        for (zoom, marked) in [(60, "2"), (99, "2"), (100, "0"), (420, "3")] {
            desk.phones.look(PHONE, CameraView { zoom, x: 0, y: 0 });
            let controls = Page::of(&desk, &two, true, None, now).controls.unwrap();
            assert_eq!((controls.lens.as_str(), controls.auto, controls.moves), (marked, Some(true), false), "{zoom}");
            assert_eq!(controls.zoom, Some(Zoom { now: zoom, least: 60, most: 3000 }));
            assert!(controls.part.unwrap().upright);
        }
        // An older app on the phone tells of no rate: there is none to choose.
        let lenses = ready.lenses.into_iter().map(|l| Told { rates: vec![], ..l }).collect();
        desk.comes(PHONE, Some(&CameraReady { on: true, lenses, ..CameraReady::default() }), now);
        let controls = Page::of(&desk, &two, true, None, now).controls.unwrap();
        assert_eq!((controls.rates.len(), controls.rate, controls.rate_most), (0, None, None));
        // Removed from Tether, and the word has not come here yet.
        let page = Page::of(&desk, &two[1..], true, None, now);
        assert_eq!((page.chosen, page.controls, page.devices.len()), (None, None, 1));
    }
}
