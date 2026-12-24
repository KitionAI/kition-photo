//! Filter › Render › Flame…, Picture Frame… and Tree…: procedural renderers
//! (`kition_photo_algo::render2`). They draw onto the active pixel layer (or a
//! new layer with `newLayer: true`, or when the active layer has no pixels),
//! inside the selection, in any colour mode and depth, as one undo step.
//! Results report what was drawn (`layer`, `bounds`, `primitives`) so agents
//! can verify them without screenshots.

use kition_photo_algo::render2::{self, FlameSpec, FrameSpec, Prim, TreeSpec};
use kition_photo_doc::{Layer, LayerContent, LayerId};
use kition_photo_geom::Rect;
use kition_photo_raster::Surface;
use serde_json::{Map, Value, json};

use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session};

fn bad(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: cmd.into(), msg: msg.into() }
}

/// A `kdm.Color` object → straight `[r, g, b, a]`.
fn parse_colour(v: &Value) -> Option<[f32; 4]> {
    v.is_object().then(|| serde_json::from_value::<kition_photo_color::Color>(v.clone()).ok().map(|c| crate::color_arg::rgba(&c))).flatten()
}

/// Params as an object with the named colour keys normalized to arrays (invalid ones dropped).
fn normalized(p: &Value, colours: &[&str]) -> Map<String, Value> {
    let mut m = p.as_object().cloned().unwrap_or_default();
    m.remove("layer");
    m.remove("newLayer");
    m.remove("path");
    for k in colours {
        if let Some(v) = m.remove(*k)
            && let Some(c) = parse_colour(&v)
        {
            m.insert((*k).to_string(), json!(c));
        }
    }
    m
}

fn spec_from<T: serde::de::DeserializeOwned>(m: Map<String, Value>) -> Result<T> {
    serde_json::from_value(Value::Object(m)).map_err(|e| EngineError::Other(format!("invalid parameters: {e}")))
}

/// Accepts a 1-based number or a name for an enumerated option; an unknown name is refused,
/// naming `k` and the names it takes.
fn index_param(cmd: &str, m: &mut Map<String, Value>, k: &str, names: &[&str]) -> Result<()> {
    if let Some(Value::String(n)) = m.get(k) {
        let key = |s: &str| s.to_ascii_lowercase().replace([' ', '-', '_'], "");
        let i = names.iter().position(|s| key(s) == key(n)).ok_or_else(|| EngineError::BadParams {
            cmd: cmd.into(),
            msg: format!("`{k}`: got \"{n}\"; write one of {} (or 1..={})", names.join(", "), names.len()),
        })?;
        m.insert(k.to_string(), json!(i + 1));
    }
    Ok(())
}

/// Polylines in document pixels.
type Polylines = Vec<Vec<(f32, f32)>>;

/// Flattened polylines of the path Flame follows: `path` (a saved path's name, `"work"`, SVG path
/// data such as `"M 20 110 L 20 20"`, or a path object as `path.set` takes it), else the work path,
/// else the first saved path. `Ok(None)` when no path was given and the document has none; a
/// `path` that names no saved path and is not path data is an error.
fn flame_paths(s: &Session, p: &Value) -> Result<Option<Polylines>> {
    const CMD: &str = "filter.render.flame";
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let parsed;
    let path = match p.get("path") {
        None | Some(Value::Null) => doc.work_path.as_ref().or_else(|| doc.paths.first().map(|sp| &sp.path)),
        Some(Value::String(n)) if n.trim().is_empty() || n.eq_ignore_ascii_case("work") => {
            doc.work_path.as_ref().or_else(|| doc.paths.first().map(|sp| &sp.path))
        }
        Some(Value::String(n)) => match doc.paths.iter().find(|sp| sp.name == *n) {
            Some(sp) => Some(&sp.path),
            None if n.trim_start().starts_with(['M', 'm']) => {
                parsed = kition_photo_vector::parse_svg_path(n).map_err(|e| bad(CMD, format!("`path` is not valid SVG path data: {e}")))?;
                Some(&parsed)
            }
            None => {
                let names: Vec<&str> = doc.paths.iter().map(|sp| sp.name.as_str()).collect();
                let saved =
                    if names.is_empty() { "the document has no saved paths".to_string() } else { format!("saved paths: {}", names.join(", ")) };
                return Err(bad(CMD, format!("no saved path is named `{n}` ({saved}), and it is not SVG path data (\"M x y L x y …\")")));
            }
        },
        Some(v @ Value::Object(_)) => {
            parsed = crate::vector_cmds::parse_path(v).map_err(|e| bad(CMD, format!("`path`: {e}")))?;
            Some(&parsed)
        }
        Some(_) => return Err(bad(CMD, "`path` must be a saved path's name, \"work\", SVG path data or a path object")),
    };
    let Some(path) = path else { return Ok(None) };
    let polys: Vec<Vec<(f32, f32)>> = kition_photo_vector::flatten_path(path, 0.5)
        .into_iter()
        .map(|pl| {
            let mut v: Vec<(f32, f32)> = pl.pts.iter().map(|&(x, y)| (x as f32, y as f32)).collect();
            if pl.closed
                && let Some(&f) = v.first()
            {
                v.push(f);
            }
            v
        })
        .filter(|v| !v.is_empty())
        .collect();
    Ok((!polys.is_empty()).then_some(polys))
}

/// Draws `prims` onto the target layer as one undo step.
fn draw(s: &mut Session, label: &str, p: &Value, prims: Vec<Prim>, extra: Value) -> Result<Value> {
    let want_new = p.get("newLayer").and_then(Value::as_bool).unwrap_or(false);
    let target = p.get("layer").and_then(Value::as_u64).map(LayerId);
    let count = prims.len();
    let (layer, created, used) = s.edit(label, |doc, active| {
        let id = target.or(*active);
        let raster = id.and_then(|i| doc.layer(i)).is_some_and(|l| matches!(l.content, LayerContent::Raster(_)));
        let (id, created) = if want_new || !raster {
            let l = Layer::new(label.trim_end_matches('…'), LayerContent::Raster(Surface::new(doc.pixel_format())));
            let nid = doc.insert_new(*active, l);
            *active = Some(nid);
            (nid, true)
        } else {
            (id.ok_or(EngineError::Other("no active layer".into()))?, false)
        };
        let selection = doc.selection.clone();
        let mut clip = doc.bounds();
        if let Some(sel) = &selection {
            clip = clip.intersect(&sel.content_bounds());
        }
        let surf = crate::commands::paint_surface(doc, id, &Value::Null)?;
        let touched = render2::composite(surf, &prims, clip, selection.as_ref());
        surf.prune();
        // The pixels drawn: the touched area is padded for antialiasing.
        let used = if touched.is_empty() { touched } else { surf.content_bounds().intersect(&touched) };
        Ok((id, created, used))
    })?;
    let mut r = json!({
        "layer": layer.0,
        "newLayer": created,
        "area": if used.is_empty() { Value::Null } else { crate::inspect::area(used) },
        "primitives": count,
    });
    if let (Value::Object(m), Value::Object(e)) = (&mut r, extra) {
        m.extend(e);
    }
    Ok(crate::inspect::without_nulls(r))
}

fn canvas(s: &Session) -> Result<Rect> {
    Ok(s.active().ok_or(EngineError::NoDocument)?.doc.bounds())
}

fn run_flame(s: &mut Session, p: &Value) -> Result<Value> {
    let mut m = normalized(p, &["color"]);
    if !m.get("useCustomColor").and_then(Value::as_bool).unwrap_or(m.contains_key("color")) {
        m.remove("color");
    }
    m.remove("useCustomColor");
    if let Some(Value::Number(q)) = m.get("quality").cloned() {
        m.insert("quality".into(), json!(q.as_f64().unwrap_or(2.0).clamp(0.0, 4.0) as u32));
    } else if let Some(Value::String(q)) = m.get("quality").cloned() {
        let i = ["draft", "low", "medium", "high", "fine"].iter().position(|n| *n == q).unwrap_or(2);
        m.insert("quality".into(), json!(i));
    }
    let spec: FlameSpec = spec_from(m)?;
    let found = flame_paths(s, p)?;
    let used_path = found.is_some();
    let paths = found.unwrap_or_else(|| {
        let c = canvas(s).unwrap_or(Rect::new(0, 0, 1, 1));
        if spec.flame_type == render2::FlameType::CandleLight {
            vec![vec![(c.x0 as f32 + c.width() as f32 * 0.5, c.y0 as f32 + c.height() as f32 * 0.75)]]
        } else {
            vec![render2::default_flame_path(c)]
        }
    });
    let out = render2::flame_limited(&spec, &paths, render2::MAX_FLAME_PRIMITIVES);
    let mut extra = json!({
        "usedPath": used_path,
        "flames": out.flames,
        "flamesRequested": out.flames + out.skipped,
        "truncated": out.skipped > 0,
    });
    if out.skipped > 0 {
        extra["note"] = json!(format!(
            "drew {} of {} flames: the rest would pass the limit of {} primitives ({} flames); use a larger interval, fewer flameLines or a lower quality",
            out.flames,
            out.flames + out.skipped,
            render2::MAX_FLAME_PRIMITIVES,
            render2::MAX_FLAMES
        ));
    }
    draw(s, "Flame…", p, out.prims, extra)
}

fn run_tree(s: &mut Session, p: &Value) -> Result<Value> {
    let mut m = normalized(p, &["leavesColor", "branchesColor"]);
    index_param("filter.render.tree", &mut m, "baseTreeType", &render2::tree_type_names())?;
    if m.contains_key("leavesColor") && !m.contains_key("defaultLeaves") {
        m.insert("defaultLeaves".into(), json!(false));
    }
    if m.contains_key("branchesColor") && !m.contains_key("customBranchColor") {
        m.insert("customBranchColor".into(), json!(true));
    }
    let spec: TreeSpec = spec_from(m)?;
    let prims = render2::tree(&spec, canvas(s)?);
    let name = render2::tree_type_names()[(spec.base_tree_type.clamp(1, 34) - 1) as usize];
    draw(s, "Tree…", p, prims, json!({ "treeType": name }))
}

fn run_frame(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "filter.render.pictureFrame";
    let mut m = normalized(p, &["vineColor", "flowerColor", "leafColor"]);
    // `frameStyle` is a word; the spec numbers the styles from 1.
    m.remove("frame");
    match m.remove("frameStyle") {
        None => {}
        Some(Value::String(n)) => {
            let i = render2::FRAME_STYLES.iter().position(|s| *s == n).ok_or_else(|| EngineError::BadParams {
                cmd: CMD.into(),
                msg: format!("`frameStyle`: got \"{n}\"; write one of {}", render2::FRAME_STYLES.join(", ")),
            })?;
            m.insert("frame".into(), json!(i + 1));
        }
        Some(v) => {
            return Err(EngineError::BadParams {
                cmd: CMD.into(),
                msg: format!("`frameStyle`: got {v}; write one of {}", render2::FRAME_STYLES.join(", ")),
            });
        }
    }
    let spec: FrameSpec = spec_from(m)?;
    let prims = render2::picture_frame(&spec, canvas(s)?);
    let name = render2::FRAME_STYLES[(spec.frame.clamp(1, render2::FRAME_STYLES.len() as u32) - 1) as usize];
    draw(s, "Picture Frame…", p, prims, json!({ "frameStyle": name }))
}

fn has_doc(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "no document open".into())
}

/// The Render commands of this module.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "filter.render.flame",
            label: "Flame…",
            menu: &["Filter", "Render"],
            shortcut: None,
            params: r##"{"flameType":"oneFlameAlongPath|multipleFlamesAlongPath|multipleFlamesPathDirections|multipleFlamesVariousLength|candleLight|multipleFlamesOneDirection","length":1..1000=150,"randomizeLength":bool,"width":1..1000=40,"angle":-180..180=0,"interval":1..1000=60,"adjustIntervalForLoops":bool=true,"useCustomColor":bool,"color":object,"turbulent":0..100=25,"jag":0..100=25,"opacity":0..1=0.75,"flameLines":1..100=20,"flameBottomAlignment":0..100=20,"flameStyle":"normal|violent|flat","flameShape":"parallel|toCenter|spread|oval|pointed","randomizeShapes":bool,"seed":u32=0,"quality":"draft|low|medium|high|fine"="medium","path":text|json,"newLayer":bool} → {layer,newLayer,area?:{x,y,width,height},primitives,usedPath,flames,flamesRequested,truncated,note?} (path: a saved path's name, "work", SVG path data ("M 20 110 L 20 20") or a path object as path.set takes it; default the work path, else the first saved path, else an arc across the lower canvas; at most 1,000,000 primitives / 100,000 flames, the rest counted in flamesRequested and truncated)"##,
            enabled: has_doc,
            run: run_flame,
            journal: true,
        },
        CommandSpec {
            id: "filter.render.pictureFrame",
            label: "Picture Frame…",
            menu: &["Filter", "Render"],
            shortcut: None,
            params: r##"{"frameStyle":"vineWithFlowers|vineWithLeaves|ivy|roses|daisies|berries|bamboo|waves|zigzag|dots|rope|scallops|doubleLine|snowflakes|stars|hearts","margin":0..30=4,"size":1..100=50,"arrangement":1..100=50,"lines":1..5=1,"thickness":1..100=30,"fade":0..100=0,"vineColor":object? (default {"rgb":"#406626"}),"flowerColor":object? (default {"rgb":"#E64D73"}),"leafColor":object? (default {"rgb":"#4D9933"}),"seed":u32=0,"newLayer":bool} → {layer,newLayer,area?:{x,y,width,height},primitives,frameStyle}"##,
            enabled: has_doc,
            run: run_frame,
            journal: true,
        },
        CommandSpec {
            id: "filter.render.tree",
            label: "Tree…",
            menu: &["Filter", "Render"],
            shortcut: None,
            params: r##"{"baseTreeType":1..34=1,"lightDirection":1..5=3,"leavesAmount":0..100=50,"leavesSize":0..2=1,"branchesHeight":0.5..3=1,"branchesThickness":0.5..2=1,"defaultLeaves":bool=true,"leavesColor":object? (default {"rgb":"#3D8529"}),"customBranchColor":bool,"branchesColor":object? (default {"rgb":"#5C4029"}),"flatShading":bool,"seed":u32=0,"x":0..1=0.5,"y":0..1=0.95,"size":0.05..2=0.8,"newLayer":bool} → {layer,newLayer,area?:{x,y,width,height},primitives,treeType}"##,
            enabled: has_doc,
            run: run_tree,
            journal: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(depth: u64) -> Session {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 160, "height": 120, "bitDepth": depth})).unwrap();
        assert_eq!(Some(s.active().unwrap().doc.depth), crate::document_preset_cmds::sample_type(depth));
        s.execute("layer.new.layer", json!({})).unwrap();
        s
    }

    fn pixels(s: &Session) -> Vec<f32> {
        let d = s.active().unwrap();
        d.doc.layer(d.active_layer.unwrap()).unwrap().surface().unwrap().read_region(Rect::new(0, 0, 160, 120))
    }

    fn opaque(s: &Session) -> usize {
        pixels(s).as_chunks::<4>().0.iter().filter(|p| p[3] > 0.05).count()
    }

    #[test]
    fn each_renderer_draws_undoes_and_is_seeded_at_every_depth() {
        for depth in [8, 16, 32] {
            for (id, p) in [
                ("filter.render.flame", json!({})),
                ("filter.render.tree", json!({"baseTreeType": 7})),
                ("filter.render.pictureFrame", json!({"frameStyle": "roses"})),
            ] {
                let mut s = session(depth);
                let r = s.execute(id, p.clone()).unwrap_or_else(|e| panic!("{id}@{depth}: {e}"));
                assert!(r["primitives"].as_u64().unwrap() > 0, "{id}");
                assert!(r["area"].is_object(), "{id}@{depth}: {r}");
                let n = opaque(&s);
                assert!(n > 50, "{id}@{depth} drew {n} px");
                let first = pixels(&s);
                s.execute("edit.undo", json!({})).unwrap();
                assert_eq!(opaque(&s), 0, "{id} undo");
                s.execute(id, p.clone()).unwrap();
                assert_eq!(pixels(&s), first, "{id} deterministic");
                s.execute("edit.undo", json!({})).unwrap();
                let mut q = p.clone();
                q["seed"] = json!(5);
                s.execute(id, q).unwrap();
                assert_ne!(pixels(&s), first, "{id} seed changes the result");
            }
        }
    }

    #[test]
    fn flame_follows_the_work_path() {
        let mut s = session(8);
        let r = s.execute("filter.render.flame", json!({})).unwrap();
        assert_eq!(r["usedPath"], json!(false));
        s.execute("edit.undo", json!({})).unwrap();
        // A vertical line path on the left edge: the flame stays near it.
        s.edit("path", |doc, _| {
            let mut sub = kition_photo_doc::Subpath::default();
            for (x, y) in [(20.0, 110.0), (20.0, 20.0)] {
                sub.knots.push(kition_photo_doc::Knot::corner(x, y));
            }
            doc.work_path = Some(kition_photo_doc::Path { subpaths: vec![sub], ..Default::default() });
            Ok(())
        })
        .unwrap();
        let r = s.execute("filter.render.flame", json!({"width": 16, "length": 60})).unwrap();
        assert_eq!(r["usedPath"], json!(true));
        let b: Vec<i64> = ["x", "y", "width", "height"].iter().map(|k| r["area"][*k].as_i64().unwrap()).collect();
        assert!(b[0] < 20 && b[2] < 60, "flame bounds {b:?} hug the path at x=20");
    }

    #[test]
    fn selection_limits_and_new_layer() {
        let mut s = session(8);
        s.execute("select.rect", json!({"x": 0, "y": 0, "width": 80, "height": 120})).unwrap();
        let r = s.execute("filter.render.tree", json!({"newLayer": true, "baseTreeType": 1, "leavesAmount": 100})).unwrap();
        assert_eq!(r["newLayer"], json!(true));
        let px = pixels(&s);
        let right = px.as_chunks::<4>().0.iter().enumerate().filter(|(i, p)| i % 160 >= 81 && p[3] > 0.0).count();
        assert_eq!(right, 0, "nothing drawn outside the selection");
        assert!(opaque(&s) > 50);
    }

    #[test]
    fn works_in_cmyk_and_gray() {
        for mode in ["cmyk", "grayscale", "lab"] {
            let mut s = Session::new();
            s.execute("file.new", json!({"width": 96, "height": 96, "mode": mode})).unwrap();
            let r = s
                .execute("filter.render.pictureFrame", json!({"frameStyle": "doubleLine", "newLayer": true}))
                .unwrap_or_else(|e| panic!("{mode}: {e}"));
            assert!(r["area"].is_object(), "{mode}");
        }
    }

    /// `cargo test --release -p kition-photo-engine render_cmds::tests::bench_24mp -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_24mp() {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 6000, "height": 4000})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        for (id, p) in [
            ("filter.render.flame", json!({"flameType": "multipleFlamesAlongPath", "length": 600, "width": 160, "interval": 120})),
            ("filter.render.flame", json!({"length": 1500, "width": 400, "flameLines": 100, "quality": "fine"})),
            ("filter.render.tree", json!({"baseTreeType": 1, "leavesAmount": 100})),
            ("filter.render.tree", json!({"baseTreeType": 6, "leavesAmount": 100})),
            ("filter.render.pictureFrame", json!({"frameStyle": "vineWithFlowers"})),
        ] {
            let t = std::time::Instant::now();
            let r = s.execute(id, p).unwrap();
            println!("{id}: {:?} ({} prims)", t.elapsed(), r["primitives"]);
        }
    }
}
