//! Tauri v2 Desktop Bridge (`apps/desktop/src-tauri/src/commands.rs`).
//! Connects Windows/macOS Desktop directly to `route-core` with native OS file dialogs.

use std::fs;
use std::path::PathBuf;

use route_core::exporter::{
    export_furuno_txt, export_jrc_csv, export_passage_xlsx, export_rtz_xml,
    format_lat_dd_mm_mmm, format_lon_ddd_mm_mmm, FurunoExportOptions, JrcExportOptions,
};
use route_core::geodesy::{subdivide_route, RouteComparison, SubdivisionConfig};
use route_core::rtz_parser::{parse_rtz_str, Route};
use route_core::{validate_route_sanity, RouteWarning};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct LoadedRtzFile {
    pub file_name: String,
    pub file_path: String,
    pub xml_content: String,
}

#[derive(Debug, Serialize)]
pub struct FormattedWaypointCoord {
    pub id: u32,
    pub lat_dmm: String,
    pub lon_dmm: String,
}

#[derive(Debug, Serialize)]
pub struct DesktopProcessResponse {
    pub comparison: RouteComparison,
    pub warnings: Vec<RouteWarning>,
    pub formatted_coords: Vec<FormattedWaypointCoord>,
    pub jrc_preview: String,
    pub furuno_preview: String,
    pub rtz_preview: String,
}

#[tauri::command]
pub fn open_rtz_dialog() -> Result<Option<LoadedRtzFile>, String> {
    let picked = rfd::FileDialog::new()
        .set_title("Open IEC 61174 Route File (.rtz)")
        .add_filter("ECDIS Route (.rtz, .xml)", &["rtz", "xml"])
        .add_filter("All Files", &["*"])
        .pick_file();

    match picked {
        Some(path) => read_file_payload(path).map(Some),
        None => Ok(None),
    }
}

#[tauri::command]
pub fn read_rtz_path(path: String) -> Result<LoadedRtzFile, String> {
    read_file_payload(PathBuf::from(path))
}

#[tauri::command]
pub fn find_sample_rtz() -> Option<String> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("AtoBviaCVoyage.rtz"));
            if let Some(p1) = dir.parent() {
                candidates.push(p1.join("AtoBviaCVoyage.rtz"));
                if let Some(p2) = p1.parent() {
                    candidates.push(p2.join("AtoBviaCVoyage.rtz"));
                    if let Some(p3) = p2.parent() {
                        candidates.push(p3.join("AtoBviaCVoyage.rtz"));
                    }
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("AtoBviaCVoyage.rtz"));
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.join("AtoBviaCVoyage.rtz"));
        }
    }

    candidates
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
pub fn process_rtz_desktop(
    xml_content: String,
    config: SubdivisionConfig,
    jrc_options: Option<JrcExportOptions>,
    furuno_options: Option<FurunoExportOptions>,
) -> Result<DesktopProcessResponse, String> {
    let route = parse_rtz_str(&xml_content).map_err(|e| e.to_string())?;
    let comparison = subdivide_route(&route, &config).map_err(|e| e.to_string())?;
    let warnings = validate_route_sanity(&comparison.subdivided_route);

    let formatted_coords = comparison
        .subdivided_route
        .waypoints
        .iter()
        .map(|wp| FormattedWaypointCoord {
            id: wp.id,
            lat_dmm: format_lat_dd_mm_mmm(wp.lat),
            lon_dmm: format_lon_ddd_mm_mmm(wp.lon),
        })
        .collect();

    let jrc_opts = jrc_options.unwrap_or_default();
    let furuno_opts = furuno_options.unwrap_or_default();
    let jrc_preview = export_jrc_csv(&comparison.subdivided_route, &jrc_opts)
        .map_err(|e| e.to_string())?;
    let furuno_preview = export_furuno_txt(&comparison.subdivided_route, &furuno_opts)
        .map_err(|e| e.to_string())?;
    let rtz_preview =
        export_rtz_xml(&comparison.subdivided_route).map_err(|e| e.to_string())?;

    Ok(DesktopProcessResponse {
        comparison,
        warnings,
        formatted_coords,
        jrc_preview,
        furuno_preview,
        rtz_preview,
    })
}

#[tauri::command]
pub fn save_jrc_csv_dialog(
    default_name: String,
    route: Route,
    options: Option<JrcExportOptions>,
) -> Result<Option<String>, String> {
    let content =
        export_jrc_csv(&route, &options.unwrap_or_default()).map_err(|e| e.to_string())?;
    let suggested = if default_name.to_ascii_lowercase().ends_with(".csv") {
        default_name
    } else {
        format!("{default_name}_JRC.csv")
    };

    let picked = rfd::FileDialog::new()
        .set_title("Export JRC ECDIS Route Sheet (.csv)")
        .set_file_name(&suggested)
        .add_filter("JRC ECDIS CSV (*.csv)", &["csv"])
        .save_file();

    match picked {
        Some(path) => {
            fs::write(&path, content.as_bytes()).map_err(|e| e.to_string())?;
            Ok(Some(path.to_string_lossy().to_string()))
        }
        None => Ok(None),
    }
}

#[tauri::command]
pub fn save_furuno_txt_dialog(
    default_name: String,
    route: Route,
    options: Option<FurunoExportOptions>,
) -> Result<Option<String>, String> {
    let content =
        export_furuno_txt(&route, &options.unwrap_or_default()).map_err(|e| e.to_string())?;
    let suggested = if default_name.to_ascii_lowercase().ends_with(".txt") {
        default_name
    } else {
        format!("{default_name}_Furuno.txt")
    };

    let picked = rfd::FileDialog::new()
        .set_title("Export Furuno ECDIS Route Table (.txt)")
        .set_file_name(&suggested)
        .add_filter("Furuno ECDIS TXT (*.txt)", &["txt"])
        .save_file();

    match picked {
        Some(path) => {
            fs::write(&path, content.as_bytes()).map_err(|e| e.to_string())?;
            Ok(Some(path.to_string_lossy().to_string()))
        }
        None => Ok(None),
    }
}

#[tauri::command]
pub fn save_rtz_dialog(default_name: String, route: Route) -> Result<Option<String>, String> {
    let content = export_rtz_xml(&route).map_err(|e| e.to_string())?;
    let suggested = if default_name.to_ascii_lowercase().ends_with(".rtz") {
        default_name
    } else {
        format!("{default_name}_Subdivided.rtz")
    };

    let picked = rfd::FileDialog::new()
        .set_title("Export IEC 61174 Route (.rtz)")
        .set_file_name(&suggested)
        .add_filter("IEC 61174 Route (*.rtz)", &["rtz"])
        .save_file();

    match picked {
        Some(path) => {
            fs::write(&path, content.as_bytes()).map_err(|e| e.to_string())?;
            Ok(Some(path.to_string_lossy().to_string()))
        }
        None => Ok(None),
    }
}

#[tauri::command]
pub fn save_xlsx_dialog(default_name: String, route: Route) -> Result<Option<String>, String> {
    let bytes = export_passage_xlsx(&route).map_err(|e| e.to_string())?;
    let suggested = if default_name.to_ascii_lowercase().ends_with(".xlsx") {
        default_name
    } else {
        format!("{default_name}_PassagePlan.xlsx")
    };

    let picked = rfd::FileDialog::new()
        .set_title("Export Passage Plan Excel (.xlsx)")
        .set_file_name(&suggested)
        .add_filter("Excel Workbook (*.xlsx)", &["xlsx"])
        .save_file();

    match picked {
        Some(path) => {
            fs::write(&path, &bytes).map_err(|e| e.to_string())?;
            Ok(Some(path.to_string_lossy().to_string()))
        }
        None => Ok(None),
    }
}

fn read_file_payload(path: PathBuf) -> Result<LoadedRtzFile, String> {
    let xml_content = fs::read_to_string(&path).map_err(|e| format!("Failed to read file: {e}"))?;
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("route.rtz")
        .to_string();
    Ok(LoadedRtzFile {
        file_name,
        file_path: path.to_string_lossy().to_string(),
        xml_content,
    })
}
