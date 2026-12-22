import SwiftUI

private struct UnwrappedMapPoint {
    let wp: FfiWaypoint
    let uLon: Double
}

private func unwrapRouteWaypoints(_ waypoints: [FfiWaypoint]) -> [UnwrappedMapPoint] {
    guard let first = waypoints.first else { return [] }
    var result: [UnwrappedMapPoint] = []
    result.reserveCapacity(waypoints.count)
    var prevLon = first.lon
    var accLon = prevLon
    result.append(UnwrappedMapPoint(wp: first, uLon: accLon))
    for wp in waypoints.dropFirst() {
        var diff = wp.lon - prevLon
        if diff > 180.0 { diff -= 360.0 }
        if diff < -180.0 { diff += 360.0 }
        accLon += diff
        prevLon = wp.lon
        result.append(UnwrappedMapPoint(wp: wp, uLon: accLon))
    }
    return result
}

struct RouteMiniMapView: View {
    let comparison: FfiRouteComparison
    let selectedWpId: UInt32?
    let nightVision: Bool

    @State private var scale: CGFloat = 1.0
    @State private var lastScale: CGFloat = 1.0
    @State private var panOffset: CGSize = .zero
    @State private var lastPanOffset: CGSize = .zero

    private var origTrack: [UnwrappedMapPoint] {
        unwrapRouteWaypoints(comparison.originalRoute.waypoints)
    }

    private var subTrack: [UnwrappedMapPoint] {
        unwrapRouteWaypoints(comparison.subdividedRoute.waypoints)
    }

    private var bounds: (minLon: Double, maxLon: Double, minLat: Double, maxLat: Double) {
        let pts = subTrack
        guard !pts.isEmpty else { return (-180, 180, -60, 60) }
        var minLon = Double.infinity
        var maxLon = -Double.infinity
        var minLat = Double.infinity
        var maxLat = -Double.infinity
        for p in pts {
            if p.uLon < minLon { minLon = p.uLon }
            if p.uLon > maxLon { maxLon = p.uLon }
            if p.wp.lat < minLat { minLat = p.wp.lat }
            if p.wp.lat > maxLat { maxLat = p.wp.lat }
        }
        let lonSpan = max(2.0, maxLon - minLon)
        let latSpan = max(2.0, maxLat - minLat)
        return (
            minLon - lonSpan * 0.08,
            maxLon + lonSpan * 0.08,
            max(-85.0, minLat - latSpan * 0.14),
            min(85.0, maxLat + latSpan * 0.14)
        )
    }

    var body: some View {
        VStack(spacing: 8) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Offline Route Map (180° Safe)")
                        .font(.subheadline.bold())
                    Text("Pinch to zoom • Drag to pan")
                        .font(.caption2)
                        .opacity(0.7)
                }
                Spacer()
                AdaptiveGlassContainer(spacing: 6) {
                    HStack(spacing: 6) {
                        Button("+") {
                            scale = min(20.0, scale * 1.35)
                            lastScale = scale
                        }
                        .adaptiveGlassButtonStyle()
                        .controlSize(.mini)

                        Button("−") {
                            scale = max(0.6, scale / 1.35)
                            lastScale = scale
                        }
                        .adaptiveGlassButtonStyle()
                        .controlSize(.mini)

                        Button("Fit") {
                            scale = 1.0
                            lastScale = 1.0
                            panOffset = .zero
                            lastPanOffset = .zero
                        }
                        .adaptiveGlassButtonStyle()
                        .controlSize(.mini)
                    }
                }
            }

            Canvas { context, size in
                let w = size.width
                let h = size.height
                let b = bounds
                let lonSpan = b.maxLon - b.minLon
                let latSpan = b.maxLat - b.minLat
                let pad: CGFloat = 24
                let baseScale = min((w - pad * 2) / CGFloat(lonSpan), (h - pad * 2) / CGFloat(latSpan))
                let s = baseScale * scale
                let midLon = 0.5 * (b.minLon + b.maxLon)
                let midLat = 0.5 * (b.minLat + b.maxLat)

                func project(_ uLon: Double, _ lat: Double) -> CGPoint {
                    CGPoint(
                        x: w * 0.5 + CGFloat(uLon - midLon) * s + panOffset.width,
                        y: h * 0.5 - CGFloat(lat - midLat) * s + panOffset.height
                    )
                }

                let gridColor = nightVision ? Color.red.opacity(0.24) : Color.cyan.opacity(0.14)
                let axisColor = nightVision ? Color.red.opacity(0.45) : Color.cyan.opacity(0.32)
                let origColor = nightVision ? Color.orange.opacity(0.55) : Color.orange.opacity(0.6)
                let rlColor = nightVision ? Color.red : Color.cyan
                let dotOrig = nightVision ? Color.red.opacity(0.85) : Color.white
                let dotGen = Color.orange
                let dotVtx = nightVision ? Color.white : Color.pink

                // Graticule
                let step: Double = (lonSpan / Double(scale) > 90) ? 30 : (lonSpan / Double(scale) > 30 ? 15 : 5)
                var lon = floor((b.minLon - 30) / step) * step
                let endLon = ceil((b.maxLon + 30) / step) * step
                while lon <= endLon {
                    let p = project(lon, 0)
                    if p.x >= -10 && p.x <= w + 10 {
                        var line = Path()
                        line.move(to: CGPoint(x: p.x, y: 0))
                        line.addLine(to: CGPoint(x: p.x, y: h))
                        let isPrime = abs(lon.truncatingRemainder(dividingBy: 180)) < 1e-6
                        context.stroke(line, with: .color(isPrime ? axisColor : gridColor), lineWidth: isPrime ? 1.2 : 0.8)
                    }
                    lon += step
                }

                var lat: Double = -75
                while lat <= 75 {
                    let p = project(midLon, lat)
                    if p.y >= -10 && p.y <= h + 10 {
                        var line = Path()
                        line.move(to: CGPoint(x: 0, y: p.y))
                        line.addLine(to: CGPoint(x: w, y: p.y))
                        context.stroke(line, with: .color(lat == 0 ? axisColor : gridColor), lineWidth: lat == 0 ? 1.2 : 0.8)
                    }
                    lat += step
                }

                // Original Track (dashed)
                let oPts = origTrack
                if oPts.count > 1 {
                    var origPath = Path()
                    for (idx, p) in oPts.enumerated() {
                        let sp = project(p.uLon, p.wp.lat)
                        if idx == 0 { origPath.move(to: sp) } else { origPath.addLine(to: sp) }
                    }
                    context.stroke(
                        origPath,
                        with: .color(origColor),
                        style: StrokeStyle(lineWidth: 1.5, dash: [6, 4])
                    )
                }

                // Subdivided RL Track (solid)
                let sPts = subTrack
                if sPts.count > 1 {
                    var subPath = Path()
                    for (idx, p) in sPts.enumerated() {
                        let sp = project(p.uLon, p.wp.lat)
                        if idx == 0 { subPath.move(to: sp) } else { subPath.addLine(to: sp) }
                    }
                    context.stroke(subPath, with: .color(rlColor), lineWidth: 2.2)
                }

                // Waypoint markers
                for (idx, p) in sPts.enumerated() {
                    let sp = project(p.uLon, p.wp.lat)
                    if let sel = selectedWpId, sel == p.wp.id {
                        let ring = Path(ellipseIn: CGRect(x: sp.x - 8, y: sp.y - 8, width: 16, height: 16))
                        context.stroke(ring, with: .color(dotVtx), lineWidth: 2)
                    }
                    if p.wp.isVertex {
                        var diamond = Path()
                        diamond.move(to: CGPoint(x: sp.x, y: sp.y - 5.5))
                        diamond.addLine(to: CGPoint(x: sp.x + 5.5, y: sp.y))
                        diamond.addLine(to: CGPoint(x: sp.x, y: sp.y + 5.5))
                        diamond.addLine(to: CGPoint(x: sp.x - 5.5, y: sp.y))
                        diamond.closeSubpath()
                        context.fill(diamond, with: .color(dotVtx))
                    } else if p.wp.isGenerated {
                        let dot = Path(ellipseIn: CGRect(x: sp.x - 3.5, y: sp.y - 3.5, width: 7, height: 7))
                        context.fill(dot, with: .color(dotGen))
                    } else {
                        let r: CGFloat = (idx == 0 || idx == sPts.count - 1) ? 4.2 : 2.2
                        let dot = Path(ellipseIn: CGRect(x: sp.x - r, y: sp.y - r, width: r * 2, height: r * 2))
                        context.fill(dot, with: .color(dotOrig))
                    }
                }
            }
            .frame(height: 220)
            .background(nightVision ? Color.black : Color(red: 0.03, green: 0.06, blue: 0.11))
            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .gesture(
                SimultaneousGesture(
                    MagnificationGesture()
                        .onChanged { value in
                            scale = max(0.6, min(25.0, lastScale * value))
                        }
                        .onEnded { _ in
                            lastScale = scale
                        },
                    DragGesture()
                        .onChanged { value in
                            panOffset = CGSize(
                                width: lastPanOffset.width + value.translation.width,
                                height: lastPanOffset.height + value.translation.height
                            )
                        }
                        .onEnded { _ in
                            lastPanOffset = panOffset
                        }
                )
            )
        }
        .padding(14)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .stroke(.white.opacity(nightVision ? 0.12 : 0.2), lineWidth: 1)
        )
    }
}
