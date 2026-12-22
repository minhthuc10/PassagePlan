# PassagePlan — Maritime Route Processor (WGS84 / IEC 61174 RTZ)

Cross-platform offline maritime passage planning & ECDIS route processor powered by a single **Rust WGS84 Core Engine** (`route-core`) with native UIs:

- **Windows Desktop**: Tauri v2 (`apps/desktop`) — offline interactive mini-map, Bridge Night Vision mode, native Win32 dialogs
- **Android**: Jetpack Compose + Material 3 Dynamic Color (`apps/android`) via UniFFI (`route-ffi`)
- **iOS**: SwiftUI Glass + Bridge Night Vision (`apps/ios`) via UniFFI (`RouteFFI.xcframework`)

## Core Features
- **IEC 61174 Annex S (`.rtz` v1.0 / v1.1 / v1.2)** XML parser (`quick-xml` + `serde`)
- **WGS84 Geodesy**: Exact ellipsoidal Rhumb Line (Isometric Latitude $\psi$, $O(e^8)$ Meridian Arc $M$) & Karney Great Circle (`geographiclib-rs`)
- **Exact Geodesic Vertex Detection** & **Auto Leg Subdivision**:
  - Great Circle (GC → RL) by Longitude (°), Latitude (°), or Distance (NM), inserting exact `Vertex`
  - Auto-subdivides long Rhumb Line (`RL > 400 NM`) legs along clean `Long XX` / `Lat XX` lines (~`300 NM` per leg)
  - Bridge-standard waypoint naming: `Long 35`, `Lat 15`, `Vertex`
- **Shipboard ECDIS Exporters**:
  - **JRC ECDIS Route Sheet CSV** (`JAN-701B/901B/7201/9201` exact 17-column format)
  - **Furuno ECDIS Route Table TXT** (`FMD-3200/3300/FEA-2107` exact tab-delimited format with 8-char fixed `NAME`)

## Automated Builds (GitHub Actions)
Every push to `main` or tag (`v*`) automatically builds and uploads artifacts in **Actions**:
- `PassagePlan-Android-APK` (`.apk`)
- `PassagePlan-iOS-IPA` (unsigned `.ipa` for sideloading / AltStore / Sideloadly)
- `PassagePlan-Windows-EXE` (`MaritimeRouteProcessor.exe`)
