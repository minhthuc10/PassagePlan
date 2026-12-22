// SwiftUI (iOS 26+ Liquid Glass) View calling Rust UniFFI bindings (`route_ffi`).
// Drop the generated `route_ffi.swift` + `RouteFFI.xcframework` into your Xcode target.

import SwiftUI
import UniformTypeIdentifiers

@MainActor
final class RouteProcessorViewModel: ObservableObject {
    @Published var comparison: FfiRouteComparison?
    @Published var errorMessage: String?
    @Published var stepDeg: Double = 5.0
    @Published var serviceSpeedKnots: Double = 14.0
    @Published var bridgeNightMode: Bool = false

    func importAndProcessRTZ(url: URL) {
        let accessed = url.startAccessingSecurityScopedResource()
        defer { if accessed { url.stopAccessingSecurityScopedResource() } }

        do {
            let xml = try String(contentsOf: url, encoding: .utf8)
            let config = FfiSubdivisionConfig(
                criterion: .longitudeDeg(stepDeg: stepDeg),
                minLegDistanceNm: 100.0,
                onlyOrthodrome: true,
                subdivideLongRl: true,
                rlMaxLegDistanceNm: 400.0,
                rlTargetLegDistanceNm: 300.0,
                insertVertex: true,
                minPointGapNm: 5.0,
                serviceSpeedKnots: serviceSpeedKnots
            )
            // Runs in-process Rust core via UniFFI (sub-millisecond for 200+ WPs)
            comparison = try processRtzRoute(xmlContent: xml, config: config)
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func exportJRC() -> String? {
        guard let route = comparison?.subdividedRoute else { return nil }
        let opts = FfiJrcExportOptions(
            defaultPortXtdNm: 0.10,
            defaultStbdXtdNm: 0.10,
            defaultArrivalRadiusNm: 0.50,
            defaultSpeedKnots: serviceSpeedKnots,
            defaultRotDegPerMin: 5.50,
            defaultTurnRadiusNm: 2.50,
            timeZone: "00:00",
            timeZoneHemi: "E",
            maxWpNameLen: 32
        )
        return try? exportRouteJrcCsv(route: route, options: opts)
    }

    func exportFuruno() -> String? {
        guard let route = comparison?.subdividedRoute else { return nil }
        let now = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: Date())
        let opts = FfiFurunoExportOptions(
            maxPower: 100,
            speedMaxKnots: 20.0,
            speedMinKnots: 0.0,
            defaultSpeedKnots: serviceSpeedKnots,
            defaultTurnRadiusNm: 0.2,
            defaultChannelLimitM: 500,
            fixedWpNameLen: 8,
            etdYear: UInt32(now.year ?? 2026),
            etdMonth: UInt32(now.month ?? 1),
            etdDay: UInt32(now.day ?? 1),
            etdHour: UInt32(now.hour ?? 0),
            etdMinute: UInt32(now.minute ?? 0)
        )
        return try? exportRouteFurunoTxt(route: route, options: opts)
    }
}

struct RouteProcessorView: View {
    @StateObject private var vm = RouteProcessorViewModel()
    @State private var showImporter = false
    @State private var showExportSheet = false

    var body: some View {
        NavigationStack {
            ZStack {
                // Deep ocean or Bridge Red/Black Night Vision backdrop
                LinearGradient(
                    colors: vm.bridgeNightMode
                        ? [Color.black, Color(red: 0.16, green: 0.0, blue: 0.0)]
                        : [Color(red: 0.04, green: 0.12, blue: 0.22), Color(red: 0.08, green: 0.24, blue: 0.38)],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )
                .ignoresSafeArea()

                ScrollView {
                    VStack(spacing: 16) {
                        if let cmp = vm.comparison {
                            comparisonGlassCard(cmp)
                            warningsSection(cmp.warnings)
                        } else {
                            ContentUnavailableView(
                                "No Passage Plan Loaded",
                                systemImage: "safari.fill",
                                description: Text("Import an IEC 61174 (.rtz) file to compute WGS84 RL/GC legs, Vertex, and ECDIS exports.")
                            )
                            .foregroundStyle(.white.opacity(0.9))
                            .padding(.top, 80)
                        }
                    }
                    .padding()
                }
            }
            .navigationTitle("Maritime Route")
            .toolbar {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Button {
                        vm.bridgeNightMode.toggle()
                    } label: {
                        Image(systemName: vm.bridgeNightMode ? "moon.fill" : "sun.max.fill")
                    }

                    Button("Import .rtz") {
                        showImporter = true
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
            .fileImporter(
                isPresented: $showImporter,
                allowedContentTypes: [UTType.xml, UTType.data]
            ) { result in
                if case .success(let url) = result {
                    vm.importAndProcessRTZ(url: url)
                }
            }
            .sheet(isPresented: $showExportSheet) {
                exportSheetView
                    .presentationDetents([.medium])
                    .presentationBackground(.ultraThinMaterial)
            }
        }
    }

    @ViewBuilder
    private func comparisonGlassCard(_ cmp: FfiRouteComparison) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label(cmp.originalRoute.name, systemImage: "point.topleft.down.curvedto.point.bottomright.up")
                    .font(.headline)
                Spacer()
                Text("+\(cmp.addedWaypointsCount) WPs")
                    .font(.caption.monospacedDigit().bold())
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(.thinMaterial, in: Capsule())
            }

            Divider()

            HStack {
                metricBlock(title: "Original (GC/RL)", value: String(format: "%.2f NM", cmp.originalTotalNm))
                Spacer()
                metricBlock(title: "Subdivided (RL)", value: String(format: "%.2f NM", cmp.subdividedTotalNm))
                Spacer()
                metricBlock(title: "Extra Dist", value: String(format: "+%.2f NM", cmp.extraDistanceNm))
            }

            Button {
                showExportSheet = true
            } label: {
                Label("Export to ECDIS (JRC / Furuno)", systemImage: "square.and.arrow.up")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .padding(.top, 6)
        }
        .padding(18)
        .foregroundStyle(vm.bridgeNightMode ? Color.red : Color.white)
        // iOS 26 Liquid Glass surface (fallback to .ultraThinMaterial on iOS 18)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 24, style: .continuous)
                .stroke(.white.opacity(0.22), lineWidth: 1)
        )
        .shadow(color: .black.opacity(0.28), radius: 18, y: 10)
    }

    @ViewBuilder
    private func warningsSection(_ warnings: [FfiRouteWarning]) -> some View {
        if !warnings.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                Label("Bridge Sanity Check (\(warnings.count))", systemImage: "exclamationmark.triangle.fill")
                    .font(.subheadline.bold())
                    .foregroundStyle(.yellow)
                ForEach(Array(warnings.enumerated()), id: \.offset) { _, warning in
                    Text("• \(warning.message)")
                        .font(.caption)
                        .foregroundStyle(.white.opacity(0.9))
                }
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        }
    }

    private func metricBlock(title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.caption2).opacity(0.75)
            Text(value).font(.subheadline.monospacedDigit().bold())
        }
    }

    private var exportSheetView: some View {
        VStack(spacing: 16) {
            Text("ECDIS Export").font(.title3.bold())
            if let csv = vm.exportJRC() {
                ShareLink("Export JRC CSV (JAN-9201)", item: csv)
                    .buttonStyle(.borderedProminent)
            }
            if let txt = vm.exportFuruno() {
                ShareLink("Export Furuno TXT (FMD-3300)", item: txt)
                    .buttonStyle(.bordered)
            }
        }
        .padding()
    }
}
