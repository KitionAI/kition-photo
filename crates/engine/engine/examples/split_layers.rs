//! Runs Split into Layers on a picture and writes what it made: the layered PSD, the composite and
//! one PNG per layer (each layer alone, masks applied), with the command's answer and timing.
//! `cargo run --release -p kition-photo-engine --example split_layers -- <picture> <out dir> ['<params JSON>']`
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use kition_photo_engine::Session;
use kition_photo_engine::doc::{Document, Layer};
use serde_json::{Value, json};

fn solo(doc: &Document, keep: u64) -> Document {
    fn walk(list: &mut [Layer], keep: u64) -> bool {
        let mut any = false;
        for l in list.iter_mut() {
            let inner = l.children_mut().map(|c| walk(c, keep)).unwrap_or(false);
            let me = l.id.0 == keep;
            l.visible = me || inner;
            any |= l.visible;
        }
        any
    }
    let mut d = doc.clone();
    walk(&mut d.layers, keep);
    d
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let picture = args.next().ok_or("usage: split_layers <picture> <out dir> [params JSON]")?;
    let out = args.next().ok_or("usage: split_layers <picture> <out dir> [params JSON]")?;
    let params: Value = match args.next() {
        Some(p) => serde_json::from_str(&p).map_err(|e| e.to_string())?,
        None => json!({}),
    };
    let out = Path::new(&out);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut s = Session::new();
    if let Some(size) = picture.strip_prefix("fixture:") {
        // The synthetic cel-shaded scene of the layer split's tests, `fixture:<w>x<h>`.
        let (w, h) = size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).ok_or("fixture:<w>x<h>")?;
        let scene = kition_photo_algo::layer_split::fixture::scene(w, h);
        s.execute("file.new", json!({"width": w, "height": h, "name": "Scene"})).map_err(|e| e.to_string())?;
        s.edit("paint", |doc, _| {
            let surf = doc.layers[0].surface_mut().ok_or(kition_photo_engine::EngineError::Other("no pixels".into()))?;
            let n = surf.channels();
            let data: Vec<f32> = scene.img.px.iter().flat_map(|p| [p[0], p[1], p[2], 1.0].into_iter().take(n)).collect();
            surf.write_region(kition_photo_geom::Rect::new(0, 0, w as i32, h as i32), &data);
            Ok(())
        })
        .map_err(|e| e.to_string())?;
        println!("figure rect {:?}", scene.figure_rect);
    } else {
        let bytes = std::fs::read(&picture).map_err(|e| e.to_string())?;
        let name = Path::new(&picture).file_name().and_then(|n| n.to_str()).unwrap_or("picture.png").to_owned();
        kition_photo_engine::file_cmds::open_bytes_as(&mut s, &name, &bytes, None, None).map_err(|e| e.to_string())?;
    }
    let t = Instant::now();
    let answer = s.execute("image.splitLayers", params).map_err(|e| e.to_string())?;
    let secs = t.elapsed().as_secs_f32();
    let text = serde_json::to_string(&answer).map_err(|e| e.to_string())?;
    println!("{secs:.1} s, {} bytes: {text}", text.len());
    std::fs::write(out.join("answer.json"), serde_json::to_vec_pretty(&answer).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let doc: Arc<Document> = s.active().ok_or("no document")?.doc.clone();
    let opts = kition_photo_io::ExportOptions::default();
    let save = |d: &Document, file: &str| -> Result<(), String> {
        let r = kition_photo_io::export(d, file, &opts).map_err(|e| e.to_string())?;
        std::fs::write(out.join(file), r.bytes).map_err(|e| e.to_string())
    };
    save(&doc, "split.psd")?;
    save(&doc, "composite.png")?;
    let mut ids: Vec<(u64, String)> = Vec::new();
    for (_, _, l) in doc.walk() {
        if !l.is_group() {
            ids.push((l.id.0, l.name.clone()));
        }
    }
    for (id, lname) in ids {
        let file = format!("layer-{id}-{}.png", lname.replace([' ', '/'], "_"));
        save(&solo(&doc, id), &file)?;
    }
    Ok(())
}
