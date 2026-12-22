//! `route-core`: Pure-Rust Maritime Route Processing Engine.
//!
//! Designed as a zero-UI, offline-first library shared across:
//! - iOS (SwiftUI Liquid Glass) & Android (Jetpack Compose M3) via `route-ffi` (UniFFI)
//! - Desktop (Windows / macOS) via Tauri v2 direct Rust commands
//! - Terminal verification harness via `route-cli`

pub mod error;
pub mod exporter;
pub mod geodesy;
pub mod rtz_parser;
mod xlsx_writer;

use serde::{Deserialize, Serialize};

use crate::geodesy::compute_route_legs;
use crate::rtz_parser::Route;

/// Safety/sanity warnings surfaced to deck officers before exporting to ECDIS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouteWarning {
    pub waypoint_id: u32,
    pub code: WarningCode,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WarningCode {
    ZeroLengthLeg,
    AntiMeridianCrossing,
    SharpCourseAlteration,
    TurnRadiusExceedsHalfLeg,
}

/// Runs bridge-grade sanity checks on a parsed or subdivided route.
pub fn validate_route_sanity(route: &Route) -> Vec<RouteWarning> {
    let legs = compute_route_legs(route);
    let mut warnings = Vec::new();

    for (i, leg) in legs.iter().enumerate() {
        if leg.distance_nm < 0.01 {
            warnings.push(RouteWarning {
                waypoint_id: leg.to_wp_id,
                code: WarningCode::ZeroLengthLeg,
                message: format!(
                    "Duplicate or near-zero leg ({:.4} NM) from WP {} to WP {}",
                    leg.distance_nm, leg.from_wp_id, leg.to_wp_id
                ),
            });
        }

        if leg.crosses_antimeridian {
            warnings.push(RouteWarning {
                waypoint_id: leg.to_wp_id,
                code: WarningCode::AntiMeridianCrossing,
                message: format!(
                    "Leg WP {} -> WP {} crosses the 180° Anti-Meridian (Date Line)",
                    leg.from_wp_id, leg.to_wp_id
                ),
            });
        }

        if let Some(wp) = route.waypoints.get(i + 1) {
            if let Some(radius) = wp.leg.turn_radius_nm {
                if leg.distance_nm > 0.01 && radius > leg.distance_nm * 0.5 {
                    warnings.push(RouteWarning {
                        waypoint_id: leg.to_wp_id,
                        code: WarningCode::TurnRadiusExceedsHalfLeg,
                        message: format!(
                            "Turn radius ({radius:.2} NM) at WP {} exceeds half of incoming leg ({:.2} NM)",
                            leg.to_wp_id, leg.distance_nm
                        ),
                    });
                }
            }
        }

        if i > 0 {
            let prev = &legs[i - 1];
            if prev.distance_nm >= 0.01 && leg.distance_nm >= 0.01 {
                let mut aoc = (leg.initial_course_deg - prev.final_course_deg).abs();
                if aoc > 180.0 {
                    aoc = 360.0 - aoc;
                }
                if aoc > 90.0 {
                    warnings.push(RouteWarning {
                        waypoint_id: leg.from_wp_id,
                        code: WarningCode::SharpCourseAlteration,
                        message: format!(
                            "Sharp alteration of course ({aoc:.1}°) at WP {} ({})",
                            leg.from_wp_id, leg.from_name
                        ),
                    });
                }
            }
        }
    }

    warnings
}
