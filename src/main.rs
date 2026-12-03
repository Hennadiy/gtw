mod airframe;
mod arms;
mod airfield;
mod airmodels;
mod airports;
mod approach;
mod audio;
mod autopilot;
mod birds;
mod buildings;
mod aircraft;
mod avatar;
mod bailout;
mod character;
mod cockpit;
mod copilot;
mod carmesh;
mod cars;
#[cfg(test)]
mod carshot;
mod crash;
mod damage;
mod destruct;
mod fetch;
mod firefight;
mod chase;
mod pickups;
mod police;
mod wanted;
mod frame_pacer;
mod fsr3;
mod fsr4;
mod fgmodel;
mod fluid;
mod dynamic;
mod gputime;
mod geo;
mod globeclouds;
mod hangar;
mod hangar_ui;
mod bind;
mod i18n;
mod jsbsim;
mod landcover;
mod radar;
mod ramp;
mod livewx;
mod mp;
mod mp_proto;
mod nav;
mod settings;
mod settings_ui;
mod systems;
mod gamemode;
mod gauges;
mod gmaps;
mod graphics;
mod graphics_core;
mod progress;
mod tiles3d;
mod impostor;
mod materials;
mod flightui;
mod mainmenu;
mod menu;
mod minimap;
mod vfrmap;
mod padmap;
mod padui;
mod pave;
mod pedestrians;
mod photonight;
mod relight;
mod rain;
mod storm;
mod contrails;
mod weather;
mod weapons;
mod mvt;
mod plane;
mod render;
mod single_sample;
mod stroke_font;
mod roads;
mod save;
mod scenery;
mod skin;
mod sources;
mod surface;
mod trees;
mod upscale;
mod ocean;
mod shore;
mod skyglow;
mod snow;
mod snowmap;
mod snowtrack;
mod vehicle;
mod world;
mod yasim;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Mode {
    Menu,
    Walk,
    /// Behind the wheel of the player's car.
    Drive,
    Fly,
    /// Out of an aircraft in flight: freefall or under a parachute.
    Fall,
}

impl Mode {
    /// On the ground, whether walking or driving.
    fn ground(self) -> bool {
        matches!(self, Mode::Walk | Mode::Drive)
    }
}

/// How close a car must be on foot to flag it down or get into it (m).
const TALK_RADIUS: f64 = 3.2;
/// The quick car switch takes back the car left behind when it is this close
/// (m); farther away it brings a fresh one.
const QUICK_CAR_REUSE: f64 = 40.0;

/// How close a parked aircraft must be on foot to get into it (m).
const AIRCRAFT_REACH: f64 = 15.0;

/// `--start foot|car|plane`: what the game starts in.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum StartMode {
    Foot,
    Car,
    Plane,
}

impl StartMode {
    fn parse(s: &str) -> Option<StartMode> {
        Some(match s.trim().to_lowercase().as_str() {
            "foot" | "walk" | "onfoot" => StartMode::Foot,
            "car" | "drive" => StartMode::Car,
            "plane" | "fly" | "aircraft" => StartMode::Plane,
            _ => return None,
        })
    }

    fn mode(self) -> Mode {
        match self {
            StartMode::Foot => Mode::Walk,
            StartMode::Car => Mode::Drive,
            StartMode::Plane => Mode::Fly,
        }
    }
}

/// What the world and camera centre on: the body on the ground, the car, or
/// the aircraft in flight.
fn focus_for(mode: Mode, character: DVec3, car: Option<DVec3>, plane: DVec3) -> DVec3 {
    match mode {
        Mode::Fly => plane,
        Mode::Drive => car.unwrap_or(character),
        Mode::Walk | Mode::Fall | Mode::Menu => character,
    }
}

/// Whether the aircraft is part of the scene: in flight, in a bailout (it
/// flies on empty), and on foot beside a parked one the player has left, but
/// only once it has been taken.
fn plane_drawn(mode: Mode, plane_visible: bool) -> bool {
    plane_visible && matches!(mode, Mode::Fly | Mode::Walk | Mode::Fall)
}

/// Whether the player may get out of an aircraft: only standing on the ground
/// and moving no faster than a walk (2 m/s).
fn exit_aircraft_allowed(on_ground: bool, ground_speed: f64) -> bool {
    on_ground && ground_speed.is_finite() && ground_speed.abs() < 2.0
}

/// Whether the player's body is drawn: on foot, unless the eyes are in it.
/// Behind the wheel the car is the body, so the avatar stays in it.
fn avatar_drawn(mode: Mode, first_person: bool) -> bool {
    matches!(mode, Mode::Walk | Mode::Fall) && !first_person
}

/// Whether the player's car is drawn: on foot or driving, but not in a menu or
/// flying.
fn car_drawn(mode: Mode) -> bool {
    mode.ground()
}

/// The health bar's fill (0..1) and the number beside it.
fn health_bar(health: f32) -> (f32, String) {
    let h = if health.is_finite() { health.clamp(0.0, character::MAX_HEALTH) } else { 0.0 };
    (h / character::MAX_HEALTH, format!("{:.0}", h))
}

/// The aircraft's liveness and the synth's master volume for this frame. Flight
/// keeps exactly the level it had before ground play existed; the menus are
/// silent. (The ground mix has its own liveness in `audio::WorldAudio`.)
fn audio_levels(mode: Mode, crashed: bool, in_menu: bool, dt: f64, sound_on: bool, volume: f32) -> (f32, f32) {
    if in_menu || mode == Mode::Menu {
        return (0.0, 0.0);
    }
    let live = !crashed && dt > 0.0 && mode == Mode::Fly;
    (if live { 1.0 } else { 0.0 }, if sound_on { volume } else { 0.0 })
}

/// The car HUD's speed, in km/h, as a whole number.
fn drive_speed_text(speed_mps: f64) -> String {
    let v = if speed_mps.is_finite() { speed_mps.abs() * 3.6 } else { 0.0 };
    format!("{v:.0}")
}

/// The car HUD's gear: R, N or the forward gear.
fn drive_gear_text(gear: i8) -> String {
    match gear {
        g if g < 0 => "R".into(),
        0 => "N".into(),
        g => g.to_string(),
    }
}

/// The snapshot record of a car.
fn saved_car(v: &vehicle::Vehicle) -> save::SavedCar {
    save::SavedCar {
        model: v.model,
        colour: v.colour,
        pos: v.pos.to_array(),
        yaw: v.yaw,
        speed: v.speed(),
        health: v.damage.health,
        damage: v.damage.crumple,
        police: v.police,
    }
}

/// Which car camera the view flag selects.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum CarView {
    Chase,
    Hood,
}

fn car_view(first_person: bool) -> CarView {
    if first_person {
        CarView::Hood
    } else {
        CarView::Chase
    }
}

/// The minimap is part of the ground HUD: it shows in Walk and Drive whenever
/// the HUD is on. (The map key still hides it in flight.)
fn ground_minimap_shown(mode: Mode, hud: bool) -> bool {
    mode.ground() && hud
}

/// Shortest signed angle from `a` to `b`.
fn angle_diff(a: f64, b: f64) -> f64 {
    (b - a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

/// Ease a bearing towards `target` at `rate` per second, the short way round.
fn follow_angle(from: f64, target: f64, rate: f64, dt: f64) -> f64 {
    from + angle_diff(from, target) * (dt * rate).min(1.0)
}

/// What the gamepad's buttons work at the moment, besides flying.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Nav {
    Off,
    Globe,
    Pause,
    Panel,
}

/// the fewest points of height the ui is laid out for.
pub const UI_MIN_H: f32 = 860.0;
/// how long a damage or failure flash stays at full strength, then how long it fades (s).
const FLASH_HOLD: f64 = 1.2;
const FLASH_FADE: f64 = 0.8;

/// What was chosen in the in-flight menu, carried out once the UI is drawn.
#[derive(Copy, Clone)]
enum PauseAct {
    Resume,
    Respawn,
    GoTo,
    FlyTo(f64, f64, &'static str),
    /// start at an airport: which, on final approach (else on the runway)
    Airport(u32, bool),
    Globe,
    Quit,
}

use crash::Crash;
use damage::Tear;
use glam::{DMat4, DQuat, DVec2, DVec3, Mat3, Mat4, Vec2, Vec3};
use gtw::{mcp, paths};
use i18n::{t, tr_en};
use padui::Hint;
use plane::{Controls, Plane};
use render::{DrawObj, Frame, Globals, Inst, PSim, Renderer};
use world::WorldQuery;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalPosition;
use winit::event::{DeviceEvent, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

/// The other players on the start screen's globe (multiplayer): a pink
/// that no city, airport or the chosen spot uses, and that shows on sea and land.
const MP_COLOUR: egui::Color32 = egui::Color32::from_rgb(255, 112, 186);

const SUN_E: f32 = 10.0;
/// Exposure of the start screen's globe seen from orbit (a day-lit planet in
/// black space; flight's daytime exposure is 0.5).
const GLOBE_EXPOSURE: f32 = 0.5;
/// Flight's exposure at night, away from city lights (by day it is 0.5).
const NIGHT_EXPOSURE: f32 = 5.0;
/// How many stops the night exposure closes down over the brightest downtown
/// (`city_light` 1); a suburb's thinner lights take it down about a third as far.
const CITY_STOPS: f32 = 1.4;

/// How lit the ground around (lat, lon) (degrees) is at night, 0..1 (1: the
/// brightest downtown, NASA Black Marble): the mean over a square that
/// widens with the height `agl` (m), as the view takes in more ground.
fn city_light(lat: f64, lon: f64, agl: f64) -> f32 {
    let cell = (900.0 + agl * 0.6).min(6000.0);
    let g = sources::NightLights::get().grid(lat, lon, 5, cell);
    (g.iter().sum::<f32>() / g.len() as f32 / sources::NL_PEAK).clamp(0.0, 1.0)
}
/// The aircraft's own shadow map: half width (m), how far back toward the sun
/// it starts, and how deep it reaches.
const PSHADOW_R: f32 = 6.2;
const PSHADOW_BACK: f32 = 40.0;
const PSHADOW_DEPTH: f32 = 1600.0;
/// Moonlight relative to sunlight. Far brighter than the real ratio, so a
/// moonlit night reads like a film's night scene instead of a black screen.
const MOON_E: f32 = SUN_E * 0.0035;
/// What a 3D tiles detail level costs, as measured over San Francisco (see
/// docs/photorealistic-3d-tiles-plan.md).
/// the stations the radios are tuned to, for the moving map.
fn minimap_tuned(r: &nav::Radios) -> vfrmap::Tuned {
    vfrmap::Tuned { nav: r.nav.clone(), obs: r.obs, adf: r.adf.clone() }
}

fn detail_hint(d: gmaps::Detail) -> &'static str {
    match d {
        gmaps::Detail::Low => t!("game.low_softer_buildings_4_km"),
        gmaps::Detail::Medium => t!("game.medium_6_km_around_the"),
        gmaps::Detail::High => t!("game.high_default_9_km_around"),
        gmaps::Detail::Ultra => t!("game.ultra_sharpest_close_up_9"),
    }
}

fn attribution_default() -> &'static str {
    t!("game.imagery_esri_maxar_earthstar_geographics")
}
fn attribution_rest() -> &'static str {
    t!("game.elevation_mapzen_aws_terrain_tiles")
}

/// Data sizes ("12.3 MB"), with the units of the language ("12.3 Mo" in French).
fn bytes(n: u64) -> String {
    let s = gmaps::bytes(n);
    let u = |k: &str| format!(" {}", i18n::tr(k));
    s.replace(" GB", &u("unit.gb")).replace(" MB", &u("unit.mb")).replace(" KB", &u("unit.kb")).replace(" B", &u("unit.byte"))
}

/// An aircraft's model and its meshes on the GPU.
struct Loaded {
    spec: &'static aircraft::Spec,
    model: airframe::Model,
    piece_mesh: Vec<usize>,
    group_mesh: Vec<usize>,
    piece_cut: Vec<bool>,
    piece_inner: Vec<bool>,
    group_pivots: Vec<(Vec3, f32)>,
    /// what the anti-aliasing takes to be flying along with the camera:
    /// everything within the aircraft's bounds, and a little around them for
    /// the gear, flaps and control surfaces as they move
    plane_box: [[f32; 4]; 2],
    /// its outside lights (glow sprites, landing-light beam)
    lamps: Vec<airframe::Lamp>,
}

impl Loaded {
    fn build(spec: &'static aircraft::Spec, r: &mut Renderer) -> Loaded {
        Self::upload(spec, Self::make(spec), r)
    }

    /// The CPU half (mesh generation): safe to run off the main thread.
    fn make(spec: &'static aircraft::Spec) -> airframe::Model {
        let t0 = Instant::now();
        let model = match spec.ext.map(|e| e.build()) {
            Some(Ok(m)) => m,
            Some(Err(e)) => {
                log::warn!("{}: its own model doesn't load ({e}); drawing the stand-in", spec.name);
                (spec.build)()
            }
            None => (spec.build)(),
        };
        log::info!("{}: {} pieces, {} vertices, built in {:.0} ms", spec.name, model.pieces.len(), model.pieces.iter().map(|p| p.mesh.v.len()).sum::<usize>(), t0.elapsed().as_secs_f64() * 1000.0);
        crate::progress::step("aircraft");
        model
    }

    fn upload(spec: &'static aircraft::Spec, model: airframe::Model, r: &mut Renderer) -> Loaded {
        let piece_mesh: Vec<usize> = model.pieces.iter().map(|p| r.add_mesh(&p.mesh.v, &p.mesh.i)).collect();
        let piece_cut: Vec<bool> = model.pieces.iter().map(|p| p.mesh.v.iter().any(|v| airframe::cut_by(v.mat[1]))).collect();
        // cabin and cockpit pieces, cabin materials only and no outer skin, culled from far outside.
        let inner_pat = |m: f32| matches!(m as u32, 7..=12 | 14 | 15 | 18..=20);
        let outer_pat = |m: f32| matches!(m as u32, 1..=6 | 13 | 16 | 17);
        let piece_inner: Vec<bool> = model.pieces.iter().map(|p| !p.glass && p.mesh.v.iter().any(|v| inner_pat(v.mat[1])) && !p.mesh.v.iter().any(|v| outer_pat(v.mat[1]))).collect();
        let mut group_mesh: Vec<usize> = model.groups.iter().map(|m| r.add_mesh(&m.v, &m.i)).collect();
        // A downloaded aircraft's own textures, for its pieces and its wreckage.
        if let Some(t) = &model.tex {
            let bind = r.texture_set(t);
            for &i in piece_mesh.iter().chain(group_mesh.iter()) {
                r.set_mesh_bind(i, bind.clone());
            }
        }
        for m in crash::shards() {
            group_mesh.push(r.add_mesh(&m.v, &m.i));
        }
        // Each group's wreckage tumbles about the middle of its bounds.
        let group_pivots = model
            .groups
            .iter()
            .map(|m| {
                let (lo, hi) = m.v.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), v| (lo.min(v.pos.into()), hi.max(v.pos.into())));
                if m.v.is_empty() { (Vec3::ZERO, 0.5) } else { ((lo + hi) * 0.5, ((hi - lo).max_element() * 0.35).max(0.3)) }
            })
            .collect();
        let (c, h) = model.bounds();
        let plane_box = [c.extend(0.0).to_array(), (h + Vec3::splat(0.25 * spec.span / 5.5)).extend(0.0).to_array()];
        let lamps = model.lamps();
        Loaded { spec, model, piece_mesh, group_mesh, piece_cut, piece_inner, group_pivots, plane_box, lamps }
    }
}

/// A scripted mouse event (--click, --wheel), for screenshots and checks:
/// when, where the mouse goes first, and what it does (0 button up, 1 down,
/// 100 + n the wheel turned n notches).
#[derive(Clone, Copy, Debug)]
struct MouseScript {
    t: f64,
    at: Option<(f64, f64)>,
    ev: f64,
}

struct Args {
    lat: f64,
    lon: f64,
    alt: Option<f64>,
    /// starting height above the ground, instead of `alt` above sea level
    agl: Option<f64>,
    heading: f64,
    place: Option<String>,
    max_zoom: u8,
    hour: f64,
    clouds: f32,
    /// cumulonimbus storm cell amount 0..1
    storms: Option<f32>,
    /// storm cells placed by hand: distance (km), compass bearing (deg), tower radius (km)
    storm_at: Vec<(f64, f64, f64, Option<weather::CellKind>)>,
    /// --birds off|low|medium|high: birds for this run (birds.rs)
    birds: Option<graphics::Level>,
    /// --flock KIND,KM[,BEARING[,AGL]]: a flock that far from the start (repeatable)
    flocks: Vec<(birds::Kind, f64, f64, Option<f64>)>,
    /// --squall-at: (km, bearing, length km) of squall lines
    squall_at: Vec<(f64, f64, f64)>,
    /// km,bearing: where the rain deck's area is centred, from the spawn
    rain_at: Option<(f64, f64)>,
    time_rate: Option<f64>,
    alto: Option<f32>,
    /// wind in knots and the direction it blows from, haze, day of year; open the F3 panel
    wind: Option<(f64, f64)>,
    haze: Option<f32>,
    day: Option<f64>,
    weather_panel: bool,
    /// real weather on for this run (else the saved setting, off when the command line sets the weather)
    live_weather: bool,
    /// print where it is storming now (weather radar) and quit
    find_storms: bool,
    /// --surface-probe LAT,LON: print the point's elevation, OSM class,
    /// WorldCover class and merged surface, then quit
    surface_probe: Option<(f64, f64)>,
    vsync: bool,
    taa: bool,
    /// graphics preset and render resolution for this run (not saved; on a
    /// GPU without memory of its own the preset defaults to
    /// `graphics::integrated_preset` until the graphics settings are saved)
    graphics: Option<graphics::Preset>,
    storm_quality: Option<graphics::Level>,
    /// --dynamic FPS: dynamic quality on for this run, aiming for FPS (0: the display's)
    dynamic: Option<u16>,
    contrails: Option<bool>,
    render_scale: Option<f32>,
    upscaler: Option<graphics::Upscaler>,
    /// log the frame rate once a second (average and slowest frame)
    fps_log: bool,
    /// --bench SECONDS: the launcher's graphics test (see `Bench`)
    bench: Option<f64>,
    /// draw without showing anything (benchmarks and scripted shots with the screen off)
    headless: bool,
    minimap_plan: Option<bool>,
    minimap_heading_up: Option<bool>,
    /// `--full-map`: start with the full-size map open (scripted screenshots)
    full_map: bool,
    offline: bool,
    /// --snow auto|off|always: snow on the ground for this run (snow.rs)
    snow: Option<snow::Mode>,
    shots: Vec<(f64, PathBuf, Option<(f64, f64, f64)>)>,
    /// record frames + audio to a directory: (dir, start, seconds), fixed 30 fps steps
    record: Option<(PathBuf, f64, f64)>,
    crash_at: Option<f64>,
    /// from this many seconds on, full throttle with the boost key held (the afterburners), for scripted screenshots and recordings
    boost_at: Option<f64>,
    /// --ap mode@secs: an autopilot button pressed then (ap, hdg, nav, apr, alt, vs), for scripted tests
    ap_script: Vec<(f64, String)>,
    /// a rocket drops its booster after this many seconds, likewise
    stage_at: Option<f64>,
    /// a rocket burns this engine group (0 all) once it is let go, or starts as the ship alone coming back
    engines: Option<usize>,
    ship: bool,
    /// game time stands still for this many wall-clock seconds at the start (tiles stream in)
    hold: f64,
    size: (u32, u32),
    imagery: String,
    /// Google Maps API key (else GOOGLE_MAPS_API_KEY, else the saved one)
    google_key: Option<String>,
    /// switch Google imagery on or off for good from the command line
    google: Option<bool>,
    /// and Google's photorealistic 3D tiles
    photoreal: Option<bool>,
    /// how much of the 3D tiles to stream
    photo_detail: Option<gmaps::Detail>,
    cam: Option<(f64, f64, f64)>,
    /// for scripted screenshots: the mouse at (x, y) window pixels, and the
    /// left button pressed and released at these times (s)
    cursor: Option<(f64, f64)>,
    clicks: Vec<MouseScript>,
    start_view: Option<u8>,
    /// --mp server[,name]: kept for a future release; ignored while
    /// `mp::ENABLED` is false (the game never connects)
    mp: Option<(String, Option<String>)>,
    /// --mp-list URL: kept for a future release; no list is read while disabled
    mp_list: Option<String>,
    /// --mp-mirror: a copy of our own aircraft flies 25 m off the left wing as
    /// another player would be drawn (to check the drawing, no network)
    mp_mirror: bool,
    /// cockpit vertical field of view (deg)
    fov: Option<f32>,
    mute: bool,
    /// interface language (else the saved one, else the system's)
    lang: Option<i18n::Lang>,
    /// start on the start menu (default unless a place or scripted run is given):
    /// the main menu, or the screen `menu_screen` names (--menu-view and
    /// --airport open the globe, --settings and --hangar their screens)
    menu: Option<bool>,
    menu_view: Option<(f64, f64, f64)>,
    menu_go: Option<f64>,
    /// start already damaged (see `Damage::apply_spec`), for trying the damage model out
    damage: Option<String>,
    /// open the in-flight menu on this page after this many seconds, for scripted screenshots
    /// (page, settings section when the page is Settings, seconds)
    pause_menu: Option<(menu::Page, Option<settings_ui::Section>, f64)>,
    /// open the flight menu after this many seconds, for scripted screenshots.
    flight_menu: Option<f64>,
    /// `--settings SECTION`: the start screen opens with the settings screen on that section (scripted screenshots)
    settings: Option<settings_ui::Section>,
    /// `--hangar mine|download[:FOLDER]`: the start screen opens with the hangar on that page (scripted screenshots)
    hangar: Option<(hangar_ui::Tab, Option<String>)>,
    /// the start menu's screen to open on (`--menu-screen`)
    menu_screen: Option<menu::Screen>,
    /// a start position was given (--lat, --lon, --place): the globe opens on it
    pos_set: bool,
    /// start at an airport (ICAO or IATA code), on a runway or on approach
    airport: Option<String>,
    runway: Option<String>,
    approach: bool,
    /// which aircraft to fly (`aircraft::by_key`)
    aircraft: Option<String>,
    /// the flown type's paint scheme (an index of `aircraft::liveries`)
    livery: Option<usize>,
    /// start with the HUD hidden (H), for screenshots
    no_hud: bool,
    /// rain 0..1 (wets the windows), and how wet the glass starts (default: settled in that rain)
    rain: Option<f32>,
    wet: Option<f32>,
    /// airborne start speed (kt) instead of the aircraft's cruise
    speed: Option<f64>,
    /// a weather preset by name (`--weather storm`: thunderstorms all round)
    weather_preset: Option<String>,
    /// lightning strikes forced at given times, for screenshots
    strikes: Vec<storm::Forced>,
    /// fuel to start with (fraction of full tanks), and the engine off on the ground
    fuel: Option<f64>,
    cold: bool,
    /// --arcade: arcade mode for this run
    arcade: bool,
    /// the AI copilot's loopback control service (on unless --no-mcp)
    mcp: bool,
    mcp_port: u16,
    /// --start foot|car|plane: the mode to start in (default foot, or a plane
    /// start when --no-menu comes with a flight flag)
    start: Option<StartMode>,
    /// --flat: flat ground everywhere for deterministic headless runs
    flat: bool,
    /// --carjack: take a traffic car and get out again, for the smoke run
    carjack: bool,
    /// --firefight: shoot a car until it goes up, then fire a rocket, for the smoke run
    firefight: bool,
    /// --police: get busted, fight the police and lose them, for the smoke run
    police: bool,
    /// --crowd-check: run the deterministic pedestrian navigation/impact/
    /// gunfire check headless and exit (see `pedestrians::self_check`)
    crowd_check: bool,
    /// --bailout SECONDS: leave the aircraft in flight after this long, for
    /// the smoke run and scripted checks
    bailout: Option<f64>,
    /// --car-bailout SECONDS: drive a car at speed and bail out after this
    /// long, for the smoke run and scripted checks
    car_bailout: Option<f64>,
    /// --quick-car SECONDS: press the quick car switch three times from this
    /// second on (into a car, out, back into the same car), for the smoke run
    quick_car: Option<f64>,
    /// --no-save: neither load a resume snapshot nor write one (automated runs)
    no_save: bool,
}

const CLI_USAGE: &str = "gtw [--version] [--menu | --no-menu] [--start foot|car|plane] [--flat] [--carjack] [--firefight] [--police] [--crowd-check] [--bailout SECONDS] [--car-bailout SECONDS] [--quick-car SECONDS] [--no-save] [--menu-screen main|fly|aircraft|settings] [--menu-view LAT,LON,ALT_M] [--hangar mine|download[:FOLDER]] [--place \"city or address\"] [--lat D --lon D] [--alt M | --agl M] [--heading DEG] [--speed KT] [--time HOURS] [--time-rate X] [--day 0..364] [--clouds 0..1] [--storms 0..1] [--alto 0..1] [--wind KT,FROM_DEG] [--haze 0.2..40] [--rain 0..1] [--rain-at KM,BEARING] [--wet 0..1] [--birds off|low|medium|high] [--flock gull|crow|starling|buzzard|goose,KM[,BEARING[,AGL_M]]] [--snow auto|off|always] [--weather [clear|fair|hazy|overcast|windy|storm]] [--storm-at KM,BEARING[,RADIUS_KM][,shower|thunder|severe|supercell]] [--squall-at KM,BEARING[,LENGTH_KM]] [--strike cg|ic,KM,BEARING@SECONDS] [--flight-menu SECONDS] [--pause-menu flight|places|radio|weather|game|settings[:SECTION]|controls|failures[@SECONDS]] [--settings general|graphics|sound|camera|controls|map] [--airport CODE [--runway 28L] [--approach]] [--aircraft KEY] [--max-zoom 8..19] [--cockpit | --tail-view] [--fov DEG] [--no-vsync] [--no-taa] [--graphics very-low|low|medium|high|ultra] [--storm-quality low|medium|high|ultra] [--contrails | --no-contrails] [--dynamic FPS] [--render-scale 0.35..2] [--upscaler bilinear|fsr1|fsr3|fsr4] [--fsr4-install] [--headless] [--minimap plan|satellite] [--minimap-up north|heading] [--full-map] [--fps-log] [--bench SECONDS] [--mute] [--lang CODE] [--fuel 0..1] [--cold] [--arcade] [--mcp | --no-mcp] [--mcp-port PORT] [--offline] [--imagery URL_TEMPLATE] [--google | --no-google] [--photoreal | --no-photoreal] [--photo-detail low|medium|high|ultra] [--no-pave] [--google-key KEY] [--hold SECONDS] [--no-scenery] [--surface-probe LAT,LON] [--livery N] [--still] [--boost-at SECONDS] [--stage-at SECONDS] [--engines GROUP] [--ship] [--damage ...]";

fn parse_args() -> Args {
    let v: Vec<String> = std::env::args().skip(1).collect();
    if v.iter().any(|s| s == "--help" || s == "-h") {
        println!("{CLI_USAGE}");
        std::process::exit(0);
    }
    match parse_args_from(&v) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}\nRun with --help for usage.");
            std::process::exit(2);
        }
    }
}

fn parse_args_from(v: &[String]) -> Result<Args, String> {
    let mut a = Args {
        lat: 37.8085,
        lon: -122.4650,
        alt: None,
        agl: None,
        heading: 95.0,
        place: None,
        max_zoom: 17,
        hour: 16.6,
        clouds: 0.5,
        storms: None,
        storm_at: Vec::new(),
        birds: None,
        flocks: Vec::new(),
        squall_at: Vec::new(),
        rain_at: None,
        time_rate: None,
        alto: None,
        wind: None,
        haze: None,
        day: None,
        weather_panel: false,
        live_weather: false,
        find_storms: false,
        surface_probe: None,
        vsync: true,
        taa: true,
        graphics: None,
        storm_quality: None,
        dynamic: None,
        contrails: None,
        render_scale: None,
        upscaler: None,
        fps_log: false,
        bench: None,
        headless: false,
        minimap_plan: None,
        minimap_heading_up: None,
        full_map: false,
        offline: false,
        snow: None,
        shots: Vec::new(),
        record: None,
        crash_at: None,
        mp: None,
        mp_mirror: false,
        mp_list: None,
        cursor: None,
        clicks: Vec::new(),
        boost_at: None,
        ap_script: Vec::new(),
        stage_at: None,
        engines: None,
        ship: false,
        hold: 0.0,
        size: (1600, 900),
        imagery: "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}".into(),
        google_key: std::env::var("GOOGLE_MAPS_API_KEY").ok(),
        google: None,
        photoreal: None,
        photo_detail: None,
        cam: None,
        start_view: None,
        fov: None,
        mute: false,
        lang: None,
        menu: None,
        menu_view: None,
        menu_go: None,
        damage: None,
        pause_menu: None,
        flight_menu: None,
        settings: None,
        hangar: None,
        menu_screen: None,
        pos_set: false,
        airport: None,
        runway: None,
        approach: false,
        aircraft: None,
        livery: None,
        no_hud: false,
        rain: None,
        wet: None,
        speed: None,
        weather_preset: None,
        strikes: Vec::new(),
        fuel: None,
        cold: false,
        arcade: false,
        mcp: true,
        mcp_port: mcp::rpc::DEFAULT_PORT,
        start: None,
        flat: false,
        carjack: false,
        firefight: false,
        police: false,
        crowd_check: false,
        bailout: None,
        car_bailout: None,
        quick_car: None,
        no_save: false,
    };
    let mut i = 0;
    let req = |flag: &str, i: usize| -> Result<&str, String> {
        v.get(i + 1).map(|s| s.as_str()).ok_or_else(|| format!("{flag} requires a value"))
    };
    let req_num = |flag: &str, i: usize| -> Result<f64, String> {
        let s = req(flag, i)?;
        let x: f64 = s.parse().map_err(|_| format!("{flag}: invalid number '{s}'"))?;
        if !x.is_finite() {
            return Err(format!("{flag}: number must be finite ('{s}')"));
        }
        Ok(x)
    };
    let req_nums = |flag: &str, i: usize, min: usize, max: usize| -> Result<Vec<f64>, String> {
        let s = req(flag, i)?;
        let mut out = Vec::new();
        for part in s.split(',') {
            let x: f64 = part.parse().map_err(|_| format!("{flag}: invalid number '{part}' in '{s}'"))?;
            if !x.is_finite() {
                return Err(format!("{flag}: non-finite number '{part}' in '{s}'"));
            }
            out.push(x);
        }
        if out.len() < min || out.len() > max {
            return Err(format!("{flag}: expected {} value(s), got '{}'", if min == max { min.to_string() } else { format!("{min}..={max}") }, s));
        }
        Ok(out)
    };
    while i < v.len() {
        let mut used = 2;
        let flag = v[i].as_str();
        match flag {
            "--minimap" => {
                let s = req(flag, i)?;
                a.minimap_plan = Some(match s {
                    "plan" => true,
                    "satellite" => false,
                    _ => return Err(format!("{flag} takes plan or satellite, got '{s}'")),
                });
            }
            "--full-map" => {
                a.full_map = true;
                used = 1;
            }
            "--minimap-up" => {
                let s = req(flag, i)?;
                a.minimap_heading_up = Some(match s {
                    "north" => false,
                    "heading" => true,
                    _ => return Err(format!("{flag} takes north or heading, got '{s}'")),
                });
            }
            "--lat" => {
                a.lat = req_num(flag, i)?;
                if !(-90.0..=90.0).contains(&a.lat) {
                    return Err(format!("{flag}: latitude must be within -90..=90"));
                }
                a.pos_set = true;
                a.menu.get_or_insert(false);
            }
            "--lon" => {
                a.lon = req_num(flag, i)?;
                if !(-180.0..=180.0).contains(&a.lon) {
                    return Err(format!("{flag}: longitude must be within -180..=180"));
                }
                a.pos_set = true;
                a.menu.get_or_insert(false);
            }
            "--menu-go" => a.menu_go = Some(req_num(flag, i)?),
            "--menu-view" => {
                // lat,lon,altitude of the menu camera, for scripted screenshots
                let p = req_nums(flag, i, 3, 3)?;
                a.menu_view = Some((p[0], p[1], p[2]));
            }
            "--menu" => {
                a.menu = Some(true);
                used = 1;
            }
            "--menu-screen" => {
                // the start menu's screen: main (the default), fly (the globe), aircraft, settings
                let s = req(flag, i)?;
                a.menu_screen = Some(menu::Screen::parse(s).ok_or_else(|| format!("{flag}: expected main, fly, aircraft or settings, got '{s}'"))?);
                a.menu.get_or_insert(true);
            }
            "--no-menu" => {
                a.menu = Some(false);
                used = 1;
            }
            "--start" => {
                let s = req(flag, i)?;
                a.start = Some(StartMode::parse(s).ok_or_else(|| format!("{flag}: expected foot, car or plane, got '{s}'"))?);
            }
            "--flat" => {
                a.flat = true;
                used = 1;
            }
            "--police" => {
                a.police = true;
                used = 1;
            }
            "--firefight" => {
                a.firefight = true;
                used = 1;
            }
            "--carjack" => {
                a.carjack = true;
                used = 1;
            }
            "--crowd-check" => {
                a.crowd_check = true;
                used = 1;
            }
            "--bailout" => {
                let t = req_num(flag, i)?;
                if t < 0.0 {
                    return Err(format!("{flag}: seconds must be zero or more"));
                }
                a.bailout = Some(t);
            }
            "--car-bailout" => {
                let t = req_num(flag, i)?;
                if t < 0.0 {
                    return Err(format!("{flag}: seconds must be zero or more"));
                }
                a.car_bailout = Some(t);
            }
            "--quick-car" => {
                let t = req_num(flag, i)?;
                if t < 0.0 {
                    return Err(format!("{flag}: seconds must be zero or more"));
                }
                a.quick_car = Some(t);
            }
            "--no-save" => {
                a.no_save = true;
                used = 1;
            }
            "--cockpit" | "--tail-view" => {
                a.start_view = Some(if v[i] == "--cockpit" { 1 } else { settings::TAIL_VIEW });
                used = 1;
            }
            "--fov" => {
                a.fov = Some(req_num(flag, i)? as f32);
                used = 2;
            }
            "--airport" => {
                a.airport = Some(req(flag, i)?.to_string());
                a.menu.get_or_insert(false);
            }
            "--runway" => a.runway = Some(req(flag, i)?.to_string()),
            "--livery" => a.livery = Some(req(flag, i)?.parse().map_err(|_| format!("bad --livery"))?),
            "--aircraft" => {
                let k = req(flag, i)?;
                if aircraft::by_key(k).is_none() {
                    return Err(format!("unknown aircraft '{k}' (try {})", aircraft::list().iter().map(|s| s.keys[0]).collect::<Vec<_>>().join(", ")));
                }
                a.aircraft = Some(k.to_string());
            }
            "--approach" => {
                a.approach = true;
                used = 1;
            }
            "--alt" => a.alt = Some(req_num(flag, i)?),
            "--agl" => a.agl = Some(req_num(flag, i)?),
            "--heading" => a.heading = req_num(flag, i)?,
            "--place" => {
                a.place = Some(req(flag, i)?.to_string());
                a.pos_set = true;
                a.menu.get_or_insert(false);
            }
            "--max-zoom" => a.max_zoom = req_num(flag, i)?.clamp(8.0, 19.0) as u8,
            "--time" => a.hour = req_num(flag, i)?,
            "--clouds" => a.clouds = req_num(flag, i)? as f32,
            "--storms" => a.storms = Some(req_num(flag, i)? as f32),
            "--birds" => {
                let s = req(flag, i)?;
                a.birds = Some(graphics::Level::parse(s).ok_or_else(|| format!("{flag}: invalid level '{s}'"))?);
            }
            "--flock" => {
                let s = req(flag, i)?;
                let (kind, values) = s.split_once(',').ok_or_else(|| format!("{flag}: expected kind,km[,bearing[,agl]], got '{s}'"))?;
                let kind = birds::Kind::parse(kind).ok_or_else(|| format!("{flag}: unknown bird kind '{kind}'"))?;
                let values: Vec<f64> = values.split(',').map(|part| {
                    part.parse::<f64>().ok().filter(|n| n.is_finite())
                        .ok_or_else(|| format!("{flag}: invalid number '{part}' in '{s}'"))
                }).collect::<Result<_, _>>()?;
                if values.len() > 3 {
                    return Err(format!("{flag}: expected kind,km[,bearing[,agl]], got '{s}'"));
                }
                // Without a bearing, place the flock ahead on the aircraft's path.
                a.flocks.push((kind, values[0], values.get(1).copied().unwrap_or(f64::NAN), values.get(2).copied()));
            }
            "--storm-at" => {
                // km,bearing[,radius km[,shower|thunder|severe|supercell]]: a convective cell that far
                // from the spawn, a mature cumulonimbus unless a kind says otherwise (repeatable)
                let s = req(flag, i)?;
                let f: Vec<&str> = s.split(',').collect();
                let p: Vec<f64> = f.iter().take(3).map_while(|x| x.parse::<f64>().ok().filter(|n| n.is_finite())).collect();
                let rest = &f[p.len()..];
                let kind = match rest {
                    [] => None,
                    [k] => Some(weather::CellKind::parse(k).ok_or_else(|| format!("{flag}: unknown storm kind '{k}' in '{s}'"))?),
                    _ => return Err(format!("{flag}: expected km,bearing[,radius][,kind], got '{s}'")),
                };
                if p.len() < 2 {
                    return Err(format!("{flag}: expected km,bearing[,radius][,kind], got '{s}'"));
                }
                let r = p.get(2).copied().unwrap_or(match kind {
                    Some(weather::CellKind::Shower) => 3.2,
                    Some(weather::CellKind::Thunder) => 7.5,
                    Some(weather::CellKind::Supercell) => weather::SUPER_R,
                    _ => 10.0,
                });
                a.storm_at.push((p[0], p[1], r, kind));
            }
            "--squall-at" => {
                // km,bearing[,length km]: a squall line that far from the spawn, lying
                // across that bearing (the wind aloft blows from there unless --wind says)
                let p = req_nums(flag, i, 2, 3)?;
                a.squall_at.push((p[0], p[1], p.get(2).copied().unwrap_or(100.0)));
            }
            "--rain-at" => {
                // km,bearing: centre the rain deck's area (--rain) that far from the spawn
                let p = req_nums(flag, i, 2, 2)?;
                a.rain_at = Some((p[0], p[1]));
            }
            "--time-rate" => a.time_rate = Some(req_num(flag, i)?),
            "--alto" => a.alto = Some(req_num(flag, i)? as f32),
            "--wind" => {
                // knots,from-degrees
                let p = req_nums(flag, i, 2, 2)?;
                a.wind = Some((p[0], p[1]));
            }
            "--haze" => a.haze = Some(req_num(flag, i)? as f32),
            "--day" => a.day = Some(req_num(flag, i)?),
            "--weather" => {
                // a preset name (clear, fair, hazy, overcast, windy, storm), or on its own: open the weather panel
                match v.get(i + 1).filter(|s| !s.starts_with("--")) {
                    Some(p) => a.weather_preset = Some(p.clone()),
                    None => {
                        a.weather_panel = true;
                        used = 1;
                    }
                }
            }
            "--strike" => {
                // cg|ic,km,bearing@seconds: a lightning strike that far from the aircraft at that game time
                let s = req(flag, i)?;
                let (head, at_s) = s.split_once('@').ok_or_else(|| format!("{flag}: expected cg|ic,km[,bearing]@seconds, got '{s}'"))?;
                let at: f64 = at_s.parse().map_err(|_| format!("{flag}: invalid time '{at_s}' in '{s}'"))?;
                let p: Vec<&str> = head.split(',').collect();
                let kind = match p.first().copied().unwrap_or("") {
                    k if k.eq_ignore_ascii_case("ic") => storm::Kind::Cloud,
                    k if k.eq_ignore_ascii_case("cg") => storm::Kind::Ground,
                    k => return Err(format!("{flag}: expected cg or ic, got '{k}' in '{s}'")),
                };
                let km: f64 = p.get(1).ok_or_else(|| format!("{flag}: missing distance in '{s}'"))?.parse().map_err(|_| format!("{flag}: invalid distance in '{s}'"))?;
                let bearing: f64 = match p.get(2) {
                    Some(b) => b.parse().map_err(|_| format!("{flag}: invalid bearing '{b}' in '{s}'"))?,
                    None => 0.0,
                };
                a.strikes.push(storm::Forced { at, kind, km, bearing });
            }
            "--imagery" => a.imagery = req(flag, i)?.to_string(),
            "--crash-at" => a.crash_at = Some(req_num(flag, i)?),
            "--boost-at" => a.boost_at = Some(req_num(flag, i)?),
            "--ap" => {
                let s = req(flag, i)?;
                let (m, t) = s.split_once('@').ok_or_else(|| format!("{flag}: expected mode@seconds, got '{s}'"))?;
                let t: f64 = t.parse().map_err(|_| format!("{flag}: invalid time '{t}' in '{s}'"))?;
                a.ap_script.push((t, m.to_ascii_lowercase()));
            }
            "--stage-at" => a.stage_at = Some(req_num(flag, i)?),
            "--engines" => {
                let k = req_num(flag, i)?;
                if k < 0.0 {
                    return Err(format!("{flag}: expected non-negative integer, got {k}"));
                }
                a.engines = Some(k as usize);
            }
            "--ship" => {
                a.ship = true;
                used = 1;
            }
            "--hold" => a.hold = req_num(flag, i)?,
            "--damage" => a.damage = Some(req(flag, i)?.to_string()),
            "--flight-menu" => a.flight_menu = Some(req_num(flag, i)?),
            "--pause-menu" => {
                // page[@seconds]: open the flight panel (Tab) or the pause menu on that page, for scripted screenshots.
                // `settings:SECTION` (or a section's name alone, e.g. `graphics`) opens the settings screen there.
                let s = req(flag, i)?;
                let (spec, t) = match s.split_once('@') {
                    Some((sp, ts)) => (sp, ts.parse::<f64>().map_err(|_| format!("{flag}: invalid time '{ts}' in '{s}'"))?),
                    None => (s, 0.0),
                };
                let (pg, sec) = match spec.split_once(':') {
                    Some((p, sec_s)) => (p, Some(settings_ui::Section::parse(sec_s).ok_or_else(|| format!("{flag}: unknown settings section '{sec_s}'"))?)),
                    None => (spec, None),
                };
                let page = match (menu::Page::parse(pg), settings_ui::Section::parse(pg)) {
                    (Some(p), _) => (p, sec),
                    (None, Some(s)) => (menu::Page::Settings, Some(s)),
                    _ => return Err(format!("{flag}: unknown page '{pg}' in '{s}'")),
                };
                a.pause_menu = Some((page.0, page.1, t));
            }
            "--settings" => {
                // the start menu's settings screen, open on this section
                let s = req(flag, i)?;
                let sec = settings_ui::Section::parse(s).ok_or_else(|| format!("{flag}: unknown section '{s}'"))?;
                a.settings = Some(sec);
                a.menu.get_or_insert(true);
            }
            "--hangar" => {
                let f = req(flag, i)?;
                let (page, sel) = f.split_once(':').map(|(p, s)| (p, Some(s.to_string()))).unwrap_or((f, None));
                let tab = if page.starts_with('d') {
                    hangar_ui::Tab::Download
                } else if page.starts_with('m') {
                    hangar_ui::Tab::Mine
                } else {
                    return Err(format!("{flag}: expected mine or download[:FOLDER], got '{f}'"));
                };
                a.hangar = Some((tab, sel));
                a.menu.get_or_insert(true);
            }
            "--width" => {
                let w = req_num(flag, i)?;
                if w < 1.0 {
                    return Err(format!("{flag}: width must be positive"));
                }
                a.size.0 = w as u32;
            }
            "--height" => {
                let h = req_num(flag, i)?;
                if h < 1.0 {
                    return Err(format!("{flag}: height must be positive"));
                }
                a.size.1 = h as u32;
            }
            "--cam" => {
                // yaw,pitch,distance of the chase camera, for scripted screenshots
                let p = req_nums(flag, i, 3, 3)?;
                a.cam = Some((p[0], p[1], p[2]));
            }
            "--cursor" => {
                // x,y window pixels: the mouse, for scripted screenshots
                let p = req_nums(flag, i, 2, 2)?;
                a.cursor = Some((p[0], p[1]));
            }
            "--click" | "--wheel" => {
                // --click seconds[,held seconds[,x,y]]: a left click (at --cursor, or x,y)
                // --wheel seconds,notches[,x,y]: the mouse wheel turned
                let p = req_nums(flag, i, 1, 4)?;
                let at = (p.len() >= 4).then(|| (p[2], p[3]));
                let t = p[0];
                if flag == "--click" {
                    a.clicks.push(MouseScript { t, at, ev: 1.0 });
                    a.clicks.push(MouseScript { t: t + p.get(1).copied().unwrap_or(0.1), at: None, ev: 0.0 });
                } else {
                    a.clicks.push(MouseScript { t, at, ev: 100.0 + p.get(1).copied().unwrap_or(1.0) });
                }
                a.clicks.sort_by(|x, y| x.t.total_cmp(&y.t));
            }
            "--shot" => {
                // path@seconds[@yaw,pitch,distance]
                let s = req(flag, i)?;
                let f: Vec<&str> = s.split('@').collect();
                if f.len() < 2 || f.len() > 3 {
                    return Err(format!("{flag}: expected path@seconds[@yaw,pitch,distance], got '{s}'"));
                }
                let t: f64 = f[1].parse().map_err(|_| format!("{flag}: invalid time '{}' in '{s}'", f[1]))?;
                let cam = if let Some(cs) = f.get(2) {
                    let c: Vec<f64> = cs.split(',').map(|x| x.parse::<f64>()).collect::<Result<_, _>>().map_err(|_| format!("{flag}: invalid camera '{cs}' in '{s}'"))?;
                    if c.len() != 3 {
                        return Err(format!("{flag}: camera needs yaw,pitch,distance, got '{cs}'"));
                    }
                    Some((c[0], c[1], c[2]))
                } else {
                    None
                };
                a.shots.push((t, PathBuf::from(f[0]), cam));
                a.menu.get_or_insert(false);
            }
            "--record" => {
                // dir@start@seconds: every frame steps 1/30 s; PNG frames + audio.wav
                let s = req(flag, i)?;
                let f: Vec<&str> = s.split('@').collect();
                if f.len() != 3 {
                    return Err(format!("{flag}: expected dir@start@seconds, got '{s}'"));
                }
                let start: f64 = f[1].parse().map_err(|_| format!("{flag}: invalid start '{}' in '{s}'", f[1]))?;
                let secs: f64 = f[2].parse().map_err(|_| format!("{flag}: invalid duration '{}' in '{s}'", f[2]))?;
                a.record = Some((PathBuf::from(f[0]), start, secs));
                a.menu.get_or_insert(false);
            }
            "--no-vsync" => {
                a.vsync = false;
                used = 1;
            }
            "--no-taa" => {
                a.taa = false;
                used = 1;
            }
            "--rain" => a.rain = Some(req_num(flag, i)? as f32),
            "--wet" => a.wet = Some(req_num(flag, i)? as f32),
            "--speed" => a.speed = Some(req_num(flag, i)?),
            "--graphics" => {
                let s = req(flag, i)?;
                a.graphics = Some(graphics::Preset::parse(s).ok_or_else(|| format!("{flag}: expected very-low, low, medium, high or ultra, got '{s}'"))?);
            }
            "--dynamic" => a.dynamic = Some(req_num(flag, i)?.clamp(0.0, 240.0) as u16),
            "--storm-quality" => {
                let s = req(flag, i)?;
                a.storm_quality = Some(graphics::Level::parse(s).filter(|l| *l != graphics::Level::Off).ok_or_else(|| format!("{flag}: expected low, medium, high or ultra, got '{s}'"))?);
            }
            "--contrails" => {
                a.contrails = Some(true);
                used = 1;
            }
            "--no-contrails" => {
                a.contrails = Some(false);
                used = 1;
            }
            "--render-scale" => a.render_scale = Some((req_num(flag, i)? as f32).clamp(graphics::SCALE_MIN, graphics::SCALE_MAX)),
            "--upscaler" => {
                let s = req(flag, i)?;
                a.upscaler = Some(graphics::Upscaler::parse(s).ok_or_else(|| format!("{flag}: expected bilinear, fsr1, fsr3 or fsr4, got '{s}'"))?);
            }
            "--headless" => {
                a.headless = true;
                used = 1;
            }
            "--live-weather" => {
                a.live_weather = true;
                used = 1;
            }
            "--find-storms" => {
                a.find_storms = true;
                used = 1;
            }
            "--surface-probe" => {
                let p = req_nums(flag, i, 2, 2)?;
                if !(-90.0..=90.0).contains(&p[0]) || !(-180.0..=180.0).contains(&p[1]) {
                    return Err(format!("{flag}: latitude must be within -90..=90 and longitude within -180..=180"));
                }
                a.surface_probe = Some((p[0], p[1]));
            }
            "--bench" => a.bench = Some(req_num(flag, i)?.clamp(3.0, 120.0)),
            "--fps-log" => {
                a.fps_log = true;
                used = 1;
            }
            "--no-hud" => {
                a.no_hud = true;
                used = 1;
            }
            // Without the hand-made airport scenery: the airfields as the game builds them.
            "--no-scenery" => {
                scenery::DISABLED.store(true, std::sync::atomic::Ordering::Relaxed);
                used = 1;
            }
            "--still" => {
                // (read by `still_mode`): --shot pictures cut the aircraft out
                // on a transparent background, for the aircraft picker
                a.no_hud = true;
                used = 1;
            }
            "--fuel" => a.fuel = Some(req_num(flag, i)?.clamp(0.0, 1.0)),
            "--arcade" => {
                a.arcade = true;
                used = 1;
            }
            "--cold" => {
                a.cold = true;
                used = 1;
            }
            "--mcp" => {
                a.mcp = true;
                used = 1;
            }
            "--no-mcp" => {
                a.mcp = false;
                used = 1;
            }
            "--mcp-port" => {
                let s = req(flag, i)?;
                let p: u16 = s.parse().map_err(|_| format!("{flag}: invalid port '{s}'"))?;
                if p == 0 {
                    return Err(format!("{flag}: port must be 1..=65535"));
                }
                a.mcp_port = p;
            }
            "--photo-detail" => {
                let s = req(flag, i)?;
                a.photo_detail = Some(gmaps::Detail::parse(s).ok_or_else(|| format!("{flag} takes low, medium, high or ultra, got '{s}'"))?);
            }
            "--no-pave" => {
                pave::ON.store(false, std::sync::atomic::Ordering::Relaxed);
                used = 1;
            }
            "--mute" => {
                a.mute = true;
                used = 1;
            }
            "--lang" => {
                let s = req(flag, i)?;
                a.lang = Some(i18n::Lang::parse(s).ok_or_else(|| {
                    let codes = i18n::Lang::all().iter().map(|l| l.code()).collect::<Vec<_>>().join(", ");
                    format!("{flag} takes one of: {codes}, got '{s}'")
                })?);
            }
            "--mp" => {
                let s = req(flag, i)?;
                let (server, name) = match s.split_once(',') {
                    Some((a, b)) => (a.to_string(), Some(b.to_string())),
                    None => (s.to_string(), None),
                };
                a.mp = Some((server, name));
            }
            "--mp-list" => a.mp_list = Some(req(flag, i)?.to_string()),
            "--mp-mirror" => {
                a.mp_mirror = true;
                used = 1;
            }
            "--snow" => {
                let s = req(flag, i)?;
                a.snow = Some(snow::Mode::parse(s).ok_or_else(|| format!("{flag} takes auto, off or always, got '{s}'"))?);
            }
            "--offline" => {
                a.offline = true;
                used = 1;
            }
            "--google-key" => a.google_key = Some(req(flag, i)?.to_string()),
            "--google" => {
                a.google = Some(true);
                used = 1;
            }
            "--no-google" => {
                a.google = Some(false);
                used = 1;
            }
            "--photoreal" => {
                a.photoreal = Some(true);
                used = 1;
            }
            "--no-photoreal" => {
                a.photoreal = Some(false);
                used = 1;
            }
            other => {
                return Err(format!("unknown argument '{other}'"));
            }
        }
        i += used;
    }
    a.shots.sort_by(|x, y| x.0.total_cmp(&y.0));
    Ok(a)
}

/// Runs that stay off the network (offline, and the scripted screenshots,
/// recordings, benchmarks and headless checks), so they neither show up to
/// other pilots nor depend on the relays. Kept for when multiplayer returns;
/// the shipped client does not connect at all.
fn mp_kept_off(a: &Args) -> bool {
    a.offline || a.bench.is_some() || !a.shots.is_empty() || std::env::args().any(|x| matches!(x.as_str(), "--headless" | "--record" | "--still"))
}

/// `--still`: screenshots for the aircraft picker, the aircraft alone on a
/// transparent background (post.wgsl `finish` keys it out by depth, so fly it
/// clear of the ground and anything else within 150 m), saved with alpha.
fn still_mode() -> bool {
    static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *S.get_or_init(|| std::env::args().any(|a| a == "--still"))
}

fn url_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Look a place name up with OpenStreetMap's Nominatim. Returns lat, lon (degrees) and a label.
fn geocode(f: &fetch::Fetcher, q: &str) -> Option<(f64, f64, String)> {
    let url = format!("https://nominatim.openstreetmap.org/search?format=json&limit=1&accept-language={}&q={}", i18n::lang().code(), url_encode(q));
    let j: serde_json::Value = serde_json::from_slice(&f.get(&url).ok()?).ok()?;
    let r = j.get(0)?;
    Some((r["lat"].as_str()?.parse().ok()?, r["lon"].as_str()?.parse().ok()?, r["display_name"].as_str().unwrap_or(q).to_string()))
}

fn ground_elev(src: &sources::Sources, lat: f64, lon: f64) -> f64 {
    let id = geo::TileId::at(lat.to_radians(), lon.to_radians(), 11);
    let (u, v) = id.frac(lat.to_radians(), lon.to_radians());
    src.elev(id).map(|e| e.sample(u, v) as f64).unwrap_or(0.0).max(0.0)
}

/// The loading screen between the start screen and the flight: when it
/// began, the most tiles seen loading at once, how far along it is, since
/// when hardly anything has been loading, when it was done (it then fades),
/// and which tip it shows.
#[derive(Clone, Debug)]
struct Loading {
    t0: f64,
    most: usize,
    frac: f64,
    quiet_since: Option<f64>,
    done: Option<f64>,
    tip: usize,
}
impl Loading {
    /// shown at least this long, at most this long (s), fading out over FADE
    const MIN: f64 = 1.2;
    const MAX: f64 = 25.0;
    const FADE: f64 = 0.6;
    fn new(now: f64) -> Self {
        Loading { t0: now, most: 0, frac: 0.0, quiet_since: None, done: None, tip: (now * 1000.0) as usize }
    }
}

/// The bar for the aircraft's shaders: the pipelines done filled in, and a
/// glint running over the one being compiled (it gives no progress of its own).
fn prep_bar(p: &egui::Painter, bar: egui::Rect, prep: render::AircraftPrep, now: f64, a: f32) {
    let fade = |c: egui::Color32| c.gamma_multiply(a);
    p.rect_filled(bar, menu::R_WIDGET, fade(egui::Color32::from_gray(45)));
    let step = bar.width() / prep.total.max(1) as f32;
    let mut done = bar;
    done.set_width(step * prep.done as f32);
    p.rect_filled(done, menu::R_WIDGET, fade(menu::ACCENT));
    let x0 = bar.left() + done.width();
    let glint = (step * 0.3).min(80.0);
    let x = x0 + ((now * 0.6).fract() as f32) * (step + glint) - glint;
    let g = egui::Rect::from_x_y_ranges(x.max(x0)..=(x + glint).min(x0 + step), bar.y_range());
    if g.width() > 0.0 {
        p.rect_filled(g, menu::R_WIDGET, fade(menu::ACCENT.gamma_multiply(0.55)));
    }
}

/// The aircraft's shaders: the bar `w` wide with its top centred on `top`,
/// what they are at and why it takes so long under it (wrapped to `w`), on a
/// dark panel if `panel`.
fn draw_prep(p: &egui::Painter, top: egui::Pos2, w: f32, prep: render::AircraftPrep, now: f64, a: f32, panel: bool) {
    let fade = |c: egui::Color32| c.gamma_multiply(a);
    let s = prep.secs as u64;
    // (centred line by line: a galley laid out about x = 0)
    let centred = |text: String, col: egui::Color32| {
        let mut job = egui::text::LayoutJob::simple(text, menu::caption(), fade(col), w);
        job.halign = egui::Align::Center;
        p.layout_job(job)
    };
    let head = centred(t!("game.aircraft_shaders", prep.done + 1, prep.total, s / 60, s % 60), menu::ACCENT);
    let note = centred(t!("game.aircraft_shaders_note").to_string(), egui::Color32::from_gray(150));
    let bar = egui::Rect::from_center_size(egui::pos2(top.x, top.y + 3.0), egui::vec2(w, 6.0));
    let y_head = bar.bottom() + 10.0;
    let y_note = y_head + head.size().y + 4.0;
    if panel {
        let r = egui::Rect::from_min_max(egui::pos2(top.x - w / 2.0 - 18.0, top.y - 16.0), egui::pos2(top.x + w / 2.0 + 18.0, y_note + note.size().y + 14.0));
        p.rect_filled(r, 8.0, egui::Color32::from_black_alpha((190.0 * a) as u8));
    }
    prep_bar(p, bar, prep, now, a);
    p.galley(egui::pos2(top.x, y_head), head, egui::Color32::WHITE);
    p.galley(egui::pos2(top.x, y_note), note, egui::Color32::WHITE);
}

/// Shown on the loading screen, one at a time (translated in i18n.rs).
const LOADING_TIPS: &[&str] = &[
    "C switches between the chase view and the cockpit; drag the mouse to look around.",
    "F4 starts or stops the engine; for a start by hand: Ins battery, Page Up mixture, I magnetos, hold O.",
    "The Radio page of the flight menu (Tab) tunes VORs and ILSs; APR on the autopilot flies the ILS down.",
    "X sets the altimeter to the QNH before take-off and on the way down.",
    "F and V move the flaps a notch; L the landing gear; B the wheel brakes.",
    "Tab opens the flight menu: the aircraft, places, radio, autopilot, weather, the map and the camera.",
    "R starts again in the air over where you are; G goes to any place or address.",
    "The weather is real: METAR at the airports, with the sky and ground around you.",
    "F1 lists every key; joysticks and pedals are set up in Settings, Bindings.",
];

struct Game {
    window: Arc<Window>,
    r: Renderer,
    world: world::World,
    src: Arc<sources::Sources>,
    /// the Google API key as typed in the settings, and whether it is shown
    gkey: String,
    gkey_show: bool,
    /// Google Maps logo, once it has been shown
    gm_logo: Option<egui::TextureHandle>,
    /// the start screen's aircraft pictures (by index into `aircraft::list()`), once shown
    stills: std::collections::HashMap<usize, egui::TextureHandle>,
    /// the aircraft being flown, and its model
    spec: &'static aircraft::Spec,
    model: airframe::Model,
    /// renderer mesh of each model piece, of each breakable group, of the two shard shapes
    piece_mesh: Vec<usize>,
    group_mesh: Vec<usize>,
    /// does the piece have openings cut in it
    piece_cut: Vec<bool>,
    /// is the piece inside the cabin.
    piece_inner: Vec<bool>,
    /// each breakable group's centre and size, for the wreckage
    group_pivots: Vec<(Vec3, f32)>,
    /// the models of the other aircraft flown this session, already on the GPU
    hangar: Vec<Loaded>,
    /// aircraft models being built on a background thread (menu selection)
    building: Vec<(&'static aircraft::Spec, std::sync::mpsc::Receiver<airframe::Model>)>,
    plane: Plane,
    /// the F/A-18's missiles: master arm, seeker and the two wingtip shots
    weapons: weapons::Weapons,
    crashed: bool,
    crash: Option<Crash>,
    crash_real: f64,
    minimap: minimap::Minimap,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    keys: HashSet<KeyCode>,
    drag: bool,
    lean_drag: Option<(f64, f64)>,
    last_cursor: Option<(f64, f64)>,
    /// where the mouse is in the window (pixels), whatever it is doing
    cursor: Option<(f64, f64)>,
    /// mouse-look captures relative motion and aims the cockpit from screen centre
    mouse_captured: bool,
    /// the mouse pinned by --cursor (scripted screenshots)
    script_cursor: Option<(f64, f64)>,
    /// scripted mouse events (--click, --wheel)
    script_clicks: Vec<MouseScript>,
    /// a cockpit hotspot the left button went down on: which, when, and
    /// whether its `hold` action has taken over (the key turned to START)
    hot_press: Option<(usize, f64, bool)>,
    /// keys held for a moment by the mouse wheel over a hotspot (until when)
    wheel_hold: Vec<(KeyCode, f64)>,
    /// wheel movement not yet a whole notch (trackpads)
    wheel_acc: cockpit::WheelSteps,
    hot_keys: HashSet<KeyCode>,
    cockpit_controls: Vec<(aircraft::Hotspot, Option<usize>)>,
    pit_blocks: Vec<(usize, Vec3, Vec3)>,
    cam_yaw: f64,
    cam_pitch: f64,
    /// Seconds since the mouse last moved the view: on the ground the camera
    /// stays where the mouse put it, and only swings back behind the car once
    /// the mouse has been still for a moment (as in GTA).
    look_idle: f64,
    cam_dist: f64,
    cam_mode: u8,
    view_before_tail: u8,
    cam_pos: DVec3,
    cam_dir: DVec3,
    cam_look: DVec3,
    orbit: f64,
    /// how far the crash camera rises to see past buildings in the way (a
    /// fraction of its distance), and when that was last checked
    cam_rise: f64,
    cam_clear_t: f64,
    /// the crash camera's bearing round what it watches
    cam_ang: Option<f64>,
    cam_hold: f64,
    utc: f64,
    doy: f64,
    /// clouds, haze, wind, clock speed (the F3 panel)
    wx: weather::Weather,
    time: f64,
    real: f64,
    last: Instant,
    acc: f64,
    wave_off: DVec2,
    /// the shore distance field's squares (shore.rs)
    shore: shore::Shore,
    /// the camera in the ocean's coordinates (ocean.rs, wraps at its WRAP)
    ocean_off: DVec2,
    prev_cam: DVec3,
    prev_vp: [[f32; 4]; 4],
    /// graphics settings (the pause menu's Graphics page; taa toggles with F2),
    /// and what was last handed to the renderer and world
    gfx: graphics::Graphics,
    gfx_applied: Option<graphics::Graphics>,
    /// what is drawn with: `gfx`, or below it under dynamic quality (dynamic.rs)
    gfx_eff: graphics::Graphics,
    dynq: dynamic::Dynamic,
    /// storm cells were on screen last frame (dynamic quality lowers them first)
    storms_seen: bool,
    /// dynamic quality asked for on the command line (so it runs in --bench too)
    dyn_cli: bool,
    /// where the aircraft was drawn last frame, relative to that frame's camera
    prev_plane: Mat4,
    /// centre and half size of the aircraft in its body frame
    plane_box: [[f32; 4]; 2],
    /// the outside lights of the aircraft being flown
    lamps: Vec<airframe::Lamp>,
    frame: u64,
    fps: f64,
    /// --fps-log: on, start of this second, frames in it, its slowest frame
    fps_log: (bool, Instant, u32, f64),
    paused: bool,
    show_help: bool,
    show_hud: bool,
    /// the hud in the cockpit view.
    hud_cockpit: bool,
    /// the flight path marker on the hud (off by default)
    path_marker: bool,
    /// arcade mode (settings.rs): the fun features on
    arcade: bool,
    goto_open: bool,
    goto_text: String,
    goto_rx: Option<std::sync::mpsc::Receiver<Option<(f64, f64, f64, String)>>>,
    status: String,
    status_until: f64,
    shots: Vec<(f64, PathBuf, Option<(f64, f64, f64)>)>,
    crash_at: Option<f64>,
    boost_at: Option<f64>,
    stage_at: Option<f64>,
    engines: Option<usize>,
    hold: f64,
    gilrs: Option<gilrs::Gilrs>,
    pad: Controls,
    /// the gamepad last used (the one whose sticks fly the aircraft)
    pad_id: Option<gilrs::GamepadId>,
    /// pads already given the Xbox layout (so a pad it does not take on is not reopened forever)
    pad_fixed: Vec<[u8; 16]>,
    /// the autopilot (autopilot.rs), and when it last let go (its warning)
    ap: autopilot::Autopilot,
    ap_off_t: f64,
    ap_script: Vec<(f64, String)>,
    /// gamepad input for the menus: key events for the next UI pass, a focus
    /// move out of a text box, a d-pad direction held (and when it repeats),
    /// and a request to pick out the screen's first choice
    pad_events: Vec<egui::Event>,
    pad_move: Option<egui::FocusDirection>,
    /// moving on past text boxes: direction, passes since the last move, moves made
    pad_skip: Option<(egui::FocusDirection, u8, u8)>,
    pad_rep: Option<(egui::Key, f64)>,
    pad_home: bool,
    /// Y (North) held on the gamepad, and whether it has been used with
    /// another button since: a Y chord arms or locks; Y alone gets out.
    pad_y: bool,
    pad_y_combo: bool,
    /// the pad's flying actions held now, and the key each holds
    pad_held: Vec<(&'static str, Option<KeyCode>)>,
    /// a word from binding the pad (what lost its binding), until when
    pad_note: (String, f64),
    /// the pad was used last, not the mouse: the middle of the cockpit view
    /// picks out the controls (see `pad_aim_at`)
    pad_aim: bool,
    /// the pad's sticks as read now, for the dead zone boxes in Settings (None: no pad)
    pad_live: Option<padmap::Live>,
    /// the camera look the view starts out at (right stick click goes back to it)
    cam_home: (f64, f64),
    rng: crash::Rng,
    audio: Option<audio::Audio>,
    record: Option<(PathBuf, f64, f64)>,
    rec_audio: Vec<[f32; 2]>,
    rec_n: u32,
    rec_t0: Instant,
    /// sound on (U), and its volume (0..1)
    sound_on: bool,
    volume: f32,
    /// snow lying on the ground (snow.rs, the Graphics settings)
    snow: snow::Mode,
    /// the flight panel (Tab), beside the running game, and the page it shows
    info_open: bool,
    /// the flight menu, a ring of icons on tab.
    radial: flightui::Radial,
    info_page: menu::Page,
    /// the pause menu: open, the page it shows, and a scripted opening
    pause_open: bool,
    pause_page: menu::Page,
    pause_at: Option<(menu::Page, Option<settings_ui::Section>, f64)>,
    /// when to open the flight menu, for scripted screenshots.
    radial_at: Option<f64>,
    /// the section the settings screen shows (settings_ui.rs)
    settings_sec: settings_ui::Section,
    /// mouse-look speed (1 = default)
    look_sens: f64,
    /// Settings › Camera: looking around turns the other way in the cockpit, outside (horizontal / vertical).
    invert_look_cockpit: bool,
    invert_look_outside_x: bool,
    invert_look_outside_y: bool,
    /// the pilot's head in the cockpit view, the cockpit's vertical field of
    /// view (deg), and whether the head was in use last frame
    head: cockpit::Head,
    cockpit_fov: f32,
    /// the instruments' own state: lags, gyros, the compass card
    gauges: gauges::Gauges,
    /// water on the windows (rain.rs)
    glass: rain::Glass,
    /// lightning, and the rain falling around the camera (storm.rs)
    lightning: storm::Lightning,
    rain_field: storm::RainField,
    /// rain falling where the camera is, 0..1, and how much of it is hail
    cam_rain: f32,
    cam_hail: f32,
    /// snowflakes around the camera (snow.rs, precip.wgsl): their field, how
    /// much of what falls at the camera is snow, the blowing snow there, and
    /// the fresh snow settling where it snows on the ground
    snow_field: storm::RainField,
    cam_snow: f32,
    cam_blow: f32,
    fresh: snow::Fresh,
    fresh_line: f32,
    /// how far the eye has opened up to the gloom under a storm, 0..1
    storm_adapt: f32,
    /// how far the eye has closed down to the city lights around at night, 0..1
    city_adapt: f32,
    /// where the night lights around were last measured, and how bright they were
    city_probe: Option<(DVec3, f32)>,
    head_live: bool,
    /// the cockpit warnings sounding, and when each latched one last tripped
    /// (pull up, too low, sink rate, gear) so they do not flicker
    warn: audio::Warn,
    warn_t: [f64; 4],
    /// for the sound: slow-following load factor (jolts stand out from it),
    /// when the last jolt was, last frame's ground contact, vertical speed,
    /// gear and flaps, and metal scraping along the ground this frame
    g_slow: f64,
    last_bump: f64,
    was_ground: bool,
    prev_vs: f64,
    prev_gear: f64,
    prev_flaps: f64,
    /// when the car last scraped or skidded hard (s)
    last_skid: f64,
    quit: bool,
    mode: Mode,
    /// the character on foot, and whether the aircraft is out in the world
    character: character::Character,
    plane_visible: bool,
    /// The player has bailed out: the aircraft flies on with nobody aboard.
    plane_unmanned: bool,
    /// The unmanned aircraft has come down; it is no longer stepped or drawn
    /// (its wreck is the crash scene).
    plane_wrecked: bool,
    /// Seconds since the bailout, and which way the empty aircraft is banked
    /// away from the player.
    unmanned_t: f64,
    unmanned_dir: f64,
    /// --bailout: when to leave the aircraft, whether it has happened, and
    /// whether the scripted run has come back to the ground.
    bailout_at: Option<f64>,
    bailout_done: bool,
    bailout_finished: bool,
    /// --car-bailout: when to leave the moving car, and whether the scripted
    /// run has left it and come back to the ground.
    car_bailout_at: Option<f64>,
    /// --quick-car: when the scripted switches start, and how many are done
    quick_car_at: Option<f64>,
    quick_car_step: u8,
    car_bailout_done: bool,
    car_bailout_finished: bool,
    /// The player was in the hood view; the roll forces the third-person
    /// camera and this puts the view back once the body is up.
    car_bailout_restore_view: bool,
    /// the car being driven, and the last one left behind (re-enterable)
    vehicle: Option<vehicle::Vehicle>,
    last_car: Option<vehicle::Vehicle>,
    /// `--carjack`: the scripted take-and-exit the headless smoke run drives
    carjack: bool,
    carjack_step: u8,
    /// the eight player car models' wheel positions and sizes
    car_geom: Vec<cars::CarGeom>,
    /// The driven car's headlights switched by hand (`car_lights`); `None`
    /// follows the dusk, as the traffic's do.
    car_lights: Option<bool>,
    /// a menu start asked for on foot rather than in the air
    start_on_foot: bool,
    /// the bindings context the settings screen is editing
    bind_ctx: bind::Context,
    /// what a menu start takes off in (foot unless --start plane)
    start_mode: StartMode,
    /// on foot: first person, and the avatar's palette
    ground_first_person: bool,
    avatar_style: u8,
    /// the gamepad's on-foot buttons: sprint held, jump pressed this frame
    pad_ground_sprint: bool,
    pad_jump: bool,
    /// the gamepad's car controls held: A accelerates, X brakes and reverses
    pad_car_throttle: bool,
    pad_car_brake: bool,
    /// the gamepad's car handbrake held
    pad_car_handbrake: bool,
    /// write the resume snapshot while playing (phase 5)
    autosave: bool,
    /// whether this run may load and write the resume snapshot (--no-save turns it off)
    save_enabled: bool,
    /// the snapshot found at startup, offered as Continue on the main menu
    save: Option<save::SaveState>,
    /// seconds since the last autosave
    save_t: f64,
    menu: menu::Menu,
    menu_go: Option<f64>,
    heading: f64,
    destr: destruct::Destruction,
    /// parts that have come off the aircraft and are falling
    sheds: damage::Sheds,
    /// origin of the particle system's local frame, and how far it moved this frame
    fx_anchor: DVec3,
    fx_shift: DVec3,
    smoke_acc: f32,
    /// things that just broke, to flash on the HUD: text, when
    flash: Vec<(String, f64)>,
    /// the airport notice and when it last changed.
    airport_note: (String, f64),
    /// a weapon's fireball for the renderer's light: position, power, when
    weapon_flash: Option<(DVec3, f32, f64)>,
    /// aircraft shot down and still falling: they burn on the way down and
    /// blow up again where they hit the ground
    damage_spec: Option<String>,
    /// group wreck meshes have been cut down and need restoring on respawn
    wreck_dirty: bool,
    /// how long the aircraft has lain wrecked (unburnt), and when that was last looked at
    wreck_t: f64,
    wreck_seen: f64,
    start_rx: Option<std::sync::mpsc::Receiver<(f64, f64, f64)>>,
    /// the loading screen, from the start screen into the air (see `Loading`)
    loading: Option<Loading>,
    name_rx: Option<std::sync::mpsc::Receiver<String>>,
    last_click: f64,
    n_cars: usize,
    /// The wanted stars, the police and the pickups (chase.rs).
    law: chase::Law,
    /// The ground weapons, rockets in flight and wrecks (firefight.rs).
    arms: firefight::Arms,
    /// hand-made scenery objects drawn last frame (for the credits)
    n_scenery: usize,
    skyglow: skyglow::SkyGlow,
    /// today's real snow cover around the camera (snowmap.rs)
    snowmap: snowmap::SnowMap,
    /// dynamic snow tracks and crash trails carved into lying snow (snowtrack.rs)
    snowtrack: snowtrack::SnowTrack,
    /// birds around the camera (birds.rs), and the setting for this run if given
    birds: birds::Birds,
    birds_level: Option<graphics::Level>,
    /// adaptive-LOD contrail simulation and reusable GPU draw buffer (contrails.rs)
    contrails: contrails::Contrails,
    contrail_draw: contrails::DrawData,
    /// bird instances drawn last frame (the fps log)
    bird_insts: usize,
    /// the flown aircraft's shape for bird strikes, and which type it is of
    bird_shape: (&'static str, birds::Shape),
    /// an airport start being prepared: (airport, the airfield if it could be put together, runway, on approach, keep the local time)
    airport_rx: Option<std::sync::mpsc::Receiver<(u32, Option<Arc<airports::Geo>>, Option<String>, bool, bool)>>,
    /// an airport start asked for on the command line
    pending_airport: Option<(u32, Option<String>, bool)>,
    /// the settings as last saved, the language picked in the game (None: the
    /// system's), and when they were last compared with the live ones
    prefs: settings::Settings,
    /// where the last flight started.
    last_start: Option<settings::LastStart>,
    prefs_lang: Option<i18n::Lang>,
    prefs_t: f64,
    /// real air traffic around the player, and the last frame's camera
    /// (view-projection, position) to put labels on it
    live_view: Option<(Mat4, DVec3)>,
    /// multiplayer (mp.rs): switched on, the relay and our name (settings),
    /// the connection while flying, and the other players this frame
    mp_on: bool,
    /// multiplayer is on in the settings but kept off for this run (scripted
    /// or offline): saved as on all the same, until changed by hand
    mp_held: bool,
    mp_server: String,
    mp_name: String,
    mp: Option<mp::Mp>,
    mp_players: Vec<mp::Remote>,
    /// on the start screen: the network's players for the globe (coarse),
    /// how many fly in all, and whether the relay sends a world map at all
    mp_world: Vec<mp_proto::Spot>,
    mp_world_total: u32,
    mp_world_known: bool,
    /// the network's servers (started when first wanted: settings, or "auto")
    mp_dir: Option<mp::Directory>,
    /// the server is typed in (not picked from the list)
    mp_custom: bool,
    /// where the server list is read from, in turn (--mp-list first)
    mp_list: Vec<String>,
    /// the near ones' stand-in aircraft, for posing their models (by player id)
    mp_puppets: std::collections::HashMap<u32, Plane>,
    /// the player's own types parked at the fields near by (ramp.rs)
    ramp: Vec<ramp::RampPlane>,
    /// the fields `ramp` has been filled for
    ramp_filled: HashSet<u32>,
    /// --mp-mirror (see Args)
    mp_mirror: bool,
    /// real weather (sets `wx` while `wx.live` is on)
    livewx: livewx::LiveWx,
    /// the real clouds on the start screen's globe
    gclouds: globeclouds::GlobeClouds,
    /// the start time has been set by hand (the menu's Time sliders, or
    /// --time/--day): the globe then shows that time instead of the real one
    menu_time_set: bool,
    /// the menu's local time and date as last seen (to notice them being moved)
    menu_time_seen: (f64, f64),
    /// joysticks, pedals and moved keys, and what was last saved of them
    binds: bind::Bindings,
    binds_stamp: String,
    /// random failures: on, the mean interval (minutes), when the next one comes
    fail_random: bool,
    fail_mean: f64,
    fail_next: Option<f64>,
    /// NAV 1, the ADF, the OBS and the altimeter setting
    radios: nav::Radios,
    /// waiting on the ground for the terrain to load: where, and until when at most
    hold_spot: Option<(f64, f64, f64)>,
    /// the AI copilot's tool calls, and the screenshots waiting for a frame
    mcp_calls: Option<crossbeam_channel::Receiver<mcp::rpc::Call>>,
    mcp_shots: Vec<copilot::PendingShot>,
    mcp_shot_n: u64,
    /// the copilot's throttle setting, held until the pilot moves the throttle
    mcp_throttle: Option<f64>,
    /// the bound throttle axis's last reading, to notice the pilot moving it
    throttle_axis: Option<f64>,
    /// --bench: the frame times being gathered for the launcher's graphics test
    bench: Option<Bench>,
}

/// The launcher's graphics test (`--bench SECONDS`): after a settling time
/// for the scenery to stream in, every frame's time is kept for SECONDS of
/// real time; then the figures go to stdout as one line
/// `@fable-bench {json}` and the game quits.
struct Bench {
    secs: f64,
    /// when the frames counted start (real seconds since the first frame)
    from: f64,
    clock: Instant,
    times: Vec<f64>,
}

impl Bench {
    /// Seconds given to the shaders, the terrain and the city to load first
    /// (the aircraft's own pipelines compile about 15 s in, see render.rs).
    const SETTLE: f64 = 16.0;

    fn new(secs: f64) -> Self {
        Bench { secs, from: Self::SETTLE, clock: Instant::now(), times: Vec::new() }
    }

    /// Counts a frame; true once the test is over.
    fn frame(&mut self, dt: f64, gpu: &str, size: (u32, u32), gfx: &graphics::Graphics) -> bool {
        let t = self.clock.elapsed().as_secs_f64();
        if t < self.from {
            return false;
        }
        self.times.push(dt);
        if t < self.from + self.secs {
            return false;
        }
        let mut v = self.times.clone();
        v.sort_by(|a, b| b.total_cmp(a));
        let n = v.len().max(1) as f64;
        let total: f64 = v.iter().sum();
        // the frame rate the slowest 1% and 0.1% of frames stay above (the
        // 99th and 99.9th percentile frame times): steady running, where a
        // mean of the slowest frames would be all the odd loading hitch
        let low = |share: f64| {
            let k = ((n * share) as usize).min(v.len().saturating_sub(1));
            v.get(k).map_or(0.0, |t| if *t > 0.0 { 1.0 / t } else { 0.0 })
        };
        let j = serde_json::json!({
            "fps": if total > 0.0 { n / total } else { 0.0 },
            "low1": low(0.01),
            "low01": low(0.001),
            "worst_ms": v.first().copied().unwrap_or(0.0) * 1000.0,
            // frames over 100 ms: the stutters a pilot notices
            "hitches": v.iter().filter(|t| **t > 0.1).count(),
            "frames": v.len(),
            "secs": total,
            "gpu": gpu,
            "width": size.0,
            "height": size.1,
            "preset": gfx.matches().map(graphics::Preset::name).unwrap_or("Custom"),
            "scale": gfx.render_scale(),
        });
        println!("@fable-bench {j}");
        use std::io::Write;
        let _ = std::io::stdout().flush();
        true
    }
}

impl Game {
    fn new(window: Arc<Window>, args: &Args) -> anyhow::Result<Self> {
        let (prefs, fresh) = settings::Settings::load_new();
        if fresh && !std::env::args().any(|a| a == "--headless" || a == "--shot" || a == "--record" || a == "--bench") {
            prefs.save();
        }
        // Saved graphics settings; the command line overrides them for this run.
        let mut gfx = graphics::Graphics::load();
        if let Some(l) = args.graphics {
            gfx.apply(l);
        }
        if let Some(l) = args.storm_quality {
            gfx.storms = l;
        }
        if let Some(f) = args.dynamic {
            gfx.dynamic = true;
            gfx.dyn_fps = f;
        }
        if let Some(on) = args.contrails {
            gfx.contrails = on;
        }
        gfx.vsync &= args.vsync;
        if args.bench.is_some() {
            // the graphics test measures the GPU, not a frame limit
            gfx.fps_cap = 0;
        }
        gfx.taa &= args.taa && prefs.taa;
        // A first start (nothing saved, no preset asked for) leaves the MSAA
        // and the preset to the GPU found: lighter on integrated graphics.
        let first = !graphics::Graphics::saved() && args.graphics.is_none();
        let samples = std::env::var("FABLE_MSAA").ok().and_then(|v| v.parse().ok()).or((!first).then_some(gfx.msaa as u32));
        let r = pollster::block_on(Renderer::new(window.clone(), gfx.vsync, samples))?;
        graphics::set_integrated(r.integrated);
        if r.integrated && first {
            let p = graphics::integrated_preset(r.vendor);
            gfx.apply(p);
            if let Some(l) = args.storm_quality {
                gfx.storms = l;
            }
            if let Some(on) = args.contrails {
                gfx.contrails = on;
            }
            log::info!("integrated graphics: {} preset until the graphics settings are saved", p.name());
        }
        if let Some(u) = args.upscaler {
            gfx.upscaler = u;
        }
        if let Some(sc) = args.render_scale {
            gfx.scale = sc;
        }
        let cache = paths::cache().unwrap_or_else(|| PathBuf::from("."));
        let legacy_cache = paths::legacy_cache();
        {
            let prune_dir = cache.clone();
            let _ = std::thread::Builder::new().name("cache-prune".into()).spawn(move || {
                fetch::prune_cache(&prune_dir, fetch::CACHE_MAX_BYTES);
            });
        }
        let mut r = r;
        r.headless = args.headless;
        // Scripted pictures show the aircraft from the first frame they take.
        r.wait_objs = !args.shots.is_empty() || args.record.is_some();
        // Cached scans load offline too; missing ones keep the procedural layer.
        r.load_ground_photos(fetch::Fetcher::new(cache.clone(), args.offline).with_legacy(legacy_cache.clone()));
        let google_key = args.google_key.clone().or_else(|| std::env::var("FABLE_GOOGLE_KEY").ok().filter(|s| !s.is_empty()));
        let google = Arc::new(gmaps::Google::load(google_key));
        if let Some(on) = args.google {
            google.set_enabled(on);
        }
        if let Some(on) = args.photoreal {
            google.set_photoreal(on);
        }
        if let Some(d) = args.photo_detail {
            google.set_detail(d);
        }
        let src = Arc::new(sources::Sources::with_google(fetch::Fetcher::new(cache, args.offline).with_legacy(legacy_cache), args.imagery.clone(), google));
        let (mut lat, mut lon, mut status) = (args.lat, args.lon, String::new());
        if let Some(p) = &args.place {
            match geocode(&src.fetch, p) {
                Some((la, lo, name)) => {
                    (lat, lon) = (la, lo);
                    status = name;
                }
                None => status = t!("game.could_not_find", p),
            }
        }
        // Flat ground is a test/benchmark world: no network elevation lookup.
        let foot_h = if args.flat { 0.0 } else { ground_elev(&src, lat, lon) };
        let alt = args.alt.unwrap_or_else(|| foot_h + args.agl.unwrap_or(450.0));
        let spec = args.aircraft.as_deref().and_then(aircraft::by_key).unwrap_or(aircraft::BUILTIN[0]);
        let mut plane = Plane::spawn(spec, lat.to_radians(), lon.to_radians(), alt, args.heading.to_radians(), args.speed.map(|kt| kt / 1.94384).unwrap_or(spec.cruise));
        if args.ship {
            plane.rocket_return();
        }
        // (Aircraft-picker stills show it as if parked: gear down, engines
        // stopped, so its propeller blades are drawn rather than their blur.)
        if still_mode() {
            plane.gear_down = true;
            plane.gear = 1.0;
            plane.cold_and_dark();
        }
        if let Some(spec) = &args.damage {
            plane.dmg.apply_spec(spec);
        }
        let mut world = world::World::new(sources::Loader::new(src.clone(), 14), args.max_zoom);
        if args.flat {
            world.flat = Some(0.0);
        }
        let mut r = r;
        let livery = args.livery.filter(|&n| n < aircraft::liveries(spec).len()).unwrap_or(aircraft::default_livery(spec));
        let lv = aircraft::liveries(spec).get(livery);
        r.set_paint(lv.and_then(|l| l.paint).or(spec.paint.as_ref()));
        r.set_livery(aircraft::livery_uniform(spec, lv));
        let Loaded { spec: _, model, piece_mesh, group_mesh, piece_cut, piece_inner, group_pivots, plane_box, lamps } = Loaded::build(spec, &mut r);
        let tm = trees::build_meshes();
        r.set_tree_meshes(&tm.meshes);
        world.tree_dims = tm.dims;
        let mut solids = cars::build_models();
        solids.push(cars::cube());
        solids.extend((0..3).map(|k| cars::rock(k * 17 + 3)));
        solids.extend(destruct::slab_meshes());
        solids.extend(destruct::rebar_meshes());
        debug_assert_eq!(solids.len() as u32, airmodels::BASE);
        solids.extend(airmodels::build());
        debug_assert_eq!(solids.len() as u32, birds::BASE);
        solids.extend(birds::models().meshes.iter().cloned());
        debug_assert_eq!(solids.len() as u32, birds::BASE + 30);
        solids.extend(avatar::meshes().iter().cloned());
        debug_assert_eq!(solids.len() as u32, avatar::BASE + avatar::PARTS as u32);
        solids.extend(pedestrians::far_meshes());
        debug_assert_eq!(solids.len() as u32, pedestrians::MESH_BASE + pedestrians::FAR_MESHES as u32);
        // The player cars: each model's body then its wheel, for their own
        // moving wheels and damage deformation.
        let player_models = cars::player_models();
        let car_geom: Vec<cars::CarGeom> = player_models.iter().map(|m| m.geom()).collect();
        for m in player_models {
            solids.push(m.body);
            solids.push(m.wheel);
        }
        debug_assert_eq!(solids.len() as u32, cars::FAR_BASE);
        solids.extend(cars::build_far_models());
        debug_assert_eq!(solids.len() as u32, bailout::MESH_BASE);
        solids.extend(bailout::meshes().iter().cloned());
        debug_assert_eq!(solids.len() as u32, arms::MESH_BASE);
        solids.extend(arms::meshes().iter().cloned());
        r.set_inst_meshes(&solids);
        r.set_scenery(scenery::packs());
        let mut menu = menu::Menu::new(lat, lon, args.hour);
        menu.fuel = args.fuel.unwrap_or(menu.fuel);
        menu.cold = args.cold;
        menu.aircraft = aircraft::index_of(spec);
        menu.liveries.insert(spec.name, livery);
        if let Some((la, lo, al)) = args.menu_view {
            menu.look_at(la, lo, al);
            menu.alt = al;
        }
        // The screen to open on: the main menu unless asked otherwise.
        if args.menu_view.is_some() || args.airport.is_some() {
            menu.screen = menu::Screen::Fly;
        }
        if args.settings.is_some() {
            menu.screen = menu::Screen::Settings;
        }
        if let Some((tab, sel)) = &args.hangar {
            menu.screen = menu::Screen::Aircraft;
            menu.air_tab = *tab;
            menu.air_view = menu.aircraft;
            menu.hangar_sel = sel.clone();
            if *tab == hangar_ui::Tab::Download {
                hangar::open();
            }
        }
        if let Some(sc) = args.menu_screen {
            menu.screen = sc;
            menu.air_view = menu.aircraft;
        }
        // The sun on the globe is the real one: open on the day side (unless
        // a view, a start position or a start time was given).
        let time_given = std::env::args().any(|a| matches!(a.as_str(), "--time" | "--day" | "--time-rate"));
        if args.menu_view.is_none() && !args.pos_set && !time_given {
            menu.lon = menu::day_side_lon(weather::real_clock().0);
            menu.lat = 25.0;
        }
        let mut wx = weather::Weather::new(args.clouds);
        match args.weather_preset.as_deref() {
            Some(p) if p.eq_ignore_ascii_case("storm") || p.eq_ignore_ascii_case("storms") || p.eq_ignore_ascii_case("thunderstorm") => wx.storm_field(plane.pos, args.heading),
            Some(p) => {
                if !wx.preset(p) {
                    eprintln!("unknown weather preset {p}");
                }
            }
            None => {}
        }
        if let Some(s) = args.storms {
            wx.storms = s.clamp(0.0, 1.0);
        }
        if let Some(s) = args.alto {
            wx.alto = s.clamp(0.0, 1.0);
        }
        wx.rain = args.rain.unwrap_or(0.0).clamp(0.0, 1.0);
        wx.rain_set = args.rain.map(|r| r.clamp(0.0, 1.0));
        wx.deck_place = args.rain_at;
        // The rain deck closes in from the start; the windows start as wet as
        // the rain where the aircraft is (none above the deck).
        wx.step_deck(0.0, plane.pos, None);
        wx.rain = wx.deck_rain(plane.pos) as f32;
        let mut lightning = storm::Lightning::new();
        lightning.forced = args.strikes.clone();
        // (As wet as the rain's share: snow does not run down the glass.)
        let start_snow = {
            let (pla, _, palt) = geo::pos_to_lla(plane.pos);
            let day = args.day.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) / 86400.0 % 365.25);
            snow::snow_share(palt, snow::freezing_guess(args.snow.unwrap_or(prefs.snow), pla.to_degrees(), day)) as f32
        };
        let mut glass = rain::Glass::new(wx.rain * (1.0 - start_snow));
        if let Some(w) = args.wet {
            glass.wet = w.clamp(0.0, 1.0);
        }
        for &(d, b, r, kind) in &args.storm_at {
            wx.place_storm(plane.pos, d, b, r.clamp(1.5, 24.0), kind);
        }
        if let Some(r) = args.time_rate {
            wx.time_rate = r.clamp(0.0, 3600.0);
        }
        if let Some((kt, from)) = args.wind {
            (wx.wind, wx.wind_from) = (kt / 1.94384, from);
        } else if let Some(&(_, b, _)) = args.squall_at.first() {
            // A squall line comes on broadside with the wind: from where it was put.
            (wx.wind, wx.wind_from) = (wx.wind.max(8.0), b.rem_euclid(360.0));
        }
        for &(d, b, l) in &args.squall_at {
            wx.place_squall(plane.pos, d, b, l.clamp(10.0, 400.0));
        }
        if let Some(h) = args.haze {
            wx.haze = h.clamp(0.2, 40.0);
        }
        // Real weather, unless the command line sets the weather itself.
        let scripted = std::env::args().any(|a| matches!(a.as_str(), "--clouds" | "--rain" | "--storms" | "--alto" | "--wind" | "--haze" | "--squall-at"));
        wx.live = (prefs.live_weather && !scripted) || args.live_weather;
        let set_time = std::env::args().any(|a| matches!(a.as_str(), "--time" | "--day" | "--time-rate"));
        wx.real_time = prefs.real_time && !set_time;
        // The spawn speed is through the air: start out moving with the wind,
        // or a headwind starts it off fast (and climbing it away).
        plane.wind = wx.steady(plane.pos, 300.0);
        plane.vel += plane.wind;
        let egui_ctx = egui::Context::default();
        load_fonts(&egui_ctx);
        menu::apply_theme(&egui_ctx);
        let egui_state = egui_winit::State::new(egui_ctx.clone(), egui::ViewportId::ROOT, &window, Some(window.scale_factor() as f32), None, Some(4096));
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let doy = (secs / 86400.0) % 365.25;
        let cam_pos = plane.pos - plane.forward() * spec.cam_dist;
        let weapons = weapons::Weapons::new(spec, &model.pieces);
        // What the anti-aliasing takes to be flying along with the camera:
        // everything within the aircraft's bounds, and a little around them
        // for the gear, flaps and control surfaces as they move.
        let (cy, cp, cd) = args.cam.unwrap_or((0.0, 0.2, spec.cam_dist));
        let cockpit_controls = aircraft::cockpit_controls(spec, &model.pieces);
        let pit_blocks = cockpit::blockers(&model.pieces);
        // What to start in: an explicit --start wins; otherwise a scripted
        // flight run starts in the air, and everything else on foot.
        let flightish = args.aircraft.is_some()
            || args.airport.is_some()
            || args.alt.is_some()
            || args.agl.is_some()
            || args.speed.is_some()
            || args.runway.is_some()
            || args.approach
            || args.cold
            || args.ship
            || args.bailout.is_some()
            || args.damage.is_some()
            || args.bench.is_some()
            || args.record.is_some()
            || !args.shots.is_empty()
            || args.flight_menu.is_some()
            || args.pause_menu.is_some();
        let want = args.start.unwrap_or(if flightish { StartMode::Plane } else { StartMode::Foot });
        let menu_start = args.menu.unwrap_or(args.start.is_none());
        let mode = if menu_start { Mode::Menu } else { want.mode() };
        // A ground start looks where the heading points, level, not where a
        // chase camera would be behind an aircraft.
        let (cam_yaw0, cam_pitch0) = if mode.ground() { (args.heading.to_radians().rem_euclid(std::f64::consts::TAU), 0.0) } else { (cy.to_radians(), cp) };
        let character = {
            let p = geo::lla_to_pos(lat.to_radians(), lon.to_radians(), foot_h);
            // The body starts on dry, solid, loaded ground even when the run
            // begins in the air: it is where a bailout respawns from.
            let p = character::safe_point(&world, p).unwrap_or(p);
            character::Character::spawn(p, args.heading.to_radians())
        };
        // A car start puts a sedan at the same safe point.
        let start_vehicle = (mode == Mode::Drive).then(|| vehicle::Vehicle::spawn(0, [0.58, 0.06, 0.04], character.pos, character.yaw));
        // A resume snapshot is offered on the main menu; --no-save never reads
        // or writes one.
        let save_enabled = !args.no_save;
        let save = if save_enabled {
            match save::SaveState::load() {
                Ok(s) => Some(s),
                Err(save::LoadError::Missing) => None,
                Err(e) => {
                    log::warn!("ignoring resume save: {}", e.message());
                    None
                }
            }
        } else {
            None
        };
        if status.is_empty() && !paths::migration().copied.is_empty() {
            status = t!("game.migrated_settings").into();
        }
        let mut g = Self {
            gkey: src.google.key(), gkey_show: false, gm_logo: None, stills: std::collections::HashMap::new(), window, r, world, src, spec, model, piece_mesh, group_mesh, piece_cut, piece_inner, group_pivots, hangar: Vec::new(), building: Vec::new(), crashed: false, crash: None, crash_real: 0.0, egui_ctx, egui_state, keys: HashSet::new(), drag: false, lean_drag: None, last_cursor: None,
            minimap: minimap::Minimap::new(&prefs),
            cam_yaw: cam_yaw0, cam_pitch: cam_pitch0, look_idle: 10.0, cam_dist: cd, cam_mode: args.start_view.unwrap_or(prefs.cam_mode), view_before_tail: 0, cam_pos, cam_dir: -plane.forward(), cam_look: plane.pos, orbit: 0.0, cam_rise: 0.0, cam_clear_t: 0.0, cam_ang: None, cam_hold: 0.0,
            utc: (args.hour - lon / 15.0).rem_euclid(24.0), doy: args.day.unwrap_or(doy), wx, time: 0.0, real: 0.0, last: Instant::now(), acc: 0.0, wave_off: DVec2::ZERO, shore: shore::Shore::default(), ocean_off: DVec2::ZERO, prev_cam: cam_pos, prev_vp: [[0.0; 4]; 4], gfx, gfx_applied: None, gfx_eff: gfx, dynq: dynamic::Dynamic::default(), storms_seen: false, dyn_cli: args.dynamic.is_some(), prev_plane: Mat4::IDENTITY, plane_box, lamps,
            frame: 0, fps: 60.0, fps_log: (args.fps_log, Instant::now(), 0, 0.0), paused: false, show_help: false, show_hud: !args.no_hud && prefs.show_hud, hud_cockpit: prefs.hud_cockpit, path_marker: prefs.path_marker, arcade: args.arcade || prefs.arcade, goto_open: false, goto_text: String::new(), goto_rx: None,
            status, status_until: 8.0, shots: args.shots.clone(), crash_at: args.crash_at, boost_at: args.boost_at, stage_at: args.stage_at, engines: args.engines, hold: args.hold, gilrs: open_gamepads(), pad: Controls::default(), pad_id: None, pad_fixed: Vec::new(), pad_events: Vec::new(), pad_move: None, pad_skip: None, pad_rep: None, pad_home: false, pad_y: false, pad_y_combo: false, pad_held: Vec::new(), pad_note: (String::new(), 0.0), pad_aim: false, pad_live: None, ap: autopilot::Autopilot::default(), ap_off_t: -100.0, ap_script: args.ap_script.clone(), cam_home: (cam_yaw0, cam_pitch0), rng: crash::Rng(secs.to_bits() | 1),
            audio: if args.record.is_some() { Some(audio::Audio::offline()) } else if args.mute { None } else { audio::Audio::new() },
            record: args.record.clone(), rec_audio: Vec::new(), rec_n: 0, rec_t0: Instant::now(), sound_on: prefs.sound_on, volume: prefs.volume, snow: args.snow.unwrap_or(prefs.snow), info_open: args.weather_panel, radial: Default::default(), info_page: if args.weather_panel { menu::Page::Weather } else { menu::Page::Flight }, pause_open: false, pause_page: menu::Page::Game, pause_at: args.pause_menu, radial_at: args.flight_menu, settings_sec: args.settings.unwrap_or(settings_ui::Section::General), look_sens: prefs.look_sens, invert_look_cockpit: prefs.invert_look_cockpit, invert_look_outside_x: prefs.invert_look_outside_x, invert_look_outside_y: prefs.invert_look_outside_y, head: cockpit::Head::new(cam_yaw0, cam_pitch0), cockpit_fov: args.fov.unwrap_or(prefs.cockpit_fov).clamp(30.0, 90.0), head_live: false, warn: audio::Warn::default(), warn_t: [-10.0; 4],
            g_slow: 1.0, last_bump: 0.0, was_ground: false, prev_vs: 0.0, prev_gear: plane.gear, prev_flaps: plane.flaps, last_skid: 0.0, quit: false,
            mode,
            plane_visible: mode == Mode::Fly,
            plane_unmanned: false,
            plane_wrecked: false,
            unmanned_t: 0.0,
            unmanned_dir: 1.0,
            bailout_at: args.bailout,
            bailout_done: false,
            bailout_finished: false,
            car_bailout_at: args.car_bailout,
            quick_car_at: args.quick_car,
            quick_car_step: 0,
            car_bailout_done: false,
            car_bailout_finished: false,
            car_bailout_restore_view: false,
            vehicle: start_vehicle,
            last_car: None,
            carjack: args.carjack,
            carjack_step: 0,
            car_geom,
            car_lights: None,
            start_on_foot: false,
            bind_ctx: bind::Context::Flight,
            start_mode: want,
            ground_first_person: prefs.ground_first_person,
            avatar_style: prefs.avatar_style,
            pad_ground_sprint: false,
            pad_jump: false,
            pad_car_throttle: false,
            pad_car_brake: false,
            pad_car_handbrake: false,
            autosave: prefs.autosave,
            save_enabled,
            save,
            save_t: 0.0,
            character,
            menu, menu_go: args.menu_go, heading: args.heading.to_radians(), destr: destruct::Destruction::new(secs.to_bits()),
            sheds: damage::Sheds::default(), fx_anchor: plane.pos, fx_shift: DVec3::ZERO, smoke_acc: 0.0, flash: Vec::new(), airport_note: (String::new(), -100.0), weapon_flash: None, damage_spec: args.damage.clone(), wreck_dirty: false, wreck_t: 0.0, wreck_seen: 0.0,
            start_rx: None, loading: None, name_rx: None, last_click: -10.0, n_cars: 0, law: chase::Law::new(args.police), arms: firefight::Arms::new(args.firefight), n_scenery: 0, skyglow: Default::default(), snowmap: Default::default(), snowtrack: Default::default(), birds: birds::Birds::with_flocks(args.flocks.clone()), birds_level: args.birds, contrails: contrails::Contrails::new(), contrail_draw: contrails::DrawData::default(), bird_insts: 0, bird_shape: ("", birds::Shape::default()), gauges: gauges::Gauges::new(&plane, secs.to_bits()), glass, lightning, rain_field: storm::RainField::default(), cam_rain: 0.0, cam_hail: 0.0, snow_field: storm::RainField::default(), cam_snow: start_snow, cam_blow: 0.0, fresh: snow::Fresh::default(), fresh_line: 0.0, storm_adapt: 0.0, city_adapt: 0.0, city_probe: None, plane, weapons,
            airport_rx: None, hold_spot: None, bench: args.bench.map(Bench::new),
            prefs_lang: args.lang.or(prefs.lang),
            prefs_t: 0.0,
            mp_on: mp::ENABLED && ((prefs.multiplayer && !mp_kept_off(args)) || args.mp.is_some()),
            mp_held: mp::ENABLED && prefs.multiplayer && mp_kept_off(args) && args.mp.is_none(),
            mp_server: args.mp.as_ref().map_or(prefs.mp_server.clone(), |m| m.0.clone()),
            mp_name: args.mp.as_ref().and_then(|m| m.1.clone()).unwrap_or(prefs.mp_name.clone()),
            mp: None,
            mp_players: Vec::new(),
            mp_world: Vec::new(),
            mp_world_total: 0,
            mp_world_known: false,
            mp_dir: None,
            mp_custom: false,
            mp_list: args.mp_list.iter().cloned().chain(mp::DIRECTORY_URLS.iter().map(|u| u.to_string())).collect(),
            mp_puppets: std::collections::HashMap::new(),
            ramp: Vec::new(),
            ramp_filled: HashSet::new(),
            mp_mirror: args.mp_mirror,
            live_view: None,
            cursor: args.cursor,
            mouse_captured: false,
            script_cursor: args.cursor,
            script_clicks: args.clicks.clone(),
            hot_press: None,
            wheel_hold: Vec::new(),
            wheel_acc: cockpit::WheelSteps::default(),
            hot_keys: HashSet::new(),
            cockpit_controls,
            pit_blocks,
            livewx: livewx::LiveWx::new(),
            gclouds: globeclouds::GlobeClouds::default(),
            menu_time_set: set_time,
            menu_time_seen: (f64::NAN, f64::NAN),
            binds_stamp: String::new(),
            binds: bind::Bindings::load(),
            fail_random: false,
            fail_mean: 30.0,
            fail_next: None,
            radios: nav::Radios::default(),
            prefs: prefs.clone(),
            last_start: prefs.last.clone(),
            pending_airport: args.airport.as_deref().and_then(|c| {
                let i = airports::Db::get().find(c);
                if i.is_none() {
                    eprintln!("unknown airport {c}");
                }
                i.map(|i| (i, args.runway.clone(), args.approach))
            }),
            mcp_calls: None,
            mcp_shots: Vec::new(),
            mcp_shot_n: 0,
            mcp_throttle: None,
            throttle_axis: None,
        };
        if args.mcp {
            match mcp::rpc::serve(args.mcp_port) {
                Ok(rx) => g.mcp_calls = Some(rx),
                Err(e) => log::warn!("AI copilot service on 127.0.0.1:{}: {e}", args.mcp_port),
            }
        }
        if let Some(plan) = args.minimap_plan { g.minimap.plan = plan; }
        if let Some(up) = args.minimap_heading_up { g.minimap.heading_up = up; }
        if args.full_map { g.minimap.toggle_full(); }
        // With --menu, an --airport is chosen on the globe rather than flown from.
        if args.menu == Some(true) {
            if let Some((i, rw, appr)) = g.pending_airport.take() {
                g.choose_airport(i);
                g.menu.runway = rw;
                g.menu.start = if appr { menu::Start::Approach } else { menu::Start::Runway };
            }
        }
        // otherwise open the globe on the last start.
        if g.menu.pick.is_none() && !args.pos_set && args.menu_view.is_none() && args.aircraft.is_none() {
            g.restore_last_start();
        }
        progress::step("world");
        Ok(g)
    }

    /// the hud shows when on, but in the cockpit only when turned on there.
    fn hud_on(&self) -> bool {
        self.show_hud && (self.cam_mode != 1 || self.hud_cockpit || self.mode.ground() || self.mode == Mode::Fall)
    }

    /// The input context the player is in. Freefall and canopy steering use
    /// the on-foot controls: move, turn, and Space for the parachute.
    fn active_context(&self) -> bind::Context {
        match self.mode {
            Mode::Walk | Mode::Fall => bind::Context::Foot,
            Mode::Drive => bind::Context::Car,
            Mode::Menu | Mode::Fly => bind::Context::Flight,
        }
    }

    /// What the world streams around, the weather is fetched for, the minimap
    /// follows and the save writes: the character, the car, or the aircraft.
    fn focus_pos(&self) -> DVec3 {
        focus_for(self.mode, self.character.pos, self.vehicle.as_ref().map(|v| v.pos), self.plane.pos)
    }

    /// The focus's facing as a bearing (radians from north, clockwise).
    fn focus_yaw(&self) -> f64 {
        match self.mode {
            Mode::Fly => {
                let (e, n, _) = geo::enu(self.plane.pos);
                let f = self.plane.forward();
                f.dot(e).atan2(f.dot(n))
            }
            Mode::Drive => self.vehicle.as_ref().map_or(self.character.yaw, |v| v.yaw),
            Mode::Walk | Mode::Fall | Mode::Menu => self.character.yaw,
        }
    }

    /// Whether the aircraft is advanced and drawn this frame.
    fn plane_drawn(&self) -> bool {
        plane_drawn(self.mode, self.plane_visible)
    }

    /// Where the player is, for traffic that brakes for them: on foot or in a
    /// car, but not in the menu, in flight or in a crash.
    fn traffic_presence(&self, in_menu: bool) -> Option<world::PlayerPresence> {
        if in_menu || self.crashed {
            return None;
        }
        match self.mode {
            Mode::Walk => Some(world::PlayerPresence { pos: self.character.pos, driving: false }),
            Mode::Drive => self.vehicle.as_ref().map(|v| world::PlayerPresence { pos: v.pos, driving: true }),
            Mode::Fall => None,
            Mode::Fly | Mode::Menu => None,
        }
    }

    /// The player as the crowd sees them: the walking body, or the car's box
    /// and velocity when driving. Traffic and pedestrians share the world.
    fn crowd_player(&self) -> Option<world::CrowdPlayer> {
        match self.mode {
            Mode::Walk => Some(world::CrowdPlayer { pos: self.character.pos, vel: self.character.vel, half: [character::RADIUS as f64, character::RADIUS as f64], dir: self.character.forward(), on_foot: true }),
            Mode::Drive => self.vehicle.as_ref().map(|v| {
                let f = v.forward();
                world::CrowdPlayer { pos: v.pos, vel: f * v.speed(), half: v.half(), dir: f, on_foot: false }
            }),
            _ => None,
        }
    }

    /// Step the crowd of the streets around the focus and turn what they did
    /// into audio, HUD messages, vehicle damage and the wanted/police hook.
    fn update_crowds(&mut self, dt: f64, focus: DVec3) {
        let (_, lon, _) = geo::pos_to_lla(focus);
        let hour = (self.utc + lon.to_degrees() / 15.0).rem_euclid(24.0) as f32;
        let events = self.world.update_crowds(dt as f32, focus, hour, self.crowd_player());
        self.handle_crowd_events(&events);
    }

    /// Crashes between traffic cars and horns, from where they happen.
    fn traffic_sounds(&mut self, sounds: &[world::TrafficSound]) {
        let Some(a) = &self.audio else { return };
        let right = self.audio_right(self.cam_pos);
        for s in sounds.iter().take(4) {
            match *s {
                world::TrafficSound::Crash { pos, speed } => {
                    let (gain, _) = audio::emitter_gain_pan(self.cam_pos, right, pos);
                    let strength = (speed / 9.0).clamp(0.3, 1.5) * gain;
                    if strength > 0.03 {
                        a.event(audio::Event::Crash(strength));
                    }
                }
                world::TrafficSound::Horn { pos } => {
                    let (gain, _) = audio::emitter_gain_pan(self.cam_pos, right, pos);
                    if gain > 0.05 {
                        a.event(audio::Event::Horn(gain.min(1.0)));
                    }
                }
            }
        }
    }

    fn handle_crowd_events(&mut self, events: &[world::CrowdEvent]) {
        use world::CrowdEventKind;
        let right = self.audio_right(self.cam_pos);
        let mut sounded = 0u8;
        for e in events {
            match e.kind {
                CrowdEventKind::Footstep => {
                    if sounded < 10 {
                        sounded += 1;
                        if let Some(a) = &self.audio {
                            let (gain, pan) = audio::emitter_gain_pan(self.cam_pos, right, e.pos);
                            a.event(audio::Event::Footstep { surface: surface::Surface::Concrete, gain, pan });
                        }
                    }
                }
                CrowdEventKind::Voice(kind) => {
                    if sounded < 10 {
                        sounded += 1;
                        if let Some(a) = &self.audio {
                            let (gain, pan) = audio::emitter_gain_pan(self.cam_pos, right, e.pos);
                            let kind = match kind {
                                pedestrians::Voice::Chatter => audio::VoiceKind::Chatter,
                                pedestrians::Voice::Scream => audio::VoiceKind::Scream,
                                pedestrians::Voice::Call => audio::VoiceKind::Call,
                            };
                            a.event(audio::Event::Voice { kind, gain, pan });
                        }
                    }
                }
                CrowdEventKind::Impact { by_player, damage, .. } => {
                    if by_player {
                        self.crime(wanted::Crime::Assault, e.pos);
                        if self.mode == Mode::Drive {
                            let side = self.vehicle.as_ref().map_or(0.0, |v| v.yaw.sin() as f32);
                            if let Some(v) = self.vehicle.as_mut() {
                                v.damage.hurt((damage * 0.012).clamp(0.4, 5.0), side);
                            }
                        }
                        self.status = t!("ground.crowd_hit").into();
                        self.status_until = self.real + 1.5;
                    }
                }
                CrowdEventKind::Died { by_player, cause, .. } => {
                    if by_player {
                        self.crime(wanted::Crime::Murder, e.pos);
                        self.status = t!("ground.crowd_witnessed").into();
                        self.status_until = self.real + 3.0;
                        self.flash.push((t!("ground.crowd_witnessed").to_string(), self.real));
                        if self.mode == Mode::Drive {
                            if let Some(v) = self.vehicle.as_mut() {
                                v.damage.hurt(2.0, 0.0);
                            }
                        }
                    }
                    let _ = cause;
                    if let Some(a) = &self.audio {
                        let (gain, pan) = audio::emitter_gain_pan(self.cam_pos, right, e.pos);
                        a.event(audio::Event::Voice { kind: audio::VoiceKind::Scream, gain, pan });
                    }
                }
                CrowdEventKind::Witness { by_player: true, .. } => {
                    self.crime(wanted::Crime::Witness, e.pos);
                }
                CrowdEventKind::Witness { by_player: false, .. } => {}
            }
        }
    }

    /// puts the last flight's start and aircraft back on the globe.
    fn restore_last_start(&mut self) {
        let Some(l) = self.last_start.clone() else { return };
        if let Some(spec) = aircraft::by_key(&l.aircraft) {
            self.menu.aircraft = aircraft::index_of(spec);
            self.menu.air_view = self.menu.aircraft;
        }
        match l.airport.as_deref().and_then(|c| airports::Db::get().find(c)) {
            Some(i) => {
                self.choose_airport(i);
                self.menu.runway = l.runway.clone();
            }
            None => {
                self.menu.pick = Some((l.lat, l.lon));
                self.menu.pick_name = l.name.clone();
                self.menu.airport = None;
            }
        }
        self.menu.start = match l.start.as_str() {
            "approach" => menu::Start::Approach,
            "overhead" => menu::Start::Overhead,
            _ => menu::Start::Runway,
        };
        self.menu.look_at(l.lat, l.lon, 30_000.0);
    }

    /// the place for the spawn again button.
    pub(crate) fn last_start_label(&self) -> Option<String> {
        let l = self.last_start.as_ref()?;
        let place = match (&l.airport, &l.runway, l.start.as_str()) {
            (Some(a), Some(r), "runway") => format!("{a} {r}"),
            (Some(a), _, "approach") => t!("game.approach", a),
            (Some(a), _, _) => a.clone(),
            (None, _, _) if !l.name.is_empty() => l.name.chars().take(32).collect(),
            _ => menu::latlon(l.lat, l.lon),
        };
        Some(place)
    }

    /// Fly another aircraft from the next spawn on: its model is built (once
    /// a session) and swapped in.
    /// The next view: outside, the cockpit, and the other cockpit of a type that has two.
    fn next_view(&mut self) {
        self.cancel_cockpit_input();
        self.head.center_seat();
        if self.cam_mode == 1 && !self.head.rear && self.spec.eye2.is_some() {
            self.head.rear = true;
        } else {
            self.head.rear = false;
            self.cam_mode = if self.cam_mode == 1 { 0 } else { 1 };
        }
    }

    /// On foot, C (and V) switches between the shoulder camera and the eyes.
    /// In a car, between the chase camera and the bonnet.
    fn toggle_ground_view(&mut self) {
        self.ground_first_person = !self.ground_first_person;
        let key = if self.mode == Mode::Drive {
            if self.ground_first_person { "ground.hood_view" } else { "ground.chase_view" }
        } else if self.ground_first_person {
            "ground.first_person"
        } else {
            "ground.third_person"
        };
        self.status = i18n::tr(key).into();
        self.status_until = self.real + 2.0;
    }

    /// Interact with what is close: get into or out of a car, or an aircraft
    /// at an airport.
    fn interact(&mut self) {
        match self.mode {
            Mode::Drive => self.leave_car(),
            Mode::Fly if self.plane.on_ground => self.exit_aircraft(),
            Mode::Fly => self.bail_out(),
            Mode::Fall => {}
            Mode::Walk => {
                // Rolling out of a moving car is not the moment to grab a
                // door handle.
                if self.character.car_bailout.is_some() {
                    return;
                }
                // Nor is treading water: swim ashore first.
                if self.character.swimming {
                    self.status = t!("ground.swimming").into();
                    self.status_until = self.real + 2.0;
                    return;
                }
                // The car left behind first, then a police car, then a moving
                // car being flagged down, then a parked one at the kerb, then
                // an aircraft.
                if let Some(v) = self.last_car.as_ref().filter(|v| (v.pos - self.character.pos).length() < 4.0) {
                    let v = v.clone();
                    return self.enter_car(v);
                }
                if self.steal_police_car() {
                    return;
                }
                if let Some(car) = self.world.take_traffic_car(self.character.pos, TALK_RADIUS) {
                    let model = car.model.min(cars::N_MODELS as u8 - 1);
                    let mut v = vehicle::Vehicle::spawn(model, car.colour, car.pos, car.yaw);
                    // The car keeps the speed it was doing: a rolling start.
                    v.vel = car.velocity;
                    return self.enter_car(v);
                }
                if let Some(car) = self.world.take_parked_car(self.character.pos, TALK_RADIUS) {
                    let model = car.model.min(cars::N_MODELS as u8 - 1);
                    return self.enter_car(vehicle::Vehicle::spawn(model, car.colour, car.pos, car.yaw));
                }
                if self.enter_aircraft() {
                    return;
                }
                if !self.traffic_in_reach(TALK_RADIUS) {
                    self.status = t!("ground.nothing_to_interact_with").into();
                } else {
                    // Seen, but its tile is still loading: refuse rather than lose it.
                    self.status = t!("ground.car_not_ready").into();
                }
                self.status_until = self.real + 2.0;
            }
            _ => {}
        }
    }

    /// Whether a moving car is close enough to flag down.
    fn traffic_in_reach(&self, radius: f64) -> bool {
        self.world.nearest_traffic_car(self.character.pos, radius).is_some()
    }

    /// Whether the driven car's headlights are on: as switched, or else from
    /// dusk to dawn (when `inst.wgsl` lights the traffic's lamps).
    fn car_lights_on(&self) -> bool {
        let at = self.vehicle.as_ref().map_or(self.character.pos, |v| v.pos);
        self.car_lights.unwrap_or_else(|| geo::enu(at).2.dot(self.sun_dir()) < 0.04)
    }

    /// Switch the driven car's headlights, and say so on the HUD.
    fn toggle_car_lights(&mut self) {
        let on = !self.car_lights_on();
        self.car_lights = Some(on);
        self.status = if on { t!("ground.lights_on") } else { t!("ground.lights_off") }.into();
        self.status_until = self.real + 1.5;
    }

    /// Sound the car's horn, and say so on the HUD. In a police car the
    /// horn switches the siren instead.
    fn honk(&mut self) {
        if self.toggle_siren() {
            return;
        }
        self.status = t!("ground.horn").into();
        self.status_until = self.real + 1.0;
        if let Some(a) = &self.audio {
            a.event(audio::Event::Horn(1.0));
        }
    }

    /// `--carjack`: the scripted take-and-exit the headless smoke run drives.
    /// The car is put beside the player once the streamed ground has settled,
    /// so the run does not depend on the height the world happens to have under
    /// the start point.
    fn step_carjack_script(&mut self) {
        if !self.carjack {
            return;
        }
        match self.carjack_step {
            0 if self.real > 0.4 && self.mode == Mode::Walk => {
                self.carjack_step = 1;
                let pos = self.character.pos;
                let yaw = self.focus_yaw();
                self.world.spawn_test_traffic(pos, yaw, 2.5);
                self.interact();
                self.world.clear_test_traffic();
                if self.mode == Mode::Drive {
                    println!("carjack: took a traffic car");
                } else {
                    println!("carjack: nothing in reach");
                }
            }
            1 if self.real > 1.4 && self.mode == Mode::Drive => {
                self.carjack_step = 2;
                self.interact();
                if self.mode == Mode::Walk {
                    println!("carjack: left the traffic car");
                } else {
                    println!("carjack: still driving");
                }
            }
            _ => {}
        }
    }

    /// Get into `v`, which becomes the active car.
    fn enter_car(&mut self, mut v: vehicle::Vehicle) {
        // (whoever drove it before: a police car handles plainly until then)
        v.arcade = true;
        self.cam_yaw = v.yaw;
        self.cam_pitch = 0.0;
        self.cam_pos = v.pos;
        self.character.pos = v.pos;
        self.character.yaw = v.yaw;
        self.character.vel = DVec3::ZERO;
        self.character.grounded = true;
        self.character.air = 0.0;
        self.character.fall = None;
        self.character.car_bailout = None;
        self.character.swimming = false;
        self.mode = Mode::Drive;
        self.vehicle = Some(v);
        self.last_car = None;
        self.status = t!("ground.in_the_car").into();
        self.status_until = self.real + 2.0;
    }

    /// The quick switch between on foot and driving. In a car it gets out
    /// (as F does). On foot it takes the car left behind if it is still
    /// close by, or else puts a fresh car under the player, facing the way
    /// they face, and gets in.
    fn quick_car(&mut self) {
        match self.mode {
            Mode::Drive => self.leave_car(),
            Mode::Walk => {
                if self.character.car_bailout.is_some() || self.character.fall.is_some() {
                    return;
                }
                // Nor is treading water: swim ashore first.
                if self.character.swimming {
                    self.status = t!("ground.swimming").into();
                    self.status_until = self.real + 2.0;
                    return;
                }
                // (a car left in the water has gone, or is going, down)
                if let Some(v) = self.last_car.as_ref().filter(|v| !v.water && (v.pos - self.character.pos).length() < QUICK_CAR_REUSE) {
                    let v = v.clone();
                    return self.enter_car(v);
                }
                let at = character::safe_point(&self.world, self.character.pos).unwrap_or(self.character.pos);
                // A fresh car is a different one each time: a saloon, hatch,
                // SUV or coupé in a colour seen on real roads.
                let seed = (self.real * 1000.0) as u32 ^ self.frame as u32;
                let model = [0u8, 1, 2, 5][(crate::buildings::hash(seed, 1) * 4.0) as usize % 4];
                let colour = roads::paint(crate::buildings::hash(seed, 2));
                self.enter_car(vehicle::Vehicle::spawn(model, colour, at, self.character.yaw));
            }
            _ => {}
        }
    }

    /// Get out of the car: a step out when it is stopped or crawling, a
    /// bailout with a roll when it is moving, so it carries on driverless.
    fn leave_car(&mut self) {
        let moving = self.vehicle.as_ref().is_some_and(|v| v.vel.length() >= character::CAR_BAILOUT_SPEED);
        if moving {
            self.car_bailout();
        } else {
            self.exit_car();
        }
    }

    /// Leave a moving car: the body keeps the car's momentum, pushes off to
    /// the clear side and lands into the car-bailout roll; the car keeps
    /// rolling with nobody aboard.
    fn car_bailout(&mut self) {
        if self.mode != Mode::Drive {
            return;
        }
        let Some(mut v) = self.vehicle.take() else {
            self.mode = Mode::Walk;
            return;
        };
        if v.vel.length() < character::CAR_BAILOUT_SPEED {
            // A crawling stop: use the normal step out.
            self.vehicle = Some(v);
            self.exit_car();
            return;
        }
        let spot = vehicle::exit_spot(&v, &self.world);
        let up = v.up();
        let right = v.right();
        let side = if (spot - v.pos).dot(right) < 0.0 { -1.0 } else { 1.0 };
        let (east, north, _) = geo::enu(v.pos);
        // Face the way the body is carried, which is the car's travel (it may
        // be reversing); the roll somersaults forward from there.
        let horizontal = v.vel - up * v.vel.dot(up);
        let heading = if horizontal.length() > 0.1 { horizontal.dot(east).atan2(horizontal.dot(north)) } else { v.yaw };
        let vel = v.vel + right * (side * character::CAR_EXIT_SIDE) + up * character::CAR_EXIT_UP;
        let safe = character::safe_point(&self.world, spot).unwrap_or(spot);
        let car_speed = v.vel.length();
        // The car is nobody's now: it coasts, the steering returns to centre
        // and there is no brake or throttle.
        v.steer = 0.0;
        v.brake = 0.0;
        v.handbrake = false;
        v.load = 0.0;
        self.last_car = Some(v);
        self.character.pos = spot + up * 0.12;
        self.character.vel = vel;
        self.character.yaw = heading.rem_euclid(std::f64::consts::TAU);
        self.character.grounded = false;
        self.character.air = 1.0;
        self.character.last_safe = safe;
        self.character.fall = None;
        self.character.car_bailout = Some(character::CarBailout::new());
        self.character.spawn_grace = 0.0;
        self.mode = Mode::Walk;
        // The roll is the point: show it rather than the inside of a hood.
        self.car_bailout_restore_view = self.ground_first_person;
        self.ground_first_person = false;
        self.cam_yaw = self.character.yaw;
        self.cam_pitch = 0.0;
        self.cam_pos = self.character.eye();
        {
            let (e, n, _) = geo::enu(self.character.pos);
            self.cam_dir = e * self.cam_yaw.sin() + n * self.cam_yaw.cos();
        }
        self.status = t!("ground.car_bailout").into();
        self.status_until = self.real + 3.0;
        if let Some(a) = &self.audio {
            a.event(audio::Event::Scrape(0.7));
        }
        if self.car_bailout_at.is_some() {
            println!("car bailout: left the car at {:.0} km/h", car_speed * 3.6);
        } else if self.bailout_at.is_some() {
            println!("bailout: left the moving car at {:.0} km/h", car_speed * 3.6);
        }
    }

    /// Get out of the car, on the clear side of it, and leave it behind.
    fn exit_car(&mut self) {
        let Some(mut v) = self.vehicle.take() else {
            self.mode = Mode::Walk;
            return;
        };
        let spot = vehicle::exit_spot(&v, &self.world);
        v.stop();
        let yaw = v.yaw;
        self.last_car = Some(v);
        self.character.pos = spot;
        self.character.vel = DVec3::ZERO;
        self.character.grounded = false;
        self.character.yaw = yaw;
        self.character.last_safe = spot;
        self.mode = Mode::Walk;
        self.cam_yaw = yaw;
        self.cam_pitch = 0.0;
        self.cam_pos = self.character.eye();
        self.status = t!("ground.left_the_car").into();
        self.status_until = self.real + 2.0;
    }

    /// Get into the parked aircraft in reach, or back into the one left on the
    /// ground, and take the controls. Returns whether it happened.
    fn enter_aircraft(&mut self) -> bool {
        // The player's own aircraft, left with the engine off: walk up and in.
        if self.plane_visible && self.plane.on_ground && (self.plane.pos - self.character.pos).length() < AIRCRAFT_REACH {
            self.board_aircraft();
            return true;
        }
        // One of the game's own types parked on the ramp (ramp.rs).
        if let Some(i) = self.ramp_in_reach() {
            self.board_ramp(i);
            return true;
        }
        false
    }

    /// Put the player at the controls of a `spec` standing on the ground at
    /// (lat, lon radians, ground height h), facing `yaw` on a `pitch` slope.
    fn take_controls(&mut self, spec: &'static aircraft::Spec, lat: f64, lon: f64, h: f64, yaw: f64, pitch: f64) {
        self.set_aircraft(spec);
        self.respawn_ground(lat, lon, h, yaw, pitch);
        self.plane_visible = true;
        self.plane_unmanned = false;
        self.plane_wrecked = false;
        self.character.pos = self.plane.pos;
        self.character.vel = DVec3::ZERO;
        self.character.grounded = false;
        self.character.fall = None;
        self.character.wind = DVec3::ZERO;
        self.mode = Mode::Fly;
        self.cam_yaw = yaw;
        self.cam_pitch = 0.0;
        self.cam_pos = self.plane.pos - self.plane.forward() * self.spec.cam_dist;
        self.cam_dir = -self.plane.forward();
        self.status = t!("ground.in_the_aircraft", spec.name).into();
        self.status_until = self.real + 2.0;
    }

    /// Take the controls of the aircraft already on the ground beside the player.
    fn board_aircraft(&mut self) {
        let (e, n, _) = geo::enu(self.plane.pos);
        let f = self.plane.forward();
        let yaw = f.dot(e).atan2(f.dot(n));
        self.mode = Mode::Fly;
        self.plane_visible = true;
        self.plane_unmanned = false;
        self.plane_wrecked = false;
        self.unmanned_t = 0.0;
        self.character.fall = None;
        self.character.wind = DVec3::ZERO;
        self.cam_yaw = yaw;
        self.cam_pitch = 0.0;
        self.cam_pos = self.plane.pos - self.plane.forward() * self.spec.cam_dist;
        self.cam_dir = -self.plane.forward();
        self.plane.hold = false;
        self.plane.parking_brake = false;
        self.status = t!("ground.in_the_aircraft", self.spec.name).into();
        self.status_until = self.real + 2.0;
    }

    /// Get out of the aircraft: only on the ground, at walking pace. The
    /// aircraft stays where it is, so the player can walk back and get in again.
    fn exit_aircraft(&mut self) {
        // Ground speed: the planet-frame velocity (the wind is separate).
        let ground_speed = self.plane.vel.length();
        if !exit_aircraft_allowed(self.plane.on_ground, ground_speed) {
            self.status = t!("ground.cannot_exit_in_flight").into();
            self.status_until = self.real + 2.0;
            return;
        }
        let up = self.plane.pos.normalize();
        let spot = self.plane.pos + self.plane.right() * 4.0 + up * 1.0;
        let spot = character::safe_point(&self.world, spot).unwrap_or(spot);
        self.character.pos = spot;
        self.character.vel = DVec3::ZERO;
        self.character.grounded = false;
        self.character.last_safe = spot;
        self.character.yaw = self.focus_yaw();
        self.character.fall = None;
        self.character.wind = DVec3::ZERO;
        // Chocked where it stopped, for the walk back.
        self.plane.throttle = 0.0;
        self.plane.vel = DVec3::ZERO;
        self.plane.parking_brake = true;
        self.mode = Mode::Walk;
        self.cam_yaw = self.character.yaw;
        self.cam_pitch = 0.0;
        self.cam_pos = self.character.eye();
        self.status = t!("ground.left_the_aircraft").into();
        self.status_until = self.real + 2.0;
    }

    /// Leave the aircraft in flight: open the canopy or door, or pull the
    /// ejection seat, and hand the body to the freefall controller. The
    /// aircraft is left flying with nobody aboard.
    fn bail_out(&mut self) {
        if self.mode != Mode::Fly || self.crashed {
            return;
        }
        if self.plane.on_ground {
            self.exit_aircraft();
            return;
        }
        self.cancel_cockpit_input();
        let exit = bailout::exit_for(self.spec);
        let up = self.plane.pos.normalize();
        let forward = self.plane.forward();
        let right = self.plane.right();
        let eye = self.plane.model_pos() + self.plane.rot * self.spec.eye.as_dvec3();
        let pos = match exit {
            bailout::Exit::Eject => eye - up * 0.9,
            bailout::Exit::Door | bailout::Exit::Jump => eye - up * 1.2 + right * 0.9,
        };
        let vel = bailout::launch_velocity(exit, self.plane.vel, right, up, forward);
        let (e, n, _) = geo::enu(self.plane.pos);
        let heading = forward.dot(e).atan2(forward.dot(n)).rem_euclid(std::f64::consts::TAU);
        let (lat, lon, alt) = geo::pos_to_lla(self.plane.pos);
        let agl = self.world.ground(lat, lon).map_or(alt, |g| alt - g.h);

        // An open canopy or door is what the player leaves through.
        if self.model.pieces.iter().any(|p| p.anim.uses(airframe::Input::Canopy)) {
            self.plane.canopy_open = true;
        }
        // The empty aircraft keeps flying: the engine goes to idle and it is
        // banked gently away from the player, so it comes down clear of them.
        self.plane.throttle = 0.0;
        self.plane.hold = false;
        self.ap.disengage();
        self.plane_unmanned = true;
        self.plane_wrecked = false;
        self.unmanned_t = 0.0;
        // Bank on round the way it was already rolling, or to the right.
        self.unmanned_dir = if self.plane.omega.z >= 0.0 { 1.0 } else { -1.0 };

        self.character.pos = pos;
        self.character.vel = vel;
        self.character.yaw = heading;
        self.character.grounded = false;
        self.character.air = 1.0;
        self.character.spawn_grace = 0.0;
        self.character.wind = self.wx.steady(pos, agl.max(10.0));
        self.character.fall = Some(bailout::Fall::new(exit, heading));
        self.character.last_safe = character::safe_point(&self.world, pos).unwrap_or(self.character.home);
        self.mode = Mode::Fall;
        self.cam_yaw = heading;
        self.cam_pitch = -0.95;
        self.cam_pos = self.character.eye() - forward * 1.5 - up * 4.0;
        self.cam_dir = forward;
        self.cam_look = self.character.eye();
        self.status = match exit {
            bailout::Exit::Eject => t!("ground.bailout_eject").into(),
            bailout::Exit::Door => t!("ground.bailout_door").into(),
            bailout::Exit::Jump => t!("ground.bailout_jump").into(),
        };
        self.status_until = self.real + 5.0;
        if let Some(a) = &self.audio {
            a.event(audio::Event::Snap(1.0));
        }
        if self.bailout_at.is_some() {
            println!("bailout: {} at {agl:.0} m AGL", match exit { bailout::Exit::Eject => "ejected", bailout::Exit::Door => "out the door", bailout::Exit::Jump => "jumped" });
        }
    }

    /// Advance the player out of an aircraft: freefall, the canopy and the
    /// landing. The empty aircraft is stepped with the flight physics, so a
    /// crash while the player is under canopy still makes a wreck and a bang.
    fn step_fall(&mut self, dt: f64) {
        let c = self.foot_controls();
        let fall_pos = self.character.pos;
        let (lat, lon, alt) = geo::pos_to_lla(fall_pos);
        let agl = self.world.ground(lat, lon).map_or(alt, |g| alt - g.h);
        self.character.wind = self.wx.steady(fall_pos, agl.max(10.0));
        let s = self.character.step(dt, &c, &self.world, &self.ground_weather());
        self.pad_jump = false;

        if s.chute_opened {
            if let Some(a) = &self.audio {
                a.event(audio::Event::Chute(1.0));
            }
            self.status = t!("ground.parachute_open").into();
            self.status_until = self.real + 3.0;
            if self.bailout_at.is_some() {
                println!("bailout: parachute open at {agl:.0} m AGL");
            }
        }

        if let Some(impact) = s.water {
            let (sla, slo, _) = geo::pos_to_lla(fall_pos);
            if let Some(a) = &self.audio {
                a.event(audio::Event::Splash((impact / 8.0).clamp(0.4, 1.8) as f32));
            }
            self.status = t!("ground.water_landing").into();
            self.status_until = self.real + 6.0;
            // With dry land within reach the body swims for it. Further out it
            // is washed ashore at the nearest dry land, and in open water it
            // is rescued to the nearest airfield, so a sea bailout always has
            // an outcome. A fatal impact has already respawned the body; it
            // is still got out of the water.
            if self.character.swimming && character::safe_point(&self.world, fall_pos).is_some() {
                self.character.health = self.character.health.max(1.0);
            } else if let Some(land) = character::safe_point(&self.world, fall_pos).or_else(|| character::safe_point(&self.world, self.character.home)) {
                self.character.swimming = false;
                self.character.pos = land;
                self.character.vel = DVec3::ZERO;
                self.character.last_safe = land;
                self.character.grounded = false;
                self.character.fall = None;
                self.character.health = self.character.health.max(1.0);
            } else {
                let db = airports::Db::get();
                let rescue = db.near(sla.to_degrees(), slo.to_degrees(), 2_000_000.0).into_iter().next().map(|(i, _)| {
                    let a = &db.apts[i as usize];
                    (a.lat, a.lon, a.elev as f64, a.code())
                }).or_else(|| db.apts.first().map(|a| (a.lat, a.lon, a.elev as f64, a.code())));
                if let Some((rla, rlo, rh, code)) = rescue {
                    self.place_character(rla, rlo, rh);
                    self.vehicle = None;
                    self.mode = Mode::Walk;
                    self.status = t!("ground.rescued_to_airfield", code).into();
                    self.status_until = self.real + 8.0;
                    if self.bailout_at.is_some() {
                        println!("bailout: rescued to {code}");
                    }
                } else {
                    self.character.pos = self.character.home;
                    self.character.vel = DVec3::ZERO;
                    self.character.last_safe = self.character.home;
                    self.character.fall = None;
                    self.character.health = self.character.health.max(1.0);
                    self.status = t!("ground.lost_at_sea").into();
                    self.status_until = self.real + 8.0;
                    if self.bailout_at.is_some() {
                        println!("bailout: lost at sea");
                    }
                }
            }
            self.finish_fall();
            if self.bailout_at.is_some() {
                println!("bailout: splashdown at {impact:.1} m/s ({:.4}, {:.4})", sla.to_degrees(), slo.to_degrees());
            }
            return;
        }

        if let Some(impact) = s.landed {
            if let Some(a) = &self.audio {
                a.event(audio::Event::Bump((impact / 6.0).clamp(0.2, 2.0) as f32));
            }
            if s.died {
                self.status = t!("ground.you_died_respawning").into();
                self.wasted();
            } else if s.damage > 0.0 {
                self.status = t!("ground.hard_landing", s.damage).into();
            } else {
                self.status = t!("ground.touchdown").into();
            }
            self.status_until = self.real + 3.0;
            self.finish_fall();
            if self.bailout_at.is_some() {
                println!("bailout: landed at {impact:.1} m/s, {:.0} damage, {:.0} health", s.damage, self.character.health);
            }
            return;
        }

        if s.died {
            self.wasted();
            self.finish_fall();
        }
    }

    /// Put the player back on their feet after a fall: the walk camera takes
    /// over, and `Mode::Walk` is the normal ground state again.
    fn finish_fall(&mut self) {
        self.mode = Mode::Walk;
        self.cam_yaw = self.character.yaw;
        self.cam_pitch = 0.0;
        self.cam_pos = self.character.eye();
        self.cam_dir = {
            let (e, n, _) = geo::enu(self.character.pos);
            e * self.cam_yaw.sin() + n * self.cam_yaw.cos()
        };
        self.character.wind = DVec3::ZERO;
        if self.character.fall.is_some() {
            self.character.fall = None;
        }
        self.bailout_finished = true;
        if self.bailout_at.is_some() {
            println!("bailout: on foot");
        }
    }

    /// The snapshot of the player's current state for the resume save.
    fn snapshot(&self) -> save::SaveState {
        let clock = save::SavedClock { utc: self.utc, doy: self.doy, snow: self.snow.code().into() };
        // A fall or a car bailout is transient: a snapshot taken in the air or
        // mid-roll puts the body back on the ground it would have landed on,
        // not at altitude with no parachute. The empty aircraft is not part of
        // the resume either.
        let falling = self.mode == Mode::Fall || self.character.car_bailout.is_some();
        let foot = matches!(self.mode, Mode::Walk | Mode::Fall).then(|| save::SavedFoot {
            pos: if falling { self.character.last_safe } else { self.character.pos }.to_array(),
            yaw: self.character.yaw,
            health: self.character.health,
            style: self.avatar_style,
        });
        let car = self.vehicle.as_ref().map(saved_car);
        let last_car = self.last_car.as_ref().map(saved_car);
        let plane = (self.plane_visible && !falling && !self.plane_wrecked).then(|| save::SavedPlane {
            spec: self.spec.keys.first().copied().unwrap_or("c172").into(),
            pos: self.plane.pos.to_array(),
            rot: self.plane.rot.to_array(),
            vel: self.plane.vel.to_array(),
            gear: self.plane.gear as f32,
            flaps: self.plane.flaps as f32,
            throttle: self.plane.throttle as f32,
            fuel: (self.plane.fuel / self.spec.fuel_kg.max(1.0)).clamp(0.0, 1.0) as f32,
        });
        save::SaveState {
            version: save::VERSION,
            mode: match self.mode {
                Mode::Drive => save::SaveMode::Drive,
                Mode::Fly => save::SaveMode::Fly,
                _ => save::SaveMode::Foot,
            },
            foot,
            car,
            plane,
            last_car,
            clock,
            arms: Some(firefight::saved_arms(&self.arms.arsenal, self.law.wanted.heat)),
        }
    }

    /// Write the resume snapshot now, unless this run must not save.
    pub(crate) fn save_now(&self) {
        if !self.save_enabled || !self.autosave || self.mode == Mode::Menu || self.mode == Mode::Fall || self.character.car_bailout.is_some() {
            return;
        }
        if let Err(e) = self.snapshot().save() {
            log::warn!("writing resume save: {e}");
        }
    }

    /// Autosave every five seconds while playing.
    fn update_autosave(&mut self, dt: f64) {
        if !self.save_enabled || !self.autosave || self.mode == Mode::Menu || self.mode == Mode::Fall || self.character.car_bailout.is_some() {
            return;
        }
        self.save_t += dt;
        if self.save_t >= 5.0 {
            self.save_t = 0.0;
            self.save_now();
        }
    }

    /// Build a car from a saved record, putting it on safe ground first.
    fn saved_vehicle(&self, c: &save::SavedCar) -> vehicle::Vehicle {
        let p = DVec3::from_array(c.pos);
        let p = save::safe_position(&self.world, p).unwrap_or(p);
        let mut v = vehicle::Vehicle::spawn(c.model.min(cars::N_MODELS as u8 - 1), c.colour, p, c.yaw);
        v.police = c.police;
        if c.speed.is_finite() {
            v.vel = v.forward() * c.speed;
        }
        if !vehicle::CAR_HEALTH_ENABLED {
            return v;
        }
        let health = if c.health.is_finite() { c.health.clamp(0.0, vehicle::MAX_HEALTH) } else { vehicle::MAX_HEALTH };
        let frac = health / vehicle::MAX_HEALTH;
        v.damage.health = health;
        v.damage.crumple = c.damage.clamp(0.0, 1.0);
        v.damage.engine = if health <= 0.0 { 0.0 } else { v.damage.engine.min(0.35 + 0.65 * frac) };
        v.damage.wheel_drag = (1.0 - frac) * 0.06;
        v.damage.steer_pull = 0.0;
        v
    }

    /// Put the saved aircraft back in the world at rest or in flight. Returns
    /// false for a type this build does not have, or over water.
    fn restore_saved_plane(&mut self, pl: &save::SavedPlane) -> bool {
        let Some(spec) = aircraft::by_key(&pl.spec) else { return false };
        let mut pos = DVec3::from_array(pl.pos);
        let (mut lat, mut lon, mut h) = geo::pos_to_lla(pos);
        let mut gh = self.world.ground(lat, lon).map(|g| (g.h, g.water));
        if gh.is_some_and(|(_, water)| water) {
            // Ditched or pushed into the sea: find dry land nearby rather than
            // resuming in the water.
            let Some(safe) = save::safe_position(&self.world, pos) else { return false };
            pos = safe;
            (lat, lon, h) = geo::pos_to_lla(pos);
            gh = self.world.ground(lat, lon).map(|g| (g.h, g.water));
            if gh.is_some_and(|(_, water)| water) {
                return false;
            }
        }
        self.set_aircraft(spec);
        // Build the state from a normal spawn, then put the saved state back.
        self.respawn_at(lat, lon, h, 0.0, 0.0);
        self.plane.pos = pos;
        self.plane.rot = DQuat::from_array(pl.rot).normalize();
        self.plane.vel = DVec3::from_array(pl.vel);
        self.plane.wind = self.wx.steady(pos, 300.0);
        self.plane.gear = pl.gear as f64;
        self.plane.gear_down = pl.gear > 0.5 || self.spec.fixed_gear();
        self.plane.flaps = pl.flaps as f64;
        self.plane.throttle = pl.throttle as f64;
        self.plane.fuel = self.spec.fuel_kg * pl.fuel.clamp(0.0, 1.0) as f64;
        let on_ground = gh.is_some_and(|(g, _)| h <= g + 2.0);
        self.plane.on_ground = on_ground;
        self.plane.hold = false;
        self.plane.parking_brake = on_ground;
        self.plane_visible = true;
        self.hold_spot = None;
        self.cam_pos = self.plane.pos - self.plane.forward() * self.spec.cam_dist;
        self.cam_dir = -self.plane.forward();
        self.prev_cam = self.cam_pos;
        true
    }

    /// Resume the snapshot found at startup: clock, mode and place.
    pub(crate) fn resume_save(&mut self) -> bool {
        let Some(s) = self.save.clone() else { return false };
        self.utc = if s.clock.utc.is_finite() { s.clock.utc.rem_euclid(24.0) } else { self.utc };
        self.doy = if s.clock.doy.is_finite() { s.clock.doy.rem_euclid(365.0) } else { self.doy };
        if let Some(m) = save::snow_mode(&s.clock.snow) {
            self.snow = m;
        }
        self.crashed = false;
        self.menu.starting = false;
        // The aircraft, if one was left in the world, so it can be seen and
        // re-entered on foot as well as flown.
        let plane = s.plane.as_ref().is_some_and(|p| self.restore_saved_plane(p));
        if !plane {
            self.plane_visible = false;
        }
        self.vehicle = None;
        self.last_car = s.last_car.as_ref().map(|c| self.saved_vehicle(c));
        // The weapons and the wanted level (a version 1 save has none: a fresh start).
        if let Some(a) = s.arms.as_ref() {
            let w = arms::Weapon::parse(&a.current).unwrap_or_default();
            self.arms.arsenal = arms::Arsenal::restored(w, a.mag, a.reserve);
            self.law.force.clear();
            self.law.wanted = wanted::Wanted::restored(a.wanted, self.focus_pos());
        }
        match s.mode {
            save::SaveMode::Foot => {
                let Some(f) = s.foot.as_ref() else { return false };
                let p = DVec3::from_array(f.pos);
                let p = save::safe_position(&self.world, p).unwrap_or(p);
                self.character = character::Character::spawn(p, f.yaw);
                self.character.health = f.health.clamp(0.0, character::MAX_HEALTH);
                self.character.last_safe = p;
                self.avatar_style = f.style.min(avatar::STYLES as u8 - 1);
                self.mode = Mode::Walk;
                self.cam_yaw = f.yaw;
                self.cam_pitch = 0.0;
                self.cam_pos = self.character.eye();
                self.status = t!("save.resumed_on_foot").into();
            }
            save::SaveMode::Drive => {
                let Some(c) = s.car.as_ref() else { return false };
                let mut v = self.saved_vehicle(c);
                v.vel = v.forward() * c.speed;
                self.character.pos = v.pos;
                self.character.yaw = v.yaw;
                self.character.vel = DVec3::ZERO;
                self.character.grounded = true;
                self.mode = Mode::Drive;
                self.vehicle = Some(v);
                self.cam_yaw = self.character.yaw;
                self.cam_pitch = 0.0;
                self.cam_pos = self.character.pos;
                self.status = t!("save.resumed_driving").into();
            }
            save::SaveMode::Fly => {
                if !plane {
                    return false;
                }
                let (e, n, _) = geo::enu(self.plane.pos);
                let f = self.plane.forward();
                self.mode = Mode::Fly;
                self.cam_yaw = f.dot(e).atan2(f.dot(n));
                self.cam_pitch = 0.0;
                self.loading = Some(Loading::new(self.real));
                self.status = t!("save.resumed_flying").into();
            }
        }
        self.status_until = self.real + 3.0;
        true
    }

    fn toggle_tail_view(&mut self) {
        self.cancel_cockpit_input();
        if self.cam_mode == settings::TAIL_VIEW {
            self.cam_mode = self.view_before_tail;
        } else {
            self.view_before_tail = self.cam_mode;
            self.cam_mode = settings::TAIL_VIEW;
        }
        self.status = match self.cam_mode {
            settings::TAIL_VIEW => t!("game.fixed_rear_view"),
            1 => t!("game.cockpit_view"),
            _ => t!("game.free_chase_view"),
        }.into();
        self.status_until = self.real + 2.0;
    }

    fn set_aircraft(&mut self, spec: &'static aircraft::Spec) {
        if std::ptr::eq(spec, self.spec) {
            return;
        }
        self.head.rear = false;
        self.head.center_seat();
        self.restore_wreck_meshes();
        self.sheds.items.clear();
        self.contrails.clear();
        let next = match self.hangar.iter().position(|l| std::ptr::eq(l.spec, spec)) {
            Some(i) => self.hangar.swap_remove(i),
            None => match self.building.iter().position(|(s, _)| std::ptr::eq(*s, spec)) {
                // already building in the background: wait for that rather than start over
                Some(i) => {
                    let (_, rx) = self.building.swap_remove(i);
                    match rx.recv() {
                        Ok(m) => Loaded::upload(spec, m, &mut self.r),
                        Err(_) => Loaded::build(spec, &mut self.r),
                    }
                }
                None => Loaded::build(spec, &mut self.r),
            },
        };
        let old = Loaded {
            spec: self.spec,
            model: std::mem::replace(&mut self.model, next.model),
            piece_mesh: std::mem::replace(&mut self.piece_mesh, next.piece_mesh),
            group_mesh: std::mem::replace(&mut self.group_mesh, next.group_mesh),
            piece_cut: std::mem::replace(&mut self.piece_cut, next.piece_cut),
            piece_inner: std::mem::replace(&mut self.piece_inner, next.piece_inner),
            group_pivots: std::mem::replace(&mut self.group_pivots, next.group_pivots),
            plane_box: std::mem::replace(&mut self.plane_box, next.plane_box),
            lamps: std::mem::replace(&mut self.lamps, next.lamps),
        };
        self.hangar.push(old);
        self.spec = spec;
        self.cancel_cockpit_input();
        self.cockpit_controls = aircraft::cockpit_controls(spec, &self.model.pieces);
        self.pit_blocks = cockpit::blockers(&self.model.pieces);
        self.weapons.reset(spec, &self.model.pieces);
        self.cam_dist = spec.cam_dist;
        self.menu.aircraft = aircraft::index_of(spec);
        self.apply_livery();
    }

    /// Paint the flown type in the scheme picked for it: its paint (a scheme's
    /// own baked one, else the type's) and the scheme's uniform.
    pub(crate) fn apply_livery(&mut self) {
        let lv = aircraft::liveries(self.spec).get(self.menu.livery(self.spec));
        self.r.set_paint(lv.and_then(|l| l.paint).or(self.spec.paint.as_ref()));
        self.r.set_livery(aircraft::livery_uniform(self.spec, lv));
    }

    /// Menu selection: swap to `spec` without stalling the frame. A model not
    /// built yet is generated on a worker thread and swapped in once it's done
    /// (only the GPU upload stays on the main thread).
    fn want_aircraft(&mut self, spec: &'static aircraft::Spec) {
        if self.hangar.iter().any(|l| std::ptr::eq(l.spec, spec)) {
            return self.set_aircraft(spec);
        }
        match self.building.iter().position(|(s, _)| std::ptr::eq(*s, spec)) {
            Some(i) => match self.building[i].1.try_recv() {
                Ok(m) => {
                    self.building.swap_remove(i);
                    let l = Loaded::upload(spec, m, &mut self.r);
                    self.hangar.push(l);
                    self.set_aircraft(spec);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(_) => {
                    self.building.swap_remove(i);
                    self.set_aircraft(spec);
                }
            },
            None => {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(Loaded::make(spec));
                });
                self.building.push((spec, rx));
            }
        }
    }

    /// Readings for the cockpit instruments and the state of the lights (see plane.wgsl).
    fn instruments(&self, agl: f64) -> [[f32; 4]; 6] {
        let p = &self.plane;
        let (_, lon, _) = geo::pos_to_lla(p.pos);
        let local = (self.utc + lon.to_degrees() / 15.0).rem_euclid(24.0) * 3600.0;
        let t = self.time;
        let strobe = { let s = t.rem_euclid(1.3); if s < 0.045 || (s > 0.16 && s < 0.2) { 1.0 } else { 0.0 } };
        let beacon = (1.0 - ((t * 1.1).rem_euclid(1.0) - 0.15).abs() * 7.0).max(0.0);
        let (mut g, card) = self.gauges.readings(p);
        // (The navigation lights, beacon and strobes run off the bus.)
        let (lit, pw) = if p.sys.powered() { (1000.0, 1.0) } else { (0.0, 0.0) };
        g[0][1] += self.radios.alt_error_ft(self.wx.qnh) as f32;
        if p.spec.id == 9 && p.sys.powered() {
            // The G650's attitude and heading come from its inertial reference
            // units, not the vacuum gyro and DG the gauges model: the aircraft's
            // own, as soon as the bus is powered (the IRS alignment is not simulated).
            let (e, n, u) = geo::enu(p.pos);
            let (f, r, up) = (p.forward(), p.right(), p.up());
            g[1][0] = f.dot(u).clamp(-1.0, 1.0).asin().to_degrees() as f32;
            g[1][1] = (-r.dot(u)).atan2(up.dot(u)).to_degrees() as f32;
            g[0][3] = f.dot(e).atan2(f.dot(n)).to_degrees().rem_euclid(360.0) as f32;
        }
        if self.spec.is_jet() {
            // The glass cockpit's engine and air data (b747/deck747.wgsl).
            let (_, _, h) = geo::pos_to_lla(p.pos);
            let mach = p.mach();
            let oat = 15.0 - 6.5 * h.clamp(0.0, 11000.0) / 1000.0;
            let tat = oat + (oat + 273.15) * 0.2 * mach * mach;
            let x = ((p.n1 - 0.2) / 0.82).clamp(0.0, 1.2);
            let running = if p.running { (p.n1 / 0.15).clamp(0.0, 1.0) } else { 0.0 };
            // (The Hornet's two F404s: hotter and thirstier for their size, 4.9 t of fuel inside.
            // The Phantom's J79 turbojets: about 250 C idling, 650 C at military power.
            // The Raptor's F119s are taken to run like the Hornet's.
            // Concorde's Olympus 593 turbojets: about 350 C idling, 750 C flat out.
            // The Blackbird's J58s: about 400 C idling, 795 C at military power and in afterburner.
            // The G650's BR725s show ITT: taken as about 440 C idling and 870 C at take-off
            // power, an estimate (no published figures found).)
            let (idle_t, rise) = match self.spec.id { 2 | 4 => (400.0, 380.0), 3 => (250.0, 330.0), 6 => (350.0, 400.0), 7 => (80.0, 740.0), 9 => (440.0, 430.0), _ => (440.0, 200.0) };
            let egt = oat + (idle_t - oat + rise * x.powf(1.4)) * running;
            // Fuel flow per engine (kg/h) and the fuel on board (kg), from the engines' burn.
            let n_eng = match &self.spec.engine { aircraft::Engine::Fan(f) => f.n as f64, _ => 1.0 };
            let ff = p.fuel_flow * 3600.0 / n_eng;
            let fuel = p.fuel;
            let _ = x;
            let u = p.pos.normalize();
            let gs = (p.vel - u * p.vel.dot(u)).length() * 1.94384;
            return [
                g[0],
                g[1],
                [p.n1 as f32, egt as f32, ff as f32, fuel as f32],
                [mach as f32, gs as f32, (agl * 3.28084) as f32, tat as f32],
                [p.throttle as f32, local as f32, p.gear as f32, p.flap_deg() as f32],
                [lit + card.rem_euclid(360.0), strobe * pw, beacon as f32 * pw, if (if matches!(self.spec.id, 0 | 9) { p.landing_lights } else { p.gear_down }) && p.sys.powered() { 1.0 } else { 0.0 }],
            ];
        }
        // Row 5's first slot carries the nav lights (on above 1000) and the compass card.
        [
            g[0],
            g[1],
            g[2],
            g[3],
            [g[4][0], local as f32, p.gear as f32, p.flap_deg() as f32],
            [lit + card.rem_euclid(360.0), strobe * pw, beacon as f32 * pw, if (if matches!(self.spec.id, 0 | 10) { p.landing_lights } else { p.gear_down }) && p.sys.powered() { 1.0 } else { 0.0 }],
        ]
    }

    /// The flown aircraft's outside lights: a glow sprite on each lens
    /// (lights.wgsl, as the traffic has), and the landing lights' beams
    /// (Globals `spot`, common.wgsl `spot_light`). `p5` is the lights' state
    /// (instruments row 5: nav on, strobe, beacon, landing).
    fn own_lights(&self, base: &Mat4, pose: &[Mat4], p5: [f32; 4], g: &mut render::Globals, out: &mut Vec<airfield::Light>) {
        use airfield::{L_GREEN, L_RED, L_STROBE, L_WHITE};
        use airframe::lamp;
        let dm = &self.plane.dmg;
        let big = self.spec.span > 30.0;
        let nav = if p5[0] >= 999.0 { 1.0 } else { 0.0 };
        let mut beam: [(Vec3, f32); 2] = [(Vec3::ZERO, 0.0); 2];
        let mut beam_dir = Vec3::ZERO;
        let bend = self.plane.wing_bend();
        let mid = {
            let xs: Vec<f32> = self.lamps.iter().filter(|l| l.id == lamp::LANDING as u32 && l.at.x.abs() > 0.5).map(|l| l.at.x).collect();
            xs.iter().sum::<f32>() / xs.len().max(1) as f32
        };
        for l in &self.lamps {
            let p = &self.model.pieces[l.piece];
            if dm.hidden(p) || !dm.tears_for(p).iter().all(|t| t.keeps(l.at)) {
                continue;
            }
            let m = *base * pose[l.piece];
            // (a wingtip light rides on the bent wing, as plane.wgsl bends it)
            let mut b = pose[l.piece].transform_point3(l.at);
            b.y += b.x * b.x * match p.group {
                airframe::G_LWING => bend[0],
                airframe::G_RWING => bend[1],
                _ => 0.0,
            };
            let at = base.transform_point3(b);
            let fwd = m.transform_vector3(Vec3::NEG_Z).normalize();
            let right = m.transform_vector3(Vec3::X).normalize();
            // The navigation lights show only in their sectors: red ahead and
            // out to the left, green to the right, white behind; each fades
            // out a little past 90 degrees from the middle of its sector, so
            // all show from above and below (lights.wgsl).
            let (inten, col, dir, spread) = match l.id as f32 {
                lamp::NAV_RED => (40.0 * nav, L_RED, (fwd - right).normalize(), -0.35),
                lamp::NAV_GREEN => (40.0 * nav, L_GREEN, (fwd + right).normalize(), -0.35),
                lamp::TAIL => (25.0 * nav, L_WHITE, -fwd, -0.35),
                lamp::STROBE => (1600.0 * p5[1], L_STROBE, Vec3::ZERO, 0.0),
                lamp::BEACON => (160.0 * p5[2], L_RED, Vec3::ZERO, 0.0),
                _ => (if big { 6000.0 } else { 3000.0 } * p5[3], L_WHITE, fwd, 0.86),
            };
            if l.id == lamp::LANDING as u32 && p5[3] > 0.0 && l.at.x.abs() > 0.5 {
                let k = (l.at.x > mid) as usize;
                beam[k].0 += at;
                beam[k].1 += 1.0;
                beam_dir = fwd;
            }
            if inten > 0.0 && out.len() < render::MAX_DYN_LIGHTS {
                out.push(airfield::Light { pos: at.into(), inten, dir: dir.into(), spread, col: [col[0], col[1], col[2], 3], fx: [0, 0, 255, 1] });
            }
        }
        // The beams: aimed a little below the aircraft's axis, as they are
        // set to light the runway ahead in the flare; per side about 3e5 cd
        // on an airliner, 1e5 on a light aircraft (Globals units: cd / 1e4 /
        // pi), times 60: MOON_E is far brighter than the real moon, and the
        // beams graze the runway, so true-to-life ones would hardly show
        // against moonlit pavement.
        if beam_dir != Vec3::ZERO {
            let up = (*base * pose[0]).transform_vector3(Vec3::Y).normalize();
            let dir = (beam_dir - up * 0.11).normalize();
            let per_side = if big { 3.0e5 } else { 1.0e5 } / 1.0e4 / std::f32::consts::PI * 60.0;
            let n = beam.iter().filter(|b| b.1 > 0.0).count() as f32;
            for (i, b) in beam.iter().enumerate() {
                if b.1 > 0.0 {
                    let at = b.0 / b.1;
                    g.spot[i] = [at.x, at.y, at.z, per_side * 2.0 / n];
                }
            }
            g.spot[2] = [dir.x, dir.y, dir.z, 14f32.to_radians().cos()];
        }
    }

    fn sun_dir(&self) -> DVec3 {
        let decl = (-23.44f64).to_radians() * (std::f64::consts::TAU * (self.doy + 10.0) / 365.25).cos();
        let lon = (-15.0 * (self.utc - 12.0)).to_radians();
        DVec3::new(decl.cos() * lon.cos(), decl.cos() * lon.sin(), decl.sin())
    }

    /// Whether snow lies on flat ground at `p` (for snow spray vs dirt dust).
    fn snowy_at(&self, p: DVec3) -> bool {
        match self.snow {
            snow::Mode::Off => false,
            snow::Mode::Always => true,
            snow::Mode::Auto => {
                let (la, _, alt) = geo::pos_to_lla(p);
                let Some(base) = snow::snow_line(self.snow, la.to_degrees(), self.doy, self.wx.freezing) else { return false };
                let line = self.snowmap.snow_line_at(p, base, self.doy);
                snow::cover(alt, 1.0, 0.0, line) > 0.35
            }
        }
    }

    /// Direction to the moon: the sun's ecliptic longitude advanced by the
    /// moon's elongation, carried into the same Earth-fixed frame as the sun.
    fn moon_dir(&self) -> (DVec3, f64) {
        use std::f64::consts::{FRAC_PI_2, TAU};
        let eps = 23.44f64.to_radians();
        let radec = |lam: f64| ((eps.cos() * lam.sin()).atan2(lam.cos()), (eps.sin() * lam.sin()).asin());
        let lam_s = TAU * (self.doy + 10.0) / 365.25 - FRAC_PI_2;
        let elong = TAU * self.wx.moon_age / 29.530588;
        let (ra_s, _) = radec(lam_s);
        let (ra_m, dec_m) = radec(lam_s + elong);
        let lon = (-15.0 * (self.utc - 12.0)).to_radians() + ra_m - ra_s;
        let lit = 0.5 * (1.0 - elong.cos());
        (DVec3::new(dec_m.cos() * lon.cos(), dec_m.cos() * lon.sin(), dec_m.sin()), lit)
    }

    fn respawn(&mut self, lat: f64, lon: f64, alt: f64, heading: f64) {
        self.respawn_at(lat, lon, alt, heading, self.spec.cruise);
    }

    /// The aircraft's missiles can be used: it has some, in arcade mode.
    fn missiles_ok(&self) -> bool {
        self.arcade && self.weapons.has_weapons()
    }

    fn missiles_refusal(&self) -> &'static str {
        if self.weapons.has_weapons() {
            t!("game.missiles_are_for_arcade_mode")
        } else {
            t!("game.no_missiles_on_this_aircraft")
        }
    }

    /// Says that `what` is arcade mode's.
    fn arcade_only(&mut self, what: &str) {
        self.status = t!("game.is_for_arcade_mode_settings", what);
        self.status_until = self.real + 3.0;
    }

    fn respawn_at(&mut self, lat: f64, lon: f64, alt: f64, heading: f64, speed: f64) {
        self.cancel_cockpit_input();
        self.ap.disengage();
        self.hold_spot = None;
        self.plane.parking_brake = false;
        self.mcp_throttle = None;
        self.plane = Plane::spawn(self.spec, lat, lon, alt, heading, speed);
        // Rain set by hand comes along to a new place (its deck closes in there).
        self.wx.deck_moved(self.plane.pos);
        self.plane.fuel = self.spec.fuel_kg * self.menu.fuel;
        self.plane.payload = self.start_payload();
        // The spawn speed is through the air, not over the ground.
        self.plane.wind = self.wx.steady(self.plane.pos, 300.0);
        self.plane.vel += self.plane.wind;
        if let Some(spec) = &self.damage_spec {
            self.plane.dmg.apply_spec(spec);
        }
        self.restore_wreck_meshes();
        self.flash.clear();
        self.crashed = false;
        self.plane_visible = true;
        self.plane_unmanned = false;
        self.plane_wrecked = false;
        self.unmanned_t = 0.0;
        self.character.fall = None;
        self.character.wind = DVec3::ZERO;
        self.cam_rise = 0.0;
        self.cam_ang = None;
        self.acc = 0.0;
        self.cam_pos = self.plane.pos - self.plane.forward() * self.spec.cam_dist;
        self.cam_dir = -self.plane.forward();
        self.prev_cam = self.cam_pos;
        self.warn_t = [-10.0; 4];
        (self.g_slow, self.was_ground, self.prev_vs, self.prev_gear, self.prev_flaps) = (1.0, false, 0.0, self.plane.gear, self.plane.flaps);
        self.gauges = gauges::Gauges::new(&self.plane, self.frame ^ 0x9e37);
        self.weapons.reset(self.spec, &self.model.pieces);
        self.weapon_flash = None;
        self.contrails.clear();
    }

    /// On the ground, at rest, waiting for the terrain under it to load.
    fn respawn_ground(&mut self, lat: f64, lon: f64, h: f64, heading: f64, pitch: f64) {
        self.respawn_at(lat, lon, h + 10.0, heading, 0.0);
        self.plane = Plane::spawn_ground(self.spec, lat, lon, h, heading, pitch);
        self.plane.fuel = self.spec.fuel_kg * self.menu.fuel;
        self.plane.payload = self.start_payload();
        if self.menu.cold {
            self.plane.cold_and_dark();
        }
        if let Some(spec) = &self.damage_spec {
            self.plane.dmg.apply_spec(spec);
        }
        self.gauges = gauges::Gauges::new(&self.plane, self.frame ^ 0x51ed);
        self.cam_pos = self.plane.pos - self.plane.forward() * self.spec.cam_dist;
        self.cam_dir = -self.plane.forward();
        self.prev_cam = self.cam_pos;
        (self.prev_gear, self.prev_flaps, self.was_ground) = (1.0, 0.0, true);
        self.hold_spot = Some((lat, lon, self.real + 30.0));
    }

    /// Put the player on the ground at a place: the character takes over, the
    /// aircraft is not in the world, and the camera looks where the heading
    /// says. If the spot is water, a building or a missing tile, the nearest
    /// safe point within 72 m is used instead.
    fn place_character(&mut self, lat: f64, lon: f64, h: f64) {
        let p = geo::lla_to_pos(lat.to_radians(), lon.to_radians(), h);
        let safe = character::safe_point(&self.world, p).unwrap_or(p);
        if (safe - p).length() > 0.5 {
            self.status = t!("ground.moved_to_dry_land").into();
            self.status_until = self.real + 5.0;
        }
        self.character = character::Character::spawn(safe, self.heading);
        self.law.force.clear();
        self.law.pickups.reset();
        self.mode = if self.start_mode == StartMode::Car { Mode::Drive } else { Mode::Walk };
        self.vehicle = (self.mode == Mode::Drive).then(|| vehicle::Vehicle::spawn(0, [0.58, 0.06, 0.04], safe, self.heading));
        self.last_car = None;
        self.plane_visible = false;
        self.plane_unmanned = false;
        self.plane_wrecked = false;
        self.crashed = false;
        self.cam_yaw = self.heading;
        self.cam_pitch = 0.0;
        self.cam_pos = self.character.eye();
        self.cam_dir = {
            let (e, n, _) = geo::enu(self.character.pos);
            e * self.cam_yaw.sin() + n * self.cam_yaw.cos()
        };
    }

    /// Start at an airport: its layout is put together in the background
    /// (see `airport_rx`), then the aircraft appears lined up on the runway
    /// in use, or on a final approach to it.
    /// The loading screen: done once the ground under the aircraft is there and
    /// the tiles it needs have come in (or after `Loading::MAX` seconds).
    fn update_loading(&mut self) {
        let Some(l) = self.loading.as_mut() else { return };
        if let Some(done) = l.done {
            if self.real - done > Loading::FADE {
                self.loading = None;
            }
            return;
        }
        let photo = self.world.photo();
        let n = self.world.stats.1 + self.world.queued() + if photo.active { photo.stats.2 } else { 0 };
        l.most = l.most.max(n);
        let (lat, lon, _) = geo::pos_to_lla(self.plane.pos);
        let ground = self.world.ground(lat, lon).is_some();
        let t = self.real - l.t0;
        // How far along: the tiles come in, and time passes (never going back).
        let tiles = if l.most > 0 { 1.0 - n as f64 / l.most as f64 } else { 0.0 };
        l.frac = l.frac.max((0.92 * tiles + 0.08 * (t / Loading::MAX)).min(if ground { 1.0 } else { 0.9 }));
        // (A few tiles far off are always on their way: "nearly none" is enough.)
        let quiet = ground && n <= 3;
        l.quiet_since = if quiet { Some(l.quiet_since.unwrap_or(self.real)) } else { None };
        if (t > Loading::MIN && l.quiet_since.is_some_and(|q| self.real - q > 0.6)) || t > Loading::MAX {
            self.finish_loading();
        }
    }
    fn finish_loading(&mut self) {
        if let Some(l) = self.loading.as_mut() {
            l.frac = 1.0;
            l.done.get_or_insert(self.real);
        }
    }
    /// The loading screen over the scene (which goes on loading under it):
    /// the aircraft, where it is going and the weather there, a progress bar
    /// and a tip, fading out once done.
    fn loading_overlay(&mut self, ctx: &egui::Context) {
        use egui::{Align2, Color32, FontId};
        let Some(l) = self.loading.clone() else { return };
        let prep = self.r.aircraft_prep();
        let a = match l.done {
            Some(d) => (1.0 - (self.real - d) / Loading::FADE).clamp(0.0, 1.0) as f32,
            None => 1.0,
        };
        let screen = ctx.content_rect();
        let spec = self.spec;
        let tex = self.still(ctx, spec);
        let fade = |c: Color32| c.gamma_multiply(a);
        egui::Area::new(egui::Id::unique("loading")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let p = ui.painter();
            p.rect_filled(screen, 0.0, fade(Color32::from_rgb(8, 11, 16)));
            let c = screen.center();
            // The aircraft, as on the start screen.
            let w = (screen.width() * 0.5).min(680.0);
            let pic = egui::Rect::from_center_size(c - egui::vec2(0.0, w * 0.30), egui::vec2(w, w * 392.0 / 680.0));
            egui::Image::new(&tex).tint(Color32::WHITE.gamma_multiply(a)).paint_at(ui, pic);
            let mut y = pic.bottom() + 18.0;
            let mut line = |s: &str, size: f32, col: Color32| {
                p.text(egui::pos2(c.x, y), Align2::CENTER_TOP, s, FontId::proportional(size), fade(col));
                y += size + 10.0;
            };
            line(spec.name, 26.0, Color32::WHITE);
            if !self.status.is_empty() {
                line(&self.status, 15.0, menu::ACCENT);
            }
            let wx = t!("game.wind_kt_qnh_hpa", self.wx.wind_from.rem_euclid(360.0), self.wx.wind * 1.94384, self.wx.qnh);
            line(&wx, 14.0, Color32::from_gray(170));
            // Progress.
            let bar = egui::Rect::from_center_size(egui::pos2(c.x, y + 16.0), egui::vec2(w.min(460.0), 6.0));
            p.rect_filled(bar, menu::R_WIDGET, fade(Color32::from_gray(45)));
            let mut done = bar;
            done.set_width(bar.width() * l.frac as f32);
            p.rect_filled(done, menu::R_WIDGET, fade(menu::ACCENT));
            y = bar.bottom() + 12.0;
            let what = if l.done.is_some() { t!("game.ready").to_string() } else { t!("game.loading_the_scenery").to_string() };
            p.text(egui::pos2(c.x, y), Align2::CENTER_TOP, what, menu::caption(), fade(Color32::from_gray(150)));
            // The aircraft's shaders, if they are still being compiled.
            if let Some(prep) = prep {
                draw_prep(p, egui::pos2(c.x, y + 40.0), w.min(460.0), prep, self.real, a, false);
            }
            // A tip, and how to skip.
            let tip = tr_en(LOADING_TIPS[l.tip % LOADING_TIPS.len()]);
            p.text(egui::pos2(c.x, screen.bottom() - 70.0), Align2::CENTER_TOP, tip, menu::body(), fade(Color32::from_gray(200)));
            p.text(egui::pos2(c.x, screen.bottom() - 40.0), Align2::CENTER_TOP, t!("game.enter_or_click_skip"), menu::caption(), fade(Color32::from_gray(110)));
        });
        // A click skips it too.
        if l.done.is_none() && ctx.input(|i| i.pointer.any_click()) {
            self.finish_loading();
        }
    }

    /// A panel at the top while the aircraft's shaders are still compiling
    /// (it is not drawn until they are): how far, and that it takes a while.
    fn aircraft_prep_overlay(&self, ctx: &egui::Context) {
        let Some(prep) = self.r.aircraft_prep() else { return };
        let screen = ctx.content_rect();
        let w = (screen.width() - 80.0).clamp(160.0, 460.0);
        egui::Area::new(egui::Id::unique("aircraft prep")).order(egui::Order::Foreground).fixed_pos(screen.min).interactable(false).show(ctx, |ui| {
            draw_prep(ui.painter(), egui::pos2(screen.center().x, screen.top() + 40.0), w, prep, self.real, 1.0, true);
        });
    }

    fn start_airport(&mut self, idx: u32, runway: Option<String>, approach: bool, keep_local: bool) {
        let a = &airports::Db::get().apts[idx as usize];
        self.status = t!("game.preparing", a.code(), a.name);
        self.status_until = self.real + 60.0;
        let (tx, rx) = std::sync::mpsc::channel();
        let src = self.src.clone();
        std::thread::spawn(move || {
            let g = airports::geo_for(&src, idx).map_err(|e| log::warn!("airport: {e}")).ok();
            let _ = tx.send((idx, g, runway, approach, keep_local));
        });
        self.airport_rx = Some(rx);
        self.menu.starting = true;
    }

    fn airport_ready(&mut self, idx: u32, g: Option<Arc<airports::Geo>>, runway: Option<String>, approach: bool, keep_local: bool) {
        let a = &airports::Db::get().apts[idx as usize];
        let local = if keep_local { (self.utc + geo::pos_to_lla(self.plane.pos).1.to_degrees() / 15.0).rem_euclid(24.0) } else { self.menu.hour };
        self.utc = (local - a.lon / 15.0).rem_euclid(24.0);
        if self.mode == Mode::Menu {
            self.loading = Some(Loading::new(self.real));
        }
        self.mode = Mode::Fly;
        self.plane_visible = true;
        self.menu.starting = false;
        self.status_until = self.real + 12.0;
        let Some(g) = g.filter(|g| !g.runways.is_empty()) else {
            // Nothing on the map to land on: overhead instead.
            self.respawn(a.lat.to_radians(), a.lon.to_radians(), a.elev as f64 + 450.0, self.heading);
            self.status = t!("game.no_runway_layout_on_the", a.code(), a.name);
            return;
        };
        let want = runway.as_deref().map(airports::norm_ident);
        let pick = want.as_ref().and_then(|w| g.runways.iter().enumerate().find_map(|(ri, r)| (0..2).find(|e| airports::norm_ident(&r.ident[*e]) == *w).map(|e| (ri, e))));
        let (ri, e) = pick.or_else(|| g.active(self.wx.wind_from as f32, (self.wx.wind * 1.94384) as f32)).unwrap_or((0, 0));
        let r = &g.runways[ri];
        let (thr, dir) = r.end(e);
        let heading = (dir.x as f64).atan2(dir.y as f64);
        if approach {
            let d = if r.len > 1500.0 { 7000.0 } else { 4500.0 };
            let p = thr - dir * d;
            let (lat, lon) = g.lla(p);
            let alt = g.h(thr) as f64 + (d + airports::aim_dist(r.len)) as f64 * 3f64.to_radians().tan();
            // Approach speed (70 kt in the light single), approach flaps, gear
            // down, trimmed down a 3 degree glide.
            let (v, notch) = self.spec.approach;
            self.respawn_at(lat, lon, alt, heading, v);
            self.plane.configure(notch, true, v * 3f64.to_radians().sin());
            self.status = t!("game.final_approach_runway_nm", a.code(), a.name, r.ident[e], d / 1852.0);
            // NAV 1 on the runway's ILS, as a crew would have it set up.
            let (la, lo, _) = geo::pos_to_lla(self.plane.pos);
            if let Some((st, _)) = nav::near(la.to_degrees(), lo.to_degrees(), 20_000.0, nav::Kind::Ils).into_iter().find(|(s, _)| s.name == a.ident && s.ident == r.ident[e]) {
                self.radios.tune_nav(st, self.plane.pos);
            }
        } else {
            let start = if e == 0 { r.a } else { r.b } + dir * 25.0;
            let (lat, lon) = g.lla(start);
            // On a sloping runway it stands nose up (or down) with the slope.
            let pitch = ((g.h(start + dir * 3.0) - g.h(start - dir * 3.0)) / 6.0).atan() as f64;
            self.respawn_ground(lat, lon, g.h(start) as f64, heading, pitch);
            self.status = t!("game.runway_m_m", a.code(), a.name, r.ident[e], r.len, r.width);
        }
    }


    /// Multiplayer, once a frame: connected while it is switched on (to the
    /// relay and under the name in the settings). In flight our aircraft is
    /// sent and the others near us taken in; in the menus nothing of ours
    /// goes out and the whole network's players come in for the globe.
    fn update_mp(&mut self, in_menu: bool) {
        if self.mp_mirror {
            self.mp_players = if in_menu || self.mode != Mode::Fly { Vec::new() } else { vec![self.mirror_player()] };
            return;
        }
        // Multiplayer is not available in this version: keep the connection,
        // server list and drawing code for later, but never go on the network.
        if !mp::ENABLED {
            self.mp = None;
            self.mp_players.clear();
            self.mp_world.clear();
            (self.mp_world_total, self.mp_world_known) = (0, false);
            return;
        }
        // "auto": the server that answers fastest, kept once chosen.
        let auto = self.mp_auto();
        let target = if !self.mp_on {
            None
        } else if auto {
            match &self.mp {
                Some(m) if m.auto => Some(m.server.clone()),
                _ => self.mp_directory().best().map(|s| s.address),
            }
        } else {
            Some(self.mp_server.trim().to_string()).filter(|s| !s.is_empty())
        };
        let stale = self.mp.as_ref().is_some_and(|m| Some(&m.server) != target.as_ref() || m.auto != auto || m.name != mp_proto::clean_name(&self.mp_name));
        if target.is_none() || stale {
            self.mp = None;
            self.mp_players.clear();
            self.mp_world.clear();
            (self.mp_world_total, self.mp_world_known) = (0, false);
        }
        let Some(target) = target else { return };
        if in_menu {
            // (the server list names the servers in the menus, and tells how many fly on each)
            self.mp_directory();
        }
        let name = self.mp_name.clone();
        let m = self.mp.get_or_insert_with(|| {
            let mut m = mp::Mp::start(&target, &name);
            m.auto = auto;
            m
        });
        // On the ground (or in a menu) we only watch the network: our aircraft
        // is not flying, so there is nothing of ours to send.
        let watching = in_menu || self.mode != Mode::Fly;
        m.set_watching(watching);
        if watching {
            self.mp_players.clear();
            if in_menu {
                (self.mp_world, self.mp_world_total, self.mp_world_known) = m.world();
            } else {
                self.mp_world.clear();
            }
            return;
        }
        self.mp_world.clear();
        let p = &self.plane;
        let q = p.rot.as_quat();
        let byte = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        let axis = |x: f64| (x.clamp(-1.0, 1.0) * 127.0).round() as i8;
        let pw = p.sys.powered();
        let mut flags = 0;
        if pw {
            flags |= mp_proto::F_NAV | mp_proto::F_STROBE | mp_proto::F_BEACON;
        }
        // (The G650's landing lights follow their switches alone.)
        if pw && (if p.spec.id == 9 { p.landing_lights } else { p.gear_down }) {
            flags |= mp_proto::F_LANDING;
        }
        if p.on_ground {
            flags |= mp_proto::F_GROUND;
        }
        if self.crashed {
            flags |= mp_proto::F_CRASHED;
        }
        m.set_state(mp_proto::PlayerState {
            seq: 0,
            aircraft: self.spec.id as u8,
            pos: p.pos.to_array(),
            rot: [q.x, q.y, q.z, q.w],
            vel: p.vel.as_vec3().to_array(),
            flaps: byte(p.flaps),
            gear: byte(p.gear),
            throttle: byte(p.throttle),
            canopy: 0,
            pitch: axis(p.stick.x),
            roll: axis(p.stick.z),
            yaw: axis(p.stick.y),
            flags,
        });
        self.mp_players = m.players();
    }

    /// --mp-mirror: our own aircraft as another player, 25 m off the left wing.
    fn mirror_player(&self) -> mp::Remote {
        let p = &self.plane;
        let q = p.rot.as_quat();
        let byte = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        let axis = |x: f64| (x.clamp(-1.0, 1.0) * 127.0).round() as i8;
        let pos = p.pos - p.right() * 25.0;
        let flags = mp_proto::F_NAV | mp_proto::F_STROBE | mp_proto::F_BEACON | if p.on_ground { mp_proto::F_GROUND } else { 0 };
        let state = mp_proto::PlayerState { seq: 0, aircraft: self.spec.id as u8, pos: pos.to_array(), rot: [q.x, q.y, q.z, q.w], vel: p.vel.as_vec3().to_array(), flaps: byte(p.flaps), gear: byte(p.gear), throttle: byte(p.throttle), canopy: 0, pitch: axis(p.stick.x), roll: axis(p.stick.z), yaw: axis(p.stick.y), flags };
        mp::Remote { id: 999, name: "Mirror".into(), aircraft: state.aircraft, pos, rot: p.rot, vel: p.vel, flags, state }
    }

    /// Whether `spec`'s model is ready to draw (it is flown, or waits in the
    /// hangar); if not, it is built in the background, as for the menu.
    fn fleet_ready(&mut self, spec: &'static aircraft::Spec) -> bool {
        if std::ptr::eq(spec, self.spec) || self.hangar.iter().any(|l| std::ptr::eq(l.spec, spec)) {
            return true;
        }
        match self.building.iter().position(|(s, _)| std::ptr::eq(*s, spec)) {
            Some(i) => match self.building[i].1.try_recv() {
                Ok(m) => {
                    self.building.swap_remove(i);
                    let l = Loaded::upload(spec, m, &mut self.r);
                    self.hangar.push(l);
                    true
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => false,
                Err(_) => {
                    self.building.swap_remove(i);
                    false
                }
            },
            None => {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(Loaded::make(spec));
                });
                self.building.push((spec, rx));
                false
            }
        }
    }

    /// The other players near enough to be worth it, drawn with their
    /// aircraft's own model: a stand-in `Plane` takes their controls, flaps,
    /// gear and throttle, and poses the pieces as our own aircraft's are.
    /// Returns which players were drawn with their own model.
    fn draw_mp_planes(&mut self, cam: DVec3, dt: f64, objs: &mut Vec<DrawObj>) -> Vec<bool> {
        const FULL_DIST: f64 = 4000.0;
        let players = std::mem::take(&mut self.mp_players);
        let mut full = vec![false; players.len()];
        self.mp_puppets.retain(|id, _| players.iter().any(|p| p.id == *id));
        for (k, rp) in players.iter().enumerate() {
            if (rp.pos - cam).length() > FULL_DIST || rp.flags & mp_proto::F_CRASHED != 0 {
                continue;
            }
            let Some(spec) = aircraft::BUILTIN.iter().copied().find(|s| s.id == rp.aircraft as u32) else { continue };
            if spec.rocket().is_some() || !self.fleet_ready(spec) {
                continue;
            }
            let pup = self.mp_puppets.entry(rp.id).or_insert_with(|| Plane::spawn(spec, 0.0, 0.0, 1000.0, 0.0, 50.0));
            if !std::ptr::eq(pup.spec, spec) {
                *pup = Plane::spawn(spec, 0.0, 0.0, 1000.0, 0.0, 50.0);
            }
            let st = &rp.state;
            (pup.pos, pup.rot, pup.vel) = (rp.pos, rp.rot, rp.vel);
            pup.flaps = st.flaps as f64 / 255.0;
            pup.gear = st.gear as f64 / 255.0;
            pup.gear_down = st.gear > 127;
            pup.throttle = st.throttle as f64 / 255.0;
            pup.stick = DVec3::new(st.pitch as f64, st.yaw as f64, st.roll as f64) / 127.0;
            pup.on_ground = st.flags & mp_proto::F_GROUND != 0;
            // The propeller: idling on the ground, faster with the throttle.
            pup.prop_rate = 75.0 + 200.0 * pup.throttle;
            pup.prop = (pup.prop + pup.prop_rate * dt).rem_euclid(std::f64::consts::TAU * 1000.0);
            pup.t += dt;
            let (model, mesh, cut) = if std::ptr::eq(spec, self.spec) {
                (&self.model, &self.piece_mesh, &self.piece_cut)
            } else {
                let l = self.hangar.iter().find(|l| std::ptr::eq(l.spec, spec)).unwrap();
                (&l.model, &l.piece_mesh, &l.piece_cut)
            };
            // (Room for all of it: never half an aircraft.)
            if objs.len() + model.pieces.len() + 48 > render::MAX_OBJS as usize {
                continue;
            }
            let pose = pup.pose(&model.pieces);
            let base = Mat4::from_rotation_translation(rp.rot.as_quat(), (rp.pos - cam).as_vec3());
            let blur = ((pup.prop_rate - 30.0) / 25.0).clamp(0.0, 1.0) as f32;
            // Its lights (plane.wgsl reads them from the instruments' last row).
            let t = self.time + rp.id as f64 * 0.37;
            let strobe = { let s = t.rem_euclid(1.3); if s < 0.045 || (s > 0.16 && s < 0.2) { 1.0 } else { 0.0 } };
            let beacon = (1.0 - ((t * 1.1).rem_euclid(1.0) - 0.15).abs() * 7.0).max(0.0) as f32;
            let on = |f: u8| (st.flags & f != 0) as u8 as f32;
            let mut params = [[0.0f32; 4]; 6];
            params[5] = [1000.0 * on(mp_proto::F_NAV), strobe * on(mp_proto::F_STROBE), beacon * on(mp_proto::F_BEACON), on(mp_proto::F_LANDING)];
            for (i, p) in model.pieces.iter().enumerate() {
                let hide = match p.vis {
                    airframe::Vis::Always => false,
                    airframe::Vis::SlowProp => blur >= 1.0,
                    airframe::Vis::FastProp => blur <= 0.0,
                    airframe::Vis::Chute => true,
                };
                if hide {
                    continue;
                }
                objs.push(DrawObj { mesh: mesh[i], model: base * pose[i], tint: [blur, 0.0, 0.0, 0.0], glow: [0.0, spec.id as f32, 0.0, 0.0], params, cast: 0b11, glass: p.glass, cut: cut[i], ..DrawObj::DEFAULT });
            }
            full[k] = true;
        }
        self.mp_players = players;
        full
    }

    fn mp_auto(&self) -> bool {
        self.mp_server.trim().is_empty() || self.mp_server.trim().eq_ignore_ascii_case("auto")
    }
    /// The network's server list (read in the background from the first call on).
    fn mp_directory(&mut self) -> &mp::Directory {
        let (src, url) = (self.src.clone(), self.mp_list.clone());
        let cache = paths::config().inspect(|d| {
            let _ = std::fs::create_dir_all(d);
        }).map(|d| d.join("mp_servers.json"));
        self.mp_dir.get_or_insert_with(|| mp::Directory::start(src, url, cache))
    }
    /// A server's name in the list, by its address (else the address itself).
    fn mp_server_name(&self, address: &str) -> String {
        let a = mp::with_port(address);
        self.mp_dir.as_ref().and_then(|d| d.servers().into_iter().find(|s| s.address == a).map(|s| s.name)).unwrap_or_else(|| address.to_string())
    }

    /// The cockpit view's ray through (x, y) window pixels, in the aircraft's
    /// body frame (from the eye, unit length), with the pose and the hotspots
    /// where they are now: in the cockpit view, flying, nothing open.
    fn cockpit_ray(&self, x: f64, y: f64) -> Option<(Vec3, Vec3, Vec<Mat4>, Vec<aircraft::Hotspot>)> {
        if self.mode != Mode::Fly || self.cam_mode != 1 || self.pause_open || self.crashed || self.cockpit_controls.is_empty() {
            return None;
        }
        let (vp, cam) = self.live_view?;
        let s = self.window.inner_size();
        let (w, h) = (s.width.max(1) as f64, s.height.max(1) as f64);
        let ndc = glam::Vec4::new((x / w * 2.0 - 1.0) as f32, (1.0 - y / h * 2.0) as f32, 0.5, 1.0);
        let p = vp.inverse() * ndc;
        let d = (p.truncate() / p.w).as_dvec3().normalize();
        let inv = self.plane.rot.inverse();
        let o = (inv * (cam - self.plane.model_pos())).as_vec3();
        let d = (inv * d).as_vec3();
        let pose = self.plane.pose(&self.model.pieces);
        let hs = self.cockpit_hotspots(&pose);
        Some((o, d, pose, hs))
    }
    /// The cockpit control under the mouse at (x, y) window pixels (an index
    /// into the loaded cockpit controls): in the cockpit view, flying, nothing open.
    fn hotspot_at(&self, x: f64, y: f64) -> Option<usize> {
        let (o, d, pose, hs) = self.cockpit_ray(x, y)?;
        let i = aircraft::pick(&hs, o, d)?;
        let depth = (Vec3::from(hs[i].at) - o).dot(d) - hs[i].r - 0.005;
        (!cockpit::occluded(&self.model.pieces, &pose, &self.pit_blocks, o, d, depth)).then_some(i)
    }
    /// Looking about the cockpit with the pad: the control the middle of the
    /// view is on, if any, and how near the nearest one in sight is (1 on
    /// it, falling to 0 at `AIM_NEAR` off it). None: not aiming with the pad.
    fn pad_aim_at(&self) -> Option<(Option<usize>, f32)> {
        /// how far off a control (radians, past its edge) the aim dot shows
        const AIM_NEAR: f32 = 0.14;
        if !self.pad_aim || self.info_open {
            return None;
        }
        let s = self.window.inner_size();
        let (o, d, pose, hs) = self.cockpit_ray(s.width as f64 * 0.5, s.height as f64 * 0.5)?;
        let on = aircraft::pick(&hs, o, d).filter(|&i| {
            let depth = (Vec3::from(hs[i].at) - o).dot(d) - hs[i].r - 0.005;
            !cockpit::occluded(&self.model.pieces, &pose, &self.pit_blocks, o, d, depth)
        });
        if on.is_some() {
            return Some((on, 1.0));
        }
        // The angle from the middle of the view to each control's edge: the
        // nearest few checked for being in sight (not behind the panel).
        let mut near: Vec<(f32, usize)> = hs.iter().enumerate().filter_map(|(i, h)| {
            let c = Vec3::from(h.at) - o;
            let l = c.length();
            (l > h.r && c.dot(d) > 0.0).then(|| (d.angle_between(c) - (h.r / l).asin(), i))
        }).filter(|&(a, _)| a < AIM_NEAR).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let seen = near.iter().take(4).find(|&&(_, i)| {
            let c = Vec3::from(hs[i].at) - o;
            let l = c.length();
            !cockpit::occluded(&self.model.pieces, &pose, &self.pit_blocks, o, c / l, l - hs[i].r - 0.005)
        });
        Some((None, seen.map_or(0.0, |&(a, _)| 1.0 - (a / AIM_NEAR).clamp(0.0, 1.0))))
    }
    fn hotspot_under_mouse(&self) -> Option<usize> {
        if self.drag || self.lean_drag.is_some() {
            return None;
        }
        self.cursor.and_then(|(x, y)| self.hotspot_at(x, y))
    }
    /// The key an action stands for (its default: what `key` understands).
    fn action_key(id: &str) -> Option<KeyCode> {
        bind::ACTIONS.iter().find(|a| a.id == id).map(|a| a.key)
    }
    /// The left button going down (or up) on a cockpit hotspot: a click does
    /// what the action's key does; a hotspot with a `hold` action waits to
    /// see whether it is a click or held (see `mouse_holds`).
    fn hot_click(&mut self, down: bool) {
        if down {
            let Some(i) = self.hotspot_under_mouse() else { return };
            let h = self.cockpit_controls[i].0;
            if h.hold.is_none() {
                if let Some(k) = h.click.and_then(Self::action_key) {
                    self.key(k);
                } else if let Some(id) = h.click { self.cockpit_action(id); }
            }
            self.hot_press = Some((i, self.real, false));
        } else if let Some((i, _, held)) = self.hot_press.take() {
            let Some(h) = self.cockpit_controls.get(i).map(|e| e.0) else { return };
            if held {
                if let Some(k) = h.hold.and_then(Self::action_key) {
                    self.hot_keys.remove(&k);
                }
            } else if h.hold.is_some() {
                if let Some(k) = h.click.and_then(Self::action_key) {
                    self.key(k);
                }
            }
        }
    }
    /// The mouse wheel over a cockpit hotspot: each notch presses its "up"
    /// or "down" action once and holds it a moment. False: no hotspot there.
    fn hot_wheel(&mut self, d: f64) -> bool {
        let Some(i) = self.hotspot_under_mouse() else { return false };
        let Some((up, down)) = self.cockpit_controls[i].0.wheel else { return false };
        let steps = self.wheel_acc.steps(i, d);
        for _ in 0..steps.unsigned_abs() {
            let id = if steps > 0 { up } else { down };
            if let Some(k) = Self::action_key(id) {
                if let Some(opposite) = Self::action_key(if steps > 0 { down } else { up }) {
                    self.hot_keys.remove(&opposite);
                    self.wheel_hold.retain(|(q, _)| *q != opposite);
                }
                self.key(k);
                self.hot_keys.insert(k);
                let until = self.real + 0.12;
                match self.wheel_hold.iter_mut().find(|(q, _)| *q == k) {
                    Some(e) => e.1 = e.1.max(self.real) + 0.12,
                    None => self.wheel_hold.push((k, until)),
                }
            } else { self.cockpit_action(id); }
        }
        true
    }
    /// What the mouse holds: a hotspot's `hold` action once the button has
    /// been down a moment, and the keys the wheel holds until their time is up.
    fn mouse_holds(&mut self) {
        while let Some(&e) = self.script_clicks.first() {
            if self.real < e.t {
                break;
            }
            self.script_clicks.remove(0);
            if let Some(p) = e.at {
                (self.cursor, self.script_cursor) = (Some(p), Some(p));
            }
            if e.ev >= 50.0 {
                self.hot_wheel(e.ev - 100.0);
            } else {
                self.hot_click(e.ev > 0.5);
            }
        }
        if let Some((i, t0, false)) = self.hot_press {
            if let Some(k) = self.cockpit_controls.get(i).and_then(|e| e.0.hold).and_then(Self::action_key) {
                if self.real - t0 > 0.35 {
                    self.key(k);
                    self.hot_keys.insert(k);
                    self.hot_press = Some((i, t0, true));
                }
            }
        }
        let now = self.real;
        let mut done = Vec::new();
        self.wheel_hold.retain(|&(k, until)| {
            if until > now {
                return true;
            }
            done.push(k);
            false
        });
        for k in done {
            self.hot_keys.remove(&k);
        }
    }
    /// The state a cockpit control is in, for the label beside the mouse.
    fn hot_state(&self, id: &str) -> Option<String> {
        let p = &self.plane;
        let on_off = |b: bool| if b { "ON" } else { "OFF" };
        Some(match id {
            "master" => on_off(p.sys.elec.master).into(),
            "ignition" if self.spec.is_jet() => format!("{}{}", if p.ignition { "RUN" } else { "CUTOFF" }, if p.starter_on || p.cranking { " · START" } else { "" }),
            "ignition" => format!("{}{}", on_off(p.ignition), if p.starter_on || p.cranking { " · START" } else { "" }),
            "fuel_control_l" | "fuel_control_r" | "battery_l" | "battery_r" => {
                let fuel = id.starts_with("fuel");
                let on = p.pair_on(!fuel as usize, id.ends_with("_r") as usize);
                if fuel {
                    format!("{}{}", if on { "RUN" } else { "CUTOFF" }, if p.ignition && (p.starter_on || p.cranking) { " · START" } else { "" })
                } else { on_off(on).into() }
            }
            "starter" => if p.starter_on || p.cranking { "START" } else if p.running { "RUNNING" } else { "OFF" }.into(),
            "speedbrake" if self.spec.chute.is_none() => if p.speedbrake > 0.0 { t!("game.extended") } else { t!("game.retracted") }.into(),
            "ap" => on_off(self.ap.on).into(),
            "ap_hdg" | "ap_hdg_right" => format!("HDG {:03.0}°", self.ap.hdg.rem_euclid(360.0)),
            "ap_alt" | "ap_alt_up" => format!("ALT {:.0} ft", self.ap.alt * 3.28084),
            "ap_nav" | "ap_apr" => {
                let m = if id == "ap_nav" { autopilot::Lat::Nav } else { autopilot::Lat::Apr };
                if !self.ap.on || self.ap.lat != m { "OFF".into() } else if self.ap.nav_cap { "ON".into() } else { t!("game.armed").into() }
            }
            "ap_vs" | "ap_vs_up" => format!("VS {:+.0} ft/min{}", self.ap.vs * 196.85, if self.ap.on && self.ap.vert == autopilot::Vert::Vs { "" } else { " (off)" }),
            "ap_at" | "ap_spd_up" => format!("A/T {} · {:.0} kt", on_off(self.ap.at), self.ap.spd * 1.943_84),
            "parking_brake" => on_off(p.parking_brake).into(),
            "mixture_rich" => format!("{:.0} %", p.mixture * 100.0),
            "throttle_up" => format!("{:.0} %", p.throttle * 100.0),
            "flaps_up" if self.spec.lever.is_some() => self.spec.lever.as_ref()?.notch(p.flap_set).into(),
            "speedbrake" if self.spec.chute.is_some() => if p.chute_spent { "JETTISONED" } else if p.speedbrake > 0.0 { "DEPLOYED" } else { "PACKED" }.into(),
            "flaps_up" => format!("{:.0}°", self.spec.flaps.get(p.flap_set as usize).copied().unwrap_or(0.0)),
            "trim_down" => format!("{:+.1}°", p.trim.to_degrees()),
            "obs_right" => format!("OBS {:03.0}°", self.radios.obs),
            "gear" => if p.gear_down { t!("game.down") } else { t!("game.up") }.into(),
            "prop_up" => format!("{:.0} RPM", 1800.0 + 900.0 * p.propeller),
            "cowl_open" => format!("{:.0} %", p.cowl_flaps * 100.0),
            "landing_lights" => on_off(p.landing_lights).into(),
            "fuel_valve" | "fuel_next" => match p.fuel_selector {
                plane::FuelSelector::Center if std::ptr::eq(self.spec, &aircraft::dr400::SPEC) => "MAIN",
                plane::FuelSelector::Center => "BOTH",
                plane::FuelSelector::Right => "RIGHT",
                plane::FuelSelector::Left => "LEFT",
                plane::FuelSelector::Off => "OFF",
            }.into(),
            "nav_next" => self.radios.nav.as_ref().map(|s| format!("{} {}", s.freq_text(), s.label())).unwrap_or_else(|| "OFF".into()),
            "adf_next" => self.radios.adf.as_ref().map(|s| format!("{} {}", s.freq_text(), s.label())).unwrap_or_else(|| "OFF".into()),
            "baro_qnh" => format!("{:.0} hPa", self.radios.setting(self.wx.qnh)),
            _ => return None,
        })
    }
    /// The cockpit control under the mouse: a ring round it, what it is, how
    /// it is set, and the pointing hand.
    ///
    /// Looking about with the pad it is the middle of the view that points:
    /// a faint dot there once a control is near it, filling in on one, and
    /// beside it the pad buttons that work the control.
    fn hotspot_overlay(&self, ctx: &egui::Context) {
        use egui::{Align2, Color32, FontId};
        let screen = ctx.content_rect();
        if self.mouse_captured {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("cockpit aim dot")));
            let c = screen.center();
            p.circle_filled(c, 2.5, Color32::from_white_alpha(220));
            p.circle_stroke(c, 6.0, egui::Stroke::new(1.0, Color32::from_black_alpha(180)));
        }
        let aim = self.pad_aim_at();
        if let Some((on, near)) = aim {
            if near > 0.0 {
                let painter = ctx.layer_painter(egui::LayerId::background());
                let c = screen.center();
                // (Faint at the edge of the range, firmer as it closes in.)
                let a = 0.35 + 0.45 * near;
                if on.is_some() {
                    painter.circle_filled(c, 5.0, Color32::from_rgba_unmultiplied(255, 210, 90, 220));
                    painter.circle_stroke(c, 5.0, egui::Stroke::new(1.0, Color32::from_black_alpha(140)));
                } else {
                    painter.circle_filled(c, 4.5, Color32::from_white_alpha((a * 255.0) as u8));
                    painter.circle_stroke(c, 4.5, egui::Stroke::new(1.0, Color32::from_black_alpha((a * 160.0) as u8)));
                }
            }
        }
        let Some(i) = (match aim { Some((on, _)) => on, None => self.hotspot_under_mouse() }) else { return };
        let Some((vp, cam)) = self.live_view else { return };
        if aim.is_none() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let h = self.cockpit_hotspots(&self.plane.pose(&self.model.pieces))[i];
        let to_screen = |b: Vec3| -> Option<egui::Pos2> {
            let w = self.plane.model_pos() + self.plane.rot * b.as_dvec3();
            let c = vp * (w - cam).as_vec3().extend(1.0);
            (c.w > 0.0).then(|| egui::pos2(screen.left() + (c.x / c.w * 0.5 + 0.5) * screen.width(), screen.top() + (0.5 - c.y / c.w * 0.5) * screen.height()))
        };
        let at = Vec3::from(h.at);
        let (Some(c), Some(e)) = (to_screen(at), to_screen(at + Vec3::Y * h.r)) else { return };
        let painter = ctx.layer_painter(egui::LayerId::background());
        let ring = Color32::from_rgba_unmultiplied(255, 210, 90, 200);
        painter.circle_stroke(c, (e - c).length().max(6.0), egui::Stroke::new(1.5, ring));
        let label = |id: &'static str| match id {
            "flaps_up" if self.spec.lever.is_some() => t!("game.raise_nose_visor"),
            "flaps_down" if self.spec.lever.is_some() => t!("game.lower_nose_visor"),
            "speedbrake" if self.spec.chute.is_some() => t!("game.drag_chute"),
            _ => bind::ACTIONS.iter().find(|a| a.id == id).map(|a| a.label()).unwrap_or_else(|| aircraft::c172::cabin::action_label(id)),
        };
        if aim.is_some() {
            // The pad: each action with the buttons that do it (none: not on the pad).
            let mut rows: Vec<(String, String)> = Vec::new();
            let mut add = |id: &'static str, extra: &str| rows.push((padmap::spec_of(id), format!("{}{extra}", label(id))));
            if let Some(id) = h.click { add(id, ""); }
            if let Some(id) = h.hold { add(id, &if h.click.is_none() { format!(" ({})", t!("game.hold")) } else { String::new() }); }
            if let Some((up, down)) = h.wheel { add(up, ""); add(down, ""); }
            rows.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
            if let Some(st) = h.click.or(h.wheel.map(|w| w.0)).and_then(|id| self.hot_state(id)) {
                rows.push((String::new(), st));
            }
            let p = ctx.layer_painter(egui::LayerId::background());
            let x0 = screen.center().x + 18.0;
            let y0 = screen.center().y + 16.0;
            let gw = rows.iter().map(|r| if r.0.is_empty() { 0.0 } else { padui::spec_width(&p, &r.0, 18.0) + 6.0 }).fold(0.0, f32::max);
            for (k, (spec, text)) in rows.iter().enumerate() {
                let y = y0 + 22.0 * k as f32;
                if !spec.is_empty() {
                    padui::paint_spec(&p, x0, y, spec, 18.0, Color32::WHITE);
                }
                let pos = egui::pos2(x0 + gw, y);
                p.text(pos + egui::vec2(1.0, 1.0), Align2::LEFT_CENTER, text, FontId::proportional(13.5), Color32::from_black_alpha(200));
                p.text(pos, Align2::LEFT_CENTER, text, FontId::proportional(13.5), Color32::WHITE);
            }
            return;
        }
        let mut lines: Vec<String> = Vec::new();
        if let Some(id) = h.click {
            let hold = h.hold.map(|k| t!("game.hold_2", label(k))).unwrap_or_default();
            lines.push(format!("{}{hold}", label(id)));
        }
        if h.click.is_none() {
            if let Some(id) = h.hold { lines.push(format!("{} ({})", label(id), t!("game.hold"))); }
        }
        if let Some((up, down)) = h.wheel {
            lines.push(format!("{} {} / {}", t!("game.wheel"), label(up), label(down)));
        }
        if let Some(s) = h.click.or(h.wheel.map(|w| w.0)).and_then(|id| self.hot_state(id)) {
            lines.push(s);
        }
        let mouse = self.cursor.map(|(x, y)| egui::pos2(x as f32 / ctx.pixels_per_point(), y as f32 / ctx.pixels_per_point())).unwrap_or(c);
        // (On the right of the screen the label goes left of the mouse, so it stays on it.)
        let left = mouse.x > screen.center().x;
        let (align, dx) = if left { (Align2::RIGHT_TOP, -16.0) } else { (Align2::LEFT_TOP, 16.0) };
        for (k, s) in lines.iter().enumerate() {
            let pos = mouse + egui::vec2(dx, 6.0 + 16.0 * k as f32);
            painter.text(pos + egui::vec2(1.0, 1.0), align, s, FontId::proportional(13.5), Color32::from_black_alpha(200));
            painter.text(pos, align, s, FontId::proportional(13.5), Color32::WHITE);
        }
    }

    fn controls(&mut self, dt: f64) -> Controls {
        self.mouse_holds();
        let k = |c: KeyCode| self.keys.contains(&c) || self.hot_keys.contains(&c);
        let ax = |pos: bool, neg: bool| (pos as i32 - neg as i32) as f64;
        let mut c = Controls {
            pitch: ax(k(KeyCode::KeyS) || k(KeyCode::ArrowDown), k(KeyCode::KeyW) || k(KeyCode::ArrowUp)),
            roll: ax(k(KeyCode::KeyD) || k(KeyCode::ArrowRight), k(KeyCode::KeyA) || k(KeyCode::ArrowLeft)),
            yaw: ax(k(KeyCode::KeyE), k(KeyCode::KeyQ)),
            throttle: ax(k(KeyCode::ShiftLeft) || k(KeyCode::ShiftRight), k(KeyCode::ControlLeft) || k(KeyCode::ControlRight)),
            brake: k(KeyCode::KeyB),
            brake_left: if self.hot_press.is_some_and(|(i, _, _)| self.cockpit_controls[i].0.hold == Some("brake_left")) { 1.0 } else { 0.0 },
            brake_right: if self.hot_press.is_some_and(|(i, _, _)| self.cockpit_controls[i].0.hold == Some("brake_right")) { 1.0 } else { 0.0 },
            // (The game's own boost is arcade mode's; real afterburners always work.)
            boost: k(KeyCode::Space) && (self.arcade || self.spec.real_boost()),
            reverse: k(KeyCode::KeyZ),
            throttle_set: None,
            starter: k(KeyCode::KeyO),
        };
        let mix = ax(k(KeyCode::PageUp), k(KeyCode::PageDown));
        if mix != 0.0 && !self.spec.is_jet() {
            self.plane.mixture = (self.plane.mixture + mix * 0.5 * dt).clamp(0.0, 1.0);
        }
        let obs = ax(k(KeyCode::BracketRight), k(KeyCode::BracketLeft));
        if obs != 0.0 {
            self.radios.obs = (self.radios.obs + obs * 20.0 * dt).rem_euclid(360.0);
        }
        let trim = ax(k(KeyCode::Numpad1), k(KeyCode::Numpad7));
        if trim != 0.0 && self.mode == Mode::Fly && !self.pause_open && !self.crashed {
            self.plane.trim = (self.plane.trim + trim * 0.035 * dt).clamp(-0.05, 0.24);
        }
        self.gamepad(dt, &mut c);
        self.joystick(&mut c);
        self.autopilot(dt, &mut c);
        c.brake |= self.plane.parking_brake;
        if let Some(t) = self.crash_at {
            if self.real > t && !self.crashed {
                c.pitch = -1.0;
                c.throttle = 1.0;
            }
        }
        if self.boost_at.is_some_and(|t| self.real > t) {
            c.throttle = 1.0;
            c.boost = true;
        }
        if !self.plane.hold && self.engines.is_some() {
            self.plane.lit = self.engines.take().unwrap_or(0);
        }
        if self.stage_at.is_some_and(|t| self.real > t) {
            self.stage_at = None;
            self.plane.stage_sep();
        }
        c
    }

    /// On foot: what the keyboard and pad ask the character to do.
    fn ground_key_down(&self, ctx: bind::Context, id: &str) -> bool {
        bind::action_in(ctx, id)
            .and_then(|a| self.binds.key_of(ctx, a))
            .is_some_and(|key| self.keys.contains(&key) || self.hot_keys.contains(&key))
    }

    fn foot_key_down(&self, id: &str) -> bool {
        self.ground_key_down(bind::Context::Foot, id)
    }

    fn foot_controls(&self) -> character::CharacterControls {
        let c = self.free_controls();
        if self.shooter_mode() {
            return self.shooter_controls(c);
        }
        c
    }

    fn free_controls(&self) -> character::CharacterControls {
        let k = |id: &str| self.foot_key_down(id);
        // The pad's left stick walks: pushed forward (the flight axis reads
        // nose down) is forward, and right is right.
        let sprint = k("sprint") || self.pad_ground_sprint;
        let jump = k("jump") || self.pad_jump;
        if !padui::active() {
            // The keyboard steers the body, and the camera stays behind it
            // (the camera code follows `character.yaw`): W walks on, A and D
            // turn, S backs up at a walk without turning round.
            let (fwd, back) = (k("move_forward"), k("move_back"));
            let forward = if fwd { 1.0 } else if back { -0.4 } else { 0.0 };
            let turn = (k("move_right") as i32 - k("move_left") as i32) as f64;
            return character::CharacterControls { forward, right: 0.0, sprint: sprint && fwd, jump, heading: None, turn, hold_facing: back && !fwd };
        }
        let forward = (k("move_forward") as i32 - k("move_back") as i32) as f64 - self.pad.pitch;
        let right = (k("move_right") as i32 - k("move_left") as i32) as f64 + self.pad.roll;
        character::CharacterControls {
            forward: forward.clamp(-1.0, 1.0),
            right: right.clamp(-1.0, 1.0),
            sprint,
            jump,
            // (The camera's bearing points the way forward with the pad.)
            heading: Some(self.cam_yaw),
            ..Default::default()
        }
    }

    /// Behind the wheel: what the keyboard and pad ask the car to do.
    fn car_controls(&self) -> vehicle::VehicleControls {
        let k = |id: &str| self.ground_key_down(bind::Context::Car, id);
        let throttle = k("car_throttle") || self.pad_car_throttle;
        let brake = k("car_brake") || self.pad_car_brake;
        let steer = (k("car_steer_right") as i32 - k("car_steer_left") as i32) as f64 + self.pad.roll;
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        vehicle::VehicleControls { throttle: on(throttle), brake: on(brake), steer: steer.clamp(-1.0, 1.0), handbrake: k("car_handbrake") || self.pad_car_handbrake }
    }

    /// The weather's effect on the surfaces under the player on foot.
    fn ground_weather(&self) -> surface::SurfaceWeather {
        let wet = self.wx.rain.clamp(0.0, 1.0);
        // A forced snow cover is the only snow the run knows without the
        // date and place; the automatic cover is visual in this phase.
        let snow = if self.snow == snow::Mode::Always { 1.0 } else { 0.0 };
        surface::SurfaceWeather { wet, snow, ice: 0.0 }
    }

    /// Advance the character on foot and show what happened.
    fn step_walk(&mut self, dt: f64) {
        let c = self.foot_controls();
        let wx = self.ground_weather();
        let s = self.character.step(dt, &c, &self.world, &wx);
        self.pad_jump = false;
        // Footsteps: one sound per step, placed at the body and timed by the
        // stride phase in the character (surface class included).
        if !s.footsteps.is_empty() {
            if let Some(a) = &self.audio {
                let right = self.audio_right(self.cam_pos);
                let (gain, pan) = audio::emitter_gain_pan(self.cam_pos, right, self.character.pos);
                for surface in &s.footsteps {
                    if self.character.swimming {
                        a.event(audio::Event::Stroke { gain, pan });
                    } else {
                        a.event(audio::Event::Footstep { surface: *surface, gain, pan });
                    }
                }
            }
        }
        // In and out of the water.
        if s.entered_water && s.water.is_none() {
            if let Some(a) = &self.audio {
                a.event(audio::Event::Splash(0.6));
            }
            self.status = t!("ground.swimming").into();
            self.status_until = self.real + 3.0;
        }
        if s.left_water {
            self.status = t!("ground.out_of_water").into();
            self.status_until = self.real + 2.0;
        }
        // Traffic is solid: a car that runs into the body knocks it away, hurts
        // it, and brakes for a few seconds afterwards.
        let mut traffic = Vec::new();
        self.world.traffic_bodies_near(self.character.pos, 4.0, &mut traffic);
        self.wreck_bodies(self.character.pos, 4.0, &mut traffic);
        self.police_bodies(self.character.pos, 4.0, &mut traffic);
        let hit = self.character.hit_traffic(&traffic);
        if let Some(hit) = hit {
            self.world.brake_traffic(&hit.body);
            // Drained here by the HUD and the screen flash.
            self.flash.push((t!("ground.hit_by_car", hit.damage), self.real));
            self.status = t!("ground.hit_by_car", hit.damage).into();
            self.status_until = self.real + 2.5;
            if let Some(a) = &self.audio {
                a.event(audio::Event::Crash((hit.speed / 12.0).clamp(0.3, 1.2) as f32));
            }
        }
        if s.car_roll_started {
            if let Some(a) = &self.audio {
                a.event(audio::Event::Bump(0.8));
                a.event(audio::Event::Scrape(0.9));
            }
        }
        if self.car_bailout_restore_view && self.character.car_bailout.is_none() {
            self.ground_first_person = true;
            self.car_bailout_restore_view = false;
        }
        if s.died {
            self.status = t!("ground.you_died_respawning").into();
            self.status_until = self.real + 5.0;
            self.wasted();
        } else if s.damage > 0.0 && s.landed.is_some() {
            self.status = t!("ground.hard_landing", s.damage).into();
            self.status_until = self.real + 2.5;
        }
    }

    /// Advance the car, keep the character with it, and show what happened.
    fn step_drive(&mut self, dt: f64) {
        let c = self.car_controls();
        let wx = self.ground_weather();
        let Some(v) = self.vehicle.as_mut() else {
            self.mode = Mode::Walk;
            return;
        };
        let mut traffic = Vec::new();
        self.world.traffic_bodies_near(v.pos, 24.0, &mut traffic);
        let near = v.pos;
        self.wreck_bodies(near, 24.0, &mut traffic);
        self.police_bodies(near, 24.0, &mut traffic);
        let Some(v) = self.vehicle.as_mut() else { return };
        let was_water = v.water;
        let s = v.step(dt, &c, &self.world, &wx, &traffic);
        let (pos, yaw, speed, water) = (s.pos, s.yaw, s.speed, s.water);
        // A hit on a traffic car shoves it with the impulse the player's physics
        // worked out, so the other car moves too.
        for hit in &s.traffic_hits {
            if hit.body.kind == world::TrafficKind::Police {
                self.rammed_police(hit.body.index as u32, hit.speed, hit.velocity, hit.shove);
            } else {
                self.world.hit_traffic(&hit.body, hit.speed, hit.shove, hit.velocity);
            }
        }
        let impact = s.impacts.iter().map(|i| i.speed).fold(0.0, f64::max);
        let skid = c.handbrake && speed.abs() > 4.0 && self.real - self.last_skid > 0.55;
        if skid {
            self.last_skid = self.real;
        }
        if let Some(a) = &self.audio {
            for hit in &s.traffic_hits {
                if hit.notify && hit.speed > vehicle::SAFE_IMPACT {
                    a.event(audio::Event::Crash((hit.speed / 9.0).clamp(0.3, 2.0) as f32));
                }
            }
            if !s.traffic_hits.iter().any(|h| h.notify) && impact > vehicle::SAFE_IMPACT {
                a.event(audio::Event::Crash((impact / 12.0).clamp(0.4, 2.0) as f32));
            }
            if water && !was_water {
                a.event(audio::Event::Splash(1.2));
            }
            if skid {
                a.event(audio::Event::Scrape((speed.abs() / 20.0).clamp(0.2, 1.2) as f32));
            }
        }
        self.character.pos = pos;
        self.character.yaw = yaw;
        self.character.vel = DVec3::ZERO;
        self.character.grounded = true;
        self.character.last_safe = pos;
        if s.traffic_hits.iter().any(|h| h.notify && h.speed > vehicle::SAFE_IMPACT) {
            self.flash.push((t!("ground.traffic_collision").to_string(), self.real));
            self.status = t!("ground.traffic_collision").into();
            self.status_until = self.real + 2.0;
        } else if impact > vehicle::SAFE_IMPACT {
            self.flash.push((t!("ground.collision").to_string(), self.real));
            self.status = t!("ground.collision").into();
            self.status_until = self.real + 2.0;
        } else if water && !was_water {
            self.status = t!("ground.water_stall").into();
            self.status_until = self.real + 4.0;
        }
        // A car in the water does not float for long: once it has nearly
        // stopped, the driver climbs out and swims.
        if self.vehicle.as_ref().is_some_and(|v| v.water && v.sunk > 1.2 && v.vel.length() < 2.5) {
            self.exit_car();
            self.status = t!("ground.water_stall").into();
            self.status_until = self.real + 4.0;
        }
    }

    /// The controls of an aircraft nobody is flying: the engine at idle and a
    /// gentle bank away from the player, so it goes down clear of them.
    fn unmanned_controls(&mut self, h: f64) -> plane::Controls {
        self.unmanned_t += h;
        let bank = if self.unmanned_t < 50.0 { 0.22 * self.unmanned_dir } else { 0.0 };
        plane::Controls { pitch: -0.03, roll: bank, throttle: 0.0, throttle_set: Some(0.0), ..Default::default() }
    }

    /// Advance whatever the player is in on the ground: the car or the feet.
    /// A car left at speed carries on on its own while the player is on foot.
    fn step_ground(&mut self, dt: f64) {
        self.step_carjack_script();
        if self.mode == Mode::Drive {
            self.step_drive(dt);
        } else {
            self.step_unmanned_car(dt);
            self.step_walk(dt);
        }
    }

    /// A car the player left while moving keeps its momentum: no driver, no
    /// throttle or brake, the normal car physics and traffic collisions, until
    /// friction or a wall stops it.
    fn step_unmanned_car(&mut self, dt: f64) {
        let Some(mut v) = self.last_car.take() else { return };
        // A car left in the water fills, settles lower and goes down.
        if v.water && v.vel.length() < 2.5 {
            v.sunk += dt;
            if v.sunk > 2.0 {
                let up = v.pos.normalize();
                v.pos -= up * (dt * 0.3);
                v.vel = DVec3::ZERO;
            }
            if v.sunk < 10.0 {
                self.last_car = Some(v);
            }
            return;
        }
        if v.speed().abs() < 0.05 && v.grounded {
            self.last_car = Some(v);
            return;
        }
        let mut traffic = Vec::new();
        self.world.traffic_bodies_near(v.pos, 24.0, &mut traffic);
        let s = v.step(dt, &vehicle::VehicleControls::default(), &self.world, &self.ground_weather(), &traffic);
        for hit in &s.traffic_hits {
            self.world.hit_traffic(&hit.body, hit.speed, hit.shove, hit.velocity);
        }
        self.last_car = Some(v);
    }

    /// An Xbox-style gamepad. Its flying layout can be moved about in
    /// Settings › Controls › Gamepad (padmap.rs); it starts as Microsoft
    /// Flight Simulator (2020) sets one up by default:
    ///
    /// | input | does |
    /// |---|---|
    /// | left stick | pitch and roll |
    /// | LT / RT | rudder left / right |
    /// | A / B (hold) | throttle up / down |
    /// | X (hold) | wheel brakes |
    /// | Y + B | parking brake on / off |
    /// | Y + d-pad up / down | elevator trim nose down / up |
    /// | LB / RB | flaps up / down a notch |
    /// | left stick click | landing gear |
    /// | right stick | look around |
    /// | right stick click | reset the view |
    /// | d-pad | quick views: ahead, panel, left, right |
    /// | View | cockpit / chase camera |
    /// | Menu | pause menu |
    /// | Y + View | flight panel |
    ///
    /// Y with another button reaches what the layout above leaves out:
    ///
    /// | input | does |
    /// |---|---|
    /// | Y + A (hold) | afterburner / boost |
    /// | Y + X (hold) | thrust reversers |
    /// | Y + LB | speedbrake |
    /// | Y + RB | autopilot on / off (a rocket: the ship lands itself) |
    /// | Y + left stick click | start / stop the engine |
    /// | Y + right stick click | hide / show the HUD |
    /// | Y + Menu | canopy open / shut |
    /// | Y + d-pad left / right | master arm, lock a target (a rocket: which engines burn, drop the booster) |
    /// | Y alone, let go | get out of the aircraft |
    /// | Y + RT | fire at a locked target |
    ///
    /// Those are the defaults; the menu buttons below are fixed, and so is
    /// Menu (pause) and A after a crash.
    ///
    /// In the menus the d-pad (and the left stick, off the globe) moves, A
    /// presses, B steps back and the right stick scrolls; the flight panel
    /// takes the d-pad, A, B, the bumpers and the right stick while it is
    /// open. A skips the loading screen, and after a crash starts again.
    fn gamepad(&mut self, dt: f64, c: &mut Controls) {
        use gilrs::{Axis, Button, EventType};
        padmap::publish(&self.binds.pad);
        let Some(g) = self.gilrs.as_mut() else { return };
        let (mut pressed, mut released, mut relayout) = (Vec::new(), Vec::new(), false);
        // A joystick capture (Settings › Controls › Buttons, Axes) takes every device but the pads.
        let stick_capture = self.binds.capture.as_ref().is_some_and(|c| !c.from_pad() && !matches!(c, bind::Capture::Key(_)));
        while let Some(ev) = g.next_event() {
            // Every device's axes and buttons go to the bindings (joysticks,
            // pedals, throttles); one with something bound is not the gamepad.
            // A pad gilrs knows the layout of is left out unless it has been
            // bound already, so binding a joystick button cannot take it by mistake.
            let (uuid, name, pad_like) = {
                let p = g.gamepad(ev.id);
                (p.uuid(), p.name().to_string(), p.mapping_source() == gilrs::MappingSource::SdlMappings)
            };
            let bound = self.binds.uses(&uuid);
            if bound || !pad_like {
                match ev.event {
                    EventType::AxisChanged(_, v, code) => self.binds.axis_event(uuid, &name, code.into_u32(), v),
                    EventType::ButtonPressed(_, code) => self.binds.button_event(uuid, &name, code.into_u32(), true),
                    EventType::ButtonReleased(_, code) => self.binds.button_event(uuid, &name, code.into_u32(), false),
                    _ => {}
                }
            }
            if bound || (stick_capture && !pad_like) {
                continue;
            }
            match ev.event {
                EventType::Connected => relayout = true,
                EventType::ButtonPressed(b, _) => {
                    self.pad_id = Some(ev.id);
                    pressed.push(b);
                }
                EventType::ButtonReleased(b, _) => released.push(b),
                EventType::AxisChanged(..) | EventType::ButtonChanged(..) => {
                    if self.pad_id.is_none() {
                        self.pad_id = Some(ev.id);
                    }
                }
                EventType::Disconnected if self.pad_id == Some(ev.id) => self.pad_id = None,
                _ => {}
            }
        }
        // A device a preset knows by name, seen for the first time: put it on.
        let seen: Vec<(bind::Uuid, String)> = g.gamepads().map(|(_, p)| (p.uuid(), p.name().to_string())).collect();
        for (uuid, name) in seen {
            if let Some(p) = self.binds.auto_preset(uuid, &name) {
                self.status = t!("game.preset_applied_see_bindings", name, p);
                self.status_until = self.real + 8.0;
            }
        }
        // A pad plugged in that gilrs has no layout for: open it again with one.
        let unfixed: Vec<[u8; 16]> = g.gamepads().filter(|(_, p)| needs_xbox_layout(p) && !self.pad_fixed.contains(&p.uuid())).map(|(_, p)| p.uuid()).collect();
        if relayout && !unfixed.is_empty() {
            self.pad_fixed.extend(unfixed);
            self.gilrs = open_gamepads();
            self.pad_id = None;
            return;
        }
        let binds = &self.binds;
        let free = |p: &gilrs::Gamepad| !binds.uses(&p.uuid());
        let id = self.pad_id.filter(|id| g.connected_gamepad(*id).is_some_and(|p| free(&p))).or_else(|| g.gamepads().find(|(_, p)| free(p)).map(|(id, _)| id));
        let Some(pad) = id.and_then(|id| g.connected_gamepad(id)) else {
            self.pad = Controls::default();
            self.pad_live = None;
            padui::use_keyboard();
            self.pad_aim = false;
            self.pad_rep = None;
            self.pad_car_throttle = false;
            self.pad_car_brake = false;
            self.pad_car_handbrake = false;
            self.pad_ground_sprint = false;
            (self.pad_y, self.pad_y_combo) = (false, false);
            self.pad_release_all();
            if self.binds.capture.as_ref().is_some_and(|c| c.from_pad()) {
                self.binds.capture = None;
            }
            return;
        };
        // Hints follow the last device touched: a pad only takes them over
        // when a button is pressed or a stick or trigger is moved.
        let live = pad_live(&pad);
        self.pad_live = Some(live);
        let pad_moved = live.ls.iter().chain(live.rs.iter()).any(|v| v.abs() > 0.2) || live.lt > 0.15 || live.rt > 0.15;
        if !pressed.is_empty() || pad_moved {
            padui::use_pad();
        }
        // Binding from the pad (Settings › Controls › Gamepad): its buttons
        // and sticks go to that alone.
        if let Some(cap) = self.binds.capture.clone().filter(|c| c.from_pad()) {
            use padmap::{Caught, PadBtn};
            let trig = |b: Button, z: Axis| match (pad.button_data(b), pad.axis_data(z)) {
                (Some(d), _) => d.value(),
                (None, Some(a)) => ((a.value() + 1.0) * 0.5).clamp(0.0, 1.0),
                _ => 0.0,
            };
            let sticks = [pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY), pad.value(Axis::RightStickX), pad.value(Axis::RightStickY), trig(Button::RightTrigger2, Axis::RightZ) - trig(Button::LeftTrigger2, Axis::LeftZ)];
            let y_held = pad.is_pressed(Button::North);
            let now = self.real;
            let c = &mut self.binds.pad_catch;
            let mut got = Caught::Wait;
            let evs = pressed.iter().map(|b| (*b, true)).chain(released.iter().map(|b| (*b, false)));
            for (b, down) in evs {
                if let Some(pb) = PadBtn::from_gilrs(b) {
                    match c.button(pb, down, y_held || (down && pb == PadBtn::Y), now) {
                        Caught::Wait => {}
                        r => got = r,
                    }
                }
            }
            if got == Caught::Wait {
                got = c.tick(now);
            }
            if let (Caught::Wait, bind::Capture::PadAxis(_)) = (&got, &cap) {
                got = c.sticks(sticks);
            }
            let lost = match (got, cap) {
                (Caught::Wait, _) => None,
                (Caught::Cancel, _) => Some(Vec::new()),
                (Caught::Refused(_), _) => {
                    self.pad_note = (t!("game.menu_pauses_it_cannot_be").into(), self.real + 6.0);
                    None
                }
                (Caught::Button(ch), bind::Capture::Pad(id)) => Some(self.binds.pad.set(id, ch)),
                (Caught::Axis(src), bind::Capture::PadAxis(a)) => Some(self.binds.pad.set_axis(a, Some(src))),
                // (a stick moved while waiting for a button, or the other way round)
                _ => None,
            };
            if let Some(lost) = lost {
                self.binds.capture = None;
                if !lost.is_empty() {
                    self.pad_note = (t!("game.no_longer_bound", lost.join(", ")), self.real + 8.0);
                }
            }
            self.pad = Controls::default();
            self.pad_rep = None;
            (self.pad_y, self.pad_y_combo) = (false, false);
            padui::set_scroll(0.0);
            return;
        }
        // Where the pad's buttons go: the globe, the pause menu, the flight
        // panel (which then has the d-pad, A, B and the bumpers), or the aircraft.
        let nav = if self.mode == Mode::Menu {
            Nav::Globe
        } else if self.pause_open {
            Nav::Pause
        } else if self.info_open || self.radial.open {
            Nav::Panel
        } else {
            Nav::Off
        };
        // Each thumbstick's dead zone (Settings › Controls › Gamepad), the rest
        // of the travel rescaled so there is no step out of it.
        let pm = &self.binds.pad;
        let (dl, dr, dtrig) = (pm.dead(padmap::Thumb::Left), pm.dead(padmap::Thumb::Right), pm.dead(padmap::Thumb::Triggers));
        let dzl = |v: f32| padmap::centred(v as f64, dl);
        let dzr = |v: f32| padmap::centred(v as f64, dr);
        let dz = |s: padmap::Stick, v: f32| if s.thumb() == padmap::Thumb::Left { dzl(v) } else { dzr(v) };
        // The analogue triggers; on a pad left without a layout they come through as
        // bare Z axes, -1 at rest to +1 squeezed.
        let trig = |b: Button, z: Axis| match (pad.button_data(b), pad.axis_data(z)) {
            (Some(d), _) => d.value() as f64,
            (None, Some(a)) => ((a.value() as f64 + 1.0) * 0.5).clamp(0.0, 1.0),
            _ => 0.0,
        };
        let trig_dz = |b: Button, z: Axis| padmap::one_ended(trig(b, z), dtrig);
        let modifier = pad.is_pressed(Button::North);
        let flying = self.mode == Mode::Fly && !self.pause_open;
        // The globe itself is only on the start screen's Fly page; the main
        // menu, aircraft and settings pages cover it.
        let globe = nav == Nav::Globe && self.menu.screen == menu::Screen::Fly;
        // The flying axes, wherever Settings › Controls › Gamepad has put them.
        let map = &self.binds.pad;
        let stick = |s: padmap::Stick| match s {
            padmap::Stick::LX => dz(s, pad.value(Axis::LeftStickX)),
            padmap::Stick::LY => dz(s, pad.value(Axis::LeftStickY)),
            padmap::Stick::RX => dz(s, pad.value(Axis::RightStickX)),
            padmap::Stick::RY => dz(s, pad.value(Axis::RightStickY)),
            padmap::Stick::Trig => (trig_dz(Button::RightTrigger2, Axis::RightZ) - trig_dz(Button::LeftTrigger2, Axis::LeftZ)).clamp(-1.0, 1.0),
        };
        let axis = |a: padmap::PadAxis| map.axis(a).map(|s| stick(s.stick) * s.sign as f64).unwrap_or(0.0);
        self.pad = Controls { pitch: axis(padmap::PadAxis::Pitch), roll: axis(padmap::PadAxis::Roll), yaw: axis(padmap::PadAxis::Rudder), throttle: axis(padmap::PadAxis::Throttle), ..Controls::default() };
        let (look_x, look_y) = (axis(padmap::PadAxis::LookX), axis(padmap::PadAxis::LookY));
        // The buttons held now, for the flying actions held with them.
        let down: Vec<padmap::PadBtn> = padmap::PadBtn::ALL.into_iter().filter(|b| pad.is_pressed(b.gilrs())).collect();
        let ry = dzr(pad.value(Axis::RightStickY));
        let right = (pad.value(Axis::RightStickX), pad.value(Axis::RightStickY));

        // Moving about the menus: the d-pad (and the left stick too, except
        // where it turns the globe or flies), repeating while held.
        let dirs = [(Button::DPadUp, egui::Key::ArrowUp), (Button::DPadDown, egui::Key::ArrowDown), (Button::DPadLeft, egui::Key::ArrowLeft), (Button::DPadRight, egui::Key::ArrowRight)];
        let mut held = dirs.iter().find(|(b, _)| pad.is_pressed(*b)).map(|d| d.1);
        let (lx, ly) = (pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY));
        let stick_nav = nav == Nav::Pause || (nav == Nav::Globe && !globe);
        if held.is_none() && stick_nav && lx.abs().max(ly.abs()) > 0.6 {
            held = Some(if ly.abs() > lx.abs() { if ly > 0.0 { egui::Key::ArrowUp } else { egui::Key::ArrowDown } } else if lx > 0.0 { egui::Key::ArrowRight } else { egui::Key::ArrowLeft });
        }
        let tap = pressed.iter().find_map(|b| dirs.iter().find(|d| d.0 == *b).map(|d| d.1));
        let zoom = trig(Button::RightTrigger2, Axis::RightZ) - trig(Button::LeftTrigger2, Axis::LeftZ);
        let mut nav_keys = Vec::new();
        if nav == Nav::Off {
            self.pad_rep = None;
        } else {
            match (held, self.pad_rep) {
                (Some(k), Some((pk, t))) if pk == k => {
                    if self.real >= t {
                        nav_keys.push(k);
                        self.pad_rep = Some((k, (t + 0.085).max(self.real)));
                    }
                }
                (Some(k), _) => {
                    nav_keys.push(k);
                    self.pad_rep = Some((k, self.real + 0.4));
                }
                (None, _) => {
                    self.pad_rep = None;
                    nav_keys.extend(tap);
                }
            }
        }
        for k in nav_keys {
            if self.radial.open {
                // The flight menu is a ring: the d-pad goes round it.
                let n = flightui::RADIAL_N;
                let back = matches!(k, egui::Key::ArrowLeft | egui::Key::ArrowUp);
                self.radial.pad = Some(match self.radial.pad {
                    None => 0,
                    Some(i) if back => (i + n - 1) % n,
                    Some(i) => (i + 1) % n,
                });
            } else {
                self.pad_key(k);
            }
        }
        // The right stick points straight at a flight menu item.
        if self.radial.open {
            let (rx, ry) = right;
            if rx.hypot(ry) > 0.5 {
                let n = flightui::RADIAL_N;
                let step = std::f32::consts::TAU / n as f32;
                // Clockwise from the top, as the ring is laid out.
                let a = rx.atan2(ry).rem_euclid(std::f32::consts::TAU);
                self.radial.pad = Some((a / step).round() as usize % n);
            }
        }
        // The right stick scrolls the menus and the flight panel: squared,
        // for slow reading near the centre, fast at full tilt.
        padui::set_scroll(if nav == Nav::Off { 0.0 } else { (ry * ry.abs() * 1600.0 * dt) as f32 });
        if globe {
            // Left stick turns the globe (squared, for a fine touch), the triggers zoom.
            let h = self.window.inner_size().height.max(1) as f64;
            let sq = |v: f64| v * v.abs();
            let (sx, sy) = (sq(dzl(lx)), sq(dzl(ly)));
            if sx != 0.0 || sy != 0.0 {
                let k = 0.8 * h * dt;
                self.menu.drag(-sx * k, sy * k, h, 60f64.to_radians());
            }
            if zoom.abs() > 0.05 {
                self.menu.zoom(zoom * 5.0 * dt);
            }
        }

        c.pitch = (c.pitch + self.pad.pitch).clamp(-1.0, 1.0);
        c.roll = (c.roll + self.pad.roll).clamp(-1.0, 1.0);
        c.yaw = (c.yaw + self.pad.yaw).clamp(-1.0, 1.0);
        c.throttle = (c.throttle + self.pad.throttle).clamp(-1.0, 1.0);

        // (With the flight panel open the right stick scrolls it instead.)
        // On the ground the pad's buttons work: Y gets into a car or an
        // aircraft on foot and out of a car (padmap::FOOT_LAYOUT/CAR_LAYOUT);
        // in flight Y alone gets out of the aircraft (a Y + button chord does
        // its own action instead).
        let mut y_on_ground = false;
        if self.mode.ground() && nav == Nav::Off && !self.pause_open {
            // On foot the right stick turns the head, the same way round as
            // the mouse: right swings the view right.
            let rate = 2.2 * self.look_sens * dt;
            self.cam_yaw = (self.cam_yaw + look_x * rate).rem_euclid(std::f64::consts::TAU);
            self.cam_pitch = (self.cam_pitch + look_y * rate * 0.8).clamp(-1.35, 1.35);
            // The pad's on-foot buttons (padmap::FOOT_LAYOUT): RB sprints, A
            // jumps, Y gets in and R3 swaps the camera. In a car (padmap::
            // CAR_LAYOUT) the left stick steers, A accelerates, X brakes and
            // reverses, RB is the handbrake, Y gets out, R3 swaps the view and
            // L3 sounds the horn and LB switches the headlights.
            use padmap::PadBtn;
            if self.mode == Mode::Drive {
                self.pad_car_throttle = down.contains(&PadBtn::A);
                self.pad_car_brake = down.contains(&PadBtn::X);
                self.pad_car_handbrake = down.contains(&PadBtn::RB);
                self.pad_ground_sprint = false;
                if pressed.contains(&PadBtn::Y.gilrs()) {
                    y_on_ground = true;
                    self.interact();
                }
                if pressed.contains(&PadBtn::R3.gilrs()) {
                    self.toggle_ground_view();
                }
                if pressed.contains(&PadBtn::L3.gilrs()) {
                    self.honk();
                }
                if pressed.contains(&PadBtn::LB.gilrs()) {
                    self.toggle_car_lights();
                }
            } else {
                self.pad_car_throttle = false;
                self.pad_car_brake = false;
                self.pad_car_handbrake = false;
                self.pad_ground_sprint = down.contains(&PadBtn::RB);
                // The weapons (padmap::FOOT_LAYOUT): RT fires, LT aims, X
                // takes the next weapon and B reloads.
                self.arms.pad_fire = down.contains(&PadBtn::RT);
                self.arms.pad_aim = down.contains(&PadBtn::LT);
                if pressed.contains(&PadBtn::X.gilrs()) {
                    self.cycle_weapon(true);
                }
                if pressed.contains(&PadBtn::B.gilrs()) {
                    self.reload_weapon();
                }
                if pressed.contains(&PadBtn::A.gilrs()) {
                    self.pad_jump = true;
                }
                if pressed.contains(&PadBtn::Y.gilrs()) {
                    y_on_ground = true;
                    self.interact();
                }
                if pressed.contains(&PadBtn::R3.gilrs()) {
                    self.toggle_ground_view();
                }
            }
        } else if self.mode.ground() {
            self.pad_ground_sprint = false;
            self.pad_car_throttle = false;
            self.pad_car_brake = false;
            self.pad_car_handbrake = false;
        } else if self.mode == Mode::Fall && nav == Nav::Off && !self.pause_open {
            self.pad_ground_sprint = false;
            self.pad_car_throttle = false;
            self.pad_car_brake = false;
            self.pad_car_handbrake = false;
            let rate = 2.2 * self.look_sens * dt;
            self.cam_yaw = (self.cam_yaw + look_x * rate).rem_euclid(std::f64::consts::TAU);
            self.cam_pitch = (self.cam_pitch + look_y * rate * 0.8).clamp(-1.35, 0.6);
            // A (jump on foot) or Y alone opens the parachute.
            if pressed.contains(&Button::South) || pressed.contains(&Button::North) {
                self.pad_jump = true;
            }
            if pressed.contains(&padmap::PadBtn::R3.gilrs()) {
                self.toggle_ground_view();
            }
        }
        if flying && nav != Nav::Panel && self.cam_mode != settings::TAIL_VIEW {
            // Right stick: look around, as fast as a quick head turn at full deflection.
            // Pushed right the view swings right, in the cockpit and outside.
            let (sx, sy) = self.look_signs();
            let rate = 2.2 * self.look_sens * dt;
            let side = if self.cam_mode == 1 { 1.0 } else { -1.0 };
            self.cam_yaw += look_x * rate * side * sx;
            self.cam_pitch = (self.cam_pitch - look_y * rate * 0.8 * sy).clamp(-1.2, 1.4);
        }
        // Looking or flying with the pad: the middle of the view aims at the cockpit's controls.
        if look_x != 0.0 || look_y != 0.0 || self.pad.pitch != 0.0 || self.pad.roll != 0.0 || !pressed.is_empty() {
            self.pad_aim = true;
        }

        // Y held before this frame, or pressed in it: what the buttons pressed now mean.
        let y_now = self.pad_y || pressed.contains(&Button::North);
        for &b in &pressed {
            self.pad_button(nav, b, modifier);
        }
        self.pad_fly_buttons(nav, &down, &pressed, y_now);
        // Y on its own, let go without having been used with another button.
        if pressed.contains(&Button::North) {
            self.pad_y = true;
            // A Y that got the player into an aircraft is spent: letting it go
            // must not fire the flying layout's Y-alone action.
            self.pad_y_combo = y_on_ground;
        }
        if self.pad_y && pressed.iter().any(|b| *b != Button::North) {
            self.pad_y_combo = true;
        }
        if released.contains(&Button::North) {
            if self.pad_y && !self.pad_y_combo && self.mode == Mode::Fly && !self.pause_open {
                self.interact();
            }
            self.pad_y = false;
            self.pad_y_combo = false;
        }
    }

    /// The pad's flying buttons, as Settings › Controls › Gamepad has them:
    /// each action pressed with its button and held while it is (its key
    /// held for the controls that read keys, like the throttle and brakes).
    /// `down`: the buttons held now; `pressed`: those pressed this frame
    /// (a tap quicker than a frame still counts); `y`: Y held for them.
    fn pad_fly_buttons(&mut self, nav: Nav, down: &[padmap::PadBtn], pressed: &[gilrs::Button], y: bool) {
        use padmap::{Chord, PadBtn};
        let mut now: Vec<&'static str> = Vec::new();
        let mut taps: Vec<&'static str> = Vec::new();
        if matches!(nav, Nav::Off | Nav::Panel) && self.mode == Mode::Fly && !self.pause_open {
            let map = &self.binds.pad;
            // The flight panel keeps A, B, the d-pad and the bumpers while it is open.
            let panel = |c: Chord| nav == Nav::Panel && !c.y && matches!(c.btn, PadBtn::A | PadBtn::B | PadBtn::LB | PadBtn::RB | PadBtn::Up | PadBtn::Down | PadBtn::Left | PadBtn::Right);
            // While Y is held a button with a Y binding does that, not its own.
            let live = |c: Chord, held: bool| held && c != padmap::Y_ALONE && !panel(c) && if c.y { y } else { !(y && map.has_y(c.btn)) };
            for (id, c) in map.bound() {
                if live(c, down.contains(&c.btn)) {
                    now.push(id);
                } else if live(c, pressed.contains(&c.btn.gilrs())) {
                    taps.push(id);
                }
            }
            // A after a crash flies again (pad_button), and skips the loading screen.
            let skip_a = self.crashed || self.loading.as_ref().is_some_and(|l| l.done.is_none());
            if skip_a {
                let a = map.action_at(padmap::Chord { btn: PadBtn::A, y: false });
                now.retain(|id| Some(*id) != a);
                taps.retain(|id| Some(*id) != a);
            }
        }
        let gone: Vec<_> = self.pad_held.iter().filter(|(id, _)| !now.contains(id)).copied().collect();
        for (_, k) in gone {
            if let Some(k) = k {
                self.keys.remove(&k);
            }
        }
        self.pad_held.retain(|(id, _)| now.contains(id));
        for id in now {
            match self.pad_held.iter().find(|(h, _)| *h == id) {
                // (put back if the window losing focus let go of the keys)
                Some((_, Some(k))) => {
                    self.keys.insert(*k);
                }
                Some(_) => {}
                None => {
                    let k = self.pad_do(id, true);
                    self.pad_held.push((id, k));
                }
            }
        }
        for id in taps {
            self.pad_do(id, false);
        }
    }

    /// A pad action pressed: what its key does (returned, to be let go of
    /// later when `held`), or one of the pad's views.
    fn pad_do(&mut self, id: &'static str, held: bool) -> Option<KeyCode> {
        use padmap::{Does, View};
        match padmap::does(id, self.spec.rocket().is_some())? {
            Does::View(v) => {
                if self.cam_mode == settings::TAIL_VIEW {
                    return None;
                }
                // Quick views. Outside, left and right look at that side of the aircraft.
                let (home_y, home_p) = self.cam_home;
                let side = if self.cam_mode == 1 { 1.0 } else { -1.0 };
                (self.cam_yaw, self.cam_pitch) = match v {
                    View::Ahead => (home_y, home_p),
                    View::Down if self.cam_mode == 1 => (home_y, 0.55),
                    View::Down => (home_y + std::f64::consts::PI, home_p),
                    View::Left => (home_y - side * std::f64::consts::FRAC_PI_2, home_p.min(0.15)),
                    View::Right => (home_y + side * std::f64::consts::FRAC_PI_2, home_p.min(0.15)),
                    View::Reset => {
                        self.head.zoom = 1.0;
                        (home_y, home_p)
                    }
                };
                None
            }
            Does::Key(KeyCode::Tab) => {
                self.flight_menu_key();
                None
            }
            Does::Key(k) => {
                self.key(k);
                if held {
                    self.keys.insert(k);
                    return Some(k);
                }
                None
            }
        }
    }

    /// Lets go of every key the pad's buttons were holding.
    fn pad_release_all(&mut self) {
        for (_, k) in std::mem::take(&mut self.pad_held) {
            if let Some(k) = k {
                self.keys.remove(&k);
            }
        }
    }

    /// Bound joystick, pedal and throttle axes, and bound buttons (which do
    /// what their key does).
    fn joystick(&mut self, c: &mut Controls) {
        use bind::AxisAct as A;
        let b = &self.binds;
        if let Some(v) = b.axis(A::Pitch) {
            c.pitch = (c.pitch + v).clamp(-1.0, 1.0);
        }
        if let Some(v) = b.axis(A::Roll) {
            c.roll = (c.roll + v).clamp(-1.0, 1.0);
        }
        if let Some(v) = b.axis(A::Yaw) {
            c.yaw = (c.yaw + v).clamp(-1.0, 1.0);
        }
        // A throttle lever sets the power, unless the keys are moving it.
        if let Some(t) = b.axis(A::Throttle) {
            // The copilot's setting holds until the pilot moves the throttle;
            // any key, gamepad or lever input takes the power back.
            if c.throttle != 0.0 || self.mcp_throttle.is_some_and(|_| self.throttle_axis.is_some_and(|last| (t - last).abs() > 0.02)) {
                self.mcp_throttle = None;
            }
            self.throttle_axis = Some(t);
            if let Some(t) = self.mcp_throttle {
                c.throttle_set = Some(t);
            } else if c.throttle == 0.0 {
                c.throttle_set = Some(t);
            }
        } else {
            self.throttle_axis = None;
        }
        c.brake_left = c.brake_left.max(b.axis(A::BrakeLeft).unwrap_or(0.0).clamp(0.0, 1.0));
        c.brake_right = c.brake_right.max(b.axis(A::BrakeRight).unwrap_or(0.0).clamp(0.0, 1.0));
        for (id, down) in self.binds.take_edges() {
            let Some(a) = bind::ACTIONS.iter().find(|a| a.id == id) else { continue };
            if down {
                self.key(a.key);
                self.keys.insert(a.key);
            } else {
                self.keys.remove(&a.key);
            }
        }
    }

    /// The payload chosen on the start screen (kg), or the aircraft's usual.
    fn start_payload(&self) -> f64 {
        let [usual, most, _] = self.spec.payload;
        self.menu.payload.map(|f| f * most).unwrap_or(usual)
    }

    /// The pause menu's failures: each one by hand, or one now and then at random.
    fn failures_page(&mut self, ui: &mut egui::Ui) {
        use egui::RichText;
        use menu::{DIM, TEXT};
        menu::heading(ui, t!("game.failures"));
        ui.label(RichText::new(t!("game.they_act_as_the_real")).font(menu::caption()).color(DIM));
        for i in 0..systems::Failures::N {
            let mut on = self.plane.sys.fail.get(i);
            if ui.checkbox(&mut on, RichText::new(systems::Failures::label(i)).color(TEXT)).changed() {
                self.plane.sys.fail.set(i, on);
            }
        }
        if ui.button(t!("game.repair_everything")).clicked() {
            self.plane.sys.fail = systems::Failures::default();
        }
        ui.add_space(6.0);
        menu::heading(ui, t!("game.at_random"));
        if ui.checkbox(&mut self.fail_random, t!("game.a_failure_now_and_then")).changed() {
            self.fail_next = None;
        }
        ui.add_enabled_ui(self.fail_random, |ui| {
            ui.horizontal(|ui| {
                ui.label(t!("game.about_every"));
                ui.add(egui::Slider::new(&mut self.fail_mean, 5.0..=120.0).logarithmic(true).custom_formatter(|v, _| format!("{v:.0} min")));
            });
        });
    }

    /// Random failures: one at a time, at intervals drawn around the mean.
    fn random_failures(&mut self) {
        if !self.fail_random || self.mode != Mode::Fly || self.crashed || self.pause_open {
            if !self.fail_random {
                self.fail_next = None;
            }
            return;
        }
        let mean = self.fail_mean * 60.0;
        let next = *self.fail_next.get_or_insert_with(|| self.real + -(1.0 - self.rng.f() as f64).max(1e-6).ln() * mean);
        if self.real < next {
            return;
        }
        self.fail_next = None;
        let free: Vec<usize> = (0..systems::Failures::N).filter(|&i| !self.plane.sys.fail.get(i)).collect();
        if free.is_empty() {
            return;
        }
        let i = free[((self.rng.f() * free.len() as f32) as usize).min(free.len() - 1)];
        self.plane.sys.fail.set(i, true);
        self.flash.push((t!("game.failure", systems::Failures::label(i).to_uppercase()), self.real));
    }

    /// The flight panel's radios: NAV 1 (VOR or ILS) and the ADF tuned from
    /// the stations around, the OBS, and the altimeter setting.
    /// The autopilot flies, if engaged: its stick and throttle replace the
    /// pilot's (whose small inputs add to them; a firm one disconnects it).
    fn autopilot(&mut self, dt: f64, c: &mut Controls) {
        // (Scripted presses: --ap.)
        while let Some(k) = self.ap_script.iter().position(|(t, _)| self.real >= *t) {
            let (_, m) = self.ap_script.remove(k);
            match m.as_str() {
                "ap" => self.ap_toggle(),
                "hdg" => self.ap_lat(autopilot::Lat::Hdg),
                "nav" => self.ap_lat(autopilot::Lat::Nav),
                "apr" => self.ap_lat(autopilot::Lat::Apr),
                "alt" => self.ap_vert(autopilot::Vert::Alt),
                "vs" => self.ap_vert(autopilot::Vert::Vs),
                "at" => self.ap.at = !self.ap.at,
                _ => {}
            }
        }
        if !self.ap.on || dt <= 0.0 || self.mode != Mode::Fly || self.pause_open {
            return;
        }
        if self.crashed {
            self.ap_disconnect(None);
            return;
        }
        let s = autopilot::State::of(&self.plane);
        let r = {
            let nav = self.radios.nav.as_ref().map(|st| autopilot::Nav { st, reading: nav::nav_reading(st, self.radios.obs, self.plane.pos), obs: self.radios.obs });
            self.ap.step(&s, &self.plane, nav.as_ref(), (c.pitch, c.roll), dt)
        };
        match r {
            Ok(o) => {
                c.pitch = o.pitch;
                c.roll = o.roll;
                if let Some(t) = o.throttle_set {
                    // The throttle keys take the power back from the autothrottle.
                    if c.throttle != 0.0 {
                        self.ap.at = false;
                    } else {
                        c.throttle_set = Some(t);
                    }
                }
            }
            Err(why) => self.ap_disconnect(Some(why)),
        }
    }

    fn ap_disconnect(&mut self, why: Option<autopilot::Off>) {
        use autopilot::Off;
        self.ap.disengage();
        self.ap_off_t = self.real;
        log::info!("autopilot off: {why:?}");
        self.status = match why {
            Some(Off::Pilot) | None => t!("game.autopilot_off").into(),
            Some(Off::Ground) => t!("game.autopilot_off_on_the_ground").into(),
            Some(Off::Stall) => t!("game.autopilot_off_stall").into(),
            Some(Off::Attitude) => t!("game.autopilot_off_unusual_attitude").into(),
        };
        self.status_until = self.real + 4.0;
    }

    /// F5: the autopilot on (holding the heading and altitude of the
    /// moment, unless modes were picked beforehand) or off.
    fn ap_toggle(&mut self) {
        if self.ap.on {
            self.ap_disconnect(None);
            return;
        }
        if self.plane.on_ground || self.crashed || self.spec.rocket().is_some() {
            self.status = t!("game.the_autopilot_works_in_flight").into();
            self.status_until = self.real + 3.0;
            return;
        }
        let s = autopilot::State::of(&self.plane);
        if self.ap.alt == 0.0 {
            self.ap.sync(&s);
        }
        if self.ap.lat == autopilot::Lat::Roll {
            self.ap.set_lat(autopilot::Lat::Hdg, &s);
            self.ap.hdg = s.hdg.round();
        }
        if self.ap.vert == autopilot::Vert::Pitch {
            self.ap.set_vert(autopilot::Vert::Alt, &s);
        }
        self.ap.engage(&s);
        log::info!("autopilot on: {:?} {:?}", self.ap.lat, self.ap.vert);
        self.status = t!("game.autopilot_on").into();
        self.status_until = self.real + 2.0;
    }

    /// A lateral mode button: picks it (and engages the autopilot), or, pressed again, back to HDG.
    fn ap_lat(&mut self, m: autopilot::Lat) {
        let s = autopilot::State::of(&self.plane);
        let m = if self.ap.on && self.ap.lat == m && m != autopilot::Lat::Hdg { autopilot::Lat::Hdg } else { m };
        // (Off, nothing set yet: the heading and altitude of the moment.)
        if !self.ap.on && self.ap.alt == 0.0 {
            self.ap.sync(&s);
        }
        // NAV and APR stay armed, flying the heading bug, until NAV 1 has the course.
        if matches!(m, autopilot::Lat::Nav | autopilot::Lat::Apr) && self.radios.nav.is_none() {
            self.status = t!("game.armed_tune_nav_1_radio").into();
            self.status_until = self.real + 3.0;
        }
        self.ap.set_lat(m, &s);
        if !self.ap.on {
            self.ap_toggle();
        }
    }

    fn ap_vert(&mut self, m: autopilot::Vert) {
        let s = autopilot::State::of(&self.plane);
        if !self.ap.on && self.ap.alt == 0.0 {
            self.ap.sync(&s);
        }
        if m == autopilot::Vert::Vs && self.ap.vert == autopilot::Vert::Vs {
            self.ap.set_vert(autopilot::Vert::Alt, &s);
        } else {
            self.ap.set_vert(m, &s);
        }
        if !self.ap.on {
            self.ap_toggle();
        }
    }

    /// The autothrottle on or off (holding the airspeed of the moment if none is set).
    fn ap_at_toggle(&mut self) {
        self.ap.at = !self.ap.at;
        if self.ap.at && self.ap.spd <= 0.0 {
            self.ap.spd = autopilot::State::of(&self.plane).ias;
        }
    }
    /// The vertical speed the autopilot flies in VS, up or down 100 ft/min.
    fn ap_vs_step(&mut self, up: bool) {
        self.ap.vs = ((self.ap.vs * 196.85 / 100.0).round() * 100.0 + if up { 100.0 } else { -100.0 }).clamp(-4000.0, 4000.0) / 196.85;
    }
    /// The autothrottle's speed, up or down 5 kt.
    fn ap_spd_step(&mut self, up: bool) {
        self.ap.spd = ((self.ap.spd * 1.943_84).round() + if up { 5.0 } else { -5.0 }).max(40.0) / 1.943_84;
    }

    /// the autopilot page: its modes as keys, then the four settings it flies to.
    fn autopilot_page(&mut self, ui: &mut egui::Ui) {
        use autopilot::{Lat, Vert};
        use egui::Color32;
        use flightui::{big, cells, key, note, tag, wide_tile, GAP, LIT};
        let s = autopilot::State::of(&self.plane);
        let (on, armed) = self.ap.annunciation();
        let mut lat = None;
        let mut vert = None;
        let mut toggle = false;
        let mut at = false;
        wide_tile(ui, |ui| {
            ui.horizontal(|ui| {
                tag(ui, t!("game.modes"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let line = if !self.ap.on {
                        t!("game.off_f5_turns_it_on").to_string()
                    } else if armed.is_empty() {
                        on.join("  ")
                    } else {
                        t!("game.armed_2", on.join("  "), armed.join("  "))
                    };
                    ui.label(egui::RichText::new(line).font(menu::caption()).color(if self.ap.on { LIT } else { flightui::SOFT }));
                });
            });
            ui.add_space(2.0);
            let n = 7.0;
            let w = (ui.available_width() - GAP * (n - 1.0)) / n;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                toggle = key(ui, "AP", self.ap.on, w, 40.0).on_hover_text("F5").clicked();
                for (m, name, k) in [(Lat::Hdg, "HDG", "7"), (Lat::Nav, "NAV", "8"), (Lat::Apr, "APR", "9")] {
                    if key(ui, name, self.ap.on && self.ap.lat == m, w, 40.0).on_hover_text(k).clicked() {
                        lat = Some(m);
                    }
                }
                for (m, name, k) in [(Vert::Alt, "ALT", "0"), (Vert::Vs, "VS", "")] {
                    let r = key(ui, name, self.ap.on && self.ap.vert == m, w, 40.0);
                    if (if k.is_empty() { r } else { r.on_hover_text(k) }).clicked() {
                        vert = Some(m);
                    }
                }
                at = key(ui, "AT", self.ap.at, w, 40.0).on_hover_text(t!("game.autothrottle")).clicked();
            });
        });
        if at {
            self.ap_at_toggle();
        }
        if toggle {
            self.ap_toggle();
        }
        if let Some(m) = lat {
            self.ap_lat(m);
        }
        if let Some(m) = vert {
            self.ap_vert(m);
        }
        // the settings: a big figure, then less, sync to the aircraft's own, more.
        let values = [
            ("HDG", format!("{:03.0}", self.ap.hdg.rem_euclid(360.0)), "°"),
            ("ALT", format!("{:.0}", self.ap.alt * 3.28084), "ft"),
            ("VS", format!("{:+.0}", self.ap.vs * 196.85), "fpm"),
            ("SPD", format!("{:.0}", self.ap.spd * 1.943_84), "kt"),
        ];
        let mut steps = [(false, false, false); 4];
        cells(ui, 4, 112.0, |ui, i| {
            let (name, v, unit) = &values[i];
            tag(ui, name);
            big(ui, v, unit, Color32::WHITE);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let side = 30.0;
                let mid = ui.available_width() - 2.0 * side - 8.0;
                steps[i].0 = hold_repeat(&key(ui, "−", false, side, 28.0));
                steps[i].2 = key(ui, t!("game.sync"), false, mid, 28.0).on_hover_text(t!("game.set_to_what_the_aircraft")).clicked();
                steps[i].1 = hold_repeat(&key(ui, "+", false, side, 28.0));
            });
        });
        let sign = |(m, p, _): (bool, bool, bool)| if p { 1.0 } else if m { -1.0 } else { 0.0 };
        let d = sign(steps[0]);
        if d != 0.0 {
            self.ap.hdg = (self.ap.hdg + 5.0 * d).rem_euclid(360.0);
        }
        if steps[0].2 {
            self.ap.hdg = s.hdg.round();
        }
        let d = sign(steps[1]);
        if d != 0.0 {
            self.ap.alt = (((self.ap.alt * 3.28084 / 100.0).round() * 100.0 + 100.0 * d).max(0.0)) / 3.28084;
        }
        if steps[1].2 {
            self.ap.alt = (s.alt * 3.28084 / 100.0).round() * 100.0 / 3.28084;
        }
        let d = sign(steps[2]);
        if d != 0.0 {
            self.ap_vs_step(d > 0.0);
        }
        if steps[2].2 {
            self.ap.vs = (s.vs * 196.85 / 100.0).round() * 100.0 / 196.85;
        }
        let d = sign(steps[3]);
        if d != 0.0 {
            self.ap_spd_step(d > 0.0);
        }
        if steps[3].2 {
            self.ap.spd = s.ias;
        }
        note(ui, t!("game.nav_and_apr_follow_nav"));
    }

    /// the radio page: the two receivers, the stations near, and the altimeter.
    fn radio_page(&mut self, ui: &mut egui::Ui) {
        use egui::{Color32, RichText};
        use flightui::{big, cells, key, note, pick_row, tag, wide_tile, LIT, SOFT};
        use nav::Kind;
        let pos = self.plane.pos;
        let (la, lo, _) = geo::pos_to_lla(pos);
        let (lat, lon) = (la.to_degrees(), lo.to_degrees());
        let nav = self.radios.nav.clone();
        let adf = self.radios.adf.clone();
        let reading = nav.as_ref().map(|st| nav::nav_reading(st, self.radios.obs, pos));
        let hdg = { let (e, n, _) = geo::enu(pos); let f = self.plane.forward(); f.dot(e).atan2(f.dot(n)).to_degrees() };
        let adf_brg = adf.as_ref().and_then(|st| nav::adf_bearing(st, pos, hdg));
        let mut nav_off = false;
        let mut adf_off = false;
        let mut obs_step = 0.0;
        let mut direct = false;
        cells(ui, 2, 132.0, |ui, i| {
            let off = |ui: &mut egui::Ui| {
                let mut hit = false;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    hit = key(ui, t!("game.off"), false, 64.0, 22.0).clicked();
                });
                hit
            };
            if i == 0 {
                let mut hit = false;
                ui.horizontal(|ui| {
                    tag(ui, "NAV 1  ·  VOR / ILS");
                    if nav.is_some() {
                        hit = off(ui);
                    }
                });
                nav_off = hit;
                match (&nav, &reading) {
                    (Some(st), Some(r)) => {
                        // an ils without a frequency goes by its runway.
                        let f = st.freq_text();
                        let has_freq = f.starts_with(|c: char| c.is_ascii_digit());
                        if has_freq {
                            big(ui, &f, "MHz", LIT);
                        } else {
                            big(ui, &st.label(), "", LIT);
                        }
                        let mut state = if !r.live {
                            t!("game.no_signal").to_string()
                        } else {
                            match r.to { Some(true) => "TO".into(), Some(false) => "FROM".into(), None => "LOC".to_string() }
                        };
                        if r.live && r.gs.is_some() {
                            state += "  ·  G/S";
                        }
                        if let Some(d) = r.dme.filter(|_| r.live) {
                            state += &format!("  ·  DME {d:.1}");
                        }
                        note(ui, &if has_freq { format!("{}  ·  {state}", st.label()) } else { format!("{f}  ·  {state}") });
                        ui.add_space(2.0);
                        if st.kind == Kind::Ils {
                            note(ui, &t!("game.course_03_0_2", st.course));
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for (txt, d) in [("−10", -10.0), ("−1", -1.0)] {
                                    if key(ui, txt, false, 36.0, 24.0).clicked() {
                                        obs_step = d;
                                    }
                                }
                                ui.label(RichText::new(format!("OBS {:03.0}°", self.radios.obs)).font(menu::semibold(14.0)).color(Color32::WHITE));
                                for (txt, d) in [("+1", 1.0), ("+10", 10.0)] {
                                    if key(ui, txt, false, 36.0, 24.0).clicked() {
                                        obs_step = d;
                                    }
                                }
                                direct = key(ui, t!("game.direct"), false, ui.available_width(), 24.0).clicked();
                            });
                        }
                    }
                    _ => {
                        big(ui, "---.--", "MHz", SOFT);
                        note(ui, t!("game.pick_a_station_below"));
                    }
                }
            } else {
                let mut hit = false;
                ui.horizontal(|ui| {
                    tag(ui, "ADF  ·  NDB");
                    if adf.is_some() {
                        hit = off(ui);
                    }
                });
                adf_off = hit;
                match &adf {
                    Some(st) => {
                        big(ui, &st.freq_text(), "kHz", LIT);
                        note(ui, &st.label());
                        match adf_brg {
                            Some(b) => note(ui, &t!("game.needle_03_0_relative", b.rem_euclid(360.0))),
                            None => note(ui, t!("game.no_signal")),
                        }
                    }
                    None => {
                        big(ui, "---", "kHz", SOFT);
                        note(ui, t!("game.pick_a_beacon_below"));
                    }
                }
            }
        });
        if nav_off {
            self.radios.nav = None;
        }
        if adf_off {
            self.radios.adf = None;
        }
        if let Some(st) = &nav {
            if obs_step != 0.0 {
                self.radios.obs = (self.radios.obs.round() + obs_step).rem_euclid(360.0);
            }
            if direct {
                self.radios.obs = nav::bearing(pos, st.pos()).round();
            }
        }
        // the stations near, a row to tune each.
        let mut vors = nav::near(lat, lon, 200_000.0, Kind::Vor);
        vors.truncate(8);
        let mut ils = nav::near(lat, lon, 40_000.0, Kind::Ils);
        ils.truncate(8);
        vors.extend(ils);
        vors.sort_by(|a, b| a.1.total_cmp(&b.1));
        vors.truncate(7);
        let mut ndbs = nav::near(lat, lon, 150_000.0, Kind::Ndb);
        ndbs.truncate(7);
        let rows = vors.len().max(ndbs.len()).max(1) as f32;
        let mut tune_nav = None;
        let mut tune_adf = None;
        cells(ui, 2, 30.0 + rows * 32.0, |ui, i| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let (list, now, empty) = if i == 0 { (&vors, &self.radios.nav, t!("game.no_vor_or_ils_in")) } else { (&ndbs, &self.radios.adf, t!("game.no_beacon_in_range")) };
            tag(ui, if i == 0 { t!("game.stations_near") } else { t!("game.beacons_near") });
            if list.is_empty() {
                note(ui, empty);
            }
            for (st, d) in list {
                let on = now.as_ref() == Some(st);
                if pick_row(ui, &st.freq_text(), &st.label(), &format!("{:.0} km", d / 1000.0), on).clicked() && !on {
                    if i == 0 { tune_nav = Some(st.clone()) } else { tune_adf = Some(st.clone()) }
                }
            }
        });
        if let Some(st) = tune_nav {
            self.radios.tune_nav(st, pos);
        }
        if let Some(st) = tune_adf {
            self.radios.tune_adf(st);
        }
        // the altimeter: its setting large, the keys to change it at the right.
        let qnh = self.wx.qnh;
        let set = self.radios.setting(qnh);
        let src = if self.wx.live && !self.wx.live_station.is_empty() { self.wx.live_station.clone() } else { t!("game.standard").into() };
        let mut baro = self.radios.baro;
        wide_tile(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    tag(ui, t!("game.altimeter"));
                    big(ui, &format!("{set:.0}"), "hPa", Color32::WHITE);
                    note(ui, &format!("QNH {qnh:.0} hPa  ·  {src}"));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if key(ui, "STD", baro == Some(1013.25), 56.0, 32.0).on_hover_text("1013 hPa").clicked() {
                        baro = Some(1013.25);
                    }
                    if key(ui, "QNH", baro.is_none(), 56.0, 32.0).on_hover_text("X").clicked() {
                        baro = None;
                    }
                    if key(ui, "+1", false, 44.0, 32.0).clicked() {
                        baro = Some(set.round() + 1.0);
                    }
                    if key(ui, "−1", false, 44.0, 32.0).clicked() {
                        baro = Some(set.round() - 1.0);
                    }
                });
            });
        });
        self.radios.baro = baro;
    }

    fn cockpit_globals(&self, agl: f64) -> [[f32; 4]; 12] {
        let p = &self.plane;
        let (lat, lon, h) = geo::pos_to_lla(p.pos);
        let (east, north, up) = geo::enu(p.pos);
        let gs = (p.vel - up * p.vel.dot(up)).length() * 1.94384;
        let hdg = p.forward().dot(east).atan2(p.forward().dot(north));
        let mut data = [[0.0; 4]; 12];
        data[0] = [(self.radios.setting(self.wx.qnh) * 0.029529983 * 100.0) as f32,
            ((h * 3.28084 + (1013.25 - self.wx.qnh) * 27.3) / 100.0) as f32,
            gs as f32, (p.spec.fuel_kg / 0.72 / 3.785 / 2.0) as f32];
        let adf = self.radios.adf.as_ref().and_then(|s| nav::adf_bearing(s, p.pos, hdg.to_degrees())).filter(|_| p.sys.powered());
        data[1] = [self.radios.nav.as_ref().map(|s| s.freq_khz as f32 / 1000.0).unwrap_or(0.0),
            self.radios.adf.as_ref().map(|s| s.freq_khz as f32).unwrap_or(0.0), adf.unwrap_or(0.0) as f32, if adf.is_some() { 1.0 } else { 0.0 }];
        data[2] = [self.gauges.cylinder_head_f(), ((p.trim + 0.05) / 0.29) as f32, if p.sys.powered() { 1.0 } else { 0.0 }, p.engine_hours as f32];
        let plot = |pos: DVec3| { let v = pos - p.pos; [v.dot(east) as f32 / 18520.0, v.dot(north) as f32 / 18520.0, 1.0, 0.0] };
        if let Some(st) = &self.radios.nav { data[3] = plot(st.pos()); }
        // (row 3's last slot: the fuel flow in US gal/h, for the Bonanza's gauge)
        data[3][3] = (p.fuel_flow * 3600.0 / 0.72 / 3.785) as f32;
        for (dst, (st, _)) in data[4..8].iter_mut().zip(nav::near(lat.to_degrees(), lon.to_degrees(), 18520.0, nav::Kind::Vor).iter().take(4)) { *dst = plot(st.pos()); }
        // Rows 8-11: what the glass cockpits show of the autopilot and the
        // systems (common.wgsl `Globals::cockpit`, deck650.wgsl).
        {
            use autopilot::{Lat, Vert};
            let ap = &self.ap;
            let bit = |b: bool, v: u32| if b { v } else { 0 };
            let bits = bit(ap.on, 1) | bit(ap.at, 2)
                | match ap.lat { Lat::Roll => 0, Lat::Hdg => 4, Lat::Nav => 8, Lat::Apr => 16 }
                | match ap.vert { Vert::Pitch => 0, Vert::Alt => 32, Vert::Vs => 64, Vert::Gs => 128 }
                | bit(ap.nav_cap, 256) | bit(ap.gs_cap, 512) | bit(ap.alt_cap, 1024) | bit(ap.slow, 2048) | bit(ap.fast, 4096);
            data[8] = [bits as f32, ap.hdg.rem_euclid(360.0) as f32, (ap.alt * 3.28084) as f32, (ap.spd * 1.943_84) as f32];
            data[9] = [(ap.vs * 196.85) as f32, p.trim.to_degrees() as f32, p.speedbrake as f32, p.spoilers as f32];
            let flags = bit(p.running, 1) | bit(p.starter_on, 2) | bit(p.ignition, 4) | bit(p.sys.powered(), 8) | bit(p.on_ground, 16) | bit(p.parking_brake, 32);
            data[10] = [p.reverser as f32, flags as f32, p.toe_brake[0].max(p.toe_brake[1]) as f32, (p.alpha / p.stall_alpha().max(0.01)) as f32];
            // The cabin: held near the field's height on the ground and low,
            // scheduled to about 4,850 ft at 51,000 ft (an estimate, not the
            // real pressurisation schedule). The speed trend: the along-path
            // acceleration (the accelerometers' specific force less gravity)
            // carried 6 s ahead.
            let alt_ft = h * 3.28084;
            let agl_ft = agl * 3.28084;
            let k = ((agl_ft - 500.0) / 3000.0).clamp(0.0, 1.0);
            let cabin = alt_ft + (alt_ft * 0.095 - alt_ft).min(0.0) * k;
            let air = p.vel - p.wind;
            let acc = p.rot * p.sf - up * 9.81;
            let trend = if air.length() > 1.0 { acc.dot(air.normalize()) * 6.0 * 1.943_84 } else { 0.0 };
            data[11] = [p.sys.elec.volts as f32, p.sys.elec.amps as f32, cabin as f32, trend as f32];
        }
        data
    }

    /// (-1, -1) where Settings › Camera turns looking around the other way in this view.
    fn look_signs(&self) -> (f64, f64) {
        let (ix, iy) = if self.cam_mode == 1 {
            (self.invert_look_cockpit, self.invert_look_cockpit)
        } else {
            (self.invert_look_outside_x, self.invert_look_outside_y)
        };
        (if ix { -1.0 } else { 1.0 }, if iy { -1.0 } else { 1.0 })
    }

    fn cancel_cockpit_input(&mut self) {
        self.hot_press = None;
        self.lean_drag = None;
        self.hot_keys.clear();
        self.wheel_hold.clear();
        self.wheel_acc = cockpit::WheelSteps::default();
    }

    /// Keep the pointer at screen centre while mouse-look is active. The ray
    /// through that point also aims clickable cockpit controls.
    fn sync_mouse_capture(&mut self) {
        // The cockpit view takes the mouse, and so does a weapon in hand on foot.
        let want = self.window.has_focus()
            && ((self.mode == Mode::Fly && self.cam_mode == 1) || self.shooter_mode() || self.mode == Mode::Drive)
            && !self.crashed
            && !self.pause_open
            && !self.info_open
            && !self.goto_open
            && !self.show_help
            && !self.minimap.full
            && self.binds.capture.is_none()
            && !self.egui_ctx.text_edit_focused();
        if want && !self.mouse_captured {
            if self.window.set_cursor_grab(CursorGrabMode::Locked).is_ok()
                || self.window.set_cursor_grab(CursorGrabMode::Confined).is_ok()
            {
                self.mouse_captured = true;
                self.window.set_cursor_visible(false);
            }
        } else if !want && self.mouse_captured {
            let _ = self.window.set_cursor_grab(CursorGrabMode::None);
            self.window.set_cursor_visible(true);
            self.mouse_captured = false;
            self.cursor = None;
            self.last_cursor = None;
        }
        if self.mouse_captured {
            let size = self.window.inner_size();
            let centre = (size.width as f64 * 0.5, size.height as f64 * 0.5);
            self.cursor = Some(centre);
            self.last_cursor = Some(centre);
            let _ = self.window.set_cursor_position(PhysicalPosition::new(centre.0, centre.1));
        }
    }

    fn release_mouse_capture(&mut self) {
        if self.mouse_captured {
            let _ = self.window.set_cursor_grab(CursorGrabMode::None);
            self.window.set_cursor_visible(true);
            self.mouse_captured = false;
            self.cursor = None;
            self.last_cursor = None;
        }
    }

    fn cockpit_hotspots(&self, pose: &[Mat4]) -> Vec<aircraft::Hotspot> {
        aircraft::animated_hotspots(&self.cockpit_controls, pose)
    }

    fn cockpit_action(&mut self, id: &str) {
        match id {
            "prop_up" => self.plane.propeller = (self.plane.propeller + 0.05).min(1.0),
            "prop_down" => self.plane.propeller = (self.plane.propeller - 0.05).max(0.0),
            "cowl_open" => self.plane.cowl_flaps = (self.plane.cowl_flaps + 0.1).min(1.0),
            "cowl_close" => self.plane.cowl_flaps = (self.plane.cowl_flaps - 0.1).max(0.0),
            "landing_lights" => self.plane.landing_lights = !self.plane.landing_lights,
            "ap_vs" if !self.crashed => self.ap_vert(autopilot::Vert::Vs),
            "ap_at" => self.ap_at_toggle(),
            "ap_vs_up" | "ap_vs_down" => self.ap_vs_step(id == "ap_vs_up"),
            "ap_spd_up" | "ap_spd_down" => self.ap_spd_step(id == "ap_spd_up"),
            "fuel_control_l" | "fuel_control_r" | "battery_l" | "battery_r" => self.pair_switch(id),
            "fuel_valve" | "fuel_next" | "fuel_prev" => {
                self.plane.fuel_selector = self.plane.fuel_selector.turn(id != "fuel_prev");
                // (The Bonanza's selector has LEFT, RIGHT and OFF: no BOTH.)
                if std::ptr::eq(self.spec, &aircraft::bonanza::SPEC) && self.plane.fuel_selector == plane::FuelSelector::Center {
                    self.plane.fuel_selector = self.plane.fuel_selector.turn(id != "fuel_prev");
                }
            }
            "nav_next" | "nav_prev" | "adf_next" | "adf_prev" => {
                let adf = id.starts_with("adf");
                let (lat, lon, _) = geo::pos_to_lla(self.plane.pos);
                let mut list = nav::near(lat.to_degrees(), lon.to_degrees(), if adf { 150_000.0 } else { 200_000.0 }, if adf { nav::Kind::Ndb } else { nav::Kind::Vor });
                if !adf { list.extend(nav::near(lat.to_degrees(), lon.to_degrees(), 40_000.0, nav::Kind::Ils)); }
                list.sort_by(|a,b| a.1.total_cmp(&b.1));
                let current = if adf { &self.radios.adf } else { &self.radios.nav };
                let slot = current.as_ref().and_then(|s| list.iter().position(|(q, _)| q == s)).map(|i| i + 1).unwrap_or(0);
                let next = (slot as isize + if id.ends_with("next") { 1 } else { -1 }).rem_euclid(list.len() as isize + 1) as usize;
                let station = next.checked_sub(1).map(|i| list[i].0.clone());
                if adf { self.radios.adf = station; } else if let Some(st) = station { self.radios.tune_nav(st, self.plane.pos); } else { self.radios.nav = None; }
            }
            _ => {}
        }
    }

    /// One of a twin jet's L/R fuel control or battery switches clicked: it
    /// goes to the other position. The shared state (`Plane::ignition`,
    /// `sys.elec.master`) is on while either switch of the pair is, and is
    /// switched with the action's key (`ignition`, `master`), so the mouse
    /// does what the key does.
    fn pair_switch(&mut self, id: &str) {
        let fuel = id.starts_with("fuel");
        let (k, w) = (id.ends_with("_r") as usize, !fuel as usize);
        let shared = |p: &plane::Plane| if fuel { p.ignition } else { p.sys.elec.master };
        let on = shared(&self.plane);
        let want = [!self.plane.pair_on(w, k), self.plane.pair_on(w, 1 - k)];
        if want[0] != on && !(on && want[1]) {
            // Off to on, or the last switch of the pair off: the key.
            if let Some(key) = Self::action_key(if fuel { "ignition" } else { "master" }) {
                self.key(key);
            }
            if shared(&self.plane) == on { return; }
        }
        // Which switch is off while its partner holds the state on (both on, or both off: neither).
        let mut pair = [false; 2];
        if want[0] != want[1] {
            pair[k] = !want[0];
            pair[1 - k] = !want[1];
        }
        self.plane.pair_off[w] = pair;
    }

    /// NAV 1 as the cockpit's course deviation indicators show it (Globals::nav).
    fn nav_globals(&self) -> [f32; 4] {
        let obs = self.radios.obs as f32;
        let Some(st) = self.radios.nav.as_ref().filter(|_| self.plane.sys.powered()) else {
            return [0.0, 0.0, obs, 0.0];
        };
        let r = nav::nav_reading(st, self.radios.obs, self.plane.pos);
        if !r.live {
            return [0.0, 0.0, obs, 0.0];
        }
        let mut flags = 1.0;
        match r.to {
            Some(true) => flags += 2.0,
            Some(false) => flags += 4.0,
            None => {}
        }
        if r.gs.is_some() {
            flags += 8.0;
        }
        [r.cdi as f32, r.gs.unwrap_or(0.0) as f32, obs, flags]
    }

    /// A gamepad button pressed, for whatever it works at the moment.
    fn pad_button(&mut self, nav: Nav, b: gilrs::Button, modifier: bool) {
        use gilrs::Button;
        match (nav, b) {
            // The start menu. Everywhere A presses what is picked out and B
            // steps back towards the main menu. On the globe Menu takes off
            // and X starts at the crosshair; on the settings and aircraft
            // screens the bumpers turn the sections or the aircraft.
            (Nav::Globe, Button::South) => self.pad_key(egui::Key::Enter),
            (Nav::Globe, Button::East) => self.menu_back(),
            (Nav::Globe, Button::Start) if self.menu.screen == menu::Screen::Fly => self.begin(),
            (Nav::Globe, Button::West) if self.menu.screen == menu::Screen::Fly => self.pad_pick_centre(),
            (Nav::Globe, Button::LeftTrigger | Button::RightTrigger) if self.menu.screen == menu::Screen::Settings => {
                self.settings_sec = self.settings_sec.cycle(b == Button::RightTrigger);
                self.pad_home = true;
            }
            (Nav::Globe, Button::LeftTrigger | Button::RightTrigger) if self.menu.screen == menu::Screen::Aircraft => {
                let n = aircraft::list().len();
                self.menu.air_view = (self.menu.air_view + if b == Button::RightTrigger { 1 } else { n - 1 }) % n;
                self.menu.air_tab = hangar_ui::Tab::Mine;
                self.pad_home = true;
            }
            (Nav::Globe, _) => {}
            // The pause menu: A presses, B steps back out of a page (then resumes), Menu resumes,
            // the bumpers turn the settings screen's sections.
            (Nav::Pause, Button::East) if self.pause_page != menu::Page::Game => {
                self.pause_page = menu::Page::Game;
                self.pad_home = true;
            }
            (Nav::Pause, Button::Start | Button::East) => self.set_pause_menu(false),
            (Nav::Pause, Button::South) => self.pad_key(egui::Key::Enter),
            (Nav::Pause, Button::LeftTrigger | Button::RightTrigger) if self.pause_page == menu::Page::Settings => {
                self.settings_sec = self.settings_sec.cycle(b == Button::RightTrigger);
                self.pad_home = true;
            }
            (Nav::Pause, _) => {}
            // The flight panel, open beside the flying: the same, and B closes it.
            // (Its other buttons, and Y with any, still fly: pad_fly_buttons.)
            (Nav::Panel, Button::South) if !modifier && self.radial.open => self.radial.pick = true,
            (Nav::Panel, Button::South) if !modifier => self.pad_key(egui::Key::Enter),
            (Nav::Panel, Button::East) if !modifier && self.radial.open => self.radial.open = false,
            (Nav::Panel, Button::East) if !modifier => self.info_open = false,
            (Nav::Panel, Button::LeftTrigger | Button::RightTrigger) if !modifier => {
                self.info_page = menu::Page::cycle(&menu::Page::INFO, self.info_page, b == Button::RightTrigger);
                self.pad_home = true;
            }
            // A skips the loading screen (the scenery goes on loading), as Enter does.
            (_, Button::South) if self.loading.as_ref().is_some_and(|l| l.done.is_none()) => self.key(KeyCode::Enter),
            (_, Button::South) if self.crashed => self.respawn_here(),
            // Menu goes back to the start menu on the ground; in flight it
            // pauses, unless Y + Menu is given something to do.
            (_, Button::Start) if self.mode.ground() && !self.crashed => self.to_main_menu(),
            (_, Button::Start) if !(modifier && self.binds.pad.has_y(padmap::PadBtn::Menu)) => self.set_pause_menu(true),
            // Everything else that flies is in Settings › Controls › Gamepad (pad_fly_buttons).
            _ => {}
        }
    }

    /// A key for the menus from the gamepad (d-pad arrows, A as Enter). With
    /// nothing picked out yet it picks out the screen's first choice instead;
    /// in a text box the arrows move on rather than along the text.
    fn pad_key(&mut self, key: egui::Key) {
        if self.egui_ctx.memory(|m| m.focused()).is_none() {
            self.pad_home = true;
            return;
        }
        let dir = match key {
            egui::Key::ArrowUp => Some(egui::FocusDirection::Up),
            egui::Key::ArrowDown => Some(egui::FocusDirection::Down),
            egui::Key::ArrowLeft => Some(egui::FocusDirection::Left),
            egui::Key::ArrowRight => Some(egui::FocusDirection::Right),
            _ => None,
        };
        if let Some(d) = dir {
            self.pad_skip = Some((d, 0, 0));
            if self.egui_ctx.text_edit_focused() {
                self.pad_move = Some(d);
                return;
            }
        }
        for pressed in [true, false] {
            self.pad_events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
        }
    }

    /// The globe: start at the airport or the spot under the crosshair.
    fn pad_pick_centre(&mut self) {
        let size = self.window.inner_size();
        let (w, h) = (size.width.max(1) as f64, size.height.max(1) as f64);
        let near = self.menu.marker_near(w * 0.5, h * 0.5, 28.0 * self.egui_ctx.pixels_per_point() as f64);
        if let Some(i) = near {
            self.choose_airport(i);
        } else if let Some((lat, lon)) = self.menu.pick_at(w * 0.5, h * 0.5, w, h, 60f64.to_radians()) {
            self.pick(lat, lon);
        }
    }

    fn key(&mut self, code: KeyCode) {
        if self.mode == Mode::Menu {
            use menu::Screen;
            let enter = matches!(code, KeyCode::Enter | KeyCode::NumpadEnter);
            match self.menu.screen {
                _ if code == KeyCode::Escape => self.menu_back(),
                Screen::Main if enter => {
                    self.menu.screen = Screen::Fly;
                    self.pad_home = true;
                }
                Screen::Fly if enter => self.begin(),
                Screen::Aircraft if enter && self.menu.air_tab == hangar_ui::Tab::Mine => {
                    self.menu.aircraft = self.menu.air_view;
                    self.menu.screen = self.menu.air_back;
                    self.pad_home = true;
                }
                _ if code == KeyCode::F12 => self.shots.insert(0, (0.0, PathBuf::from(format!("screenshot-{}.png", self.frame)), None)),
                _ => {}
            }
            return;
        }
        // Enter, Space or Esc skip the loading screen (the scenery goes on loading).
        if self.loading.as_ref().is_some_and(|l| l.done.is_none()) {
            if matches!(code, KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space | KeyCode::Escape) {
                self.finish_loading();
            }
            return;
        }
        if self.pause_open {
            // The pause menu has the keyboard (and the game is stopped) until it closes.
            match code {
                // Esc steps back: out of a page (the settings, the key list, the failures), then out of the menu.
                KeyCode::Escape if self.pause_page != menu::Page::Game => {
                    self.pause_page = menu::Page::Game;
                    self.pad_home = true;
                }
                KeyCode::Escape => self.set_pause_menu(false),
                KeyCode::F12 => self.shots.insert(0, (0.0, PathBuf::from(format!("screenshot-{}.png", self.frame)), None)),
                _ => {}
            }
            return;
        }
        match code {
            KeyCode::Tab => self.flight_menu_key(),
            KeyCode::Escape if self.radial.open => self.radial.open = false,
            // Esc closes a pop-up window first; otherwise it goes back to the start menu.
            KeyCode::Escape if self.show_help => self.show_help = false,
            KeyCode::Escape if self.minimap.full => self.minimap.full = false,
            // Esc leaves the run, on foot, in a car or flying, for the start
            // menu; it is saved first, so Continue offers it back.
            KeyCode::Escape => self.to_main_menu(),
            KeyCode::KeyR if self.mode.ground() => {
                let at = self.character.last_safe;
                match self.mode {
                    Mode::Drive => {
                        if let Some(v) = self.vehicle.as_mut() {
                            v.pos = character::safe_point(&self.world, at).unwrap_or(at);
                            v.stop();
                        }
                        self.status = t!("ground.back_on_the_road").into();
                    }
                    _ => {
                        self.character.respawn_near(&self.world, at);
                        self.status = t!("ground.respawned").into();
                    }
                }
                self.status_until = self.real + 2.0;
            }
            KeyCode::KeyR if self.mode == Mode::Fall => {
                // Out of the sky at once, on the last safe ground: no stuck
                // state if a canopy or a tile misbehaves.
                let at = self.character.last_safe;
                self.character.respawn_near(&self.world, at);
                self.status = t!("ground.respawned").into();
                self.status_until = self.real + 2.0;
                self.finish_fall();
            }
            KeyCode::KeyR if self.arcade || self.crashed => self.respawn_here(),
            KeyCode::KeyR => self.arcade_only(t!("game.respawning_in_flight")),
            // On foot the weapons have X (next) and Z (reload); E (fire) and
            // Q (aim) are held keys, read by the weapons each step, and must
            // not reach the aircraft's controls.
            KeyCode::KeyX if self.mode == Mode::Walk => self.cycle_weapon(true),
            KeyCode::KeyZ if self.mode == Mode::Walk => self.reload_weapon(),
            KeyCode::KeyE | KeyCode::KeyQ if self.mode == Mode::Walk => {}
            // F gets in and out of a car (and boards an aircraft) on the ground.
            KeyCode::KeyF if self.mode.ground() => self.interact(),
            // K switches between on foot and a car at once, with no car to find.
            KeyCode::KeyK if self.mode.ground() => self.quick_car(),
            KeyCode::F7 if self.mode == Mode::Fly && !self.crashed => self.bail_out(),
            KeyCode::F7 if self.mode == Mode::Drive => self.leave_car(),
            KeyCode::KeyB if self.mode == Mode::Drive => self.honk(),
            KeyCode::KeyL if self.mode == Mode::Drive => self.toggle_car_lights(),
            KeyCode::KeyC if self.mode.ground() || self.mode == Mode::Fall => self.toggle_ground_view(),
            KeyCode::KeyC => self.next_view(),
            KeyCode::F6 if self.mode == Mode::Fly && !self.crashed => self.toggle_tail_view(),
            KeyCode::KeyF if !self.crashed => self.plane.set_flaps(1),
            KeyCode::KeyV if self.mode.ground() || self.mode == Mode::Fall => self.toggle_ground_view(),
            KeyCode::KeyV if !self.crashed => self.plane.set_flaps(-1),
            // In flight E is the right rudder: it only climbs out once the
            // aircraft has stopped on the ground. Bailing out in the air is F7
            // or the gamepad's Y on its own, so a rudder kick never throws the
            // pilot out.
            KeyCode::KeyE if self.mode == Mode::Fly => {
                if !self.crashed && exit_aircraft_allowed(self.plane.on_ground, self.plane.vel.length()) {
                    self.exit_aircraft();
                }
            }
            KeyCode::KeyL if !self.crashed => self.plane.toggle_gear(),
            KeyCode::Slash if !self.crashed => self.plane.toggle_speedbrake(),
            KeyCode::Digit6 if !self.crashed && self.model.pieces.iter().any(|p| p.anim.uses(airframe::Input::Canopy)) => {
                self.plane.toggle_canopy();
                self.status = if self.plane.canopy_open { t!("game.canopy_open") } else { t!("game.canopy_shut") }.into();
                self.status_until = self.real + 3.0;
            }
            KeyCode::Digit1 if !self.crashed => {
                self.plane.next_engines();
                if let Some((name, lit, _)) = self.plane.engines() {
                    self.status = t!("game.engines_burning", name, lit);
                    self.status_until = self.real + 3.0;
                }
            }
            KeyCode::Backspace if !self.crashed => self.plane.stage_sep(),
            KeyCode::Digit2 if !self.crashed => self.plane.toggle_autoland(),
            KeyCode::Digit3 if !self.crashed => {
                if !self.missiles_ok() {
                    self.status = self.missiles_refusal().into();
                } else {
                    let on = self.weapons.toggle_arm();
                    self.status = if on { t!("game.master_arm_on") } else { t!("game.master_arm_off") }.into();
                }
                self.status_until = self.real + 3.0;
            }
            KeyCode::Digit4 if !self.crashed => {
                if !self.missiles_ok() {
                    self.status = self.missiles_refusal().into();
                } else {
                    self.weapons.request_cycle();
                }
                self.status_until = self.real + 3.0;
            }
            KeyCode::Digit5 if !self.crashed => {
                if !self.missiles_ok() {
                    self.status = self.missiles_refusal().into();
                } else {
                    self.weapons.request_fire();
                }
                self.status_until = self.real + 3.0;
            }
            KeyCode::KeyG => {
                self.goto_open = true;
                self.goto_text.clear();
            }
            KeyCode::KeyT | KeyCode::KeyY | KeyCode::KeyN | KeyCode::KeyM if !self.arcade => self.arcade_only(t!("game.the_weather_and_time_keys")),
            KeyCode::KeyT | KeyCode::KeyY => {
                // Setting the time by hand leaves real time.
                self.wx.real_time = false;
                self.utc = (self.utc + if code == KeyCode::KeyT { 0.5 } else { -0.5 }).rem_euclid(24.0);
            }
            KeyCode::KeyN => self.wx.clouds = (self.wx.clouds + 0.1).min(1.0),
            KeyCode::KeyM => self.wx.clouds = (self.wx.clouds - 0.1).max(0.0),
            KeyCode::F3 => self.toolbar_act(flightui::Bar::Page(menu::Page::Weather)),
            KeyCode::KeyP => self.paused = !self.paused,
            // h toggles the hud of the current view.
            KeyCode::KeyH if self.mode == Mode::Fly && self.cam_mode == 1 => self.hud_cockpit = !self.hud_cockpit,
            KeyCode::KeyH => self.show_hud = !self.show_hud,
            KeyCode::Backquote => self.minimap.visible = !self.minimap.visible,
            KeyCode::KeyJ => self.minimap.toggle_full(),
            KeyCode::Insert => {
                self.plane.pair_off[1] = [false; 2];
                let m = &mut self.plane.sys.elec.master;
                *m = !*m;
                self.status = if *m { t!("game.battery_master_on") } else { t!("game.battery_master_off") }.into();
                self.status_until = self.real + 3.0;
            }
            KeyCode::KeyI => {
                self.plane.pair_off[0] = [false; 2];
                self.plane.ignition = !self.plane.ignition;
                let on = self.plane.ignition;
                self.status = if self.spec.is_jet() {
                    if on { t!("game.fuel_control_switches_run") } else { t!("game.fuel_control_switches_cutoff") }
                } else if on {
                    t!("game.magnetos_on")
                } else {
                    t!("game.magnetos_off")
                }
                .into();
                self.status_until = self.real + 3.0;
            }
            KeyCode::KeyO if self.spec.is_jet() => {
                self.plane.starter_on = true;
                self.status = t!("game.starters_engaged").into();
                self.status_until = self.real + 3.0;
            }
            KeyCode::F4 => {
                let on = self.plane.running || self.plane.starter_on;
                if on { self.plane.stop_engine() } else { self.plane.start_engine() }
                self.status = if on { t!("game.engine_shut_down") } else { t!("game.starting_the_engine") }.into();
                self.status_until = self.real + 3.0;
            }
            KeyCode::KeyX => {
                self.radios.baro = None;
                self.status = t!("game.altimeter_set_to_the_qnh", self.wx.qnh);
                self.status_until = self.real + 3.0;
            }
            KeyCode::Period => {
                self.plane.parking_brake = !self.plane.parking_brake;
                self.status = if self.plane.parking_brake { t!("game.parking_brake_set") } else { t!("game.parking_brake_released") }.into();
                self.status_until = self.real + 2.0;
            }
            KeyCode::F5 if !self.crashed => self.ap_toggle(),
            KeyCode::Digit7 if !self.crashed => self.ap_lat(autopilot::Lat::Hdg),
            KeyCode::Digit8 if !self.crashed => self.ap_lat(autopilot::Lat::Nav),
            KeyCode::Digit9 if !self.crashed => self.ap_lat(autopilot::Lat::Apr),
            KeyCode::Digit0 if !self.crashed => self.ap_vert(autopilot::Vert::Alt),
            KeyCode::Minus | KeyCode::Equal => {
                let d = if code == KeyCode::Minus { -5.0 } else { 5.0 };
                self.ap.hdg = (self.ap.hdg + d).rem_euclid(360.0);
                self.status = t!("game.heading_bug", self.ap.hdg);
                self.status_until = self.real + 2.0;
            }
            KeyCode::Semicolon | KeyCode::Quote => {
                let d = if code == KeyCode::Semicolon { -100.0 } else { 100.0 };
                self.ap.alt = (((self.ap.alt * 3.28084 / 100.0).round() * 100.0 + d).max(0.0)) / 3.28084;
                self.status = t!("game.altitude_preselect_ft", self.ap.alt * 3.28084);
                self.status_until = self.real + 2.0;
            }
            KeyCode::KeyK if !self.crashed => {
                self.gauges.sync_dg(&self.plane);
                self.status = t!("game.heading_indicator_set_to_the").into();
                self.status_until = self.real + 2.0;
            }
            KeyCode::KeyU => {
                self.sound_on = !self.sound_on;
                self.status = if self.sound_on { t!("game.sound_on") } else { t!("game.sound_off") }.into();
                self.status_until = self.real + 2.0;
            }
            KeyCode::F1 => self.show_help = !self.show_help,
            KeyCode::F2 => {
                    self.gfx.taa = !self.gfx.taa;
                    self.gfx.save();
                }
            KeyCode::F12 => {
                let p = PathBuf::from(format!("screenshot-{}.png", self.frame));
                self.shots.insert(0, (0.0, p, None));
            }
            _ => {}
        }
    }

    /// Esc or the gamepad's B on the start menu: a step back towards the
    /// main menu (which stays put: Quit is a button of its own).
    fn menu_back(&mut self) {
        use menu::Screen;
        match self.menu.screen {
            Screen::Main => return,
            Screen::Aircraft => self.aircraft_back(),
            Screen::Fly => self.menu.screen = Screen::Main,
            Screen::Settings => self.menu.screen = self.menu.set_back,
        }
        self.pad_home = true;
        self.egui_ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }

    /// Open or close the pause menu. The game stops while it is open.
    fn set_pause_menu(&mut self, open: bool) {
        if open == self.pause_open || self.mode != Mode::Fly {
            return;
        }
        self.cancel_cockpit_input();
        self.pause_open = open;
        self.radial.open = false;
        self.pause_page = menu::Page::Game;
        self.pad_home = open;
        self.drag = false;
        self.show_help = false;
        // A button or slider left focused would keep the keys from the aircraft.
        self.egui_ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }

    /// Esc, or the pad's Menu on the ground: save the run and go back to the
    /// start menu, which offers it again under Continue, on foot, in a car or
    /// flying. (In flight the pad's Menu still pauses, with the settings,
    /// failures and the way off the aircraft.)
    fn to_main_menu(&mut self) {
        if self.mode == Mode::Menu {
            return;
        }
        // A fall or a car bailout is transient and has no resume state: keep
        // the previous save rather than writing the body down in mid-air, in
        // open water or mid-roll.
        if self.mode != Mode::Fall && self.character.car_bailout.is_none() {
            self.save_now();
            self.save = Some(self.snapshot());
        }
        self.pause_open = false;
        self.paused = false;
        self.cancel_cockpit_input();
        self.radial.open = false;
        self.info_open = false;
        self.goto_open = false;
        self.minimap.full = false;
        self.show_help = false;
        (self.pad_car_throttle, self.pad_car_brake, self.pad_car_handbrake, self.pad_ground_sprint) = (false, false, false, false);
        let (lat, lon, _) = geo::pos_to_lla(self.focus_pos());
        self.menu.look_at(lat.to_degrees(), lon.to_degrees(), 60_000.0);
        self.menu.pick = Some((lat.to_degrees(), lon.to_degrees()));
        self.menu.hour = (self.utc + lon.to_degrees() / 15.0).rem_euclid(24.0);
        self.menu.starting = false;
        self.menu.screen = menu::Screen::Main;
        self.mode = Mode::Menu;
        self.pad_home = true;
    }

    /// Back to the globe, looking at where we were.
    fn to_globe(&mut self) {
        self.set_pause_menu(false);
        self.info_open = false;
        let (lat, lon, _) = geo::pos_to_lla(self.plane.pos);
        self.menu.look_at(lat.to_degrees(), lon.to_degrees(), 60_000.0);
        self.menu.pick = Some((lat.to_degrees(), lon.to_degrees()));
        self.menu.hour = (self.utc + lon.to_degrees() / 15.0).rem_euclid(24.0);
        self.menu.starting = false;
        self.menu.screen = menu::Screen::Fly;
        self.mode = Mode::Menu;
    }

    /// A fresh aircraft in the air over where we are (or where we crashed), on the same heading.
    fn respawn_here(&mut self) {
        let (lat, lon, h) = geo::pos_to_lla(if self.crashed { self.crash.as_ref().map(|c| c.site).unwrap_or(self.plane.pos) } else { self.plane.pos });
        let g = self.world.ground(lat, lon).map(|g| g.h).unwrap_or(h);
        let hd = self.plane.forward().dot(geo::enu(self.plane.pos).0).atan2(self.plane.forward().dot(geo::enu(self.plane.pos).1));
        self.respawn(lat, lon, g + 420.0, hd);
    }

    /// Fly from a known spot: its ground height is looked up in the background,
    /// then the aircraft appears above it (see `goto_rx`).
    fn fly_to(&mut self, lat: f64, lon: f64, name: &str) {
        self.status = t!("game.flying_to", i18n::tr_en_owned(name));
        self.status_until = self.real + 30.0;
        let (tx, rx) = std::sync::mpsc::channel();
        let src = self.src.clone();
        let name = name.to_string();
        let flat = self.world.flat;
        std::thread::spawn(move || {
            let h = if flat.is_some() { flat.unwrap_or(0.0) } else { ground_elev(&src, lat, lon) };
            let _ = tx.send(Some((lat, lon, h, name)));
        });
        self.goto_rx = Some(rx);
    }

    /// Input for the UI, minus Tab: that opens and closes the menu here, not
    /// egui's keyboard focus (which would then keep keys from the aircraft).
    fn egui_input(&mut self) -> egui::RawInput {
        // shrink the ui to fit short windows instead of letting panels overlap.
        let native = self.window.scale_factor() as f32;
        let h = self.window.inner_size().height as f32;
        let ppp = (h / UI_MIN_H).clamp(0.75, native.max(0.75));
        let zoom = ppp / native;
        if (self.egui_ctx.zoom_factor() - zoom).abs() > 1e-3 {
            self.egui_ctx.set_zoom_factor(zoom);
        }
        let mut raw = self.egui_state.take_egui_input(&self.window);
        if !self.egui_ctx.text_edit_focused() {
            raw.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Tab, .. }));
        }
        raw.events.append(&mut self.pad_events);
        // --cursor points the UI too, for scripted screenshots of it.
        if let Some((x, y)) = self.script_cursor {
            raw.events.push(egui::Event::PointerMoved(egui::pos2(x as f32 / ppp, y as f32 / ppp)));
        }
        // The pad works the game whether or not the window has the keyboard,
        // and egui only lets a focused slider take the arrows in a focused window.
        if padui::active() {
            raw.focused = true;
        }
        raw
    }

    /// At the start of a UI pass: a gamepad move out of a text box (the box
    /// itself would keep the arrow keys).
    /// Text boxes are passed over: a pad cannot type, and a slider's number
    /// box would otherwise keep left and right from the slider. (A widget
    /// only shows as a text box the pass after it takes the focus.)
    fn pad_pass(&mut self, ctx: &egui::Context) {
        padui::begin_pass();
        if let Some(d) = self.pad_move.take() {
            ctx.memory_mut(|m| m.move_focus(d));
        }
        if let Some((d, stage, hops)) = self.pad_skip {
            self.pad_skip = if stage < 2 {
                Some((d, stage + 1, hops))
            } else if ctx.text_edit_focused() && hops < 6 {
                ctx.memory_mut(|m| m.move_focus(d));
                Some((d, 1, hops + 1))
            } else {
                None
            };
        }
    }

    /// Whether this is the widget to pick out for the gamepad (once asked for).
    fn pad_home_focus(&mut self, resp: &egui::Response) {
        if self.pad_home && padui::active() {
            resp.request_focus();
            self.pad_home = false;
        }
    }

    /// Menu: choose a spot on the globe and look its name up in the background.
    fn pick(&mut self, lat: f64, lon: f64) {
        self.menu.pick = Some((lat, lon));
        self.menu.airport = None;
        self.menu.runway = None;
        self.menu.pick_name = match menu::Menu::near_city(lat, lon) {
            Some((name, d)) if d < 40_000.0 => tr_en(name).to_string(),
            Some((name, d)) if d < 400_000.0 => t!("game.km_from", d / 1000.0, if crate::i18n::locale() == "fr" { crate::i18n::de_place(tr_en(name)) } else { tr_en(name).to_string() }),
            _ => String::new(),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let src = self.src.clone();
        std::thread::spawn(move || {
            let url = format!("https://nominatim.openstreetmap.org/reverse?format=json&zoom=12&accept-language={}&lat={lat:.5}&lon={lon:.5}", i18n::lang().code());
            let name = src.fetch.get(&url).ok().and_then(|d| serde_json::from_slice::<serde_json::Value>(&d).ok()).and_then(|j| j["display_name"].as_str().map(String::from));
            if let Some(n) = name {
                let _ = tx.send(n);
            }
        });
        self.name_rx = Some(rx);
    }

    /// Menu: choose an airport to start at.
    fn choose_airport(&mut self, i: u32) {
        let a = &airports::Db::get().apts[i as usize];
        self.menu.look_at(a.lat, a.lon, self.menu.alt.min(25_000.0));
        self.menu.pick = Some((a.lat, a.lon));
        self.menu.pick_name = format!("{} {} ({}, {})", a.code(), a.name, a.city, a.country);
        if self.menu.airport != Some(i) {
            self.menu.runway = None;
        }
        self.menu.airport = Some(i);
        self.name_rx = None;
    }

    /// Menu: take off at the chosen spot (once its ground height is known).
    fn begin(&mut self) {
        let Some((lat, lon)) = self.menu.pick else { return };
        if self.menu.starting {
            return;
        }
        self.set_aircraft(aircraft::nth(self.menu.aircraft));
        // remember the start for next time.
        let db = airports::Db::get();
        self.last_start = Some(settings::LastStart {
            lat,
            lon,
            name: self.menu.pick_name.clone(),
            airport: self.menu.airport.map(|i| db.apts[i as usize].ident.clone()),
            start: match self.menu.start {
                menu::Start::Runway => "runway",
                menu::Start::Approach => "approach",
                menu::Start::Overhead => "overhead",
            }
            .into(),
            runway: self.menu.runway.clone(),
            aircraft: aircraft::nth(self.menu.aircraft).keys.first().copied().unwrap_or("c172").into(),
        });
        self.keep_settings(true);
        if self.start_mode == StartMode::Plane {
            if let Some(i) = self.menu.airport.filter(|_| self.menu.start != menu::Start::Overhead) {
                self.start_airport(i, self.menu.runway.clone(), self.menu.start == menu::Start::Approach, false);
                return;
            }
        }
        // Normal map starts spawn on foot; an explicit --start plane keeps the aircraft.
        self.start_on_foot = self.start_mode != StartMode::Plane;
        self.menu.starting = true;
        let (tx, rx) = std::sync::mpsc::channel();
        let src = self.src.clone();
        let flat = self.world.flat;
        std::thread::spawn(move || {
            let _ = tx.send((lat, lon, if flat.is_some() { flat.unwrap_or(0.0) } else { ground_elev(&src, lat, lon) }));
        });
        self.start_rx = Some(rx);
    }

    /// Particles live in a frame anchored near the action; move it if the action has moved on.
    /// Advances the birds (birds.rs) around the camera; returns their strikes.
    fn step_birds(&mut self, dt: f64) -> Vec<birds::Strike> {
        let level = self.birds_level.unwrap_or(self.gfx_eff.birds);
        let sun = self.sun_dir();
        let (utc, doy, rain, conv) = (self.utc, self.doy, self.wx.rain as f64, self.wx.convection());
        let world = &self.world;
        let wx = &self.wx;
        let ground = |p: DVec3| {
            let (la, lo, _) = geo::pos_to_lla(p);
            world.ground(la, lo).map(|g| g.h)
        };
        let place = |p: DVec3| {
            let (la, lo, _) = geo::pos_to_lla(p);
            world.ground(la, lo)?;
            // The share of water round about: the point and eight more 800 m out.
            let (e, n, _) = geo::enu(p);
            let mut wet = 0;
            let mut seen = 0;
            for k in 0..9 {
                let a = k as f64 * std::f64::consts::TAU / 8.0;
                let q = if k == 8 { p } else { p + (e * a.sin() + n * a.cos()) * 800.0 };
                let (qa, qo, _) = geo::pos_to_lla(q);
                if let Some(g) = world.ground(qa, qo) {
                    seen += 1;
                    wet += g.water as i32;
                }
            }
            Some(birds::Place {
                lat: la.to_degrees(),
                doy,
                hour: (utc + lo.to_degrees() / 15.0).rem_euclid(24.0),
                sun: p.normalize().dot(sun),
                water: if seen > 0 { wet as f64 / seen as f64 } else { 0.0 },
                convection: conv,
                rain,
            })
        };
        let t = self.time;
        let thermal = |p: DVec3, agl: f64| wx.thermal(p, agl, t);
        let wind = |p: DVec3, agl: f64| wx.steady(p, agl);
        let env = birds::Env { place: &place, ground: &ground, thermal: &thermal, wind: &wind };
        // (The aircraft's shape for the strike test, made once per type.)
        if self.bird_shape.0 != self.spec.keys[0] {
            self.bird_shape = (self.spec.keys[0], birds::Shape::of(self.spec));
        }
        let plane = birds::Aircraft {
            pos: self.focus_pos(),
            vel: self.plane.vel,
            rot: self.plane.rot,
            shape: &self.bird_shape.1,
            flying: !self.crashed && self.mode == Mode::Fly,
        };
        // (Last frame's camera: this frame's is placed after the physics.)
        self.birds.step(dt, self.prev_cam, level, &plane, &env)
    }

    /// A bird hit the aircraft: a thud, a burst of feathers, a note. No damage.
    fn bird_strike(&mut self, s: birds::Strike, femit: &mut Vec<(DVec3, render::Particle)>) {
        // (Where it met the aircraft's box, back in the planet frame.)
        let at = self.plane.pos + self.plane.rot * s.at.as_dvec3();
        log::info!("bird strike: a {} at {:.0} m/s, body frame {:.1?}", s.kind.spec().name, s.speed, s.at);
        self.anchor_fx(at);
        let sp = s.kind.spec();
        // Pale or dark feathers, as the bird was.
        let shade = match s.kind {
            birds::Kind::Gull => 0.85,
            birds::Kind::Goose => 0.45,
            birds::Kind::Buzzard => 0.35,
            _ => 0.06,
        };
        let n = (12.0 + 40.0 * sp.mass.sqrt()) as usize;
        let v = self.plane.vel.as_vec3();
        for _ in 0..n {
            let r = &mut self.rng;
            femit.push((at, render::Particle { vel: (v * r.range(0.2, 0.7) + r.dir() * r.range(1.0, 5.0)).into(), life: r.range(4.0, 9.0), size0: r.range(0.03, 0.08) * sp.span.sqrt() as f32, size1: r.range(0.04, 0.1) * sp.span.sqrt() as f32, kind: crash::FEATHER, drag: r.range(1.5, 3.0), seed: r.f(), temp: shade * r.range(0.8, 1.1), alpha: 1.0, ..Default::default() }));
        }
        // A puff of down, carried off in the slipstream: what the eye catches.
        for _ in 0..3 {
            let r = &mut self.rng;
            let k = sp.span.sqrt() as f32;
            femit.push((at, render::Particle { vel: (v * r.range(0.3, 0.6) + r.dir() * 2.0).into(), life: r.range(0.5, 0.9), size0: 0.4 * k, size1: r.range(1.5, 2.5) * k, kind: crash::MIST, drag: 2.5, seed: r.f(), alpha: 0.35, ..Default::default() }));
        }
        if let Some(a) = &self.audio {
            a.event(audio::Event::Bump(birds::thud(&s)));
        }
        self.flash.push((t!("game.bird_strike").to_string(), self.real));
    }

    fn anchor_fx(&mut self, at: DVec3) {
        self.anchor_fx_within(at, 800.0);
    }

    /// The same, keeping the effects within `reach` of the anchor. On the
    /// ground the action is close by and the smoke volume round the anchor
    /// is only some 300 m across, so it is moved sooner (`firefight.rs`).
    fn anchor_fx_within(&mut self, at: DVec3, reach: f64) {
        let stale = self.crash.as_ref().map(|c| c.time > 90.0).unwrap_or(true);
        if stale && (self.fx_anchor - at).length() > reach {
            // Live particles are carried over into the new frame.
            self.fx_shift += self.fx_anchor - at;
            self.crash = None;
            self.fx_anchor = at;
        }
    }

    /// A weapon-system event: status messages, the launch sound, and a
    /// missile's detonation in the particle system.
    fn weapon_event(&mut self, ev: weapons::Event, femit: &mut Vec<(DVec3, render::Particle)>) {
        use weapons::Refusal;
        match ev {
            weapons::Event::Locked => {
                self.status = t!("game.target_locked").into();
                self.status_until = self.real + 2.0;
            }
            weapons::Event::Lost => {}
            weapons::Event::Fired { station } => {
                if let Some(a) = &self.audio {
                    a.event(audio::Event::Missile(1.0));
                }
                let name = self.weapons.station(station).map_or("AIM-9", |s| s.spec.name);
                self.flash.push((t!("game.missile_away", name), self.real));
            }
            weapons::Event::Refused(why) => {
                let msg = match why {
                    Refusal::NotArmed => t!("game.master_arm_off_2"),
                    Refusal::NoPower => t!("game.weapons_no_power"),
                    Refusal::NoLock => t!("game.no_lock"),
                    Refusal::NoMissiles => t!("game.no_missiles"),
                    Refusal::NoWeapons => t!("game.no_weapons_on_this_aircraft"),
                    Refusal::NoTarget => t!("game.no_target"),
                };
                self.flash.push((msg.into(), self.real));
            }
            weapons::Event::Blast { pos, power, size, .. } => {
                let near = 1.0 / (1.0 + ((self.cam_pos - pos).length() as f32 / 500.0).powi(2));
                if let Some(a) = &self.audio {
                    a.boom(power * (0.2 + 0.8 * near));
                }
                // A ground blast startles the crowd; there is no ground weapon
                // yet, so aircraft ordnance is the live gunfire source.
                self.world.crowd_gunfire(pos);
                // The flash lights the aircraft for a moment and, if the hit
                // is close, gives the airframe a jolt.
                self.weapon_flash = Some((pos, power, self.real));
                if (self.cam_pos - pos).length() < 800.0 {
                    self.plane.dmg.vibe = self.plane.dmg.vibe.max(power * 1.5);
                }
                self.anchor_fx(pos);
                self.blast_fx(pos, power, size, femit);
            }
        }
    }

    /// The fireball and smoke of a missile going off (or a target being hit).
    fn blast_fx(&mut self, at: DVec3, power: f32, size: f32, femit: &mut Vec<(DVec3, render::Particle)>) {
        let up = at.normalize();
        let p = power.max(0.3);
        let k = (0.7 + 0.15 * size).min(1.5);
        let r = &mut self.rng;
        femit.push((at, render::Particle { life: 0.3, size0: 12.0 * p * k, size1: 52.0 * p * k, kind: crash::FLASH, alpha: 2.0 * p, ..Default::default() }));
        // The fireball: overlapping hot blobs, thrown on with the wreckage.
        for _ in 0..30 {
            let d = r.dir();
            femit.push((at, render::Particle {
                vel: (d * r.range(14.0, 50.0) * p.sqrt() + up.as_vec3() * r.range(2.0, 11.0)).into(),
                life: r.range(1.8, 4.0),
                size0: r.range(2.5, 5.5) * p * k,
                size1: r.range(10.0, 24.0) * p * k,
                temp: r.range(2.2, 3.2),
                kind: crash::GAS,
                drag: r.range(1.2, 2.0),
                buoy: r.range(6.0, 12.0),
                seed: r.f(),
                alpha: r.range(0.75, 1.0),
                ..Default::default()
            }));
        }
        // Burning fragments and sparks tearing out through the fireball.
        for _ in 0..40 {
            let d = (r.dir() + up.as_vec3() * 0.6).normalize_or_zero();
            femit.push((at, render::Particle {
                vel: (d * r.range(20.0, 85.0) * p.sqrt()).into(),
                life: r.range(0.6, 2.2),
                size0: r.range(0.06, 0.16),
                size1: 0.03,
                kind: crash::SPARK,
                drag: r.range(0.3, 0.9),
                seed: r.f(),
                alpha: r.range(0.6, 1.0),
                ..Default::default()
            }));
        }
        // The smoke column left behind, and the fire under it, lingering.
        for _ in 0..20 {
            let d = r.dir();
            femit.push((at, render::Particle {
                vel: (d * r.range(3.0, 14.0) * p.sqrt() + up.as_vec3() * r.range(1.0, 6.0)).into(),
                life: r.range(6.0, 12.0),
                size0: r.range(3.0, 6.0) * p * k,
                size1: r.range(14.0, 32.0) * p * k,
                kind: crash::GAS,
                drag: r.range(0.7, 1.3),
                buoy: r.range(2.0, 6.0),
                seed: r.f(),
                alpha: r.range(0.35, 0.6),
                ..Default::default()
            }));
        }
    }

    /// Knock a building down, with any parts standing on it.
    /// `hit`: the aircraft itself went in (the wall shows its outline).
    /// `energy`: kinetic energy (J) of what hit it. A building only comes down
    /// as a whole when that is enough for its size (see `destruct::resistance`);
    /// less breaks out the part round the impact, and a mere fraction of it
    /// (a blast from the next lot, a lump of rubble) leaves a building alone.
    fn bring_down(&mut self, tile: geo::TileId, idx: usize, at: DVec3, vel: DVec3, energy: f64, hit: Option<destruct::Hitter>, femit: &mut Vec<(DVec3, render::Particle)>) {
        if hit.is_none() {
            if let Some((base, top, area)) = self.world.footprint(tile, idx) {
                let h = (top - base).max(3.0);
                if energy < 0.03 * destruct::resistance(h as f32, (area.max(25.0) as f64 * h) as f32) {
                    return;
                }
            }
        }
        self.break_building(tile, idx, at, vel, energy, hit, femit);
    }

    /// Break a building where it was hit, however small the blow: a rocket
    /// going off against a wall breaks out the part round it even in a
    /// tower (`destruct::collapse` sizes the hole from the energy).
    fn break_building(&mut self, tile: geo::TileId, idx: usize, at: DVec3, vel: DVec3, energy: f64, hit: Option<destruct::Hitter>, femit: &mut Vec<(DVec3, render::Particle)>) {
        let above = self.world.structure_of(tile, idx);
        let mut parts = Vec::new();
        for (t, i) in std::iter::once((tile, idx)).chain(above) {
            if let Some(w) = self.world.destroy_building(&self.r.queue, t, i) {
                parts.push(w);
            }
        }
        if parts.is_empty() {
            return;
        }
        // Under the 3D tiles the building is the mesh's: it is cut out of the
        // mesh, and its own walls and roof come down on the pieces, which
        // stand as high as it did.
        let rings = self.world.cut_rings(&parts, 2.0);
        let base = parts.iter().map(|w| w.base).fold(f64::MAX, f64::min);
        let photo = self.world.photo_mut().take_building(&rings, base);
        if let Some(src) = &photo {
            for (w, top) in parts.iter_mut().zip(&src.tops) {
                if let Some(t) = *top {
                    w.top = t.max(w.base + 3.0);
                    let top = w.top as f32;
                    w.tiers.retain(|z| z.1 < top - 1.0);
                }
            }
            log::info!("3D tiles: building cut out, {} tiles, {} triangles", src.tiles.len(), src.tiles.iter().map(|t| t.tris.len()).sum::<usize>());
        }
        self.destr.collapse(&parts, at, vel, energy, hit, photo.as_ref(), femit);
    }

    /// The wreck is made of what was left of the aircraft: every group's mesh
    /// is rebuilt without the pieces that had already gone, and cut along its
    /// breaks. Returns the break each group keeps showing.
    fn wreck_meshes(&mut self) -> Vec<[Tear; 2]> {
        let dm = self.plane.dmg;
        let mut out = vec![[Tear::NONE; 2]; airframe::N_GROUPS];
        for g in 0..airframe::N_GROUPS {
            let pieces: Vec<&airframe::Piece> = self.model.pieces.iter().filter(|p| p.group == g && !p.glass).collect();
            let changed = pieces.iter().any(|p| dm.hidden(p) || dm.tears_for(p).iter().any(|t| t.is_some()));
            if !changed {
                continue;
            }
            self.wreck_dirty = true;
            let mut m = airframe::Mesh::default();
            for p in &pieces {
                if dm.hidden(p) {
                    continue;
                }
                let tears = dm.tears_for(p);
                let primary = matches!(p.name, "left wing" | "right wing" | "stabiliser" | "blades");
                if primary {
                    out[g] = tears;
                }
                let base = m.v.len() as u32;
                m.v.extend_from_slice(&p.mesh.v);
                for t in p.mesh.i.chunks(3) {
                    let gone = t.iter().all(|&i| { let q = Vec3::from(p.mesh.v[i as usize].pos); tears.iter().any(|tr| !tr.keeps(q)) });
                    if !gone {
                        m.i.extend(t.iter().map(|i| i + base));
                    }
                }
            }
            if m.i.is_empty() {
                m = self.model.groups[g].clone();
            }
            self.r.replace_mesh(self.group_mesh[g], &m.v, &m.i);
        }
        out
    }
    fn restore_wreck_meshes(&mut self) {
        if self.wreck_dirty {
            for g in 0..airframe::N_GROUPS {
                let m = &self.model.groups[g];
                self.r.replace_mesh(self.group_mesh[g], &m.v, &m.i);
            }
            self.wreck_dirty = false;
        }
    }

    /// The cockpit warnings: stall, terrain ahead, nose dive, too low, sink
    /// rate, overspeed and gear up.
    fn warnings(&mut self) -> audio::Warn {
        let p = &self.plane;
        let mut w = audio::Warn::default();
        // (Nobody is aboard a rocket to be warned.)
        if self.crashed || self.mode == Mode::Menu || p.on_ground || p.spec.rocket().is_some() {
            return w;
        }
        let up = p.pos.normalize();
        let (la, lo, h) = geo::pos_to_lla(p.pos);
        let Some(g) = self.world.ground(la, lo) else { return w };
        let agl = h - g.h;
        if agl < 3.0 {
            return w;
        }
        let vs = p.vel.dot(up);
        let air = p.ias();
        let pitch = p.forward().dot(up).clamp(-1.0, 1.0).asin().to_degrees();
        if air > 8.0 {
            let sa = p.stall_alpha();
            w.stall = smoothstep(sa - 0.07, sa - 0.01, p.alpha.abs()) as f32;
        }
        let over = p.overspeed();
        if over > 0.0 {
            w.overspeed = (over / 13.0).clamp(0.1, 1.0) as f32;
        }
        // Going down nose first, steeply and fast.
        if vs < -10.0 {
            w.dive = smoothstep(-20.0, -55.0, pitch) as f32;
            if pitch < -22.0 || vs < -40.0 {
                w.dive = w.dive.max(0.2);
            }
        }
        // What is along the flight path in the next few seconds: ground, and
        // any building standing on it.
        let (mut tti, mut tower) = (f64::INFINITY, false);
        if p.vel.length() > 15.0 && agl < 1500.0 {
            for t in [0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 10.0, 12.0] {
                let (la, lo, h) = geo::pos_to_lla(p.pos + p.vel * t);
                let Some(g) = self.world.ground(la, lo) else { continue };
                let b = if h - g.h < 400.0 { self.world.building(la, lo).filter(|b| !b.bridge && h < b.top + 3.0 && h > b.base - 3.0) } else { None };
                if b.is_some() || h < g.h + 3.0 {
                    (tti, tower) = (t, b.is_some());
                    break;
                }
            }
        }
        // A gentle descent with the gear down is a landing, not a warning
        // (unless it is into a building).
        let landing = p.gear >= 1.0 && vs > -5.0 && !tower;
        let closing = if vs < -1.0 { agl / -vs } else { f64::INFINITY };
        let now = self.real;
        let trip = [
            !landing && (tti <= 5.0 || closing < 5.0),
            !landing && (tti <= 10.0 || (agl < 46.0 && vs < -1.5 && p.gear < 1.0)),
            !landing && agl < 600.0 && vs < -12.0,
            p.sys.powered() && p.gear < 1.0 && (agl < 150.0 && p.throttle < 0.35 || p.spec.id == 0 && p.flap_deg() > 20.0),
        ];
        for (t, on) in self.warn_t.iter_mut().zip(trip) {
            if on {
                *t = now;
            }
        }
        let held = |i: usize| now - self.warn_t[i] < 0.6;
        (w.pull_up, w.too_low, w.sink, w.gear) = (held(0), held(1), held(2), held(3));
        w
    }

    /// The camera's right vector, for placing world sounds in the stereo field.
    fn audio_right(&self, cam: DVec3) -> DVec3 {
        let up = cam.normalize_or_zero();
        self.cam_dir.cross(up).normalize_or_zero()
    }

    /// Tell the sound what the aircraft and the camera are doing.
    fn update_audio(&mut self, cam: DVec3, fire: f32, in_menu: bool, c: &Controls, dt: f64, scrape: f32) {
        self.warn = if dt > 0.0 { self.warnings() } else { audio::Warn::default() };
        let (aircraft_live, master) = audio_levels(self.mode, self.crashed, in_menu, dt, self.sound_on, self.volume);
        let live = aircraft_live > 0.5;
        if live {
            self.warn.seeker = self.weapons.seeker_tone;
            self.warn.ap_off = self.real - self.ap_off_t < 1.5;
        }
        let p = &self.plane;
        let up = p.pos.normalize();
        let vs = p.vel.dot(up);
        let air = p.airspeed().length();
        // Jolts: quick changes in load stand out from a slow-following copy.
        let dg = p.g_load - self.g_slow;
        self.g_slow += dg * (dt * 8.0).min(1.0);
        let jolt = if live && !p.on_ground { dg.abs() } else { 0.0 };
        let mut events = Vec::new();
        if live {
            if jolt > 0.35 && self.real - self.last_bump > 0.15 {
                self.last_bump = self.real;
                events.push(audio::Event::Bump(((jolt - 0.2) * 1.5) as f32));
            }
            if p.on_ground && !self.was_ground {
                events.push(audio::Event::Touch((-self.prev_vs).max(0.5) as f32));
            }
            if (p.gear - self.prev_gear).abs() < 0.1 {
                if p.gear >= 1.0 && self.prev_gear < 1.0 {
                    events.push(audio::Event::Clunk(1.0));
                } else if p.gear <= 0.0 && self.prev_gear > 0.0 {
                    events.push(audio::Event::Clunk(0.8));
                } else if (self.prev_gear >= 1.0 || self.prev_gear <= 0.0) && p.gear > 0.0 && p.gear < 1.0 {
                    events.push(audio::Event::Clunk(0.4));
                }
            }
        }
        let gear_moving = live && p.gear > 0.0 && p.gear < 1.0 && p.gear != self.prev_gear;
        let flaps_moving = live && p.flaps != self.prev_flaps;
        (self.was_ground, self.prev_vs, self.prev_gear, self.prev_flaps) = (p.on_ground, vs, p.gear, p.flaps);
        let sa = p.stall_alpha();
        let ground_speed = (p.vel - up * vs).length();
        // The sound was tuned on the light single: a jet's airflow is scaled to match.
        let jet = !matches!(p.spec.sound, aircraft::Sound::Piston | aircraft::Sound::Rocket);
        let sk = if jet { 0.45 } else { 1.0 };
        let params = audio::Params {
            live: if live { 1.0 } else { 0.0 },
            master,
            rpm: (p.prop_rate * 60.0 / std::f64::consts::TAU) as f32,
            power: p.power as f32,
            throttle: p.throttle as f32,
            health: p.dmg.engine,
            prop: p.dmg.prop,
            airspeed: (if jet { p.ias() } else { air } * sk) as f32,
            vne: (p.spec.vne * sk) as f32,
            jet: if jet { 1.0 } else { 0.0 },
            n1: p.n1 as f32,
            fighter: match p.spec.sound { aircraft::Sound::Fighter => 1.0, aircraft::Sound::Turbojet => 2.0, _ => 0.0 },
            burner: p.burner as f32,
            four: if matches!(&p.spec.engine, aircraft::Engine::Fan(f) if f.n >= 4) { 1.0 } else { 0.0 },
            rocket: if matches!(p.spec.sound, aircraft::Sound::Rocket) { p.n1 as f32 } else { 0.0 },
            air: (plane::density(geo::pos_to_lla(p.pos).2) / plane::RHO0) as f32,
            g_load: p.g_load as f32,
            rough: p.air.sigma_w as f32,
            jolt: jolt as f32,
            buffet: if p.on_ground { 0.0 } else { (smoothstep(sa - 0.07, sa + 0.03, p.alpha.abs()) * smoothstep(10.0, 35.0, air)) as f32 },
            flutter: p.dmg.flutter,
            gear: p.gear as f32,
            gear_moving: if gear_moving { 1.0 } else { 0.0 },
            flaps: p.flaps as f32,
            flaps_moving: if flaps_moving { 1.0 } else { 0.0 },
            rolling: if p.on_ground { ground_speed as f32 } else { 0.0 },
            braking: if c.brake && p.on_ground { 1.0 } else { 0.0 },
            scrape,
            foliage: p.brushes.min(1.0) as f32,
            cracked: if p.dmg.crack[2] > 0.0 { 1.0 } else { 0.0 },
            cabin: if self.mode == Mode::Fly && self.cam_mode == 1 && !self.crashed && !in_menu { 1.0 } else { 0.0 },
            dist: (cam - p.pos).length() as f32,
            fire,
            rain: if in_menu { 0.0 } else { self.cam_rain },
            hail: if in_menu { 0.0 } else { self.cam_hail },
            warn: self.warn,
        };
        if let Some(a) = &self.audio {
            for e in events {
                a.event(e);
            }
            a.set(params);
            // The ground mix: the player's car and the nearest traffic, panned
            // around the camera. Silent in flight and in the menus.
            let ground_live = !self.crashed && !in_menu && dt > 0.0 && (self.mode.ground() || self.mode == Mode::Fall);
            let car = if ground_live {
                self.vehicle.as_ref().or_else(|| self.last_car.as_ref().filter(|v| v.speed().abs() > 0.3)).map(|v| audio::CarAudio {
                    pos: v.pos,
                    speed: v.speed() as f32,
                    rpm: v.rpm as f32,
                    load: v.load,
                    braking: v.brake,
                    handbrake: v.handbrake,
                    health: v.damage.health / vehicle::MAX_HEALTH,
                    surface: self.world.surface_at(v.pos).map_or(surface::Surface::Asphalt, |s| s.kind),
                })
            } else {
                None
            };
            let mut traffic = Vec::new();
            if ground_live {
                let focus = car.as_ref().map_or(self.character.pos, |c| c.pos);
                let mut bodies = Vec::new();
                self.world.traffic_bodies_near(focus, 140.0, &mut bodies);
                for b in &bodies {
                    let speed = b.velocity.length() as f32;
                    if b.kind == world::TrafficKind::Moving && speed > 0.4 {
                        traffic.push(audio::Emitter { pos: b.pos, kind: audio::EmitterKind::Traffic, speed, load: (speed / 22.0).min(1.0) });
                    }
                }
            }
            let mut sirens = Vec::new();
            if ground_live {
                self.law_audio(&mut sirens, &mut traffic);
            }
            let fall_wind = self.character.fall.is_some().then(|| self.character.vel.length() as f32).unwrap_or(0.0);
            a.set_world(audio::WorldAudio { cam, right: self.audio_right(cam), car, traffic, live: if ground_live { 1.0 } else { 0.0 }, wind: fall_wind, crowd: if ground_live { self.world.crowd_level } else { 0.0 }, sirens });
        }
    }

    /// The settings worth keeping, as they are now.
    fn live_settings(&self) -> settings::Settings {
        settings::Settings { lang: self.prefs_lang, sound_on: self.sound_on, volume: self.volume, cam_mode: self.cam_mode, cockpit_fov: self.cockpit_fov, look_sens: self.look_sens, invert_look_cockpit: self.invert_look_cockpit, invert_look_outside_x: self.invert_look_outside_x, invert_look_outside_y: self.invert_look_outside_y, show_hud: self.show_hud, hud_cockpit: self.hud_cockpit, path_marker: self.path_marker, minimap: self.minimap.visible, landing_guidance: self.minimap.landing_guidance, arcade: self.arcade, minimap_plan: self.minimap.plan, minimap_heading_up: self.minimap.heading_up, minimap_zoom: self.minimap.zoom, minimap_size: self.minimap.size.x, minimap_height: self.minimap.size.y, map_airports: self.minimap.layers.airports, map_navaids: self.minimap.layers.navaids, taa: self.gfx.taa, live_weather: self.wx.live, real_time: self.wx.real_time, snow: self.snow, last: self.last_start.clone(), multiplayer: self.mp_on || self.mp_held, mp_server: self.mp_server.clone(), mp_name: self.mp_name.clone(), ground_first_person: self.ground_first_person, avatar_style: self.avatar_style, autosave: self.autosave }
    }

    /// Saves the settings when they have changed (looked at once a second,
    /// so dragging a slider does not write the file every frame).
    fn keep_settings(&mut self, now: bool) {
        if std::env::args().any(|a| a == "--headless" || a == "--shot" || a == "--record" || a == "--bench") { return; }
        if !now && self.real - self.prefs_t < 1.0 {
            return;
        }
        self.prefs_t = self.real;
        let s = self.live_settings();
        if s != self.prefs {
            s.save();
            self.prefs = s;
        }
        let stamp = self.binds.stamp();
        if self.binds_stamp.is_empty() {
            self.binds_stamp = stamp;
        } else if stamp != self.binds_stamp {
            self.binds.save();
            self.binds_stamp = stamp;
        }
    }

    /// The languages found in `assets/locales`, as selectable buttons, and a
    /// button to read the `.lng` files again (a new or edited translation).
    fn language_picker(&mut self, ui: &mut egui::Ui) {
        let mut cur = i18n::lang();
        menu::segments(ui, |ui| {
            for l in i18n::Lang::all() {
                menu::seg(ui, &mut cur, l, l.name());
            }
        });
        if ui.small_button(t!("settings.reload_languages")).on_hover_text(t!("settings.reload_languages_hint")).clicked() {
            i18n::reload();
            cur = i18n::lang();
        }
        if cur != i18n::lang() {
            i18n::set_lang(cur);
            self.prefs_lang = Some(cur);
        }
    }

    fn frame(&mut self) {
        self.sync_mouse_capture();
        self.keep_settings(false);
        self.random_failures();
        if let Some(err) = self.r.take_gpu_error() {
            eprintln!("GPU error: {err}");
            self.status = format!("GPU error: {err}");
            self.status_until = self.real + 15.0;
        }
        if self.r.is_device_lost() {
            eprintln!("GPU device lost; exiting cleanly.");
            self.quit = true;
            return;
        }
        let now = Instant::now();
        crate::gputime::cpu_begin();
        let raw_dt = (now - self.last).as_secs_f64();
        let mut dt_real = raw_dt.min(0.25);
        if self.fps_log.0 {
            let l = &mut self.fps_log;
            l.2 += 1;
            l.3 = l.3.max(raw_dt);
            let el = (now - l.1).as_secs_f64();
            if el >= 1.0 {
                let n = l.2 as f64;
                let st = std::mem::take(&mut self.r.stats);
                log::info!("{:.1} fps avg ({:.1} ms), slowest frame {:.1} ms | game {:.1}  wait-gpu {:.1}  encode {:.1}  submit {:.1} ms", n / el, el / n * 1000.0, l.3 * 1000.0, st[0] / n * 1000.0, st[1] / n * 1000.0, st[2] / n * 1000.0, st[3] / n * 1000.0);
                (l.1, l.2, l.3) = (now, 0, 0.0);
            }
        }
        if self.record.is_some() {
            // Frozen for a few wall-clock seconds so the city streams in first.
            dt_real = if self.rec_t0.elapsed().as_secs_f64() < 8.0 { 0.0 } else { 1.0 / REC_FPS };
        }
        self.last = now;
        self.real += dt_real;
        self.frame += 1;
        if self.frame > 1 && let Some(b) = &mut self.bench {
            let size = (self.r.config.width, self.r.config.height);
            if b.frame(raw_dt, &self.r.gpu.name, size, &self.gfx) {
                self.quit = true;
            }
        }
        // A headless run with --hold and no screenshots or recording is a
        // scripted smoke run: the hold is how long it lasts, then it quits.
        // --bailout instead runs until the scripted fall has landed (or a
        // generous ceiling passes), so the whole freefall and canopy are
        // exercised.
        if self.r.headless && self.shots.is_empty() && self.record.is_none() && self.bench.is_none() {
            if self.bailout_at.is_some() {
                if self.bailout_finished || self.real > 240.0 {
                    self.quit = true;
                }
            } else if self.car_bailout_at.is_some() {
                if self.car_bailout_finished || self.real > 60.0 {
                    self.quit = true;
                }
            } else if let Some(t0) = self.quick_car_at {
                if (self.quick_car_step >= 3 && self.real > t0 + 4.0) || self.real > 60.0 {
                    self.quit = true;
                }
            } else if self.arms.script.is_some() {
                if self.firefight_done() || self.real > 150.0 {
                    self.quit = true;
                }
            } else if self.law.script.is_some() {
                if self.police_done() || self.real > 300.0 {
                    self.quit = true;
                }
            } else if self.hold > 0.0 && self.real > self.hold {
                self.quit = true;
            }
        }
        self.pump_mcp();
        if self.record.is_none() {
            self.fps += (1.0 / raw_dt.max(1e-4) - self.fps) * 0.05;
        }
        // dynamic quality: judged on flying frames only (not menus, pauses or recordings)
        if self.gfx.dynamic && self.mode == Mode::Fly && !self.paused && self.record.is_none() && (self.bench.is_none() || self.dyn_cli) {
            let hz = self.window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).map(|m| m as f32 / 1000.0);
            let target = dynamic::target_ms(&self.gfx, if self.gfx.vsync || self.gfx.dyn_fps == 0 { hz } else { None });
            // (vsync or a frame limit at the target holds frames back, hiding any room)
            let paced = self.gfx.vsync || (self.gfx.fps_cap > 0 && (1000.0 / self.gfx.fps_cap as f32 - target).abs() < 0.01);
            self.dynq.update(raw_dt as f32, self.r.frame_gpu_ms(), target, paced);
        }

        // Results of background lookups.
        if let Some(rx) = &self.goto_rx {
            if let Ok(res) = rx.try_recv() {
                self.goto_rx = None;
                match res {
                    Some((lat, lon, elev, name)) if self.mode == Mode::Menu => {
                        self.menu.look_at(lat, lon, 45_000.0);
                        self.menu.pick = Some((lat, lon));
                        self.menu.pick_name = name;
                        let _ = elev;
                    }
                    Some((lat, lon, elev, name)) => {
                        let local = (self.utc + geo::pos_to_lla(self.focus_pos()).1.to_degrees() / 15.0).rem_euclid(24.0);
                        self.utc = (local - lon / 15.0).rem_euclid(24.0);
                        if self.mode.ground() || self.mode == Mode::Fall {
                            self.place_character(lat, lon, elev);
                        } else {
                            self.respawn(lat.to_radians(), lon.to_radians(), elev + 450.0, 0.0);
                        }
                        self.status = name;
                    }
                    None => {
                        self.status = t!("game.place_not_found").into();
                        self.menu.pick_name = t!("game.place_not_found").into();
                    }
                }
                self.status_until = self.real + 8.0;
            }
        }
        if let Some(rx) = &self.name_rx {
            if let Ok(name) = rx.try_recv() {
                self.menu.pick_name = name;
                self.name_rx = None;
            }
        }
        if let Some(rx) = &self.start_rx {
            if let Ok((lat, lon, elev)) = rx.try_recv() {
                self.start_rx = None;
                self.utc = (self.menu.hour - lon / 15.0).rem_euclid(24.0);
                let on_foot = self.start_on_foot;
                self.start_on_foot = false;
                if on_foot {
                    let h = if self.world.flat.is_some() { self.world.flat.unwrap_or(elev) } else { elev };
                    self.place_character(lat, lon, h);
                    self.character.vel = DVec3::ZERO;
                    self.character.grounded = false;
                    self.status = self.menu.pick_name.clone();
                    self.status_until = self.real + 10.0;
                } else {
                    self.plane_visible = true;
                    self.respawn(lat.to_radians(), lon.to_radians(), elev + self.menu.start_agl, self.heading);
                    self.status = self.menu.pick_name.clone();
                    self.status_until = self.real + 10.0;
                    self.loading = Some(Loading::new(self.real));
                    self.mode = Mode::Fly;
                }
                self.menu.starting = false;
            }
        }
        if let Some(rx) = &self.airport_rx {
            if let Ok((idx, g, rw, appr, keep)) = rx.try_recv() {
                self.airport_rx = None;
                self.airport_ready(idx, g, rw, appr, keep);
            }
        }
        if let Some((idx, rw, appr)) = self.pending_airport.take() {
            self.start_airport(idx, rw, appr, false);
        }
        // Released once the ground under the wheels is there in full detail.
        if let Some((lat, lon, until)) = self.hold_spot {
            let fine = self.world.ground_zoom(lat, lon).is_some_and(|z| z >= self.world.max_zoom.min(16));
            if (fine && self.real > until - 28.0) || self.real > until {
                if let Some(gr) = self.world.ground(lat, lon) {
                    let up = self.plane.pos.normalize();
                    self.plane.pos = up * (geo::R + gr.h + self.plane.stand_height());
                }
                self.plane.hold = false;
                self.plane.t = 2.0;
                self.hold_spot = None;
            }
        }
        if let Some(t) = self.menu_go {
            if self.real > t && self.mode == Mode::Menu && !self.menu.starting {
                self.pick(self.menu.lat, self.menu.lon);
                self.begin();
                self.menu_go = None;
            }
        }
        let in_menu = self.mode == Mode::Menu;

        if self.radial_at.is_some_and(|t| self.real >= t && self.mode == Mode::Fly) {
            self.flight_menu_key();
            self.radial_at = None;
        }
        if let Some((page, sec, t)) = self.pause_at {
            if self.real >= t && self.mode == Mode::Fly {
                if page.is_info() {
                    (self.info_open, self.info_page) = (true, page);
                } else {
                    self.set_pause_menu(true);
                    self.pause_page = page;
                    if let Some(s) = sec {
                        self.settings_sec = s;
                    }
                }
                self.pause_at = None;
            }
        }
        if !in_menu {
            self.update_loading();
        }
        let loading = self.loading.as_ref().is_some_and(|l| l.done.is_none());
        let scale = if self.paused || in_menu || self.pause_open || self.real < self.hold || loading { 0.0 } else { 1.0 };
        let dt = dt_real * scale;
        self.time += dt;
        // --bailout: the scripted jump the smoke run drives, once the run is
        // in the air and its clock has reached the requested second.
        let still_loading = self.loading.as_ref().is_some_and(|l| l.done.is_none());
        if !self.bailout_done && !still_loading && self.mode == Mode::Fly && !self.crashed && !self.plane.on_ground && self.bailout_at.is_some_and(|t| self.real >= t) {
            self.bailout_done = true;
            self.bail_out();
        }
        // The scripted run has no hand on the keyboard: after a second of
        // freefall it presses the parachute button, as the smoke run expects.
        if self.bailout_at.is_some() && self.mode == Mode::Fall && !still_loading && self.character.fall.as_ref().is_some_and(|f| f.phase == bailout::Phase::Freefall && f.t >= 1.0) {
            self.pad_jump = true;
        }
        // --car-bailout: put the car up to speed and leave it driverless once
        // the run is in and its clock has reached the requested second.
        if !self.car_bailout_done && !still_loading && self.mode == Mode::Drive && self.car_bailout_at.is_some_and(|t| self.real >= t) {
            self.car_bailout_done = true;
            if let Some(v) = self.vehicle.as_mut() {
                v.vel = v.forward() * 12.0;
            }
            self.leave_car();
        }
        // --quick-car: K three times, a second and a half apart: into a fresh
        // car, back on foot, then into the same car again.
        if let Some(t0) = self.quick_car_at {
            if !still_loading && self.quick_car_step < 3 && self.real >= t0 + self.quick_car_step as f64 * 1.5 {
                let left_at = self.last_car.as_ref().map(|v| v.pos);
                self.quick_car();
                let mode = match self.mode {
                    Mode::Drive => "driving",
                    Mode::Walk => "on foot",
                    _ => "neither",
                };
                let same = left_at.is_some_and(|p| self.vehicle.as_ref().is_some_and(|v| (v.pos - p).length() < 0.5));
                let what = match (self.quick_car_step, self.mode) {
                    (0, Mode::Drive) => "into a fresh car",
                    (1, Mode::Walk) => "back on foot",
                    (2, Mode::Drive) if same => "back into the same car",
                    _ => "unexpected",
                };
                println!("quick car {}: {what} ({mode})", self.quick_car_step + 1);
                self.quick_car_step += 1;
            }
        }
        if self.car_bailout_done && !self.car_bailout_finished && self.mode == Mode::Walk && self.character.car_bailout.is_none() {
            self.car_bailout_finished = true;
            let rolling = self.last_car.as_ref().is_some_and(|v| v.vel.length() > 1.0);
            println!("car bailout: on foot, empty car {}", if rolling { "still rolling" } else { "stopped" });
        }
        let mut glass_rain = 0.0f32;
        if !in_menu {
            // The clock runs at the panel's rate; past midnight the date turns over.
            let t = self.utc + dt * self.wx.time_rate / 3600.0;
            self.doy = (self.doy + (t / 24.0).floor()).rem_euclid(365.0);
            self.utc = t.rem_euclid(24.0);
            if self.wx.real_time {
                (self.utc, self.doy) = weather::real_clock();
                self.wx.time_rate = 1.0;
            }
            // The air the player is in, gusts and all (at the aircraft, or
            // where the character stands).
            let focus = self.focus_pos();
            let (la, lo, h) = geo::pos_to_lla(focus);
            let g = self.world.ground(la, lo);
            let gh = g.as_ref().map(|g| g.h);
            let agl = h - gh.unwrap_or(0.0);
            let water = g.map(|g| g.water).unwrap_or(false);
            self.wx.sun = self.sun_dir().dot(focus.normalize());
            // Turbulence, thermals and storm drafts ride on top of the gusting wind.
            let air = self.wx.air(focus, agl, self.time, water);
            if self.mode == Mode::Fly {
                self.plane.air = air;
                self.plane.wind = self.wx.at(focus, agl, self.time) + focus.normalize() * air.draft + air.gust;
            }
            // The rain on the windows: only under (or in) a cloud that rains, the
            // rain deck the slider sets or a storm cell.
            self.wx.step_deck(dt, focus, gh);
            self.wx.rain = self.wx.rain_at(focus, agl, self.time) as f32;
            self.wx.advance(dt, focus);
            // (Snow does not wet the glass or streak across it: only the liquid rain share does.)
            let fz = match (self.snow, self.wx.freezing) {
                (snow::Mode::Always, _) | (_, None) => snow::freezing_guess(self.snow, la.to_degrees(), self.doy),
                (_, Some(f)) => f,
            };
            glass_rain = self.wx.rain * (1.0 - snow::snow_share(h, fz) as f32);
            let airspeed = if self.mode == Mode::Fly { self.plane.ias() } else if self.mode == Mode::Drive { self.vehicle.as_ref().map_or(0.0, |v| v.speed()) } else { self.character.speed() };
            self.glass.step(dt, glass_rain, airspeed * 1.94384);
        }

        crate::gputime::cpu("sim.weather+controls");
        // Physics at a fixed step.
        let c = self.controls(dt_real);
        let mut emit = Vec::new();
        let mut femit: Vec<(DVec3, render::Particle)> = Vec::new();
        let (mut scrape_n, mut steps) = (0usize, 0usize);
        let piloting = !self.crashed && !in_menu && self.mode == Mode::Fly;
        let unmanned = !in_menu && self.plane_unmanned && self.plane_visible && !self.plane_wrecked;
        if unmanned {
            // The empty aircraft has its own air, away from the player.
            let (pla, plo, ph) = geo::pos_to_lla(self.plane.pos);
            let g = self.world.ground(pla, plo);
            let agl = ph - g.as_ref().map_or(0.0, |g| g.h);
            let water = g.as_ref().is_some_and(|g| g.water);
            self.plane.air = self.wx.air(self.plane.pos, agl, self.time, water);
            self.plane.wind = self.wx.at(self.plane.pos, agl, self.time) + self.plane.pos.normalize() * self.plane.air.draft + self.plane.air.gust;
        }
        if piloting || unmanned {
            let weapon_targets = Vec::new();
            let h = 1.0 / 180.0;
            const MAX_SUBSTEPS: usize = 45;
            self.acc = (self.acc + dt).min(h * MAX_SUBSTEPS as f64);
            while self.acc >= h && steps < MAX_SUBSTEPS {
                self.acc -= h;
                let ac = if piloting { c } else { self.unmanned_controls(h) };
                let imp = self.plane.step(h, &ac, &self.world);
                let powered = self.plane.sys.powered();
                for ev in self.weapons.step(h, &self.plane, &weapon_targets, &self.world, powered) {
                    self.weapon_event(ev, &mut femit);
                }
                self.gauges.update(h, &self.plane, self.time);
                steps += 1;
                scrape_n += self.plane.sparks.len();
                // Anything the aircraft ploughed through goes over in its direction of travel.
                if !self.plane.tree_hits.is_empty() {
                    let hits: Vec<_> = self.plane.tree_hits.drain(..).collect();
                    self.anchor_fx(hits[0].pos);
                    for t in hits {
                        self.destr.knock(&mut self.world, &self.r.queue, &t, self.plane.vel, 1.3, 0.0, 0.0);
                    }
                    if let Some(a) = &self.audio {
                        a.event(audio::Event::Crunch((self.plane.vel.length() / 50.0).clamp(0.4, 1.6) as f32));
                    }
                }
                // Parts that came off: let go of them where the aircraft is now.
                if !self.plane.shed.is_empty() {
                    self.anchor_fx(self.plane.pos);
                    let pose = self.plane.pose(&self.model.pieces);
                    let reqs: Vec<_> = self.plane.shed.drain(..).collect();
                    for req in &reqs {
                        self.sheds.spawn(req, &self.plane.dmg_prev, &self.model.pieces, &self.piece_mesh, &self.piece_cut, &pose, self.plane.model_pos(), self.plane.rot, self.plane.vel, &mut self.rng, &mut femit);
                    }
                }
                for n in self.plane.notes.drain(..) {
                    self.flash.push((n, self.real));
                    if let Some(a) = &self.audio {
                        a.event(audio::Event::Snap(1.0));
                    }
                }
                if !self.plane.splashes.is_empty() {
                    self.anchor_fx(self.plane.pos);
                    for (p, v) in self.plane.splashes.drain(..) {
                        if self.rng.f() < 0.25 {
                            let r = &mut self.rng;
                            femit.push((p, render::Particle { vel: (v.as_vec3() + r.dir() * 2.0).into(), life: r.range(1.0, 2.5), size0: r.range(0.15, 0.35), size1: r.range(0.5, 1.2), kind: crash::DROPS, drag: r.range(0.2, 0.8), seed: r.f(), alpha: r.range(0.3, 0.55), ..Default::default() }));
                        }
                    }
                }
                if !self.plane.snow_marks.is_empty() {
                    if self.snow != snow::Mode::Off {
                        for m in self.plane.snow_marks.drain(..) {
                            self.snowtrack.stamp(m);
                        }
                    } else {
                        self.plane.snow_marks.clear();
                    }
                }
                if !self.plane.dirt.is_empty() {
                    self.anchor_fx(self.plane.pos);
                    let up = self.plane.pos.normalize().as_vec3();
                    let field = self.world.airfield_near(self.plane.pos, 3_000.0);
                    let snowy = self.snowy_at(self.plane.pos);
                    for (p, v, amt) in self.plane.dirt.drain(..) {
                        // Paved runways throw up nothing; dirt, grass and fields do.
                        if field.is_some_and(|f| f.geo.on_runway(f.geo.local(p), 2.0).is_some_and(|ri| f.geo.runways[ri].paved)) {
                            continue;
                        }
                        let speed = v.length() as f32;
                        let n = amt * (speed / 8.0).clamp(0.3, 1.5) * 0.2;
                        let r = &mut self.rng;
                        let mut k = n;
                        while k > 0.0 && r.f() < k {
                            k -= 1.0;
                            let big = amt > 1.5;
                            let vel = v.as_vec3() * r.range(0.6, 1.2) + r.dir() * (1.0 + speed * 0.15) + up * r.range(0.5, 2.5);
                            let kind = if snowy && (!big || r.f() < 0.7) { crash::MIST } else { crash::DUST };
                            femit.push((p, render::Particle { vel: vel.into(), life: r.range(1.5, 4.0) * if big { 1.5 } else { 1.0 }, size0: r.range(0.3, 0.7), size1: r.range(2.0, 4.0) * if big { 1.6 } else { 1.0 }, kind, drag: 1.4, buoy: 0.15, seed: r.f(), alpha: r.range(0.45, 0.75), ..Default::default() }));
                        }
                    }
                }
                if !self.plane.sparks.is_empty() {
                    self.anchor_fx(self.plane.pos);
                    let up = self.plane.pos.normalize().as_vec3();
                    for (p, v) in self.plane.sparks.drain(..) {
                        if self.rng.f() < 0.3 {
                            let r = &mut self.rng;
                            femit.push((p, render::Particle { vel: (v.as_vec3() + r.dir() * 3.0 + up * 1.5).into(), life: r.range(0.3, 0.9), size0: 0.05, size1: 0.02, kind: crash::SPARK, drag: 0.6, seed: r.f(), alpha: 0.9, ..Default::default() }));
                        }
                    }
                }
                if let Some(mut imp) = imp {
                    self.r.clear_particles();
                    let tears = self.wreck_meshes();
                    // A house is no match for an airliner: it goes through
                    // it and on, slowed about as much as the house weighs.
                    let size = (self.spec.span / 5.5).max(1.0);
                    let heavy = size > 2.0;
                    // What it brings to a building: its kinetic energy.
                    let e_hit = 0.5 * self.spec.mass * imp.vel.length_squared();
                    let mut through = 0.0f32;
                    if let Some((tile, idx)) = imp.building.filter(|_| heavy) {
                        if let Some((base, top, area)) = self.world.footprint(tile, idx) {
                            let mb = area.max(25.0) as f64 * (top - base).max(3.0) * 120.0 * 0.3;
                            let keep = self.spec.mass / (self.spec.mass + mb);
                            if keep > 0.55 {
                                through = keep as f32;
                                // (the blast stays where the aircraft went up, up the
                                // side of the house; only a low hit is at street level)
                                let (la, lo, alt) = geo::pos_to_lla(imp.pos);
                                let g = self.world.ground(la, lo).map(|g| g.h).unwrap_or(base);
                                if alt - g < 6.0 {
                                    imp.ground_h = g;
                                }
                            }
                        }
                    }
                    let mut crash = Crash::new(&imp, &self.plane, &self.group_mesh, &self.model.groups, &self.group_pivots, &tears, through, self.rng.0 ^ self.frame, self.wx.steady(imp.pos, 40.0));
                    self.r.fluid.latest = None;
                    let (site, power) = (crash.site, crash.power);
                    self.fx_anchor = site;
                    let mut gone = 0.0;
                    // How far the blast reaches beyond a light aircraft's.
                    let reach = if heavy { size.powf(0.6) } else { 1.0 };
                    if let Some((tile, idx)) = imp.building {
                        // The building that was hit comes down, and any shed or small house right beside it.
                        let (la, lo, alt) = geo::pos_to_lla(site);
                        if let Some(g) = self.world.ground(la, lo) {
                            crash.set_lift(alt - g.h);
                        }
                        let d = &self.plane.dmg;
                        let hit = destruct::Hitter { right: self.plane.right(), up: self.plane.up(), span: d.wing, shape: &self.spec.hole, full: self.spec.span, stab: d.stab, fin: d.fin };
                        self.bring_down(tile, idx, imp.pos, imp.vel, e_hit, Some(hit), &mut femit);
                        // (next door only gets the blast and the flying pieces: a hundredth of it)
                        for (t, i) in self.world.buildings_near(site, 9.0 * (power * reach) as f64, if heavy { 700.0 } else { 160.0 }) {
                            self.bring_down(t, i, imp.pos, imp.vel * 0.3, e_hit * 0.01, None, &mut femit);
                        }
                    } else if !imp.water {
                        // Open ground: a bite is taken out of it (a big one
                        // where an airliner came down steeply).
                        let steep = (-imp.vel.dot(site.normalize()) / imp.vel.length().max(1.0)).clamp(0.0, 1.0) as f32;
                        let r = (3.0 + 5.0 * power) * (1.0 + (size.sqrt() - 1.0) * steep);
                        self.world.add_crater(site, r);
                        if self.snow != snow::Mode::Off {
                            let upw = site.normalize();
                            let tang = imp.vel - upw * imp.vel.dot(upw);
                            let along = tang.normalize_or_zero();
                            let skid_len = (r as f64 * (1.8 - 1.1 * steep as f64)).max(0.0);
                            self.snowtrack.stamp(snowtrack::Mark {
                                a: site - along * (r as f64 * 0.5),
                                b: site + along * skid_len,
                                radius: r * 1.35,
                                clear: 1.0,
                                berm: 1.0,
                                rough: 1.0,
                            });
                        }
                        self.destr.eject(site, r, imp.vel, &mut femit);
                        gone = r as f64;
                        for (t, i) in self.world.buildings_near(site, r as f64 + 4.0 * reach as f64, if heavy { 900.0 } else { 400.0 }) {
                            self.bring_down(t, i, imp.pos, imp.vel * 0.3, e_hit * 0.01, None, &mut femit);
                        }
                    }
                    if !imp.water {
                        // A fireball flattens the trees around; without one only those
                        // the wreck itself ploughs into go down.
                        let blast = if crash.ignited { 26.0 + 30.0 * power as f64 } else { 6.0 + 4.0 * power as f64 };
                        self.destr.blast_trees(&mut self.world, &self.r.queue, site, blast * reach as f64, gone, &mut femit);
                    }
                    self.crash = Some(crash);
                    self.crash_real = self.real;
                    self.plane_unmanned = false;
                    if piloting {
                        self.crashed = true;
                        self.orbit = 0.0;
                        // Watch from back along the way it came in: that air is
                        // clear (it just flew through it), so the camera never
                        // starts inside the building or behind it.
                        {
                            let (e, n, u) = geo::enu(site);
                            let v = imp.vel - u * imp.vel.dot(u);
                            let back = if v.length() > 1.0 { -v.normalize() } else { -self.plane.forward() };
                            let a = back.dot(n).atan2(back.dot(e));
                            self.cam_ang = Some(a);
                            let dist = (70.0 + 34.0 * power as f64) * (self.crash.as_ref().map_or(1.0, |c| c.size) as f64).sqrt() + self.cam_dist;
                            let horiz = e * a.cos() + n * a.sin();
                            self.cam_pos = site + horiz * dist * 0.6 + u * (12.0 + dist * 0.15);
                            self.cam_look = site;
                        }
                        self.cam_clear_t = 0.0;
                        self.cam_rise = 0.0;
                    } else {
                        // The player is out of it: the wreck is theirs to
                        // watch, not a crash to respawn from.
                        self.plane_wrecked = true;
                        self.plane_visible = false;
                        self.status = t!("ground.aircraft_went_down").into();
                        self.status_until = self.real + 6.0;
                        if self.bailout_at.is_some() {
                            println!("bailout: the empty aircraft went down");
                        }
                    }
                    self.acc = 0.0;
                    break;
                }
            }
        }
        crate::gputime::cpu("sim.flight_physics+weapons");
        if !self.crashed && !in_menu && self.mode.ground() {
            self.step_ground(dt);
        } else if !self.crashed && !in_menu && self.mode == Mode::Fall {
            self.step_fall(dt);
        }
        // Ground weapons: the trigger on foot, and rockets and wrecks in any
        // ground mode (a car set alight goes up while the player drives off).
        if !self.crashed && !in_menu && (self.mode.ground() || self.mode == Mode::Fall) {
            self.step_arms(dt);
            self.step_law(dt);
        } else if !in_menu && dt > 0.0 && self.law.wanted.active() {
            // In the air nobody on the ground can follow: the stars cool.
            let mut ev = Vec::new();
            let at = self.focus_pos();
            self.law.wanted.step(dt, false, at, &mut ev);
            if ev.contains(&wanted::WantedEvent::Lost) {
                self.law.force.clear();
            }
        }
        femit.append(&mut self.arms.fx);
        if dt > 0.0 {
            self.destr.update(dt as f32, &self.world, &mut femit);
            // Buildings next door that heavy falling pieces went through.
            let hits: Vec<_> = self.destr.crush.drain(..).collect();
            for (t, i, p, v, e) in hits {
                self.bring_down(t, i, p, v * 0.4, e, None, &mut femit);
                self.destr.booms.push(0.5);
            }
            self.sheds.update(dt as f32, &self.world);
            if !self.sheds.snow_marks.is_empty() {
                if self.snow != snow::Mode::Off {
                    for m in self.sheds.snow_marks.drain(..) {
                        self.snowtrack.stamp(m);
                    }
                } else {
                    self.sheds.snow_marks.clear();
                }
            }
            // Birds (birds.rs): fly, dive out of the way, now and then strike.
            if !in_menu {
                let strikes = self.step_birds(dt);
                if self.mode == Mode::Fly {
                    for s in strikes {
                        self.bird_strike(s, &mut femit);
                    }
                }
            }
        }
        crate::gputime::cpu("sim.destruction+birds");
        let booms: Vec<f32> = self.destr.booms.drain(..).collect();
        if !booms.is_empty() {
            let near = self.crash.as_ref().map(|cr| 1.0 / (1.0 + ((self.cam_pos - cr.site).length() as f32 / 400.0).powi(2))).unwrap_or(0.5);
            for b in booms {
                if let Some(a) = &self.audio {
                    a.boom(b * (0.4 + 0.6 * near));
                }
            }
        }
        // Smoke from a damaged engine: oil-white while it still runs, black once it has seized.
        let sm = self.plane.dmg.smoke;
        if sm > 0.0 && dt > 0.0 && !self.crashed && !self.plane_wrecked && !in_menu {
            self.anchor_fx(self.plane.pos);
            self.smoke_acc += sm * 22.0 * dt as f32;
            let exhaust = self.plane.pos + self.plane.rot * DVec3::new(0.335, -0.75, -2.10);
            let up = self.plane.pos.normalize().as_vec3();
            let fwd = self.plane.forward().as_vec3();
            let pv = self.plane.vel.as_vec3();
            let black = self.plane.dmg.smoke_black;
            while self.smoke_acc >= 1.0 {
                self.smoke_acc -= 1.0;
                let r = &mut self.rng;
                femit.push((exhaust, render::Particle { vel: (pv * 0.3 - fwd * 2.0 + r.dir() * 1.5 + up * 0.5).into(), life: r.range(2.0, 4.5), size0: r.range(0.25, 0.5), size1: r.range(2.5, 5.0), temp: 0.05, kind: if black { crash::GAS } else { crash::MIST }, drag: 1.2, buoy: 0.8, seed: r.f(), alpha: r.range(0.25, 0.45) * sm.clamp(0.4, 1.0), ..Default::default() }));
            }
        }
        let mut fire = 0.0f32;
        let crash_snowy = self.crash.as_ref().is_some_and(|cr| !cr.water && self.snowy_at(cr.site));
        if let Some(cr) = self.crash.as_mut() {
            if dt > 0.0 {
                // Smoke leaving the top of the fire simulation carries on as particles.
                cr.top_out = match (&cr.domain, self.r.fluid.latest) {
                    (Some(dm), Some(st)) if st.out > 1e-3 => {
                        // Just outside the face it leaves through.
                        let f = st.out_c;
                        let edge = |v: f32| if v < 0.08 { -0.01 } else if v > 0.92 { 1.01 } else { v };
                        let fr = Vec3::new(edge(f.x), edge(f.y), if f.z > 0.92 { 1.01 } else { f.z });
                        let at = dm.at_frac(fr) - cr.site;
                        Some((at.as_vec3(), st.out * 1.8 / 110.0, 5.0))
                    }
                    _ => None,
                };
                cr.update(dt, &self.world, crash_snowy, &mut emit);
            }
            if !cr.snow_marks.is_empty() {
                if self.snow != snow::Mode::Off {
                    for m in cr.snow_marks.drain(..) {
                        self.snowtrack.stamp(m);
                    }
                } else {
                    cr.snow_marks.clear();
                }
            }
        }
        // What the wreckage ploughed through on its way comes down.
        let crushed: Vec<_> = self.crash.as_mut().map(|cr| cr.crush.drain(..).collect()).unwrap_or_default();
        for (t, i, p, v, e) in crushed {
            self.bring_down(t, i, p, v * 0.5, e, None, &mut femit);
            self.destr.booms.push(0.6);
            if let Some(a) = &self.audio {
                a.event(audio::Event::Crunch(1.4));
            }
        }
        if let Some(cr) = self.crash.as_mut() {
            if let Some(a) = &self.audio {
                let near = 1.0 / (1.0 + ((self.cam_pos - cr.site).length() as f32 / 250.0).powi(2));
                for p in &cr.booms {
                    a.boom(p * (0.35 + 0.65 * near));
                }
                for p in &cr.splashes {
                    a.event(audio::Event::Splash(p * (0.35 + 0.65 * near)));
                }
                let f = if cr.water { 0.0 } else { (cr.light().min(12.0) / 12.0) * near };
                fire = (f + self.destr.rumble.min(1.0) * near) * scale as f32;
            }
            cr.booms.clear();
            cr.splashes.clear();
        }
        for (pos, mut p) in femit {
            p.pos = (pos - self.fx_anchor).as_vec3().into();
            emit.push(p);
        }
        // Smoke and dust that would start inside the fire simulation's grid go
        // into the grid instead, where they can mix and flow with the rest.
        if let Some(cr) = self.crash.as_mut().filter(|_| dt > 0.0) {
            if let Some(dm) = &cr.domain {
                let off = (self.fx_anchor - cr.site).as_vec3();
                let mut conv = Vec::new();
                emit.retain(|p| {
                    let k = p.kind as i32;
                    let pos = Vec3::from(p.pos) + off;
                    if matches!(k, 0 | 2 | 7) && dm.contains(pos, 2.0) {
                        conv.push((pos, *p));
                        false
                    } else {
                        true
                    }
                });
                let keep = 48usize;
                let scale = (conv.len() as f32 / keep as f32).max(1.0);
                let step = scale.ceil() as usize;
                for (pos, p) in conv.iter().step_by(step.max(1)) {
                    let r = (p.size1 * 0.55).clamp(1.5, 7.0);
                    let amt = p.alpha * 1.2 / r * scale / dt as f32;
                    let k = p.kind as i32;
                    cr.fluid.push(fluid::FluidSrc {
                        pos: *pos,
                        radius: r,
                        vel: Vec3::from(p.vel),
                        radial: 1.0,
                        soot: if k == 0 { amt * 0.5 } else { 0.0 },
                        dust: if k == 0 { 0.0 } else { amt },
                        temp: if k == 0 { p.temp.min(1.2) } else { 0.0 },
                        vel_k: 2.5,
                        temp_k: 4.0,
                        ..Default::default()
                    });
                }
            }
        }
        if !emit.is_empty() {
            self.r.emit(&emit);
        }
        // Missiles leave a trail of smoke (and a little flame on the boost).
        if !in_menu && !self.weapons.missiles.is_empty() {
            let mut trail = Vec::new();
            for m in &self.weapons.missiles {
                let pos = (m.pos - self.fx_anchor).as_vec3();
                let back = (m.rot * DVec3::Z).as_vec3();
                let n = if m.burn > 0.0 { 2 } else { 1 };
                for _ in 0..n {
                    let r = &mut self.rng;
                    let drift = r.dir() * r.range(0.4, 1.6);
                    trail.push(render::Particle {
                        pos: pos.into(),
                        vel: (back * r.range(3.0, 8.0) + drift).into(),
                        life: r.range(1.2, 3.0),
                        size0: if m.burn > 0.0 { 0.18 } else { 0.28 },
                        size1: r.range(1.2, 3.2),
                        temp: if m.burn > 0.0 { 0.15 } else { 0.0 },
                        kind: crash::MIST,
                        drag: 1.0,
                        buoy: 0.4,
                        seed: r.f(),
                        alpha: 0.4,
                        ..Default::default()
                    });
                }
            }
            self.r.emit(&trail);
        }

        // ---- camera
        self.apply_graphics();
        let size = self.window.inner_size();
        let (w, h) = (size.width.max(1) as f32, size.height.max(1) as f32);
        // the size the scene is drawn at (graphics settings: render resolution)
        let (rw, rh) = { let (a, b) = self.r.render_size(); (a as f32, b as f32) };
        let mut fov = 60f32.to_radians();
        let (cam, dir, upv);
        if !(self.mode == Mode::Fly && self.cam_mode == 1 && !self.crashed && !in_menu) {
            self.head_live = false;
        }
        if in_menu {
            (cam, dir, upv) = if self.menu.screen == menu::Screen::Fly {
                self.menu.update(dt_real);
                self.menu.camera()
            } else {
                // Off the globe (the main menu, the aircraft and settings
                // screens) the camera turns from the planet to space: level,
                // square to the sun, so neither the planet nor the sun is in
                // view and little but the stars is drawn.
                let (cam, down, _) = self.menu.camera();
                let up = -down;
                let side = up.cross(self.sun_dir());
                let dir = if side.length() > 0.2 { side.normalize() } else { geo::enu(cam).1 };
                (cam, dir, up)
            };
            // The globe's sun is where it is now (the terminator, the night
            // side's lights), unless the start time has been set by hand: then
            // that time at the chosen spot (or under the camera).
            let lon = self.menu.pick.map(|p| p.1).unwrap_or(self.menu.lon);
            if self.wx.real_time {
                // Real time: the start time is the time now at the chosen spot.
                let (utc, doy) = weather::real_clock();
                self.menu.hour = (utc + lon / 15.0).rem_euclid(24.0);
                (self.utc, self.doy) = (utc, doy);
            } else {
                if self.menu_time_seen.0.is_finite() && (self.menu.hour, self.doy) != self.menu_time_seen {
                    self.menu_time_set = true;
                }
                if self.menu_time_set {
                    self.utc = (self.menu.hour - lon / 15.0).rem_euclid(24.0);
                } else {
                    (self.utc, self.doy) = weather::real_clock();
                }
            }
            self.menu_time_seen = (self.menu.hour, self.doy);
            self.cam_pos = cam;
        } else if self.mode == Mode::Fall {
            // Freefall and canopy: an orbit behind the look direction, so
            // pushing the view down shows the ground coming up.
            let c = &self.character;
            let dt = dt_real;
            let look_x = (self.foot_key_down("look_right") as i32 - self.foot_key_down("look_left") as i32) as f64;
            let look_y = (self.foot_key_down("look_down") as i32 - self.foot_key_down("look_up") as i32) as f64;
            self.cam_yaw = (self.cam_yaw + look_x * 1.6 * dt).rem_euclid(std::f64::consts::TAU);
            self.cam_pitch = (self.cam_pitch + look_y * 1.1 * dt).clamp(-1.35, 0.6);
            if !padui::active() && look_x == 0.0 && look_y == 0.0 && !self.drag {
                self.cam_yaw = follow_angle(self.cam_yaw, c.yaw, 5.0, dt).rem_euclid(std::f64::consts::TAU);
            }
            let up = c.pos.normalize();
            let (east, north, _) = geo::enu(c.pos);
            let ahead = east * self.cam_yaw.sin() + north * self.cam_yaw.cos();
            let right = up.cross(ahead).normalize_or_zero();
            // A hard opening shakes the view for a moment.
            let shake = c.fall.as_ref().map_or(0.0, |f| f.shake).clamp(0.0, 7.0);
            let jitter = right * ((self.time * 41.0).sin() * shake * 0.012) + up * ((self.time * 57.0).cos() * shake * 0.012);
            let eye = c.eye() + jitter;
            let pitch = self.cam_pitch;
            let look = (ahead * pitch.cos() + up * pitch.sin()).normalize_or_zero();
            if self.ground_first_person {
                cam = eye;
                dir = look;
                upv = up;
            } else {
                let mut chosen = None;
                for d in [7.5, 6.0, 4.8, 3.6, 2.6] {
                    let p = eye - look * d + right * 0.35;
                    let (la, lo, alt) = geo::pos_to_lla(p);
                    if self.world.ground(la, lo).is_some_and(|g| alt < g.h + 0.5) {
                        continue;
                    }
                    if self.world.building_push_sphere(p, 0.35).is_some() {
                        continue;
                    }
                    chosen = Some(p);
                    break;
                }
                cam = chosen.unwrap_or(eye - look * 2.6 + up * 0.4);
                dir = (eye - cam).normalize_or_zero();
                upv = up;
            }
            self.cam_pos = cam;
            self.cam_dir = ahead;
            self.cam_look = eye;
        } else if self.mode == Mode::Drive {
            // Behind the car, or over the bonnet in the near view. The mouse
            // looks around, and the view eases back behind the car when the
            // mouse is still.
            let (car_pos, car_yaw, car_vel) = self.vehicle.as_ref().map_or((self.character.pos, self.character.yaw, DVec3::ZERO), |v| (v.pos, v.yaw, v.vel));
            let dt = dt_real;
            let look_x = (self.foot_key_down("look_right") as i32 - self.foot_key_down("look_left") as i32) as f64;
            let look_y = (self.foot_key_down("look_down") as i32 - self.foot_key_down("look_up") as i32) as f64;
            if look_x != 0.0 || look_y != 0.0 || self.drag {
                self.look_idle = 0.0;
            }
            self.look_idle += dt;
            self.cam_yaw = (self.cam_yaw + look_x * 1.6 * dt).rem_euclid(std::f64::consts::TAU);
            self.cam_pitch = (self.cam_pitch + look_y * 1.1 * dt).clamp(-0.9, 0.8);
            let up = car_pos.normalize();
            let (east, north, _) = geo::enu(car_pos);
            let flat_vel = car_vel - up * car_vel.dot(up);
            let speed = flat_vel.length();
            // As in GTA: the mouse looks round freely, and a second after it
            // is let go the view swings back behind the car, quicker the
            // faster it goes. Driving on, the view leans toward the way the
            // car is actually travelling, so a drift is seen side-on; in
            // reverse it keeps looking ahead.
            if self.look_idle > 1.0 && speed > 1.5 {
                let heading = east * car_yaw.sin() + north * car_yaw.cos();
                let travel = if flat_vel.dot(heading) > 0.0 { flat_vel.dot(east).atan2(flat_vel.dot(north)) } else { car_yaw };
                let target_yaw = car_yaw + angle_diff(travel, car_yaw) * 0.6;
                let rate = 1.2 + (speed / 10.0).min(2.5) * ((self.look_idle - 1.0) * 2.0).min(1.0);
                self.cam_yaw = follow_angle(self.cam_yaw, target_yaw, rate, dt).rem_euclid(std::f64::consts::TAU);
                self.cam_pitch *= 1.0 - (dt * 1.2).min(1.0);
            }
            let bearing = self.cam_yaw;
            let ahead = east * bearing.sin() + north * bearing.cos();
            let target = car_pos + up * 1.1;
            // Speed pulls the camera back and widens the view a little.
            let pace = (speed / 35.0).clamp(0.0, 1.0);
            fov = (60.0 + 10.0 * pace as f32).to_radians();
            match car_view(self.ground_first_person) {
                CarView::Hood => {
                    // At the windscreen, just above the bonnet.
                    let pitch = self.cam_pitch;
                    cam = car_pos + up * (1.35 + pitch * 0.1) + ahead * 0.15;
                    dir = (ahead * pitch.cos() + up * pitch.sin()).normalize_or_zero();
                    upv = up;
                }
                CarView::Chase => {
                    // Behind and above on an orbit the mouse turns and tilts,
                    // pulled in when a wall or the ground is in the way.
                    // (positive: the camera above the car, looking down at it)
                    let pitch = (0.24 - self.cam_pitch * 0.8).clamp(-0.25, 1.1);
                    let back = 6.5 + 2.5 * pace;
                    let orbit = ahead * pitch.cos() - up * pitch.sin();
                    let mut chosen = None;
                    for k in [1.0, 0.83, 0.67, 0.5, 0.35, 0.2] {
                        let d = back * k;
                        let p = target - orbit * d + up * 0.3 * k;
                        let (la, lo, alt) = geo::pos_to_lla(p);
                        if self.world.ground(la, lo).is_some_and(|g| alt < g.h + 0.5) {
                            continue;
                        }
                        if self.world.building_push_sphere(p, 0.4).is_some() {
                            continue;
                        }
                        chosen = Some(p);
                        break;
                    }
                    cam = chosen.unwrap_or(target - ahead * 1.5 + up * 1.4);
                    dir = (target - cam).normalize_or_zero();
                    upv = up;
                }
            }
            self.cam_pos = cam;
            self.cam_dir = ahead;
            self.cam_look = target;
        } else if self.mode.ground() {
            // On foot: over the shoulder, or from the eyes in first person.
            let c = &self.character;
            let dt = dt_real;
            let look_x = (self.foot_key_down("look_right") as i32 - self.foot_key_down("look_left") as i32) as f64;
            let look_y = (self.foot_key_down("look_down") as i32 - self.foot_key_down("look_up") as i32) as f64;
            // (with a weapon in hand the look keys aim: up raises the view, as the mouse does)
            let aim_keys = if self.shooter_mode() { -1.0 } else { 1.0 };
            self.cam_yaw = (self.cam_yaw + look_x * 1.6 * dt).rem_euclid(std::f64::consts::TAU);
            self.cam_pitch = (self.cam_pitch + look_y * aim_keys * 1.1 * dt).clamp(-1.35, 1.35);
            // With the keyboard the body steers and the view stays behind it;
            // a mouse drag or the look keys look round, and the view swings
            // back behind once they let go. The pad keeps its free camera.
            // With a weapon in hand it is the other way round: the mouse turns
            // the view and the body follows it (firefight.rs).
            let shooter = self.shooter_mode();
            if !shooter && !padui::active() && look_x == 0.0 && look_y == 0.0 && !self.drag {
                self.cam_yaw = follow_angle(self.cam_yaw, c.yaw, 6.0, dt).rem_euclid(std::f64::consts::TAU);
            }
            let up = c.pos.normalize();
            let (east, north, _) = geo::enu(c.pos);
            let bearing = self.cam_yaw;
            let ahead = east * bearing.sin() + north * bearing.cos();
            let eye = c.eye();
            // Aiming narrows the view a little.
            let zoom = if shooter { self.arms.raise.min(if self.arms.aiming { 1.0 } else { 0.0 }) } else { 0.0 };
            fov = (60.0 - 18.0 * zoom).to_radians();
            self.arms.fov = fov.to_degrees();
            if self.ground_first_person {
                let pitch = self.cam_pitch;
                cam = eye;
                dir = (ahead * pitch.cos() + up * pitch.sin()).normalize();
                upv = up;
                self.arms.aim_from = cam;
                self.arms.aim_dir = dir;
            } else if shooter {
                // Over the right shoulder, looking where the crosshair is: the
                // view's pitch is the aim's. Pulled in when a wall is in the way.
                // With the fists and no fight on, the same mouse view from
                // further back, the body nearer the middle as it runs about.
                let pitch = self.cam_pitch.clamp(-1.2, 1.2);
                let look = (ahead * pitch.cos() + up * pitch.sin()).normalize();
                let right = up.cross(ahead).normalize_or_zero() * -1.0;
                let free = (1.0 - self.arms.raise as f64).clamp(0.0, 1.0) * if self.arms.arsenal.armed() { 0.0 } else { 1.0 };
                let target = eye + up * (0.1 + 0.25 * free) + right * ((0.62 + 0.06 * zoom as f64) * (1.0 - 0.6 * free));
                let back = 2.5 - 1.25 * zoom as f64 + 1.3 * free;
                let mut chosen = None;
                for k in [1.0, 0.8, 0.6, 0.42, 0.28, 0.15] {
                    let p = target - look * (back * k);
                    let (la, lo, alt) = geo::pos_to_lla(p);
                    if self.world.ground(la, lo).is_some_and(|g| alt < g.h + 0.3) {
                        continue;
                    }
                    if self.world.building_push_sphere(p, 0.3).is_some() {
                        continue;
                    }
                    chosen = Some(p);
                    break;
                }
                cam = chosen.unwrap_or(target - look * 0.3);
                dir = look;
                upv = up;
                self.arms.aim_from = cam;
                self.arms.aim_dir = dir;
            } else {
                // Over the right shoulder, far enough back to see the ground
                // ahead; pulled in when a wall or the ground is in the way.
                let right = up.cross(ahead).normalize_or_zero();
                let target = eye;
                let mut chosen = None;
                for d in [4.2, 3.4, 2.6, 1.9, 1.2, 0.7] {
                    let p = target - ahead * d + up * 0.55 + right * 0.45;
                    let (la, lo, alt) = geo::pos_to_lla(p);
                    if self.world.ground(la, lo).is_some_and(|g| alt < g.h + 0.5) {
                        continue;
                    }
                    if self.world.building_push_sphere(p, 0.35).is_some() {
                        continue;
                    }
                    chosen = Some(p);
                    break;
                }
                cam = chosen.unwrap_or(target - ahead * 0.7 + up * 0.3);
                dir = (target - cam).normalize_or_zero();
                upv = up;
            }
            self.cam_pos = cam;
            self.cam_dir = ahead;
            self.cam_look = eye;
        } else if self.crashed {
            let cr = self.crash.as_ref().unwrap();
            // After an impact up the side of a building, the wreck ends up in the street below.
            // While the fire burns up at the hole (6 s, see `Crash::set_lift`),
            // watch it there; then follow the wreck down to the street.
            let down = { let x = ((cr.time - 5.0) / 4.0).clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
            let street = cr.site - cr.up * (cr.lift * down as f64);
            let mut target = cr.debris.first().filter(|d| !d.sunk).map(|d| d.pos).unwrap_or(street) * 0.5 + street * 0.5 + cr.up * 6.0;
            // (an airliner's fireball is a few hundred metres across: further back)
            let mut dist = (70.0 + 34.0 * cr.power as f64) * (cr.size as f64).sqrt() + self.cam_dist;
            // (into the water there is no fireball to take in: once the
            // spray has come down, closer, to see the wreck afloat)
            if cr.water {
                let settle = ((cr.time - 4.0) / 8.0).clamp(0.0, 1.0);
                let k = settle * settle * (3.0 - 2.0 * settle);
                dist = (38.0 + 14.0 * cr.power as f64) * (cr.size as f64).sqrt() * (1.0 - 0.7 * k) + self.cam_dist * (1.0 - 0.5 * k);
            }
            let (mut centre, mut rise) = (street, 18.0 + dist * 0.24);
            // An airliner's wreck slides a long way: watch the middle of the
            // trail it leaves, and the fireball over it.
            if let Some(w) = cr.wreck_centre() {
                let w = w - cr.up * (w - street).dot(cr.up);
                if cr.water {
                    // Afloat: watch the wreck from low over the water as it
                    // drifts off from the splash.
                    target = w * 0.85 + street * 0.15 + cr.up * (1.5 * (cr.size as f64).sqrt());
                    centre = w * 0.8 + street * 0.2;
                    rise = (6.0 + dist * 0.18) * (cr.size as f64).sqrt().min(2.0);
                } else {
                    target = w * 0.6 + street * 0.4 + cr.up * (6.0 * (cr.size as f64).sqrt());
                    centre = w * 0.5 + street * 0.5;
                }
            }
            // A tower coming down: back off and watch all of it from the side.
            if let Some((mid, hgt)) = self.destr.focus().filter(|f| (f.0 - cr.site).length() < 800.0) {
                target = target * 0.25 + mid * 0.75;
                dist = dist.max(hgt * 1.2 + 60.0 + self.cam_dist);
                centre = mid;
                rise = dist * 0.1;
            }
            self.cam_look += (target - self.cam_look) * (dt_real * 3.0).min(1.0);
            self.orbit += dt_real * 0.1;
            let (e, n, u) = geo::enu(cr.site);
            let back = (self.cam_pos - centre).normalize_or_zero();
            let mut a = self.cam_ang.unwrap_or_else(|| back.dot(n).atan2(back.dot(e))) + dt_real * 0.12;
            let horiz = |a: f64| e * a.cos() + n * a.sin();
            // Keep a clear view: swing round, or rise a little, to see past
            // whatever building stands in the way.
            if self.real - self.cam_clear_t > 0.25 {
                self.cam_clear_t = self.real;
                let look = centre + u * 6.0;
                let clear = |from: DVec3| {
                    !(0..18).any(|k| {
                        let p = from + (look - from) * (k as f64 / 20.0);
                        let (la, lo, h) = geo::pos_to_lla(p);
                        self.world.building(la, lo).is_some_and(|b| h < b.top + 3.0 && h > b.base - 2.0)
                            // (under the 3D tiles the buildings are the mesh, the ground's top)
                            || (self.world.photo().zone_r > 0.0 && self.world.ground(la, lo).is_some_and(|g| h < g.h + 2.0))
                    })
                };
                // Only move when the view is blocked, and then stay a while.
                if !clear(centre + horiz(a) * dist + u * (rise + dist * self.cam_rise)) && self.real > self.cam_hold {
                    let mut best = (0.0, 0.4);
                    'search: for off in [0.0, 0.35, -0.35, 0.7, -0.7, 1.05, -1.05, 1.4, -1.4, 1.75, -1.75, 2.1, -2.1] {
                        for k in [0.0, 0.15, 0.3] {
                            if clear(centre + horiz(a + off) * dist + u * (rise + dist * k)) {
                                best = (off, k);
                                break 'search;
                            }
                        }
                    }
                    a += best.0;
                    self.cam_rise = best.1;
                    self.cam_hold = self.real + 1.5;
                }
            }
            self.cam_ang = Some(a);
            let want = centre + horiz(a) * dist + u * (rise + dist * self.cam_rise);
            self.cam_pos += (want - self.cam_pos) * (dt_real * 1.2).min(1.0);
            cam = self.cam_pos;
            dir = (self.cam_look - cam).normalize();
            upv = u;
        } else if self.cam_mode == 1 {
            if !self.head_live {
                self.head.reset(self.cam_yaw, self.cam_pitch);
                self.head_live = true;
            }
            let up = self.plane.pos.normalize();
            let day = ((up.dot(self.sun_dir()) as f32 + 0.2) / 0.4).clamp(0.0, 1.0);
            let view = self.head.update(self.spec, dt_real, (self.cam_yaw, self.cam_pitch), self.cockpit_fov, self.plane.head, self.plane.rot, up, w / h, day);
            fov = view.fov.to_radians();
            // A rough engine or damage shakes the whole cabin.
            let vibe = self.plane.dmg.vibe.min(2.0) as f64;
            let mut jit = || self.rng.range(-1.0, 1.0) as f64 * vibe;
            let shake = DVec3::new(jit() * 0.006, jit() * 0.006, 0.0);
            let wob = DQuat::from_rotation_y(jit() * 0.004) * DQuat::from_rotation_x(jit() * 0.004);
            let r = self.plane.rot * wob * view.rot;
            cam = self.plane.model_pos() + self.plane.rot * (view.eye + shake);
            dir = r * DVec3::NEG_Z;
            upv = r * DVec3::Y;
            self.cam_pos = cam;
        } else if self.cam_mode == settings::TAIL_VIEW {
            let at = self.plane.centre();
            let dist = self.cam_dist * if self.plane.stage > 0 { 0.5 } else { 1.0 };
            upv = self.plane.up();
            cam = at - self.plane.forward() * dist + upv * (0.25 * dist);
            dir = (at + self.plane.forward() * (0.25 * dist) - cam).normalize();
            self.cam_pos = cam;
            self.cam_dir = -self.plane.forward();
            self.cam_look = at;
        } else {
            let u = self.plane.pos.normalize();
            // (A rocket points at the sky: its chase camera stays level with it, on the side its back is to, and closes in on the ship once that flies alone.)
            let rocket = self.spec.rocket().is_some();
            let back = if rocket { self.plane.right().cross(u).normalize_or_zero() } else { -self.plane.forward() };
            self.cam_dir = (self.cam_dir + (back - self.cam_dir) * (dt_real * 3.5).min(1.0)).normalize();
            let flat = (self.cam_dir - u * self.cam_dir.dot(u)).normalize_or_zero();
            let tilt = self.cam_dir.dot(u).asin() * 0.6 + self.cam_pitch;
            let d = DQuat::from_axis_angle(u, self.cam_yaw) * (flat * tilt.cos() + u * tilt.sin());
            let vibe = self.plane.dmg.vibe.min(2.0) as f64;
            // (Offsets scale with the aircraft: the camera sits as far back for its size.)
            let sz = self.spec.cam_dist / 16.0;
            let at = self.plane.centre();
            let dist = self.cam_dist * if self.plane.stage > 0 { 0.5 } else { 1.0 };
            if still_mode() {
                // Aircraft-picker stills: fixed to the airframe, aimed at its
                // middle (yaw 0 behind it; pitch in radians, positive above it).
                let (sy, cy) = self.cam_yaw.sin_cos();
                let (sp, cp) = self.cam_pitch.sin_cos();
                cam = at + self.plane.rot * DVec3::new(sy * cp, sp, cy * cp) * self.cam_dist * sz;
                dir = (at - cam).normalize();
                upv = self.plane.up();
            } else {
                cam = at + d * dist + u * (1.5 * sz) + (self.plane.right() * self.rng.range(-1.0, 1.0) as f64 + u * self.rng.range(-1.0, 1.0) as f64) * (vibe * 0.03);
                dir = if rocket { (at - cam).normalize() } else { (self.plane.pos + u * (1.2 * sz) + self.plane.forward() * (6.0 * sz) - cam).normalize() };
                upv = if rocket { u } else { (u + self.plane.up() * 0.25).normalize() };
            }
            self.cam_pos = cam;
            self.cam_look = self.plane.pos;
        }
        crate::gputime::cpu("audio+camera+misc");
        // Never let the camera sink into the ground.
        let (clat, clon, calt) = geo::pos_to_lla(cam);
        let ground = self.world.ground(clat, clon).map(|g| g.h);
        let cam = match ground {
            Some(g) if calt < g + 1.5 => cam + cam.normalize() * (g + 1.5 - calt),
            _ => cam,
        };
        let calt = geo::pos_to_lla(cam).2;
        let agl = calt - ground.unwrap_or(0.0);
        // Storms around the camera: the rain falling there, the lightning.
        if in_menu {
            self.cam_rain = 0.0;
            self.cam_hail = 0.0;
            (self.cam_snow, self.cam_blow) = (0.0, 0.0);
        } else {
            self.cam_rain = self.wx.rain_at(cam, agl, self.time) as f32;
            self.cam_hail = if self.cam_rain > 0.0 { storm::local(&self.wx, cam, agl, self.time).hail as f32 } else { 0.0 };
            let world = &self.world;
            let gnd = |p: DVec3| {
                let (la, lo, _) = geo::pos_to_lla(p);
                world.ground(la, lo).map(|g| g.h).unwrap_or(0.0)
            };
            self.lightning.step(dt, self.time, &self.wx, self.plane.pos, cam, &gnd);
            self.rain_field.step(dt, cam, self.wx.at(cam, agl, self.time));
            self.snow_field.step_fall(dt, cam, self.wx.at(cam, agl, self.time), storm::FLAKE_FALL);
            // Snow (snow.rs): what falls is snow above the melting layer under
            // the freezing level (from the real weather, else the season's);
            // where it reaches the ground fresh snow settles; the wind lifts
            // lying snow into a blizzard.
            let (lat_d, gh) = (clat.to_degrees(), ground.unwrap_or(0.0));
            let fz = match (self.snow, self.wx.freezing) {
                (snow::Mode::Always, _) | (_, None) => snow::freezing_guess(self.snow, lat_d, self.doy),
                (_, Some(f)) => f,
            };
            self.cam_snow = snow::snow_share(calt, fz) as f32;
            let at_ground = self.wx.rain_at(geo::lla_to_pos(clat, clon, gh), 0.0, self.time) * snow::snow_share(gh, fz);
            if self.snow == snow::Mode::Off {
                self.fresh = snow::Fresh::default();
            } else {
                self.fresh.step(dt, at_ground);
            }
            self.fresh_line = snow::Fresh::line(gh) as f32;
            let white = snow::snow_line(self.snow, lat_d, self.doy, self.wx.freezing).map_or(0.0, |l| {
                let l = l + (l.min(snow::Fresh::line(gh)) - l) * self.fresh.k;
                snow::cover(gh, 1.0, 0.0, l)
            });
            // (Blown snow fills the lowest hundred metres or so.)
            let low = 1.0 - snow::smoothstep(60.0, 400.0, agl);
            self.cam_blow = (snow::blowing(white, at_ground.min(1.0), self.wx.wind, self.wx.blowing as f64) * low) as f32;
        }
        let scrape = if steps > 0 { (scrape_n as f32 / steps as f32 * 0.5).min(1.0) } else { 0.0 };
        self.update_audio(cam, fire, in_menu, &c, dt, scrape);

        let near = if in_menu { (calt * 0.02).clamp(0.4, 20_000.0) as f32 } else if self.mode == Mode::Fly && self.cam_mode == 1 && !self.crashed { 0.03f32 } else { 0.25f32 };
        let proj = perspective_rev(fov, w / h, near);
        let view = look_to(Vec3::ZERO, dir.as_vec3(), upv.as_vec3());
        let vp = proj * view;
        // Temporal anti-aliasing: each frame is drawn a different fraction of
        // a pixel off centre (a Halton sequence), and the renderer blends the
        // frames back together. Everything else works from the centred `vp`.
        // (FSR 3.1/4.1 jitter whether or not the AA is on, through as many
        // phases as AMD asks for the upscale ratio: upscale.rs.)
        let jitter = if self.r.up.active().temporal() {
            let [jx, jy] = fsr3::jitter_offset(self.frame, fsr3::jitter_phases(rw as u32, w as u32));
            // AMD's offsets are in pixels, y down
            Vec2::new(jx * 2.0 / rw, -jy * 2.0 / rh)
        } else if self.gfx.taa {
            let halton = |mut i: u64, b: u64| { let (mut f, mut r) = (1.0f32, 0.0f32); while i > 0 { f /= b as f32; r += f * (i % b) as f32; i /= b; } r };
            let k = self.frame % 8 + 1;
            Vec2::new(halton(k, 2) - 0.5, halton(k, 3) - 0.5) * 2.0 / Vec2::new(rw, rh)
        } else {
            Vec2::ZERO
        };
        let vp_jit = Mat4::from_translation(jitter.extend(0.0)) * vp;
        let frustum = world::Frustum::new(DMat4::from_cols_array(&vp.to_cols_array().map(|v| v as f64)));
        crate::gputime::cpu("weather.lightning+rain");
        self.world.update(&self.r, cam, &frustum);
        crate::gputime::cpu("world.stream_terrain+buildings");
        let focus_abs = if in_menu { cam } else if self.crashed { self.crash.as_ref().unwrap().site } else { self.focus_pos() };
        {
            // Photorealistic 3D tiles in flight, day and night (after dusk the
            // mesh takes our street lamps and lit windows, photo.wgsl).
            let day = if in_menu { 0.0 } else { 1.0 };
            let px = h as f64 / (2.0 * (fov as f64 * 0.5).tan());
            self.world.update_photo(&self.r, cam, focus_abs, &frustum, px, day, dt_real);
        }
        crate::gputime::cpu("world.photo3d_stream");
        if dt > 0.0 {
            let (_, focus_lon, _) = geo::pos_to_lla(focus_abs);
            let focus_hour = (self.utc + focus_lon.to_degrees() / 15.0).rem_euclid(24.0) as f32;
            let sounds = self.world.update_traffic(dt as f32, focus_abs, self.traffic_presence(in_menu), cars::activity(focus_hour));
            self.traffic_sounds(&sounds);
            // Crowds are a ground feature: stream them when the player is on
            // foot, driving or coming down under a canopy.
            if !in_menu && (self.mode.ground() || self.mode == Mode::Fall) && !self.crashed {
                self.update_crowds(dt, focus_abs);
            }
        }

        crate::gputime::cpu("world.traffic_sim");
        // ---- frame constants
        let (east, north, up) = geo::enu(cam);
        let delta = cam - self.prev_cam;
        self.prev_cam = cam;
        if delta.length() < 5000.0 {
            self.wave_off += DVec2::new(delta.dot(east), delta.dot(north));
            self.wave_off = DVec2::new(self.wave_off.x.rem_euclid(65536.0), self.wave_off.y.rem_euclid(65536.0));
            self.ocean_off += DVec2::new(delta.dot(east), delta.dot(north));
            self.ocean_off = DVec2::new(self.ocean_off.x.rem_euclid(ocean::WRAP), self.ocean_off.y.rem_euclid(ocean::WRAP));
        }
        // The sea follows the weather's wind (and the clock).
        let sinlat = cam.normalize().z;
        self.world.ocean.update(dt, self.time, self.wx.wind, self.wx.wind_from, sinlat, cam, east, north, self.ocean_off);
        let sun = self.sun_dir();
        let (moon, moon_lit) = self.moon_dir();
        // City light in the air: the lights come on as the sun sets.
        let glow_px = if in_menu { None } else { self.skyglow.update(cam) };
        // Today's real snow cover, when the snow follows the real world.
        let snow_px = self.snowmap.update(&self.src, cam, !in_menu && self.snow == snow::Mode::Auto);
        let snow_map = if in_menu || self.snow != snow::Mode::Auto { [[0.0; 4]; 3] } else { self.snowmap.globals(cam, self.doy) };
        let snow_tr_uploads = if in_menu || self.snow == snow::Mode::Off { Vec::new() } else { self.snowtrack.take_uploads() };
        let snow_tr = if in_menu || self.snow == snow::Mode::Off { [[0.0; 4]; 3] } else { self.snowtrack.globals(cam) };
        let glow = {
            let (la, lo, _) = geo::pos_to_lla(cam);
            let gh = self.world.ground(la, lo).map(|g| g.h).unwrap_or(0.0);
            let on = 1.0 - ((up.dot(sun) as f32 + 0.2) / 0.25).clamp(0.0, 1.0);
            if in_menu { [[0.0; 4]; 3] } else { self.skyglow.globals(cam, gh, on * on * (3.0 - 2.0 * on)) }
        };
        let mu = up.dot(sun) as f32;
        let day = ((mu + 0.2) / 0.4).clamp(0.0, 1.0);
        let day = day * day * (3.0 - 2.0 * day);
        // From the cockpit the eye adapts a little to the cabin.
        // Exposure moves in stops through twilight (a straight blend opens up
        // far too early, washing the city out while the sky still glows).
        // Night stays a night photograph: dark walls, bright windows.
        // Under a storm (in daylight) the eye opens up a stop or so to the gloom.
        let shade = if in_menu { 0.0 } else { storm::shade(&self.wx, cam).max(self.wx.deck_shade(cam)) as f32 };
        self.storm_adapt += (shade * day - self.storm_adapt) * (dt_real as f32 * 0.4).min(1.0);
        // The start screen's globe from orbit is exposed for its day side
        // (common.wgsl `globe_k`), wherever the night falls on it.
        let globe = if in_menu { let k = ((calt as f32 - 150e3) / 650e3).clamp(0.0, 1.0); k * k * (3.0 - 2.0 * k) } else { 0.0 };
        // Over a city at night the eye (or a camera) sets itself by the lights,
        // not the moonlit dark: the walls, the haze and the sky above drop
        // away while the windows and streets stay bright (the facades give
        // their lights back most of it, facade.wgsl). Over open country it
        // stays opened up to the moon and stars.
        if in_menu {
            self.city_probe = None;
        } else if self.city_probe.is_none_or(|(p, _)| p.distance(cam) > 400.0) {
            let (la, lo, alt) = geo::pos_to_lla(cam);
            let gh = self.world.ground(la, lo).map(|g| g.h).unwrap_or(0.0);
            self.city_probe = Some((cam, city_light(la.to_degrees(), lo.to_degrees(), (alt - gh).max(0.0))));
        }
        let lit = self.city_probe.map_or(0.0, |(_, v)| v);
        let city_target = if in_menu { 0.0 } else { lit.sqrt() * (1.0 - day) };
        self.city_adapt += (city_target - self.city_adapt) * (dt_real as f32 * 0.3).min(1.0);
        let exposure = (NIGHT_EXPOSURE.ln() + (GLOBE_EXPOSURE.ln() - NIGHT_EXPOSURE.ln()) * globe + (0.5f32.ln() - NIGHT_EXPOSURE.ln()) * day * (1.0 - globe)).exp() * if self.mode == Mode::Fly && self.cam_mode == 1 && !self.crashed && !in_menu { 2f32.powf(self.head.adapt) } else { 1.0 } * 2f32.powf(1.3 * self.storm_adapt - CITY_STOPS * self.city_adapt);
        let v4 = |v: DVec3, w: f64| [v.x as f32, v.y as f32, v.z as f32, w as f32];
        let cam_right = dir.cross(upv).normalize();
        let cam_up = cam_right.cross(dir);
        // Thunder from the lightning just set off, panned to where it struck.
        for th in self.lightning.thunder.drain(..) {
            if let Some(a) = &self.audio {
                a.event(audio::Event::Thunder { delay: th.delay as f32, near: th.near as f32, far: th.far as f32, power: th.power as f32, pan: th.from.dot(cam_right) as f32 });
            }
        }
        // Shadow cascades: three nested boxes around the aircraft, each snapped
        // to its own texel grid so shadows do not shimmer as it moves.
        let shadow_on = mu > 0.04 && !in_menu && self.gfx_eff.shadows != graphics::Level::Off;
        let sres = self.r.shadow_res() as f32;
        // (the aircraft's layer may use only part of it: Renderer::plane_shadow_res)
        let pres = self.r.plane_shadow_res() as f32;
        const CASC: [f32; 3] = [260.0, 1500.0, 8500.0];
        let mut casc_vp = [[[0f32; 4]; 4]; render::CASCADES + 4];
        {
            let right = { let r = DVec3::Z.cross(sun); if r.length_squared() < 1e-6 { DVec3::X } else { r.normalize() } };
            let upl = sun.cross(right);
            for (i, r) in CASC.iter().enumerate() {
                let texel = (2.0 * r / sres) as f64;
                let snap = |v: f64| (v / texel).floor() * texel - v;
                let centre = focus_abs - cam + right * snap(focus_abs.dot(right)) + upl * snap(focus_abs.dot(upl));
                let d = r + 3500.0;
                let lview = look_to(centre.as_vec3() + sun.as_vec3() * d, -sun.as_vec3(), upl.as_vec3());
                casc_vp[i] = (ortho(-r, *r, -r, *r, 0.0, 2.0 * d) * lview).to_cols_array_2d();
            }
            // The aircraft's own shadow map: a few metres across, deep enough
            // to reach the ground below it.
            let centre = (self.focus_pos() - cam).as_vec3();
            let (pr, pb) = (self.plane.shadow_r(), PSHADOW_BACK * self.plane.shadow_r() / PSHADOW_R);
            let lview = look_to(centre + sun.as_vec3() * pb, -sun.as_vec3(), upl.as_vec3());
            casc_vp[3] = (ortho(-pr, pr, -pr, pr, 0.0, PSHADOW_DEPTH) * lview).to_cols_array_2d();
        }
        let mut shadow_vp = [[[0f32; 4]; 4]; 3];
        shadow_vp.copy_from_slice(&casc_vp[..3]);
        let mut g = Globals {
            view_proj: vp_jit.to_cols_array_2d(),
            inv_view_proj: vp_jit.inverse().to_cols_array_2d(),
            shadow_vp,
            planet: v4(-cam, geo::R),
            sun_dir: v4(sun, SUN_E as f64),
            east: v4(east, self.wave_off.x),
            north: v4(north, self.wave_off.y),
            up: v4(up, calt),
            screen: [rw, rh, 1.0 / rw, 1.0 / rh],
            time: [self.time as f32, dt as f32, exposure, self.frame as f32],
            cloud: [if in_menu { 0.0 } else { self.wx.clouds }, self.wx.base(), self.wx.depth(), self.wx.cloud_ceiling()],
            light_pos: [0.0; 4],
            light_col: [0.0; 4],
            vol_o: [0.0; 4],
            vol_u: [0.0; 4],
            // screen space reflections on water and glass, off on low.
            misc: [near, CITY_STOPS * self.city_adapt, if self.gfx_eff.ssr() { 1.0 } else { 0.0 }, 2.0 * (fov * 0.5).tan() / rh],
            csm: [CASC[0] * 2.0 / sres, CASC[1] * 2.0 / sres, CASC[2] * 2.0 / sres, if shadow_on { 1.0 } else { 0.0 }],
            scorch: [[0.0; 4]; 8],
            crater: [[0.0; 4]; 8],
            prev_vp: self.prev_vp,
            // A jump (teleport, camera switch) invalidates the cloud history.
            cam_delta: v4(delta, if delta.length() < 500.0 { 1.0 } else { 0.0 }),
            moon: v4(moon, (MOON_E as f64) * moon_lit.powf(1.5)),
            vol_e: [0.0; 4],
            vol_n: [0.0; 4],
            pshadow_vp: casc_vp[3],
            pshadow: [self.plane.shadow_r() * 2.0 / pres, 0.0012 / PSHADOW_DEPTH, pres / sres, if shadow_on && !self.crashed { 1.0 } else { 0.0 }],
            taa: [jitter.x * 0.5, -jitter.y * 0.5, if self.gfx.taa { 1.0 } else { 0.0 }, 0.0],
            plane_inv: [[0.0; 4]; 4],
            plane_prev: [[0.0; 4]; 4],
            plane_box: self.plane_box,
            weather: { let o = self.wx.cloud_off; [o.x as f32, o.y as f32, o.z as f32, if in_menu { 1.0 } else { self.wx.haze }] },
            storm: { let w = self.wx.steady(cam, 2000.0); let d = if w.length() > 0.1 { w.normalize() } else { east }; v4(d, 0.0) },
            storm_cells: [[0.0; 4]; 2 * weather::MAX_STORMS],
            det: [[0.0; 4]; 16],
            photo_vp: [[0.0; 4]; 4],
            photo: [0.0; 4],
            photo_c: [0.0; 4],
            photo_sun: [0.0, 0.0, 0.0, -1.0],
            cut: [[0.0; 4]; 3 * tiles3d::MAX_CUTS],
            cut_v: [[0.0; 4]; tiles3d::MAX_CUT_V / 2],
            cs: [[0.0; 4]; 2 * render::CS_MAP],
            alto: [if in_menu { 0.0 } else { self.wx.alto }, 4800f32.max(self.wx.base() + 0.4 * self.wx.depth() + 800.0), 0.0, 0.0],
            ocean: self.world.ocean.globals(),
            shore_vp: [[0.0; 4]; 4],
            shore: [0.0; 4],
            foam: [[0.0; 4]; 16],
            // (yzw: the liquid rain, how wet the windows are, and the airspeed over them in kt; plane.wgsl rain_water)
            start: [if in_menu { 1.0 } else { 0.0 }, glass_rain, self.glass.wet, (self.plane.ias() * 1.94384) as f32],
            stormfx: [0.0; 4],
            flash: [[0.0; 4]; 2 * storm::MAX_FLASHES],
            rain: [[0.0; 4]; 2],
            quality: [0.0; 4],
            // (w: storm tier, negated for aircraft-picker stills, `still_mode`)
            detail: [self.gfx_eff.city_k(), self.gfx_eff.tree_imp_k(), self.gfx_eff.tree_far(), if still_mode() { -self.gfx_eff.storm_tier() } else { self.gfx_eff.storm_tier() }],
            nimbo: if in_menu { [[0.0; 4]; 4] } else { self.wx.deck_globals() },
            glow_c: glow[0],
            glow_e: glow[1],
            glow_n: glow[2],
            spot: [[0.0; 4]; 3],
            nav: self.nav_globals(),
            cockpit: self.cockpit_globals(agl),
            snow: if in_menu { [0.0; 4] } else { snow::globals(self.snow, clat.to_degrees(), self.doy, self.wx.freezing) },
            snow_c: snow_map[0],
            snow_e: snow_map[1],
            snow_n: snow_map[2],
            flakes: [0.0; 4],
            flakes_v: [0.0; 4],
            fresh: [0.0; 4],
            snow_tr_c: snow_tr[0],
            snow_tr_e: snow_tr[1],
            snow_tr_n: snow_tr[2],
            storm_bounds: [[0.0; 4]; weather::MAX_STORMS],
            storm_turrets: [[0.0; 4]; 8 * weather::MAX_STORMS],
            lite: [self.gfx_eff.water_detail(), if self.gfx_eff.clouds_on() { 1.0 } else { 0.0 }, 0.0, 0.0],
            det_mean: [[1.0 / 0.35, 1.0 / 0.35, 1.0 / 0.35, 1.0]; 16],
            det_hmean: [[0.5; 4]; 4],
            flood: [[0.0; 4]; 16],
        };
        if !in_menu {
            let cells = self.wx.storm_cells(cam);
            let storm_w = DVec3::new(g.storm[0] as f64, g.storm[1] as f64, g.storm[2] as f64);
            let storm_base = self.wx.base();
            let render_n = cells.len().min(self.gfx_eff.storm_max_cells());
            g.storm[3] = render_n as f32;
            self.storms_seen = render_n > 0 && self.gfx_eff.clouds_on();
            for (i, c) in cells.iter().take(render_n).enumerate() {
                g.storm_cells[2 * i] = c[0];
                g.storm_cells[2 * i + 1] = c[1];
                g.storm_bounds[i] = storm::bound(c, self.wx.cloud_off, storm_w, storm_base);
                let tur = storm::turrets(c, storm_base);
                g.storm_turrets[8 * i..8 * i + 8].copy_from_slice(&tur);
            }
            // The flight model flies through the same cells.
            self.wx.cells = cells;
            // The storms close to the camera (they darken the ground under them),
            // the lightning lighting the scene, and the rain falling around the camera.
            g.stormfx = [storm::near_mask(&self.wx, cam) as f32, self.cam_rain, self.lightning.globals(cam, dt, &mut g.flash) as f32, shade];
            let o = self.rain_field.off;
            let v = self.rain_field.rel;
            // Drops closer than this are inside the cockpit (or the camera's lens).
            let near_cut = if self.mode == Mode::Fly && self.cam_mode == 1 && !self.crashed { 2.5 } else { 0.3 };
            // (Hail rides along in the intensity's whole part, in sixteenths: precip.wgsl.)
            let rain_w = self.cam_rain.min(0.999) + (self.cam_hail.clamp(0.0, 1.0) * 15.0).round();
            g.rain = [[o.x as f32, o.y as f32, o.z as f32, rain_w], [v.x as f32, v.y as f32, v.z as f32, near_cut as f32]];
            let (o, v) = (self.snow_field.off, self.snow_field.rel);
            g.flakes = [o.x as f32, o.y as f32, o.z as f32, self.cam_snow];
            g.flakes_v = [v.x as f32, v.y as f32, v.z as f32, self.cam_blow];
            g.fresh = [self.fresh_line, self.fresh.k as f32, 0.0, 0.0];
        }
        if !self.crashed && !in_menu {
            // The aircraft keeps pace with the camera, so its pixels are found
            // in last frame's image through where it was then, not through
            // where the ground under them was.
            let base = Mat4::from_rotation_translation(self.plane.rot.as_quat(), (self.plane.model_pos() - cam).as_vec3());
            g.taa[3] = 1.0;
            g.plane_inv = base.inverse().to_cols_array_2d();
            g.plane_prev = (Mat4::from_cols_array_2d(&self.prev_vp) * self.prev_plane).to_cols_array_2d();
            self.prev_plane = base;
        }
        self.prev_vp = vp.to_cols_array_2d();
        for (i, (p, r)) in self.world.craters.iter().take(8).enumerate() {
            g.crater[i] = v4(*p - cam, *r as f64);
        }
        // The particles' floor (anchor.w, metres above the anchor): on the
        // ground the real ground under it, so smoke and flames from a car
        // are not pushed up to the anchor's height if it sits off the ground
        // (it is left where the aircraft was until the action moves away).
        let floor = if self.mode.ground() || self.mode == Mode::Fall {
            let (la, lo, alt) = geo::pos_to_lla(self.fx_anchor);
            self.world.ground(la, lo).map_or(0.0, |g| (g.h - alt).clamp(-500.0, 50.0))
        } else {
            0.0
        };
        let mut psim = PSim { anchor: v4(self.fx_anchor - cam, floor), upv: v4(self.fx_anchor.normalize(), dt), cam_r: v4(cam_right, self.time), cam_u: v4(cam_up, 0.0), wind: v4(self.wx.steady(self.fx_anchor, 10.0), 0.0), shift: v4(self.fx_shift, 0.0), ..Default::default() };
        if dt > 0.0 {
            // The simulation runs this frame and applies the shift.
            self.fx_shift = DVec3::ZERO;
        }
        let mut objs = Vec::new();
        if let Some(cr) = &self.crash {
            // The ground under an impact up the side of a building is further down.
            psim.anchor = v4(cr.site - cam, -cr.lift);
            psim.upv = v4(cr.up, dt);
            g.light_pos = v4(cr.site + cr.up * 8.0 * cr.size as f64 - cam, (12.0 + 8.0 * cr.power as f64) * cr.size as f64);
            let l = cr.light();
            g.light_col = [1.0 * l, 0.5 * l, 0.2 * l, 0.0];
            let grow = (cr.time as f32 / 1.2).min(1.0);
            for (i, (p, rad)) in cr.scorch.iter().take(8).enumerate() {
                g.scorch[i] = v4(cr.site + p.as_dvec3() - cam, (*rad * grow) as f64);
            }
            for (i, (p, rad, k, age, seed)) in cr.foam().into_iter().take(8).enumerate() {
                g.foam[2 * i] = v4(cr.site + p.as_dvec3() - cam, rad as f64);
                g.foam[2 * i + 1] = [k, age, seed, 0.0];
            }
            if self.crashed || cr.time < 240.0 {
                // (the airframe's dent stays on the pieces it breaks into: their meshes are in the body frame)
                let dent = (self.plane.dmg.crumple, self.plane.dmg.crumple_dir);
                for (i, d) in cr.debris.iter().enumerate() {
                    if d.sunk {
                        continue;
                    }
                    let m = Mat4::from_scale_rotation_translation(Vec3::splat(d.scale), d.rot.as_quat(), (d.pos - cam).as_vec3()) * Mat4::from_translation(-d.origin);
                    objs.push(DrawObj { mesh: d.mesh, model: m, tint: [1.0, 1.0, 1.0, d.char], glow: [if d.burn > 0.0 { if d.rigid { 0.35 } else { 1.0 } } else if cr.water { 0.0 } else { 0.25 }, self.spec.id as f32, 0.0, i as f32 * 0.37], cast: 0b11, cut: true, tear: [d.tear[0].gpu(), d.tear[1].gpu()], dmg: [d.tear[0].mode, d.tear[1].mode, 0.6, d.jag], crumple: if d.group.is_some() { dent.0 } else { [0.0; 4] }, crumple_dir: if d.group.is_some() { dent.1 } else { [0.0; 4] }, ..DrawObj::DEFAULT });
                }
            }
        }
        // The fire simulation: this frame's sources, and the light it gives off.
        let mut fluid = None;
        if let Some(cr) = self.crash.as_mut() {
            let wind = self.wx.steady(cr.site, 10.0);
            // Once the fire is out and its smoke has gone, the grid rests.
            let spent = cr.fluid.is_empty() && cr.time > 8.0 && self.r.fluid.latest.is_some_and(|st| st.soot < 2.0 && st.emit < 1.0);
            if let Some(dm) = cr.domain.as_mut().filter(|_| !spent) {
                fluid = Some(dm.frame(dt, cam, wind, sun, &cr.fluid, &self.world));
                if let Some(st) = self.r.fluid.latest {
                    // A ball about as big as the burning gas, as bright as flame.
                    let (t, p, _) = cr.last_blast;
                    let flash = p * 6.0 * (-(t as f32) / 0.25).exp();
                    let rad = (0.75 * st.emit.max(0.0).cbrt()).clamp(3.0, 25.0 * cr.size);
                    let l = flash + 2.5 * (st.emit / 300.0).min(1.0);
                    g.light_pos = v4(dm.at_frac(st.emit_c) - cam, rad as f64);
                    g.light_col = [1.0 * l, 0.48 * l, 0.17 * l, 0.0];
                }
            }
        }
        let params = self.instruments(agl);
        let mut own_lights = Vec::new();
        if !self.crashed && !in_menu && self.plane_drawn() {
            let base = Mat4::from_rotation_translation(self.plane.rot.as_quat(), (self.plane.model_pos() - cam).as_vec3());
            let pose = self.plane.pose(&self.model.pieces);
            // Blades while they can be followed by eye, a blur once they cannot.
            let blur = ((self.plane.prop_rate - 30.0) / 25.0).clamp(0.0, 1.0) as f32;
            let dm = self.plane.dmg;
            let kind = self.spec.id as f32;
            let rain_ph = self.glass.phases();
            let bend = self.plane.wing_bend();
            // What the exhaust shows (plane.wgsl, the plume and the nozzles): how far the
            // afterburners are lit, and how hard the engines are running dry (0 idle .. 1).
            let (burner, dry, nozzle_z) = match &self.spec.engine {
                aircraft::Engine::Fan(fe) => (self.plane.burner as f32, (((self.plane.n1 - fe.idle) / (1.0 - fe.idle)).clamp(0.0, 1.0) * if dm.engine > 0.0 { 1.0 } else { 0.0 }) as f32, fe.nozzle_z),
                // (A rocket: how hard the lit engines burn, and which stage's they are with how many of them, see plane.wgsl `rocket_plume`.)
                aircraft::Engine::Rocket(rk) => (self.plane.burner as f32, self.plane.plume_code(), rk.stages[self.plane.stage].z[1]),
                _ => (0.0, 0.0, 0.0),
            };
            // (A rocket's plume also wants to know how thin the air is: 0 at the sea, a half by 20 km, 1 in space; and its tiles how hot.)
            let rocket = self.spec.rocket().is_some();
            let thin = if rocket { 1.0 - (plane::density(geo::pos_to_lla(self.plane.pos).2) / plane::RHO0).min(1.0).powf(0.25) as f32 } else { 0.0 };
            let heat = if rocket { self.plane.heat() } else { 0.0 };
            if burner > 0.01 && self.crash.is_none() {
                // The flames light the tail from behind (turned down at night, as they are, for the eye that has opened up).
                let k = burner * (0.12 + 0.88 * day) * 2.2;
                g.light_pos = v4(self.plane.model_pos() + self.plane.rot * DVec3::new(0.0, 0.0, nozzle_z + 2.0) - cam, 1.3);
                g.light_col = [k, 0.5 * k, 0.2 * k, 0.0];
            }
            if let Some((at, power, t0)) = self.weapon_flash {
                let age = self.real - t0;
                if age < 0.45 {
                    let k = (1.0 - age / 0.45) as f32 * power * (0.25 + 0.75 * day);
                    g.light_pos = v4(at - cam, (6.0 * power as f64).max(2.0));
                    g.light_col = [2.8 * k, 1.1 * k, 0.35 * k, 0.0];
                } else {
                    self.weapon_flash = None;
                }
            }
            // from far outside the cabin interior cannot be seen, skip its vertices.
            let far_out = self.cam_mode != 1 && (cam - self.plane.model_pos()).length() > 40.0;
            for (i, p) in self.model.pieces.iter().enumerate() {
                if far_out && self.piece_inner[i] {
                    continue;
                }
                let hide = match p.vis {
                    airframe::Vis::Always => false,
                    airframe::Vis::SlowProp => blur >= 1.0,
                    airframe::Vis::FastProp => blur <= 0.0,
                    airframe::Vis::Chute => self.plane.spoilers < 0.02,
                };
                if hide || dm.hidden(p) || self.weapons.hides_piece(p.name) {
                    continue;
                }
                let tears = dm.tears_for(p);
                let torn = tears[0].is_some() || tears[1].is_some();
                objs.push(DrawObj {
                    mesh: self.piece_mesh[i],
                    model: base * pose[i],
                    // (Windows: the phases of the water on them, rain.rs Glass::phases; a
                    // rocket's parts: how thin the air is and how hot its tiles. A rocket
                    // has no windows: its "glass" is the exhaust plumes, which spread by
                    // that thinness; given the rain's ever-growing flow phase instead,
                    // they swelled into a white sheet across the whole view.)
                    tint: [blur, burner, dry, if p.glass && !rocket { rain_ph[2] } else { thin }],
                    glow: if p.glass && !rocket { [0.0, kind, rain_ph[0], rain_ph[1]] } else { [0.0, kind, heat, 0.0] },
                    params,
                    cast: 1 << render::PLANE_LAYER,
                    glass: p.glass,
                    cut: self.piece_cut[i] || torn,
                    tear: [tears[0].gpu(), tears[1].gpu()],
                    dmg: [tears[0].mode, tears[1].mode, dm.scuff[p.group], dm.jag_for(p)],
                    dmg2: [dm.oil, dm.crack[0], dm.crack[1], dm.crack[2]],
                    crumple: dm.crumple,
                    crumple_dir: dm.crumple_dir,
                    pose: pose_rows(&pose[i]),
                    flex: match p.group {
                        airframe::G_LWING => bend[0],
                        airframe::G_RWING => bend[1],
                        _ => 0.0,
                    },
                    ..DrawObj::DEFAULT
                });
            }
            // A buckled wing: the same pieces again past the break, swung about
            // the torn skin they hang from.
            for (side, f) in dm.fold.iter().enumerate() {
                if !f.on {
                    continue;
                }
                let g = if side == 0 { airframe::G_LWING } else { airframe::G_RWING };
                let swing = base * f.mat();
                for (i, p) in self.model.pieces.iter().enumerate() {
                    let structure = matches!(p.role, airframe::Role::WingStructure(_) | airframe::Role::TailStructure);
                    if p.group != g || p.glass || (dm.hidden(p) && !structure) {
                        continue;
                    }
                    let stick = if structure { 0.12 * self.spec.span / 5.5 } else { 0.0 };
                    let tears = [f.tear.flip().grow(stick), f.outer.grow(stick)];
                    objs.push(DrawObj {
                        mesh: self.piece_mesh[i],
                        model: swing * pose[i],
                        glow: [0.0, kind, 0.0, 0.0],
                        params,
                        cast: 1 << render::PLANE_LAYER,
                        cut: true,
                        tear: [tears[0].gpu(), tears[1].gpu()],
                        dmg: [tears[0].mode, tears[1].mode, dm.scuff[p.group].max(0.5), f.tear.jag.max(0.03)],
                        ..DrawObj::DEFAULT
                    });
                }
            }
            // Missiles in flight: the same wingtip piece, now on its own.
            for m in &self.weapons.missiles {
                let Some(st) = self.weapons.station(m.station) else { continue };
                let Some(pi) = st.piece else { continue };
                let local = self.model.pieces[pi].pivot.as_dvec3();
                let model = Mat4::from_rotation_translation(m.rot.as_quat(), (m.pos - cam).as_vec3()) * Mat4::from_translation((-local).as_vec3());
                objs.push(DrawObj { mesh: self.piece_mesh[pi], model, tint: [0.0; 4], glow: [0.0, kind, 0.0, 0.0], params, cast: 0, ..DrawObj::DEFAULT });
            }
            self.own_lights(&base, &pose, params[5], &mut g, &mut own_lights);
        }
        if !in_menu {
            self.sheds.draw(cam, params, &mut objs);
            // A booster just let go: its centre engines' flame dying away behind it.
            let ix = |n: &str| self.model.pieces.iter().position(|p| p.name == n);
            if let (true, Some(body), Some(plume)) = (self.plane.stage > 0, ix("booster body"), ix("booster plume")) {
                if let Some((model, age)) = self.sheds.find(self.piece_mesh[body], cam).filter(|s| s.1 < 2.5) {
                    let thin = 1.0 - (plane::density(geo::pos_to_lla(self.plane.pos).2) / plane::RHO0).min(1.0).powf(0.25) as f32;
                    objs.push(DrawObj { mesh: self.piece_mesh[plume], model, tint: [0.0, 0.7 * (1.0 - age / 2.5), 0.9 * 3.0 / 33.0, thin], glow: [0.0, self.spec.id as f32, 0.0, 0.0], params, glass: true, ..DrawObj::DEFAULT });
                }
            }
        }
        crate::gputime::cpu("frame_constants+aircraft_objects");
        let mut insts = Vec::new();
        let mut scenery = Vec::new();
        let mut fall = Vec::new();
        let mut air_lights = own_lights;
        if !in_menu {
            let local = (self.utc + clon.to_degrees() / 15.0).rem_euclid(24.0);
            let sun_up = geo::enu(cam).2.dot(self.sun_dir());
            self.world.car_instances(cam, sun_up, &mut insts, &mut air_lights);
            self.n_cars = insts.len();
            self.world.pedestrian_instances(cam, local as f32, &mut insts);
            // The player's car: the one being driven, or the one left behind.
            if car_drawn(self.mode) {
                let driven = self.mode == Mode::Drive && self.vehicle.is_some();
                let lit = driven && self.car_lights_on();
                if let Some(v) = self.vehicle.as_ref().or(self.last_car.as_ref()) {
                    if let Some(geom) = self.car_geom.get(v.model as usize) {
                        car_instances(cam, v, geom, lit, &mut insts);
                    }
                    if driven {
                        // The car's beams take over the landing lights' (no aircraft is flown).
                        g.spot = [[0.0; 4]; 3];
                        car_lights(cam, v, lit, &mut g, &mut air_lights);
                    }
                }
            }
            // The player on foot: the rigid avatar, unless the eyes are in it.
            // A first-person fall still builds that rig for the canopy's live
            // shoulder attachments, even though the avatar itself is hidden.
            let mut body_rig = None;
            if avatar_drawn(self.mode, self.ground_first_person) || self.character.fall.is_some() || self.shooter_mode() {
                let c = &self.character;
                let (fall, chute) = c.fall.as_ref().map_or((0.0, 0.0), |f| f.pose());
                let up = c.pos.normalize();
                let forward = c.forward();
                let left = up.cross(forward).normalize_or_zero();
                let motion = avatar::Motion {
                    phase: c.gait_phase(),
                    speed: c.speed(),
                    forward: c.vel.dot(forward),
                    side: c.vel.dot(left),
                    vertical: c.vel.dot(up),
                    air: c.air,
                    fall,
                    chute,
                    plane_exit: c.fall.as_ref().map(|f| f.exit),
                    fall_age: c.fall.as_ref().map_or(0.0, |f| f.t),
                    steer: c.fall.as_ref().map_or(0.0, |f| f.steer),
                    car: c.car_bailout,
                    time: self.real,
                    aim: self.arms_pose(),
                    swim: if c.swimming { 1.0 } else { 0.0 },
                };
                let rig = avatar::pose(&motion);
                if avatar_drawn(self.mode, self.ground_first_person) {
                    avatar::instances(cam, c.pos, c.yaw, &rig, self.avatar_style, &mut insts);
                }
                body_rig = Some(rig);
            }
            // The canopy is overhead, so it stays in view in first person too.
            if let (Some(f), Some(rig)) = (self.character.fall.as_ref(), body_rig.as_ref()) {
                bailout::instances(cam, self.character.pos, self.character.yaw, f.open, f.steer, rig, &mut insts);
            }
            // The weapon in hand (in first person too), rockets and wrecks.
            self.arms_instances(cam, body_rig.as_ref(), &mut insts);
            // The police and the pickups.
            if self.mode.ground() || self.mode == Mode::Fall {
                self.law_instances(cam, &mut insts, &mut air_lights);
            }
            self.destr.instances(cam, &mut insts, &mut fall);
            self.destr.skin_frame(cam);
            self.destr.upload_skins(&self.r);
            self.world.airport_instances(cam, (self.wx.wind_from as f32, (self.wx.wind * 1.94384) as f32), self.time, &mut insts, &mut scenery);
            let world = &self.world;
            let before = insts.len();
            self.birds.instances(cam, 2.0 * (fov as f64 * 0.5).tan() / h as f64, &|rel, r| world.in_view(rel, r), &mut insts);
            self.bird_insts = insts.len() - before;
            self.n_scenery = scenery.len();
            // The apron floodlights are on from dusk to dawn.
            let on = 1.0 - ((sun_up as f32 + 0.08) / 0.18).clamp(0.0, 1.0);
            if on > 0.0 {
                self.world.flood_globals(cam, on, &mut g.flood);
            }
            self.world.photo_beacons(cam, &mut air_lights);
        }
        crate::gputime::cpu("instances(cars,airport,birds)");
        let wx_at = if in_menu {
            self.menu.pick
        } else {
            let (la, lo, _) = geo::pos_to_lla(self.plane.pos);
            Some((la.to_degrees(), lo.to_degrees()))
        };
        self.livewx.step(&self.src, &mut self.wx, wx_at, if in_menu { 0.0 } else { dt_real });
        if let Some(px) = self.gclouds.step(&self.src, in_menu) {
            self.r.upload_globe_clouds(&px);
        }
        self.update_mp(in_menu);
        if !in_menu {
            self.update_ramp();
            self.draw_ramp(cam, &mut objs);
            self.draw_mp_planes(cam, dt_real, &mut objs);
        }
        self.live_view = Some((vp, cam));

        // The globe's labels are placed in the window's pixels, not the (maybe smaller) 3D scene's.
        let (ww, wh) = (self.r.config.width as f32, self.r.config.height as f32);
        crate::gputime::cpu("weather_fetch");
        let ui = if in_menu { self.menu_ui(vp, cam, ww, wh) } else { self.ui(agl) };
        crate::gputime::cpu("ui.build(egui)");
        // The smoke volume: a grid around the effects anchor, on its local east/north/up axes.
        {
            let site = cam + DVec3::new(psim.anchor[0] as f64, psim.anchor[1] as f64, psim.anchor[2] as f64);
            let (ve, vn, vu) = geo::enu(site);
            // (coarser round a big fire, as its grid is: see fluid.rs `coarse`)
            let vs = self.crash.as_ref().and_then(|c| c.domain.as_ref()).map(|d| d.sc as f64).unwrap_or(1.0);
            let (cs, zmin) = (render::VOL_CELL as f64 * vs, render::VOL_ZMIN as f64 * vs);
            let lift = self.crash.as_ref().map(|c| c.lift).unwrap_or(0.0);
            let corner = site - ve * (cs * render::VOL_N[0] as f64 * 0.5) - vn * (cs * render::VOL_N[1] as f64 * 0.5) + vu * (zmin - lift);
            g.vol_o = v4(corner - cam, cs);
            g.vol_u = v4(vu, 0.0);
            g.vol_e = v4(ve, 0.0);
            g.vol_n = v4(vn, 0.0);
            psim.ve = v4(ve, cs);
            psim.vn = v4(vn, zmin - lift);
        }
        self.update_autosave(dt_real);
        let pf = self.world.photo_frame(cam);
        let photo = self.world.photo_draws(cam);
        g.photo_vp = pf.mask_vp.to_cols_array_2d();
        g.photo = pf.zone;
        g.photo_c = pf.centre;
        g.photo_sun = pf.sun;
        g.cut = pf.cut;
        g.cut_v = pf.cut_v;
        casc_vp[render::MASK_SLOT] = g.photo_vp;
        crate::gputime::cpu("photo3d.draw_lists");
        let (tiles, tess, details, near) = self.world.draw_lists(cam, focus_abs, CASC, &shadow_vp);
        crate::gputime::cpu("world.draw_lists(culling)");
        let cover = self.world.light_cover(cam);
        // The shore distance field: a step of its rebuild this frame.
        let sf = self.shore.frame(cam);
        casc_vp[render::SHORE_SLOT] = sf.build_vp;
        casc_vp[render::SHORE_WIDE_SLOT] = sf.build_vp_wide;
        g.shore_vp = sf.vp;
        g.shore = [if sf.on { 1.0 } else { 0.0 }, shore::TEXEL as f32, shore::MAX_D, 2.0 * shore::HALF as f32];
        let shore_tiles = if matches!(sf.step, Some(shore::Step::Raster)) { self.world.shore_tiles(cam, sf.build_c) } else { Vec::new() };
        let shore_c = sf.build_c.as_vec3().to_array();
        let fields = if in_menu { Vec::new() } else { self.world.field_draws(cam) };
        let mut shot = match self.shots.first() {
            Some((t, _, _)) if self.real >= *t => {
                // Logged with each scripted shot, for comparing builds.
                log::info!("fps {:.1}  rain {:.2} (glass {:.2}, wet {:.2}, hail {:.2})  sigma {:.2} draft {:.1}  birds {} in {} flocks ({} drawn, nearest {:.0} m)  scenery {}", self.fps, self.cam_rain, self.wx.rain, self.glass.wet, self.cam_hail, self.plane.air.sigma_w, self.plane.air.draft, self.birds.count(), self.birds.flocks.len(), self.bird_insts, self.birds.nearest(self.prev_cam), scenery.len());
                Some(self.shots.remove(0).1)
            }
            _ => None,
        };
        let mut rec_done = false;
        if let Some((dir, start, secs)) = &self.record {
            // The synth runs every frame so it is settled when recording starts.
            let n = (audio::Audio::RATE as f64 / REC_FPS).round() as usize;
            let samples = self.audio.as_ref().map(|a| a.take(n)).unwrap_or_default();
            if self.real >= *start {
                if shot.is_none() {
                    let _ = std::fs::create_dir_all(dir);
                    shot = Some(dir.join(format!("f{:05}.png", self.rec_n)));
                    self.rec_n += 1;
                }
                self.rec_audio.extend(samples);
                if self.real >= start + secs {
                    write_wav(&dir.join("audio.wav"), &self.rec_audio, audio::Audio::RATE);
                    rec_done = true;
                }
            }
        }
        // Scripted shots can pre-position the chase camera for the next capture.
        if let Some((_, _, Some((y, p, d)))) = self.shots.first() {
            (self.cam_yaw, self.cam_pitch, self.cam_dist) = (y.to_radians(), *p, *d);
        }
        let had_shots = shot.is_some() && self.shots.is_empty();
        let (skin_slots, skins) = if in_menu { (Vec::new(), Vec::new()) } else { self.destr.skin_draws() };
        self.r.stats[0] += now.elapsed().as_secs_f64();
        let mut bolts = Vec::new();
        if !in_menu {
            self.lightning.segments(cam, dt, &mut bolts);
        }
        if !in_menu && self.gfx.contrails {
            self.contrails.step(dt, cam, &self.wx, self.doy, Some((&self.plane, self.mode == Mode::Fly && !self.crashed)), &self.mp_players);
            self.contrails.build_draw(cam, vp, &mut self.contrail_draw);
        } else {
            if !self.gfx.contrails && self.contrails.trail_count() > 0 {
                self.contrails.clear();
            }
            self.contrail_draw.nodes.clear();
            self.contrail_draw.segs.clear();
        }
        crate::gputime::cpu("sim.contrails");
        let rain_drops = if in_menu || (self.cam_rain < 0.002 && self.cam_blow < 0.01) { 0 } else { render::RAIN_DROPS };
        crate::gputime::cpu("shore+fields+misc");
        self.r.render(Frame { rain_drops, bolts, contrails: &self.contrail_draw, g, tiles, tess, details, photo, skins, skin_slots, fields, lights: air_lights, objs, insts, scenery, fall, near, casc_vp, shore: sf.step, shore_c, shore_tiles, psim, sim_steps: dt > 0.0, fluid, ocean: self.world.water_in_view().then(|| self.world.ocean.uniform()), egui: Some(ui), shot, cover, glow: glow_px, snow: snow_px, snow_tracks: snow_tr_uploads });
        self.finish_mcp_shots();
        if (had_shots && std::env::args().any(|a| a == "--shot") && self.record.is_none()) || rec_done {
            self.quit = true;
        }
    }

    /// The start screen drawn over the globe: labels, the chosen spot, and the panel.
    fn menu_ui(&mut self, vp: Mat4, cam: DVec3, w: f32, h: f32) -> (Vec<egui::ClippedPrimitive>, egui::TexturesDelta, f32) {
        let raw = self.egui_input();
        let mut go: Option<String> = None;
        let mut start = false;
        let mut jump: Option<(f64, f64, &'static str)> = None;
        let mut airport: Option<u32> = None;
        let alt = self.menu.alt;
        self.src.google.update_attribution(self.menu.lat, self.menu.lon, alt);
        let out = self.egui_ctx.clone().run_ui(raw, |root| {
            let ctx = &root.ctx().clone();
            self.pad_pass(ctx);
            // The main menu, the aircraft and the settings screens each take
            // the whole window; the rest of this draws the globe's.
            match self.menu.screen {
                menu::Screen::Main => {
                    self.main_menu(ctx);
                    padui::focus_ring(ctx, menu::ACCENT);
                    return;
                }
                menu::Screen::Settings => {
                    if settings_ui::show(ctx, self, false) {
                        self.menu.screen = self.menu.set_back;
                        self.pad_home = true;
                    }
                    padui::focus_ring(ctx, menu::ACCENT);
                    return;
                }
                menu::Screen::Aircraft => {
                    self.aircraft_screen(ctx);
                    padui::focus_ring(ctx, menu::ACCENT);
                    return;
                }
                menu::Screen::Fly => {}
            }
            use egui::{Align2, Color32, FontId, RichText};
            let ppp = ctx.pixels_per_point();
            // With a gamepad, X starts at the crosshair in the middle of the screen.
            let aim = padui::active().then(|| egui::pos2(w * 0.5 / ppp, h * 0.5 / ppp));
            // Screen position of a place, if it is on the near side of the planet.
            let project = |lat: f64, lon: f64| -> Option<egui::Pos2> {
                let p = geo::lla_to_pos(lat.to_radians(), lon.to_radians(), 0.0);
                if p.normalize().dot((cam - p).normalize()) < 0.05 {
                    return None;
                }
                let c = vp * (p - cam).as_vec3().extend(1.0);
                if c.w <= 0.0 {
                    return None;
                }
                let (x, y) = ((c.x / c.w * 0.5 + 0.5) * w, (0.5 - c.y / c.w * 0.5) * h);
                (x > -50.0 && y > -50.0 && x < w + 50.0 && y < h + 50.0).then(|| egui::pos2(x / ppp, y / ppp))
            };
            let painter = ctx.layer_painter(egui::LayerId::background());
            let label = |p: egui::Pos2, text: &str, size: f32, col: Color32| {
                painter.text(p + egui::vec2(1.0, 1.0), Align2::LEFT_CENTER, text, menu::medium(size), Color32::from_black_alpha(200));
                painter.text(p, Align2::LEFT_CENTER, text, menu::medium(size), col);
            };
            // (where the other players are on screen: city names give way to theirs)
            let mp_at: Vec<egui::Pos2> = self.mp_world.iter().filter_map(|sp| project(sp.lat_deg(), sp.lon_deg())).collect();
            if alt > 25_000.0 {
                // cities next to the start marker give way to its label.
                let pick_at = self.menu.pick.and_then(|(la, lo)| project(la, lo));
                for (name, lat, lon, tier) in menu::CITIES {
                    if *tier > 1 && alt > 7.0e6 {
                        continue;
                    }
                    let clear = |p: &egui::Pos2| pick_at.is_none_or(|k| (*p - k).length() > 70.0) && mp_at.iter().all(|m| (m.y - p.y).abs() > 16.0 || (m.x - p.x).abs() > 90.0);
                    if let Some(p) = project(*lat, *lon).filter(clear) {
                        painter.circle_filled(p, 2.5, Color32::from_rgba_unmultiplied(255, 255, 255, 220));
                        label(p + egui::vec2(7.0, 0.0), tr_en(name), if *tier == 1 { 14.0 } else { 12.5 }, Color32::from_rgba_unmultiplied(255, 255, 255, 225));
                    }
                }
            }
            // Airports, once zoomed in far enough to tell them apart. Each one can be clicked.
            self.menu.markers.clear();
            if alt < 450_000.0 {
                let db = airports::Db::get();
                let mut n = 0;
                for (i, _) in db.near(self.menu.lat, self.menu.lon, (alt * 1.6).min(600_000.0)) {
                    let a = &db.apts[i as usize];
                    if a.kind < 1 && alt > 60_000.0 || a.kind < 2 && alt > 200_000.0 || !a.any_paved() || n >= 80 {
                        continue;
                    }
                    if let Some(p) = project(a.lat, a.lon) {
                        n += 1;
                        self.menu.markers.push((i, p.x * ppp, p.y * ppp));
                        let chosen = self.menu.airport == Some(i);
                        let hover = ctx.pointer_hover_pos().is_some_and(|h| (h - p).length() < 14.0 / ppp) || aim.is_some_and(|c| (c - p).length() < 28.0);
                        let col = if chosen || hover { menu::ACCENT } else if a.kind == 2 { Color32::from_rgb(120, 200, 255) } else { Color32::from_rgb(170, 200, 220) };
                        if hover {
                            painter.circle_stroke(p, 8.0, egui::Stroke::new(1.5, col));
                            label(p + egui::vec2(if chosen { 18.0 } else { 6.0 }, 16.0), &a.name.chars().take(40).collect::<String>(), 13.0, col);
                        }
                        painter.rect_filled(egui::Rect::from_center_size(p, egui::vec2(5.0, 5.0)), 1.0, col);
                        // the chosen airport is named by the start marker.
                        if !chosen {
                            label(p + egui::vec2(6.0, 0.0), &a.ident, if a.kind == 2 { 13.0 } else { 12.0 }, col);
                        }
                    }
                }
            }
            // The other players (multiplayer, connected): an arrow each, the
            // way they fly, with their name; more about them under the mouse.
            if mp::ENABLED && !self.mp_world.is_empty() {
                let col = MP_COLOUR;
                let shade = Color32::from_black_alpha(170);
                let d = (alt / 111_000.0 * 0.03).clamp(0.002, 0.6);
                let crowd = self.mp_world.len() > 24 && alt > 3.0e6;
                // (a name that would overlap one already written is left to the mouse)
                let mut named: Vec<egui::Rect> = Vec::new();
                for sp in &self.mp_world {
                    let (la, lo) = (sp.lat_deg(), sp.lon_deg());
                    let Some(p) = project(la, lo) else { continue };
                    let h = sp.heading_deg().to_radians();
                    let ahead = project(la + d * h.cos(), lo + d * h.sin() / la.to_radians().cos().max(0.05));
                    let dir = ahead.map(|a| a - p).filter(|v| v.length() > 0.05).map(|v| v.normalized()).unwrap_or(egui::vec2(0.0, -1.0));
                    let side = egui::vec2(-dir.y, dir.x);
                    let arrow = |k: f32| vec![p + dir * 8.0 * k, p - dir * 5.0 * k + side * 5.5 * k, p - dir * 2.0 * k, p - dir * 5.0 * k - side * 5.5 * k];
                    let hover = ctx.pointer_hover_pos().is_some_and(|m| (m - p).length() < 12.0) || aim.is_some_and(|c| (c - p).length() < 20.0);
                    let k = if hover { 1.35 } else { 1.0 };
                    painter.add(egui::Shape::closed_line(arrow(k), egui::Stroke::new(3.0, shade)));
                    // (two triangles: the arrowhead's notch makes it concave)
                    let a = arrow(k);
                    painter.add(egui::Shape::convex_polygon(vec![a[0], a[1], a[2]], col, egui::Stroke::NONE));
                    painter.add(egui::Shape::convex_polygon(vec![a[0], a[2], a[3]], col, egui::Stroke::NONE));
                    let at = p + egui::vec2(11.0, 0.0);
                    let room = egui::Rect::from_min_size(at - egui::vec2(0.0, 9.0), egui::vec2(9.0 * sp.name.chars().count() as f32 + 8.0, 18.0));
                    if hover || (!crowd && named.iter().all(|r| !r.intersects(room))) {
                        label(at, &sp.name, 13.0, col);
                        named.push(room);
                    }
                    if hover {
                        let ac = mp_proto::AIRCRAFT.get(sp.aircraft as usize).copied().unwrap_or("?");
                        let how = if sp.flags & mp_proto::F_GROUND != 0 { t!("game.on_the_ground").to_string() } else { format!("{:.0} ft  ·  {} kt  ·  {:03.0}°", sp.alt_m() * 3.28084, sp.speed, sp.heading_deg()) };
                        label(p + egui::vec2(11.0, 15.0), &format!("{ac}  ·  {how}"), 11.5, Color32::from_rgba_unmultiplied(255, 255, 255, 220));
                    }
                }
            }
            if let Some((lat, lon)) = self.menu.pick {
                if let Some(p) = project(lat, lon) {
                    let accent = menu::ACCENT;
                    let pulse = 11.0 + 3.0 * (self.real * 3.0).sin() as f32;
                    painter.circle_stroke(p, pulse, egui::Stroke::new(2.0, accent));
                    painter.circle_filled(p, 3.5, accent);
                    let name = self.menu.airport.map(|i| airports::Db::get().apts[i as usize].ident.clone());
                    label(p + egui::vec2(18.0, 0.0), &name.unwrap_or_else(|| t!("game.start_here").to_string()), 16.0, accent);
                }
            }
            if let Some(c) = aim {
                let st = egui::Stroke::new(1.5, Color32::from_white_alpha(200));
                let sh = egui::Stroke::new(3.0, Color32::from_black_alpha(110));
                for s in [sh, st] {
                    painter.circle_stroke(c, 9.0, s);
                    for d in [egui::vec2(1.0, 0.0), egui::vec2(-1.0, 0.0), egui::vec2(0.0, 1.0), egui::vec2(0.0, -1.0)] {
                        painter.line_segment([c + d * 13.0, c + d * 20.0], s);
                    }
                }
            }
            use menu::{ACCENT, DIM, TEXT};
            const W: f32 = 340.0;
            const M: f32 = 22.0;
            let screen = ctx.content_rect();
            // Top left: back to the main menu, then the aircraft card (hangar_ui.rs).
            let mut back = false;
            egui::Area::new(egui::Id::unique("menu_back")).fixed_pos(egui::pos2(M, M)).show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(132.0, 34.0), egui::Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("game.menu")));
                let lit = menu::ease(ctx, resp.id, resp.hovered() || resp.has_focus());
                let p = ui.painter();
                p.rect_filled(r, menu::R_WIDGET, menu::mix(menu::PANEL, Color32::from_rgba_premultiplied(40, 47, 58, 238), lit));
                p.rect_stroke(r, menu::R_WIDGET, egui::Stroke::new(1.0, menu::mix(menu::LINE_HI, Color32::from_white_alpha(70), lit)), egui::StrokeKind::Inside);
                menu::chevron(p, r.left_center() + egui::vec2(16.0 - 3.0 * lit, 0.0), 5.5, 2.0, menu::mix(TEXT, ACCENT, lit));
                p.text(r.left_center() + egui::vec2(30.0, 0.0), Align2::LEFT_CENTER, t!("game.menu"), menu::label(), menu::mix(TEXT, Color32::WHITE, lit));
                match Hint::of("Esc", "B") {
                    Hint::Text(h) => {
                        p.text(r.right_center() - egui::vec2(12.0, 0.0), Align2::RIGHT_CENTER, h, FontId::monospace(11.0), DIM);
                    }
                    Hint::Pad(spec) => {
                        let x = r.right() - 10.0 - padui::spec_width(p, spec, 18.0);
                        padui::paint_spec(p, x, r.center().y, spec, 18.0, DIM);
                    }
                    Hint::None => {}
                }
                if resp.clicked() {
                    back = true;
                }
                if self.menu.pick.is_none() {
                    self.pad_home_focus(&resp);
                }
            });
            if back {
                self.menu_back();
            }
            // Top middle, while multiplayer is on: how many fly (they are on
            // the globe), or how the connection stands; it opens its settings.
            if mp::ENABLED && self.mp_on {
                let (col, line) = self.mp_line();
                let (title, sub) = match self.mp_flying() {
                    Some(n) => (n, line),
                    None => (line, String::new()),
                };
                let mut open = false;
                egui::Area::new(egui::Id::unique("menu_mp")).anchor(Align2::CENTER_TOP, [0.0, M]).show(ctx, |ui| {
                    let tg = ui.painter().layout_no_wrap(title.clone(), menu::label(), TEXT);
                    let sg = ui.painter().layout_no_wrap(sub.clone(), menu::caption(), DIM);
                    let w = (tg.size().x.max(sg.size().x) + 52.0).clamp(160.0, (screen.width() - 2.0 * (W + 2.0 * M)).max(160.0));
                    let h = if sub.is_empty() { 34.0 } else { 46.0 };
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("game.multiplayer")));
                    let lit = menu::ease(ctx, resp.id, resp.hovered() || resp.has_focus());
                    let p = ui.painter().with_clip_rect(r);
                    p.rect_filled(r, menu::R_WIDGET, menu::mix(menu::PANEL, Color32::from_rgba_premultiplied(40, 47, 58, 238), lit));
                    p.rect_stroke(r, menu::R_WIDGET, egui::Stroke::new(1.0, menu::mix(menu::LINE_HI, Color32::from_white_alpha(70), lit)), egui::StrokeKind::Inside);
                    p.circle_filled(egui::pos2(r.left() + 18.0, r.center().y), 4.0, col);
                    if sub.is_empty() {
                        p.galley(egui::pos2(r.left() + 32.0, r.center().y - tg.size().y * 0.5), tg, menu::mix(TEXT, Color32::WHITE, lit));
                    } else {
                        p.galley(egui::pos2(r.left() + 32.0, r.top() + 6.0), tg, menu::mix(TEXT, Color32::WHITE, lit));
                        p.galley(egui::pos2(r.left() + 32.0, r.bottom() - 6.0 - sg.size().y), sg, DIM);
                    }
                    if resp.clicked() {
                        open = true;
                    }
                });
                if open {
                    self.open_settings(settings_ui::Section::Multiplayer, menu::Screen::Fly);
                }
            }
            // Below Back: where to spawn on the map.
            let top = M + 34.0 + 12.0;
            // room for the pinned start point and spawn button, as last frame.
            let foot_h = ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("globe_pinned_h"))).unwrap_or(130.0);
            let body_h = (screen.bottom() - M - top - 40.0 - 28.0 - foot_h).max(48.0);
            egui::Area::new(egui::Id::unique("menu")).anchor(Align2::LEFT_TOP, [M, top]).show(ctx, |ui| {
                ui.set_max_height(screen.bottom() - M - top);
                menu::panel().inner_margin(egui::Margin::symmetric(16, 14)).show(ui, |ui| {
                    ui.set_width(W - 32.0);
                    menu::window_title(ui, t!("game.start_location"));
                    egui::ScrollArea::vertical().max_height(body_h).auto_shrink([false, true]).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let summary = if self.menu.search.trim().is_empty() { String::new() } else { self.menu.search.chars().take(18).collect() };
                        menu::section(ui, "search", t!("game.search"), &summary, true, |ui| {
                            ui.horizontal(|ui| {
                                let resp = ui.add(egui::TextEdit::singleline(&mut self.menu.search).desired_width(ui.available_width() - 56.0).hint_text(t!("game.city_address_or_airport_sfo")).margin(egui::vec2(8.0, 6.0)));
                                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if (ui.add(egui::Button::new(RichText::new(t!("game.go")).font(menu::body())).min_size(egui::vec2(48.0, 28.0))).clicked() || enter) && !self.menu.search.trim().is_empty() {
                                    go = Some(self.menu.search.trim().to_string());
                                }
                            });
                            ui.add_space(2.0);
                            let tip = if padui::active() { t!("game.or_turn_the_globe_left") } else { t!("game.or_drag_the_globe_scroll") };
                            ui.label(RichText::new(tip).font(menu::caption()).color(DIM));
                        });
                        let place = menu::QUICK.iter().find(|q| self.menu.pick == Some((q.1, q.2))).map(|q| tr_en(q.0)).unwrap_or("");
                        menu::section(ui, "places", t!("game.places"), place, false, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
                                for (name, lat, lon) in menu::QUICK {
                                    let sel = self.menu.pick == Some((*lat, *lon));
                                    if ui.add(egui::Button::new(RichText::new(tr_en(name)).font(menu::caption())).selected(sel)).clicked() {
                                        jump = Some((*lat, *lon, name));
                                    }
                                }
                            });
                        });
                        padui::follow_focus(ui);
                    });
                    // pinned under the list: the start point, a summary and spawn.
                    let pin_top = ui.cursor().top();
                    ui.add_space(12.0);
                    menu::heading(ui, t!("game.start_point"));
                    ui.add_space(2.0);
                    match self.menu.pick {
                        Some((lat, lon)) => {
                            let name = if self.menu.pick_name.is_empty() { t!("game.unnamed_spot").to_string() } else { self.menu.pick_name.chars().take(90).collect() };
                            ui.add(egui::Label::new(RichText::new(name).font(menu::item_title()).color(Color32::WHITE)).wrap());
                            ui.label(RichText::new(t!("game.local", menu::latlon(lat, lon), menu::hhmm(self.menu.hour))).font(menu::caption()).color(DIM));
                        }
                        None => {
                            ui.label(RichText::new(t!("game.pick_a_place_or_click")).font(menu::body()).color(DIM));
                        }
                    }
                    ui.add_space(14.0);
                    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top() - 7.0, egui::Stroke::new(1.0, menu::LINE));
                    if self.menu.pick.is_some() {
                        let wx = if self.wx.live { t!("game.real_weather").to_string() } else { self.wx.summary().to_lowercase() };
                        let line = format!("{}  ·  {wx}", menu::hhmm(self.menu.hour));
                        ui.add(egui::Label::new(RichText::new(line).font(menu::caption()).color(TEXT)).wrap());
                        ui.add_space(8.0);
                    }
                    let text = if self.menu.starting { t!("game.preparing_2") } else { t!("game.take_off") };
                    let ready = self.menu.pick.is_some() && !self.menu.starting;
                    let take_off = menu::wide_button(ui, text, if ready { Hint::of("Enter", "Menu") } else { Hint::None }, true, ready);
                    if take_off.clicked() {
                        start = true;
                    }
                    if ready {
                        self.pad_home_focus(&take_off);
                    }
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("globe_pinned_h"), ui.cursor().top() - pin_top));
                });
            });

            // On the right: the weather and the time.
            let right_h = (screen.height() - M - 64.0 - 28.0).max(200.0);
            egui::Area::new(egui::Id::unique("menu_setup")).anchor(Align2::RIGHT_TOP, [-M, M]).show(ctx, |ui| {
                // (an area lays out in last frame's size: let it grow as sections open)
                ui.set_max_height(right_h);
                menu::panel().inner_margin(egui::Margin::symmetric(16, 14)).show(ui, |ui| {
                    ui.set_width(320.0);
                    menu::window_title(ui, t!("game.conditions"));
                    egui::ScrollArea::vertical().max_height(right_h - 40.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().slider_width = 116.0;
                        let wx = self.wx.summary();
                        menu::section(ui, "weather", t!("game.weather"), &wx, true, |ui| {
                            self.wx.start_weather(ui);
                        });
                        let when = format!("{} · {}", menu::hhmm(self.menu.hour), weather::date_label(self.doy));
                        menu::section(ui, "time", t!("game.time"), &when, false, |ui| {
                            weather::Weather::start_time(ui, &mut self.menu.hour, &mut self.doy, &mut self.wx.real_time);
                        });
                        padui::follow_focus(ui);
                    });
                });
            });
            self.credits(ctx);
            padui::focus_ring(ctx, ACCENT);
        });
        self.egui_state.handle_platform_output(&self.window, out.platform_output);
        if self.mouse_captured { self.window.set_cursor_visible(false); }
        if let Some((lat, lon, name)) = jump {
            self.menu.look_at(lat, lon, 30_000.0);
            self.menu.pick = Some((lat, lon));
            self.menu.pick_name = tr_en(name).to_string();
            self.menu.airport = None;
            self.menu.runway = None;
        }
        if let Some(i) = airport {
            self.choose_airport(i);
        }
        let want = aircraft::nth(self.menu.aircraft);
        if !std::ptr::eq(want, self.spec) {
            self.want_aircraft(want);
        }
        if let Some(i) = go.as_deref().and_then(|q| airports::Db::get().find(q)) {
            self.choose_airport(i);
            go = None;
        }
        if let Some(q) = go {
            self.menu.pick_name = t!("game.searching_for", q);
            let (tx, rx) = std::sync::mpsc::channel();
            let src = self.src.clone();
            std::thread::spawn(move || {
                let _ = tx.send(geocode(&src.fetch, &q).map(|(la, lo, name)| (la, lo, 0.0, name)));
            });
            self.goto_rx = Some(rx);
        }
        if start {
            self.begin();
        }
        let jobs = self.egui_ctx.tessellate(out.shapes, out.pixels_per_point);
        (jobs, out.textures_delta, out.pixels_per_point)
    }

    /// The data credits for the corner of the screen (the Google Maps logo
    /// goes before them while Google's data is shown, see `credits`).
    fn attribution(&self) -> String {
        let g = &self.src.google;
        let p = self.world.photo();
        let photo = if p.zone_r > 0.0 && p.stats.0 > 0 { format!("3D: {}  ·  ", if p.credits.is_empty() { "Google" } else { &p.credits }) } else { String::new() };
        let mut live = String::new();
        if self.wx.live && (!self.wx.live_cells.is_empty() || self.wx.deck_goal.is_some()) {
            live += t!("game.weather_radar_rainviewer");
        }
        if self.mode != Mode::Menu && self.snow == snow::Mode::Auto && self.snowmap.shown().is_some() {
            live += t!("game.snow_cover_ims_u_s");
        }
        // The hand-made Antwerp scenery is built on Flemish open data (Modellicentie
        // voor gratis hergebruik: GRB footprints, DHMV II heights, the 2025 orthophoto).
        if self.mode != Mode::Menu && self.n_scenery > 0 {
            live += "  ·  EBAW: Bron: GRB, DHMV II, Luchtopnamen Digitaal Vlaanderen";
        }
        if self.mode == Mode::Menu && self.gclouds.shown {
            live += t!("game.clouds_live_cloud_maps_matt");
        }
        photo + &if g.enabled() {
            let c = g.attribution.lock();
            let c = if c.is_empty() { t!("game.imagery_google").to_string() } else { c.clone() };
            format!("{c}  ·  {}", attribution_rest())
        } else {
            format!("{}  ·  {}", attribution_default(), attribution_rest())
        } + &live
    }

    /// The ground HUD: the player's health, and in a car its speed and gear,
    /// the camera, and what E would do. Flight instruments stay out of the way
    /// on the ground, and the minimap has the lower left.
    fn ground_hud(&mut self, ctx: &egui::Context) {
        use egui::{Align2, Color32, RichText};
        self.arms_hud(ctx);
        self.law_hud(ctx);
        let (fill, value) = health_bar(self.character.health);
        // The switch keys, in the corner: which key takes the player to which
        // way of getting about, as bound in the context they are in now.
        let switch_rows: Vec<(String, &'static str)> = match self.mode {
            Mode::Walk | Mode::Drive => {
                let kind = if self.mode == Mode::Drive { bind::Context::Car } else { bind::Context::Foot };
                let key = |id: &str| bind::action_in(kind, id).and_then(|a| self.binds.key_of(kind, a)).map(bind::key_name).unwrap_or_else(|| "—".to_string());
                if self.mode == Mode::Drive {
                    vec![(key("quick_car"), t!("ground.switch_to_foot")), (key("car_enter_exit"), t!("ground.leave_car"))]
                } else {
                    vec![(key("quick_car"), t!("ground.switch_to_car")), (key("interact"), t!("ground.switch_nearby"))]
                }
            }
            _ => Vec::new(),
        };
        let drive_readout = (self.mode == Mode::Drive).then(|| self.vehicle.as_ref().map_or((0.0, 1), |v| (v.speed(), v.gear)));
        egui::Area::new(egui::Id::unique("ground hud")).anchor(Align2::RIGHT_BOTTOM, [-24.0, -40.0]).interactable(false).show(ctx, |ui| {
            self.arms_panel(ui);
            if let Some((speed, gear)) = drive_readout {
                egui::Frame::new().fill(Color32::from_black_alpha(150)).corner_radius(menu::R_WIDGET).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.set_width(240.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(drive_speed_text(speed)).font(menu::bold(34.0)).color(Color32::WHITE));
                        ui.label(RichText::new(t!("ground.kmh")).font(menu::caption()).color(menu::DIM));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(drive_gear_text(gear)).font(menu::bold(22.0)).color(menu::ACCENT));
                            ui.label(RichText::new(t!("ground.gear")).font(menu::caption()).color(menu::DIM));
                        });
                    });
                });
                ui.add_space(6.0);
            }
            egui::Frame::new().fill(Color32::from_black_alpha(150)).corner_radius(menu::R_WIDGET).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(240.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t!("ground.health")).font(menu::caption()).color(menu::DIM));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(value).font(menu::semibold(13.0)).color(if fill < 0.3 { menu::BAD } else { Color32::WHITE }));
                    });
                });
                let (r, _) = ui.allocate_exact_size(egui::vec2(216.0, 8.0), egui::Sense::hover());
                let p = ui.painter();
                p.rect_filled(r, 3.0, Color32::from_gray(50));
                let mut bar = r;
                bar.set_width(r.width() * fill);
                p.rect_filled(bar, 3.0, if fill < 0.3 { menu::BAD } else { menu::ACCENT });
                ui.add_space(3.0);
                let view = if self.mode == Mode::Drive {
                    if self.ground_first_person { t!("ground.hood_view") } else { t!("ground.chase_view") }
                } else if self.ground_first_person {
                    t!("ground.first_person")
                } else {
                    t!("ground.third_person")
                };
                ui.label(RichText::new(view).font(menu::caption()).color(menu::DIM));
                if !switch_rows.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(t!("ground.switch_title")).font(menu::caption()).color(menu::DIM));
                    for (key, what) in &switch_rows {
                        ui.horizontal(|ui| {
                            ui.add_sized([44.0, 18.0], egui::Label::new(RichText::new(key.as_str()).font(menu::semibold(13.0)).color(menu::ACCENT)));
                            ui.label(RichText::new(*what).font(menu::caption()).color(Color32::WHITE));
                        });
                    }
                }
            });
        });
        if self.mode == Mode::Fall {
            let c = &self.character;
            let (lat, lon, alt) = geo::pos_to_lla(c.pos);
            let agl = self.world.ground(lat, lon).map_or(alt, |g| alt - g.h);
            let up = c.pos.normalize();
            let (east, north, _) = geo::enu(c.pos);
            let down = -c.vel.dot(up);
            let wind_dir = (c.wind.dot(east).atan2(c.wind.dot(north)).to_degrees() + 180.0).rem_euclid(360.0);
            let wind_speed = c.wind.length();
            let fall = c.fall.as_ref();
            let freefall = fall.is_some_and(|f| f.phase == bailout::Phase::Freefall);
            let (title, hint, colour) = match fall {
                Some(f) if f.phase == bailout::Phase::Freefall => {
                    let low = agl < 400.0;
                    let title = if f.exit == bailout::Exit::Eject { t!("fall.title_ejected") } else { t!("fall.title_freefall") };
                    (title, t!("fall.track_hint"), if low { menu::BAD } else { Color32::WHITE })
                }
                Some(f) if f.open < 0.98 => (t!("fall.title_opening"), t!("fall.steer_hint"), menu::ACCENT),
                _ => (t!("fall.title_canopy"), t!("fall.steer_hint"), menu::ACCENT),
            };
            egui::Area::new(egui::Id::unique("fall hud")).anchor(Align2::RIGHT_BOTTOM, [-24.0, -132.0]).interactable(false).show(ctx, |ui| {
                egui::Frame::new().fill(Color32::from_black_alpha(160)).corner_radius(menu::R_WIDGET).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.set_width(240.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).font(menu::caption()).color(colour));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if fall.is_some_and(|f| f.phase == bailout::Phase::Freefall && agl < 400.0) {
                                ui.label(RichText::new(t!("fall.low")).font(menu::bold(15.0)).color(menu::BAD).extra_letter_spacing(1.0));
                            }
                        });
                    });
                    ui.add_space(3.0);
                    let row = |ui: &mut egui::Ui, what: &str, what_value: String| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(what).font(menu::caption()).color(menu::DIM));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(what_value).font(menu::semibold(13.0)).color(Color32::WHITE));
                            });
                        });
                    };
                    row(ui, t!("fall.altitude"), format!("{agl:.0} m"));
                    row(ui, t!("fall.descent"), format!("{down:.1} m/s"));
                    row(ui, t!("fall.wind"), format!("{wind_dir:03.0}°  {wind_speed:.0} m/s"));
                    if let Some(f) = fall.filter(|f| f.phase == bailout::Phase::Canopy && f.open < 0.98) {
                        row(ui, t!("fall.title_opening"), format!("{:.0} %", f.open * 100.0));
                    }
                    ui.add_space(3.0);
                    ui.label(RichText::new(hint).font(menu::caption()).color(menu::DIM));
                    if fall.is_some_and(|f| f.phase == bailout::Phase::Canopy) {
                        ui.label(RichText::new(t!("fall.speed_hint")).font(menu::caption()).color(menu::DIM));
                    }
                });
            });
            if freefall {
                // The parachute button: a mouse click does what the jump key
                // and the pad's A do. The area is interactive so the button is
                // not just a label, and clicking it never starts a look drag.
                let key_label = bind::action_in(bind::Context::Foot, "jump")
                    .and_then(|a| self.binds.key_of(bind::Context::Foot, a))
                    .map(bind::key_name)
                    .unwrap_or_else(|| "Space".to_string());
                let pad_label = padmap::FOOT_LAYOUT.iter().find(|(id, _)| *id == "jump").map(|(_, c)| c.spec()).unwrap_or_else(|| "A".to_string());
                let label = format!("{}   {}", if padui::active() { pad_label } else { key_label }, t!("fall.open_button"));
                let mut pull = false;
                egui::Area::new(egui::Id::unique("fall pull")).anchor(Align2::CENTER_BOTTOM, [0.0, -110.0]).interactable(true).show(ctx, |ui| {
                    egui::Frame::new().fill(Color32::from_black_alpha(140)).corner_radius(menu::R_WIDGET).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
                        let b = ui.add(egui::Button::new(RichText::new(label).font(menu::bold(15.0)).color(menu::ON_ACCENT)).fill(menu::ACCENT).corner_radius(menu::R_WIDGET).min_size(egui::vec2(270.0, 40.0))).on_hover_cursor(egui::CursorIcon::PointingHand);
                        pull = b.clicked();
                    });
                });
                if pull {
                    // The same input the key and the pad feed: the next fall
                    // step pulls the ripcord and reports it.
                    self.pad_jump = true;
                }
            }
        }
        if self.mode == Mode::Drive {
            // What drives the car, for the device in hand: keys or pad buttons.
            let pad = padui::active();
            let key_of = |id: &str| {
                bind::action_in(bind::Context::Car, id)
                    .and_then(|a| self.binds.key_of(bind::Context::Car, a))
                    .map(bind::key_name)
                    .unwrap_or_else(|| "—".to_string())
            };
            let pair = |a: &str, b: &str| format!("{} / {}", key_of(a), key_of(b));
            let spec = |id: &str| padmap::CAR_LAYOUT.iter().find(|(i, _)| *i == id).map(|(_, c)| c.spec()).unwrap_or_default();
            let moving = self.vehicle.as_ref().is_some_and(|v| v.vel.length() >= character::CAR_BAILOUT_SPEED);
            let leave = if moving { t!("ground.bail_out_car") } else { t!("ground.leave_car") };
            let rows: [Vec<(String, &'static str)>; 2] = if pad {
                [
                    vec![
                        (spec("car_throttle"), t!("action.car_throttle")),
                        (spec("car_brake"), t!("action.car_brake")),
                        ("LS".into(), t!("gamepad.steer")),
                        (spec("car_handbrake"), t!("action.car_handbrake")),
                    ],
                    vec![(spec("car_enter_exit"), leave), (spec("car_horn"), t!("action.car_horn")), (spec("car_lights"), t!("action.car_lights")), (spec("camera"), t!("ground.camera"))],
                ]
            } else {
                [
                    vec![
                        (key_of("car_throttle"), t!("action.car_throttle")),
                        (key_of("car_brake"), t!("action.car_brake")),
                        (pair("car_steer_left", "car_steer_right"), t!("gamepad.steer")),
                    ],
                    vec![
                        (key_of("car_handbrake"), t!("action.car_handbrake")),
                        (key_of("car_enter_exit"), leave),
                        (key_of("car_horn"), t!("action.car_horn")),
                        (key_of("car_lights"), t!("action.car_lights")),
                        (key_of("camera"), t!("ground.camera")),
                    ],
                ]
            };
            egui::Area::new(egui::Id::unique("drive hints")).anchor(Align2::CENTER_BOTTOM, [0.0, -40.0]).interactable(false).show(ctx, |ui| {
                egui::Frame::new().fill(Color32::from_black_alpha(140)).corner_radius(menu::R_WIDGET).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for row in rows.iter().filter(|r| !r.is_empty()) {
                        if pad {
                            let items: Vec<(&str, &str)> = row.iter().map(|(s, w)| (s.as_str(), *w)).collect();
                            padui::prompts(ui, &items, 20.0, 12.5, menu::TEXT);
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                for (k, (key, what)) in row.iter().enumerate() {
                                    if k > 0 {
                                        ui.add_space(14.0);
                                    }
                                    menu::key_cap(ui, key);
                                    ui.label(RichText::new(*what).font(menu::label()).color(menu::TEXT));
                                }
                            });
                        }
                    }
                });
            });
        }
        // What the interact action does from here (controller button or bound key).
        let prompt: Option<String> = match self.mode {
            Mode::Walk if self.character.car_bailout.is_none() => {
                let in_reach = self.last_car.as_ref().is_some_and(|v| (v.pos - self.character.pos).length() < 4.0);
                let own_aircraft = self.plane_visible && self.plane.on_ground && (self.plane.pos - self.character.pos).length() < AIRCRAFT_REACH;
                if in_reach {
                    Some(t!("ground.re_enter_car").into())
                } else if self.police_car_in_reach().is_some() {
                    Some(t!("ground.take_police_car").into())
                } else if self.traffic_in_reach(TALK_RADIUS) {
                    Some(t!("ground.take_moving_car").into())
                } else if self.world.nearest_parked_car(self.character.pos, TALK_RADIUS).is_some() {
                    Some(t!("ground.take_car").into())
                } else if own_aircraft {
                    Some(t!("ground.re_enter_aircraft").into())
                } else if let Some(p) = self.ramp_prompt() {
                    Some(p)
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(what) = prompt {
            let (ctx_kind, act_id, pad_spec) = (bind::Context::Foot, "interact", padmap::FOOT_LAYOUT.iter().find(|(id, _)| *id == "interact").map(|(_, c)| c.spec()).unwrap_or_else(|| "Y".to_string()));
            let key_label = bind::action_in(ctx_kind, act_id)
                .and_then(|a| self.binds.key_of(ctx_kind, a))
                .map(bind::key_name)
                .unwrap_or_else(|| "F".to_string());
            egui::Area::new(egui::Id::unique("ground prompt")).anchor(Align2::CENTER_BOTTOM, [0.0, -100.0]).interactable(false).show(ctx, |ui| {
                egui::Frame::new().fill(Color32::from_black_alpha(140)).corner_radius(menu::R_WIDGET).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if padui::active() {
                            padui::glyphs(ui, &pad_spec, 22.0);
                        } else {
                            menu::key_cap(ui, &key_label);
                        }
                        ui.label(RichText::new(what).font(menu::label()).color(menu::TEXT));
                    });
                });
            });
        }
    }

    /// The bottom-right credits: Google's logo (its official outlined
    /// artwork, unaltered, 22 px with its outline, clear space round it) while
    /// their imagery or 3D tiles are on screen, then the data credits.
    fn credits(&mut self, ctx: &egui::Context) {
        use egui::{Align2, Color32, RichText};
        // (Aircraft-picker stills show the aircraft alone.)
        if still_mode() { return; }
        let logo = self.google_shown().then(|| {
            self.gm_logo
                .get_or_insert_with(|| {
                    let img = image::load_from_memory(include_bytes!("../assets/google_maps_logo.png")).expect("logo").to_rgba8();
                    let size = [img.width() as usize, img.height() as usize];
                    ctx.load_texture("google maps logo", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR)
                })
                .clone()
        });
        let text = self.attribution();
        // The logo on a line of its own at the right, above the credits (which
        // can run long), so nothing else on screen comes near it.
        egui::Area::new(egui::Id::unique("attr")).anchor(Align2::RIGHT_BOTTOM, [-10.0, -5.0]).show(ctx, |ui| {
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Max), |ui| {
                ui.label(RichText::new(text).size(10.0).color(Color32::from_rgba_unmultiplied(255, 255, 255, 110)));
                if let Some(t) = logo {
                    let s = t.size_vec2();
                    ui.add_space(4.0);
                    ui.add(egui::Image::new(&t).fit_to_exact_size(egui::vec2(s.x * 22.0 / s.y, 22.0)).alt_text("Google Maps"));
                }
            });
        });
    }

    /// Whether Google's data is on screen (its credit is shown, HUD or not).
    fn google_shown(&self) -> bool {
        self.src.google.enabled() || self.world.photo().stats.0 > 0
    }

    /// Hands changed graphics settings to the renderer and the world.
    fn apply_graphics(&mut self) {
        let g = self.dynq.settings(&self.gfx, self.storms_seen);
        self.gfx_eff = g;
        // (from the player's setting, not the lowered one: dynamic terrain
        // detail must not drop loaded tiles that would then be fetched again)
        self.world.tile_cap = self.gfx.tile_cap();
        if self.gfx_applied == Some(g) {
            return;
        }
        self.r.set_upscaler(g.upscaler);
        self.r.set_scale(g.render_scale());
        self.r.set_shadow_res(g.shadow_res());
        self.r.set_vsync(g.vsync);
        self.r.ao = g.ao;
        self.r.cloud_step = g.cloud_step();
        self.r.clouds = g.clouds_on();
        self.r.cloud_shadows = g.clouds_on() && g.cloud_shadows;
        self.r.set_cloud_shadow_slices(g.cloud_shadow_slices());
        self.world.lod_k = g.lod_k();
        self.world.reach_k = g.reach();
        self.world.city_k = g.city_k();
        self.world.spare_builds = g.spare_builds();
        self.world.max_build_jobs = g.max_build_jobs();
        self.world.tree_far = g.tree_far();
        self.world.tree_imp_k = g.tree_imp_k();
        self.world.cars = g.car_density();
        if g.dynamic && self.gfx_applied.is_some_and(|a| a.dynamic) {
            log::info!("dynamic quality: step {}/{} ({:.1} ms), {:.0}%, shadows {}, clouds {} (shadows {}), storms {}, terrain {}, city {}, trees {}, AO {}, water {}", self.dynq.down, self.dynq.depth(), self.dynq.ema, g.render_scale() * 100.0, g.shadows.name(), g.clouds.name(), g.cloud_shadows, g.storms.name(), g.terrain.name(), g.city.name(), g.trees.name(), g.ao, g.water.name());
        } else if self.gfx_applied.is_some() {
            log::info!("graphics: {} at {:.0}%, shadows {}, clouds {} (shadows {}), storms {}, contrails {}, terrain {}, scenery {}, city {}, trees {}, traffic {}, AO {}, water {}, MSAA {}x", g.matches().map(graphics::Preset::name).unwrap_or("custom"), g.scale * 100.0, g.shadows.name(), g.clouds.name(), g.cloud_shadows, g.storms.name(), g.contrails, g.terrain.name(), g.scenery.name(), g.city.name(), g.trees.name(), g.cars.name(), g.ao, g.water.name(), g.msaa);
        }
        self.gfx_applied = Some(g);
    }

    /// The pause menu: full screen over the dimmed, stopped game. A
    /// column of big buttons on the left; the key list and the failures open
    /// in a panel beside it; Settings opens the settings screen (settings_ui.rs).
    fn pause_menu(&mut self, ctx: &egui::Context, act: &mut Option<PauseAct>, lat: f64, lon: f64, local: f64) {
        use egui::{Align2, Color32, RichText};
        use menu::{Page, ACCENT, DIM, TEXT};
        if self.pause_page.is_info() {
            self.pause_page = Page::Game;
        }
        if self.pause_page == Page::Settings {
            if settings_ui::show(ctx, self, true) {
                self.pause_page = Page::Game;
                self.pad_home = true;
            }
            return;
        }
        // The backdrop dims the scene (darkest behind the buttons) and keeps the mouse from the camera behind it.
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("pause_dim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            ui.allocate_response(screen.size(), egui::Sense::click());
            let p = ui.painter();
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(150));
            let mut mesh = egui::Mesh::default();
            let (l, r) = (Color32::from_black_alpha(130), Color32::TRANSPARENT);
            let mid = screen.left() + screen.width() * 0.6;
            mesh.colored_vertex(screen.left_top(), l);
            mesh.colored_vertex(egui::pos2(mid, screen.top()), r);
            mesh.colored_vertex(egui::pos2(mid, screen.bottom()), r);
            mesh.colored_vertex(screen.left_bottom(), l);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(mesh);
        });
        let pad = padui::active();
        let ground = self.mode.ground();
        let margin = if screen.width() < 1100.0 { 40.0 } else { 72.0 };
        let col_w = 380.0f32.min(screen.width() * 0.4);
        egui::Area::new(egui::Id::unique("pause")).order(egui::Order::Foreground).anchor(Align2::LEFT_CENTER, [margin, 0.0]).show(ctx, |ui| {
            ui.set_width(col_w);
            menu::screen_heading(ui, t!("game.paused"));
            ui.add_space(22.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            let page = self.pause_page;
            let resume = menu::big_button(ui, t!("game.resume"), Hint::of("Esc", "B"), true, false);
            if resume.clicked() {
                *act = Some(PauseAct::Resume);
            }
            if page == Page::Game {
                self.pad_home_focus(&resume);
            }
            ui.add_space(8.0);
            let pages: &[(Page, &str)] = if ground {
                &[(Page::Settings, t!("game.settings")), (Page::Controls, t!("game.controls_reference"))]
            } else {
                &[(Page::Settings, t!("game.settings")), (Page::Controls, t!("game.controls_reference")), (Page::Failures, t!("game.failures_2"))]
            };
            for &(p, text) in pages {
                let b = menu::big_button(ui, text, Hint::None, false, page == p);
                if b.clicked() {
                    self.pause_page = if page == p && p != Page::Settings { Page::Game } else { p };
                    self.pad_home = p == Page::Settings;
                }
                if page == p {
                    self.pad_home_focus(&b);
                }
            }
            ui.add_space(14.0);
            if !ground && menu::big_button(ui, t!("game.respawn_in_the_air"), Hint::of("R", ""), false, false).clicked() {
                *act = Some(PauseAct::Respawn);
            }
            // Leaving: back to the map for a new start (its Menu button goes on to the main menu).
            let leave_label = if ground { t!("game.return_to_map") } else { t!("game.end_flight") };
            if menu::big_button(ui, leave_label, Hint::Text(t!("game.pick_a_new_start")), false, false).clicked() {
                *act = Some(PauseAct::Globe);
            }
            ui.add_space(14.0);
            // Quit, quieter: a plain line rather than a big button.
            let q = ui.add(egui::Button::new(RichText::new(t!("game.quit_to_desktop")).font(menu::label()).color(DIM)).frame(false));
            if q.clicked() {
                *act = Some(PauseAct::Quit);
            }
            ui.add_space(18.0);
            if pad {
                padui::prompts(ui, &[("Dpad", tr_en("move")), ("A", tr_en("press")), ("B", tr_en("back"))], 20.0, 12.0, DIM);
            } else {
                let t = if ground { t!("game.while_on_ground_hints") } else { t!("game.while_you_fly_tab_opens") };
                ui.add(egui::Label::new(RichText::new(t).font(menu::caption()).color(DIM)).wrap());
            }
        });

        // Where and when, small in the top right corner.
        egui::Area::new(egui::Id::unique("pause_where")).order(egui::Order::Foreground).anchor(Align2::RIGHT_TOP, [-margin * 0.5, margin * 0.5]).show(ctx, |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let where_mode = match self.mode {
                    Mode::Walk => t!("ground.on_foot"),
                    Mode::Drive => t!("ground.in_the_car"),
                    Mode::Fall => t!("fall.title_freefall"),
                    Mode::Fly | Mode::Menu => self.spec.name,
                };
                ui.label(RichText::new(where_mode).font(menu::item_title()).color(TEXT));
                ui.label(RichText::new(menu::latlon(lat, lon)).font(menu::caption()).color(DIM));
                ui.label(RichText::new(t!("game.local_2", menu::hhmm(local))).font(menu::caption()).color(DIM));
            });
        });

        // The key list or the failures, beside the buttons.
        if matches!(self.pause_page, Page::Controls | Page::Failures) {
            let x = margin + col_w + 48.0;
            let w = (screen.width() - x - margin).clamp(300.0, 820.0);
            let h = screen.height() - 2.0 * margin.max(64.0);
            egui::Area::new(egui::Id::unique("pause_page")).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, margin.max(64.0))).show(ctx, |ui| {
                menu::panel().inner_margin(24.0).show(ui, |ui| {
                    ui.set_width(w - 48.0);
                    ui.set_max_height(h - 48.0);
                    let title = if self.pause_page == Page::Controls { t!("game.controls_reference") } else { t!("game.failures_2") };
                    ui.label(RichText::new(title).font(menu::page_title()).color(Color32::WHITE));
                    ui.add_space(10.0);
                    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                        if self.pause_page == Page::Controls {
                            if !self.binds.keys.is_empty() {
                                ui.label(RichText::new(t!("game.some_keys_have_been_moved")).font(menu::caption()).color(ACCENT));
                            }
                            menu::controls_list(ui);
                        } else {
                            self.failures_page(ui);
                        }
                        padui::follow_focus(ui);
                    });
                });
            });
        }
    }

    /// The flight panel (Tab): a see-through column on the right, over the
    /// game that keeps running: instruments, places to go and the weather.
    #[allow(clippy::too_many_arguments)]
    fn info_panel(&mut self, ctx: &egui::Context, act: &mut Option<PauseAct>, lon: f64) {
        use egui::Align2;
        use menu::Page;
        if !self.info_page.is_info() {
            self.info_page = Page::Flight;
        }
        // in the middle, under the heading strip, clear of the alerts at the foot.
        let y = if self.hud_on() { flightui::HEADING_TOP + flightui::HEADING_H + 34.0 } else { 24.0 };
        let max_h = (ctx.content_rect().height() - y - 84.0 - 36.0 - 48.0).max(160.0);
        egui::Area::new(egui::Id::unique("info_panel")).anchor(Align2::CENTER_TOP, [0.0, y]).show(ctx, |ui| {
            // an area only offers last frame's height; a longer page needs the room up front.
            ui.set_max_height(max_h + 120.0);
            flightui::panel(ui, flightui::glass().inner_margin(18.0), |ui| {
                ui.set_width(flightui::CARD_W);
                let (to, close, x) = flightui::card_header(ui, self.info_page);
                self.pad_home_focus(&x);
                if let Some(p) = to {
                    self.info_page = p;
                }
                if close {
                    self.info_open = false;
                }
                ui.add_space(10.0);
                egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_width(flightui::CARD_W);
                    ui.spacing_mut().item_spacing.y = 4.0;
                    match self.info_page {
                        Page::Places => self.places_page(ui, act),
                        Page::Radio => self.radio_page(ui),
                        Page::Autopilot => self.autopilot_page(ui),
                        Page::Weather => self.wx.card(ui, &mut self.utc, &mut self.doy, lon),
                        _ => self.flight_page(ui),
                    }
                    padui::follow_focus(ui);
                });
            });
        });
    }

    /// the flight page: the engine, fuel and power, how the aircraft is set up, and what is wrong.
    fn flight_page(&mut self, ui: &mut egui::Ui) {
        use egui::{Color32, RichText};
        use flightui::{big, cells, key, meter, note, tag, wide_tile, AMBER, LIT, SOFT};
        let bad = menu::BAD;
        let mut engine_btn: Option<bool> = None;
        let p = &self.plane;
        let rpm = p.prop_rate * 60.0 / std::f64::consts::TAU;
        let starting = p.starter_on || (p.prop_rate > 5.0 && !p.spec.is_jet() && p.ignition);
        cells(ui, 3, 126.0, |ui, i| match i {
            0 => {
                tag(ui, t!("game.engine"));
                let (state, col) = if p.running { (t!("game.running_2"), Color32::WHITE) } else if starting { (t!("game.starting_2"), AMBER) } else { (t!("game.off_3"), SOFT) };
                big(ui, state, "", col);
                let detail = if let Some((_, lit, n)) = p.engines() {
                    t!("game.of_lit_0", lit, n, p.throttle * 100.0)
                } else if p.spec.is_jet() {
                    format!("N1 {:.0}%  ·  {} {:.0}%", p.n1 * 100.0, t!("game.thrust_2"), p.throttle * 100.0)
                } else {
                    format!("{rpm:.0} rpm  ·  {} {:.0}%", t!("game.throttle_2"), p.throttle * 100.0)
                };
                note(ui, &detail);
                ui.add_space(2.0);
                let on = p.running || p.starter_on;
                if key(ui, if on { t!("game.shut_down") } else { t!("game.start") }, false, ui.available_width(), 28.0).on_hover_text("F4").clicked() {
                    engine_btn = Some(!on);
                }
            }
            1 => {
                tag(ui, t!("game.fuel"));
                let low = p.fuel_frac() < 0.1;
                big(ui, &format!("{:.0}", p.fuel), "kg", if low { AMBER } else { Color32::WHITE });
                ui.add_space(4.0);
                meter(ui, p.fuel_frac() as f32, if low { AMBER } else { LIT });
                ui.add_space(2.0);
                let left = match p.endurance() {
                    Some(e) => t!("game.0_kg_h_h_02", p.fuel_flow * 3600.0, (e / 3600.0) as u32, (e / 60.0) as u32 % 60),
                    None => t!("game.0_full", p.fuel_frac() * 100.0),
                };
                note(ui, &left);
            }
            _ => {
                tag(ui, t!("game.electrics"));
                let el = &p.sys.elec;
                if !el.master {
                    big(ui, t!("game.off_4"), "", SOFT);
                    note(ui, t!("game.ins_turns_the_master_on"));
                } else {
                    big(ui, &format!("{:.1}", el.volts), "V", if p.sys.powered() { Color32::WHITE } else { AMBER });
                    ui.add_space(4.0);
                    meter(ui, el.charge as f32, if el.charge < 0.2 { AMBER } else { LIT });
                    ui.add_space(2.0);
                    note(ui, &t!("game.battery_0_0_a", el.charge * 100.0, el.amps));
                }
            }
        });
        // how it is set up, one small tile each.
        let mut set: Vec<(&str, String, Color32)> = Vec::new();
        let gear = if p.gear >= 1.0 { t!("game.down_3") } else if p.gear <= 0.0 { t!("game.up_2") } else { t!("game.moving_2") };
        set.push((t!("game.gear"), gear.into(), if p.gear > 0.0 && p.gear < 1.0 { AMBER } else { Color32::WHITE }));
        match &p.spec.lever {
            Some(l) => set.push((l.label(), l.notch(p.flap_set).to_string(), Color32::WHITE)),
            None => set.push((t!("game.flaps"), format!("{:.0}°", p.flap_notch_deg()), Color32::WHITE)),
        }
        if p.spec.spoiler_cd > 0.0 {
            let sb = if p.spoilers > 0.6 { t!("game.ground") } else if p.speedbrake > 0.0 { t!("game.out_2") } else { t!("game.in") };
            set.push((t!("game.speedbrake"), sb.into(), Color32::WHITE));
        }
        set.push((t!("game.brake"), if p.parking_brake { t!("game.set").into() } else { t!("game.off_5").into() }, if p.parking_brake { AMBER } else { Color32::WHITE }));
        if !p.spec.is_jet() {
            set.push((t!("game.mixture"), format!("{:.0}%", p.mixture * 100.0), Color32::WHITE));
        }
        if p.spec.chute.is_some() {
            let c = if p.spoilers > 0.0 { t!("game.out_3") } else if p.chute_spent { t!("game.gone_2") } else { t!("game.packed_2") };
            set.push((t!("game.drag_chute_2"), c.into(), Color32::WHITE));
        }
        set.push((t!("game.mass"), format!("{:.0} kg", p.mass()), if p.cg_excess() != 0.0 { bad } else { Color32::WHITE }));
        cells(ui, set.len(), 58.0, |ui, i| {
            let (k, v, col) = &set[i];
            tag(ui, k);
            ui.label(RichText::new(v).font(menu::semibold(17.0)).color(*col));
        });
        // what is wrong, only when something is.
        let mut wrong: Vec<(String, Color32)> = Vec::new();
        if self.crashed {
            wrong.push((t!("game.crashed_r_to_respawn").into(), bad));
        }
        if p.sys.fail.any() {
            for i in (0..systems::Failures::N).filter(|&i| p.sys.fail.get(i)) {
                wrong.push((systems::Failures::label(i).to_string(), bad));
            }
        }
        for l in p.dmg.report() {
            wrong.push((l, AMBER));
        }
        if p.cg_excess() != 0.0 {
            wrong.push((t!("game.out_of_balance").into(), bad));
        }
        if !wrong.is_empty() {
            wide_tile(ui, |ui| {
                tag(ui, t!("game.needs_attention"));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    for (text, col) in &wrong {
                        egui::Frame::new().fill(col.gamma_multiply(0.18)).corner_radius(flightui::R_IN).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                            ui.label(RichText::new(text).font(menu::medium(13.5)).color(*col));
                        });
                    }
                });
            });
        }
        match engine_btn {
            Some(true) => self.plane.start_engine(),
            Some(false) => self.plane.stop_engine(),
            None => {}
        }
    }

    /// the go to page: start again here, find a place, the airports near and far.
    fn places_page(&mut self, ui: &mut egui::Ui, act: &mut Option<PauseAct>) {
        use flightui::{cells, chip, key, note, tag, GAP};
        let w = (ui.available_width() - GAP) * 0.5;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            if key(ui, t!("game.respawn_here"), false, w, 40.0).on_hover_text("R").clicked() {
                *act = Some(PauseAct::Respawn);
            }
            if key(ui, t!("game.search_a_place"), true, w, 40.0).on_hover_text("G").clicked() {
                *act = Some(PauseAct::GoTo);
            }
        });
        ui.add_space(10.0);
        tag(ui, t!("game.nearest_airports"));
        let db = airports::Db::get();
        let (la, lo, _) = geo::pos_to_lla(self.plane.pos);
        let near: Vec<(u32, f64)> = db.near(la.to_degrees(), lo.to_degrees(), 120_000.0).into_iter().filter(|(i, _)| { let a = &db.apts[*i as usize]; a.any_paved() || a.kind > 0 }).take(6).collect();
        if near.is_empty() {
            note(ui, t!("game.no_airfield_within_120_km"));
        }
        let here = geo::enu(self.plane.pos);
        for row in near.chunks(3) {
            cells(ui, 3, 96.0, |ui, k| {
                let Some(&(i, d)) = row.get(k) else { return };
                let a = &db.apts[i as usize];
                let to = geo::lla_to_pos(a.lat.to_radians(), a.lon.to_radians(), 0.0) - self.plane.pos;
                let brg = to.dot(here.0).atan2(to.dot(here.1)).to_degrees().rem_euclid(360.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&a.ident).font(menu::semibold(17.0)).color(egui::Color32::WHITE));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("{:.0} km  {brg:03.0}°", d / 1000.0)).font(menu::caption()).color(flightui::SOFT));
                    });
                });
                note(ui, &a.name);
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let bw = (ui.available_width() - 6.0) * 0.5;
                    if key(ui, t!("game.runway"), false, bw, 26.0).on_hover_text(t!("game.line_up_on_the_runway")).clicked() {
                        *act = Some(PauseAct::Airport(i, false));
                    }
                    if key(ui, t!("game.final"), false, bw, 26.0).on_hover_text(t!("game.start_on_a_final_approach")).clicked() {
                        *act = Some(PauseAct::Airport(i, true));
                    }
                });
            });
        }
        ui.add_space(8.0);
        tag(ui, t!("game.airports_around_the_world"));
        let hint = if padui::active() { "" } else { t!("game.shift_click_for_a_final") };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for (code, name) in menu::AIRPORTS {
                if let Some(i) = db.find(code) {
                    if chip(ui, code, true, false).on_hover_text(format!("{}{hint}", tr_en(name))).clicked() {
                        *act = Some(PauseAct::Airport(i, ui.input(|inp| inp.modifiers.shift)));
                    }
                }
            }
        });
        ui.add_space(10.0);
        tag(ui, t!("game.fly_to"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for (name, la, lo) in menu::QUICK {
                if chip(ui, tr_en(name), false, false).clicked() {
                    *act = Some(PauseAct::FlyTo(*la, *lo, name));
                }
            }
        });
    }

    /// What the airport panel says: the airfield, the runway in use and the
    /// wind, and on the way in a guide down the approach (distance, which side
    /// of the centreline, above or below the 3° glide path); on the ground,
    /// where on the airfield the aircraft is. (text, colour: 0 plain, 1 good, 2 caution, 3 warning)
    fn airport_hud(&self) -> Option<Vec<(String, u8)>> {
        if self.crashed {
            return None;
        }
        let f = self.world.airfield_near(self.plane.pos, 18_000.0)?;
        let g = &f.geo;
        let a = g.apt();
        let mut out = vec![(format!("{}  {}", a.code(), a.name), 0u8)];
        let wind_kt = self.wx.wind * 1.94384;
        let wind = if wind_kt < 1.0 { t!("game.calm").to_string() } else { format!("{:03.0}°/{:.0} kt", self.wx.wind_from, wind_kt) };
        let moving = 0;
        let active = g.active(self.wx.wind_from as f32, (self.wx.wind * 1.94384) as f32).map(|(ri, e)| t!("game.runway_in_use", g.runways[ri].ident[e])).unwrap_or_else(|| t!("game.no_runway_on_the_map").into());
        out.push((t!("game.wind_elevation_ft_aircraft_moving", g.elev * 3.28084, moving, active = active, wind = wind), 0));
        let p = g.local(self.plane.pos);
        let alt = geo::pos_to_lla(self.plane.pos).2 as f32;
        let fw = self.plane.forward();
        let hd = glam::Vec2::new(fw.dot(g.e) as f32, fw.dot(g.n) as f32).normalize_or_zero();
        if self.plane.on_ground || alt - g.h(p) < 3.0 {
            if let Some(ri) = g.on_runway(p, 0.0) {
                let r = &g.runways[ri];
                let e = if hd.dot(r.dir) >= 0.0 { 0 } else { 1 };
                let (s, _) = r.local(p);
                let left = if e == 0 { r.len - s } else { s };
                out.push((t!("game.on_runway_m_of_runway", r.ident[e], left), 1));
            } else if let Some(h) = g.holds.iter().find(|h| (h.p - p).length() < 25.0) {
                let r = &g.runways[h.rwy as usize];
                out.push((t!("game.holding_point_runway", r.name()), 2));
            }
            return Some(out);
        }
        // The runway end ahead that we are lined up with best.
        let mut best: Option<(f32, usize, usize)> = None;
        for (ri, r) in g.runways.iter().enumerate() {
            for e in 0..2 {
                let (thr, dir) = r.end(e);
                let along = (thr - p).dot(dir);
                let x = (p - thr).dot(airports::right_of(dir));
                if along > -200.0 && along < 20_000.0 && hd.dot(dir) > 0.75 && x.abs() < along.max(0.0) * 0.25 + 300.0 && best.map(|b| along < b.0).unwrap_or(true) {
                    best = Some((along, ri, e));
                }
            }
        }
        if let Some((along, ri, e)) = best {
            let r = &g.runways[ri];
            let (thr, dir) = r.end(e);
            let x = (p - thr).dot(airports::right_of(dir));
            let h = alt - g.h(thr);
            let aim = (along + airports::aim_dist(r.len)).max(1.0);
            let gs = h.atan2(aim).to_degrees();
            let dev = gs - 3.0;
            let side = if x.abs() < 0.01 * along.max(300.0) + 5.0 { t!("game.on_the_centreline").to_string() } else { t!("game.m_of_the_centreline", x.abs(), if x > 0.0 { t!("game.right") } else { t!("game.left") }) };
            let glide = if dev.abs() < 0.3 { t!("game.on_glide_path").to_string() } else if dev > 0.0 { t!("game.high", dev) } else { t!("game.low", -dev) };
            let col = if dev < -0.7 || x.abs() > 0.06 * along + 30.0 { 3 } else if dev.abs() > 0.3 { 2 } else { 1 };
            out.push((t!("game.runway_nm_ft_above_it", r.ident[e], along.max(0.0) / 1852.0, side, glide, h * 3.28084), col));
        }
        Some(out)
    }

    fn ui(&mut self, agl: f64) -> (Vec<egui::ClippedPrimitive>, egui::TexturesDelta, f32) {
        let raw = self.egui_input();
        // The HUD, map and airport panels all follow the player: the eyes on
        // foot, the aircraft flying.
        let focus = self.focus_pos();
        let (lat, lon, alt) = geo::pos_to_lla(focus);
        let (e, n, u) = geo::enu(focus);
        let yaw = self.focus_yaw();
        let f = e * yaw.sin() + n * yaw.cos();
        let hdg = yaw.to_degrees().rem_euclid(360.0);
        let flying = self.mode == Mode::Fly;
        // Indicated airspeed: what the wing feels, and what the overspeed warnings are about.
        let speed = if flying { self.plane.ias() } else { self.character.speed() };
        let vs = if flying { self.plane.vel.dot(u) } else { 0.0 };
        // (A rocket's height is its engines' above the ground.)
        let base_up = self.world.ground(lat, lon).map_or(alt, |g| alt - g.h) - if flying { self.plane.wheel_height() } else { 0.0 };
        let local = (self.utc + lon.to_degrees() / 15.0).rem_euclid(24.0);
        let mut go: Option<String> = None;
        let mut close_goto = false;
        let mut act = None;
        let mut bar: Option<flightui::Bar> = None;
        let airport_hud = if flying { self.airport_hud() } else { None };
        let landing_guide = if flying && self.minimap.landing_guidance && !self.crashed {
            self.world.airfield_near(self.plane.pos, 18_000.0).and_then(|field| {
                let g = &field.geo;
                g.active(self.wx.wind_from as f32, (self.wx.wind * 1.94384) as f32)
                    .map(|(runway, end)| approach::Guide::new(g, runway, end))
            })
        } else { None };
        self.src.google.update_attribution(lat.to_degrees(), lon.to_degrees(), agl);
        self.flash.retain(|(_, t)| self.real - t < FLASH_HOLD + FLASH_FADE);
        let out = self.egui_ctx.clone().run_ui(raw, |root| {
            let ctx = &root.ctx().clone();
            self.pad_pass(ctx);
            use egui::{Align2, Color32, FontId, RichText};
            let pad = padui::active();
            let white = Color32::from_rgba_unmultiplied(255, 255, 255, 235);
            // keys to press next, as key caps.
            let keys_line = |ui: &mut egui::Ui, keys: &[(&str, &str)]| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (k, (key, what)) in keys.iter().enumerate() {
                        if k > 0 {
                            ui.add_space(12.0);
                        }
                        menu::key_cap(ui, key);
                        ui.label(RichText::new(*what).font(menu::label()).color(menu::TEXT));
                    }
                });
            };
            if self.pause_open {
                self.pause_menu(ctx, &mut act, lat.to_degrees(), lon.to_degrees(), local);
                padui::focus_ring(ctx, menu::ACCENT);
                return;
            }
            if self.info_open {
                self.info_panel(ctx, &mut act, lon.to_degrees());
            }
            // the flight menu, over everything but the pause menu.
            if self.mode == Mode::Fly {
                self.radial_menu(ctx, &mut bar);
            }
            // the hud.
            if self.hud_on() && flying {
                self.hud(ctx, &flightui::HudIn { hdg, ias: speed, alt, agl, vs, local });
                // rocket figures or weapons, for the aircraft that have them.
                self.systems_card(ctx, vs, base_up);
                // the card takes the top centre while it is open.
                if !self.info_open {
                    self.notices(ctx, airport_hud.as_deref());
                }
            } else if self.show_hud && (self.mode.ground() || self.mode == Mode::Fall) {
                self.ground_hud(ctx);
            }
            self.hotspot_overlay(ctx);
            if let (true, Some((vp, cam))) = (mp::ENABLED && self.show_hud && flying && !self.mp_players.is_empty(), self.live_view) {
                let screen = ctx.content_rect();
                let painter = ctx.layer_painter(egui::LayerId::background());
                let col = Color32::from_rgb(255, 205, 90);
                for p in &self.mp_players {
                    let rel = p.pos - cam;
                    let d = rel.length();
                    if d > 60_000.0 || d < 15.0 {
                        continue;
                    }
                    let c = vp * rel.as_vec3().extend(1.0);
                    if c.w <= 0.0 {
                        continue;
                    }
                    let at = egui::pos2(screen.left() + (c.x / c.w * 0.5 + 0.5) * screen.width(), screen.top() + (0.5 - c.y / c.w * 0.5) * screen.height());
                    if !screen.expand(40.0).contains(at) {
                        continue;
                    }
                    painter.circle_stroke(at, 6.0, egui::Stroke::new(1.5, col));
                    let line2 = format!("{}  {:.0} ft  {:.0} kt  {:.1} km", mp_proto::AIRCRAFT.get(p.aircraft as usize).copied().unwrap_or("?"), geo::pos_to_lla(p.pos).2 * 3.28084, p.vel.length() * 1.94384, d / 1000.0);
                    for (k, (s, size)) in [(p.name.as_str(), 13.0), (line2.as_str(), 11.0)].into_iter().enumerate() {
                        let pos = at + egui::vec2(10.0, -10.0 + 14.0 * k as f32);
                        painter.text(pos + egui::vec2(1.0, 1.0), Align2::LEFT_TOP, s, FontId::proportional(size), Color32::from_black_alpha(160));
                        painter.text(pos, Align2::LEFT_TOP, s, FontId::proportional(size), col);
                    }
                }
            }
            // The map destination: a diamond and tag in the HUD.
            if let (true, Some((vp, cam)), Some(dest)) = (self.hud_on(), self.live_view, self.minimap.destination()) {
                let screen = ctx.content_rect();
                let dest_pos = geo::lla_to_pos(dest.lat, dest.lon, 0.0);
                let rel = dest_pos - cam;
                let d = rel.length();
                let c = vp * rel.as_vec3().extend(1.0);
                if c.w > 0.0 {
                    let at = egui::pos2(screen.left() + (c.x / c.w * 0.5 + 0.5) * screen.width(), screen.top() + (0.5 - c.y / c.w * 0.5) * screen.height());
                    if screen.expand(40.0).contains(at) {
                        let painter = ctx.layer_painter(egui::LayerId::background());
                        let col = minimap::DEST_COLOR;
                        let r = 6.0;
                        let diamond = vec![at + egui::vec2(0.0, -r), at + egui::vec2(r, 0.0), at + egui::vec2(0.0, r), at + egui::vec2(-r, 0.0)];
                        painter.add(egui::Shape::closed_line(diamond, egui::Stroke::new(1.8, col)));
                        painter.circle_filled(at, 2.0, col);
                        let title = dest.name.as_deref().unwrap_or(t!("minimap.destination"));
                        let brg = rel.dot(e).atan2(rel.dot(n)).to_degrees().rem_euclid(360.0);
                        let line2 = format!("{}  ·  {:03.0}°", minimap::distance_label(d, i18n::lang()), brg);
                        let shade = Color32::from_black_alpha(200);
                        for (k, (s, f, col)) in [(title, menu::semibold(11.5), Color32::WHITE), (line2.as_str(), menu::medium(10.0), flightui::SOFT)].into_iter().enumerate() {
                            let pos = at + egui::vec2(10.0, -12.0 + 13.0 * k as f32);
                            painter.text(pos + egui::vec2(1.0, 1.0), Align2::LEFT_TOP, s, f.clone(), shade);
                            painter.text(pos, Align2::LEFT_TOP, s, f, col);
                        }
                    }
                }
            }
            // The seeker's target: a diamond on the aircraft, and its range.
            if let (true, Some((vp, cam))) = (self.hud_on(), self.live_view) {
                if let Some(t) = &self.weapons.target_view {
                    let screen = ctx.content_rect();
                    let c = vp * (t.pos - cam).as_vec3().extend(1.0);
                    if c.w > 0.0 {
                        let at = egui::pos2(screen.left() + (c.x / c.w * 0.5 + 0.5) * screen.width(), screen.top() + (0.5 - c.y / c.w * 0.5) * screen.height());
                        if screen.expand(100.0).contains(at) {
                            let painter = ctx.layer_painter(egui::LayerId::background());
                            let locked = self.weapons.lock >= 1.0;
                            let col = if locked { Color32::from_rgb(120, 230, 140) } else { Color32::from_rgb(255, 180, 50) };
                            let st = egui::Stroke::new(1.6, col);
                            let r = if locked { 16.0 } else { 12.0 };
                            painter.circle_stroke(at, r + 5.0, egui::Stroke::new(1.0, col));
                            for (a, b) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                                painter.line_segment([at + egui::vec2(a * r, b * r), at + egui::vec2(a * (r + 8.0), b * (r + 8.0))], st);
                            }
                            let line = format!("{}  {}  {:.1} km  {:+.0} m/s", if locked { "LOCK" } else { "TRACK" }, t.label, t.range / 1000.0, t.closure);
                            let pos = at + egui::vec2(0.0, r + 22.0);
                            painter.text(pos + egui::vec2(1.0, 1.0), Align2::CENTER_TOP, &line, FontId::monospace(12.0), Color32::from_black_alpha(180));
                            painter.text(pos, Align2::CENTER_TOP, &line, FontId::monospace(12.0), col);
                        }
                    }
                }
            }
            if self.hud_on() && flying && !self.pause_open && !self.plane.on_ground {
                if let (Some(guide), Some((vp, camera))) = (&landing_guide, self.live_view) {
                    guide.draw_world(ctx, vp, camera, self.plane.pos);
                }
            }
            // The loading screen, over everything else.
            self.loading_overlay(ctx);
            // After it, the aircraft still waiting for its shaders.
            if self.loading.is_none() {
                self.aircraft_prep_overlay(ctx);
            }
            // Google's imagery has to carry its credit, HUD or not.
            if self.hud_on() || self.google_shown() {
                self.credits(ctx);
            }
            // Damage: warnings while the airframe is being overstressed, what has
            // already broken, and a flash for each new loss.
            let p = &self.plane;
            let mut warn: Vec<(&str, Color32)> = Vec::new();
            let red = menu::BAD;
            let amber = Color32::from_rgb(255, 196, 80);
            if !self.crashed && self.show_hud && flying {
                if p.stalled {
                    warn.push(("STALL", red));
                }
                if p.gear < 1.0 && agl < 150.0 && p.throttle < 0.35 && !p.on_ground {
                    warn.push((if pad { "GEAR UP  (L3)" } else { "GEAR UP  (L)" }, red));
                }
                let w = &self.warn;
                if w.pull_up {
                    warn.push(("PULL UP", red));
                } else if w.dive > 0.0 {
                    warn.push(("NOSE DIVE", red));
                } else if w.too_low {
                    warn.push(("TOO LOW  TERRAIN", amber));
                } else if w.sink {
                    warn.push(("SINK RATE", amber));
                }
                let over = p.overspeed();
                if over > 13.0 {
                    warn.push(("OVERSPEED  AIRFRAME BREAKING UP", red));
                } else if over > 0.0 {
                    warn.push(("OVERSPEED", amber));
                }
                if p.flaps > 0.25 && speed > p.vfe() {
                    warn.push((if p.spec.lever.is_some() { "NOSE OVERSPEED" } else { "FLAPS OVERSPEED" }, if p.dmg.flap_stress > 0.5 { red } else { amber }));
                }
                if p.g_load.abs() > 5.0 {
                    warn.push(("OVER G", if p.dmg.fatigue > 1.2 { red } else { amber }));
                }
                if p.fuel <= 0.0 {
                    warn.push(("NO FUEL", red));
                } else if p.fuel_frac() < 0.1 {
                    warn.push(("LOW FUEL", amber));
                }
                if !p.running && !p.on_ground {
                    warn.push(("ENGINE OFF", red));
                }
                let el = &p.sys.elec;
                if el.master && (el.volts < 24.0 || (p.sys.fail.alternator && p.running)) {
                    warn.push(("LOW VOLTS", amber));
                }
                if p.sys.fail.vacuum && !p.spec.is_jet() {
                    warn.push(("VACUUM", amber));
                }
                if p.cg_excess() != 0.0 {
                    warn.push(("CG LIMIT", amber));
                }
            }
            let report = if self.crashed { Vec::new() } else { p.dmg.report() };
            // warnings, damage and the approach line.
            if self.show_hud && flying {
                let guide = if self.hud_on() { airport_hud.as_ref().and_then(|l| l.get(2)) } else { None };
                self.alerts(ctx, &warn, &report, guide);
            }
            if !self.flash.is_empty() && !self.crashed {
                // Each new loss: a small red plate down the left edge (under the systems card,
                // if any), newest on top, fading quickly. A crash sheds many pieces at once, so
                // the stack stops at half the screen height rather than covering the view.
                let top = if self.hud_on() { self.minimap.top } else { 0.0 } + 14.0;
                let floor = ctx.content_rect().height() * 0.5;
                egui::Area::new(egui::Id::unique("flash")).anchor(Align2::LEFT_TOP, [14.0, top]).interactable(false).show(ctx, |ui| {
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        for (s, t0) in self.flash.iter().rev() {
                            // (a plate is about 24 px tall: start one only if it ends above the floor)
                            if ui.cursor().top() + 24.0 > floor {
                                break;
                            }
                            let a = (1.0 - ((self.real - t0 - FLASH_HOLD) / FLASH_FADE).max(0.0)).clamp(0.0, 1.0) as f32;
                            ui.scope(|ui| {
                                ui.multiply_opacity(a);
                                egui::Frame::new().fill(menu::BAD.gamma_multiply(0.2)).stroke(egui::Stroke::new(1.0, menu::BAD)).corner_radius(menu::R_WIDGET).inner_margin(egui::Margin::symmetric(9, 3)).show(ui, |ui| {
                                    ui.label(RichText::new(i18n::caps(s)).font(menu::bold(14.0)).color(menu::BAD).extra_letter_spacing(0.6));
                                });
                            });
                        }
                    });
                });
            }
            // Come to rest in pieces without burning: say so, and how to go on.
            if !self.crashed && self.plane.wrecked() && self.plane.vel.length() < 2.0 && (self.plane.on_hull || self.plane.on_ground) {
                self.wreck_t += self.real - self.wreck_seen;
            } else {
                self.wreck_t = 0.0;
            }
            self.wreck_seen = self.real;
            if !self.crashed && self.wreck_t > 2.0 && self.mode == Mode::Fly {
                egui::Area::new(egui::Id::unique("wreck")).anchor(Align2::CENTER_CENTER, [0.0, 80.0]).show(ctx, |ui| {
                    flightui::panel(ui, flightui::glass().inner_margin(egui::Margin::symmetric(24, 16)), |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(t!("game.aircraft_wrecked")).font(menu::bold(34.0)).color(Color32::from_rgb(255, 160, 80)).extra_letter_spacing(1.5));
                            ui.add_space(6.0);
                            if pad {
                                let panel = padmap::spec_of("flight_panel");
                                let mut items = vec![(panel.as_str(), tr_en("go somewhere else")), ("Menu", tr_en("menu: respawn, globe"))];
                                items.retain(|i| !i.0.is_empty());
                                padui::prompts(ui, &items, 24.0, 16.0, white);
                            } else {
                                keys_line(ui, &[("R", t!("game.respawn")), ("G", t!("game.go_somewhere_else")), ("Esc", t!("game.menu_2"))]);
                            }
                        });
                    });
                });
            }
            if self.crashed && self.real - self.crash_real > 3.5 {
                egui::Area::new(egui::Id::unique("crash")).anchor(Align2::CENTER_BOTTOM, [0.0, -70.0]).show(ctx, |ui| {
                    flightui::panel(ui, flightui::glass().inner_margin(egui::Margin::symmetric(20, 12)), |ui| {
                        if pad {
                            let panel = padmap::spec_of("flight_panel");
                            let mut items = vec![("A", tr_en("respawn")), (panel.as_str(), tr_en("go somewhere else")), ("Menu", tr_en("menu"))];
                            items.retain(|i| !i.0.is_empty());
                            padui::prompts(ui, &items, 24.0, 16.0, white);
                        } else {
                            keys_line(ui, &[("R", t!("game.respawn")), ("G", t!("game.go_somewhere_else")), ("Esc", t!("game.menu_2"))]);
                        }
                    });
                });
            }
            self.minimap.trail.push(lat.to_degrees(), lon.to_degrees());
            self.minimap.tuned = minimap_tuned(&self.radios);
            self.minimap.blips = if self.mode.ground() || self.mode == Mode::Fall { self.law_blips() } else { minimap::Blips::default() };
            let map_on = if self.mode.ground() {
                ground_minimap_shown(self.mode, self.hud_on())
            } else {
                self.hud_on() && self.minimap.visible
            };
            if !self.pause_open && !self.show_help && !self.goto_open && (self.minimap.full || map_on) {
                {
                    let horizontal = f.dot(e).hypot(f.dot(n));
                    self.minimap.show(ctx, &self.src, lat, lon, (horizontal > 1e-5).then_some(hdg.to_radians()), self.info_open, landing_guide.as_ref(), &self.world, flying);
                }
            }
            if self.show_help {
                egui::Area::new(egui::Id::unique("help")).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                    menu::panel().show(ui, |ui| {
                        ui.set_width((ctx.content_rect().width() - 80.0).clamp(320.0, 820.0));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(t!("game.controls")).font(menu::page_title()).color(Color32::WHITE));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(t!("game.f1_esc_close")).font(menu::caption()).color(menu::DIM));
                            });
                        });
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 160.0).max(200.0)).auto_shrink([false, true]).show(ui, |ui| {
                            menu::controls_list(ui);
                        });
                    });
                });
            }
            if self.goto_open {
                egui::Window::new(t!("game.go_to")).id(egui::Id::unique("goto_window")).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, -80.0]).show(ctx, |ui| {
                    ui.label(t!("game.city_landmark_street_address_or"));
                    let resp = ui.add(egui::TextEdit::singleline(&mut self.goto_text).desired_width(360.0));
                    resp.request_focus();
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.goto_text.trim().is_empty() {
                        go = Some(self.goto_text.trim().to_string());
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close_goto = true;
                    }
                });
            }
            padui::focus_ring(ctx, menu::ACCENT);
        });
        self.egui_state.handle_platform_output(&self.window, out.platform_output);
        if self.mouse_captured { self.window.set_cursor_visible(false); }
        // A button or slider left focused on the flight panel would keep the
        // keys from the aircraft, which goes on flying while the panel is open.
        // (Except where the gamepad works the panel.)
        if !self.pause_open && !(self.info_open && padui::active()) && !self.egui_ctx.text_edit_focused() {
            self.egui_ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        if let Some(i) = go.as_deref().and_then(|q| airports::Db::get().find(q)) {
            self.goto_open = false;
            go = None;
            self.start_airport(i, None, false, true);
        }
        if let Some(q) = go {
            self.goto_open = false;
            self.status = t!("game.searching_for", q);
            self.status_until = self.real + 30.0;
            let (tx, rx) = std::sync::mpsc::channel();
            let src = self.src.clone();
            let flat = self.world.flat;
            std::thread::spawn(move || {
                let _ = tx.send(geocode(&src.fetch, &q).map(|(la, lo, name)| (la, lo, if flat.is_some() { flat.unwrap_or(0.0) } else { ground_elev(&src, la, lo) }, name)));
            });
            self.goto_rx = Some(rx);
        }
        if close_goto {
            self.goto_open = false;
        }
        if let Some(b) = bar {
            self.toolbar_act(b);
        }
        match act {
            Some(PauseAct::Resume) => self.set_pause_menu(false),
            Some(PauseAct::Respawn) => {
                self.set_pause_menu(false);
                self.info_open = false;
                if self.mode.ground() || self.mode == Mode::Fall {
                    let at = self.character.last_safe;
                    self.character.respawn_near(&self.world, at);
                    if self.mode == Mode::Fall {
                        self.finish_fall();
                    }
                } else {
                    self.respawn_here();
                }
            }
            Some(PauseAct::GoTo) => {
                self.set_pause_menu(false);
                self.goto_open = true;
                self.goto_text.clear();
            }
            Some(PauseAct::FlyTo(lat, lon, name)) => {
                self.set_pause_menu(false);
                self.info_open = false;
                self.fly_to(lat, lon, name);
            }
            Some(PauseAct::Airport(i, appr)) => {
                self.set_pause_menu(false);
                self.info_open = false;
                self.start_airport(i, None, appr, true);
            }
            Some(PauseAct::Globe) => self.to_globe(),
            Some(PauseAct::Quit) => self.quit = true,
            None => {}
        }
        let jobs = self.egui_ctx.tessellate(out.shapes, out.pixels_per_point);
        (jobs, out.textures_delta, out.pixels_per_point)
    }
}

struct App {
    args: Args,
    game: Option<Game>,
    frame_pacer: frame_pacer::FramePacer,
}

impl App {
    /// One frame, when the pacer says one is due; quits when the game asks to.
    fn draw_frame(&mut self) {
        let Some(g) = self.game.as_mut() else { return };
        // The OS can also request redraws before our frame deadline.
        let now = Instant::now();
        if self.frame_pacer.control_flow(now, g.gfx.fps_cap) != ControlFlow::Poll {
            return;
        }
        self.frame_pacer.frame_started(now);
        g.frame();
        if g.frame == 1 {
            progress::step("ready");
        }
        if g.quit {
            g.save_now();
            g.keep_settings(true);
            if !std::env::args().any(|a| a == "--headless" || a == "--shot" || a == "--record" || a == "--bench") { g.src.google.save(); }
            // Worker threads may be mid-download, so the process just
            // exits; but the GPU device is torn down first: exiting
            // under the driver's shader compiler threads can crash it.
            self.game = None;
            std::process::exit(0);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.game.is_some() {
            return;
        }
        progress::step("window");
        let title = if self.args.bench.is_some() { "GTW: graphics test" } else { "GTW" };
        // A headless run (tests, scripted checks) never shows its window or
        // takes the keyboard focus from whatever the user is doing.
        let attrs = Window::default_attributes()
            .with_title(title)
            .with_inner_size(winit::dpi::PhysicalSize::new(self.args.size.0, self.args.size.1))
            .with_visible(!self.args.headless)
            .with_active(!self.args.headless);
        let window = Arc::new(el.create_window(attrs).expect("window"));
        match Game::new(window, &self.args) {
            Ok(g) => self.game = Some(g),
            Err(e) => {
                eprintln!("failed to start: {e:#}");
                el.exit();
            }
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _device_id: winit::event::DeviceId, event: DeviceEvent) {
        let Some(g) = self.game.as_mut() else { return };
        if !g.mouse_captured {
            return;
        }
        if let DeviceEvent::MouseMotion { delta } = event {
            let (sx, sy) = g.look_signs();
            // (on foot, aiming slows the view a little, as the zoom does in the cockpit)
            let k = g.look_sens * if g.mode == Mode::Fly { g.head.zoom } else if g.arms.aiming { 0.7 } else { 1.0 };
            // On foot the view's pitch follows the mouse the way a shooter's
            // does: pushed away looks up (the look-invert settings still apply).
            let sy = if g.mode == Mode::Walk { -sy } else { sy };
            g.cam_yaw += delta.0 * 0.005 * k * sx;
            g.cam_pitch = (g.cam_pitch + delta.1 * 0.004 * k * sy).clamp(-1.2, 1.4);
            g.pad_aim = false;
            if delta.0.abs() + delta.1.abs() > 0.5 {
                g.look_idle = 0.0;
            }
        }
    }

    fn window_event(&mut self, _el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(g) = self.game.as_mut() else { return };
        let consumed = g.egui_state.on_window_event(&g.window, &event).consumed;
        // Hints follow the last device touched: a key or a click brings the
        // keyboard hints back, a pad button or stick brings its own (in
        // `gamepad`).
        let typed = matches!(&event, WindowEvent::KeyboardInput { event: k, .. } if k.state == ElementState::Pressed);
        if typed || matches!(event, WindowEvent::MouseInput { state: ElementState::Pressed, .. } | WindowEvent::MouseWheel { .. }) {
            padui::use_keyboard();
        }
        // A look drag ends on any release, even one the UI took (the flight menu
        // or a panel under the pointer), and when the window loses focus;
        // otherwise the view keeps turning with the mouse after the button is up.
        if matches!(event, WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left | MouseButton::Right, .. } | WindowEvent::Focused(false)) {
            g.drag = false;
        }
        if matches!(event, WindowEvent::Focused(false)) {
            g.arms.mouse_fire = false;
            g.arms.mouse_aim = false;
        }
        match event {
            WindowEvent::CloseRequested => {
                g.save_now();
                g.keep_settings(true);
                if !std::env::args().any(|a| a == "--headless" || a == "--shot" || a == "--record" || a == "--bench") { g.src.google.save(); }
                // Dropped here, while the event loop (and with it the Wayland
                // connection) is still alive: egui's clipboard thread tears
                // down its Wayland objects on drop, and if the game outlived
                // `run_app` that would be on an already freed display.
                self.game = None;
                std::process::exit(0);
            }
            WindowEvent::Resized(s) => g.r.resize(s.width, s.height),
            WindowEvent::RedrawRequested => self.draw_frame(),
            WindowEvent::Focused(false) => {
                g.release_mouse_capture();
                g.cancel_cockpit_input();
                g.keys.clear();
                (g.pad_y, g.pad_y_combo) = (false, false);
                if g.mode == Mode::Fly && !g.crashed && !g.r.headless && g.record.is_none() && g.shots.is_empty() && g.bench.is_none() {
                    g.set_pause_menu(true);
                }
            }
            WindowEvent::KeyboardInput { event: k, .. } => {
                if let PhysicalKey::Code(raw) = k.physical_key {
                    // Waiting for a key (or Esc) to bind, or Esc calling off a joystick capture.
                    let pressed = k.state == ElementState::Pressed;
                    // Binding in the settings screen edits the tab's context;
                    // in play, keys are read in the player's own context.
                    let ctx = if g.pause_open { g.bind_ctx } else { g.active_context() };
                    let capturing = match g.binds.capture.clone() {
                        Some(bind::Capture::Key(id)) if pressed => {
                            if raw == KeyCode::Escape {
                                g.binds.capture = None;
                            } else if bind::bindable(raw) {
                                g.binds.capture = None;
                                g.binds.set_key(ctx, id, raw);
                            }
                            g.keys.clear();
                            true
                        }
                        Some(_) if pressed && raw == KeyCode::Escape => {
                            g.binds.capture = None;
                            true
                        }
                        _ => false,
                    };
                    let mapped = if capturing { None } else { g.binds.map_key(ctx, raw) };
                    if let Some(code) = mapped {
                    if k.state == ElementState::Pressed {
                        // egui always claims Tab (and, while one of its buttons has
                        // focus, every key), so the menu keys are let through here.
                        let typing = g.goto_open || g.egui_ctx.text_edit_focused();
                        let menu_key = code == KeyCode::Tab || code == KeyCode::Escape;
                        // A key while the gamepad has a button of the flight panel picked
                        // out: the keyboard flies again (egui would keep the keys).
                        let mut consumed = consumed;
                        if consumed && g.mode == Mode::Fly && !g.pause_open && !typing {
                            g.egui_ctx.memory_mut(|m| {
                                if let Some(id) = m.focused() {
                                    m.surrender_focus(id);
                                }
                            });
                            consumed = false;
                        }
                        if menu_key && !typing {
                            if !k.repeat {
                                g.key(code);
                            }
                        } else if !(consumed || g.goto_open) {
                            if !k.repeat {
                                g.key(code);
                            }
                            g.keys.insert(code);
                        }
                    } else {
                        g.keys.remove(&code);
                        // tab held, pointed and let go picks from the flight menu.
                        if code == KeyCode::Tab {
                            if let Some(b) = g.flight_menu_release() {
                                g.toolbar_act(b);
                            }
                        }
                    }
                    }
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } if g.mode == Mode::Menu => {
                if g.menu.screen != menu::Screen::Fly {
                    g.menu.press = None;
                    return;
                }
                let size = g.window.inner_size();
                let (w, h) = (size.width.max(1) as f64, size.height.max(1) as f64);
                if state == ElementState::Pressed {
                    if !consumed {
                        g.menu.press = g.last_cursor;
                        g.menu.dragged = 0.0;
                    }
                } else if let Some((x, y)) = g.menu.press.take() {
                    // A click (not a drag) chooses the spot; a second click on it starts.
                    if g.menu.dragged < 6.0 {
                        if let Some(i) = g.menu.marker_at(x, y) {
                            let double = g.real - g.last_click < 0.45;
                            g.last_click = g.real;
                            if double && g.menu.airport == Some(i) {
                                g.begin();
                            } else {
                                g.choose_airport(i);
                            }
                        } else if let Some((lat, lon)) = g.menu.pick_at(x, y, w, h, 60f64.to_radians()) {
                            let double = g.real - g.last_click < 0.45;
                            g.last_click = g.real;
                            if double && g.menu.pick.is_some() {
                                g.begin();
                            } else {
                                g.pick(lat, lon);
                            }
                        }
                    }
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Middle, .. }
                if g.lean_drag.is_some() || (!consumed && g.mode == Mode::Fly && g.cam_mode == 1 && !g.pause_open && !g.crashed) => {
                if state == ElementState::Pressed {
                    g.lean_drag = g.last_cursor;
                } else if let (Some((sx, sy)), Some((x, y))) = (g.lean_drag.take(), g.last_cursor) {
                    if (sx - x).hypot(sy - y) < 3.0 { g.head.center_seat(); }
                }
            }
            // On foot with a weapon in hand, the left button fires and the
            // right one aims: the same actions as the fire and aim keys.
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } if (!consumed && g.shooter_mode()) || (state == ElementState::Released && g.arms.mouse_fire) => {
                g.arms.mouse_fire = state == ElementState::Pressed && g.shooter_mode();
            }
            WindowEvent::MouseInput { state, button: MouseButton::Right, .. } if (!consumed && g.shooter_mode()) || (state == ElementState::Released && g.arms.mouse_aim) => {
                g.arms.mouse_aim = state == ElementState::Pressed && g.shooter_mode();
            }
            // In the cockpit, a click on a control works it (see `hot_click`).
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } if if state == ElementState::Pressed { !consumed && g.hotspot_under_mouse().is_some() } else { g.hot_press.is_some() } => {
                g.hot_click(state == ElementState::Pressed);
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left | MouseButton::Right, .. } if !consumed => {
                g.drag = state == ElementState::Pressed;
                g.last_cursor = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                if g.mouse_captured {
                    let size = g.window.inner_size();
                    let centre = (size.width as f64 * 0.5, size.height as f64 * 0.5);
                    g.cursor = Some(centre);
                    g.last_cursor = Some(centre);
                    let _ = g.window.set_cursor_position(PhysicalPosition::new(centre.0, centre.1));
                } else if g.mode == Mode::Menu {
                    if let (Some(_), Some((x, y))) = (g.menu.press, g.last_cursor) {
                        let h = g.window.inner_size().height.max(1) as f64;
                        g.menu.drag(position.x - x, position.y - y, h, 60f64.to_radians());
                    }
                } else if g.lean_drag.is_some() && !g.pause_open {
                    if let Some((x, y)) = g.last_cursor {
                        let scale = 0.85 / g.window.inner_size().height.max(1) as f64;
                        g.head.lean_by((position.x - x) * scale, (y - position.y) * scale);
                    }
                } else if g.drag && !g.pause_open && g.cam_mode != settings::TAIL_VIEW {
                    if let Some((x, y)) = g.last_cursor {
                        // Zoomed in, the view turns slower under the mouse.
                        let (sx, sy) = g.look_signs();
                        let k = g.look_sens * if g.cam_mode == 1 { g.head.zoom } else { 1.0 };
                        g.cam_yaw += (position.x - x) * 0.005 * k * sx;
                        g.cam_pitch = (g.cam_pitch + (position.y - y) * 0.004 * k * sy).clamp(-1.2, 1.4);
                    }
                }
                // The mouse moved (not just a twitch): it points at the controls again, not the pad.
                if g.cursor.is_none_or(|(x, y)| (position.x - x).abs() + (position.y - y).abs() > 3.0) {
                    g.pad_aim = false;
                }
                g.last_cursor = Some((position.x, position.y));
                // (--cursor pins it, for scripted screenshots.)
                if g.script_cursor.is_none() {
                    g.cursor = Some((position.x, position.y));
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !consumed => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                if g.mode == Mode::Menu {
                    if g.menu.screen == menu::Screen::Fly {
                        g.menu.zoom(d);
                    }
                } else if g.mode == Mode::Fly && g.cam_mode == 1 && !g.crashed && g.hot_wheel(d) {
                    // (A cockpit control under the mouse took it.)
                } else if g.mode == Mode::Fly && g.cam_mode == 1 && !g.crashed {
                    g.head.zoom_by(d);
                } else if g.mode == Mode::Walk && d.abs() > 0.3 {
                    // The wheel on foot: the next or previous weapon (as the key does).
                    g.cycle_weapon(d < 0.0);
                } else {
                    g.cam_dist = (g.cam_dist * (1.0 - d * 0.1)).clamp(6.0, 400.0);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let headless = self.args.headless;
        if let Some(g) = &mut self.game {
            // Answer tool calls even when redraws are delayed; screenshots wait for a frame.
            g.pump_mcp();
            let flow = self.frame_pacer.control_flow(Instant::now(), g.gfx.fps_cap);
            if flow == ControlFlow::Poll && !headless {
                g.window.request_redraw();
            }
            event_loop.set_control_flow(flow);
        }
        // A headless run's window is never shown, and Windows sends no paint
        // messages to a hidden window: its frames are drawn from the loop.
        if headless {
            self.draw_frame();
        }
    }
}

/// The UI library ships no fonts of its own here, so borrow the system's.
fn load_fonts(ctx: &egui::Context) {
    // Each candidate is "path" or "path#face", the face picking one font out of a
    // .ttc collection. fontconfig's index carries the named instance of a variable
    // font in its upper 16 bits; only the low 16 are the face.
    let find = |kind: &str, fallbacks: &[&str]| -> Option<(Vec<u8>, u32)> {
        let fc = std::process::Command::new("fc-match").args(["-f", "%{file}#%{index}", kind]).output().ok().and_then(|o| String::from_utf8(o.stdout).ok());
        fc.iter().map(|s| s.trim().to_string()).chain(fallbacks.iter().map(|s| s.to_string())).find_map(|c| {
            let (path, face) = match c.rsplit_once('#') {
                Some((p, i)) => (p.to_string(), i.parse::<u32>().ok()? & 0xFFFF),
                None => (c.clone(), 0),
            };
            let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            if !matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc") {
                return None;
            }
            std::fs::read(&path).ok().map(|d| (d, face))
        })
    };
    let mut fonts = egui::FontDefinitions::empty();
    // fontconfig's answer where there is one (Linux), then each system's own fonts.
    let mono: &[&str] = &[
        "/usr/share/fonts/google-noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
        "/System/Library/Fonts/SFNSMono.ttf",
        "/System/Library/Fonts/Monaco.ttf",
        "/System/Library/Fonts/Supplemental/Andale Mono.ttf",
        "/System/Library/Fonts/Supplemental/Courier New.ttf",
        "C:/Windows/Fonts/consola.ttf",
        "C:/Windows/Fonts/cour.ttf",
    ];
    let sans: &[&str] = &[
        "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Geneva.ttf",
        "/Library/Fonts/Arial Unicode.ttf",
        "C:/Windows/Fonts/segoeui.ttf",
        "C:/Windows/Fonts/arial.ttf",
    ];
    // A Korean (Hangul) face, for the Korean interface. The bundled Barlow and
    // the Latin system fonts carry no Hangul, so without this Korean text would
    // render as empty boxes. Noto Sans CJK collections hold JP, KR, SC, TC, HK
    // in that order, so "#1" picks the Korean face.
    let korean: &[&str] = &[
        "/usr/share/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.ttc#1",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc#1",
        "/usr/share/fonts/opentype/noto-cjk/NotoSansCJK-Regular.ttc#1",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc#1",
        "/usr/share/fonts/google-noto/NotoSansKR-Regular.otf",
        "/usr/share/fonts/opentype/noto/NotoSansKR-Regular.otf",
        "/usr/share/fonts/truetype/noto/NotoSansKR-Regular.ttf",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        "/Library/Fonts/AppleGothic.ttf",
        "C:/Windows/Fonts/malgun.ttf",
    ];
    // our bundled faces first, then the system's for missing glyphs.
    let own: [(&str, &'static [u8]); 5] = [("barlow", menu::FONT_REGULAR), ("barlow-medium", menu::FONT_MEDIUM), ("barlow-semibold", menu::FONT_SEMIBOLD), ("barlow-condensed", menu::FONT_DISPLAY), ("plex-mono", menu::FONT_MONO)];
    for (name, data) in own {
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(data)));
    }
    let families = [
        (egui::FontFamily::Proportional, "barlow"),
        (egui::FontFamily::Monospace, "plex-mono"),
        (egui::FontFamily::Name(menu::MEDIUM.into()), "barlow-medium"),
        (egui::FontFamily::Name(menu::SEMIBOLD.into()), "barlow-semibold"),
        (egui::FontFamily::Name(menu::BOLD.into()), "barlow-condensed"),
    ];
    for (family, name) in &families {
        fonts.families.entry(family.clone()).or_default().push((*name).into());
    }
    for (name, kind, fb) in [("mono", "monospace", mono), ("sans", "sans", sans), ("korean", "sans:lang=ko", korean)] {
        if let Some((data, face)) = find(kind, fb) {
            let mut fd = egui::FontData::from_blob(Arc::new(data), face);
            // A variable font starts at its default instance, which for Noto Sans
            // CJK VF is Thin (wght 100); ask for Regular instead.
            if fd.variation_axes().iter().any(|a| a.tag.to_be_bytes() == *b"wght") {
                fd.tweak.coords.push(b"wght", 400.0);
            }
            fonts.font_data.insert(name.into(), Arc::new(fd));
        }
    }
    for (family, _) in families {
        // Korean is the last fallback everywhere so Latin keeps the bundled face
        // and only the Hangul glyphs come from the Korean font.
        let fallback = if family == egui::FontFamily::Monospace { ["mono", "sans", "korean"] } else { ["sans", "mono", "korean"] };
        for f in fallback {
            if fonts.font_data.contains_key(f) {
                fonts.families.entry(family.clone()).or_default().push(f.into());
            }
        }
    }
    ctx.set_fonts(fonts);
}

/// Right-handed view matrix looking along `dir`.
fn look_to(eye: Vec3, dir: Vec3, up: Vec3) -> Mat4 {
    let f = dir.normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols(s.x_axis4(u, f, 0), s.x_axis4(u, f, 1), s.x_axis4(u, f, 2), glam::Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0))
}
trait Axis4 {
    fn x_axis4(self, u: Vec3, f: Vec3, i: usize) -> glam::Vec4;
}
impl Axis4 for Vec3 {
    fn x_axis4(self, u: Vec3, f: Vec3, i: usize) -> glam::Vec4 {
        glam::Vec4::new(self[i], u[i], -f[i], 0.0)
    }
}
/// Infinite far plane, reversed depth (1 at the near plane, 0 at infinity).
fn perspective_rev(fov_y: f32, aspect: f32, near: f32) -> Mat4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    Mat4::from_cols_array(&[f / aspect, 0.0, 0.0, 0.0, 0.0, f, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, near, 0.0])
}
fn ortho(l: f32, r: f32, b: f32, t: f32, n: f32, f: f32) -> Mat4 {
    Mat4::from_cols_array(&[2.0 / (r - l), 0.0, 0.0, 0.0, 0.0, 2.0 / (t - b), 0.0, 0.0, 0.0, 0.0, -1.0 / (f - n), 0.0, -(r + l) / (r - l), -(t + b) / (t - b), -n / (f - n), 1.0])
}

/// `--jsbsim-compare FILE [--aircraft NAME]`: prints how a JSBSim aircraft's
/// aerodynamics compare with ours (the Cessna unless NAME picks another).
fn jsbsim_compare(file: Option<&String>, which: Option<&String>) -> i32 {
    let Some(file) = file else {
        eprintln!("--jsbsim-compare takes a JSBSim aircraft file (…/c172p/c172p.xml)");
        return 2;
    };
    let j = match jsbsim::Aircraft::load(std::path::Path::new(file)) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("{file}: {e}");
            return 1;
        }
    };
    let want = which.map(|w| w.to_lowercase()).unwrap_or_else(|| "172".into());
    let Some(spec) = aircraft::BUILTIN.iter().copied().find(|s| s.name.to_lowercase().contains(&want)) else {
        eprintln!("no aircraft of ours matches {want:?}: {}", aircraft::BUILTIN.iter().map(|s| s.name).collect::<Vec<_>>().join(", "));
        return 2;
    };
    println!("{}", jsbsim::compare(&j, spec, our_roll_rate(spec)));
    0
}

/// Ours flown: the highest roll rate full aileron reaches from 90 kt, level,
/// in the first four seconds (rad/s). No world is loaded (offline, empty).
fn our_roll_rate(spec: &'static aircraft::Spec) -> Option<f64> {
    let dir = std::env::temp_dir().join("gtw-jsbsim-compare");
    let src = Arc::new(sources::Sources::new(fetch::Fetcher::new(dir, true), String::new()));
    let w = world::World::new(sources::Loader::new(src, 0), 14);
    let mut p = Plane::spawn(spec, 45f64.to_radians(), 5f64.to_radians(), 1500.0, 0.0, 90.0 / 1.943_84);
    p.throttle = 0.7;
    let c = Controls { roll: 1.0, ..Default::default() };
    let dt = 1.0 / 180.0;
    let mut best: f64 = 0.0;
    for _ in 0..(4.0 / dt) as usize {
        if p.step(dt, &c, &w).is_some() {
            break;
        }
        best = best.max(p.omega.z.abs());
    }
    Some(best)
}

/// `--fly-check KEY`: flies an aircraft in an empty world and prints how it
/// does: a take-off run at full power, level flight at full power (its top
/// speed) and a power-off slow-down to the stall. For checking a fit (hangar.rs).
fn fly_check(key: Option<&String>) -> i32 {
    hangar::load_installed();
    let Some(spec) = key.and_then(|k| aircraft::by_key(k)) else {
        eprintln!("--fly-check KEY: one of {}", aircraft::list().iter().map(|s| s.keys[0]).collect::<Vec<_>>().join(", "));
        return 1;
    };
    let dir = std::env::temp_dir().join("gtw-jsbsim-compare");
    let src = Arc::new(sources::Sources::new(fetch::Fetcher::new(dir, true), String::new()));
    let mut w = world::World::new(sources::Loader::new(src, 0), 14);
    w.flat = Some(0.0);
    let dt = 1.0 / 120.0;
    let kt = |v: f64| v * 1.943_84;
    println!("{}: mass {:.0} kg, cruise {:.0} kt, approach {:.0} kt, vne {:.0} kt", spec.name, spec.mass, kt(spec.cruise), kt(spec.approach.0), kt(spec.vne));
    let (lat, lon) = (37.6f64, -122.37f64);
    // wings held level; pitch to an attitude (degrees), gently
    let level = |p: &Plane| (p.right().dot(p.pos.normalize()) * 3.0 + p.omega.z * 0.5).clamp(-1.0, 1.0);
    let attitude = |p: &Plane, want: f64| ((want - p.forward().dot(p.pos.normalize()).asin().to_degrees()) * 0.1 - p.omega.x * 0.3).clamp(-1.0, 1.0);
    // Take-off: first flap notch, full power, rotate to 10° at 1.1 times the clean stall.
    let mut p = Plane::spawn_ground(spec, lat.to_radians(), lon.to_radians(), 0.0, 0.5, 0.0);
    p.hold = false;
    p.t = 2.0;
    if spec.max_notch() > 0 {
        p.flap_set = 1;
        p.flaps = spec.flap_frac(1);
    }
    let vr = spec.approach.0 / 1.3 * 1.15;
    let start = p.pos;
    let (mut off, mut t, mut crashed) = (None, 0.0, false);
    while t < 120.0 {
        let c = Controls { throttle: 1.0, pitch: if p.vel.length() > vr { attitude(&p, 10.0) } else { 0.0 }, roll: level(&p), ..Default::default() };
        if p.step(dt, &c, &w).is_some() {
            crashed = true;
            break;
        }
        if off.is_none() && !p.on_ground && t > 5.0 {
            off = Some((t, (p.pos - start).length(), kt(p.vel.length())));
        }
        if off.is_some_and(|o| t > o.0 + 20.0) {
            break;
        }
        t += dt;
    }
    let h = geo::pos_to_lla(p.pos).2;
    match off {
        Some((t, d, v)) => println!("  take-off: lift-off after {t:.0} s, {d:.0} m, {v:.0} kt; 20 s later {h:.0} m{}", if crashed { ", CRASHED" } else { "" }),
        None => println!("  take-off: never left the ground ({:.0} kt){}", kt(p.vel.length()), if crashed { ", CRASHED" } else { "" }),
    }
    println!("    notes {:?}, gear {:?}", p.notes, p.dmg.gear);
    // Level at full power: hold the height, see where the speed settles.
    let alt0 = 1500.0;
    let hold = |p: &Plane| {
        let h = geo::pos_to_lla(p.pos).2;
        ((alt0 - h) * 0.002 - p.vel.dot(p.pos.normalize()) * 0.02 - p.omega.x * 0.3).clamp(-1.0, 1.0)
    };
    let mut p = Plane::spawn(spec, lat.to_radians(), lon.to_radians(), alt0, 0.0, spec.cruise);
    p.throttle = 1.0;
    let mut line = String::new();
    for k in 0..(180.0 / dt) as usize {
        let c = Controls { throttle: 1.0, pitch: hold(&p), roll: level(&p), ..Default::default() };
        if p.step(dt, &c, &w).is_some() {
            line += " CRASHED";
            break;
        }
        if k % (30.0 / dt) as usize == 0 {
            line += &format!("  {:.0}kt/{:.0}m", kt(p.ias()), geo::pos_to_lla(p.pos).2);
        }
    }
    println!("  level, full power:{line}  -> {:.0} kt, alpha {:.1}°, wings {:?}, notes {:?}", kt(p.ias()), p.alpha.to_degrees(), p.dmg.wing, p.notes);
    // Power off, hold the height until it stalls.
    let mut p = Plane::spawn(spec, lat.to_radians(), lon.to_radians(), alt0, 0.0, spec.cruise * 0.7);
    p.throttle = 0.0;
    let mut stall = None;
    for k in 0..(240.0 / dt) as usize {
        let c = Controls { throttle: 0.0, pitch: hold(&p), roll: level(&p), ..Default::default() };
        if p.step(dt, &c, &w).is_some() {
            break;
        }
        if stall.is_none() && k as f64 * dt > 5.0 && (p.alpha > spec.stall_alpha * 0.98 || alt0 - geo::pos_to_lla(p.pos).2 > 60.0) {
            stall = Some((kt(p.ias()), p.alpha.to_degrees()));
        }
    }
    match stall {
        Some((v, a)) => println!("  slow-down, power off: stalls at {v:.0} kt, {a:.1}°"),
        None => println!("  slow-down: no stall in 240 s"),
    }
    0
}

/// `--surface-probe LAT,LON`: report the elevation and every surface source at
/// a point, then exit. Needs no window or GPU.
fn surface_probe(lat: f64, lon: f64, offline: bool, imagery: String) -> anyhow::Result<()> {
    let cache = paths::cache().unwrap_or_else(|| PathBuf::from("."));
    let src = sources::Sources::new(fetch::Fetcher::new(cache, offline), imagery);
    let (la, lo) = (lat.to_radians(), lon.to_radians());
    let id = geo::TileId::at(la, lo, sources::DATA_ZOOM);
    let (u, v) = id.frac(la, lo);
    let elev = src.elev(id).ok().map(|e| e.sample(u, v) as f64).unwrap_or(0.0);
    let (mx, my) = (((u * sources::MASK as f64) as usize).min(sources::MASK - 1), ((v * sources::MASK as f64) as usize).min(sources::MASK - 1));
    let landcover = src.landcover(id).ok();
    let worldcover = landcover.as_ref().map(|lc| lc[my * sources::MASK + mx]).filter(|c| *c != 0);
    let (osm, water) = match src.vector(id) {
        Ok(vt) => {
            let mask = sources::ground_mask(&vt, 0.0, 0.0, 1.0, id.width_m());
            let i = (my * sources::MASK + mx) * 4;
            (Some(mask[i + 2] & 0x0f), mask[i] > 127)
        }
        Err(e) => {
            eprintln!("OSM tile unavailable: {e}");
            (None, false)
        }
    };
    let merged = surface::merge(osm.unwrap_or(0), water, worldcover);
    println!("surface probe {lat:.5}, {lon:.5}");
    println!("  elevation   {elev:.1} m");
    println!("  OSM class   {}", osm.map(surface::osm_name).unwrap_or("unavailable"));
    println!("  WorldCover  {}", worldcover.map(surface::worldcover_name).unwrap_or("unavailable"));
    println!("  surface     {} ({:?})", merged.name(), merged);
    Ok(())
}

fn main() -> anyhow::Result<()> {
    if std::env::args().skip(1).any(|a| a == "--version" || a == "-V") {
        println!("gtw {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    progress::step("boot");
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,gtw=info")).init();
    let migration = paths::prepare();
    if !migration.copied.is_empty() {
        println!("GTW imported {} file(s) from the old FableFlight settings folder.", migration.copied.len());
    }
    // A JSBSim aircraft compared with one of ours (see jsbsim.rs), and out.
    let argv: Vec<String> = std::env::args().collect();
    if let Some(i) = argv.iter().position(|a| a == "--jsbsim-compare") {
        std::process::exit(jsbsim_compare(argv.get(i + 1), argv.iter().position(|a| a == "--aircraft").and_then(|k| argv.get(k + 1))));
    }
    if let Some(i) = argv.iter().position(|a| a == "--fg-survey") {
        std::process::exit(hangar::survey(argv.get(i + 1).map(|s| s.as_str())));
    }
    if let Some(i) = argv.iter().position(|a| a == "--jsbsim-fit") {
        std::process::exit(hangar::fit_report(&argv[i + 1..]));
    }
    if let Some(i) = argv.iter().position(|a| a == "--fly-check") {
        std::process::exit(fly_check(argv.get(i + 1)));
    }
    if argv.iter().any(|a| a == "--fsr4-install") {
        // AMD's FSR 4 runtime, as the graphics settings' button fetches it (fsr4.rs).
        let last = std::cell::Cell::new(0u64);
        let r = fsr4::download(&|done, total| {
            if done >= last.get() + (4 << 20) || done == total {
                last.set(done);
                eprint!("\rFSR {} runtime: {} / {}", fsr4::VERSION, bytes(done), bytes(total));
            }
        });
        eprintln!();
        match r.and_then(|_| fsr4::verify()) {
            Ok(dir) => println!("installed and verified in {}", dir.display()),
            Err(e) => {
                eprintln!("failed: {e}");
                std::process::exit(1);
            }
        }
        std::process::exit(0);
    }
    if let Some(i) = argv.iter().position(|a| a == "--fg-install") {
        std::process::exit(hangar::install_report(&argv[i + 1..]));
    }
    // Downloaded JSBSim aircraft join the list before `--aircraft` is read.
    hangar::load_installed();
    let args = parse_args();
    if let Some((lat, lon)) = args.surface_probe {
        return surface_probe(lat, lon, args.offline, args.imagery.clone());
    }
    if args.crowd_check {
        return match pedestrians::self_check() {
            Ok(()) => Ok(()),
            Err(e) => {
                eprintln!("crowd-check: {e}");
                std::process::exit(1);
            }
        };
    }
    if args.find_storms {
        let cache = paths::cache().unwrap_or_else(|| PathBuf::from("."));
        match livewx::find_storms(&fetch::Fetcher::new(cache, false)) {
            Ok(s) if s.is_empty() => println!("no strong storms on radar right now"),
            Ok(s) => {
                println!("strongest radar echoes now (fly there with --lat --lon --live-weather):");
                for (lat, lon, z) in s {
                    println!("  --lat {lat:.2} --lon {lon:.2}   {z:.0} dBZ");
                }
            }
            Err(e) => println!("weather radar: {e}"),
        }
        return Ok(());
    }
    i18n::reload();
    i18n::set_lang(args.lang.or(settings::Settings::load().lang).unwrap_or_else(i18n::Lang::detect));
    // gamemode while we fly, if installed.
    let _gamemode = gamemode::GameMode::request();
    let el = EventLoop::new()?;
    el.set_control_flow(ControlFlow::Poll);
    el.run_app(&mut App { args, game: None, frame_pacer: frame_pacer::FramePacer::default() })?;
    Ok(())
}


const REC_FPS: f64 = 30.0;
/// Airborne starts: 107 kt, about a 172's cruise down low.

/// 16-bit stereo WAV.
fn write_wav(path: &std::path::Path, x: &[[f32; 2]], rate: u32) {
    let data = (x.len() * 4) as u32;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    for v in [16u32.to_le_bytes(), 0x0002_0001u32.to_le_bytes(), rate.to_le_bytes(), (rate * 4).to_le_bytes(), 0x0010_0004u32.to_le_bytes()] {
        w.extend_from_slice(&v);
    }
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    for s in x {
        for c in s {
            w.extend_from_slice(&((c.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
    }
    if let Err(e) = std::fs::write(path, w) {
        log::error!("writing {}: {e}", path.display());
    }
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The xpad driver's Xbox layout, in SDL's game controller mapping format.
const XBOX_LAYOUT: &str = "a:b0,b:b1,back:b6,dpdown:h0.4,dpleft:h0.8,dpright:h0.2,dpup:h0.1,guide:b8,leftshoulder:b4,leftstick:b9,lefttrigger:a2,leftx:a0,lefty:a1,rightshoulder:b5,rightstick:b10,righttrigger:a5,rightx:a3,righty:a4,start:b7,x:b2,y:b3,platform:Linux,";

/// A pad's sticks and triggers now, before any dead zone (`padmap::Live`).
fn pad_live(pad: &gilrs::Gamepad) -> padmap::Live {
    use gilrs::{Axis, Button};
    // (a pad left without a layout has its triggers as bare Z axes, -1 at rest)
    let trig = |b: Button, z: Axis| match (pad.button_data(b), pad.axis_data(z)) {
        (Some(d), _) => d.value(),
        (None, Some(a)) => ((a.value() + 1.0) * 0.5).clamp(0.0, 1.0),
        _ => 0.0,
    };
    padmap::Live {
        ls: [pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY)],
        rs: [pad.value(Axis::RightStickX), pad.value(Axis::RightStickY)],
        lt: trig(Button::LeftTrigger2, Axis::LeftZ),
        rt: trig(Button::RightTrigger2, Axis::RightZ),
    }
}

/// An Xbox pad gilrs found no mapping for: a firmware newer than its copy of
/// the SDL controller database, say. Left so, its triggers show up as bare
/// axes and X and Y trade places (xpad reports X as BTN_NORTH).
fn needs_xbox_layout(p: &gilrs::Gamepad) -> bool {
    let name = p.os_name().to_lowercase();
    cfg!(target_os = "linux")
        && p.mapping_source() != gilrs::MappingSource::SdlMappings
        && (p.vendor_id() == Some(0x045e) || name.contains("xbox") || name.contains("x-box"))
}

/// The gamepads, with any Xbox pad that has no mapping given the standard Xbox one.
fn open_gamepads() -> Option<gilrs::Gilrs> {
    // (scripted test runs: a pad someone is holding would steer the aircraft)
    if std::env::var_os("FABLE_NO_PAD").is_some() {
        return None;
    }
    let g = gilrs::Gilrs::new().map_err(|e| log::warn!("gamepads: {e}")).ok()?;
    let extra: String = g
        .gamepads()
        .filter(|(_, p)| needs_xbox_layout(p))
        .map(|(_, p)| {
            let guid: String = p.uuid().iter().map(|b| format!("{b:02x}")).collect();
            log::info!("gamepad: {} ({guid}) has no mapping; using the Xbox layout", p.os_name());
            format!("{guid},{},{XBOX_LAYOUT}\n", p.os_name().replace(',', " "))
        })
        .collect();
    if extra.is_empty() {
        return Some(g);
    }
    drop(g);
    let g = gilrs::GilrsBuilder::new().add_mappings(&extra).build().map_err(|e| log::warn!("gamepads: {e}")).ok()?;
    for (_, p) in g.gamepads() {
        log::info!("gamepad: {} mapping {:?}", p.os_name(), p.mapping_source());
    }
    Some(g)
}

/// A button that steps once when pressed, then repeats while held
/// (after 0.4 s, ten steps a second, speeding to twenty-five after 2 s).
fn hold_repeat(r: &egui::Response) -> bool {
    let id = r.id.with("hold_repeat");
    // Keep holding while the primary button stays down over the button —
    // egui's own press tracking drops out after a long press.
    let held_on = r.ctx.input(|i| {
        i.pointer.primary_down() && i.pointer.interact_pos().is_some_and(|p| r.rect.contains(p))
    });
    let started = r.ctx.data(|d| d.get_temp::<(f64, u32)>(id).is_some());
    if !(r.is_pointer_button_down_on() || (started && held_on)) {
        r.ctx.data_mut(|d| d.remove::<(f64, u32)>(id));
        return false;
    }
    r.ctx.request_repaint();
    let t = r.ctx.input(|i| i.time);
    let (start, fired) = r.ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || (t, 0u32)));
    let held = t - start;
    let due = if held < 0.4 {
        1
    } else if held < 2.0 {
        1 + ((held - 0.4) / 0.1) as u32
    } else {
        17 + ((held - 2.0) / 0.04) as u32
    };
    if due > fired {
        r.ctx.data_mut(|d| d.insert_temp(id, (start, fired + 1)));
        true
    } else {
        false
    }
}

/// The top three rows of a piece's pose, for the shader (render.rs `DrawObj::pose`).
fn pose_rows(m: &Mat4) -> [[f32; 4]; 3] {
    [m.row(0).to_array(), m.row(1).to_array(), m.row(2).to_array()]
}

/// Instance rows for the instanced-solid shader (as `avatar::instances`).
fn inst_rows(m: Mat4) -> [[f32; 4]; 3] {
    let c = m.to_cols_array_2d();
    [[c[0][0], c[1][0], c[2][0], c[3][0]], [c[0][1], c[1][1], c[2][1], c[3][1]], [c[0][2], c[1][2], c[2][2], c[3][2]]]
}

/// The player car's body and four wheels, seen from `cam`. The body carries
/// the damage amount in `ext.w` (negative), which `inst.wgsl` uses to crumple
/// the panels; the wheels steer and spin.
/// `lit`: its headlights are on (`ext.x` 1, else -1: `inst.wgsl` lights the
/// lenses by that rather than by the dusk, as for the traffic).
fn car_instances(cam: DVec3, v: &vehicle::Vehicle, geom: &cars::CarGeom, lit: bool, out: &mut Vec<(u32, Inst)>) {
    let Some((rot, o)) = car_frame(cam, v) else { return };
    let body = Mat4::from_cols(rot.x_axis.extend(0.0), rot.y_axis.extend(0.0), rot.z_axis.extend(0.0), o.extend(1.0));
    let lamps = if lit { 1.0 } else { -1.0 };
    out.push((cars::player_body_mesh(v.model), Inst { m: inst_rows(body), tint: [v.colour[0], v.colour[1], v.colour[2], 0.0], ext: [lamps, 1.0, v.brake.clamp(0.0, 1.0), -v.damage.crumple] }));
    for (i, w) in geom.wheels.iter().enumerate() {
        let local = Vec3::from_array(*w);
        let steer = if i < 2 { -v.steer as f32 * 0.42 } else { 0.0 };
        let wheel_rot = rot * Mat3::from_rotation_y(steer) * Mat3::from_rotation_x(-v.wheel_spin as f32);
        let wp = rot * local;
        let m = Mat4::from_cols(wheel_rot.x_axis.extend(0.0), wheel_rot.y_axis.extend(0.0), wheel_rot.z_axis.extend(0.0), (o + wp).extend(1.0));
        out.push((cars::player_wheel_mesh(v.model), Inst { m: inst_rows(m), tint: [v.colour[0], v.colour[1], v.colour[2], 0.0], ext: [0.0, 1.0, 0.0, 0.0] }));
    }
}

/// The player car's body frame (x right, y up, z back, pitched and rolled
/// with the car) and its position relative to `cam`.
fn car_frame(cam: DVec3, v: &vehicle::Vehicle) -> Option<(Mat3, Vec3)> {
    if !cam.is_finite() || !v.pos.is_finite() {
        return None;
    }
    let up = v.pos.normalize();
    let (e, n, _) = geo::enu(v.pos);
    let (sin, cos) = v.yaw.sin_cos();
    let fwd = e * sin + n * cos;
    let right = fwd.cross(up).normalize_or_zero();
    if right.length_squared() < 0.5 {
        return None;
    }
    let basis = Mat3::from_cols(right.as_vec3(), up.as_vec3(), (-fwd).as_vec3());
    Some((basis * Mat3::from_rotation_x(v.pitch) * Mat3::from_rotation_z(v.roll), (v.pos - cam).as_vec3()))
}

/// Dipped headlights: a real lamp is about 2e4 cd in its hot spot, but low
/// over the road its light grazes the ground and would hardly show against
/// the game's bright moonlight (`own_lights` multiplies the landing lights
/// by 60 for the same reason), so each is set to 1e5 cd (Globals units: cd /
/// 1e4 / pi), times that 60.
const CAR_BEAM: f32 = 1.0e5 / 1.0e4 / std::f32::consts::PI * 60.0;

/// The driven car's lamps. With the headlights on, the two beams light the
/// road ahead (Globals `spot`, common.wgsl `spot_light`), aimed a little
/// down as dipped beams are, and each lamp shows its glow (lights.wgsl); the
/// tail lamps glow brighter under braking, and on the brake alone with the
/// headlights off.
fn car_lights(cam: DVec3, v: &vehicle::Vehicle, lit: bool, g: &mut render::Globals, out: &mut Vec<airfield::Light>) {
    let Some((rot, o)) = car_frame(cam, v) else { return };
    let [head, tail] = cars::lamps(v.model);
    let fwd = (rot * Vec3::NEG_Z).normalize();
    let up = (rot * Vec3::Y).normalize();
    let brake = v.brake.clamp(0.0, 1.0) as f32;
    let mut push = |at: [f32; 3], inten: f32, col: [u8; 3], dir: Vec3, spread: f32, out: &mut Vec<airfield::Light>| {
        for sx in [-1.0f32, 1.0] {
            if out.len() < render::MAX_DYN_LIGHTS {
                let p = o + rot * Vec3::new(sx * at[0], at[1], at[2]);
                out.push(airfield::Light { pos: p.into(), inten, dir: dir.into(), spread, col: [col[0], col[1], col[2], 3], fx: [0, 0, 255, 0] });
            }
        }
    };
    if lit {
        for (i, sx) in [-1.0f32, 1.0].into_iter().enumerate() {
            let p = o + rot * Vec3::new(sx * head[0], head[1], head[2]);
            g.spot[i] = [p.x, p.y, p.z, CAR_BEAM];
        }
        let dir = (fwd - up * 0.035).normalize();
        g.spot[2] = [dir.x, dir.y, dir.z, 22f32.to_radians().cos()];
        push(head, 60.0, airfield::L_WHITE, fwd, 0.3, out);
    }
    let tail_glow = if lit { 12.0 } else { 0.0 } + 40.0 * brake;
    if tail_glow > 0.0 {
        push(tail, tail_glow, [255, 20, 12], -fwd, -0.2, out);
    }
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    fn s(args: &[&str]) -> Vec<String> {
        args.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn cli_rejects_bad_values_and_unknown_flags() {
        assert!(parse_args_from(&s(&["--lat", "abc"])).is_err());
        assert!(parse_args_from(&s(&["--lat"])).is_err());
        assert!(parse_args_from(&s(&["--lat", "95"])).is_err());
        assert!(parse_args_from(&s(&["--unknown-flag"])).is_err());
        assert!(parse_args_from(&s(&["--lang", "zz"])).is_err());
        assert!(parse_args_from(&s(&["--cam", "1,2"])).is_err());
        assert!(parse_args_from(&s(&["--mcp-port", "0"])).is_err());
    }

    #[test]
    fn cli_accepts_valid_flags() {
        let a = parse_args_from(&s(&["--lat", "37.6", "--lon", "-122.37", "--lang", "ko", "--weather", "--no-mcp"])).unwrap();
        assert!((a.lat - 37.6).abs() < 1e-9);
        assert!((a.lon + 122.37).abs() < 1e-9);
        assert_eq!(a.lang.map(|lang| lang.code()), Some("ko"));
        assert!(a.weather_panel);
        assert!(!a.mcp);
    }

    #[test]
    fn surface_probe_parses_a_point() {
        let a = parse_args_from(&s(&["--surface-probe", "-34.6037,-58.3816"])).unwrap();
        let (lat, lon) = a.surface_probe.unwrap();
        assert!((lat + 34.6037).abs() < 1e-9);
        assert!((lon + 58.3816).abs() < 1e-9);
        assert!(parse_args_from(&s(&["--surface-probe", "91,0"])).is_err());
        assert!(parse_args_from(&s(&["--surface-probe", "0,181"])).is_err());
        assert!(parse_args_from(&s(&["--surface-probe", "0"])).is_err());
    }

    #[test]
    fn start_and_flat_parse() {
        let a = parse_args_from(&s(&["--start", "foot"])).unwrap();
        assert_eq!(a.start, Some(StartMode::Foot));
        assert!(!a.flat);
        let a = parse_args_from(&s(&["--start", "car", "--flat"])).unwrap();
        assert_eq!((a.start, a.flat), (Some(StartMode::Car), true));
        let a = parse_args_from(&s(&["--start", "plane"])).unwrap();
        assert_eq!(a.start, Some(StartMode::Plane));
        let a = parse_args_from(&s(&["--bailout", "2.5"])).unwrap();
        assert_eq!(a.bailout, Some(2.5));
        assert!(parse_args_from(&s(&["--bailout", "-1"])).is_err());
        assert!(parse_args_from(&s(&["--bailout"])).is_err());
        let a = parse_args_from(&s(&["--car-bailout", "1.5"])).unwrap();
        assert_eq!(a.car_bailout, Some(1.5));
        assert!(parse_args_from(&s(&["--car-bailout", "-1"])).is_err());
        assert!(parse_args_from(&s(&["--car-bailout"])).is_err());
        assert!(parse_args_from(&s(&["--start", "swim"])).is_err());
        assert!(parse_args_from(&s(&["--start"])).is_err());
        // An explicit --start implies leaving the menu unless --menu says otherwise.
        assert!(parse_args_from(&s(&["--start", "foot"])).unwrap().menu.is_none());
        assert_eq!(parse_args_from(&s(&["--menu", "--start", "foot"])).unwrap().menu, Some(true));
        assert_eq!(StartMode::Foot.mode(), Mode::Walk);
        assert_eq!(StartMode::Car.mode(), Mode::Drive);
        assert_eq!(StartMode::Plane.mode(), Mode::Fly);
    }

    #[test]
    fn focus_and_aircraft_visibility_follow_the_mode() {
        let character = geo::lla_to_pos(0.5, 0.1, 12.0);
        let car = geo::lla_to_pos(0.5, 0.1, 0.5);
        let plane = geo::lla_to_pos(1.0, 0.2, 800.0);
        assert_eq!(focus_for(Mode::Walk, character, Some(car), plane), character);
        assert_eq!(focus_for(Mode::Drive, character, Some(car), plane), car);
        assert_eq!(focus_for(Mode::Drive, character, None, plane), character);
        assert_eq!(focus_for(Mode::Fly, character, Some(car), plane), plane);
        assert_eq!(focus_for(Mode::Fall, character, Some(car), plane), character);
        // The aircraft is drawn in flight, on foot beside a parked one, and
        // flying on empty while the player is under canopy.
        assert!(!plane_drawn(Mode::Walk, false));
        assert!(plane_drawn(Mode::Walk, true));
        assert!(!plane_drawn(Mode::Drive, true));
        assert!(plane_drawn(Mode::Fly, true));
        assert!(plane_drawn(Mode::Fall, true));
        assert!(!plane_drawn(Mode::Fly, false));
        assert!(!plane_drawn(Mode::Menu, true));
        // The avatar shows on foot and in a fall: behind the wheel it would be in the car.
        assert!(avatar_drawn(Mode::Walk, false));
        assert!(!avatar_drawn(Mode::Drive, false));
        assert!(!avatar_drawn(Mode::Walk, true));
        assert!(avatar_drawn(Mode::Fall, false));
        assert!(!avatar_drawn(Mode::Fall, true));
        assert!(!avatar_drawn(Mode::Fly, false));
        assert!(!avatar_drawn(Mode::Menu, false));
        // The car is drawn on the ground, not in the menu, in flight or in a fall.
        assert!(car_drawn(Mode::Walk));
        assert!(car_drawn(Mode::Drive));
        assert!(!car_drawn(Mode::Fly));
        assert!(!car_drawn(Mode::Fall));
        assert!(!car_drawn(Mode::Menu));
        // The mode also picks the input context.
        assert_eq!(Mode::Walk.ground(), true);
        assert_eq!(Mode::Fall.ground(), false);
        assert_eq!(Mode::Fly.ground(), false);
    }

    #[test]
    fn player_car_instances_are_finite_and_carry_damage() {
        let pos = geo::lla_to_pos(0.5, 0.1, 0.0);
        let mut v = vehicle::Vehicle::spawn(0, [0.5, 0.1, 0.1], pos, 0.7);
        v.wheel_spin = 1.2;
        v.steer = 0.5;
        v.damage.crumple = 0.4;
        v.brake = 0.75;
        v.roll = 0.05;
        v.pitch = -0.03;
        let g = cars::player_geom(0);
        let mut out = Vec::new();
        car_instances(pos + DVec3::new(0.0, 0.0, 20.0), &v, &g, true, &mut out);
        assert_eq!(out.len(), 5, "the body and four wheels");
        assert_eq!(out[0].0, cars::player_body_mesh(0));
        assert!((out[0].1.ext[3] + 0.4).abs() < 1e-6, "the body carries the crumple");
        assert!((out[0].1.ext[2] - 0.75).abs() < 1e-6, "and the brake light level");
        assert_eq!(out[0].1.ext[0], 1.0, "and its headlights");
        let mut dark = Vec::new();
        car_instances(pos + DVec3::new(0.0, 0.0, 20.0), &v, &g, false, &mut dark);
        assert_eq!(dark[0].1.ext[0], -1.0);
        // On, the beams sit on the nose and point ahead of it; off, there are none.
        let cam = pos + DVec3::new(0.0, 0.0, 20.0);
        let mut glob: render::Globals = bytemuck::Zeroable::zeroed();
        let mut lights = Vec::new();
        car_lights(cam, &v, true, &mut glob, &mut lights);
        let (rot, o) = car_frame(cam, &v).unwrap();
        let ahead = rot * Vec3::NEG_Z;
        for i in 0..2 {
            let at = Vec3::new(glob.spot[i][0], glob.spot[i][1], glob.spot[i][2]);
            assert!(glob.spot[i][3] > 0.0);
            assert!((at - o).dot(ahead) > 2.0, "lamp {i} on the nose");
        }
        let dir = Vec3::new(glob.spot[2][0], glob.spot[2][1], glob.spot[2][2]);
        assert!(dir.dot(ahead) > 0.99 && dir.dot(rot * Vec3::Y) < 0.0, "dipped, ahead");
        assert!(lights.len() >= 4, "head and tail glows");
        let mut off: render::Globals = bytemuck::Zeroable::zeroed();
        let mut none = Vec::new();
        v.brake = 0.0;
        car_lights(cam, &v, false, &mut off, &mut none);
        assert!(off.spot.iter().all(|s| s[3] == 0.0) && none.is_empty());
        assert!(out[1..].iter().all(|(id, i)| *id == cars::player_wheel_mesh(0) && i.ext[3] == 0.0));
        assert!(out.iter().all(|(_, i)| i.m.iter().flatten().all(|f| f.is_finite())));
    }

    #[test]
    fn driving_hud_and_camera_formatting() {
        // Speeds are km/h, whole numbers, direction ignored.
        assert_eq!(drive_speed_text(0.0), "0");
        assert_eq!(drive_speed_text(10.0), "36");
        assert_eq!(drive_speed_text(-10.0), "36");
        assert_eq!(drive_speed_text(f64::NAN), "0");
        // Gears: reverse, neutral, then the forward gear.
        assert_eq!(drive_gear_text(-1), "R");
        assert_eq!(drive_gear_text(0), "N");
        assert_eq!(drive_gear_text(1), "1");
        assert_eq!(drive_gear_text(5), "5");
        // The camera: chase unless the near view is on.
        assert_eq!(car_view(false), CarView::Chase);
        assert_eq!(car_view(true), CarView::Hood);
        // The minimap is part of the ground HUD: Walk and Drive, with the HUD on.
        assert!(ground_minimap_shown(Mode::Walk, true));
        assert!(ground_minimap_shown(Mode::Drive, true));
        assert!(!ground_minimap_shown(Mode::Walk, false));
        assert!(!ground_minimap_shown(Mode::Fly, true));
        assert!(!ground_minimap_shown(Mode::Menu, true));
        // Looking round wraps the short way.
        assert!((angle_diff(0.1, 6.2) + 0.183).abs() < 0.01);
        // The chase camera follows the car rather than turning away from it:
        // a right turn swings the view right, a left turn left.
        let right = follow_angle(0.0, 0.2, 2.5, 0.2);
        assert!(right > 0.0 && right < 0.2, "the view must move towards the car's heading");
        let left = follow_angle(0.2, 0.0, 2.5, 0.2);
        assert!(left < 0.2 && left > 0.0, "and the other way when it turns left");
        // A whole step lands on the heading, across north as well.
        for (from, target) in [(0.0, 0.4), (std::f64::consts::TAU - 0.2, 0.2)] {
            let y = follow_angle(from, target, 2.5, 1.0).rem_euclid(std::f64::consts::TAU);
            assert!((y - target.rem_euclid(std::f64::consts::TAU)).abs() < 1e-12);
        }
    }

    #[test]
    fn flight_audio_is_live_and_the_menu_is_muted() {
        // Flight keeps the aircraft live at the player's volume: the ground
        // additions do not touch it.
        assert_eq!(audio_levels(Mode::Fly, false, false, 0.016, true, 0.7), (1.0, 0.7));
        // Menus are silent.
        assert_eq!(audio_levels(Mode::Menu, false, true, 0.016, true, 0.7), (0.0, 0.0));
        // On the ground the aircraft is silent, but its master still passes the
        // player's volume to the ground mix.
        assert_eq!(audio_levels(Mode::Walk, false, false, 0.016, true, 0.7), (0.0, 0.7));
        assert_eq!(audio_levels(Mode::Drive, false, false, 0.016, true, 0.7), (0.0, 0.7));
        assert_eq!(audio_levels(Mode::Fall, false, false, 0.016, true, 0.7), (0.0, 0.7));
        // Muted, and with no time passing, nothing sounds.
        assert_eq!(audio_levels(Mode::Fly, false, false, 0.016, false, 0.7), (1.0, 0.0));
        assert_eq!(audio_levels(Mode::Fly, false, false, 0.0, true, 0.7), (0.0, 0.7));
        assert_eq!(audio_levels(Mode::Fly, true, false, 0.016, true, 0.7), (0.0, 0.7));
    }

    #[test]
    fn health_bar_formatting() {
        let (fill, value) = health_bar(50.0);
        assert!((fill - 0.5).abs() < 1e-6);
        assert_eq!(value, "50");
        assert_eq!(health_bar(-20.0), (0.0, "0".into()));
        assert_eq!(health_bar(500.0), (1.0, "100".into()));
        let (fill, _) = health_bar(f32::NAN);
        assert_eq!(fill, 0.0);
    }

    #[test]
    fn exit_aircraft_needs_the_ground_and_a_walking_pace() {
        assert!(exit_aircraft_allowed(true, 0.0));
        assert!(exit_aircraft_allowed(true, 1.9));
        assert!(!exit_aircraft_allowed(true, 2.0));
        assert!(!exit_aircraft_allowed(true, 2.1));
        // Airborne is always refused, however slow.
        assert!(!exit_aircraft_allowed(false, 0.0));
        assert!(!exit_aircraft_allowed(false, -1.0));
        assert!(!exit_aircraft_allowed(true, f64::NAN));
    }

    #[test]
    fn no_save_is_a_run_option() {
        let a = parse_args_from(&s(&["--start", "plane", "--airport", "EZE", "--no-save"])).unwrap();
        assert!(a.no_save);
        assert_eq!(a.start, Some(StartMode::Plane));
        assert_eq!(a.airport.as_deref(), Some("EZE"));
        let b = parse_args_from(&s(&["--start", "foot"])).unwrap();
        assert!(!b.no_save);
    }
}
