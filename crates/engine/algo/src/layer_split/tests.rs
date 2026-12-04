//! Synthetic cel-shaded fixtures for the layer split ([`super::fixture`]).

use kition_photo_raster::Interrupt;

use super::fixture::scene;
use super::*;

fn hinted(s: &fixture::Scene) -> Options {
    Options { hints: vec![Hint { name: Some("Figure".into()), rect: s.figure_rect, ..Hint::default() }], ..Options::default() }
}

fn run(s: &fixture::Scene, opts: &Options) -> Split {
    split(&s.img, opts, &Interrupt::NONE).expect("not cancelled")
}

#[test]
fn the_matte_follows_the_drawn_outline() {
    let s = scene(240, 300);
    let out = run(&s, &hinted(&s));
    assert_eq!(out.subjects.len(), 1);
    let sub = &out.subjects[0];
    assert_eq!(sub.name, "Figure");
    let (w, h) = (s.img.w, s.img.h);
    let (mut inter, mut union, mut outline, mut outline_in) = (0usize, 0usize, 0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            let truth = s.figure[y * w + x];
            let got = sub.matte.at(x as i32, y as i32) >= 0.5;
            inter += (truth && got) as usize;
            union += (truth || got) as usize;
            // Outline pixels: figure pixels with a non-figure 4-neighbour.
            let edge = truth
                && [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h || !s.figure[ny as usize * w + nx as usize]
                });
            if edge {
                outline += 1;
                outline_in += (sub.matte.at(x as i32, y as i32) >= 0.3) as usize;
            }
        }
    }
    let iou = inter as f32 / union as f32;
    assert!(iou > 0.95, "IoU {iou}");
    assert!(outline_in as f32 / outline as f32 > 0.9, "outline kept {outline_in}/{outline}");
    assert!(sub.quality.halo < quality::HALO_LIMIT, "halo {}", sub.quality.halo);
    assert!(sub.quality.uncertain < quality::UNCERTAIN_LIMIT, "uncertain {}", sub.quality.uncertain);
}

#[test]
fn embers_become_their_own_layer_and_windows_stay() {
    let s = scene(240, 300);
    let out = run(&s, &hinted(&s));
    let o = out.overlay.as_ref().expect("an overlay");
    assert_eq!(o.name, "Embers");
    assert!(o.marks >= s.embers.len() * 3 / 4 && o.marks <= s.embers.len() + 2, "{} marks for {} embers", o.marks, s.embers.len());
    let bw = o.bbox.width() as i32;
    let alpha = |x: i32, y: i32| if o.bbox.contains(x, y) { o.rgba[((y - o.bbox.y0) * bw + x - o.bbox.x0) as usize][3] } else { 0.0 };
    let found = s.embers.iter().filter(|(x, y)| alpha(*x, *y) > 0.8).count();
    assert!(found * 4 >= s.embers.len() * 3, "{found} of {} embers lifted", s.embers.len());
    // No lit window pane is lifted.
    let (w, h) = (s.img.w, s.img.h);
    let lifted_windows = (0..w * h).filter(|i| {
        let p = s.background.px[*i];
        p == [0.93, 0.76, 0.36] && alpha((i % w) as i32, (i / w) as i32) > 0.5
    });
    assert_eq!(lifted_windows.count(), 0);
    // The plate under the embers is the background again.
    for &(x, y) in &s.embers {
        let (a, b) = (out.plate[y as usize * w + x as usize], s.background.px[y as usize * w + x as usize]);
        let d = (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0f32, f32::max);
        assert!(d < 0.2, "plate at ember ({x}, {y}) differs by {d}");
    }
}

#[test]
fn sky_background_and_foreground_follow_the_roof_and_the_ground() {
    let s = scene(240, 300);
    let out = run(&s, &hinted(&s));
    let bands: Vec<Band> = out.strata.iter().map(|st| st.band).collect();
    assert_eq!(bands, vec![Band::Sky, Band::Background, Band::Foreground]);
    let (w, h) = (s.img.w, s.img.h);
    let sky = &out.strata[0].mask;
    let fg = &out.strata[2].mask;
    let mut wrong = 0usize;
    let mut total = 0usize;
    for y in 0..h {
        for x in 0..w {
            if s.figure[y * w + x] {
                continue;
            }
            // Away from the boundaries by a few pixels.
            let near = |line: usize| (y as i32 - line as i32).abs() <= 3;
            if near(s.roof[x]) || near(s.ground) {
                continue;
            }
            total += 1;
            let is_sky = sky[y * w + x] > 0.5 && fg[y * w + x] < 0.5;
            let is_fg = fg[y * w + x] > 0.5;
            wrong += (is_sky != (y < s.roof[x]) || is_fg != (y >= s.ground)) as usize;
        }
    }
    assert!((wrong as f32) < 0.02 * total as f32, "{wrong} of {total} pixels in the wrong band");
    // Behind the figure the roof step continues as a straight line.
    assert!(out.strata[1].name == "Buildings", "the facade is built: {}", out.strata[1].name);
}

#[test]
fn the_fill_continues_the_facade_behind_the_figure() {
    let s = scene(240, 300);
    let out = run(&s, &hinted(&s));
    let w = s.img.w;
    let (mut err, mut n) = (0.0f32, 0usize);
    let mut windows_truth = 0usize;
    let mut windows_found = 0usize;
    for (i, f) in s.figure.iter().enumerate() {
        if !*f {
            continue;
        }
        let (a, b) = (out.plate[i], s.background.px[i]);
        err += (0..3).map(|c| (a[c] - b[c]).abs()).sum::<f32>() / 3.0;
        n += 1;
        let y = i / w;
        if y >= s.roof[i % w] + 4 && y < s.ground {
            let lit = |p: [f32; 3]| p[0] > 0.8 && p[1] > 0.6;
            windows_truth += lit(b) as usize;
            windows_found += (lit(a) && lit(b)) as usize;
        }
    }
    let mean = err / n as f32;
    assert!(mean < 0.12, "mean fill error {mean}");
    eprintln!("fill error {mean}, windows {windows_found} of {windows_truth}");
    // Window panes reappear where the facade's grid puts them.
    assert!(windows_found * 2 >= windows_truth, "{windows_found} of {windows_truth} window pixels restored");
    assert!(out.fill.seam < quality::SEAM_LIMIT, "seam {}", out.fill.seam);
}

#[test]
fn the_stack_composites_back_to_the_input() {
    let s = scene(200, 250);
    let out = run(&s, &hinted(&s));
    assert!(out.composite_error < 0.01, "{}", out.composite_error);
}

#[test]
fn without_hints_the_salient_figure_is_found() {
    let s = scene(200, 250);
    let out = run(&s, &Options::default());
    assert!(!out.subjects.is_empty());
    let sub = &out.subjects[0];
    let w = s.img.w;
    let covered = s.figure.iter().enumerate().filter(|(i, f)| **f && sub.matte.at((i % w) as i32, (i / w) as i32) >= 0.5).count();
    let total = s.figure.iter().filter(|f| **f).count();
    assert!(covered * 10 >= total * 7, "{covered} of {total} figure pixels");
}

#[test]
fn quality_scores_flag_a_fringe_and_a_washed_out_matte() {
    // A solid disc on grey whose matte is grown by three pixels: the rim shows the background.
    let (w, h) = (80usize, 80usize);
    let inside = |x: usize, y: usize, r: f32| (x as f32 + 0.5 - 40.0).hypot(y as f32 + 0.5 - 40.0) <= r;
    let colour: Vec<[f32; 3]> = (0..w * h).map(|i| if inside(i % w, i / w, 20.0) { [0.9, 0.2, 0.2] } else { [0.3, 0.3, 0.3] }).collect();
    let behind = vec![[0.3f32, 0.3, 0.3]; w * h];
    let clean: Vec<f32> = (0..w * h).map(|i| if inside(i % w, i / w, 20.0) { 1.0 } else { 0.0 }).collect();
    let grown: Vec<f32> = (0..w * h).map(|i| if inside(i % w, i / w, 23.0) { 1.0 } else { 0.0 }).collect();
    let soft: Vec<f32> = clean.iter().map(|a| a * 0.5).collect();
    assert!(quality::scores(&clean, &colour, &behind, w, h).halo < 0.05);
    assert!(quality::scores(&grown, &colour, &behind, w, h).halo > quality::HALO_LIMIT);
    assert!(quality::scores(&soft, &colour, &behind, w, h).uncertain > quality::UNCERTAIN_LIMIT);
    // A brightened patch is a seam; the untouched picture is not.
    let plate: Vec<[f32; 3]> = (0..w * h).map(|i| if inside(i % w, i / w, 20.0) { [0.7, 0.7, 0.7] } else { [0.3, 0.3, 0.3] }).collect();
    let filled: Vec<bool> = (0..w * h).map(|i| inside(i % w, i / w, 20.0)).collect();
    assert!(quality::seam(&plate, &filled, w, h) > quality::SEAM_LIMIT);
    assert!(quality::seam(&behind, &filled, w, h) < 0.05);
}

#[test]
fn cancelling_stops_the_split() {
    let s = scene(160, 200);
    let cancel = || true;
    let progress = |_: f32| {};
    assert!(split(&s.img, &Options::default(), &Interrupt::new(&cancel, &progress)).is_err());
}
