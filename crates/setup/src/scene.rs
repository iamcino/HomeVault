//! The scene of the installer: a strongbox stands on an empty plot, and while
//! the files are copied a house is built around it. An update puts one more
//! storey on the house. When Home Vault is removed the house goes, and the box
//! stays, as the vault does.
//!
//! [`Director`] of Cino UI keeps the time, and says when the words may change.

use cino_ui::scene::{
    stage::{Director, State, Wish},
    story::Pose,
    Look,
};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use vault_town::{
    disc, hill, logo, petals, snow, strongbox, tree, Decor, House, Kind, Picture, HILL_MARGIN,
    MARGIN, STRONGBOX,
};

use crate::{SetupStage, SetupWindow};

const WIDTH: f32 = 760.0;
const HEIGHT: f32 = 500.0;

/// The house, and where the middle of its door stands.
const HOUSE: House = House {
    style: 3,
    seed: 3,
    grown: 10,
    lit: false,
    ajar: false,
};
const DOOR: (f32, f32) = (568.0, 436.0);
const LARGE: f32 = 3.6;
const PRESENTS: f32 = 3.2;
/// Walls are laid in rows, three for a storey.
const ROWS: usize = 9;
const ROW: f32 = 17.0 / 3.0;
/// How far the walls reach up behind the roof.
const BEHIND: f32 = 6.0;
/// The house before an update.
const BEFORE: usize = 6;

/// The street behind: the middle of the door, the size, and the house.
const STREET: [(f32, f32, f32, House); 5] = [
    (62.0, 398.0, 1.0, neighbour(4, 11, 2)),
    (150.0, 392.0, 1.0, neighbour(0, 5, 3)),
    (236.0, 394.0, 1.0, neighbour(2, 8, 2)),
    (330.0, 398.0, 1.05, neighbour(1, 21, 3)),
    (716.0, 392.0, 1.05, neighbour(0, 14, 5)),
];
const TREES: [(f32, f32, f32, i32); 4] = [
    (106.0, 404.0, 0.9, 0),
    (284.0, 404.0, 1.0, 1),
    (404.0, 420.0, 1.5, 2),
    (738.0, 446.0, 1.7, 0),
];

const fn neighbour(style: u8, seed: u32, grown: u8) -> House {
    House {
        style,
        seed,
        grown,
        lit: false,
        ajar: false,
    }
}

/// The colours of the sky, above and at the hills.
fn sky(kind: Kind, dark: bool) -> [[f32; 3]; 2] {
    let pair: [u32; 2] = match (kind, dark) {
        (Kind::Porcelain, false) => [0xfbfcff, 0xe3ecfa],
        (Kind::Porcelain, true) => [0x0a0f1f, 0x16203e],
        (Kind::Glass, false) => [0xf3f6ff, 0xdbe4ff],
        (Kind::Glass, true) => [0x0a1130, 0x182654],
        (Kind::Paper, false) => [0xfaf0dc, 0xf2d8b2],
        (Kind::Paper, true) => [0x241009, 0x3d1d0f],
        (Kind::Ink, false) => [0xf8f8f6, 0xe2e2e3],
        (Kind::Ink, true) => [0x141518, 0x26272b],
        (Kind::Wool, false) => [0xe9f2f5, 0xd3e4e6],
        (Kind::Wool, true) => [0x0a1c2a, 0x163530],
        (Kind::Lacquer, false) => [0x7d170d, 0xa8301b],
        (Kind::Lacquer, true) => [0x1b0704, 0x3c100a],
    };
    pair.map(|hex| [16, 8, 0].map(|by| (hex >> by & 255) as f32))
}

/// Those that the town is built of.
const LOOKS: [Look; 6] = [
    Look::Porcelain,
    Look::Glass,
    Look::Paper,
    Look::Ink,
    Look::Christmas,
    Look::Tet,
];

fn kind(look: Look) -> Kind {
    Kind::from_number(look as i32)
}

/// Goes from 0 to 1 between two moments, and slows down at the end.
fn ease(now: f32, from: f32, takes: f32) -> f32 {
    let rest = 1.0 - ((now - from) / takes).clamp(0.0, 1.0);
    1.0 - rest * rest * rest
}

/// What the pictures were painted for: the look, dark, and the scale in percent.
type Key = (Look, bool, u32);

struct Pictures {
    key: Key,
    scale: f32,
    /// All that never changes, with the street in the dark.
    ground: Picture,
    street: Vec<(Picture, i32, i32)>,
    walls: [Picture; 3],
    roof: Picture,
    strongbox: Picture,
    presents: Option<Picture>,
    tag: Picture,
    /// Snow or petals before everything.
    air: Option<Picture>,
}

impl Pictures {
    fn paint(key: Key) -> Self {
        let (look, dark, percent) = key;
        let (kind, scale) = (kind(look), percent as f32 / 100.0);
        let (mut ground, mut street, mut walls) = (Picture::new(0, 0), vec![], vec![]);
        thread::scope(|scope| {
            scope.spawn(|| (ground, street) = background(kind, dark, scale));
            let houses = [(false, false), (true, false), (true, true)].map(|(lit, ajar)| {
                let house = House { lit, ajar, ..HOUSE };
                scope.spawn(move || house.apart(kind, dark, LARGE * scale))
            });
            walls.extend(houses.map(|one| one.join().expect("a painted house")));
        });
        let [[dim, roof], [lit, _], [open, _]] =
            <[_; 3]>::try_from(walls).expect("three times the house");
        let size = (WIDTH, HEIGHT);
        Self {
            key,
            scale,
            ground,
            street,
            walls: [dim, lit, open],
            roof,
            strongbox: strongbox(kind, dark, scale),
            presents: (kind == Kind::Wool).then(|| Decor::Presents.paint(dark, PRESENTS * scale)),
            tag: tag(scale),
            air: match kind {
                Kind::Wool => Some(snow(dark, size, scale)),
                Kind::Lacquer => Some(petals(dark, size, scale)),
                _ => None,
            },
        }
    }

    fn tag_at(&self) -> (i32, i32) {
        [656.0, 5.0]
            .map(|at| (at * self.scale).round() as i32)
            .into()
    }

    /// The scene at one moment. `grows`: the house was here before.
    fn draw(&self, pose: &Pose, grows: bool) -> Picture {
        let mut out = self.ground.clone();
        let Pose {
            work, done, leave, ..
        } = *pose;
        for (at, (picture, x, y)) in self.street.iter().enumerate() {
            let shown = match grows || leave > 0.0 {
                true => 1.0,
                false => ease(work, 0.08 + at as f32 * 0.17, 0.1),
            };
            blend(&mut out, picture, (*x, *y), ALL, shown);
        }
        let stands = |picture: &Picture, scale: f32, height: f32, up: f32| {
            let x = DOOR.0 * self.scale - picture.width as f32 / 2.0;
            let y = (DOOR.1 - up) * self.scale - (MARGIN + height) * scale;
            (x.round() as i32, y.round() as i32)
        };
        let at = stands(&self.strongbox, self.scale, STRONGBOX.1, 0.0);
        blend(&mut out, &self.strongbox, at, ALL, 1.0);

        // How far each row of the walls, from the ground, and the roof are.
        let size = HOUSE.size();
        let row = |at: usize| {
            if leave > 0.0 {
                1.0 - ease(leave, 0.42 + (ROWS - 1 - at) as f32 * 0.05, 0.12)
            } else if !grows {
                ease(work, 0.03 + at as f32 * 0.07, 0.1)
            } else if at < BEFORE {
                1.0
            } else {
                ease(work, 0.18 + (at - BEFORE) as f32 * 0.18, 0.16)
            }
        };
        let light = match (leave > 0.0, grows) {
            (true, _) => 1.0 - ease(leave, 0.0, 0.16),
            (_, true) => (1.0 - ease(work, 0.0, 0.1)).max(ease(done, 0.0, 0.4)),
            _ => ease(done, 0.0, 0.4),
        };
        let open = match leave > 0.0 {
            true => 1.0 - ease(leave, 0.0, 0.1),
            false => ease(done, 0.35, 0.45),
        };
        let pixel = LARGE * self.scale;
        let edge = |row: usize| {
            // From the top of the picture to the lower edge of a row.
            let above = size.roof + (ROWS - row) as f32 * ROW;
            ((MARGIN + above) * pixel).round() as i32
        };
        let place = |up: f32| stands(&self.roof, pixel, size.height(), up);
        let standing = (0..ROWS).take_while(|at| row(*at) >= 1.0).count();
        let mut walls = |rows: (i32, i32), up: f32, shown: f32| {
            let [dim, lit, open_door] = &self.walls;
            blend(&mut out, dim, place(up), rows, shown);
            blend(&mut out, lit, place(up), rows, shown * light);
            blend(
                &mut out,
                open_door,
                place(up),
                rows,
                shown * open.min(light),
            );
        };
        let covered = (BEHIND * pixel).round() as i32;
        if standing > 0 {
            let has_roof = standing == ROWS || (grows && work <= 0.0);
            let top = edge(standing) - if has_roof { covered } else { 0 };
            walls((top, i32::MAX), 0.0, 1.0);
        }
        for at in standing..ROWS {
            let there = row(at);
            if there > 0.0 {
                let below = if at == 0 { i32::MAX } else { edge(at) };
                walls((edge(at + 1), below), (1.0 - there) * 30.0, there);
            }
        }
        // It waits in the air while a storey is added.
        let (there, rows) = if leave > 0.0 {
            (1.0 - ease(leave, 0.14, 0.28), ROWS)
        } else if grows && work < 0.7 {
            (1.0 - ease(work, 0.02, 0.14), BEFORE)
        } else {
            (ease(work, 0.74, 0.2), ROWS)
        };
        let lower = (ROWS - rows) as f32 * ROW * LARGE;
        let up = (1.0 - there) * 74.0 - lower;
        blend(&mut out, &self.roof, place(up), ALL, there);

        if let Some(presents) = self.presents.as_ref().filter(|_| !grows && leave <= 0.0) {
            let gone = ease(pose.unwrap, 0.1, 0.6);
            let at = stands(presents, PRESENTS * self.scale, 40.0, gone * 40.0 - 14.0);
            blend(&mut out, presents, at, ALL, 1.0 - gone);
        }
        // The two buttons in the corner are white while the present is closed.
        if self.key.0 == Look::Christmas && !self.key.1 && leave <= 0.0 && pose.unwrap < 1.0 {
            let shown = 1.0 - ease(pose.unwrap, 0.0, 0.3);
            blend(&mut out, &self.tag, self.tag_at(), ALL, shown);
        }
        if let Some(air) = &self.air {
            let margin = -(MARGIN * self.scale).round() as i32;
            let margin = if air.width > out.width { margin } else { 0 };
            blend(&mut out, air, (margin, margin), ALL, 1.0);
        }
        out
    }
}

/// A dark patch with round corners.
fn tag(scale: f32) -> Picture {
    let (w, h, r) = (99.0 * scale, 38.0 * scale, 12.0 * scale);
    let mut out = Picture::new(w as u32, h as u32);
    let wide = out.width;
    for (at, pixel) in out.pixels.iter_mut().enumerate() {
        let (x, y) = (
            (at as u32 % wide) as f32 + 0.5,
            (at as u32 / wide) as f32 + 0.5,
        );
        let (x, y) = (
            (x - w / 2.0).abs() - w / 2.0 + r,
            (y - h / 2.0).abs() - h / 2.0 + r,
        );
        let out = x.max(0.0).hypot(y.max(0.0)) - r;
        let shown = (0.5 - out).clamp(0.0, 1.0);
        *pixel = [0x1c, 0x4a, 0x34, 0xff].map(|part: u8| (f32::from(part) * shown) as u8);
    }
    out
}

/// Every row of a picture.
const ALL: (i32, i32) = (0, i32::MAX);

/// Lays rows of a picture on another, more or less seen through.
fn blend(under: &mut Picture, top: &Picture, (x, y): (i32, i32), rows: (i32, i32), shown: f32) {
    let shown = (shown.clamp(0.0, 1.0) * 256.0) as u32;
    if shown == 0 {
        return;
    }
    let (width, wide) = (under.width as i32, top.width as i32);
    let first = rows.0.max(-y).max(0);
    let last = rows.1.min(top.height as i32).min(under.height as i32 - y);
    let (left, right) = ((-x).max(0), wide.min(width - x));
    if left >= right {
        return;
    }
    for row in first..last {
        let from = &top.pixels[(row * wide + left) as usize..(row * wide + right) as usize];
        let at = ((y + row) * width + x + left) as usize;
        for (top, under) in from.iter().zip(&mut under.pixels[at..]) {
            if top[3] == 0 {
                continue;
            }
            let rest = 255 - ((u32::from(top[3]) * shown) >> 8);
            for (top, under) in top.iter().zip(under) {
                let sum = ((u32::from(*top) * shown) >> 8) + (u32::from(*under) * rest + 127) / 255;
                *under = sum.min(255) as u8;
            }
        }
    }
}

/// All that stands still, and the lit windows of the street.
fn background(kind: Kind, dark: bool, scale: f32) -> (Picture, Vec<(Picture, i32, i32)>) {
    let (wide, high) = ((WIDTH * scale) as u32, (HEIGHT * scale) as u32);
    let mut out = Picture::new(wide, high);
    let [above, below] = sky(kind, dark);
    for (at, row) in out.pixels.chunks_exact_mut(wide as usize).enumerate() {
        let far = (at as f32 / (high as f32 * 0.8)).min(1.0);
        let [r, g, b] = [0, 1, 2].map(|at| (above[at] + (below[at] - above[at]) * far) as u8);
        row.fill([r, g, b, 255]);
    }
    // `at` is the left upper corner without the margin.
    let lay = |out: &mut Picture, picture: &Picture, at: (f32, f32), size: f32| {
        let place = |at: f32| ((at - MARGIN * size) * scale).round() as i32;
        blend(out, picture, (place(at.0), place(at.1)), ALL, 1.0);
        (place(at.0), place(at.1))
    };
    let foot = |x: f32, y: f32, (w, h): (f32, f32), size: f32| (x - w * size / 2.0, y - h * size);
    if !matches!(kind, Kind::Wool | Kind::Lacquer) {
        lay(&mut out, &disc(kind, dark, scale), (444.0, 62.0), 1.0);
    } else {
        let sky = Decor::of(kind, 0).paint(dark, 0.62 * scale);
        lay(&mut out, &sky, (392.0, 40.0), 0.62);
    }
    let hills = |out: &mut Picture, at: usize, y: f32| {
        let picture = hill(kind, dark, at, WIDTH + 40.0, scale);
        lay(out, &picture, (-HILL_MARGIN.min(20.0), y), 1.0);
    };
    hills(&mut out, 0, 262.0);
    hills(&mut out, 1, 350.0);
    for (x, y, size, which) in &TREES[..2] {
        let picture = tree(kind, dark, *which, size * scale);
        lay(&mut out, &picture, foot(*x, *y, (44.0, 60.0), *size), *size);
    }
    let mut street = vec![];
    for (x, y, size, house) in STREET {
        let whole = house.size();
        let full = (whole.width + 2.0 * vault_town::ROOM, whole.height());
        let at = foot(x, y, full, size);
        lay(&mut out, &house.paint(kind, dark, size * scale), at, size);
        let lit = House { lit: true, ..house }.paint(kind, dark, size * scale);
        let at = [at.0, at.1].map(|at| ((at - MARGIN * size) * scale).round() as i32);
        street.push((lit, at[0], at[1]));
    }
    hills(&mut out, 2, 402.0);
    if matches!(kind, Kind::Wool | Kind::Lacquer) {
        let large = Decor::of(kind, 1);
        let at = foot(424.0, 440.0, large.size(), 0.9);
        lay(&mut out, &large.paint(dark, 0.9 * scale), at, 0.9);
    }
    for (x, y, size, which) in &TREES[2..] {
        if *which == 2 && matches!(kind, Kind::Wool | Kind::Lacquer) {
            continue;
        }
        let picture = tree(kind, dark, *which, size * scale);
        lay(&mut out, &picture, foot(*x, *y, (44.0, 60.0), *size), *size);
    }
    (out, street)
}

/// A small round picture for the choice of themes: the logo in its material.
fn thumb(look: Look, dark: bool) -> Image {
    const SIDE: u32 = 112;
    let (kind, side) = (kind(look), SIDE as f32);
    let [above, below] = sky(kind, dark);
    let mut out = Picture::new(SIDE, SIDE);
    for (at, pixel) in out.pixels.iter_mut().enumerate() {
        let far = (at as u32 / SIDE) as f32 / side;
        let [r, g, b] = [0, 1, 2].map(|at| (above[at] + (below[at] - above[at]) * far) as u8);
        *pixel = [r, g, b, 255];
    }
    let size = side * 0.62;
    let picture = logo(kind, dark, size, 1.0, false);
    let corner = (side - picture.width as f32) / 2.0;
    blend(
        &mut out,
        &picture,
        (corner as i32, corner as i32 - 2),
        ALL,
        1.0,
    );
    for (at, pixel) in out.pixels.iter_mut().enumerate() {
        let (x, y) = (
            (at as u32 % SIDE) as f32 + 0.5,
            (at as u32 / SIDE) as f32 + 0.5,
        );
        let inside = side / 2.0 - (x - side / 2.0).hypot(y - side / 2.0);
        let shown = (inside.clamp(0.0, 1.0) * 256.0) as u32;
        *pixel = pixel.map(|part| ((u32::from(part) * shown) >> 8) as u8);
    }
    image(&out)
}

fn image(picture: &Picture) -> Image {
    let bytes = picture.pixels.as_flattened();
    Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        bytes,
        picture.width,
        picture.height,
    ))
}

/// Runs the scene. Keep it as long as the window.
pub struct Stage(Rc<Inner>);

struct Inner {
    ui: slint::Weak<SetupWindow>,
    timer: Timer,
    live: RefCell<Live>,
}

struct Live {
    last: Instant,
    director: Option<Director>,
    /// Home Vault was here before.
    grows: bool,
    pictures: Option<Pictures>,
    painting: Option<(Key, Receiver<Pictures>)>,
    thumbs: Option<bool>,
    /// The last moment of another look, and how far the new one has come.
    before: Option<(Picture, f32)>,
    shown: Option<Picture>,
}

/// Seconds that a change of look takes.
const CHANGE: f32 = 0.45;

impl Stage {
    pub fn new(ui: &SetupWindow) -> Self {
        let live = Live {
            last: Instant::now(),
            director: None,
            grows: false,
            pictures: None,
            painting: None,
            thumbs: None,
            before: None,
            shown: None,
        };
        let inner = Rc::new(Inner {
            ui: ui.as_weak(),
            timer: Timer::default(),
            live: RefCell::new(live),
        });
        let stage = ui.global::<SetupStage>();
        let weak = Rc::downgrade(&inner);
        stage.on_wake(move || Inner::wake(&weak));
        stage.set_bound(true);
        Inner::wake(&Rc::downgrade(&inner));
        Self(inner)
    }

    /// Draws at once where the scene comes to rest, for pictures and tests.
    pub fn still(&self) {
        self.at(None);
    }

    /// The same, or at a moment of the work.
    pub fn at(&self, work: Option<f32>) {
        let Some(ui) = self.0.ui.upgrade() else {
            return;
        };
        self.0.timer.stop();
        let wish = wish(&ui.global::<SetupStage>());
        let mut live = self.0.live.borrow_mut();
        live.grows |= wish.state == State::Upgrade;
        let key = (wish.look, wish.dark, percent(&ui));
        if live.pictures.as_ref().is_none_or(|one| one.key != key) {
            live.pictures = Some(Pictures::paint(key));
        }
        let mut director = Director::new(&wish);
        let rest = Wish {
            reduced: true,
            ..wish
        };
        for _ in 0..8 {
            director.step(0.0, &rest, |_| {});
        }
        if let Some(work) = work {
            match wish.state {
                State::Removing => director.pose.leave = work,
                _ => (director.pose.work, director.pose.unwrap) = (work, 1.0),
            }
        }
        let picture = live
            .pictures
            .as_ref()
            .map(|one| one.draw(&director.pose, live.grows));
        tell(&ui, &director, wish.look, wish.dark, picture.as_ref());
        show_thumbs(&ui, wish.dark);
    }
}

fn percent(ui: &SetupWindow) -> u32 {
    (ui.window().scale_factor().clamp(1.0, 2.0) * 100.0) as u32
}

fn wish(stage: &SetupStage) -> Wish {
    Wish {
        look: Look::from_index(stage.get_look()),
        dark: stage.get_dark(),
        state: State::from_index(stage.get_state()),
        progress: stage.get_progress(),
        reduced: stage.get_reduced(),
        sounds: stage.get_sounds(),
        from: [stage.get_from_x(), stage.get_from_y()],
    }
}

fn tell(ui: &SetupWindow, director: &Director, look: Look, dark: bool, scene: Option<&Picture>) {
    let stage = ui.global::<SetupStage>();
    stage.set_shown(director.shown as i32);
    stage.set_seen(look as i32);
    stage.set_seen_dark(dark);
    if let Some(scene) = scene {
        stage.set_scene(image(scene));
    }
}

fn show_thumbs(ui: &SetupWindow, dark: bool) {
    let all = LOOKS.map(|look| thumb(look, dark));
    ui.global::<SetupStage>().set_thumbs(ModelRc::from(all));
}

impl Inner {
    fn wake(weak: &Weak<Self>) {
        let Some(inner) = weak.upgrade().filter(|inner| !inner.timer.running()) else {
            return;
        };
        if let Ok(mut live) = inner.live.try_borrow_mut() {
            live.last = Instant::now();
        }
        let weak = weak.clone();
        let every = Duration::from_millis(16);
        inner.timer.start(TimerMode::Repeated, every, move || {
            if let Some(inner) = weak.upgrade() {
                if !inner.tick() {
                    inner.timer.stop();
                }
            }
        });
    }

    /// Whether anything still moves.
    fn tick(&self) -> bool {
        let Some(ui) = self.ui.upgrade() else {
            return false;
        };
        let wish = wish(&ui.global::<SetupStage>());
        let mut live = self.live.borrow_mut();
        let live = &mut *live;
        let step = live.last.elapsed().as_secs_f32().min(0.05);
        live.last = Instant::now();
        match wish.state {
            State::Start => live.grows = false,
            State::Upgrade => live.grows = true,
            _ => {}
        }

        let key = (wish.look, wish.dark, percent(&ui));
        let mut arrived = false;
        if let Some((_, answer)) = &live.painting {
            if let Ok(pictures) = answer.try_recv() {
                live.painting = None;
                if !wish.reduced {
                    live.before = live.shown.take().map(|picture| (picture, 0.0));
                }
                live.pictures = Some(pictures);
                arrived = true;
            }
        }
        let has = live.pictures.as_ref().is_some_and(|one| one.key == key);
        if !has && live.painting.as_ref().is_none_or(|one| one.0 != key) {
            let (sender, answer) = mpsc::channel();
            thread::spawn(move || {
                // Nobody waits for it when the window is gone.
                let _ = sender.send(Pictures::paint(key));
            });
            live.painting = Some((key, answer));
        }
        let Some(pictures) = &live.pictures else {
            return true;
        };
        if live.thumbs != Some(pictures.key.1) {
            live.thumbs = Some(pictures.key.1);
            show_thumbs(&ui, pictures.key.1);
        }

        // The scene keeps its look until the pictures of the new one are there.
        let (look, dark, _) = pictures.key;
        let wish = Wish { look, dark, ..wish };
        let director = live.director.get_or_insert_with(|| Director::new(&wish));
        let before = Pose {
            open: 1.0,
            ..director.pose
        };
        let moves = director.step(step, &wish, |cue| {
            if wish.sounds {
                cino_ui::sound::slint_play(look as i32, cue as i32);
            }
        });
        let pose = Pose {
            open: 1.0,
            ..director.pose
        };
        let mut scene = None;
        if arrived || live.before.is_some() || pose != before {
            let mut picture = pictures.draw(&pose, live.grows);
            live.shown = Some(picture.clone());
            if let Some((old, far)) = &mut live.before {
                *far += step / CHANGE;
                if *far < 1.0 && old.width == picture.width {
                    blend(&mut picture, old, (0, 0), ALL, 1.0 - *far);
                } else {
                    live.before = None;
                }
            }
            scene = Some(picture);
        }
        tell(&ui, director, look, dark, scene.as_ref());
        moves || live.before.is_some() || live.painting.is_some()
    }
}
