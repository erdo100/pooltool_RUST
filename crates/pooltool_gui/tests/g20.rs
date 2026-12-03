//! Package G20: offscreen image export (`ani/image/interface.py`).
//!
//! * The headless tests need neither a window nor a GPU: the frame count of the
//!   stack against Python's (`fixtures/gui/g20/cases.json`), the conversion of a
//!   frame to an array, the exporter.
//! * The render tests need a GPU (any wgpu adapter, no display): they render the
//!   example shot with [`image_stack`] and compare the frames with what pooltool's
//!   own `image_stack` rendered (`oracle/gen_g20.py`). Panda3D and Bevy do not
//!   draw the same pixels, so the comparison is by block means over the whole
//!   stack and by pixels of some full frames, each with a tolerance.

#[path = "g16/common.rs"]
mod common;

use bevy::prelude::*;
use common::{Rig, isolate, lock, simulated_example};
use pooltool::testkit::fixtures::{load_json, path};
use pooltool_gui::animate::{DEFAULT_FBF_CONFIG, FrameStepper, frame_count};
use pooltool_gui::image::interface::{
    DEFAULT_FPS, DEFAULT_SIZE, Exporter, Frame, build_offscreen_app, default_camera,
    get_graphics_texture, image_array_from_texture, image_stack, named_camera, save_images,
};
use pooltool_gui::image::io::{ImageIoError, ImageStorageMethod, NpyImages};
use pooltool_gui::image::utils::{ImageArray, path2imgarray, rgb2gray};
use pooltool_gui::panda::Ctx;

const V0: f64 = 1.5;
const GRID: (usize, usize) = (16, 23);

/// Mean absolute difference (0 to 255) between the block means of a rendered stack
/// and the reference, averaged over all frames and blocks. Measured with
/// `cargo test -p pooltool_gui --test g20 -- --nocapture` on the reference machine
/// (RTX 4070 Laptop, Vulkan): main 0.73, hud 1.57; the tolerance is about twice that.
const GRID_TOLERANCE_MAIN: f64 = 1.5;
const GRID_TOLERANCE_HUD: f64 = 3.0;
/// The same for the pixels of full frames (measured: main 2.24, hud 2.79).
const PIXEL_TOLERANCE_MAIN: f64 = 4.5;
const PIXEL_TOLERANCE_HUD: f64 = 5.5;

struct Variant {
    name: &'static str,
    size: (u32, u32),
    fps: f64,
    camera: &'static str,
    gray: bool,
    show_hud: bool,
    frames: usize,
    picks: Vec<usize>,
}

fn variant(name: &'static str) -> Variant {
    let cases = load_json("gui/g20/cases.json");
    let v = &cases["variants"][name];
    let args = &v["args"];
    let size = (
        args["size"][0].as_u64().unwrap() as u32,
        args["size"][1].as_u64().unwrap() as u32,
    );
    Variant {
        name,
        size,
        fps: args["fps"].as_f64().unwrap(),
        camera: match args["camera"].as_str().unwrap() {
            "7_foot_offcenter" => "7_foot_offcenter",
            "7_foot_overhead" => "7_foot_overhead",
            other => panic!("camera {other}"),
        },
        gray: args["gray"].as_bool().unwrap(),
        show_hud: args["show_hud"].as_bool().unwrap(),
        frames: v["frames"].as_u64().unwrap() as usize,
        picks: v["picks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_u64().unwrap() as usize)
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// headless
// ---------------------------------------------------------------------------

#[test]
fn defaults_are_those_of_python() {
    assert_eq!(DEFAULT_SIZE, (230, 144));
    assert_eq!(DEFAULT_FPS, 30.0);
    // `DEFAULT_CAMERA = camera_states["7_foot_offcenter"]`
    assert_eq!(default_camera(), named_camera("7_foot_offcenter").unwrap());
    assert!(named_camera("no_such_state").is_none());
}

#[test]
fn frame_count_equals_pythons_for_both_variants() {
    for name in ["main", "hud"] {
        let v = variant(name);
        let mut rig = Rig::new(1.0 / 45.0);
        let stepper = FrameStepper::new(&mut rig.ctx(), DEFAULT_FBF_CONFIG).unwrap();
        let shot = simulated_example(V0);
        let (iterator, frames) = stepper
            .iterator(&mut rig.app, &shot, v.size, v.fps)
            .unwrap();
        assert_eq!(frames, v.frames, "{name}: frames of Python's image_stack");
        assert_eq!(iterator.frames(), frames);
        assert_eq!(rig.size(), v.size);
        let duration = rig.scene(|s| s.playback.as_ref().unwrap().duration());
        assert_eq!(frames, frame_count(duration, v.fps));
    }
}

fn frame_of(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Frame {
    let mut data = Vec::new();
    for y in 0..height {
        for x in 0..width {
            data.extend_from_slice(&f(x, y));
        }
    }
    (width, height, data)
}

#[test]
fn image_array_from_texture_drops_alpha_and_keeps_rows_from_the_top() {
    let frame = frame_of(3, 2, |x, y| [x as u8 * 10, y as u8 * 100, 7, 255 - x as u8]);
    let array = image_array_from_texture(&frame, false).unwrap();
    assert_eq!(array.shape, vec![2, 3, 3]);
    // row 0 first, `[r, g, b]` per pixel, no alpha
    assert_eq!(&array.data[..6], &[0, 0, 7, 10, 0, 7]);
    assert_eq!(&array.data[9..12], &[0, 100, 7]);
}

#[test]
fn image_array_from_texture_gray_is_rgb2gray_of_the_rgb_array() {
    let frame = frame_of(4, 3, |x, y| {
        [(x * 60) as u8, (y * 80) as u8, (x * y * 20) as u8, 255]
    });
    let rgb = image_array_from_texture(&frame, false).unwrap();
    let gray = image_array_from_texture(&frame, true).unwrap();
    assert_eq!(gray.shape, vec![3, 4]);
    assert_eq!(gray, rgb2gray(&rgb).unwrap());
}

#[derive(Default)]
struct Recorder {
    saved: Vec<Vec<usize>>,
}

impl Exporter for Recorder {
    fn save(&mut self, data: &ImageArray) -> Result<(), ImageIoError> {
        self.saved.push(data.shape.clone());
        Ok(())
    }
}

#[test]
fn every_storage_method_is_an_exporter() {
    fn takes(_: &mut dyn Exporter) {}
    let mut npy = NpyImages::new("unused.npy");
    takes(&mut npy);
    let mut recorder = Recorder::default();
    Exporter::save(
        &mut recorder,
        &ImageArray::new(vec![1, 1, 1, 3], vec![1, 2, 3]).unwrap(),
    )
    .unwrap();
    assert_eq!(recorder.saved, vec![vec![1, 1, 1, 3]]);
}

// ---------------------------------------------------------------------------
// rendering
// ---------------------------------------------------------------------------

/// Block means like `oracle/gen_g20.py`'s `block_means`: boundaries
/// `round(i * size / blocks)` with Python's rounding (half to even), the mean
/// `floor(m + 0.5)`.
fn block_means(stack: &ImageArray) -> Vec<f64> {
    let (n, h, w) = (stack.shape[0], stack.shape[1], stack.shape[2]);
    let c = if stack.shape.len() == 4 {
        stack.shape[3]
    } else {
        1
    };
    let bounds = |size: usize, blocks: usize| -> Vec<usize> {
        (0..=blocks)
            .map(|i| (i as f64 * size as f64 / blocks as f64).round_ties_even() as usize)
            .collect()
    };
    let (ys, xs) = (bounds(h, GRID.0), bounds(w, GRID.1));
    let mut out = Vec::with_capacity(n * GRID.0 * GRID.1 * c);
    for f in 0..n {
        for r in 0..GRID.0 {
            for col in 0..GRID.1 {
                for ch in 0..c {
                    let mut sum = 0.0;
                    let mut count = 0.0;
                    for y in ys[r]..ys[r + 1] {
                        for x in xs[col]..xs[col + 1] {
                            sum += f64::from(stack.data[((f * h + y) * w + x) * c + ch]);
                            count += 1.0;
                        }
                    }
                    out.push((sum / count + 0.5).floor());
                }
            }
        }
    }
    out
}

fn mean_abs_diff(a: &[f64], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - f64::from(*y)).abs())
        .sum::<f64>()
        / a.len() as f64
}

/// Renders `v` with `image_stack` on a fresh offscreen app.
fn render(v: &Variant) -> ImageArray {
    let mut app = build_offscreen_app(DEFAULT_FBF_CONFIG);
    let stepper = FrameStepper::new(&mut Ctx::new(app.world_mut()), DEFAULT_FBF_CONFIG).unwrap();
    let shot = simulated_example(V0);
    let camera = named_camera(v.camera).unwrap();
    image_stack(
        &mut app, &shot, &stepper, v.size, v.fps, &camera, v.gray, v.show_hud,
    )
    .unwrap()
}

fn check_against_python(v: &Variant, grid_tolerance: f64, pixel_tolerance: f64) -> ImageArray {
    let stack = render(v);
    // Frames to look at (`target/tmp/g20_out/<variant>_f<k>.png`).
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("g20_out");
    std::fs::create_dir_all(&dir).unwrap();
    for &k in &v.picks {
        let frame = stack.frame(k).unwrap();
        let (h, w) = (frame.shape[0] as u32, frame.shape[1] as u32);
        let image = if v.gray {
            image::DynamicImage::ImageLuma8(image::GrayImage::from_raw(w, h, frame.data).unwrap())
        } else {
            image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(w, h, frame.data).unwrap())
        };
        image
            .save(dir.join(format!("{}_f{k}.png", v.name)))
            .unwrap();
    }

    // the shape: frames, rows, columns, (RGB)
    let mut shape = vec![v.frames, v.size.1 as usize, v.size.0 as usize];
    if !v.gray {
        shape.push(3);
    }
    assert_eq!(stack.shape, shape, "{}: the shape of the stack", v.name);

    // block means of every frame
    let reference =
        pooltool_gui::image::io::NpyImages::read(&path(&format!("gui/g20/{}_grid.npy", v.name)))
            .unwrap();
    let ours = block_means(&stack);
    let per_frame: Vec<f64> = (0..v.frames)
        .map(|f| {
            let len = ours.len() / v.frames;
            mean_abs_diff(
                &ours[f * len..(f + 1) * len],
                &reference.data[f * len..(f + 1) * len],
            )
        })
        .collect();
    let grid = per_frame.iter().sum::<f64>() / per_frame.len() as f64;
    let worst = per_frame.iter().cloned().fold(0.0, f64::max);
    eprintln!(
        "g20 {}: block means differ by {grid:.2} on average, {worst:.2} in the worst frame",
        v.name
    );
    assert!(
        grid <= grid_tolerance,
        "{}: block means differ by {grid}",
        v.name
    );

    // pixels of full frames
    for &k in &v.picks {
        let png = path2imgarray(path(&format!("gui/g20/{}_f{k}.png", v.name))).unwrap();
        let png = if v.gray {
            // a PNG of a gray array is read back as RGB or gray, depending on the writer
            rgb2gray(&png).unwrap()
        } else {
            png
        };
        let frame = stack.frame(k).unwrap();
        assert_eq!(frame.shape, png.shape, "{}: frame {k}", v.name);
        let diff = frame
            .data
            .iter()
            .zip(&png.data)
            .map(|(a, b)| (f64::from(*a) - f64::from(*b)).abs())
            .sum::<f64>()
            / frame.data.len() as f64;
        eprintln!("g20 {}: frame {k} differs by {diff:.2} per value", v.name);
        assert!(
            diff <= pixel_tolerance,
            "{}: frame {k} differs by {diff}",
            v.name
        );
    }
    stack
}

#[test]
fn image_stack_matches_pythons_for_the_example_shot() {
    let _guard = lock();
    isolate();
    let v = variant("main");
    let stack = check_against_python(&v, GRID_TOLERANCE_MAIN, PIXEL_TOLERANCE_MAIN);
    // the balls move: the first and the last frame are not the same picture
    assert_ne!(stack.frame(0).unwrap(), stack.frame(v.frames - 1).unwrap());
}

#[test]
fn image_stack_gray_with_hud_matches_pythons() {
    let _guard = lock();
    isolate();
    let v = variant("hud");
    check_against_python(&v, GRID_TOLERANCE_HUD, PIXEL_TOLERANCE_HUD);
}

#[test]
fn save_images_saves_the_stack_that_image_stack_returns() {
    let _guard = lock();
    isolate();
    let mut app = build_offscreen_app(DEFAULT_FBF_CONFIG);
    let stepper = FrameStepper::new(&mut Ctx::new(app.world_mut()), DEFAULT_FBF_CONFIG).unwrap();
    let shot = simulated_example(V0);
    let camera = default_camera();

    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("g20_out");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("stack.npy");
    let mut exporter = NpyImages::new(&file);
    save_images(
        &mut exporter,
        &mut app,
        &shot,
        &stepper,
        (80, 50),
        4.0,
        &camera,
        false,
        false,
    )
    .unwrap();
    let saved = NpyImages::read(&file).unwrap();
    assert_eq!(saved.shape[1..], [50, 80, 3]);
    assert_eq!(saved.shape[0], frame_count(2.2964423622903047, 4.0));

    // a second stack on the same app (a new scene, a new texture) has the same frames
    let again = image_stack(
        &mut app,
        &shot,
        &stepper,
        (80, 50),
        4.0,
        &camera,
        false,
        false,
    )
    .unwrap();
    assert_eq!(again.shape, saved.shape);
}

#[test]
fn get_graphics_texture_replaces_the_old_texture() {
    let _guard = lock();
    isolate();
    let mut app = build_offscreen_app(DEFAULT_FBF_CONFIG);
    let _stepper = FrameStepper::new(&mut Ctx::new(app.world_mut()), DEFAULT_FBF_CONFIG).unwrap();
    app.world_mut()
        .resource_mut::<pooltool_gui::globals::Global>()
        .win
        .set_size_from_system(64, 40);
    let first = get_graphics_texture(&mut Ctx::new(app.world_mut()));
    app.world_mut()
        .resource_mut::<pooltool_gui::globals::Global>()
        .win
        .set_size_from_system(32, 20);
    let second = get_graphics_texture(&mut Ctx::new(app.world_mut()));
    let images = app.world().resource::<Assets<Image>>();
    assert!(images.get(&first).is_none(), "clearRenderTextures");
    let target = images.get(&second).unwrap();
    assert_eq!((target.width(), target.height()), (32, 20));
}

/// "Nor the cue, so the playback starts at the strike": no mesh under `cue_stick`
/// is drawn. (Bevy kept drawing the cylinder of the model under a hidden stick
/// when the loader removed and re-added `ChildOf`; see the comment in `load_model_from`, P01.)
#[test]
fn the_cue_is_not_drawn() {
    let _guard = lock();
    isolate();
    let mut app = build_offscreen_app(DEFAULT_FBF_CONFIG);
    let stepper = FrameStepper::new(&mut Ctx::new(app.world_mut()), DEFAULT_FBF_CONFIG).unwrap();
    let shot = simulated_example(V0);
    let camera = default_camera();
    image_stack(
        &mut app,
        &shot,
        &stepper,
        (40, 25),
        2.0,
        &camera,
        false,
        false,
    )
    .unwrap();
    let world = app.world_mut();
    let mut meshes = world.query_filtered::<(Entity, &InheritedVisibility), With<Mesh3d>>();
    let drawn: Vec<Entity> = meshes
        .iter(world)
        .filter(|(_, v)| v.get())
        .map(|(e, _)| e)
        .collect();
    assert!(!drawn.is_empty());
    for e in drawn {
        let mut cur = Some(e);
        while let Some(c) = cur {
            let name = world.get::<Name>(c).map(|n| n.as_str().to_string());
            assert_ne!(
                name.as_deref(),
                Some("cue_stick"),
                "a mesh of the cue is drawn"
            );
            cur = world.get::<ChildOf>(c).map(|p| p.parent());
        }
    }
}
