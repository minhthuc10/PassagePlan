//! ECDIS Route Exporters matching real shipboard import specifications:
//!
//! 1. **JRC ECDIS Route Sheet CSV** (`JAN-701B / 901B / 7201 / 9201`):
//!    - 4-line `// ` header block (`// ROUTE SHEET exported by JRC ECDIS.`, `<Normal>`, 17 columns)
//!    - 0-based `WPT No.` (`000`, `001`, ...)
//!    - Latitude and Longitude split across 3 CSV columns each (`DD,MM.MMM,N/S` and `DDD,MM.MMM,E/W`)
//!    - Incoming leg parameters (`PORT,STBD,Arr. Rad,Speed,Sail,ROT,Turn Rad`) set to `***` on `WP 000`
//!    - Time zone split across 2 columns (`00:00,E`), `Name` up to 32 ASCII chars, CRLF line endings
//!
//! 2. **Furuno ECDIS Route Table TXT** (`FMD-3200 / FMD-3300 / FEA-2107 / FEA-2807`):
//!    - Tab-delimited (`\t`) ASCII with 5-line Furuno header (`MAX_POWER`, `ETD/ETA`, 17-column table)
//!    - Fixed 8-character right-padded `NAME` field
//!    - Space-separated coordinates (`DD MM.MMM N/S`, `DDD MM.MMM E/W`)
//!    - `LEG_TYPE` as `RHUMBLINE` or `GREATCIRCLE`
//!    - Zero-padded numeric columns (`TURN_RADIUS`, `CHN_LIMIT` in meters, `PLANNED_SPEED`, `COURSE`, `LENGTH`, fuel/ETA)
//!    - CRLF line endings without trailing blank line

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::geodesy::{compute_route_legs, ComputedLeg, METERS_PER_NM};
use crate::rtz_parser::{GeometryType, Route};

// ---------------------------------------------------------------------------
// Coordinate Formatting Helpers
// ---------------------------------------------------------------------------

/// Splits latitude into `(degrees, minutes, hemisphere)` with 60.000-minute rollover protection.
pub fn split_lat_dmh(lat: f64) -> (u32, f64, char) {
    let hemi = if lat >= 0.0 { 'N' } else { 'S' };
    let (deg, min) = split_deg_min_rounded(lat.abs(), 3);
    (deg, min, hemi)
}

/// Splits longitude into `(degrees, minutes, hemisphere)` with 60.000-minute rollover protection.
pub fn split_lon_dmh(lon: f64) -> (u32, f64, char) {
    let hemi = if lon >= 0.0 { 'E' } else { 'W' };
    let (deg, min) = split_deg_min_rounded(lon.abs(), 3);
    (deg, min, hemi)
}

/// Formats decimal degrees latitude as `DD-MM.MMM N/S` (for CLI / UI display).
pub fn format_lat_dd_mm_mmm(lat: f64) -> String {
    let (deg, min, hemi) = split_lat_dmh(lat);
    format!("{deg:02}-{min:06.3} {hemi}")
}

/// Formats decimal degrees longitude as `DDD-MM.MMM E/W` (for CLI / UI display).
pub fn format_lon_ddd_mm_mmm(lon: f64) -> String {
    let (deg, min, hemi) = split_lon_dmh(lon);
    format!("{deg:03}-{min:06.3} {hemi}")
}

/// Formats latitude in Furuno space-separated format: `DD MM.MMM N/S`.
pub fn format_lat_furuno(lat: f64) -> String {
    let (deg, min, hemi) = split_lat_dmh(lat);
    format!("{deg:02} {min:06.3} {hemi}")
}

/// Formats longitude in Furuno space-separated format: `DDD MM.MMM E/W`.
pub fn format_lon_furuno(lon: f64) -> String {
    let (deg, min, hemi) = split_lon_dmh(lon);
    format!("{deg:03} {min:06.3} {hemi}")
}

fn split_deg_min_rounded(abs_deg: f64, decimals: u32) -> (u32, f64) {
    let scale = 10_f64.powi(decimals as i32);
    let mut deg = abs_deg.floor() as u32;
    let raw_min = (abs_deg - (deg as f64)) * 60.0;
    let mut rounded_min = (raw_min * scale).round() / scale;

    if rounded_min >= 60.0 {
        deg += 1;
        rounded_min = 0.0;
    }
    (deg, rounded_min)
}

/// Sanitizes waypoint / route labels for legacy ECDIS ASCII parsers.
/// Strips delimiters, control characters, and truncates to `max_len` ASCII characters.
pub fn sanitize_ecdis_name(input: &str, max_len: usize, forbidden_delimiter: char) -> String {
    let cleaned: String = input
        .chars()
        .filter(|&c| {
            c.is_ascii() && !c.is_control() && c != forbidden_delimiter && c != '"' && c != '\''
        })
        .collect();
    cleaned.trim().chars().take(max_len).collect()
}

// ---------------------------------------------------------------------------
// JRC ECDIS Route Sheet CSV Exporter (JAN-701B / 901B / 7201 / 9201)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JrcExportOptions {
    /// Default port XTD limit (NM) if unspecified on a leg.
    pub default_port_xtd_nm: f64,
    /// Default starboard XTD limit (NM) if unspecified on a leg.
    pub default_stbd_xtd_nm: f64,
    /// Default arrival radius (NM).
    pub default_arrival_radius_nm: f64,
    /// Default planned speed (kn) if unspecified on a leg.
    pub default_speed_knots: f64,
    /// Default rate of turn (deg/min).
    pub default_rot_deg_per_min: f64,
    /// Default turn radius (NM) if unspecified on a waypoint.
    pub default_turn_radius_nm: f64,
    /// Time zone offset formatted as `HH:MM` (e.g., `"00:00"`).
    pub time_zone: String,
    /// Time zone direction (`'E'` or `'W'`).
    pub time_zone_hemi: char,
    /// Maximum waypoint name length (JRC ECDIS truncates at 32 ASCII chars).
    pub max_wp_name_len: usize,
}

impl Default for JrcExportOptions {
    fn default() -> Self {
        Self {
            default_port_xtd_nm: 0.10,
            default_stbd_xtd_nm: 0.10,
            default_arrival_radius_nm: 0.50,
            default_speed_knots: 10.5,
            default_rot_deg_per_min: 5.50,
            default_turn_radius_nm: 2.50,
            time_zone: "00:00".to_string(),
            time_zone_hemi: 'E',
            max_wp_name_len: 32,
        }
    }
}

/// Exports a route into the exact JRC ECDIS Route Sheet CSV format.
///
/// Header (4 lines, CRLF):
/// ```text
/// // ROUTE SHEET exported by JRC ECDIS.
/// // <<NOTE>>This strings // indicate comment column/cells. You can edit freely.
/// // Exported r,<Normal>,Exported route
/// // WPT No.,LAT,,,LON,,,PORT[NM],STBD[NM],Arr. Rad[NM],Speed[kn],Sail(RL/GC),ROT[deg/min],Turn Rad[NM],Time Zone,,Name
/// ```
/// Waypoint `000` uses `***` for incoming leg columns (7..=13). Subsequent waypoints (`001..N`)
/// populate their incoming leg (`WP[i-1] -> WP[i]`) parameters.
pub fn export_jrc_csv(route: &Route, options: &JrcExportOptions) -> CoreResult<String> {
    if route.waypoints.is_empty() {
        return Err(CoreError::Export(
            "Cannot export empty route to JRC CSV".to_string(),
        ));
    }

    let route_name = sanitize_ecdis_name(&route.name, 64, ',');
    let short_route_name: String = route_name.chars().take(10).collect();

    let mut out = String::with_capacity(route.waypoints.len() * 96 + 320);

    // Exact 4-line JRC ECDIS Route Sheet header
    out.push_str("// ROUTE SHEET exported by JRC ECDIS.\r\n");
    out.push_str(
        "// <<NOTE>>This strings // indicate comment column/cells. You can edit freely.\r\n",
    );
    out.push_str(&format!("// {short_route_name},<Normal>,{route_name}\r\n"));
    out.push_str(
        "// WPT No.,LAT,,,LON,,,PORT[NM],STBD[NM],Arr. Rad[NM],Speed[kn],Sail(RL/GC),ROT[deg/min],Turn Rad[NM],Time Zone,,Name\r\n",
    );

    let tz = if options.time_zone.trim().is_empty() {
        "00:00"
    } else {
        options.time_zone.trim()
    };
    let tz_hemi = match options.time_zone_hemi.to_ascii_uppercase() {
        'W' => 'W',
        _ => 'E',
    };

    for (idx, wp) in route.waypoints.iter().enumerate() {
        let (lat_deg, lat_min, lat_hemi) = split_lat_dmh(wp.lat);
        let (lon_deg, lon_min, lon_hemi) = split_lon_dmh(wp.lon);
        let safe_name = sanitize_ecdis_name(&wp.name, options.max_wp_name_len, ',');

        if idx == 0 {
            out.push_str(&format!(
                "{idx:03},{lat_deg:02},{lat_min:06.3},{lat_hemi},{lon_deg:03},{lon_min:06.3},{lon_hemi},***,***,***,***,***,***,***,{tz},{tz_hemi},{safe_name}\r\n"
            ));
        } else {
            let port_xtd = wp.leg.port_xtd_nm.unwrap_or(options.default_port_xtd_nm);
            let stbd_xtd = wp.leg.starboard_xtd_nm.unwrap_or(options.default_stbd_xtd_nm);
            let arr_rad = options.default_arrival_radius_nm;
            let speed = wp.leg.speed_knots.unwrap_or(options.default_speed_knots);
            let sail = wp.leg.geometry_type.as_ecdis_code();
            let rot = options.default_rot_deg_per_min;
            let turn_rad = wp
                .leg
                .turn_radius_nm
                .unwrap_or(options.default_turn_radius_nm);

            out.push_str(&format!(
                "{idx:03},{lat_deg:02},{lat_min:06.3},{lat_hemi},{lon_deg:03},{lon_min:06.3},{lon_hemi},{port_xtd:.2},{stbd_xtd:.2},{arr_rad:.2},{speed:05.1},{sail},{rot:.2},{turn_rad:.2},{tz},{tz_hemi},{safe_name}\r\n"
            ));
        }
    }

    Ok(out)
}

// ---------------------------------------------------------------------------
// Furuno ECDIS Route Table TXT Exporter (FMD-3200 / FMD-3300 / FEA-2107/2807)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FurunoExportOptions {
    /// Header `MAX_POWER` percentage (default `100`).
    pub max_power: u32,
    /// Header `SPEED` / `SPEED_MAX` in knots (default `20.0`).
    pub speed_max_knots: f64,
    /// `SPEED_MIN` in knots (default `0.0`).
    pub speed_min_knots: f64,
    /// Default `PLANNED_SPEED` in knots when leg speed is unspecified (default `10.0`).
    pub default_speed_knots: f64,
    /// Default `TURN_RADIUS` in NM when unspecified (default `0.2`).
    pub default_turn_radius_nm: f64,
    /// Default `CHN_LIMIT` (channel limit / XTD) in meters when unspecified (default `500`).
    pub default_channel_limit_m: u32,
    /// Fixed width for Furuno `NAME` column (standard Furuno TXT uses exactly 8 ASCII chars).
    pub fixed_wp_name_len: usize,
    /// ETD / ETA header timestamp `(year, month, day, hour, minute)`.
    pub etd_year: u32,
    pub etd_month: u32,
    pub etd_day: u32,
    pub etd_hour: u32,
    pub etd_minute: u32,
}

impl Default for FurunoExportOptions {
    fn default() -> Self {
        Self {
            max_power: 100,
            speed_max_knots: 20.0,
            speed_min_knots: 0.0,
            default_speed_knots: 10.0,
            default_turn_radius_nm: 0.2,
            default_channel_limit_m: 500,
            fixed_wp_name_len: 8,
            etd_year: 2026,
            etd_month: 12,
            etd_day: 22,
            etd_hour: 18,
            etd_minute: 27,
        }
    }
}

/// Exports a route into the exact Furuno ECDIS tab-delimited `.txt` format.
///
/// Exact 5-line header block + 17 tab-separated columns per waypoint:
/// - `NAME` fixed 8 chars right-padded with spaces
/// - `LAT` / `LON` space-separated (`DD MM.MMM N/S`, `DDD MM.MMM E/W`)
/// - `LEG_TYPE`: `RHUMBLINE` or `GREATCIRCLE`
/// - `COURSE` (`{:05.1}`) & `LENGTH` (`{:08.2}`) represent the incoming leg (`WP[i-1] -> WP[i]`,
///   and `000.0` / `00000.00` on the departure waypoint).
pub fn export_furuno_txt(route: &Route, options: &FurunoExportOptions) -> CoreResult<String> {
    if route.waypoints.is_empty() {
        return Err(CoreError::Export(
            "Cannot export empty route to Furuno TXT".to_string(),
        ));
    }

    let legs = compute_route_legs(route);
    let mut lines: Vec<String> = Vec::with_capacity(route.waypoints.len() + 5);

    // Exact 5-line Furuno ECDIS header block (preserving Furuno's multi-tab header spacing)
    lines.push("MAX_POWER\tSPEED\tETDWPNO\tETAWPNO\tOPTIMIZED\tBUDGET".to_string());
    lines.push(format!(
        "{}\t{:.1}\t000\t000\tMaxSpeed \t00000000.00",
        options.max_power, options.speed_max_knots
    ));
    lines.push(
        "ETD_YEAR\tETD_MONTH\tETD_DAY\tETD_HOUR\tETD_MINUTE\tETA_YEAR\tETA_MONTH\tETA_DAY\t\t\tETA_HOUR\tETA_MINUTE"
            .to_string(),
    );
    lines.push(format!(
        "{:04}\t{:02}\t{:02}\t{:02}\t{:02}\t{:04}\t{:02}\t{:02}\t{:02}\t{:02}",
        options.etd_year,
        options.etd_month,
        options.etd_day,
        options.etd_hour,
        options.etd_minute,
        options.etd_year,
        options.etd_month,
        options.etd_day,
        options.etd_hour,
        options.etd_minute
    ));
    lines.push(
        "NAME\tLAT\tLON\tLEG_TYPE\tTURN_RADIUS\tCHN_LIMIT\tPLANNED_SPEED\tSPEED_MIN\t\t\tSPEED_MAX\tCOURSE\tLENGTH\t\tDO_PLAN\tHFO_PLAN\tHFO_LEFT\tDO_LEFT\tETA_DAY\tETA_TIME"
            .to_string(),
    );

    let name_width = options.fixed_wp_name_len.max(1);

    for (idx, wp) in route.waypoints.iter().enumerate() {
        // Incoming leg metrics (WP[idx - 1] -> WP[idx]); departure WP 0 has 000.0 / 00000.00
        let incoming_leg: Option<&ComputedLeg> = if idx == 0 { None } else { legs.get(idx - 1) };

        let raw_name = sanitize_ecdis_name(&wp.name, name_width, '\t');
        let padded_name = format!("{raw_name:<name_width$}");

        let leg_type = match wp.leg.geometry_type {
            GeometryType::Loxodrome => "RHUMBLINE",
            GeometryType::Orthodrome => "GREATCIRCLE",
        };

        let turn_radius = wp
            .leg
            .turn_radius_nm
            .unwrap_or(options.default_turn_radius_nm)
            .clamp(0.0, 99.9);

        // Furuno CHN_LIMIT is expressed in integer meters (5 zero-padded digits, e.g., 00500).
        let chn_limit_m: u32 = match (wp.leg.port_xtd_nm, wp.leg.starboard_xtd_nm) {
            (Some(p), Some(s)) => (p.max(s) * METERS_PER_NM).round() as u32,
            (Some(x), None) | (None, Some(x)) => (x * METERS_PER_NM).round() as u32,
            (None, None) => options.default_channel_limit_m,
        }
        .min(99_999);

        let planned_speed = wp
            .leg
            .speed_knots
            .unwrap_or(options.default_speed_knots)
            .clamp(0.0, 999.9);
        let speed_min = options.speed_min_knots.clamp(0.0, 999.9);
        let speed_max = options.speed_max_knots.clamp(0.0, 999.9);

        let course = incoming_leg.map(|l| l.initial_course_deg).unwrap_or(0.0);
        let length_nm = incoming_leg.map(|l| l.distance_nm).unwrap_or(0.0);

        lines.push(format!(
            "{padded_name}\t{lat}\t{lon}\t{leg_type}\t{turn_radius:04.1}\t{chn_limit_m:05}\t{planned_speed:05.1}\t{speed_min:05.1}\t{speed_max:05.1}\t{course:05.1}\t{length_nm:08.2}\t00000.0\t00000.0\t00000\t00000\t0000.00.00\t00:00",
            lat = format_lat_furuno(wp.lat),
            lon = format_lon_furuno(wp.lon),
        ));
    }

    // Furuno TXT joins lines with CRLF and does not append an extra trailing blank line.
    Ok(lines.join("\r\n"))
}

// ---------------------------------------------------------------------------
// IEC 61174 Annex S RTZ XML Exporter
// ---------------------------------------------------------------------------

/// Exports a route (e.g. after waypoint subdivision) into standard IEC 61174 Annex S `.rtz` XML.
pub fn export_rtz_xml(route: &Route) -> CoreResult<String> {
    if route.waypoints.is_empty() {
        return Err(CoreError::Export(
            "Cannot export empty route to RTZ XML".to_string(),
        ));
    }

    let (version, xmlns) = match route.version.trim() {
        "1.2" => ("1.2", "http://www.cirm.org/RTZ/1/2"),
        "1.1" => ("1.1", "http://www.cirm.org/RTZ/1/1"),
        _ => ("1.0", "http://www.cirm.org/RTZ/1/0"),
    };

    let mut out = String::with_capacity(route.waypoints.len() * 160 + 320);
    out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n");
    out.push_str(&format!(
        "<route version=\"{version}\" xmlns=\"{xmlns}\">\r\n"
    ));

    // <routeInfo ... />
    out.push_str(&format!(
        "  <routeInfo routeName=\"{}\"",
        escape_xml_attr(&route.name)
    ));
    if let Some(ref author) = route.author {
        let trimmed = author.trim();
        if !trimmed.is_empty() {
            out.push_str(&format!(" routeAuthor=\"{}\"", escape_xml_attr(trimmed)));
        }
    }
    if let Some(ref vessel) = route.vessel_name {
        let trimmed = vessel.trim();
        if !trimmed.is_empty() {
            out.push_str(&format!(" vesselName=\"{}\"", escape_xml_attr(trimmed)));
        }
    }
    out.push_str(" />\r\n");

    out.push_str("  <waypoints>\r\n");
    for (idx, wp) in route.waypoints.iter().enumerate() {
        let seq_id = idx + 1;
        out.push_str(&format!("    <waypoint id=\"{seq_id}\""));
        if !wp.name.trim().is_empty() {
            out.push_str(&format!(" name=\"{}\"", escape_xml_attr(wp.name.trim())));
        }
        if let Some(radius) = wp.leg.turn_radius_nm {
            if radius.is_finite() && radius > 0.0 {
                out.push_str(&format!(" radius=\"{radius:.2}\""));
            }
        }
        out.push_str(">\r\n");
        out.push_str(&format!(
            "      <position lat=\"{:.7}\" lon=\"{:.7}\" />\r\n",
            wp.lat, wp.lon
        ));

        // IEC 61174 Annex S: <leg> describes the incoming leg (WP[i-1] -> WP[i]).
        if idx > 0 {
            let geom = match wp.leg.geometry_type {
                GeometryType::Loxodrome => "Loxodrome",
                GeometryType::Orthodrome => "Orthodrome",
            };
            out.push_str(&format!("      <leg geometryType=\"{geom}\""));
            if let Some(port_xtd) = wp.leg.port_xtd_nm {
                if port_xtd.is_finite() && port_xtd >= 0.0 {
                    out.push_str(&format!(" portsideXTD=\"{port_xtd:.2}\""));
                }
            }
            if let Some(stbd_xtd) = wp.leg.starboard_xtd_nm {
                if stbd_xtd.is_finite() && stbd_xtd >= 0.0 {
                    out.push_str(&format!(" starboardXTD=\"{stbd_xtd:.2}\""));
                }
            }
            if let Some(speed) = wp.leg.speed_knots {
                if speed.is_finite() && speed > 0.0 {
                    out.push_str(&format!(" speedMax=\"{speed:.1}\""));
                }
            }
            out.push_str(" />\r\n");
        }

        out.push_str("    </waypoint>\r\n");
    }
    out.push_str("  </waypoints>\r\n");
    out.push_str("</route>\r\n");

    Ok(out)
}

fn escape_xml_attr(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Excel XLSX Passage Plan Exporter (matching shipboard template)
// ---------------------------------------------------------------------------

pub use crate::xlsx_writer::export_passage_xlsx;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rtz_parser::{parse_rtz_str, LegInfo, Waypoint};

    #[test]
    fn formats_coordinates_with_rollover() {
        assert_eq!(format_lat_dd_mm_mmm(-2.5725333), "02-34.352 S");
        assert_eq!(format_lon_ddd_mm_mmm(-44.38145), "044-22.887 W");
        assert_eq!(format_lat_furuno(-2.5725333), "02 34.352 S");
        assert_eq!(format_lon_furuno(-44.38145), "044 22.887 W");
        assert_eq!(format_lat_dd_mm_mmm(35.999999), "36-00.000 N");
    }

    #[test]
    fn jrc_csv_matches_real_ecdis_structure() {
        let route = Route {
            name: "Exported route".into(),
            version: "1.0".into(),
            author: None,
            vessel_name: None,
            waypoints: vec![
                Waypoint {
                    id: 1,
                    name: "Sao Luiz De Maranhao".into(),
                    lat: -2.5725333,
                    lon: -44.38145,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
                Waypoint {
                    id: 2,
                    name: "".into(),
                    lat: -2.5669333,
                    lon: -44.3873833,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
            ],
        };

        let csv = export_jrc_csv(&route, &JrcExportOptions::default()).unwrap();
        let lines: Vec<&str> = csv.split("\r\n").collect();
        assert_eq!(lines[0], "// ROUTE SHEET exported by JRC ECDIS.");
        assert_eq!(lines[2], "// Exported r,<Normal>,Exported route");
        assert_eq!(
            lines[4],
            "000,02,34.352,S,044,22.887,W,***,***,***,***,***,***,***,00:00,E,Sao Luiz De Maranhao"
        );
        assert_eq!(
            lines[5],
            "001,02,34.016,S,044,23.243,W,0.10,0.10,0.50,010.5,RL,5.50,2.50,00:00,E,"
        );
    }

    #[test]
    fn furuno_txt_matches_real_ecdis_structure() {
        let route = Route {
            name: "Exported route".into(),
            version: "1.0".into(),
            author: None,
            vessel_name: None,
            waypoints: vec![
                Waypoint {
                    id: 1,
                    name: "Sao Luiz De Maranhao".into(),
                    lat: -2.5725333,
                    lon: -44.38145,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
                Waypoint {
                    id: 2,
                    name: "".into(),
                    lat: -2.5669333,
                    lon: -44.3873833,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
            ],
        };

        let txt = export_furuno_txt(&route, &FurunoExportOptions::default()).unwrap();
        let lines: Vec<&str> = txt.split("\r\n").collect();
        assert_eq!(
            lines[5],
            "Sao Luiz\t02 34.352 S\t044 22.887 W\tRHUMBLINE\t00.2\t00500\t010.0\t000.0\t020.0\t000.0\t00000.00\t00000.0\t00000.0\t00000\t00000\t0000.00.00\t00:00"
        );
        assert_eq!(
            lines[6],
            "        \t02 34.016 S\t044 23.243 W\tRHUMBLINE\t00.2\t00500\t010.0\t000.0\t020.0\t313.2\t00000.49\t00000.0\t00000.0\t00000\t00000\t0000.00.00\t00:00"
        );
    }

    #[test]
    fn rtz_xml_round_trips_cleanly() {
        let route = Route {
            name: "Sao Luiz & Qingdao".into(),
            version: "1.1".into(),
            author: Some("2/O".into()),
            vessel_name: Some("MV Test".into()),
            waypoints: vec![
                Waypoint {
                    id: 10,
                    name: "Departure <1>".into(),
                    lat: 22.0 + 40.66 / 60.0,
                    lon: 69.0 + 37.51 / 60.0,
                    leg: LegInfo {
                        geometry_type: GeometryType::Loxodrome,
                        turn_radius_nm: Some(0.5),
                        speed_knots: Some(14.0),
                        port_xtd_nm: Some(0.2),
                        starboard_xtd_nm: Some(0.2),
                    },
                    is_generated: false,
                    is_vertex: false,
                },
                Waypoint {
                    id: 20,
                    name: "Long 70".into(),
                    lat: 22.0 + 38.90 / 60.0,
                    lon: 69.0 + 38.27 / 60.0,
                    leg: LegInfo {
                        geometry_type: GeometryType::Loxodrome,
                        turn_radius_nm: Some(1.0),
                        speed_knots: Some(14.0),
                        port_xtd_nm: Some(0.25),
                        starboard_xtd_nm: Some(0.30),
                    },
                    is_generated: true,
                    is_vertex: false,
                },
            ],
        };

        let xml = export_rtz_xml(&route).expect("valid RTZ XML");
        assert!(xml.contains("xmlns=\"http://www.cirm.org/RTZ/1/1\""));
        assert!(xml.contains("routeName=\"Sao Luiz &amp; Qingdao\""));

        let parsed = parse_rtz_str(&xml).expect("round-trip parse");
        assert_eq!(parsed.name, "Sao Luiz & Qingdao");
        assert_eq!(parsed.version, "1.1");
        assert_eq!(parsed.waypoints.len(), 2);
        assert_eq!(parsed.waypoints[0].id, 1);
        assert_eq!(parsed.waypoints[0].name, "Departure <1>");
        assert_eq!(parsed.waypoints[1].id, 2);
        assert_eq!(parsed.waypoints[1].name, "Long 70");
        assert!((parsed.waypoints[1].lat - route.waypoints[1].lat).abs() < 1e-6);
        assert!((parsed.waypoints[1].lon - route.waypoints[1].lon).abs() < 1e-6);
        assert_eq!(parsed.waypoints[1].leg.port_xtd_nm, Some(0.25));
        assert_eq!(parsed.waypoints[1].leg.starboard_xtd_nm, Some(0.30));
        assert_eq!(parsed.waypoints[1].leg.speed_knots, Some(14.0));
    }

    #[test]
    fn passage_xlsx_produces_valid_ooxml_matching_template() {
        let route = Route {
            name: "Template Check".into(),
            version: "1.0".into(),
            author: None,
            vessel_name: None,
            waypoints: vec![
                Waypoint {
                    id: 1,
                    name: "WP1".into(),
                    lat: 22.0 + 40.66 / 60.0,
                    lon: 69.0 + 37.51 / 60.0,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
                Waypoint {
                    id: 2,
                    name: "WP2".into(),
                    lat: 22.0 + 38.90 / 60.0,
                    lon: 69.0 + 38.27 / 60.0,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
                Waypoint {
                    id: 3,
                    name: "WP3".into(),
                    lat: 22.0 + 36.89 / 60.0,
                    lon: 69.0 + 38.02 / 60.0,
                    leg: LegInfo::default(),
                    is_generated: false,
                    is_vertex: false,
                },
            ],
        };

        let bytes = export_passage_xlsx(&route).expect("valid xlsx");
        // Starts with ZIP PK\x03\x04 local file header signature
        assert_eq!(&bytes[0..4], b"PK\x03\x04");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("WP NO"));
        assert!(text.contains("Latitude"));
        assert!(text.contains("Longitude"));
        assert!(text.contains("Course"));
        assert!(text.contains("Dis. To Next WPT"));
        assert!(text.contains("DTG(NM)"));
        assert!(text.contains(r#"<mergeCell ref="B1:D1"/>"#));
        assert!(text.contains(r#"<mergeCell ref="E1:G1"/>"#));
        // Final waypoint row 4 has empty Course/Dis cells and 0 DTG
        assert!(text.contains(r#"<c r="H4" s="3"/><c r="I4" s="3"/><c r="J4" s="3"><v>0</v></c>"#));
    }
}
