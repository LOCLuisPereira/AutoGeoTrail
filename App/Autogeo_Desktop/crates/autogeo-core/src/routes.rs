//! The repo's `Routes/` folder, read live from disk.
//!
//! Every folder under `Routes/` becomes a node of a tree and every GPX file a route, so new
//! folders or files appear without rebuilding anything. The folder is found through
//! `$AUTOGEO_ROUTES`, else `AutoGeoTrail/Routes` next to the app (`App/Autogeo_Desktop`).

use crate::graph::dist_m;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub struct RouteFile {
    /// path relative to the Routes folder, with `/` separators
    pub path: String,
    pub file: String,
    pub name: String,
    pub desc: String,
    pub points: usize,
    pub dist: f64,
    /// D+ / D− from the file's own elevations (0 when the file has none)
    pub gain: f64,
    pub loss: f64,
    /// [south, west, north, east]
    pub bbox: [f64; 4],
    /// simplified trace for the map overlay: lat, lon, lat, lon, …
    pub trace: Vec<f64>,
    /// number from the file name (s12_… → 12), 0 when there is none
    pub n: u32,
    /// true for files in a `base_segments` folder
    pub base: bool,
    /// the base segments this route follows, in order (see compose.rs)
    pub segs: Vec<crate::compose::SegHit>,
    /// for a base segment: the routes that contain it
    pub used_by: Vec<String>,
    /// difficulty 1..5 from the engine's analysis (filled by the API; 0 = not analysed)
    pub nivel: u8,
    #[serde(skip)]
    pub pts: Vec<[f64; 2]>,
    #[serde(skip)]
    pub ele: Vec<f64>,
    #[serde(skip)]
    pub stamp: u64,
}

#[derive(Serialize)]
pub struct Folder {
    pub name: String,
    pub path: String,
    pub dirs: Vec<Folder>,
    pub files: Vec<RouteFile>,
    /// routes in this folder and all its sub-folders
    pub count: usize,
}

#[derive(Serialize)]
pub struct Gpx {
    pub name: String,
    pub desc: String,
    pub pts: Vec<[f64; 2]>,
    pub ele: Vec<f64>,
    pub wpts: Vec<(f64, f64, String)>,
}

/// The Routes folder: $AUTOGEO_ROUTES, else the repo's Routes/ next to the app.
pub fn routes_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AUTOGEO_ROUTES") {
        let p = PathBuf::from(p);
        if p.is_dir() {
            return Some(p);
        }
    }
    // crates/autogeo-core → Autogeo_Desktop → App → AutoGeoTrail
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    let mut c = vec![repo.join("Routes")];
    if let Ok(cwd) = std::env::current_dir() {
        c.push(cwd.join("../../Routes"));
        c.push(cwd.join("../Routes"));
    }
    c.into_iter().find(|p| p.is_dir()).and_then(|p| p.canonicalize().ok())
}

fn unescape(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>")).unwrap_or(s);
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")
}

/// text of the first <tag>…</tag> inside `s`
fn tag_text(s: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let a = s.find(&open)? + open.len();
    let b = s[a..].find(&close)? + a;
    Some(unescape(&s[a..b]))
}

fn attr(tag: &str, name: &str) -> Option<f64> {
    for q in ['"', '\''] {
        let key = format!(" {name}={q}");
        if let Some(i) = tag.find(&key) {
            let v = &tag[i + key.len()..];
            let j = v.find(q)?;
            return v[..j].trim().parse().ok();
        }
    }
    None
}

/// Minimal GPX reader: track points (or route points when there is no track), waypoints, names.
pub fn parse_gpx(text: &str) -> Gpx {
    let mut out = Gpx { name: String::new(), desc: String::new(), pts: vec![], ele: vec![], wpts: vec![] };
    let meta = text.find("<metadata").and_then(|a| text[a..].find("</metadata>").map(|b| &text[a..a + b]));
    let trk = text.find("<trk>").or_else(|| text.find("<trk ")).map(|a| &text[a..]);
    out.name = trk.and_then(|t| tag_text(&t[..t.find("<trkseg").unwrap_or(t.len())], "name"))
        .filter(|n| !n.is_empty())
        .or_else(|| meta.and_then(|m| tag_text(m, "name")))
        .unwrap_or_default();
    out.desc = meta.and_then(|m| tag_text(m, "desc")).or_else(|| trk.and_then(|t| tag_text(&t[..t.find("<trkseg").unwrap_or(t.len())], "desc"))).unwrap_or_default();

    let read = |kind: &str, out: &mut Gpx| {
        let open = format!("<{kind}");
        let mut i = 0;
        while let Some(k) = text[i..].find(&open) {
            let s = i + k;
            let Some(e) = text[s..].find('>') else { break };
            let head = &text[s..s + e + 1];
            i = s + e + 1;
            if !head[open.len()..].starts_with([' ', '\t', '\n', '\r']) {
                continue;
            }
            let (Some(la), Some(lo)) = (attr(head, "lat"), attr(head, "lon")) else { continue };
            // body up to the closing tag (or nothing for a self-closing point)
            let body = if head.ends_with("/>") {
                ""
            } else {
                let close = format!("</{kind}>");
                text[i..].find(&close).map(|b| &text[i..i + b]).unwrap_or("")
            };
            if kind == "wpt" {
                out.wpts.push((la, lo, tag_text(body, "name").unwrap_or_default()));
            } else {
                out.pts.push([la, lo]);
                out.ele.push(tag_text(body, "ele").and_then(|v| v.parse().ok()).unwrap_or(f64::NAN));
            }
        }
    };
    read("trkpt", &mut out);
    if out.pts.is_empty() {
        read("rtept", &mut out);
    }
    read("wpt", &mut out);
    out
}

fn summarise(rel: String, file: String, g: Gpx) -> RouteFile {
    let (mut dist, mut gain, mut loss) = (0.0, 0.0, 0.0);
    let mut bbox: [f64; 4] = [90.0, 180.0, -90.0, -180.0];
    let mut trace = Vec::new();
    let mut last_kept: Option<[f64; 2]> = None;
    // elevation smoothed over ±3 points, then a 2 m hysteresis, so GPS noise doesn't inflate D+
    let ele: Vec<f64> = (0..g.ele.len())
        .map(|i| {
            let w = &g.ele[i.saturating_sub(3)..(i + 4).min(g.ele.len())];
            let v: Vec<f64> = w.iter().copied().filter(|x| x.is_finite()).collect();
            if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }
        })
        .collect();
    let mut ref_e = ele.iter().copied().find(|x| x.is_finite());
    for (i, p) in g.pts.iter().enumerate() {
        bbox = [bbox[0].min(p[0]), bbox[1].min(p[1]), bbox[2].max(p[0]), bbox[3].max(p[1])];
        if i > 0 {
            let q = g.pts[i - 1];
            dist += dist_m(q[0], q[1], p[0], p[1]);
        }
        if let (Some(r), e) = (ref_e, ele[i]) {
            if e.is_finite() && (e - r).abs() >= 2.0 {
                if e > r { gain += e - r } else { loss += r - e }
                ref_e = Some(e);
            }
        }
        let keep = i + 1 == g.pts.len() || last_kept.map_or(true, |k| dist_m(k[0], k[1], p[0], p[1]) > 40.0);
        if keep {
            trace.push((p[0] * 1e5).round() / 1e5);
            trace.push((p[1] * 1e5).round() / 1e5);
            last_kept = Some(*p);
        }
    }
    let name = if g.name.is_empty() { file.trim_end_matches(".gpx").to_string() } else { g.name };
    let n = crate::compose::seg_number(&file);
    RouteFile {
        path: rel, file, name, desc: g.desc, points: g.pts.len(), dist, gain, loss, bbox, trace, n,
        base: false, segs: vec![], used_by: vec![], nivel: 0, pts: g.pts, ele: g.ele, stamp: 0,
    }
}

fn rel_of(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn scan_dir(root: &Path, dir: &Path) -> Folder {
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    entries.sort();
    for p in entries {
        let fname = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if fname.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            dirs.push(scan_dir(root, &p));
        } else if fname.to_lowercase().ends_with(".gpx") {
            if let Ok(t) = std::fs::read_to_string(&p) {
                let g = parse_gpx(&t);
                if g.pts.len() > 1 {
                    let mut f = summarise(rel_of(root, &p), fname, g);
                    f.stamp = stamp(&p);
                    files.push(f);
                }
            }
        }
    }
    let count = files.len() + dirs.iter().map(|d| d.count).sum::<usize>();
    let name = if dir == root { "Routes".to_string() } else { dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() };
    Folder { name, path: rel_of(root, dir), dirs, files, count }
}

/// file size + modification time, to know when cached results are stale
fn stamp(p: &Path) -> u64 {
    let m = std::fs::metadata(p).ok();
    let t = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
    t ^ m.map_or(0, |m| m.len()).rotate_left(32)
}

pub const BASE_DIR: &str = "base_segments";

type ComposeCache = std::collections::HashMap<String, (u64, Vec<crate::compose::SegHit>)>;
fn compose_cache() -> &'static std::sync::Mutex<ComposeCache> {
    static C: std::sync::OnceLock<std::sync::Mutex<ComposeCache>> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}

/// In every folder with a `base_segments` child, find the base segments of the routes in the
/// other children (any depth), and for each base segment the routes that use it.
fn link_segments(f: &mut Folder) {
    for d in f.dirs.iter_mut() {
        link_segments(d);
    }
    let Some(bi) = f.dirs.iter().position(|d| d.name == BASE_DIR) else { return };
    let mut base = std::mem::replace(&mut f.dirs[bi], Folder { name: String::new(), path: String::new(), dirs: vec![], files: vec![], count: 0 });
    fn all_files(f: &mut Folder) -> Vec<&mut RouteFile> {
        let mut v: Vec<&mut RouteFile> = f.files.iter_mut().collect();
        for d in f.dirs.iter_mut() {
            v.extend(all_files(d));
        }
        v
    }
    {
        let bases_sig = base.files.iter().fold(0u64, |h, b| h.rotate_left(5) ^ b.stamp ^ b.n as u64);
        let bases: Vec<crate::compose::Base> = base.files.iter().map(|b| crate::compose::Base { path: &b.path, n: b.n, name: &b.name, pts: &b.pts }).collect();
        let mut used: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
        for (i, d) in f.dirs.iter_mut().enumerate() {
            if i == bi {
                continue;
            }
            for r in all_files(d) {
                let sig = r.stamp ^ bases_sig.rotate_left(17);
                let hit = compose_cache().lock().unwrap_or_else(|e| e.into_inner()).get(&r.path).filter(|c| c.0 == sig).map(|c| c.1.clone());
                r.segs = hit.unwrap_or_else(|| {
                    let s = crate::compose::compose(&r.pts, &bases);
                    compose_cache().lock().unwrap_or_else(|e| e.into_inner()).insert(r.path.clone(), (sig, s.clone()));
                    s
                });
                for s in &r.segs {
                    let u = used.entry(s.path.clone()).or_default();
                    if !u.contains(&r.path) {
                        u.push(r.path.clone());
                    }
                }
            }
        }
        for b in base.files.iter_mut() {
            b.base = true;
            b.used_by = used.remove(&b.path).unwrap_or_default();
        }
    }
    // base segments first, as the core of the routes beside them
    f.dirs[bi] = base;
    let b = f.dirs.remove(bi);
    f.dirs.insert(0, b);
}

pub fn scan(root: &Path) -> Folder {
    let mut f = scan_dir(root, root);
    link_segments(&mut f);
    link_auto(&mut f);
    f
}

/// top-level folder where the Terrain panel saves the routes it finds, by default
pub const AUTO_DIR: &str = "auto";

/// Routes in `auto/` belong to no region: match them against every region's base segments.
fn link_auto(root: &mut Folder) {
    let Some(ai) = root.dirs.iter().position(|d| d.name == AUTO_DIR) else { return };
    let owned: Vec<(String, u32, String, Vec<[f64; 2]>, u64)> = files_mut(root)
        .into_iter()
        .filter(|f| f.base)
        .map(|f| (f.path.clone(), f.n, f.name.clone(), f.pts.clone(), f.stamp))
        .collect();
    if owned.is_empty() {
        return;
    }
    let sig = owned.iter().fold(0u64, |h, b| h.rotate_left(5) ^ b.4 ^ b.1 as u64);
    let bases: Vec<crate::compose::Base> = owned.iter().map(|b| crate::compose::Base { path: &b.0, n: b.1, name: &b.2, pts: &b.3 }).collect();
    let mut used: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for r in files_mut(&mut root.dirs[ai]) {
        let key = r.stamp ^ sig.rotate_left(23);
        let hit = compose_cache().lock().unwrap_or_else(|e| e.into_inner()).get(&r.path).filter(|c| c.0 == key).map(|c| c.1.clone());
        r.segs = hit.unwrap_or_else(|| {
            // only the base segments near this route (bounding boxes overlap)
            let near: Vec<crate::compose::Base> = bases
                .iter()
                .filter(|b| b.pts.iter().any(|p| p[0] >= r.bbox[0] - 0.01 && p[0] <= r.bbox[2] + 0.01 && p[1] >= r.bbox[1] - 0.01 && p[1] <= r.bbox[3] + 0.01))
                .map(|b| crate::compose::Base { path: b.path, n: b.n, name: b.name, pts: b.pts })
                .collect();
            let s = crate::compose::compose(&r.pts, &near);
            compose_cache().lock().unwrap_or_else(|e| e.into_inner()).insert(r.path.clone(), (key, s.clone()));
            s
        });
        for s in &r.segs {
            used.entry(s.path.clone()).or_default().push(r.path.clone());
        }
    }
    for f in files_mut(root) {
        if let Some(u) = used.remove(&f.path) {
            f.used_by.extend(u);
        }
    }
}

/// every route file in the tree
pub fn files_mut(f: &mut Folder) -> Vec<&mut RouteFile> {
    let mut v: Vec<&mut RouteFile> = f.files.iter_mut().collect();
    for d in f.dirs.iter_mut() {
        v.extend(files_mut(d));
    }
    v
}

/// Resolve a path relative to the Routes folder, refusing anything that escapes it.
pub fn resolve(root: &Path, rel: &str) -> Option<PathBuf> {
    if rel.split(['/', '\\']).any(|c| c == "..") {
        return None;
    }
    let p = root.join(rel).canonicalize().ok()?;
    p.starts_with(root.canonicalize().ok()?).then_some(p)
}

/// A folder path for new files under the Routes folder: plain names only, at most 4 deep.
pub fn clean_folder(rel: &str) -> Option<String> {
    let parts: Vec<&str> = rel.split('/').map(str::trim).filter(|c| !c.is_empty()).collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let ok = |c: &str| c != "." && c != ".." && !c.starts_with('.') && c.len() <= 64 && c.chars().all(|ch| ch.is_alphanumeric() || " -_".contains(ch));
    parts.iter().all(|c| ok(c)).then(|| parts.join("/"))
}

/// file name from a route name: lower case, ascii letters / digits / dashes
pub fn slug(name: &str) -> String {
    let mut s = String::new();
    for ch in name.to_lowercase().chars() {
        let c = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if c != '-' || !s.ends_with('-') {
            s.push(c);
        }
    }
    let s = s.trim_matches('-');
    let s: String = s.chars().take(70).collect();
    if s.is_empty() { "route".into() } else { s.trim_end_matches('-').into() }
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// GPX 1.1 text for one track
pub fn to_gpx(name: &str, desc: &str, lat: &[f64], lon: &[f64], ele: &[f64]) -> String {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"AutoGeo\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n<metadata><name>{}</name><desc>{}</desc></metadata>\n<trk><name>{}</name><trkseg>\n",
        xml(name), xml(desc), xml(name)
    );
    for i in 0..lat.len().min(lon.len()) {
        s += &format!("<trkpt lat=\"{:.6}\" lon=\"{:.6}\">", lat[i], lon[i]);
        if let Some(e) = ele.get(i).filter(|e| e.is_finite()) {
            s += &format!("<ele>{e:.1}</ele>");
        }
        s += "</trkpt>\n";
    }
    s + "</trkseg></trk>\n</gpx>\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_slugs() {
        assert_eq!(clean_folder(" serra-da-estrela / climbs ").as_deref(), Some("serra-da-estrela/climbs"));
        assert!(clean_folder("../x").is_none());
        assert!(clean_folder("a/.hidden").is_none());
        assert!(clean_folder("").is_none());
        assert_eq!(slug("Alvoco da Serra → Estrela (1221 m)"), "alvoco-da-serra-estrela-1221-m");
        let g = parse_gpx(&to_gpx("A & B", "", &[40.0, 40.001], &[-7.0, -7.001], &[100.0, 120.0]));
        assert_eq!(g.name, "A & B");
        assert_eq!(g.pts.len(), 2);
    }

    #[test]
    fn parses_tracks_and_waypoints() {
        let g = parse_gpx(r#"<gpx><metadata><name>Meta &amp; name</name><desc>d</desc></metadata>
            <wpt lat="40.1" lon="-7.5"><name>Topo</name></wpt>
            <trk><name>Track</name><trkseg>
            <trkpt lat="40.0" lon="-7.0"><ele>100</ele></trkpt>
            <trkpt lon="-7.001" lat="40.001"><ele>110</ele></trkpt>
            </trkseg></trk></gpx>"#);
        assert_eq!(g.name, "Track");
        assert_eq!(g.desc, "d");
        assert_eq!(g.pts, vec![[40.0, -7.0], [40.001, -7.001]]);
        assert_eq!(g.ele, vec![100.0, 110.0]);
        assert_eq!(g.wpts.len(), 1);
        assert!(!parse_gpx("<trkpts>").pts.iter().any(|_| true));
    }

    #[test]
    fn refuses_escaping_paths() {
        let root = std::env::temp_dir();
        assert!(resolve(&root, "../etc/passwd").is_none());
    }
}
