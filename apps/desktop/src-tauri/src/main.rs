// Prevents additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::open_rtz_dialog,
            commands::read_rtz_path,
            commands::find_sample_rtz,
            commands::process_rtz_desktop,
            commands::save_jrc_csv_dialog,
            commands::save_furuno_txt_dialog,
            commands::save_rtz_dialog,
            commands::save_xlsx_dialog,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Maritime Route Processor desktop app");
}
