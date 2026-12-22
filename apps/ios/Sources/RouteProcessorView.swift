import SwiftUI
import UIKit
import UniformTypeIdentifiers

enum IosCriterionMode: String, CaseIterable, Identifiable {
    case longitude = "Kinh độ (°)"
    case latitude = "Vĩ độ (°)"
    case distance = "Cự ly (NM)"
    var id: String { rawValue }
}

enum IosWpFilterMode: String, CaseIterable, Identifiable {
    case all = "Tất cả"
    case generated = "Mới chia"
    case named = "Có tên"
    var id: String { rawValue }
}

enum IosWorkspaceTab: String, CaseIterable, Identifiable {
    case waypoints = "WP"
    case warnings = "CB"
    case jrc = "JRC"
    case furuno = "Furuno"
    case rtz = "RTZ"
    var id: String { rawValue }
}

private let demoRtzXml = """
<?xml version="1.0" encoding="utf-8"?>
<route version="1.0" xmlns="http://www.cirm.org/RTZ/1/0">
  <routeInfo routeName="Demo Ocean Passage" />
  <waypoints>
    <waypoint id="1" name="Cape Calcanhar">
      <position lat="-4.7833333" lon="-34.9116667" />
      <leg geometryType="Loxodrome" />
    </waypoint>
    <waypoint id="2" name="Cape Of Good Hope">
      <position lat="-34.7" lon="18.1183333" />
      <leg geometryType="Orthodrome" />
    </waypoint>
    <waypoint id="3" name="South Madagascar">
      <position lat="-25.6429421" lon="47.4416201" />
      <leg geometryType="Loxodrome" />
    </waypoint>
    <waypoint id="4" name="Mauritius Off">
      <position lat="-20.6705" lon="57.993" />
      <leg geometryType="Loxodrome" />
    </waypoint>
    <waypoint id="5" name="Malacca Approach">
      <position lat="6.045" lon="94.725" />
      <leg geometryType="Loxodrome" />
    </waypoint>
    <waypoint id="6" name="South China Sea S">
      <position lat="7.5" lon="108.5" />
      <leg geometryType="Loxodrome" />
    </waypoint>
    <waypoint id="7" name="Taiwan Strait S">
      <position lat="21.6683" lon="120.9833" />
      <leg geometryType="Loxodrome" />
    </waypoint>
  </waypoints>
</route>
"""

@MainActor
final class RouteProcessorViewModel: ObservableObject {
    @Published var fileName: String?
    @Published var xmlContent: String?
    @Published var comparison: FfiRouteComparison?
    @Published var jrcPreview: String = ""
    @Published var furunoPreview: String = ""
    @Published var rtzPreview: String = ""
    @Published var jrcFileURL: URL?
    @Published var furunoFileURL: URL?
    @Published var rtzFileURL: URL?
    @Published var xlsxFileURL: URL?
    @Published var errorMessage: String?
    @Published var statusBanner: String?
    @Published var selectedWpId: UInt32?
    @Published var bridgeNightMode: Bool = false

    // Subdivision config (full Windows parity)
    @Published var criterionMode: IosCriterionMode = .longitude
    @Published var stepText: String = "5"
    @Published var minLegText: String = "100"
    @Published var serviceSpeedText: String = "14.0"
    @Published var gapText: String = "5.0"
    @Published var onlyGc: Bool = true
    @Published var insertVertex: Bool = true
    @Published var subdivideLongRl: Bool = true
    @Published var rlMaxText: String = "400"
    @Published var rlTargetText: String = "300"

    // JRC Export Profile
    @Published var jrcXtdText: String = "0.10"
    @Published var jrcArrRadText: String = "0.50"
    @Published var jrcSpeedText: String = "10.5"
    @Published var jrcTurnRadText: String = "2.50"
    @Published var jrcRotText: String = "5.50"
    @Published var jrcTzText: String = "00:00"

    // Furuno Export Profile
    @Published var furSpeedText: String = "10.0"
    @Published var furMaxSpeedText: String = "20.0"
    @Published var furTurnRadText: String = "0.2"
    @Published var furChnLimitText: String = "500"

    func loadDemoRoute() {
        fileName = "DemoPassage.rtz"
        xmlContent = demoRtzXml
        selectedWpId = nil
        recompute()
    }

    func importRTZ(url: URL) {
        let accessed = url.startAccessingSecurityScopedResource()
        defer { if accessed { url.stopAccessingSecurityScopedResource() } }

        do {
            let xml = try String(contentsOf: url, encoding: .utf8)
            fileName = url.lastPathComponent
            xmlContent = xml
            selectedWpId = nil
            recompute()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func onCriterionChanged(_ newMode: IosCriterionMode) {
        criterionMode = newMode
        let cur = Double(stepText) ?? 5.0
        if newMode == .distance && cur <= 30.0 {
            stepText = "300"
        } else if newMode != .distance && cur > 30.0 {
            stepText = "5"
        }
        recompute()
    }

    func recompute() {
        guard let xml = xmlContent else { return }

        let step = max(0.1, Double(stepText) ?? 5.0)
        let criterion: FfiSubdivisionCriterion
        switch criterionMode {
        case .longitude: criterion = .longitudeDeg(stepDeg: step)
        case .latitude: criterion = .latitudeDeg(stepDeg: step)
        case .distance: criterion = .distanceNm(stepNm: step)
        }

        let speedVal = Double(serviceSpeedText)
        let config = FfiSubdivisionConfig(
            criterion: criterion,
            minLegDistanceNm: max(0.0, Double(minLegText) ?? 100.0),
            onlyOrthodrome: onlyGc,
            subdivideLongRl: subdivideLongRl,
            rlMaxLegDistanceNm: max(50.0, Double(rlMaxText) ?? 400.0),
            rlTargetLegDistanceNm: max(50.0, Double(rlTargetText) ?? 300.0),
            insertVertex: insertVertex,
            minPointGapNm: max(0.1, Double(gapText) ?? 5.0),
            serviceSpeedKnots: (speedVal ?? 0) > 0 ? speedVal : nil
        )

        do {
            let cmp = try processRtzRoute(xmlContent: xml, config: config)
            let jrc = try exportRouteJrcCsv(route: cmp.subdividedRoute, options: buildJrcOptions())
            let fur = try exportRouteFurunoTxt(route: cmp.subdividedRoute, options: buildFurunoOptions())
            let rtz = try exportRouteRtzXml(route: cmp.subdividedRoute)
            let xlsxData = try exportRouteXlsx(route: cmp.subdividedRoute)

            comparison = cmp
            jrcPreview = jrc
            furunoPreview = fur
            rtzPreview = rtz
            errorMessage = nil

            let base = ((fileName ?? cmp.originalRoute.name) as NSString).deletingPathExtension
            jrcFileURL = writeTempExport(fileName: "\(base)_JRC.csv", content: jrc)
            furunoFileURL = writeTempExport(fileName: "\(base)_Furuno.txt", content: fur)
            rtzFileURL = writeTempExport(fileName: "\(base)_Subdivided.rtz", content: rtz)
            xlsxFileURL = writeTempBinaryExport(fileName: "\(base)_PassagePlan.xlsx", data: xlsxData)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func buildJrcOptions() -> FfiJrcExportOptions {
        let xtd = max(0.01, Double(jrcXtdText) ?? 0.10)
        return FfiJrcExportOptions(
            defaultPortXtdNm: xtd,
            defaultStbdXtdNm: xtd,
            defaultArrivalRadiusNm: max(0.01, Double(jrcArrRadText) ?? 0.50),
            defaultSpeedKnots: max(0.5, Double(jrcSpeedText) ?? 10.5),
            defaultRotDegPerMin: max(0.1, Double(jrcRotText) ?? 5.50),
            defaultTurnRadiusNm: max(0.05, Double(jrcTurnRadText) ?? 2.50),
            timeZone: jrcTzText.isEmpty ? "00:00" : jrcTzText,
            timeZoneHemi: "E",
            maxWpNameLen: 32
        )
    }

    private func buildFurunoOptions() -> FfiFurunoExportOptions {
        let now = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: Date())
        let chn = min(99_999, max(10, Int(furChnLimitText) ?? 500))
        return FfiFurunoExportOptions(
            maxPower: 100,
            speedMaxKnots: max(1.0, Double(furMaxSpeedText) ?? 20.0),
            speedMinKnots: 0.0,
            defaultSpeedKnots: max(0.5, Double(furSpeedText) ?? 10.0),
            defaultTurnRadiusNm: max(0.1, Double(furTurnRadText) ?? 0.2),
            defaultChannelLimitM: UInt32(chn),
            fixedWpNameLen: 8,
            etdYear: UInt32(now.year ?? 2026),
            etdMonth: UInt32(now.month ?? 1),
            etdDay: UInt32(now.day ?? 1),
            etdHour: UInt32(now.hour ?? 0),
            etdMinute: UInt32(now.minute ?? 0)
        )
    }

    private func writeTempExport(fileName: String, content: String) -> URL? {
        let safe = fileName.replacingOccurrences(of: "/", with: "_")
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(safe)
        try? content.write(to: url, atomically: true, encoding: .utf8)
        return url
    }

    private func writeTempBinaryExport(fileName: String, data: Data) -> URL? {
        let safe = fileName.replacingOccurrences(of: "/", with: "_")
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(safe)
        try? data.write(to: url, options: .atomic)
        return url
    }
}

struct RouteProcessorView: View {
    @StateObject private var vm = RouteProcessorViewModel()
    @State private var showImporter = false
    @State private var showSubdivisionConfig = false
    @State private var showExportProfile = false
    @State private var activeTab: IosWorkspaceTab = .waypoints
    @State private var searchQuery = ""
    @State private var wpFilter: IosWpFilterMode = .all

    private var primaryTint: Color {
        vm.bridgeNightMode ? .red : .white
    }

    var body: some View {
        NavigationStack {
            ZStack {
                LinearGradient(
                    colors: vm.bridgeNightMode
                        ? [Color.black, Color(red: 0.14, green: 0.0, blue: 0.0)]
                        : [Color(red: 0.04, green: 0.10, blue: 0.18), Color(red: 0.07, green: 0.20, blue: 0.33)],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )
                .ignoresSafeArea()

                ScrollView {
                    VStack(spacing: 12) {
                        subdivisionConfigCard
                        exportProfileCard

                        if let err = vm.errorMessage {
                            Text(err)
                                .font(.caption)
                                .foregroundStyle(.white)
                                .padding(12)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(Color.red.opacity(0.65), in: RoundedRectangle(cornerRadius: 12))
                        }

                        if let banner = vm.statusBanner {
                            Text(banner)
                                .font(.caption)
                                .padding(10)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .adaptiveGlassSurface(
                                    cornerRadius: 12,
                                    tint: vm.bridgeNightMode ? .red.opacity(0.22) : nil
                                )
                        }

                        if let cmp = vm.comparison {
                            kpiStrip(cmp)
                            exportActionButtons
                            RouteMiniMapView(
                                comparison: cmp,
                                selectedWpId: vm.selectedWpId,
                                nightVision: vm.bridgeNightMode
                            )
                            workspaceTabsSection(cmp)
                        } else {
                            emptyStateCard
                        }
                    }
                    .padding(12)
                    .foregroundStyle(primaryTint)
                }
            }
            .navigationTitle(vm.fileName ?? "PassagePlan")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Button("Mẫu") { vm.loadDemoRoute() }
                    Button {
                        vm.bridgeNightMode.toggle()
                    } label: {
                        Image(systemName: vm.bridgeNightMode ? "sun.max.fill" : "moon.fill")
                    }
                    Button("Mở .rtz") { showImporter = true }
                        .adaptiveGlassButtonStyle(prominent: true)
                }
            }
            .fileImporter(
                isPresented: $showImporter,
                allowedContentTypes: [UTType.xml, UTType.data]
            ) { result in
                if case .success(let url) = result {
                    vm.importRTZ(url: url)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    // MARK: - Settings Cards

    private var subdivisionConfigCard: some View {
        DisclosureGroup(isExpanded: $showSubdivisionConfig) {
            VStack(spacing: 10) {
                Picker("Tiêu chí", selection: Binding(
                    get: { vm.criterionMode },
                    set: { vm.onCriterionChanged($0) }
                )) {
                    ForEach(IosCriterionMode.allCases) { mode in
                        Text(mode.rawValue).tag(mode)
                    }
                }
                .pickerStyle(.segmented)

                HStack(spacing: 8) {
                    labeledField("Bước chia", text: $vm.stepText)
                    labeledField("Ngưỡng GC (NM)", text: $vm.minLegText)
                }
                HStack(spacing: 8) {
                    labeledField("Tốc độ (kn)", text: $vm.serviceSpeedText)
                    labeledField("Khe Vertex (NM)", text: $vm.gapText)
                }

                Toggle("Chia GC theo bước trên (GC → RL)", isOn: $vm.onlyGc)
                    .font(.caption)
                    .onChange(of: vm.onlyGc) { _, _ in vm.recompute() }
                Toggle("Ưu tiên chèn đúng điểm Vertex", isOn: $vm.insertVertex)
                    .font(.caption)
                    .onChange(of: vm.insertVertex) { _, _ in vm.recompute() }
                Toggle("Tự chia RL dài theo Long/Lat", isOn: $vm.subdivideLongRl)
                    .font(.caption)
                    .onChange(of: vm.subdivideLongRl) { _, _ in vm.recompute() }

                if vm.subdivideLongRl {
                    HStack(spacing: 8) {
                        labeledField("Ngưỡng RL (NM)", text: $vm.rlMaxText)
                        labeledField("Mục tiêu (NM)", text: $vm.rlTargetText)
                    }
                }

                Button("Áp dụng & Tính lại") { vm.recompute() }
                    .adaptiveGlassButtonStyle(prominent: true)
                    .controlSize(.small)
            }
            .padding(.top, 8)
        } label: {
            Text("Cấu hình chia chặng (\(vm.criterionMode.rawValue): \(vm.stepText) | RL>\(vm.rlMaxText)→\(vm.rlTargetText))")
                .font(.caption.bold())
        }
        .padding(14)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
    }

    private var exportProfileCard: some View {
        DisclosureGroup(isExpanded: $showExportProfile) {
            VStack(alignment: .leading, spacing: 8) {
                Text("JRC CSV Profile").font(.caption2.bold()).opacity(0.8)
                HStack(spacing: 8) {
                    labeledField("XTD (NM)", text: $vm.jrcXtdText)
                    labeledField("Arr.Rad", text: $vm.jrcArrRadText)
                    labeledField("Speed", text: $vm.jrcSpeedText)
                }
                HStack(spacing: 8) {
                    labeledField("Turn Rad", text: $vm.jrcTurnRadText)
                    labeledField("ROT", text: $vm.jrcRotText)
                    labeledField("TZ", text: $vm.jrcTzText)
                }
                Divider()
                Text("Furuno TXT Profile").font(.caption2.bold()).opacity(0.8)
                HStack(spacing: 8) {
                    labeledField("Plan Spd", text: $vm.furSpeedText)
                    labeledField("Max Spd", text: $vm.furMaxSpeedText)
                }
                HStack(spacing: 8) {
                    labeledField("Turn Rad", text: $vm.furTurnRadText)
                    labeledField("CHN (m)", text: $vm.furChnLimitText)
                }
                Button("Cập nhật Profile") { vm.recompute() }
                    .adaptiveGlassButtonStyle()
                    .controlSize(.small)
            }
            .padding(.top, 8)
        } label: {
            Text("Cấu hình xuất ECDIS (JRC / Furuno)")
                .font(.caption.bold())
        }
        .padding(14)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
    }

    private func labeledField(_ title: String, text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.caption2).opacity(0.75)
            TextField(title, text: text)
                .textFieldStyle(.roundedBorder)
                .font(.caption.monospaced())
                .foregroundStyle(.primary)
                .keyboardType(.decimalPad)
        }
    }

    // MARK: - KPIs & Exports

    private func kpiStrip(_ cmp: FfiRouteComparison) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            AdaptiveGlassContainer(spacing: 10) {
                HStack(spacing: 10) {
                    kpiBox(
                        "Waypoints",
                        "\(cmp.originalRoute.waypoints.count) → \(cmp.subdividedRoute.waypoints.count)",
                        "+\(cmp.addedWaypointsCount) WP mới"
                    )
                    kpiBox(
                        "Cự ly gốc",
                        String(format: "%.2f NM", cmp.originalTotalNm),
                        cmp.originalRoute.name
                    )
                    kpiBox(
                        "Sau chia RL",
                        String(format: "%.2f NM", cmp.subdividedTotalNm),
                        "Toàn bộ RL"
                    )
                    kpiBox(
                        "Độ lệch",
                        String(format: "+%.3f NM", cmp.extraDistanceNm),
                        cmp.extraTimeHours.map { String(format: "+%.4f%% • +%.2fh", cmp.extraDistancePercent, $0) }
                            ?? String(format: "+%.4f%%", cmp.extraDistancePercent)
                    )
                    kpiBox(
                        "VTX / Cảnh báo",
                        "\(cmp.verticesOnRoute.count) / \(cmp.warnings.count)",
                        cmp.warnings.isEmpty ? "An toàn" : "Xem tab Cảnh báo"
                    )
                }
            }
        }
    }

    private func kpiBox(_ label: String, _ value: String, _ sub: String) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label).font(.caption2).opacity(0.75)
            Text(value).font(.subheadline.monospacedDigit().bold())
            Text(sub).font(.caption2).opacity(0.7).lineLimit(1)
        }
        .frame(width: 138, alignment: .leading)
        .padding(10)
        .adaptiveGlassSurface(
            cornerRadius: 14,
            tint: vm.bridgeNightMode ? .red.opacity(0.20) : nil
        )
    }

    private var exportActionButtons: some View {
        AdaptiveGlassContainer(spacing: 10) {
            VStack(spacing: 8) {
                HStack(spacing: 10) {
                    if let jrcURL = vm.jrcFileURL {
                        ShareLink(item: jrcURL) {
                            Label("Xuất JRC (.csv)", systemImage: "square.and.arrow.up")
                                .font(.caption.bold())
                                .frame(maxWidth: .infinity)
                        }
                        .adaptiveGlassButtonStyle(prominent: true)
                    }
                    if let furURL = vm.furunoFileURL {
                        ShareLink(item: furURL) {
                            Label("Xuất Furuno (.txt)", systemImage: "square.and.arrow.up")
                                .font(.caption.bold())
                                .frame(maxWidth: .infinity)
                        }
                        .adaptiveGlassButtonStyle()
                    }
                }
                HStack(spacing: 10) {
                    if let rtzURL = vm.rtzFileURL {
                        ShareLink(item: rtzURL) {
                            Label("Xuất RTZ (.rtz)", systemImage: "point.topleft.down.curvedto.point.bottomright.up")
                                .font(.caption.bold())
                                .frame(maxWidth: .infinity)
                        }
                        .adaptiveGlassButtonStyle()
                    }
                    if let xlsxURL = vm.xlsxFileURL {
                        ShareLink(item: xlsxURL) {
                            Label("Xuất Excel (.xlsx)", systemImage: "tablecells")
                                .font(.caption.bold())
                                .frame(maxWidth: .infinity)
                        }
                        .adaptiveGlassButtonStyle()
                    }
                }
            }
        }
    }

    // MARK: - 5-Tab Workspace

    private func workspaceTabsSection(_ cmp: FfiRouteComparison) -> some View {
        VStack(spacing: 10) {
            Picker("Tab", selection: $activeTab) {
                ForEach(IosWorkspaceTab.allCases) { tab in
                    if tab == .warnings {
                        Text("CB (\(cmp.warnings.count))").tag(tab)
                    } else {
                        Text(tab.rawValue).tag(tab)
                    }
                }
            }
            .pickerStyle(.segmented)

            switch activeTab {
            case .waypoints:
                waypointsTabView(cmp)
            case .warnings:
                warningsTabView(cmp.warnings)
            case .jrc:
                previewBox(title: "JRC ECDIS CSV (17 cột, CRLF)", content: vm.jrcPreview)
            case .furuno:
                previewBox(title: "Furuno ECDIS TXT (Tab-delimited, NAME 8 ký tự)", content: vm.furunoPreview)
            case .rtz:
                previewBox(title: "IEC 61174 Annex S (.rtz XML)", content: vm.rtzPreview)
            }
        }
        .padding(12)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
    }

    private func waypointsTabView(_ cmp: FfiRouteComparison) -> some View {
        let wps = cmp.subdividedRoute.waypoints
        let legs = cmp.subdividedLegs
        let q = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()

        let items: [(Int, FfiWaypoint, FfiComputedLeg?)] = wps.enumerated().compactMap { idx, wp in
            let leg = idx > 0 ? legs[idx - 1] : nil
            switch wpFilter {
            case .all: break
            case .generated: if !wp.isGenerated && !wp.isVertex { return nil }
            case .named: if wp.name.isEmpty { return nil }
            }
            if !q.isEmpty {
                let hay = "\(idx) \(wp.id) \(wp.name)".lowercased()
                if !hay.contains(q) { return nil }
            }
            return (idx, wp, leg)
        }

        return VStack(spacing: 8) {
            TextField("Tìm WP / tên (vd: Long 35, Vertex)...", text: $searchQuery)
                .textFieldStyle(.roundedBorder)
                .font(.caption)
                .foregroundStyle(.primary)

            Picker("Lọc", selection: $wpFilter) {
                ForEach(IosWpFilterMode.allCases) { mode in
                    Text(mode.rawValue).tag(mode)
                }
            }
            .pickerStyle(.segmented)

            LazyVStack(spacing: 6) {
                ForEach(items, id: \.1.id) { idx, wp, leg in
                    let isSelected = vm.selectedWpId == wp.id
                    Button {
                        vm.selectedWpId = wp.id
                    } label: {
                        VStack(alignment: .leading, spacing: 3) {
                            HStack {
                                Text(String(format: "%03d  %@", idx, wp.name.isEmpty ? "—" : wp.name))
                                    .font(.caption.bold())
                                    .lineLimit(1)
                                Spacer()
                                Text(wp.isVertex ? "VERTEX" : (wp.isGenerated ? "AUTO-RL" : (idx == 0 ? "DEP" : (wp.geometryType == .orthodrome ? "GC" : "RL"))))
                                    .font(.caption2.monospaced().bold())
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(.thinMaterial, in: Capsule())
                            }
                            Text("\(wp.latDmm)   \(wp.lonDmm)")
                                .font(.caption2.monospaced())
                            if let leg = leg {
                                Text(
                                    String(format: "Co: %05.1f°T  |  Dist: %.2f NM%@", leg.initialCourseDeg, leg.distanceNm, leg.crossesAntimeridian ? "  |  180°" : "")
                                )
                                .font(.caption2.monospaced())
                                .opacity(0.75)
                            }
                        }
                        .padding(9)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            isSelected ? Color.cyan.opacity(0.25) : Color.black.opacity(0.22),
                            in: RoundedRectangle(cornerRadius: 10)
                        )
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    private func warningsTabView(_ warnings: [FfiRouteWarning]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if warnings.isEmpty {
                Text("Tuyến hợp lệ — không phát hiện cảnh báo an toàn.")
                    .font(.caption)
                    .opacity(0.8)
                    .padding(12)
            } else {
                ForEach(Array(warnings.enumerated()), id: \.offset) { _, w in
                    VStack(alignment: .leading, spacing: 3) {
                        Text("WP #\(w.waypointId)")
                            .font(.caption2.monospaced().bold())
                            .foregroundStyle(.yellow)
                        Text(w.message)
                            .font(.caption)
                    }
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.orange.opacity(0.2), in: RoundedRectangle(cornerRadius: 10))
                }
            }
        }
    }

    private func previewBox(title: String, content: String) -> some View {
        let previewLines = content.split(separator: "\n", omittingEmptySubsequences: false)
        let clipped = previewLines.prefix(60).joined(separator: "\n")
            + (previewLines.count > 60 ? "\n... (\(previewLines.count) dòng tổng cộng)" : "")

        return VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(title).font(.caption2).opacity(0.8)
                Spacer()
                Button("Copy") {
                    UIPasteboard.general.string = content
                    vm.statusBanner = "Đã copy nội dung vào clipboard."
                }
                .adaptiveGlassButtonStyle()
                .controlSize(.mini)
            }
            ScrollView(.horizontal) {
                Text(clipped)
                    .font(.system(size: 10, design: .monospaced))
                    .textSelection(.enabled)
            }
            .padding(8)
            .background(Color.black.opacity(0.35), in: RoundedRectangle(cornerRadius: 8))
        }
    }

    private var emptyStateCard: some View {
        VStack(spacing: 12) {
            ContentUnavailableView(
                "Chưa nạp tuyến .rtz",
                systemImage: "safari.fill",
                description: Text("Mở file IEC 61174 (.rtz) hoặc nạp tuyến mẫu để tính toán WGS84, chia nhỏ GC/RL, xác định Vertex và xuất JRC / Furuno.")
            )
            AdaptiveGlassContainer(spacing: 10) {
                HStack(spacing: 10) {
                    Button("Mở file .rtz") { showImporter = true }
                        .adaptiveGlassButtonStyle(prominent: true)
                    Button("Nạp tuyến mẫu") { vm.loadDemoRoute() }
                        .adaptiveGlassButtonStyle()
                }
            }
        }
        .padding(.vertical, 40)
    }
}
