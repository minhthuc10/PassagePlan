//! WGS84 Ellipsoidal Geodesy for Maritime Navigation (ECDIS-grade precision).
//!
//! - **Rhumb Line (Loxodrome)**: Exact WGS84 isometric latitude `psi(phi)` and
//!   Helmert/Karney `O(e^8)` meridian arc length `M(phi)` (sub-millimeter accuracy,
//!   singularity-free on East/West parallels, anti-meridian safe).
//! - **Great Circle (Orthodrome / Geodesic)**: Karney's algorithm via `geographiclib-rs`
//!   (nanometer accuracy on WGS84, immune to antipodal / near-polar Vincenty failures).
//! - **Geodesic Vertex Detection**: Exact WGS84 Clairaut vertex where `cos(azimuth) = 0`,
//!   checking whether the vertex lies strictly within the open leg `(WP1, WP2)`.
//! - **Auto Leg Subdivision**: By Distance (NM), Longitude Step (deg, anti-meridian safe),
//!   or Latitude Step (deg, vertex-split aware), injecting the exact Vertex and converting
//!   all resulting sub-legs to Rhumb Lines (RL) with full distance comparison.

use geographiclib_rs::{DirectGeodesic, Geodesic, InverseGeodesic};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::rtz_parser::{GeometryType, LegInfo, Route, Waypoint};

// ---------------------------------------------------------------------------
// WGS84 Ellipsoid & IHO Maritime Constants
// ---------------------------------------------------------------------------

/// WGS84 semi-major axis in meters.
pub const WGS84_A: f64 = 6_378_137.0;
/// WGS84 flattening `f = 1 / 298.257223563`.
pub const WGS84_F: f64 = 1.0 / 298.257_223_563;
/// WGS84 semi-minor axis in meters.
pub const WGS84_B: f64 = WGS84_A * (1.0 - WGS84_F);
/// WGS84 first eccentricity squared `e^2 = 2f - f^2`.
pub const WGS84_E2: f64 = 2.0 * WGS84_F - WGS84_F * WGS84_F;
/// International Nautical Mile in meters (IHO / IMO standard).
pub const METERS_PER_NM: f64 = 1_852.0;

// ---------------------------------------------------------------------------
// Geodesic Domain Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeoPoint {
    pub lat: f64,
    pub lon: f64,
}

impl GeoPoint {
    pub const fn new(lat: f64, lon: f64) -> Self {
        Self { lat, lon }
    }
}

/// Solution to the WGS84 inverse Rhumb Line (Loxodrome) problem.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RhumbSolution {
    /// Distance along the loxodrome in Nautical Miles.
    pub distance_nm: f64,
    /// Constant true course in degrees `[0.0, 360.0)`.
    pub course_deg: f64,
}

/// Solution to the WGS84 inverse Geodesic (Orthodrome / Great Circle) problem.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeodesicSolution {
    /// Shortest ellipsoidal distance in Nautical Miles.
    pub distance_nm: f64,
    /// Initial true course at WP1 in degrees `[0.0, 360.0)`.
    pub initial_course_deg: f64,
    /// Final true course arriving at WP2 in degrees `[0.0, 360.0)`.
    pub final_course_deg: f64,
}

/// Vertex (point of extreme latitude) of a Great Circle / Geodesic track.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VertexInfo {
    pub point: GeoPoint,
    /// Signed distance along the geodesic from WP1 to the Vertex (NM).
    pub distance_from_start_nm: f64,
    /// `true` iff the Vertex lies strictly between WP1 and WP2.
    pub is_on_leg: bool,
}

/// Computed metrics for a single route leg (`WP[i-1] -> WP[i]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputedLeg {
    pub leg_index: usize,
    pub from_wp_id: u32,
    pub to_wp_id: u32,
    pub from_name: String,
    pub to_name: String,
    pub geometry_type: GeometryType,
    pub initial_course_deg: f64,
    pub final_course_deg: f64,
    pub distance_nm: f64,
    pub crosses_antimeridian: bool,
    pub vertex: Option<VertexInfo>,
}

/// Criterion for automatic leg subdivision.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SubdivisionCriterion {
    /// Insert intermediate waypoints every `step_nm` Nautical Miles (e.g., 300.0 NM).
    DistanceNm(f64),
    /// Insert intermediate waypoints at clean multiples of `step_deg` longitude (e.g., every 5.0°).
    LongitudeDeg(f64),
    /// Insert intermediate waypoints at clean multiples of `step_deg` latitude (e.g., every 5.0°).
    LatitudeDeg(f64),
}

/// Configuration for automatic leg subdivision.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SubdivisionConfig {
    pub criterion: SubdivisionCriterion,
    /// Only subdivide Great Circle (`Orthodrome`) legs strictly longer than this threshold (NM).
    pub min_leg_distance_nm: f64,
    /// If `true`, only Great Circle (`Orthodrome`) legs use `criterion` directly;
    /// long Loxodrome (`RL`) legs are governed by `subdivide_long_rl`.
    pub only_orthodrome: bool,
    /// Automatically subdivide long Rhumb Line (`Loxodrome`) legs exceeding `rl_max_leg_distance_nm`
    /// along clean Longitude or Latitude lines so each sub-leg is approximately `rl_target_leg_distance_nm`.
    #[serde(default = "default_true")]
    pub subdivide_long_rl: bool,
    /// Threshold (NM) above which an RL leg is automatically subdivided (default `400.0` NM).
    #[serde(default = "default_rl_max_leg_nm")]
    pub rl_max_leg_distance_nm: f64,
    /// Target sub-leg length (NM) when subdividing long RL legs by Long/Lat (default `300.0` NM).
    #[serde(default = "default_rl_target_leg_nm")]
    pub rl_target_leg_distance_nm: f64,
    /// If `true`, always insert the exact Vertex when it lies inside an Orthodrome leg.
    pub insert_vertex: bool,
    /// Minimum separation (NM) between an auto-generated split point and the Vertex / endpoints.
    /// When a regular split falls closer than this to the Vertex, the Vertex is kept instead.
    pub min_point_gap_nm: f64,
    /// Optional service speed (knots) for estimating extra passage time.
    pub service_speed_knots: Option<f64>,
}

fn default_true() -> bool {
    true
}

fn default_rl_max_leg_nm() -> f64 {
    400.0
}

fn default_rl_target_leg_nm() -> f64 {
    300.0
}

impl Default for SubdivisionConfig {
    fn default() -> Self {
        Self {
            criterion: SubdivisionCriterion::LongitudeDeg(5.0),
            min_leg_distance_nm: 100.0,
            only_orthodrome: true,
            subdivide_long_rl: true,
            rl_max_leg_distance_nm: 400.0,
            rl_target_leg_distance_nm: 300.0,
            insert_vertex: true,
            min_point_gap_nm: 5.0,
            service_speed_knots: None,
        }
    }
}

/// Internal tag describing how an intermediate waypoint was generated so it receives
/// a clean maritime name (`Long 35`, `Lat 15`, `Vertex`, or `Sub 01`).
#[derive(Debug, Clone, Copy)]
enum SplitKind {
    Vertex,
    Longitude(f64),
    Latitude(f64),
    Distance,
}

fn format_axis_label(prefix: &str, abs_deg: f64) -> String {
    let rounded = abs_deg.round();
    if (abs_deg - rounded).abs() < 0.05 {
        format!("{prefix} {}", rounded as i32)
    } else {
        format!("{prefix} {abs_deg:.1}")
    }
}

/// Full comparison output between the original route and the subdivided RL route.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouteComparison {
    pub original_route: Route,
    pub subdivided_route: Route,
    pub original_legs: Vec<ComputedLeg>,
    pub subdivided_legs: Vec<ComputedLeg>,
    pub original_total_nm: f64,
    pub subdivided_total_nm: f64,
    /// `subdivided_total_nm - original_total_nm` (typically `>= 0` when approximating GC with RL).
    pub extra_distance_nm: f64,
    /// Percentage increase relative to `original_total_nm`.
    pub extra_distance_percent: f64,
    /// Extra voyage duration in hours based on `service_speed_knots`.
    pub extra_time_hours: Option<f64>,
    /// Number of newly inserted intermediate waypoints (including vertices).
    pub added_waypoints_count: usize,
    /// All vertices that fell strictly inside Great Circle legs.
    pub vertices_on_route: Vec<VertexInfo>,
}

// ---------------------------------------------------------------------------
// Angle & Coordinate Helpers
// ---------------------------------------------------------------------------

/// Normalizes an azimuth/course into `[0.0, 360.0)`.
#[inline]
pub fn normalize_bearing(deg: f64) -> f64 {
    let n = deg.rem_euclid(360.0);
    if (n - 360.0).abs() < 1e-12 {
        0.0
    } else {
        n
    }
}

/// Normalizes a longitude into `(-180.0, +180.0]`.
#[inline]
pub fn normalize_lon(lon: f64) -> f64 {
    let mut n = (lon + 180.0).rem_euclid(360.0) - 180.0;
    if (n + 180.0).abs() < 1e-12 {
        n = 180.0;
    }
    n
}

/// Computes the shortest signed longitude difference `lon2 - lon1` in `(-180.0, +180.0]`.
#[inline]
pub fn shortest_lon_diff(lon1: f64, lon2: f64) -> f64 {
    normalize_lon(lon2 - lon1)
}

/// Returns `true` if the shortest track between `lon1` and `lon2` crosses the 180° anti-meridian.
#[inline]
pub fn crosses_antimeridian(lon1: f64, lon2: f64) -> bool {
    (lon2 - lon1).abs() > 180.0
}

// ---------------------------------------------------------------------------
// WGS84 Rhumb Line (Loxodrome) Mathematics
// ---------------------------------------------------------------------------

/// Computes WGS84 isometric latitude `psi(phi)` from geodetic latitude `phi` (radians):
///
/// `psi(phi) = asinh(tan(phi)) - e * atanh(e * sin(phi))`
///
/// Algebraically identical to `ln(tan(pi/4 + phi/2) * ((1 - e*sin(phi)) / (1 + e*sin(phi)))^(e/2))`
/// with superior floating-point accuracy near the Equator.
pub fn isometric_latitude(lat_rad: f64) -> f64 {
    let e = WGS84_E2.sqrt();
    let clamped = lat_rad.clamp(-std::f64::consts::FRAC_PI_2 + 1e-10, std::f64::consts::FRAC_PI_2 - 1e-10);
    let sin_phi = clamped.sin();
    clamped.tan().asinh() - e * (e * sin_phi).atanh()
}

/// Computes geodetic latitude `phi` (radians) from WGS84 isometric latitude `psi`
/// via fixed-point iteration (`O(e^2)` convergence -> machine precision in ~7 iterations).
pub fn inverse_isometric_latitude(psi: f64) -> f64 {
    let e = WGS84_E2.sqrt();
    let mut phi = psi.sinh().atan();
    for _ in 0..10 {
        let sin_phi = phi.sin();
        let next = (psi + e * (e * sin_phi).atanh()).sinh().atan();
        if (next - phi).abs() < 1e-15 {
            return next;
        }
        phi = next;
    }
    phi
}

/// Computes WGS84 meridian arc length `M(phi)` in meters from the Equator to latitude `phi` (radians)
/// using the exact `O(e^8)` series expansion (accuracy `< 0.1 mm`).
pub fn meridian_arc(lat_rad: f64) -> f64 {
    let e2 = WGS84_E2;
    let e4 = e2 * e2;
    let e6 = e4 * e2;
    let e8 = e4 * e4;

    let a0 = 1.0 - e2 / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0 - 175.0 * e8 / 16_384.0;
    let a2 = (3.0 / 8.0) * (e2 + e4 / 4.0 + 15.0 * e6 / 128.0 + 35.0 * e8 / 512.0);
    let a4 = (15.0 / 256.0) * (e4 + 3.0 * e6 / 4.0 + 35.0 * e8 / 64.0);
    let a6 = (35.0 / 3_072.0) * (e6 + 5.0 * e8 / 4.0);
    let a8 = 315.0 * e8 / 131_072.0;

    WGS84_A
        * (a0 * lat_rad
            - a2 * (2.0 * lat_rad).sin()
            + a4 * (4.0 * lat_rad).sin()
            - a6 * (6.0 * lat_rad).sin()
            + a8 * (8.0 * lat_rad).sin())
}

/// Solves the inverse WGS84 Rhumb Line (Loxodrome) problem between `p1` and `p2`.
///
/// Uses the exact ellipsoidal identity:
/// - `q = (M(phi2) - M(phi1)) / (psi(phi2) - psi(phi1))` for general tracks
/// - `q = a * cos(phi_mid) / sqrt(1 - e^2 * sin^2(phi_mid))` on East/West parallels
/// - `s = q * sqrt(d_psi^2 + d_lon^2)`
pub fn rhumb_inverse(p1: GeoPoint, p2: GeoPoint) -> RhumbSolution {
    let dlon_deg = shortest_lon_diff(p1.lon, p2.lon);
    if (p2.lat - p1.lat).abs() < 1e-12 && dlon_deg.abs() < 1e-12 {
        return RhumbSolution {
            distance_nm: 0.0,
            course_deg: 0.0,
        };
    }

    let phi1 = p1.lat.to_radians();
    let phi2 = p2.lat.to_radians();
    let dlon_rad = dlon_deg.to_radians();

    let psi1 = isometric_latitude(phi1);
    let psi2 = isometric_latitude(phi2);
    let dpsi = psi2 - psi1;

    let course_rad = dlon_rad.atan2(dpsi);
    let course_deg = normalize_bearing(course_rad.to_degrees());

    let dm = meridian_arc(phi2) - meridian_arc(phi1);
    let q = if dpsi.abs() > 1e-10 {
        dm / dpsi
    } else {
        // Exact parallel-sailing limit: radius of the parallel circle nu(phi) * cos(phi)
        let phi_mid = 0.5 * (phi1 + phi2);
        let sin_mid = phi_mid.sin();
        (WGS84_A * phi_mid.cos()) / (1.0 - WGS84_E2 * sin_mid * sin_mid).sqrt()
    };

    let dist_m = q.abs() * dpsi.hypot(dlon_rad);

    RhumbSolution {
        distance_nm: dist_m / METERS_PER_NM,
        course_deg,
    }
}

// ---------------------------------------------------------------------------
// WGS84 Great Circle (Orthodrome / Geodesic) via Karney (`geographiclib-rs`)
// ---------------------------------------------------------------------------

/// Solves the inverse WGS84 Geodesic (Orthodrome) problem using Karney's algorithm.
pub fn geodesic_inverse(p1: GeoPoint, p2: GeoPoint) -> GeodesicSolution {
    if (p2.lat - p1.lat).abs() < 1e-12 && shortest_lon_diff(p1.lon, p2.lon).abs() < 1e-12 {
        return GeodesicSolution {
            distance_nm: 0.0,
            initial_course_deg: 0.0,
            final_course_deg: 0.0,
        };
    }

    let g = Geodesic::wgs84();
    let (s12, azi1, azi2, _): (f64, f64, f64, f64) = g.inverse(p1.lat, p1.lon, p2.lat, p2.lon);

    GeodesicSolution {
        distance_nm: s12 / METERS_PER_NM,
        initial_course_deg: normalize_bearing(azi1),
        final_course_deg: normalize_bearing(azi2),
    }
}

/// Finds the exact WGS84 Vertex (highest `|latitude|`) along the geodesic defined by `p1 -> p2`.
///
/// At the vertex, the geodesic runs strictly East (`90°`) or West (`270°`), i.e., `cos(azimuth) = 0`.
/// - If `cos(azi1)` and `cos(azi2)` have opposite signs, the Vertex lies strictly **inside**
///   the leg `(p1, p2)` and is solved by 60-step bisection directly on the WGS84 geodesic.
/// - Otherwise, the nearest theoretical Vertex along the extended geodesic is computed with
///   `is_on_leg = false`.
pub fn find_geodesic_vertex(p1: GeoPoint, p2: GeoPoint) -> Option<VertexInfo> {
    let g = Geodesic::wgs84();
    let (s12, azi1, azi2, _): (f64, f64, f64, f64) = g.inverse(p1.lat, p1.lon, p2.lat, p2.lon);

    // Degenerate zero-length leg, pure meridian (N/S), or pure equatorial track.
    if s12 < 1.0 || azi1.to_radians().sin().abs() < 1e-9 {
        return None;
    }
    if p1.lat.abs() < 1e-9 && p2.lat.abs() < 1e-9 {
        return None;
    }

    let c1 = azi1.to_radians().cos();
    let c2 = azi2.to_radians().cos();

    // Case 1: Vertex lies strictly inside (0, s12)
    if c1 * c2 < 0.0 {
        let s_vertex = bisect_vertex_distance(&g, p1, azi1, 0.0, s12, c1);
        let (vlat, vlon, _): (f64, f64, f64) = g.direct(p1.lat, p1.lon, azi1, s_vertex);
        return Some(VertexInfo {
            point: GeoPoint::new(vlat, normalize_lon(vlon)),
            distance_from_start_nm: s_vertex / METERS_PER_NM,
            is_on_leg: true,
        });
    }

    // Case 2: Vertex lies outside the open leg — locate the nearest poleward vertex.
    // Search forward if heading poleward (same hemisphere sign as cos(azi1)), else backward.
    let mid_lat = 0.5 * (p1.lat + p2.lat);
    let search_forward = if mid_lat >= 0.0 { c1 > 0.0 } else { c1 < 0.0 };
    let dir = if search_forward { 1.0 } else { -1.0 };

    let step_m = 250_000.0; // 250 km coarse bracket step
    let max_m = 10_500_000.0; // > quarter meridian (~10,002 km)

    let mut s_prev = if search_forward { s12 } else { 0.0 };
    let (_, _, azi_prev): (f64, f64, f64) = g.direct(p1.lat, p1.lon, azi1, s_prev);
    let mut c_prev = azi_prev.to_radians().cos();

    let mut traveled = 0.0;
    while traveled < max_m {
        traveled += step_m;
        let s_curr = s_prev + dir * step_m;
        let (_, _, azi_curr): (f64, f64, f64) = g.direct(p1.lat, p1.lon, azi1, s_curr);
        let c_curr = azi_curr.to_radians().cos();

        if c_prev * c_curr <= 0.0 {
            let (lo, hi, c_lo) = if s_prev < s_curr {
                (s_prev, s_curr, c_prev)
            } else {
                (s_curr, s_prev, c_curr)
            };
            let s_vertex = bisect_vertex_distance(&g, p1, azi1, lo, hi, c_lo);
            let (vlat, vlon, _): (f64, f64, f64) = g.direct(p1.lat, p1.lon, azi1, s_vertex);
            return Some(VertexInfo {
                point: GeoPoint::new(vlat, normalize_lon(vlon)),
                distance_from_start_nm: s_vertex / METERS_PER_NM,
                is_on_leg: false,
            });
        }

        s_prev = s_curr;
        c_prev = c_curr;
    }

    None
}

/// Solves `cos(azimuth(s)) = 0` on `[s_lo, s_hi]` along the WGS84 geodesic.
fn bisect_vertex_distance(
    g: &Geodesic,
    p1: GeoPoint,
    azi1: f64,
    mut lo: f64,
    mut hi: f64,
    c_lo: f64,
) -> f64 {
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        let (_, _, azi_mid): (f64, f64, f64) = g.direct(p1.lat, p1.lon, azi1, mid);
        let c_mid = azi_mid.to_radians().cos();
        if c_mid.abs() < 1e-14 {
            return mid;
        }
        if (c_lo > 0.0) == (c_mid > 0.0) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

// ---------------------------------------------------------------------------
// Route Leg Computation & Auto Subdivision
// ---------------------------------------------------------------------------

/// Computes distance, courses, anti-meridian flag, and vertex (for Orthodrome legs)
/// for every consecutive pair of waypoints in a route.
pub fn compute_route_legs(route: &Route) -> Vec<ComputedLeg> {
    if route.waypoints.len() < 2 {
        return Vec::new();
    }

    let mut legs = Vec::with_capacity(route.waypoints.len() - 1);
    for idx in 1..route.waypoints.len() {
        let wp1 = &route.waypoints[idx - 1];
        let wp2 = &route.waypoints[idx];
        let p1 = GeoPoint::new(wp1.lat, wp1.lon);
        let p2 = GeoPoint::new(wp2.lat, wp2.lon);

        // IEC 61174 Annex S: wp2.leg governs the leg from wp1 -> wp2.
        let geom = wp2.leg.geometry_type;
        let (initial_course_deg, final_course_deg, distance_nm, vertex) = match geom {
            GeometryType::Loxodrome => {
                let sol = rhumb_inverse(p1, p2);
                (sol.course_deg, sol.course_deg, sol.distance_nm, None)
            }
            GeometryType::Orthodrome => {
                let sol = geodesic_inverse(p1, p2);
                let vtx = find_geodesic_vertex(p1, p2);
                (
                    sol.initial_course_deg,
                    sol.final_course_deg,
                    sol.distance_nm,
                    vtx,
                )
            }
        };

        legs.push(ComputedLeg {
            leg_index: idx,
            from_wp_id: wp1.id,
            to_wp_id: wp2.id,
            from_name: wp1.name.clone(),
            to_name: wp2.name.clone(),
            geometry_type: geom,
            initial_course_deg,
            final_course_deg,
            distance_nm,
            crosses_antimeridian: crosses_antimeridian(p1.lon, p2.lon),
            vertex,
        });
    }

    legs
}

/// Automatically subdivides qualifying legs of `route`, inserts exact Great Circle vertices
/// when on-leg, converts subdivided GC legs into Rhumb Line (RL) legs, and returns a full
/// distance/ETA comparison against the original route.
pub fn subdivide_route(route: &Route, config: &SubdivisionConfig) -> CoreResult<RouteComparison> {
    validate_subdivision_config(config)?;

    if route.waypoints.len() < 2 {
        return Err(CoreError::InvalidRoute(
            "Route must contain at least 2 waypoints".to_string(),
        ));
    }

    let original_legs = compute_route_legs(route);
    let original_total_nm: f64 = original_legs.iter().map(|l| l.distance_nm).sum();

    let mut new_waypoints: Vec<Waypoint> = Vec::with_capacity(route.waypoints.len() * 2);
    let mut vertices_on_route: Vec<VertexInfo> = Vec::new();
    let mut added_count = 0usize;

    // Seed with the departure waypoint (WP 1).
    let mut first = route.waypoints[0].clone();
    first.id = 1;
    new_waypoints.push(first);

    for idx in 1..route.waypoints.len() {
        let wp1 = &route.waypoints[idx - 1];
        let wp2 = &route.waypoints[idx];
        let orig_leg = &original_legs[idx - 1];
        let geom = wp2.leg.geometry_type;

        let subdivide_gc =
            geom == GeometryType::Orthodrome && orig_leg.distance_nm > config.min_leg_distance_nm;
        let subdivide_rl_auto = geom == GeometryType::Loxodrome
            && config.subdivide_long_rl
            && orig_leg.distance_nm > config.rl_max_leg_distance_nm;
        let subdivide_rl_manual = geom == GeometryType::Loxodrome
            && !config.only_orthodrome
            && orig_leg.distance_nm > config.min_leg_distance_nm;

        if subdivide_gc || subdivide_rl_auto || subdivide_rl_manual {
            let p1 = GeoPoint::new(wp1.lat, wp1.lon);
            let p2 = GeoPoint::new(wp2.lat, wp2.lon);

            let intermediate_pts = if subdivide_gc {
                if let Some(vtx) = orig_leg.vertex.filter(|v| v.is_on_leg) {
                    vertices_on_route.push(vtx);
                }
                subdivide_geodesic_segment(p1, p2, config, orig_leg.vertex)
            } else if subdivide_rl_auto {
                subdivide_long_rhumb_auto(p1, p2, config)
            } else {
                subdivide_rhumb_segment(p1, p2, config.criterion, config.min_point_gap_nm)
            };

            let sub_leg_template = LegInfo {
                geometry_type: GeometryType::Loxodrome,
                turn_radius_nm: wp2.leg.turn_radius_nm,
                speed_knots: wp2.leg.speed_knots,
                port_xtd_nm: wp2.leg.port_xtd_nm,
                starboard_xtd_nm: wp2.leg.starboard_xtd_nm,
            };

            let mut dist_seq = 1usize;
            for (pt, kind) in intermediate_pts {
                let next_id = (new_waypoints.len() + 1) as u32;
                let norm_lon = normalize_lon(pt.lon);
                let is_vertex = matches!(kind, SplitKind::Vertex);
                let name = match kind {
                    SplitKind::Vertex => "Vertex".to_string(),
                    SplitKind::Longitude(lon_val) => {
                        format_axis_label("Long", normalize_lon(lon_val).abs())
                    }
                    SplitKind::Latitude(lat_val) => format_axis_label("Lat", lat_val.abs()),
                    SplitKind::Distance => {
                        let label = format!("Sub {dist_seq:02}");
                        dist_seq += 1;
                        label
                    }
                };

                new_waypoints.push(Waypoint {
                    id: next_id,
                    name,
                    lat: pt.lat,
                    lon: norm_lon,
                    leg: sub_leg_template.clone(),
                    is_generated: true,
                    is_vertex,
                });
                added_count += 1;
            }

            // Arrival waypoint of a subdivided leg arrives via RL (Loxodrome).
            let mut arrival = wp2.clone();
            arrival.id = (new_waypoints.len() + 1) as u32;
            arrival.leg.geometry_type = GeometryType::Loxodrome;
            new_waypoints.push(arrival);
        } else {
            if geom == GeometryType::Orthodrome {
                if let Some(vtx) = orig_leg.vertex.filter(|v| v.is_on_leg) {
                    vertices_on_route.push(vtx);
                }
            }
            let mut arrival = wp2.clone();
            arrival.id = (new_waypoints.len() + 1) as u32;
            new_waypoints.push(arrival);
        }
    }

    let subdivided_route = Route {
        name: format!("{} (RL Subdivided)", route.name),
        version: route.version.clone(),
        author: route.author.clone(),
        vessel_name: route.vessel_name.clone(),
        waypoints: new_waypoints,
    };

    let subdivided_legs = compute_route_legs(&subdivided_route);
    let subdivided_total_nm: f64 = subdivided_legs.iter().map(|l| l.distance_nm).sum();
    let extra_distance_nm = subdivided_total_nm - original_total_nm;
    let extra_distance_percent = if original_total_nm > 1e-9 {
        (extra_distance_nm / original_total_nm) * 100.0
    } else {
        0.0
    };
    let extra_time_hours = config
        .service_speed_knots
        .filter(|&spd| spd > 0.0)
        .map(|spd| extra_distance_nm / spd);

    Ok(RouteComparison {
        original_route: route.clone(),
        subdivided_route,
        original_legs,
        subdivided_legs,
        original_total_nm,
        subdivided_total_nm,
        extra_distance_nm,
        extra_distance_percent,
        extra_time_hours,
        added_waypoints_count: added_count,
        vertices_on_route,
    })
}

fn validate_subdivision_config(config: &SubdivisionConfig) -> CoreResult<()> {
    match config.criterion {
        SubdivisionCriterion::DistanceNm(step) if !step.is_finite() || step <= 0.0 => {
            return Err(CoreError::InvalidSubdivisionConfig(
                "Distance step (NM) must be positive".to_string(),
            ));
        }
        SubdivisionCriterion::LongitudeDeg(step) if !step.is_finite() || step <= 0.0 || step >= 180.0 => {
            return Err(CoreError::InvalidSubdivisionConfig(
                "Longitude step (deg) must be in (0, 180)".to_string(),
            ));
        }
        SubdivisionCriterion::LatitudeDeg(step) if !step.is_finite() || step <= 0.0 || step >= 90.0 => {
            return Err(CoreError::InvalidSubdivisionConfig(
                "Latitude step (deg) must be in (0, 90)".to_string(),
            ));
        }
        _ => {}
    }
    if !config.min_leg_distance_nm.is_finite() || config.min_leg_distance_nm < 0.0 {
        return Err(CoreError::InvalidSubdivisionConfig(
            "min_leg_distance_nm cannot be negative".to_string(),
        ));
    }
    if config.subdivide_long_rl {
        if !config.rl_max_leg_distance_nm.is_finite() || config.rl_max_leg_distance_nm <= 0.0 {
            return Err(CoreError::InvalidSubdivisionConfig(
                "rl_max_leg_distance_nm must be positive".to_string(),
            ));
        }
        if !config.rl_target_leg_distance_nm.is_finite() || config.rl_target_leg_distance_nm <= 0.0
        {
            return Err(CoreError::InvalidSubdivisionConfig(
                "rl_target_leg_distance_nm must be positive".to_string(),
            ));
        }
    }
    Ok(())
}

/// Generates intermediate `(GeoPoint, SplitKind)` points along a WGS84 Geodesic leg `(p1, p2)`.
fn subdivide_geodesic_segment(
    p1: GeoPoint,
    p2: GeoPoint,
    config: &SubdivisionConfig,
    vertex: Option<VertexInfo>,
) -> Vec<(GeoPoint, SplitKind)> {
    let g = Geodesic::wgs84();
    let (s12, azi1, _, _): (f64, f64, f64, f64) = g.inverse(p1.lat, p1.lon, p2.lat, p2.lon);
    if s12 < 1.0 {
        return Vec::new();
    }

    let vertex_s_m = vertex
        .filter(|v| v.is_on_leg)
        .map(|v| v.distance_from_start_nm * METERS_PER_NM);

    let raw_splits: Vec<(f64, SplitKind)> = match config.criterion {
        SubdivisionCriterion::DistanceNm(step_nm) => {
            let total_nm = s12 / METERS_PER_NM;
            let segments = (total_nm / step_nm).ceil() as usize;
            if segments <= 1 {
                Vec::new()
            } else {
                (1..segments)
                    .map(|k| (s12 * (k as f64) / (segments as f64), SplitKind::Distance))
                    .collect()
            }
        }
        SubdivisionCriterion::LongitudeDeg(step_deg) => {
            geodesic_splits_by_longitude(&g, p1, p2, azi1, s12, step_deg)
                .into_iter()
                .map(|(s, lon_target)| (s, SplitKind::Longitude(lon_target)))
                .collect()
        }
        SubdivisionCriterion::LatitudeDeg(step_deg) => {
            geodesic_splits_by_latitude(&g, p1, p2, azi1, s12, step_deg, vertex_s_m)
                .into_iter()
                .map(|(s, lat_target)| (s, SplitKind::Latitude(lat_target)))
                .collect()
        }
    };

    // Merge regular split distances with the exact Vertex (Vertex takes priority on near collisions).
    let gap_m = (config.min_point_gap_nm.max(0.1)) * METERS_PER_NM;
    let mut tagged: Vec<(f64, SplitKind)> = Vec::with_capacity(raw_splits.len() + 1);

    let active_vertex_s = if config.insert_vertex { vertex_s_m } else { None };
    if let Some(sv) = active_vertex_s {
        if sv > 1.0 && (s12 - sv) > 1.0 {
            tagged.push((sv, SplitKind::Vertex));
        }
    }

    for (s, kind) in raw_splits {
        if s <= gap_m || (s12 - s) <= gap_m {
            continue;
        }
        if let Some(sv) = active_vertex_s {
            if (s - sv).abs() < gap_m {
                continue;
            }
        }
        tagged.push((s, kind));
    }

    tagged.sort_by(|a, b| a.0.total_cmp(&b.0));

    // Deduplicate remaining close points while preserving exact vertices.
    let mut filtered: Vec<(f64, SplitKind)> = Vec::with_capacity(tagged.len());
    for item in tagged {
        if let Some(last) = filtered.last_mut() {
            if (item.0 - last.0).abs() < gap_m {
                if matches!(item.1, SplitKind::Vertex) && !matches!(last.1, SplitKind::Vertex) {
                    *last = item;
                }
                continue;
            }
        }
        filtered.push(item);
    }

    filtered
        .into_iter()
        .map(|(s, kind)| {
            let (lat, lon, _): (f64, f64, f64) = g.direct(p1.lat, p1.lon, azi1, s);
            (GeoPoint::new(lat, normalize_lon(lon)), kind)
        })
        .collect()
}

/// Finds `(distance_m, target_unwrapped_lon)` along the geodesic at clean multiples of `step_deg`.
fn geodesic_splits_by_longitude(
    g: &Geodesic,
    p1: GeoPoint,
    p2: GeoPoint,
    azi1: f64,
    s12: f64,
    step_deg: f64,
) -> Vec<(f64, f64)> {
    let dlon = shortest_lon_diff(p1.lon, p2.lon);
    if dlon.abs() < 1e-6 {
        return Vec::new();
    }

    let l1 = p1.lon;
    let l2 = l1 + dlon;
    let mid_l = 0.5 * (l1 + l2);
    let eastbound = l2 > l1;

    let targets = grid_multiples_between(l1, l2, step_deg);
    let mut splits = Vec::with_capacity(targets.len());

    for target_l in targets {
        let mut lo = 0.0;
        let mut hi = s12;
        for _ in 0..55 {
            let mid_s = 0.5 * (lo + hi);
            let (_, lon_s, _): (f64, f64, f64) = g.direct(p1.lat, p1.lon, azi1, mid_s);
            let unwrapped_l = mid_l + shortest_lon_diff(mid_l, lon_s);

            if (eastbound && unwrapped_l < target_l) || (!eastbound && unwrapped_l > target_l) {
                lo = mid_s;
            } else {
                hi = mid_s;
            }
        }
        splits.push((0.5 * (lo + hi), target_l));
    }

    splits
}

/// Finds `(distance_m, target_lat)` along the geodesic at clean multiples of `step_deg`.
fn geodesic_splits_by_latitude(
    g: &Geodesic,
    p1: GeoPoint,
    p2: GeoPoint,
    azi1: f64,
    s12: f64,
    step_deg: f64,
    vertex_s_m: Option<f64>,
) -> Vec<(f64, f64)> {
    let mut splits = Vec::new();

    if let Some(sv) = vertex_s_m {
        let (vlat, _, _): (f64, f64, f64) = g.direct(p1.lat, p1.lon, azi1, sv);
        splits.extend(bisect_geodesic_lat_branch(
            g, p1, azi1, 0.0, p1.lat, sv, vlat, step_deg,
        ));
        splits.extend(bisect_geodesic_lat_branch(
            g, p1, azi1, sv, vlat, s12, p2.lat, step_deg,
        ));
    } else {
        splits.extend(bisect_geodesic_lat_branch(
            g, p1, azi1, 0.0, p1.lat, s12, p2.lat, step_deg,
        ));
    }

    splits
}

#[allow(clippy::too_many_arguments)]
fn bisect_geodesic_lat_branch(
    g: &Geodesic,
    p1: GeoPoint,
    azi1: f64,
    s_start: f64,
    lat_start: f64,
    s_end: f64,
    lat_end: f64,
    step_deg: f64,
) -> Vec<(f64, f64)> {
    if (lat_end - lat_start).abs() < 1e-6 {
        return Vec::new();
    }
    let northbound = lat_end > lat_start;
    let targets = grid_multiples_between(lat_start, lat_end, step_deg);
    let mut out = Vec::with_capacity(targets.len());

    for target_lat in targets {
        let mut lo = s_start;
        let mut hi = s_end;
        for _ in 0..55 {
            let mid_s = 0.5 * (lo + hi);
            let (lat_s, _, _): (f64, f64, f64) = g.direct(p1.lat, p1.lon, azi1, mid_s);
            if (northbound && lat_s < target_lat) || (!northbound && lat_s > target_lat) {
                lo = mid_s;
            } else {
                hi = mid_s;
            }
        }
        out.push((0.5 * (lo + hi), target_lat));
    }
    out
}

/// Automatically subdivides a long RL (`Loxodrome`) leg (typically `> 400 NM`) along clean
/// whole-degree Longitude or Latitude lines so each resulting sub-leg is approximately
/// `config.rl_target_leg_distance_nm` (default `~300 NM`).
///
/// Chooses Longitude when the East-West component dominates (`|d_lon * cos(mid_lat)| >= |d_lat|`),
/// and Latitude when the North-South component dominates.
fn subdivide_long_rhumb_auto(
    p1: GeoPoint,
    p2: GeoPoint,
    config: &SubdivisionConfig,
) -> Vec<(GeoPoint, SplitKind)> {
    let sol = rhumb_inverse(p1, p2);
    if sol.distance_nm < 1e-6 {
        return Vec::new();
    }

    let dlon = shortest_lon_diff(p1.lon, p2.lon);
    let dlat = p2.lat - p1.lat;
    let mid_lat_rad = 0.5 * (p1.lat + p2.lat).to_radians();
    let ew_component = dlon.abs() * mid_lat_rad.cos();
    let ns_component = dlat.abs();

    let target_nm = config.rl_target_leg_distance_nm.max(50.0);
    // Avoid creating tiny stub legs near the start/end of a ~300 NM ocean RL leg.
    let stub_gap_nm = config.min_point_gap_nm.max(25.0);

    let use_longitude = ew_component >= ns_component;

    if use_longitude {
        let ideal_step = (dlon.abs() * target_nm) / sol.distance_nm;
        let step_deg = choose_clean_degree_step(ideal_step);
        let pts = subdivide_rhumb_segment(
            p1,
            p2,
            SubdivisionCriterion::LongitudeDeg(step_deg),
            stub_gap_nm,
        );
        if !pts.is_empty() {
            return pts;
        }
        // Fallback: finer whole-degree step if coarse step skipped the interval
        let finer = (ideal_step * 0.5).floor().max(1.0);
        subdivide_rhumb_segment(
            p1,
            p2,
            SubdivisionCriterion::LongitudeDeg(finer),
            config.min_point_gap_nm,
        )
    } else {
        let ideal_step = (dlat.abs() * target_nm) / sol.distance_nm;
        let step_deg = choose_clean_degree_step(ideal_step);
        let pts = subdivide_rhumb_segment(
            p1,
            p2,
            SubdivisionCriterion::LatitudeDeg(step_deg),
            stub_gap_nm,
        );
        if !pts.is_empty() {
            return pts;
        }
        let finer = (ideal_step * 0.5).floor().max(1.0);
        subdivide_rhumb_segment(
            p1,
            p2,
            SubdivisionCriterion::LatitudeDeg(finer),
            config.min_point_gap_nm,
        )
    }
}

/// Rounds an ideal angular step to a clean navigator-friendly whole degree (`1°, 2°, 3°, 4°, 5°, ...`).
fn choose_clean_degree_step(ideal_deg: f64) -> f64 {
    if ideal_deg <= 1.0 {
        return 1.0;
    }
    // Prefer standard 5° meridians/parallels when ideal step is close to 5° (e.g., 4.5°..5.5°).
    if (ideal_deg - 5.0).abs() <= 0.6 {
        return 5.0;
    }
    ideal_deg.round().max(1.0)
}

/// Generates intermediate `(GeoPoint, SplitKind)` points along a WGS84 Loxodrome.
fn subdivide_rhumb_segment(
    p1: GeoPoint,
    p2: GeoPoint,
    criterion: SubdivisionCriterion,
    min_gap_nm: f64,
) -> Vec<(GeoPoint, SplitKind)> {
    let sol = rhumb_inverse(p1, p2);
    if sol.distance_nm < 1e-6 {
        return Vec::new();
    }

    let psi1 = isometric_latitude(p1.lat.to_radians());
    let psi2 = isometric_latitude(p2.lat.to_radians());
    let dlon = shortest_lon_diff(p1.lon, p2.lon);

    let fractions: Vec<(f64, SplitKind)> = match criterion {
        SubdivisionCriterion::DistanceNm(step_nm) => {
            let segments = (sol.distance_nm / step_nm).ceil() as usize;
            if segments <= 1 {
                Vec::new()
            } else {
                (1..segments)
                    .map(|k| ((k as f64) / (segments as f64), SplitKind::Distance))
                    .collect()
            }
        }
        SubdivisionCriterion::LongitudeDeg(step_deg) => {
            if dlon.abs() < 1e-6 {
                Vec::new()
            } else {
                grid_multiples_between(p1.lon, p1.lon + dlon, step_deg)
                    .into_iter()
                    .map(|l| ((l - p1.lon) / dlon, SplitKind::Longitude(l)))
                    .collect()
            }
        }
        SubdivisionCriterion::LatitudeDeg(step_deg) => {
            if (p2.lat - p1.lat).abs() < 1e-6 {
                Vec::new()
            } else {
                grid_multiples_between(p1.lat, p2.lat, step_deg)
                    .into_iter()
                    .map(|lat| {
                        let psi = isometric_latitude(lat.to_radians());
                        ((psi - psi1) / (psi2 - psi1), SplitKind::Latitude(lat))
                    })
                    .collect()
            }
        }
    };

    let min_t = (min_gap_nm / sol.distance_nm).clamp(1e-6, 0.45);

    fractions
        .into_iter()
        .filter(|&(t, _)| t > min_t && t < 1.0 - min_t)
        .map(|(t, kind)| {
            let psi = psi1 + t * (psi2 - psi1);
            let lat = inverse_isometric_latitude(psi).to_degrees();
            let lon = normalize_lon(p1.lon + t * dlon);
            (GeoPoint::new(lat, lon), kind)
        })
        .collect()
}

/// Returns strictly interior multiples of `step` between `start` and `end`, ordered from `start` toward `end`.
fn grid_multiples_between(start: f64, end: f64, step: f64) -> Vec<f64> {
    let eps = 1e-7;
    let mut values = Vec::new();
    if end > start {
        let mut k = (start / step).floor() as i64 + 1;
        loop {
            let v = (k as f64) * step;
            if v >= end - eps {
                break;
            }
            if v > start + eps {
                values.push(v);
            }
            k += 1;
        }
    } else {
        let mut k = (start / step).ceil() as i64 - 1;
        loop {
            let v = (k as f64) * step;
            if v <= end + eps {
                break;
            }
            if v < start - eps {
                values.push(v);
            }
            k -= 1;
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rhumb_parallel_sailing_equator_one_degree() {
        // 1 degree along the WGS84 Equator = (pi / 180) * 6378137 / 1852 = 60.1077 NM
        let sol = rhumb_inverse(GeoPoint::new(0.0, 0.0), GeoPoint::new(0.0, 1.0));
        assert!((sol.course_deg - 90.0).abs() < 1e-6);
        assert!((sol.distance_nm - 60.1077).abs() < 0.01);
    }

    #[test]
    fn transpacific_gc_vertex_on_leg_and_antimeridian() {
        // Yokohama (35.0°N, 140.0°E) -> San Francisco (37.8°N, 122.4°W)
        let p1 = GeoPoint::new(35.0, 140.0);
        let p2 = GeoPoint::new(37.8, -122.4);

        assert!(crosses_antimeridian(p1.lon, p2.lon));
        let gc = geodesic_inverse(p1, p2);
        let rl = rhumb_inverse(p1, p2);
        assert!(rl.distance_nm > gc.distance_nm);

        let vtx = find_geodesic_vertex(p1, p2).expect("vertex exists");
        assert!(vtx.is_on_leg);
        assert!(vtx.point.lat > 45.0 && vtx.point.lat < 50.0);
    }

    #[test]
    fn south_atlantic_subdivision_converges_to_gc() {
        // Cape Calcanhar -> Cape Of Good Hope (from real AtoBviaC RTZ)
        let route = Route {
            name: "South Atlantic".into(),
            version: "1.0".into(),
            author: None,
            vessel_name: None,
            waypoints: vec![
                Waypoint {
                    id: 1,
                    name: "Cape Calcanhar".into(),
                    lat: -4.7833333,
                    lon: -34.9116667,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
                Waypoint {
                    id: 2,
                    name: "Cape Of Good Hope".into(),
                    lat: -34.7,
                    lon: 18.1183333,
                    leg: LegInfo {
                        geometry_type: GeometryType::Orthodrome,
                        ..LegInfo::default()
                    },
                    is_generated: false,
                    is_vertex: false,
                },
            ],
        };

        let cmp = subdivide_route(
            &route,
            &SubdivisionConfig {
                criterion: SubdivisionCriterion::LongitudeDeg(5.0),
                ..SubdivisionConfig::default()
            },
        )
        .expect("subdivision succeeds");

        assert!(cmp.added_waypoints_count >= 9);
        assert!(cmp.extra_distance_nm >= 0.0);
        assert!(cmp.extra_distance_nm < 5.0); // 5° RL chords stay very close to GC
        assert_eq!(cmp.subdivided_route.waypoints[1].name, "Long 30");
        assert!(cmp
            .subdivided_route
            .waypoints
            .iter()
            .skip(1)
            .all(|w| w.leg.geometry_type == GeometryType::Loxodrome));
    }

    #[test]
    fn long_rl_leg_over_400nm_subdivides_to_approx_300nm_by_long_or_lat() {
        // Indian Ocean E-W RL leg (~2696 NM): should split by Long into ~300 NM sub-legs
        let ew_route = Route {
            name: "Indian Ocean RL".into(),
            version: "1.0".into(),
            author: None,
            vessel_name: None,
            waypoints: vec![
                Waypoint {
                    id: 1,
                    name: "Start".into(),
                    lat: -20.6705,
                    lon: 57.993,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
                Waypoint {
                    id: 2,
                    name: "End".into(),
                    lat: 6.045,
                    lon: 94.725,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
            ],
        };
        let cmp_ew = subdivide_route(&ew_route, &SubdivisionConfig::default()).unwrap();
        assert!(cmp_ew.added_waypoints_count >= 6);
        assert!(cmp_ew.subdivided_route.waypoints[1].name.starts_with("Long "));
        let avg_ew = cmp_ew.subdivided_total_nm / (cmp_ew.subdivided_legs.len() as f64);
        assert!(avg_ew > 220.0 && avg_ew < 360.0);

        // North-South RL leg (~900 NM): should split by Lat into ~300 NM sub-legs
        let ns_route = Route {
            name: "SCS N-S RL".into(),
            version: "1.0".into(),
            author: None,
            vessel_name: None,
            waypoints: vec![
                Waypoint {
                    id: 1,
                    name: "South".into(),
                    lat: 5.0,
                    lon: 112.0,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
                Waypoint {
                    id: 2,
                    name: "North".into(),
                    lat: 20.0,
                    lon: 114.0,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
            ],
        };
        let cmp_ns = subdivide_route(&ns_route, &SubdivisionConfig::default()).unwrap();
        assert!(cmp_ns.added_waypoints_count >= 2);
        assert_eq!(cmp_ns.subdivided_route.waypoints[1].name, "Lat 10");
        assert_eq!(cmp_ns.subdivided_route.waypoints[2].name, "Lat 15");
    }
}
