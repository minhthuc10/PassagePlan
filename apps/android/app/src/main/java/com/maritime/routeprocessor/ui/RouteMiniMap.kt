package com.maritime.routeprocessor.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import uniffi.route_ffi.FfiRouteComparison
import uniffi.route_ffi.FfiWaypoint
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

private data class UnwrappedPoint(
    val wp: FfiWaypoint,
    val uLon: Double,
)

private fun unwrapTrack(waypoints: List<FfiWaypoint>): List<UnwrappedPoint> {
    if (waypoints.isEmpty()) return emptyList()
    val out = ArrayList<UnwrappedPoint>(waypoints.size)
    var prevLon = waypoints[0].lon
    var accLon = prevLon
    out.add(UnwrappedPoint(waypoints[0], accLon))
    for (i in 1 until waypoints.size) {
        var diff = waypoints[i].lon - prevLon
        if (diff > 180.0) diff -= 360.0
        if (diff < -180.0) diff += 360.0
        accLon += diff
        prevLon = waypoints[i].lon
        out.add(UnwrappedPoint(waypoints[i], accLon))
    }
    return out
}

@Composable
fun RouteMiniMapCard(
    comparison: FfiRouteComparison,
    selectedWpId: UInt?,
    nightVision: Boolean,
    modifier: Modifier = Modifier,
) {
    var scale by remember(comparison) { mutableFloatStateOf(1f) }
    var panOffset by remember(comparison) { mutableStateOf(Offset.Zero) }

    val origTrack = remember(comparison) { unwrapTrack(comparison.originalRoute.waypoints) }
    val subTrack = remember(comparison) { unwrapTrack(comparison.subdividedRoute.waypoints) }

    val bounds = remember(subTrack) {
        var minLon = Double.POSITIVE_INFINITY
        var maxLon = Double.NEGATIVE_INFINITY
        var minLat = Double.POSITIVE_INFINITY
        var maxLat = Double.NEGATIVE_INFINITY
        for (p in subTrack) {
            if (p.uLon < minLon) minLon = p.uLon
            if (p.uLon > maxLon) maxLon = p.uLon
            if (p.wp.lat < minLat) minLat = p.wp.lat
            if (p.wp.lat > maxLat) maxLat = p.wp.lat
        }
        val lonSpan = max(2.0, maxLon - minLon)
        val latSpan = max(2.0, maxLat - minLat)
        doubleArrayOf(
            minLon - lonSpan * 0.08,
            maxLon + lonSpan * 0.08,
            max(-85.0, minLat - latSpan * 0.14),
            min(85.0, maxLat + latSpan * 0.14),
        )
    }

    val canvasBg = if (nightVision) Color.Black else Color(0xFF07101B)
    val gridColor = if (nightVision) Color(0x38B91C1C) else Color(0x2494B8DA)
    val axisColor = if (nightVision) Color(0x66EF4444) else Color(0x4838BDF8)
    val origColor = if (nightVision) Color(0x8CFF8533) else Color(0x8CF59E0B)
    val rlColor = if (nightVision) Color(0xFFFF3B30) else Color(0xFF38BDF8)
    val dotOrigColor = if (nightVision) Color(0xFFFF6B6B) else Color(0xFFE2E8F0)
    val dotGenColor = if (nightVision) Color(0xFFFF9F1C) else Color(0xFFF59E0B)
    val dotVtxColor = if (nightVision) Color.White else Color(0xFFF43F5E)

    ElevatedCard(modifier = modifier.fillMaxWidth()) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column {
                    Text(
                        "Offline Route Map (180° Safe)",
                        style = MaterialTheme.typography.titleSmall
                    )
                    Text(
                        "Pinch to zoom • Drag to pan",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    FilledTonalButton(
                        onClick = { scale = (scale * 1.35f).coerceAtMost(20f) },
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 2.dp),
                        modifier = Modifier.height(32.dp)
                    ) { Text("+") }
                    FilledTonalButton(
                        onClick = { scale = (scale / 1.35f).coerceAtLeast(0.6f) },
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 2.dp),
                        modifier = Modifier.height(32.dp)
                    ) { Text("-") }
                    FilledTonalButton(
                        onClick = {
                            scale = 1f
                            panOffset = Offset.Zero
                        },
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 2.dp),
                        modifier = Modifier.height(32.dp)
                    ) { Text("Fit") }
                }
            }

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(230.dp)
                    .padding(horizontal = 10.dp)
                    .padding(bottom = 10.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(canvasBg)
                    .pointerInput(comparison) {
                        detectTransformGestures { _, pan, zoom, _ ->
                            scale = (scale * zoom).coerceIn(0.6f, 25f)
                            panOffset += pan
                        }
                    }
            ) {
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val w = size.width
                    val h = size.height
                    val minLon = bounds[0]
                    val maxLon = bounds[1]
                    val minLat = bounds[2]
                    val maxLat = bounds[3]
                    val lonSpan = maxLon - minLon
                    val latSpan = maxLat - minLat
                    val pad = 28f
                    val baseScale = min((w - pad * 2) / lonSpan, (h - pad * 2) / latSpan).toFloat()
                    val s = baseScale * scale
                    val midLon = 0.5 * (minLon + maxLon)
                    val midLat = 0.5 * (minLat + maxLat)

                    fun project(uLon: Double, lat: Double): Offset = Offset(
                        x = w * 0.5f + ((uLon - midLon) * s).toFloat() + panOffset.x,
                        y = h * 0.5f - ((lat - midLat) * s).toFloat() + panOffset.y,
                    )

                    // Graticule grid
                    val step = when {
                        lonSpan / scale > 90 -> 30.0
                        lonSpan / scale > 30 -> 15.0
                        else -> 5.0
                    }
                    val startLon = floor((minLon - 30.0) / step) * step
                    val endLon = ceil((maxLon + 30.0) / step) * step
                    var lon = startLon
                    while (lon <= endLon) {
                        val p = project(lon, 0.0)
                        if (p.x in -10f..(w + 10f)) {
                            val isPrimeOrDate = abs(lon % 180.0) < 1e-6
                            drawLine(
                                color = if (isPrimeOrDate) axisColor else gridColor,
                                start = Offset(p.x, 0f),
                                end = Offset(p.x, h),
                                strokeWidth = if (isPrimeOrDate) 1.5f else 1f
                            )
                        }
                        lon += step
                    }
                    var lat = -75.0
                    while (lat <= 75.0) {
                        val p = project(midLon, lat)
                        if (p.y in -10f..(h + 10f)) {
                            drawLine(
                                color = if (lat == 0.0) axisColor else gridColor,
                                start = Offset(0f, p.y),
                                end = Offset(w, p.y),
                                strokeWidth = if (lat == 0.0) 1.5f else 1f
                            )
                        }
                        lat += step
                    }

                    // Original Track (dashed)
                    if (origTrack.size > 1) {
                        val origPath = Path()
                        origTrack.forEachIndexed { i, pt ->
                            val sp = project(pt.uLon, pt.wp.lat)
                            if (i == 0) origPath.moveTo(sp.x, sp.y) else origPath.lineTo(sp.x, sp.y)
                        }
                        drawPath(
                            path = origPath,
                            color = origColor,
                            style = Stroke(
                                width = 2.5f,
                                pathEffect = PathEffect.dashPathEffect(floatArrayOf(12f, 8f), 0f)
                            )
                        )
                    }

                    // Subdivided RL Track (solid)
                    if (subTrack.size > 1) {
                        val subPath = Path()
                        subTrack.forEachIndexed { i, pt ->
                            val sp = project(pt.uLon, pt.wp.lat)
                            if (i == 0) subPath.moveTo(sp.x, sp.y) else subPath.lineTo(sp.x, sp.y)
                        }
                        drawPath(
                            path = subPath,
                            color = rlColor,
                            style = Stroke(width = 3.5f)
                        )
                    }

                    // Waypoint Markers
                    subTrack.forEachIndexed { idx, pt ->
                        val sp = project(pt.uLon, pt.wp.lat)
                        if (selectedWpId != null && pt.wp.id == selectedWpId) {
                            drawCircle(
                                color = dotVtxColor,
                                radius = 14f,
                                center = sp,
                                style = Stroke(width = 3f)
                            )
                        }
                        when {
                            pt.wp.isVertex -> {
                                rotate(45f, pivot = sp) {
                                    drawRect(
                                        color = dotVtxColor,
                                        topLeft = Offset(sp.x - 7f, sp.y - 7f),
                                        size = Size(14f, 14f)
                                    )
                                }
                            }
                            pt.wp.isGenerated -> {
                                drawCircle(color = dotGenColor, radius = 6.5f, center = sp)
                            }
                            else -> {
                                val r = if (idx == 0 || idx == subTrack.lastIndex) 7.5f else 4f
                                drawCircle(color = dotOrigColor, radius = r, center = sp)
                            }
                        }
                    }
                }
            }
        }
    }
}
