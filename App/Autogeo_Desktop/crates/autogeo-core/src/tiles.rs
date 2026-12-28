//! On-the-fly raster tiles from the DEM: terrarium (for hillshade / 3D), slope, aspect,
//! hypsometric tint and topographic position (ridges vs valleys).

use crate::dem::{px_m, world_ll, Dem, Z};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Terrarium,
    Slope,
    Aspect,
    Hypso,
    Tpi,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "terrarium" => Kind::Terrarium,
            "slope" => Kind::Slope,
            "aspect" => Kind::Aspect,
            "hypso" => Kind::Hypso,
            "tpi" => Kind::Tpi,
            _ => return None,
        })
    }
}

/// slope classes in degrees and their colours (RGBA)
pub const SLOPE_CLASSES: [(f32, [u8; 4]); 8] = [
    (10.0, [0, 0, 0, 0]),
    (20.0, [180, 225, 110, 110]),
    (27.0, [245, 211, 63, 150]),
    (30.0, [245, 155, 56, 170]),
    (35.0, [229, 72, 77, 180]),
    (40.0, [180, 35, 122, 190]),
    (45.0, [122, 43, 168, 200]),
    (90.0, [30, 30, 40, 210]),
];

fn lerp(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8)
}

fn hypso(e: f32) -> [u8; 4] {
    const S: [(f32, [u8; 3]); 7] = [
        (200.0, [70, 130, 80]),
        (500.0, [120, 170, 90]),
        (800.0, [190, 200, 110]),
        (1100.0, [225, 200, 120]),
        (1400.0, [200, 150, 95]),
        (1700.0, [160, 120, 105]),
        (1990.0, [245, 245, 245]),
    ];
    if e <= S[0].0 {
        let c = S[0].1;
        return [c[0], c[1], c[2], 150];
    }
    for w in S.windows(2) {
        if e <= w[1].0 {
            let c = lerp(w[0].1, w[1].1, (e - w[0].0) / (w[1].0 - w[0].0));
            return [c[0], c[1], c[2], 150];
        }
    }
    let c = S[6].1;
    [c[0], c[1], c[2], 150]
}

fn hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let c = v * s;
    let hp = (h / 60.0) % 6.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r, g, b) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8]
}

/// Render one 256x256 tile as RGBA. Returns None when the tile is outside the DEM.
pub fn render(dem: &Dem, kind: Kind, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
    let scale = 2f64.powi(Z as i32 - z as i32); // world px (z14) per tile px
    let bx = x as f64 * 256.0 * scale;
    let by = y as f64 * 256.0 * scale;
    // quick reject
    let (gx0, gy0) = (dem.px0 as f64, dem.py0 as f64);
    let (gx1, gy1) = ((dem.px0 + dem.w) as f64, (dem.py0 + dem.h) as f64);
    // outside the pack, only render where on-demand tiles can be used (z ≥ 10, see remote.rs)
    if z < 10 && (bx > gx1 || by > gy1 || bx + 256.0 * scale < gx0 || by + 256.0 * scale < gy0) {
        return None;
    }
    let (clat, _) = world_ll(bx + 128.0 * scale, by + 128.0 * scale);
    let pm = px_m(clat);
    let step = scale.max(1.0);
    let tpi_r = 300.0 / pm;
    let mut out = vec![0u8; 256 * 256 * 4];
    for j in 0..256 {
        for i in 0..256 {
            let fx = bx + (i as f64 + 0.5) * scale;
            let fy = by + (j as f64 + 0.5) * scale;
            let o = (j * 256 + i) * 4;
            let px: [u8; 4] = match kind {
                Kind::Terrarium => {
                    let e = dem.at_px(fx, fy);
                    let e = if e.is_nan() { 0.0 } else { e as f64 };
                    let v = e + 32768.0;
                    let r = (v / 256.0).floor();
                    let g = (v - r * 256.0).floor();
                    let b = ((v - r * 256.0 - g) * 256.0).floor();
                    [r as u8, g as u8, b as u8, 255]
                }
                Kind::Slope => {
                    let (s, _) = dem.slope_aspect_px(fx, fy, step, pm);
                    if s.is_nan() {
                        [0, 0, 0, 0]
                    } else {
                        SLOPE_CLASSES.iter().find(|c| s < c.0).map(|c| c.1).unwrap_or([30, 30, 40, 210])
                    }
                }
                Kind::Aspect => {
                    let (s, a) = dem.slope_aspect_px(fx, fy, step, pm);
                    if s.is_nan() || s < 4.0 {
                        [0, 0, 0, 0]
                    } else {
                        let c = hsv(a, 0.75, 0.95);
                        [c[0], c[1], c[2], (60.0 + s.min(40.0) * 3.5) as u8]
                    }
                }
                Kind::Hypso => {
                    let e = dem.at_px(fx, fy);
                    if e.is_nan() { [0, 0, 0, 0] } else { hypso(e) }
                }
                Kind::Tpi => {
                    let t = dem.tpi_px(fx, fy, tpi_r);
                    if t.is_nan() {
                        [0, 0, 0, 0]
                    } else {
                        let a = ((t.abs() - 4.0).max(0.0) / 50.0).min(1.0);
                        let al = (a * 200.0) as u8;
                        if t > 0.0 { [230, 90, 30, al] } else { [30, 110, 230, al] }
                    }
                }
            };
            out[o..o + 4].copy_from_slice(&px);
        }
    }
    Some(out)
}

pub fn encode_png(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut buf = Vec::with_capacity(rgba.len() / 4);
    {
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut wr = enc.write_header().expect("png header");
        wr.write_image_data(rgba).expect("png data");
    }
    buf
}

/// fully transparent 1x1 png (for empty tiles)
pub fn empty_png() -> Vec<u8> {
    encode_png(&[0, 0, 0, 0], 1, 1)
}
