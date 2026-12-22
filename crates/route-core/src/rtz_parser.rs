//! IEC 61174 Annex S (`.rtz` v1.0 / v1.1 / v1.2) XML Route Parser.
//!
//! # IEC 61174 Annex S Semantics
//! - Each `<waypoint>` contains `<position lat="..." lon="..." />` and an optional `<leg ... />`.
//! - By standard, `<leg>` attached to waypoint `i` describes the **incoming leg**
//!   from `waypoint[i - 1]` to `waypoint[i]`.
//! - Any attributes omitted on a waypoint/leg fall back to `<defaultWaypoint>` if present.
//! - Planned speed may appear either on `<leg speedMax/planSpeed>` or inside `<schedules>`.
//! - Vendor-specific `<extensions>` (e.g., Transas ActivePath, JRC, Furuno) are safely ignored.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use quick_xml::de::from_str;
use serde::{Deserialize, Deserializer, Serialize};

use crate::error::{CoreError, CoreResult};

/// Geometry type of a maritime route leg (IEC 61174 Annex S).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeometryType {
    /// Rhumb Line (constant true course on Mercator projection / WGS84 ellipsoid).
    Loxodrome,
    /// Great Circle / Geodesic (shortest path on WGS84 ellipsoid).
    Orthodrome,
}

impl GeometryType {
    pub fn as_ecdis_code(self) -> &'static str {
        match self {
            GeometryType::Loxodrome => "RL",
            GeometryType::Orthodrome => "GC",
        }
    }

    fn from_rtz_str(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "orthodrome" | "gc" | "greatcircle" | "great circle" => GeometryType::Orthodrome,
            _ => GeometryType::Loxodrome,
        }
    }
}

/// Leg parameters belonging to the leg arriving at a waypoint (`WP[i-1] -> WP[i]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LegInfo {
    pub geometry_type: GeometryType,
    /// Turn radius at the waypoint in Nautical Miles (NM).
    pub turn_radius_nm: Option<f64>,
    /// Planned speed on this leg in Knots (kn).
    pub speed_knots: Option<f64>,
    /// Port cross-track distance limit in NM.
    pub port_xtd_nm: Option<f64>,
    /// Starboard cross-track distance limit in NM.
    pub starboard_xtd_nm: Option<f64>,
}

impl Default for LegInfo {
    fn default() -> Self {
        Self {
            geometry_type: GeometryType::Loxodrome,
            turn_radius_nm: None,
            speed_knots: None,
            port_xtd_nm: None,
            starboard_xtd_nm: None,
        }
    }
}

/// Canonical waypoint model used across the entire core engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Waypoint {
    pub id: u32,
    pub name: String,
    /// Latitude in decimal degrees `[-90.0, +90.0]` (+North, -South).
    pub lat: f64,
    /// Longitude in decimal degrees `[-180.0, +180.0]` (+East, -West).
    pub lon: f64,
    /// Incoming leg properties (`WP[i-1] -> WP[i]`).
    pub leg: LegInfo,
    /// True if this waypoint was synthesized by Auto Leg Subdivision.
    pub is_generated: bool,
    /// True if this waypoint is the exact Great Circle Vertex.
    pub is_vertex: bool,
}

/// Parsed maritime route.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Route {
    pub name: String,
    pub version: String,
    pub author: Option<String>,
    pub vessel_name: Option<String>,
    pub waypoints: Vec<Waypoint>,
}

// ---------------------------------------------------------------------------
// Serde XML Wire Structs (IEC 61174 Annex S)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct XmlRoute {
    #[serde(rename = "@version", default = "default_version")]
    version: String,
    #[serde(rename = "routeInfo", default)]
    route_info: Option<XmlRouteInfo>,
    #[serde(rename = "waypoints")]
    waypoints: XmlWaypoints,
    #[serde(rename = "schedules", default)]
    schedules: Option<XmlSchedules>,
}

fn default_version() -> String {
    "1.0".to_string()
}

#[derive(Debug, Deserialize, Default)]
struct XmlRouteInfo {
    #[serde(rename = "@routeName", default)]
    route_name: Option<String>,
    #[serde(rename = "@routeAuthor", default)]
    route_author: Option<String>,
    #[serde(rename = "@vesselName", default)]
    vessel_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct XmlWaypoints {
    #[serde(rename = "defaultWaypoint", default)]
    default_waypoint: Option<XmlDefaultWaypoint>,
    #[serde(rename = "waypoint", default)]
    items: Vec<XmlWaypoint>,
}

#[derive(Debug, Deserialize, Default)]
struct XmlDefaultWaypoint {
    #[serde(rename = "@radius", default, deserialize_with = "deserialize_opt_f64")]
    radius: Option<f64>,
    #[serde(rename = "leg", default)]
    leg: Option<XmlLeg>,
}

#[derive(Debug, Deserialize)]
struct XmlWaypoint {
    #[serde(rename = "@id")]
    id: String,
    #[serde(rename = "@name", default)]
    name: Option<String>,
    #[serde(rename = "@radius", default, deserialize_with = "deserialize_opt_f64")]
    radius: Option<f64>,
    #[serde(rename = "position")]
    position: XmlPosition,
    #[serde(rename = "leg", default)]
    leg: Option<XmlLeg>,
}

#[derive(Debug, Deserialize)]
struct XmlPosition {
    #[serde(rename = "@lat")]
    lat: f64,
    #[serde(rename = "@lon")]
    lon: f64,
}

#[derive(Debug, Deserialize, Default)]
struct XmlLeg {
    #[serde(rename = "@geometryType", default)]
    geometry_type: Option<String>,
    #[serde(
        rename = "@portsideXTD",
        default,
        deserialize_with = "deserialize_opt_f64"
    )]
    portside_xtd: Option<f64>,
    #[serde(
        rename = "@starboardXTD",
        default,
        deserialize_with = "deserialize_opt_f64"
    )]
    starboard_xtd: Option<f64>,
    #[serde(rename = "@speedMax", default, deserialize_with = "deserialize_opt_f64")]
    speed_max: Option<f64>,
    #[serde(rename = "@speedMin", default, deserialize_with = "deserialize_opt_f64")]
    speed_min: Option<f64>,
    /// Non-standard attribute emitted by some route planners (e.g., NavStation / Transas).
    #[serde(rename = "@planSpeed", default, deserialize_with = "deserialize_opt_f64")]
    plan_speed: Option<f64>,
}

#[derive(Debug, Deserialize, Default)]
struct XmlSchedules {
    #[serde(rename = "schedule", default)]
    schedules: Vec<XmlSchedule>,
}

#[derive(Debug, Deserialize, Default)]
struct XmlSchedule {
    #[serde(rename = "manual", default)]
    manual: Option<XmlScheduleSection>,
    #[serde(rename = "calculated", default)]
    calculated: Option<XmlScheduleSection>,
}

#[derive(Debug, Deserialize, Default)]
struct XmlScheduleSection {
    /// IEC 61174 RTZ 1.0 contained the typo `sheduleElement`; v1.1+ uses `scheduleElement`.
    #[serde(rename = "scheduleElement", alias = "sheduleElement", default)]
    elements: Vec<XmlScheduleElement>,
}

#[derive(Debug, Deserialize)]
struct XmlScheduleElement {
    #[serde(rename = "@waypointId")]
    waypoint_id: String,
    #[serde(rename = "@speed", default, deserialize_with = "deserialize_opt_f64")]
    speed: Option<f64>,
}

/// Tolerates empty XML attributes such as `radius=""` emitted by some ECDIS exporters.
fn deserialize_opt_f64<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<String>::deserialize(deserializer)?;
    match opt {
        None => Ok(None),
        Some(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                trimmed
                    .parse::<f64>()
                    .map(Some)
                    .map_err(serde::de::Error::custom)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Public Parsing API
// ---------------------------------------------------------------------------

/// Parses an `.rtz` file from disk.
pub fn parse_rtz_file<P: AsRef<Path>>(path: P) -> CoreResult<Route> {
    let xml_content = fs::read_to_string(path)?;
    parse_rtz_str(&xml_content)
}

/// Parses an `.rtz` XML document from a UTF-8 string (also strips UTF-8 BOM if present).
pub fn parse_rtz_str(xml: &str) -> CoreResult<Route> {
    let cleaned = xml.trim_start_matches('\u{feff}').trim();
    if cleaned.is_empty() {
        return Err(CoreError::InvalidRoute("Empty RTZ document".to_string()));
    }

    let doc: XmlRoute = from_str(cleaned).map_err(|e| CoreError::XmlParse(e.to_string()))?;

    if doc.waypoints.items.is_empty() {
        return Err(CoreError::InvalidRoute(
            "RTZ document contains no waypoints".to_string(),
        ));
    }

    // Build waypoint_id -> speed lookup from the first schedule (manual overrides calculated).
    let mut schedule_speeds: HashMap<String, f64> = HashMap::new();
    if let Some(schedules) = doc.schedules {
        if let Some(first) = schedules.schedules.into_iter().next() {
            if let Some(calc) = first.calculated {
                for el in calc.elements {
                    if let Some(spd) = el.speed {
                        schedule_speeds.insert(el.waypoint_id, spd);
                    }
                }
            }
            if let Some(manual) = first.manual {
                for el in manual.elements {
                    if let Some(spd) = el.speed {
                        schedule_speeds.insert(el.waypoint_id, spd);
                    }
                }
            }
        }
    }

    let default_radius = doc
        .waypoints
        .default_waypoint
        .as_ref()
        .and_then(|d| d.radius);
    let default_leg = doc
        .waypoints
        .default_waypoint
        .as_ref()
        .and_then(|d| d.leg.as_ref());

    let mut waypoints = Vec::with_capacity(doc.waypoints.items.len());
    for (idx, wp) in doc.waypoints.items.into_iter().enumerate() {
        let lat = wp.position.lat;
        let lon = wp.position.lon;

        if !lat.is_finite() || !lon.is_finite() || !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon)
        {
            return Err(CoreError::InvalidCoordinate {
                waypoint_id: wp.id,
                lat,
                lon,
            });
        }

        let numeric_id = wp.id.trim().parse::<u32>().unwrap_or((idx + 1) as u32);
        let wp_leg = wp.leg.as_ref();

        let geometry_type = wp_leg
            .and_then(|l| l.geometry_type.as_deref())
            .or_else(|| default_leg.and_then(|l| l.geometry_type.as_deref()))
            .map(GeometryType::from_rtz_str)
            .unwrap_or(GeometryType::Loxodrome);

        let turn_radius_nm = wp.radius.or(default_radius);

        let port_xtd_nm = wp_leg
            .and_then(|l| l.portside_xtd)
            .or_else(|| default_leg.and_then(|l| l.portside_xtd));

        let starboard_xtd_nm = wp_leg
            .and_then(|l| l.starboard_xtd)
            .or_else(|| default_leg.and_then(|l| l.starboard_xtd));

        let speed_knots = schedule_speeds
            .get(&wp.id)
            .copied()
            .or_else(|| wp_leg.and_then(|l| l.plan_speed.or(l.speed_max).or(l.speed_min)))
            .or_else(|| default_leg.and_then(|l| l.plan_speed.or(l.speed_max).or(l.speed_min)));

        let name = wp
            .name
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        waypoints.push(Waypoint {
            id: numeric_id,
            name,
            lat,
            lon,
            leg: LegInfo {
                geometry_type,
                turn_radius_nm,
                speed_knots,
                port_xtd_nm,
                starboard_xtd_nm,
            },
            is_generated: false,
            is_vertex: false,
        });
    }

    let route_info = doc.route_info.unwrap_or_default();
    let route_name = route_info
        .route_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unnamed Route".to_string());

    Ok(Route {
        name: route_name,
        version: doc.version,
        author: route_info.route_author,
        vessel_name: route_info.vessel_name,
        waypoints,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RTZ: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<route version="1.0" xmlns="http://www.cirm.org/RTZ/1/0">
  <routeInfo routeName="Sao Luiz - Qingdao" />
  <waypoints>
    <defaultWaypoint radius="0.5">
      <leg portsideXTD="0.2" starboardXTD="0.2" geometryType="Loxodrome" />
    </defaultWaypoint>
    <waypoint id="17" name="Cape Calcanhar">
      <position lat="-4.7833333" lon="-34.9116667" />
      <leg geometryType="Loxodrome" />
    </waypoint>
    <waypoint id="18" name="Cape Of Good Hope" radius="1.0">
      <position lat="-34.7" lon="18.1183333" />
      <leg geometryType="Orthodrome" planSpeed="14.5" />
    </waypoint>
  </waypoints>
</route>"#;

    #[test]
    fn parses_rtz_with_defaults_and_orthodrome() {
        let route = parse_rtz_str(SAMPLE_RTZ).expect("valid RTZ");
        assert_eq!(route.name, "Sao Luiz - Qingdao");
        assert_eq!(route.waypoints.len(), 2);
        assert_eq!(route.waypoints[0].leg.turn_radius_nm, Some(0.5));
        assert_eq!(route.waypoints[0].leg.port_xtd_nm, Some(0.2));
        assert_eq!(route.waypoints[1].leg.geometry_type, GeometryType::Orthodrome);
        assert_eq!(route.waypoints[1].leg.turn_radius_nm, Some(1.0));
        assert_eq!(route.waypoints[1].leg.speed_knots, Some(14.5));
    }
}
