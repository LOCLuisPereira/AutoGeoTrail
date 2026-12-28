//! Engine tests against the real data pack (skipped when data/ is missing).

use autogeo_core::route::{self, Profile, RouteOpts, Router};
use autogeo_core::{analysis, tiles, App};
use std::path::PathBuf;
use std::sync::OnceLock;

fn app() -> Option<&'static App> {
    static APP: OnceLock<Option<App>> = OnceLock::new();
    APP.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        if !dir.join("meta.json").exists() {
            eprintln!("data pack missing, skipping engine tests");
            return None;
        }
        Some(App::load(&dir).expect("load data pack"))
    })
    .as_ref()
}

#[test]
fn max_rise_window() {
    let c = [0.0, 100.0, 200.0, 300.0, 400.0];
    let e = [10.0, 5.0, 50.0, 40.0, 90.0];
    let (r, j, i) = analysis::max_rise(&c, &e, 300.0);
    assert_eq!((r, j, i), (85.0, 1, 4));
}

#[test]
fn dem_torre() {
    let Some(a) = app() else { return };
    let e = a.dem.ele(40.3217, -7.6114);
    assert!((1960.0..2000.0).contains(&e), "Torre plateau elevation {e}");
}

#[test]
fn route_loriga_torre() {
    let Some(a) = app() else { return };
    let g = &a.g;
    let (s, _) = g.snap(40.3258, -7.6898, 500.0).unwrap();
    let (t, _) = g.snap(40.3217, -7.6114, 500.0).unwrap();
    for p in [Profile::Trail, Profile::Fastest, Profile::Shortest, Profile::Steep, Profile::Track, Profile::Balanced] {
        let r = Router::new(g, RouteOpts { profile: p, ..Default::default() });
        let path = r.route(s, t).expect("route");
        assert_eq!(path.nodes.first(), Some(&s));
        assert_eq!(path.nodes.last(), Some(&t));
        assert_eq!(path.ways.len(), path.nodes.len() - 1);
        let pts: Vec<(f64, f64)> = path.nodes.iter().map(|&n| (g.lat[n as usize], g.lon[n as usize])).collect();
        let tr = analysis::analyse(g, &a.dem, &pts, Some(&path.ways));
        assert!(tr.stats.gain > 1100.0 && tr.stats.gain < 1500.0, "{p:?} gain {}", tr.stats.gain);
        assert!(tr.stats.dist > 8000.0 && tr.stats.dist < 16000.0, "{p:?} dist {}", tr.stats.dist);
    }
}

#[test]
fn vk_from_alvoco() {
    let Some(a) = app() else { return };
    let (s, _) = a.g.snap(40.2962293, -7.6565132, 500.0).unwrap();
    let p = route::vertical(&a.g, s, 950.0, 5000.0, false).expect("the Alvoco VK exists");
    let pts: Vec<(f64, f64)> = p.nodes.iter().map(|&n| (a.g.lat[n as usize], a.g.lon[n as usize])).collect();
    let tr = analysis::analyse(&a.g, &a.dem, &pts, Some(&p.ways));
    assert_eq!(tr.stats.vk, "VK");
}

#[test]
fn climbs_and_reach() {
    let Some(a) = app() else { return };
    let (s, _) = a.g.snap(40.2960, -7.6669, 500.0).unwrap();
    let c = route::climbs(&a.g, s, false, 6000.0, 300.0, 5, false);
    assert!(!c.is_empty(), "climbs from Alvoco da Serra");
    assert!(c[0].gain >= 300.0 && c[0].dist <= 6000.0 * 1.0001);
    let t = route::reach(&a.g, s, 1800.0, &RouteOpts::default());
    assert!(t.iter().filter(|x| x.is_finite()).count() > 500);
}

#[test]
fn tiles_and_viewshed() {
    let Some(a) = app() else { return };
    for k in ["terrarium", "slope", "aspect", "hypso", "tpi"] {
        let t = tiles::render(&a.dem, tiles::Kind::parse(k).unwrap(), 13, 3922, 3091).expect("inside the DEM");
        assert_eq!(t.len(), 256 * 256 * 4);
    }
    // far outside the pack: refused below z10, drawn from on-demand tiles (none cached → transparent) above
    assert!(tiles::render(&a.dem, tiles::Kind::Slope, 9, 3, 3).is_none());
    let far = tiles::render(&a.dem, tiles::Kind::Slope, 13, 100, 100).expect("rendered");
    assert!(far.chunks_exact(4).all(|p| p[3] == 0));
    let v = analysis::viewshed(&a.dem, 40.3217, -7.6114, 3000.0, 1.7, 0.0);
    assert!(v.share > 0.0 && v.share <= 1.0);
    assert_eq!(v.rgba.len(), (v.w * v.h * 4) as usize);
}

#[test]
fn coverage_and_point() {
    let Some(a) = app() else { return };
    let used = a.g.ways.iter().filter(|w| w.cov > 0.5).count();
    assert!(used > 100, "catalogue routes cover some ways ({used})");
    assert!(a.in_park(40.3217, -7.6114));
    assert!(!a.in_park(40.28, -7.33));
}
