//! Digital elevation model: a memory-mapped z14 Web-Mercator grid (≈7 m/px at 40°N).

use memmap2::Mmap;
use std::f64::consts::PI;
use std::fs::File;
use std::path::Path;

/// Zoom of the source grid.
pub const Z: u32 = 14;
/// World size in pixels at zoom `Z`.
pub const WORLD: f64 = 256.0 * (1u64 << Z) as f64;
const EARTH_CIRC: f64 = 40_075_016.686;

pub struct Dem {
    map: Mmap,
    pub px0: i64,
    pub py0: i64,
    pub w: i64,
    pub h: i64,
    offset: f32,
    scale: f32,
}

/// lat/lon -> world pixel coordinates at zoom `Z`.
#[inline]
pub fn world_px(lat: f64, lon: f64) -> (f64, f64) {
    let x = (lon + 180.0) / 360.0 * WORLD;
    let y = (1.0 - lat.to_radians().tan().asinh() / PI) / 2.0 * WORLD;
    (x, y)
}

/// world pixel coordinates at zoom `Z` -> (lat, lon).
#[inline]
pub fn world_ll(x: f64, y: f64) -> (f64, f64) {
    let lon = x / WORLD * 360.0 - 180.0;
    let n = PI - 2.0 * PI * y / WORLD;
    let lat = n.sinh().atan().to_degrees();
    (lat, lon)
}

/// ground size of one world pixel (zoom `Z`) at latitude `lat`, in metres.
#[inline]
pub fn px_m(lat: f64) -> f64 {
    EARTH_CIRC * lat.to_radians().cos() / WORLD
}

impl Dem {
    pub fn open(path: &Path, px0: i64, py0: i64, w: i64, h: i64, offset: f32, scale: f32) -> std::io::Result<Dem> {
        let f = File::open(path)?;
        // SAFETY: the file is a read-only data pack that is not modified while the app runs.
        let map = unsafe { Mmap::map(&f)? };
        if (map.len() as i64) < w * h * 2 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "dem.u16 is smaller than meta.json says"));
        }
        Ok(Dem { map, px0, py0, w, h, offset, scale })
    }

    /// elevation of one grid cell (world pixel indices), NaN when outside or no data.
    #[inline]
    pub fn raw(&self, ix: i64, iy: i64) -> f32 {
        let gx = ix - self.px0;
        let gy = iy - self.py0;
        if gx < 0 || gy < 0 || gx >= self.w || gy >= self.h {
            // outside the data pack: on-demand tiles (see remote.rs)
            return crate::remote::sample(ix, iy);
        }
        let i = ((gy * self.w + gx) * 2) as usize;
        let v = u16::from_le_bytes([self.map[i], self.map[i + 1]]);
        if v == 0 {
            crate::remote::sample(ix, iy)
        } else {
            v as f32 * self.scale - self.offset
        }
    }

    /// bilinear elevation at fractional world pixel coordinates (pixel centres at .5).
    #[inline]
    pub fn at_px(&self, fx: f64, fy: f64) -> f32 {
        let fx = fx - 0.5;
        let fy = fy - 0.5;
        let x0 = fx.floor();
        let y0 = fy.floor();
        let dx = (fx - x0) as f32;
        let dy = (fy - y0) as f32;
        let (x0, y0) = (x0 as i64, y0 as i64);
        let a = self.raw(x0, y0);
        let b = self.raw(x0 + 1, y0);
        let c = self.raw(x0, y0 + 1);
        let d = self.raw(x0 + 1, y0 + 1);
        if a.is_nan() || b.is_nan() || c.is_nan() || d.is_nan() {
            // edge of data: fall back to whatever neighbour exists
            for v in [a, b, c, d] {
                if !v.is_nan() {
                    return v;
                }
            }
            return f32::NAN;
        }
        a * (1.0 - dx) * (1.0 - dy) + b * dx * (1.0 - dy) + c * (1.0 - dx) * dy + d * dx * dy
    }

    #[inline]
    pub fn ele(&self, lat: f64, lon: f64) -> f32 {
        let (x, y) = world_px(lat, lon);
        self.at_px(x, y)
    }

    /// slope (degrees) and aspect (degrees clockwise from north, direction the slope faces)
    /// using central differences `step` world pixels apart.
    pub fn slope_aspect_px(&self, fx: f64, fy: f64, step: f64, pxm: f64) -> (f32, f32) {
        let e = |dx: f64, dy: f64| self.at_px(fx + dx * step, fy + dy * step);
        // Horn 3x3
        let (a, b, c) = (e(-1., -1.), e(0., -1.), e(1., -1.));
        let (d, f) = (e(-1., 0.), e(1., 0.));
        let (g, h, i) = (e(-1., 1.), e(0., 1.), e(1., 1.));
        let cell = (step * pxm) as f32;
        let dzdx = ((c + 2.0 * f + i) - (a + 2.0 * d + g)) / (8.0 * cell);
        let dzdy = ((g + 2.0 * h + i) - (a + 2.0 * b + c)) / (8.0 * cell); // +y = south
        if dzdx.is_nan() || dzdy.is_nan() {
            return (f32::NAN, f32::NAN);
        }
        let slope = (dzdx * dzdx + dzdy * dzdy).sqrt().atan().to_degrees();
        // downslope direction: (-dzdx east, +dzdy north) since +y is south
        let east = -dzdx;
        let north = dzdy;
        let mut asp = east.atan2(north).to_degrees();
        if asp < 0.0 {
            asp += 360.0;
        }
        (slope, asp)
    }

    pub fn slope_aspect(&self, lat: f64, lon: f64) -> (f32, f32) {
        let (x, y) = world_px(lat, lon);
        self.slope_aspect_px(x, y, 1.0, px_m(lat))
    }

    /// topographic position index: elevation minus the mean of a 16-sample ring at `radius_m`.
    pub fn tpi_px(&self, fx: f64, fy: f64, radius_px: f64) -> f32 {
        let e0 = self.at_px(fx, fy);
        let mut s = 0.0f32;
        let mut n = 0;
        for k in 0..16 {
            let a = k as f64 * PI / 8.0;
            let v = self.at_px(fx + a.cos() * radius_px, fy + a.sin() * radius_px);
            if !v.is_nan() {
                s += v;
                n += 1;
            }
        }
        if n < 8 || e0.is_nan() {
            return f32::NAN;
        }
        e0 - s / n as f32
    }

    pub fn tpi(&self, lat: f64, lon: f64, radius_m: f64) -> f32 {
        let (x, y) = world_px(lat, lon);
        self.tpi_px(x, y, radius_m / px_m(lat))
    }

    /// true when z14 tile (tx, ty) lies entirely inside the local grid
    pub fn covers_tile(&self, tx: i64, ty: i64) -> bool {
        tx * 256 >= self.px0 && ty * 256 >= self.py0 && (tx + 1) * 256 <= self.px0 + self.w && (ty + 1) * 256 <= self.py0 + self.h
    }

    /// true when map tile (z, x, y) (z ≤ 14) lies entirely inside the local grid
    pub fn covers_map_tile(&self, z: u32, x: u32, y: u32) -> bool {
        if z > Z {
            return self.covers_map_tile(Z, x >> (z - Z), y >> (z - Z));
        }
        let s = 256i64 << (Z - z);
        let (bx, by) = (x as i64 * s, y as i64 * s);
        bx >= self.px0 && by >= self.py0 && bx + s <= self.px0 + self.w && by + s <= self.py0 + self.h
    }

    /// geographic bounds of the grid: (south, west, north, east)
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let (n, w) = world_ll(self.px0 as f64, self.py0 as f64);
        let (s, e) = world_ll((self.px0 + self.w) as f64, (self.py0 + self.h) as f64);
        (s, w, n, e)
    }
}
