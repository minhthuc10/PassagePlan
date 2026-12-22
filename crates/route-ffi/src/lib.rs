//! UniFFI v0.29 Proc-Macro Bridge (`route-ffi`).
//!
//! Exposes `route-core` to Swift (iOS/macOS) and Kotlin (Android) with zero `.udl` file
//! duplication. All FFI types use fixed-width primitives (`u32`, `f64`, `bool`, `String`).

use thiserror::Error;

use route_core::error::CoreError;
use route_core::exporter::{
    export_furuno_txt, export_jrc_csv, export_passage_xlsx, export_rtz_xml,
    format_lat_dd_mm_mmm, format_lon_ddd_mm_mmm, FurunoExportOptions, JrcExportOptions,
};
use route_core::geodesy::{
    subdivide_route, ComputedLeg, GeoPoint, RouteComparison, SubdivisionConfig,
    SubdivisionCriterion, VertexInfo,
};
use route_core::rtz_parser::{parse_rtz_str, GeometryType, LegInfo, Route, Waypoint};
use route_core::{validate_route_sanity, RouteWarning, WarningCode};

uniffi::setup_scaffolding!();

// ---------------------------------------------------------------------------
// FFI Error Type
// ---------------------------------------------------------------------------

#[derive(Debug, Error, uniffi::Error)]
pub enum RouteFfiError {
    #[error("RTZ XML parse error: {reason}")]
    XmlParse { reason: String },

    #[error("Invalid route: {reason}")]
    InvalidRoute { reason: String },

    #[error("Invalid coordinate at WP {waypoint_id}: ({lat}, {lon})")]
    InvalidCoordinate {
        waypoint_id: String,
        lat: f64,
        lon: f64,
    },

    #[error("Invalid subdivision config: {reason}")]
    InvalidConfig { reason: String },

    #[error("Export failed: {reason}")]
    ExportFailed { reason: String },
}

impl From<CoreError> for RouteFfiError {
    fn from(err: CoreError) -> Self {
        match err {
            CoreError::XmlParse(reason) => Self::XmlParse { reason },
            CoreError::InvalidRoute(reason) => Self::InvalidRoute { reason },
            CoreError::InvalidCoordinate {
                waypoint_id,
                lat,
                lon,
            } => Self::InvalidCoordinate {
                waypoint_id,
                lat,
                lon,
            },
            CoreError::InvalidSubdivisionConfig(reason) => Self::InvalidConfig { reason },
            CoreError::Export(reason) => Self::ExportFailed { reason },
            CoreError::Io(e) => Self::ExportFailed {
                reason: e.to_string(),
            },
        }
    }
}

// ---------------------------------------------------------------------------
// FFI Enums & Records
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiGeometryType {
    Loxodrome,
    Orthodrome,
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum FfiSubdivisionCriterion {
    DistanceNm { step_nm: f64 },
    LongitudeDeg { step_deg: f64 },
    LatitudeDeg { step_deg: f64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiWarningCode {
    ZeroLengthLeg,
    AntiMeridianCrossing,
    SharpCourseAlteration,
    TurnRadiusExceedsHalfLeg,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiSubdivisionConfig {
    pub criterion: FfiSubdivisionCriterion,
    pub min_leg_distance_nm: f64,
    pub only_orthodrome: bool,
    pub subdivide_long_rl: bool,
    pub rl_max_leg_distance_nm: f64,
    pub rl_target_leg_distance_nm: f64,
    pub insert_vertex: bool,
    pub min_point_gap_nm: f64,
    pub service_speed_knots: Option<f64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiWaypoint {
    pub id: u32,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub lat_dmm: String,
    pub lon_dmm: String,
    pub geometry_type: FfiGeometryType,
    pub turn_radius_nm: Option<f64>,
    pub speed_knots: Option<f64>,
    pub port_xtd_nm: Option<f64>,
    pub starboard_xtd_nm: Option<f64>,
    pub is_generated: bool,
    pub is_vertex: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiRoute {
    pub name: String,
    pub version: String,
    pub author: Option<String>,
    pub vessel_name: Option<String>,
    pub waypoints: Vec<FfiWaypoint>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiVertexInfo {
    pub lat: f64,
    pub lon: f64,
    pub lat_dmm: String,
    pub lon_dmm: String,
    pub distance_from_start_nm: f64,
    pub is_on_leg: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiComputedLeg {
    pub leg_index: u32,
    pub from_wp_id: u32,
    pub to_wp_id: u32,
    pub from_name: String,
    pub to_name: String,
    pub geometry_type: FfiGeometryType,
    pub initial_course_deg: f64,
    pub final_course_deg: f64,
    pub distance_nm: f64,
    pub crosses_antimeridian: bool,
    pub vertex: Option<FfiVertexInfo>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiRouteWarning {
    pub waypoint_id: u32,
    pub code: FfiWarningCode,
    pub message: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiRouteComparison {
    pub original_route: FfiRoute,
    pub subdivided_route: FfiRoute,
    pub original_legs: Vec<FfiComputedLeg>,
    pub subdivided_legs: Vec<FfiComputedLeg>,
    pub original_total_nm: f64,
    pub subdivided_total_nm: f64,
    pub extra_distance_nm: f64,
    pub extra_distance_percent: f64,
    pub extra_time_hours: Option<f64>,
    pub added_waypoints_count: u32,
    pub vertices_on_route: Vec<FfiVertexInfo>,
    pub warnings: Vec<FfiRouteWarning>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiJrcExportOptions {
    pub default_port_xtd_nm: f64,
    pub default_stbd_xtd_nm: f64,
    pub default_arrival_radius_nm: f64,
    pub default_speed_knots: f64,
    pub default_rot_deg_per_min: f64,
    pub default_turn_radius_nm: f64,
    pub time_zone: String,
    pub time_zone_hemi: String,
    pub max_wp_name_len: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiFurunoExportOptions {
    pub max_power: u32,
    pub speed_max_knots: f64,
    pub speed_min_knots: f64,
    pub default_speed_knots: f64,
    pub default_turn_radius_nm: f64,
    pub default_channel_limit_m: u32,
    pub fixed_wp_name_len: u32,
    pub etd_year: u32,
    pub etd_month: u32,
    pub etd_day: u32,
    pub etd_hour: u32,
    pub etd_minute: u32,
}

// ---------------------------------------------------------------------------
// Exported UniFFI Functions
// ---------------------------------------------------------------------------

/// Parses an IEC 61174 Annex S `.rtz` XML string into a structured route.
#[uniffi::export]
pub fn parse_rtz(xml_content: String) -> Result<FfiRoute, RouteFfiError> {
    let route = parse_rtz_str(&xml_content)?;
    Ok(route.into())
}

/// Parses an `.rtz` XML string, runs WGS84 geodesy + auto leg subdivision + vertex insertion,
/// converts GC sub-legs to RL, and computes distance comparison & bridge sanity warnings.
#[uniffi::export]
pub fn process_rtz_route(
    xml_content: String,
    config: FfiSubdivisionConfig,
) -> Result<FfiRouteComparison, RouteFfiError> {
    let route = parse_rtz_str(&xml_content)?;
    let core_config: SubdivisionConfig = config.into();
    let cmp = subdivide_route(&route, &core_config)?;
    let warnings = validate_route_sanity(&cmp.subdivided_route);
    Ok(into_ffi_comparison(cmp, warnings))
}

/// Exports a route to exact JRC ECDIS Route Sheet CSV format.
#[uniffi::export]
pub fn export_route_jrc_csv(
    route: FfiRoute,
    options: FfiJrcExportOptions,
) -> Result<String, RouteFfiError> {
    let core_route: Route = route.into();
    let core_opts = JrcExportOptions {
        default_port_xtd_nm: options.default_port_xtd_nm,
        default_stbd_xtd_nm: options.default_stbd_xtd_nm,
        default_arrival_radius_nm: options.default_arrival_radius_nm,
        default_speed_knots: options.default_speed_knots,
        default_rot_deg_per_min: options.default_rot_deg_per_min,
        default_turn_radius_nm: options.default_turn_radius_nm,
        time_zone: options.time_zone,
        time_zone_hemi: options.time_zone_hemi.chars().next().unwrap_or('E'),
        max_wp_name_len: options.max_wp_name_len as usize,
    };
    Ok(export_jrc_csv(&core_route, &core_opts)?)
}

/// Exports a route to exact Furuno ECDIS tab-delimited TXT format.
#[uniffi::export]
pub fn export_route_furuno_txt(
    route: FfiRoute,
    options: FfiFurunoExportOptions,
) -> Result<String, RouteFfiError> {
    let core_route: Route = route.into();
    let core_opts = FurunoExportOptions {
        max_power: options.max_power,
        speed_max_knots: options.speed_max_knots,
        speed_min_knots: options.speed_min_knots,
        default_speed_knots: options.default_speed_knots,
        default_turn_radius_nm: options.default_turn_radius_nm,
        default_channel_limit_m: options.default_channel_limit_m,
        fixed_wp_name_len: options.fixed_wp_name_len as usize,
        etd_year: options.etd_year,
        etd_month: options.etd_month,
        etd_day: options.etd_day,
        etd_hour: options.etd_hour,
        etd_minute: options.etd_minute,
    };
    Ok(export_furuno_txt(&core_route, &core_opts)?)
}

/// Exports a route to IEC 61174 Annex S `.rtz` XML format.
#[uniffi::export]
pub fn export_route_rtz_xml(route: FfiRoute) -> Result<String, RouteFfiError> {
    let core_route: Route = route.into();
    Ok(export_rtz_xml(&core_route)?)
}

/// Exports a route to an Excel `.xlsx` workbook matching the Passage Plan waypoint template.
#[uniffi::export]
pub fn export_route_xlsx(route: FfiRoute) -> Result<Vec<u8>, RouteFfiError> {
    let core_route: Route = route.into();
    Ok(export_passage_xlsx(&core_route)?)
}

// ---------------------------------------------------------------------------
// Internal Conversions (`route-core` <-> `route-ffi`)
// ---------------------------------------------------------------------------

impl From<GeometryType> for FfiGeometryType {
    fn from(g: GeometryType) -> Self {
        match g {
            GeometryType::Loxodrome => Self::Loxodrome,
            GeometryType::Orthodrome => Self::Orthodrome,
        }
    }
}

impl From<FfiGeometryType> for GeometryType {
    fn from(g: FfiGeometryType) -> Self {
        match g {
            FfiGeometryType::Loxodrome => Self::Loxodrome,
            FfiGeometryType::Orthodrome => Self::Orthodrome,
        }
    }
}

impl From<FfiSubdivisionConfig> for SubdivisionConfig {
    fn from(c: FfiSubdivisionConfig) -> Self {
        let criterion = match c.criterion {
            FfiSubdivisionCriterion::DistanceNm { step_nm } => {
                SubdivisionCriterion::DistanceNm(step_nm)
            }
            FfiSubdivisionCriterion::LongitudeDeg { step_deg } => {
                SubdivisionCriterion::LongitudeDeg(step_deg)
            }
            FfiSubdivisionCriterion::LatitudeDeg { step_deg } => {
                SubdivisionCriterion::LatitudeDeg(step_deg)
            }
        };
        Self {
            criterion,
            min_leg_distance_nm: c.min_leg_distance_nm,
            only_orthodrome: c.only_orthodrome,
            subdivide_long_rl: c.subdivide_long_rl,
            rl_max_leg_distance_nm: c.rl_max_leg_distance_nm,
            rl_target_leg_distance_nm: c.rl_target_leg_distance_nm,
            insert_vertex: c.insert_vertex,
            min_point_gap_nm: c.min_point_gap_nm,
            service_speed_knots: c.service_speed_knots,
        }
    }
}

impl From<Waypoint> for FfiWaypoint {
    fn from(w: Waypoint) -> Self {
        Self {
            id: w.id,
            name: w.name,
            lat: w.lat,
            lon: w.lon,
            lat_dmm: format_lat_dd_mm_mmm(w.lat),
            lon_dmm: format_lon_ddd_mm_mmm(w.lon),
            geometry_type: w.leg.geometry_type.into(),
            turn_radius_nm: w.leg.turn_radius_nm,
            speed_knots: w.leg.speed_knots,
            port_xtd_nm: w.leg.port_xtd_nm,
            starboard_xtd_nm: w.leg.starboard_xtd_nm,
            is_generated: w.is_generated,
            is_vertex: w.is_vertex,
        }
    }
}

impl From<FfiWaypoint> for Waypoint {
    fn from(w: FfiWaypoint) -> Self {
        Self {
            id: w.id,
            name: w.name,
            lat: w.lat,
            lon: w.lon,
            leg: LegInfo {
                geometry_type: w.geometry_type.into(),
                turn_radius_nm: w.turn_radius_nm,
                speed_knots: w.speed_knots,
                port_xtd_nm: w.port_xtd_nm,
                starboard_xtd_nm: w.starboard_xtd_nm,
            },
            is_generated: w.is_generated,
            is_vertex: w.is_vertex,
        }
    }
}

impl From<Route> for FfiRoute {
    fn from(r: Route) -> Self {
        Self {
            name: r.name,
            version: r.version,
            author: r.author,
            vessel_name: r.vessel_name,
            waypoints: r.waypoints.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<FfiRoute> for Route {
    fn from(r: FfiRoute) -> Self {
        Self {
            name: r.name,
            version: r.version,
            author: r.author,
            vessel_name: r.vessel_name,
            waypoints: r.waypoints.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<VertexInfo> for FfiVertexInfo {
    fn from(v: VertexInfo) -> Self {
        let GeoPoint { lat, lon } = v.point;
        Self {
            lat,
            lon,
            lat_dmm: format_lat_dd_mm_mmm(lat),
            lon_dmm: format_lon_ddd_mm_mmm(lon),
            distance_from_start_nm: v.distance_from_start_nm,
            is_on_leg: v.is_on_leg,
        }
    }
}

impl From<ComputedLeg> for FfiComputedLeg {
    fn from(l: ComputedLeg) -> Self {
        Self {
            leg_index: l.leg_index as u32,
            from_wp_id: l.from_wp_id,
            to_wp_id: l.to_wp_id,
            from_name: l.from_name,
            to_name: l.to_name,
            geometry_type: l.geometry_type.into(),
            initial_course_deg: l.initial_course_deg,
            final_course_deg: l.final_course_deg,
            distance_nm: l.distance_nm,
            crosses_antimeridian: l.crosses_antimeridian,
            vertex: l.vertex.map(Into::into),
        }
    }
}

impl From<WarningCode> for FfiWarningCode {
    fn from(c: WarningCode) -> Self {
        match c {
            WarningCode::ZeroLengthLeg => Self::ZeroLengthLeg,
            WarningCode::AntiMeridianCrossing => Self::AntiMeridianCrossing,
            WarningCode::SharpCourseAlteration => Self::SharpCourseAlteration,
            WarningCode::TurnRadiusExceedsHalfLeg => Self::TurnRadiusExceedsHalfLeg,
        }
    }
}

impl From<RouteWarning> for FfiRouteWarning {
    fn from(w: RouteWarning) -> Self {
        Self {
            waypoint_id: w.waypoint_id,
            code: w.code.into(),
            message: w.message,
        }
    }
}

fn into_ffi_comparison(cmp: RouteComparison, warnings: Vec<RouteWarning>) -> FfiRouteComparison {
    FfiRouteComparison {
        original_route: cmp.original_route.into(),
        subdivided_route: cmp.subdivided_route.into(),
        original_legs: cmp.original_legs.into_iter().map(Into::into).collect(),
        subdivided_legs: cmp.subdivided_legs.into_iter().map(Into::into).collect(),
        original_total_nm: cmp.original_total_nm,
        subdivided_total_nm: cmp.subdivided_total_nm,
        extra_distance_nm: cmp.extra_distance_nm,
        extra_distance_percent: cmp.extra_distance_percent,
        extra_time_hours: cmp.extra_time_hours,
        added_waypoints_count: cmp.added_waypoints_count as u32,
        vertices_on_route: cmp.vertices_on_route.into_iter().map(Into::into).collect(),
        warnings: warnings.into_iter().map(Into::into).collect(),
    }
}
