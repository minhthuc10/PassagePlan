//! Verification CLI for Step 1: test real `.rtz` files against ECDIS calculations.
//!
//! Usage:
//!   cargo run -p route-cli -- ../AtoBviaCVoyage.rtz --lon-step 5 --speed 14.0

use std::env;
use std::fs;
use std::path::PathBuf;

use route_core::exporter::{
    export_furuno_txt, export_jrc_csv, export_passage_xlsx, export_rtz_xml,
    format_lat_dd_mm_mmm, format_lon_ddd_mm_mmm, FurunoExportOptions, JrcExportOptions,
};
use route_core::geodesy::{subdivide_route, SubdivisionConfig, SubdivisionCriterion};
use route_core::rtz_parser::parse_rtz_file;
use route_core::validate_route_sanity;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!(
            "Usage: route-cli <path/to/route.rtz> [--lon-step DEG | --lat-step DEG | --dist-step NM] [--speed KNOTS]"
        );
        std::process::exit(1);
    }

    let input_path = PathBuf::from(&args[1]);
    let mut config = SubdivisionConfig::default();

    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--lon-step" if i + 1 < args.len() => {
                config.criterion = SubdivisionCriterion::LongitudeDeg(args[i + 1].parse()?);
                i += 2;
            }
            "--lat-step" if i + 1 < args.len() => {
                config.criterion = SubdivisionCriterion::LatitudeDeg(args[i + 1].parse()?);
                i += 2;
            }
            "--dist-step" if i + 1 < args.len() => {
                config.criterion = SubdivisionCriterion::DistanceNm(args[i + 1].parse()?);
                i += 2;
            }
            "--speed" if i + 1 < args.len() => {
                config.service_speed_knots = Some(args[i + 1].parse()?);
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }

    let route = parse_rtz_file(&input_path)?;
    let cmp = subdivide_route(&route, &config)?;
    let warnings = validate_route_sanity(&cmp.subdivided_route);

    println!("=== MARITIME ROUTE PROCESSOR (WGS84) ===");
    println!("Route Name      : {} (RTZ v{})", route.name, route.version);
    println!(
        "Waypoints       : {} -> {} (+{} added)",
        cmp.original_route.waypoints.len(),
        cmp.subdivided_route.waypoints.len(),
        cmp.added_waypoints_count
    );
    println!("Original Total  : {:.2} NM", cmp.original_total_nm);
    println!("Subdivided (RL) : {:.2} NM", cmp.subdivided_total_nm);
    println!(
        "Extra Distance  : +{:.3} NM (+{:.4}%)",
        cmp.extra_distance_nm, cmp.extra_distance_percent
    );
    if let Some(hrs) = cmp.extra_time_hours {
        println!("Extra Time (ETA): +{:.2} hours", hrs);
    }

    if !cmp.vertices_on_route.is_empty() {
        println!("\n--- Great Circle Vertices On-Leg ---");
        for (idx, v) in cmp.vertices_on_route.iter().enumerate() {
            println!(
                "  VTX #{}: {}  {} (at {:.2} NM from leg start)",
                idx + 1,
                format_lat_dd_mm_mmm(v.point.lat),
                format_lon_ddd_mm_mmm(v.point.lon),
                v.distance_from_start_nm
            );
        }
    }

    if !warnings.is_empty() {
        println!("\n--- Bridge Sanity Warnings ({}) ---", warnings.len());
        for w in &warnings {
            println!("  [{:?}] {}", w.code, w.message);
        }
    }

    // Export JRC CSV, Furuno TXT, RTZ XML & Excel XLSX beside the input file
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("route");
    let out_dir = input_path.parent().unwrap_or_else(|| std::path::Path::new("."));

    let jrc_path = out_dir.join(format!("{stem}_JRC.csv"));
    let furuno_path = out_dir.join(format!("{stem}_Furuno.txt"));
    let rtz_path = out_dir.join(format!("{stem}_Subdivided.rtz"));
    let xlsx_path = out_dir.join(format!("{stem}_PassagePlan.xlsx"));

    fs::write(
        &jrc_path,
        export_jrc_csv(&cmp.subdivided_route, &JrcExportOptions::default())?,
    )?;
    fs::write(
        &furuno_path,
        export_furuno_txt(&cmp.subdivided_route, &FurunoExportOptions::default())?,
    )?;
    fs::write(&rtz_path, export_rtz_xml(&cmp.subdivided_route)?)?;
    fs::write(&xlsx_path, export_passage_xlsx(&cmp.subdivided_route)?)?;

    println!("\nExported:");
    println!("  JRC CSV    -> {}", jrc_path.display());
    println!("  Furuno TXT -> {}", furuno_path.display());
    println!("  RTZ XML    -> {}", rtz_path.display());
    println!("  Excel XLSX -> {}", xlsx_path.display());

    Ok(())
}
