use std::collections::HashMap;
use std::fmt::Write;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use serde_json::Value;

const LINK_COPIED: &str = include_str!("../assets/anim/link_copied.json");
const FIRST: f32 = 30.;
const LAST: f32 = 120.;
const MAX_PIXELS: u32 = 256;
const VIEW: f32 = 400.;
const MAX_FRAMES: usize = 240;
const MAX_DEPTH: usize = 8;

pub const SPAN: f32 = VIEW / 255. * 1.15;
pub const DURATION: Duration = Duration::from_millis(1500);

type Matrix = [f32; 6];

const IDENTITY: Matrix = [1., 0., 0., 1., 0., 0.];

type Frames = Arc<Vec<Arc<RenderImage>>>;

static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);

pub fn set_scale(scale: f32) {
    if scale.is_finite() && scale > 0. {
        SCALE.store(scale.to_bits(), Ordering::Relaxed);
    }
}

pub fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

pub fn link_copied(side: f32) -> Frames {
    static CACHE: OnceLock<Mutex<HashMap<u32, Frames>>> = OnceLock::new();
    let pixels = ((side * scale()).round() as u32).clamp(8, MAX_PIXELS);
    let cache = CACHE.get_or_init(Default::default);
    if let Some(frames) = cache.lock().ok().and_then(|map| map.get(&pixels).cloned()) {
        return frames;
    }
    let frames: Frames = Arc::new(render(LINK_COPIED, FIRST, LAST, pixels).unwrap_or_default());
    if let Ok(mut map) = cache.lock() {
        map.insert(pixels, frames.clone());
    }
    frames
}

pub fn warm(sizes: &'static [f32]) {
    std::thread::spawn(move || {
        for size in sizes {
            link_copied(size * SPAN);
        }
    });
}

fn render(source: &str, first: f32, last: f32, pixels: u32) -> Option<Vec<Arc<RenderImage>>> {
    let root: Value = serde_json::from_str(source).ok()?;
    let width = number(&root["w"])?;
    let height = number(&root["h"])?;
    let assets: HashMap<&str, &Vec<Value>> = root["assets"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|asset| Some((asset["id"].as_str()?, asset["layers"].as_array()?)))
                .collect()
        })
        .unwrap_or_default();
    let layers = root["layers"].as_array()?;
    let count = ((last - first).max(1.) as usize + 1).min(MAX_FRAMES);
    let options = resvg::usvg::Options::default();
    let mut frames = Vec::with_capacity(count);
    for index in 0..count {
        let frame = first + index as f32;
        let mut svg = String::new();
        let _ = write!(
            svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{pixels}" height="{pixels}" viewBox="{} {} {VIEW} {VIEW}">"#,
            width / 2. - VIEW / 2.,
            height / 2. - VIEW / 2.,
        );
        draw_layers(layers, frame, &assets, 0, &mut svg);
        svg.push_str("</svg>");
        let tree = resvg::usvg::Tree::from_str(&svg, &options).ok()?;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(pixels, pixels)?;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::default(),
            &mut pixmap.as_mut(),
        );
        let mut bytes = Vec::with_capacity((pixels * pixels * 4) as usize);
        for pixel in pixmap.pixels() {
            let color = pixel.demultiply();
            bytes.extend_from_slice(&[color.blue(), color.green(), color.red(), color.alpha()]);
        }
        let image = RgbaImage::from_raw(pixels, pixels, bytes)?;
        frames.push(Arc::new(RenderImage::new(vec![Frame::new(image)])));
    }
    Some(frames)
}

fn draw_layers(
    layers: &[Value],
    frame: f32,
    assets: &HashMap<&str, &Vec<Value>>,
    depth: usize,
    out: &mut String,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for layer in layers.iter().rev() {
        let start = number(&layer["ip"]).unwrap_or(f32::MIN);
        let end = number(&layer["op"]).unwrap_or(f32::MAX);
        if frame < start || frame >= end {
            continue;
        }
        let mut matrix = layer_matrix(&layer["ks"], frame);
        let mut parent = layer["parent"].as_i64();
        let mut hops = 0;
        while let Some(index) = parent
            && hops < MAX_DEPTH
        {
            let Some(owner) = layers
                .iter()
                .find(|item| item["ind"].as_i64() == Some(index))
            else {
                break;
            };
            matrix = multiply(&layer_matrix(&owner["ks"], frame), &matrix);
            parent = owner["parent"].as_i64();
            hops += 1;
        }
        let opacity = value(&layer["ks"]["o"], frame)
            .first()
            .copied()
            .unwrap_or(100.)
            / 100.;
        open_group(&matrix, opacity, out);
        match layer["ty"].as_i64() {
            Some(0) => {
                if let Some(inner) = layer["refId"].as_str().and_then(|id| assets.get(id)) {
                    let offset = number(&layer["st"]).unwrap_or(0.);
                    draw_layers(inner, frame - offset, assets, depth + 1, out);
                }
            }
            Some(4) => {
                if let Some(items) = layer["shapes"].as_array() {
                    draw_items(items, frame, depth, out);
                }
            }
            _ => {}
        }
        out.push_str("</g>");
    }
}

fn draw_items(items: &[Value], frame: f32, depth: usize, out: &mut String) {
    if depth > MAX_DEPTH {
        return;
    }
    let mut paths = String::new();
    let mut parts: Vec<String> = Vec::new();
    for item in items {
        match item["ty"].as_str() {
            Some("sh") => {
                if let Some(shape) = shape(&item["ks"], frame) {
                    path_data(&shape, &mut paths);
                }
            }
            Some("gr") => {
                let mut nested = String::new();
                if let Some(inner) = item["it"].as_array() {
                    let transform = inner.iter().find(|entry| entry["ty"] == "tr");
                    let (matrix, opacity) = transform.map_or((IDENTITY, 1.), |entry| {
                        (
                            layer_matrix(entry, frame),
                            value(&entry["o"], frame).first().copied().unwrap_or(100.) / 100.,
                        )
                    });
                    open_group(&matrix, opacity, &mut nested);
                    draw_items(inner, frame, depth + 1, &mut nested);
                    nested.push_str("</g>");
                }
                parts.push(nested);
            }
            Some("fl") => {
                if paths.is_empty() {
                    continue;
                }
                let rule = if item["r"].as_i64() == Some(2) {
                    "evenodd"
                } else {
                    "nonzero"
                };
                let mut part = String::new();
                let _ = write!(
                    part,
                    r#"<path d="{paths}" fill="{}" fill-opacity="{}" fill-rule="{rule}"/>"#,
                    color(&item["c"], frame),
                    opacity(&item["o"], frame),
                );
                parts.push(part);
            }
            Some("st") => {
                let width = value(&item["w"], frame).first().copied().unwrap_or(0.);
                if paths.is_empty() || width <= 0.01 {
                    continue;
                }
                let cap = match item["lc"].as_i64() {
                    Some(2) => "round",
                    Some(3) => "square",
                    _ => "butt",
                };
                let join = match item["lj"].as_i64() {
                    Some(2) => "round",
                    Some(3) => "bevel",
                    _ => "miter",
                };
                let mut part = String::new();
                let _ = write!(
                    part,
                    r#"<path d="{paths}" fill="none" stroke="{}" stroke-opacity="{}" stroke-width="{width}" stroke-linecap="{cap}" stroke-linejoin="{join}"/>"#,
                    color(&item["c"], frame),
                    opacity(&item["o"], frame),
                );
                parts.push(part);
            }
            _ => {}
        }
    }
    for part in parts.iter().rev() {
        out.push_str(part);
    }
}

fn open_group(matrix: &Matrix, opacity: f32, out: &mut String) {
    let _ = write!(
        out,
        r#"<g transform="matrix({} {} {} {} {} {})" opacity="{}">"#,
        matrix[0],
        matrix[1],
        matrix[2],
        matrix[3],
        matrix[4],
        matrix[5],
        opacity.clamp(0., 1.),
    );
}

fn color(property: &Value, frame: f32) -> String {
    let channels = value(property, frame);
    let channel = |index: usize| {
        (channels.get(index).copied().unwrap_or(1.).clamp(0., 1.) * 255.).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", channel(0), channel(1), channel(2))
}

fn opacity(property: &Value, frame: f32) -> f32 {
    (value(property, frame).first().copied().unwrap_or(100.) / 100.).clamp(0., 1.)
}

fn layer_matrix(transform: &Value, frame: f32) -> Matrix {
    let position = value(&transform["p"], frame);
    let anchor = value(&transform["a"], frame);
    let scale = value(&transform["s"], frame);
    let rotation = value(&transform["r"], frame)
        .first()
        .copied()
        .unwrap_or(0.)
        .to_radians();
    let at = |list: &[f32], index: usize, default: f32| list.get(index).copied().unwrap_or(default);
    let (sin, cos) = rotation.sin_cos();
    let sx = at(&scale, 0, 100.) / 100.;
    let sy = at(&scale, 1, 100.) / 100.;
    let translate = [1., 0., 0., 1., at(&position, 0, 0.), at(&position, 1, 0.)];
    let rotate = [cos, sin, -sin, cos, 0., 0.];
    let stretch = [sx, 0., 0., sy, 0., 0.];
    let back = [1., 0., 0., 1., -at(&anchor, 0, 0.), -at(&anchor, 1, 0.)];
    multiply(&multiply(&multiply(&translate, &rotate), &stretch), &back)
}

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn number(value: &Value) -> Option<f32> {
    value.as_f64().map(|number| number as f32)
}

fn numbers(value: &Value) -> Vec<f32> {
    match value {
        Value::Array(list) => list.iter().filter_map(number).collect(),
        other => number(other).into_iter().collect(),
    }
}

fn keyframes(property: &Value) -> Option<&Vec<Value>> {
    property["k"]
        .as_array()
        .filter(|list| list.first().is_some_and(|first| first.get("t").is_some()))
}

struct Segment<'a> {
    from: &'a Value,
    to: &'a Value,
    key: &'a Value,
    hold: bool,
    x: f32,
}

fn segment(keys: &[Value], frame: f32) -> Result<Segment<'_>, &Value> {
    let time = |key: &Value| number(&key["t"]).unwrap_or(0.);
    let first = &keys[0];
    if frame <= time(first) || keys.len() == 1 {
        return Err(&first["s"]);
    }
    for pair in keys.windows(2) {
        let (from, next) = (&pair[0], &pair[1]);
        if frame < time(next) {
            let to = if next.get("s").is_some() {
                &next["s"]
            } else {
                &from["e"]
            };
            let span = (time(next) - time(from)).max(f32::EPSILON);
            return Ok(Segment {
                from: &from["s"],
                to,
                key: from,
                hold: from["h"].as_i64() == Some(1),
                x: (frame - time(from)) / span,
            });
        }
    }
    let last = &keys[keys.len() - 1];
    if last.get("s").is_some() {
        Err(&last["s"])
    } else {
        Err(&keys[keys.len() - 2]["e"])
    }
}

fn eased(key: &Value, component: usize, x: f32) -> f32 {
    let pick = |value: &Value, default: f32| match value {
        Value::Array(list) => list
            .get(component)
            .or(list.last())
            .and_then(number)
            .unwrap_or(default),
        other => number(other).unwrap_or(default),
    };
    bezier(
        pick(&key["o"]["x"], 0.),
        pick(&key["o"]["y"], 0.),
        pick(&key["i"]["x"], 1.),
        pick(&key["i"]["y"], 1.),
        x,
    )
}

fn value(property: &Value, frame: f32) -> Vec<f32> {
    let Some(keys) = keyframes(property) else {
        return numbers(&property["k"]);
    };
    match segment(keys, frame) {
        Err(fixed) => numbers(fixed),
        Ok(part) => {
            let from = numbers(part.from);
            if part.hold {
                return from;
            }
            let to = numbers(part.to);
            from.iter()
                .enumerate()
                .map(|(index, start)| {
                    let end = to.get(index).copied().unwrap_or(*start);
                    start + (end - start) * eased(part.key, index, part.x)
                })
                .collect()
        }
    }
}

struct Shape {
    points: Vec<[f32; 2]>,
    ins: Vec<[f32; 2]>,
    outs: Vec<[f32; 2]>,
    closed: bool,
}

fn parse_shape(value: &Value) -> Option<Shape> {
    let value = match value {
        Value::Array(list) => list.first()?,
        other => other,
    };
    let pairs = |key: &str| -> Option<Vec<[f32; 2]>> {
        value[key]
            .as_array()?
            .iter()
            .map(|pair| Some([number(&pair[0])?, number(&pair[1])?]))
            .collect()
    };
    Some(Shape {
        points: pairs("v")?,
        ins: pairs("i")?,
        outs: pairs("o")?,
        closed: value["c"].as_bool().unwrap_or(false),
    })
}

fn shape(property: &Value, frame: f32) -> Option<Shape> {
    let Some(keys) = keyframes(property) else {
        return parse_shape(&property["k"]);
    };
    match segment(keys, frame) {
        Err(fixed) => parse_shape(fixed),
        Ok(part) => {
            let from = parse_shape(part.from)?;
            if part.hold {
                return Some(from);
            }
            let to = parse_shape(part.to)?;
            if to.points.len() != from.points.len() {
                return Some(from);
            }
            let t = eased(part.key, 0, part.x);
            let mix = |a: &[[f32; 2]], b: &[[f32; 2]]| -> Vec<[f32; 2]> {
                a.iter()
                    .zip(b)
                    .map(|(p, q)| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t])
                    .collect()
            };
            Some(Shape {
                points: mix(&from.points, &to.points),
                ins: mix(&from.ins, &to.ins),
                outs: mix(&from.outs, &to.outs),
                closed: from.closed,
            })
        }
    }
}

fn path_data(shape: &Shape, out: &mut String) {
    let count = shape.points.len();
    if count == 0 || shape.ins.len() != count || shape.outs.len() != count {
        return;
    }
    let p = &shape.points;
    let _ = write!(out, "M{} {}", p[0][0], p[0][1]);
    let segments = if shape.closed { count } else { count - 1 };
    for index in 0..segments {
        let next = (index + 1) % count;
        let _ = write!(
            out,
            " C{} {} {} {} {} {}",
            p[index][0] + shape.outs[index][0],
            p[index][1] + shape.outs[index][1],
            p[next][0] + shape.ins[next][0],
            p[next][1] + shape.ins[next][1],
            p[next][0],
            p[next][1],
        );
    }
    if shape.closed {
        out.push('Z');
    }
}

fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    if x <= 0. {
        return 0.;
    }
    if x >= 1. {
        return 1.;
    }
    let curve = |a: f32, b: f32, t: f32| {
        let u = 1. - t;
        3. * u * u * t * a + 3. * u * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0f32, 1f32);
    let mut t = x;
    for _ in 0..32 {
        let guess = curve(x1, x2, t);
        if (guess - x).abs() < 1e-5 {
            break;
        }
        if guess < x {
            low = t;
        } else {
            high = t;
        }
        t = (low + high) / 2.;
    }
    curve(y1, y2, t)
}

#[cfg(test)]
mod tests {
    #[test]
    fn link_copied_renders() {
        let frames = super::render(super::LINK_COPIED, super::FIRST, super::LAST, 40).unwrap();
        assert_eq!(frames.len(), 91);
    }
}
