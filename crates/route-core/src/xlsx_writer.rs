//! Zero-dependency Pure-Rust OOXML (`.xlsx`) Passage Plan Exporter.
//!
//! Produces a standards-compliant ISO/IEC 29500-2 `.xlsx` workbook matching the
//! shipboard Passage Plan Waypoint Table template:
//! - Row 1 (centered, height 24, thin `#505050` borders):
//!   `A1`: `WP NO` | `B1:D1` (merged): `Latitude` | `E1:G1` (merged): `Longitude` |
//!   `H1`: `Course` | `I1`: `Dis. To Next WPT` | `J1`: `DTG(NM)`
//! - Rows `2..=N+1`:
//!   1-based WP number, Lat (`deg`, `min.mm`, `N/S`), Lon (`deg`, `min.mm`, `E/W`),
//!   outgoing leg true course (`DDD°`), outgoing leg distance (NM, 1 decimal),
//!   and cumulative Distance To Go (`DTG(NM)`, 1 decimal, `0` on arrival WP).

use std::collections::HashMap;

use crate::error::{CoreError, CoreResult};
use crate::geodesy::compute_route_legs;
use crate::rtz_parser::Route;

/// Exports a maritime route into an Excel `.xlsx` workbook (raw bytes) matching
/// the shipboard Passage Plan Waypoint Table template.
pub fn export_passage_xlsx(route: &Route) -> CoreResult<Vec<u8>> {
    if route.waypoints.is_empty() {
        return Err(CoreError::Export(
            "Cannot export empty route to Excel XLSX".to_string(),
        ));
    }

    let legs = compute_route_legs(route);
    let wp_count = route.waypoints.len();

    // Exact backward cumulative Distance To Go (DTG) from each waypoint to final waypoint.
    let mut dtg_nm = vec![0.0_f64; wp_count];
    let mut acc = 0.0_f64;
    for i in (0..legs.len()).rev() {
        acc += legs[i].distance_nm;
        dtg_nm[i] = acc;
    }

    let mut strings = SharedStringTable::new();
    let idx_wp_no = strings.intern("WP NO");
    let idx_lat = strings.intern("Latitude");
    let idx_lon = strings.intern("Longitude");
    let idx_course = strings.intern("Course");
    let idx_dist = strings.intern("Dis. To Next WPT");
    let idx_dtg = strings.intern("DTG(NM)");

    let last_row = wp_count + 1;
    let mut sheet = String::with_capacity(wp_count * 420 + 2048);
    sheet.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
    );
    sheet.push_str(&format!(r#"<dimension ref="A1:J{last_row}"/>"#));
    sheet.push_str(
        r#"<sheetViews><sheetView tabSelected="1" zoomScaleNormal="130" workbookViewId="0"><selection activeCell="A1" sqref="A1"/></sheetView></sheetViews>"#,
    );
    sheet.push_str(r#"<sheetFormatPr defaultRowHeight="15"/>"#);
    sheet.push_str(
        r#"<cols><col min="1" max="1" width="8.5" customWidth="1"/><col min="2" max="2" width="6.5" customWidth="1"/><col min="3" max="3" width="8.5" customWidth="1"/><col min="4" max="4" width="4.5" customWidth="1"/><col min="5" max="5" width="6.5" customWidth="1"/><col min="6" max="6" width="8.5" customWidth="1"/><col min="7" max="7" width="4.5" customWidth="1"/><col min="8" max="8" width="11.5" customWidth="1"/><col min="9" max="9" width="14" customWidth="1"/><col min="10" max="10" width="11.5" customWidth="1"/></cols>"#,
    );
    sheet.push_str("<sheetData>");

    // Header Row (Row 1) — B1:D1 merged ("Latitude"), E1:G1 merged ("Longitude")
    sheet.push_str(&format!(
        r#"<row r="1" spans="1:10" ht="24" customHeight="1"><c r="A1" s="1" t="s"><v>{idx_wp_no}</v></c><c r="B1" s="1" t="s"><v>{idx_lat}</v></c><c r="C1" s="1"/><c r="D1" s="1"/><c r="E1" s="1" t="s"><v>{idx_lon}</v></c><c r="F1" s="1"/><c r="G1" s="1"/><c r="H1" s="1" t="s"><v>{idx_course}</v></c><c r="I1" s="1" t="s"><v>{idx_dist}</v></c><c r="J1" s="1" t="s"><v>{idx_dtg}</v></c></row>"#
    ));

    // Waypoint Data Rows (Row 2..=N+1)
    for (idx, wp) in route.waypoints.iter().enumerate() {
        let r = idx + 2;
        let wp_no = idx + 1;

        let (lat_deg, lat_min, lat_hemi) = split_deg_min_2dp(wp.lat, 'N', 'S');
        let (lon_deg, lon_min, lon_hemi) = split_deg_min_2dp(wp.lon, 'E', 'W');
        let lat_hemi_idx = strings.intern(&lat_hemi.to_string());
        let lon_hemi_idx = strings.intern(&lon_hemi.to_string());

        let lat_min_str = format_clean_decimal(lat_min, 2);
        let lon_min_str = format_clean_decimal(lon_min, 2);
        let dtg_str = format_clean_decimal(dtg_nm[idx], 1);

        sheet.push_str(&format!(
            r#"<row r="{r}" spans="1:10"><c r="A{r}" s="2"><v>{wp_no}</v></c><c r="B{r}" s="3"><v>{lat_deg}</v></c><c r="C{r}" s="3"><v>{lat_min_str}</v></c><c r="D{r}" s="3" t="s"><v>{lat_hemi_idx}</v></c><c r="E{r}" s="3"><v>{lon_deg}</v></c><c r="F{r}" s="3"><v>{lon_min_str}</v></c><c r="G{r}" s="3" t="s"><v>{lon_hemi_idx}</v></c>"#
        ));

        if let Some(outgoing) = legs.get(idx) {
            let course_deg = (outgoing.initial_course_deg.round() as u32) % 360;
            let course_idx = strings.intern(&format!("{course_deg:03}°"));
            let dist_str = format_clean_decimal(outgoing.distance_nm, 1);
            sheet.push_str(&format!(
                r#"<c r="H{r}" s="3" t="s"><v>{course_idx}</v></c><c r="I{r}" s="3"><v>{dist_str}</v></c>"#
            ));
        } else {
            // Final arrival waypoint has blank Course & Dis. To Next WPT cells (with border).
            sheet.push_str(&format!(r#"<c r="H{r}" s="3"/><c r="I{r}" s="3"/>"#));
        }

        sheet.push_str(&format!(r#"<c r="J{r}" s="3"><v>{dtg_str}</v></c></row>"#));
    }

    sheet.push_str("</sheetData>");
    sheet.push_str(
        r#"<mergeCells count="2"><mergeCell ref="B1:D1"/><mergeCell ref="E1:G1"/></mergeCells>"#,
    );
    sheet.push_str(
        r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#,
    );
    sheet.push_str("</worksheet>");

    let shared_strings_xml = strings.to_xml();

    let mut zip = ZipWriter::new();
    zip.add_file("[Content_Types].xml", CONTENT_TYPES_XML.as_bytes());
    zip.add_file("_rels/.rels", ROOT_RELS_XML.as_bytes());
    zip.add_file("xl/workbook.xml", WORKBOOK_XML.as_bytes());
    zip.add_file("xl/_rels/workbook.xml.rels", WORKBOOK_RELS_XML.as_bytes());
    zip.add_file("xl/styles.xml", STYLES_XML.as_bytes());
    zip.add_file("xl/sharedStrings.xml", shared_strings_xml.as_bytes());
    zip.add_file("xl/worksheets/sheet1.xml", sheet.as_bytes());

    Ok(zip.finish())
}

fn split_deg_min_2dp(value: f64, pos_hemi: char, neg_hemi: char) -> (u32, f64, char) {
    let hemi = if value >= 0.0 { pos_hemi } else { neg_hemi };
    let abs_deg = value.abs();
    let mut deg = abs_deg.floor() as u32;
    let raw_min = (abs_deg - (deg as f64)) * 60.0;
    let mut rounded_min = (raw_min * 100.0).round() / 100.0;
    if rounded_min >= 60.0 {
        deg += 1;
        rounded_min = 0.0;
    }
    (deg, rounded_min, hemi)
}

fn format_clean_decimal(val: f64, decimals: usize) -> String {
    let scale = 10_f64.powi(decimals as i32);
    let rounded = (val * scale).round() / scale;
    let normalized = if rounded.abs() < 1e-12 { 0.0 } else { rounded };
    let formatted = format!("{normalized:.decimals$}");
    if formatted.contains('.') {
        let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
        if trimmed.is_empty() || trimmed == "-0" {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    } else {
        formatted
    }
}

fn escape_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

struct SharedStringTable {
    map: HashMap<String, usize>,
    items: Vec<String>,
}

impl SharedStringTable {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            items: Vec::new(),
        }
    }

    fn intern(&mut self, value: &str) -> usize {
        if let Some(&idx) = self.map.get(value) {
            idx
        } else {
            let idx = self.items.len();
            self.items.push(value.to_string());
            self.map.insert(value.to_string(), idx);
            idx
        }
    }

    fn to_xml(&self) -> String {
        let count = self.items.len();
        let mut xml = String::with_capacity(count * 32 + 200);
        xml.push_str(&format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="{count}" uniqueCount="{count}">"#
        ));
        for item in &self.items {
            xml.push_str("<si><t>");
            xml.push_str(&escape_xml_text(item));
            xml.push_str("</t></si>");
        }
        xml.push_str("</sst>");
        xml
    }
}

// ---------------------------------------------------------------------------
// Static OOXML Boilerplate Parts
// ---------------------------------------------------------------------------

const CONTENT_TYPES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
  <Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>
</Types>"#;

const ROOT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

const WORKBOOK_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="PassagePlan" sheetId="1" r:id="rId1"/>
  </sheets>
</workbook>"#;

const WORKBOOK_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>
</Relationships>"#;

// Style indices:
//   s="0": Default (no border)
//   s="1": Header row (Arial 10pt bold, centered H/V, wrapText, thin #505050 border)
//   s="2": WP NO column (Arial 10pt, centered H/V, wrapText, thin #505050 border)
//   s="3": Data cells (Tahoma 10pt, centered H/V, wrapText, thin #505050 border)
const STYLES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <fonts count="3">
    <font><sz val="11"/><name val="Arial"/></font>
    <font><sz val="10"/><name val="Arial"/></font>
    <font><sz val="10"/><name val="Tahoma"/></font>
  </fonts>
  <fills count="2">
    <fill><patternFill patternType="none"/></fill>
    <fill><patternFill patternType="gray125"/></fill>
  </fills>
  <borders count="2">
    <border><left/><right/><top/><bottom/><diagonal/></border>
    <border>
      <left style="thin"><color rgb="FF505050"/></left>
      <right style="thin"><color rgb="FF505050"/></right>
      <top style="thin"><color rgb="FF505050"/></top>
      <bottom style="thin"><color rgb="FF505050"/></bottom>
      <diagonal/>
    </border>
  </borders>
  <cellStyleXfs count="1">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>
  </cellStyleXfs>
  <cellXfs count="4">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>
    <xf numFmtId="0" fontId="1" fillId="0" borderId="1" xfId="0" applyFont="1" applyBorder="1" applyAlignment="1">
      <alignment horizontal="center" vertical="center" wrapText="1"/>
    </xf>
    <xf numFmtId="0" fontId="1" fillId="0" borderId="1" xfId="0" applyFont="1" applyBorder="1" applyAlignment="1">
      <alignment horizontal="center" vertical="center" wrapText="1"/>
    </xf>
    <xf numFmtId="0" fontId="2" fillId="0" borderId="1" xfId="0" applyFont="1" applyBorder="1" applyAlignment="1">
      <alignment horizontal="center" vertical="center" wrapText="1"/>
    </xf>
  </cellXfs>
  <cellStyles count="1">
    <cellStyle name="Normal" xfId="0" builtinId="0"/>
  </cellStyles>
</styleSheet>"#;

// ---------------------------------------------------------------------------
// Minimal Standards-Compliant ZIP Writer (STORE / Method 0 + IEEE CRC-32)
// ---------------------------------------------------------------------------

struct ZipEntryMeta {
    name: Vec<u8>,
    crc32: u32,
    size: u32,
    local_header_offset: u32,
}

struct ZipWriter {
    buf: Vec<u8>,
    entries: Vec<ZipEntryMeta>,
}

impl ZipWriter {
    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(16 * 1024),
            entries: Vec::new(),
        }
    }

    fn add_file(&mut self, name: &str, data: &[u8]) {
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = data.len() as u32;
        let offset = self.buf.len() as u32;

        // Local file header (30 bytes + filename)
        self.buf.extend_from_slice(&0x0403_4b50_u32.to_le_bytes()); // signature
        self.buf.extend_from_slice(&20_u16.to_le_bytes()); // version needed (2.0)
        self.buf.extend_from_slice(&0x0800_u16.to_le_bytes()); // UTF-8 filename flag
        self.buf.extend_from_slice(&0_u16.to_le_bytes()); // method 0 (STORE)
        self.buf.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        self.buf.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        self.buf.extend_from_slice(&crc.to_le_bytes());
        self.buf.extend_from_slice(&size.to_le_bytes()); // compressed size
        self.buf.extend_from_slice(&size.to_le_bytes()); // uncompressed size
        self.buf
            .extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        self.buf.extend_from_slice(&0_u16.to_le_bytes()); // extra length
        self.buf.extend_from_slice(name_bytes);
        self.buf.extend_from_slice(data);

        self.entries.push(ZipEntryMeta {
            name: name_bytes.to_vec(),
            crc32: crc,
            size,
            local_header_offset: offset,
        });
    }

    fn finish(mut self) -> Vec<u8> {
        let cd_offset = self.buf.len() as u32;

        for entry in &self.entries {
            // Central directory file header (46 bytes + filename)
            self.buf.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
            self.buf.extend_from_slice(&20_u16.to_le_bytes()); // version made by
            self.buf.extend_from_slice(&20_u16.to_le_bytes()); // version needed
            self.buf.extend_from_slice(&0x0800_u16.to_le_bytes()); // UTF-8 flag
            self.buf.extend_from_slice(&0_u16.to_le_bytes()); // method 0 (STORE)
            self.buf.extend_from_slice(&0_u16.to_le_bytes()); // mod time
            self.buf.extend_from_slice(&0_u16.to_le_bytes()); // mod date
            self.buf.extend_from_slice(&entry.crc32.to_le_bytes());
            self.buf.extend_from_slice(&entry.size.to_le_bytes());
            self.buf.extend_from_slice(&entry.size.to_le_bytes());
            self.buf
                .extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
            self.buf.extend_from_slice(&0_u16.to_le_bytes()); // extra len
            self.buf.extend_from_slice(&0_u16.to_le_bytes()); // comment len
            self.buf.extend_from_slice(&0_u16.to_le_bytes()); // disk number
            self.buf.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
            self.buf.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
            self.buf
                .extend_from_slice(&entry.local_header_offset.to_le_bytes());
            self.buf.extend_from_slice(&entry.name);
        }

        let cd_size = (self.buf.len() as u32) - cd_offset;
        let entry_count = self.entries.len() as u16;

        // End of central directory record (22 bytes)
        self.buf.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        self.buf.extend_from_slice(&0_u16.to_le_bytes()); // disk number
        self.buf.extend_from_slice(&0_u16.to_le_bytes()); // disk with cd
        self.buf.extend_from_slice(&entry_count.to_le_bytes());
        self.buf.extend_from_slice(&entry_count.to_le_bytes());
        self.buf.extend_from_slice(&cd_size.to_le_bytes());
        self.buf.extend_from_slice(&cd_offset.to_le_bytes());
        self.buf.extend_from_slice(&0_u16.to_le_bytes()); // comment len

        self.buf
    }
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
