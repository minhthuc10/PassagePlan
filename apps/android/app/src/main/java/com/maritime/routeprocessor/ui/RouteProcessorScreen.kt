package com.maritime.routeprocessor.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.route_ffi.*
import java.util.Calendar

private enum class CriterionMode(val label: String) {
    LONGITUDE("Kinh độ (°)"),
    LATITUDE("Vĩ độ (°)"),
    DISTANCE("Cự ly (NM)"),
}

private enum class WpFilterMode(val label: String) {
    ALL("Tất cả"),
    GENERATED("Mới chia / VTX"),
    NAMED("Có tên"),
}

private const val DEMO_RTZ_XML = """<?xml version="1.0" encoding="utf-8"?>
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
</route>"""

private data class ComputedExports(
    val comparison: FfiRouteComparison,
    val jrc: String,
    val furuno: String,
    val rtz: String,
    val xlsx: ByteArray,
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RouteProcessorScreen(
    nightVision: Boolean,
    onToggleNightVision: () -> Unit,
    onPickRtzFile: (onLoaded: (fileName: String, xml: String) -> Unit) -> Unit,
    onSaveExport: (fileName: String, mimeType: String, bytes: ByteArray) -> Unit,
    onToast: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val clipboard = LocalClipboardManager.current

    // Loaded file & computed state
    var fileName by remember { mutableStateOf<String?>(null) }
    var xmlContent by remember { mutableStateOf<String?>(null) }
    var comparison by remember { mutableStateOf<FfiRouteComparison?>(null) }
    var jrcPreview by remember { mutableStateOf("") }
    var furunoPreview by remember { mutableStateOf("") }
    var rtzPreview by remember { mutableStateOf("") }
    var xlsxBytes by remember { mutableStateOf<ByteArray?>(null) }
    var errorText by remember { mutableStateOf<String?>(null) }
    var selectedWpId by remember { mutableStateOf<UInt?>(null) }

    // Subdivision controls (full Windows parity)
    var showSettings by remember { mutableStateOf(false) }
    var showExportProfile by remember { mutableStateOf(false) }
    var criterionMode by remember { mutableStateOf(CriterionMode.LONGITUDE) }
    var stepText by remember { mutableStateOf("5") }
    var minLegText by remember { mutableStateOf("100") }
    var speedText by remember { mutableStateOf("14.0") }
    var gapText by remember { mutableStateOf("5.0") }
    var onlyGc by remember { mutableStateOf(true) }
    var insertVertex by remember { mutableStateOf(true) }
    var subdivideLongRl by remember { mutableStateOf(true) }
    var rlMaxText by remember { mutableStateOf("400") }
    var rlTargetText by remember { mutableStateOf("300") }

    // JRC Export Profile
    var jrcXtdText by remember { mutableStateOf("0.10") }
    var jrcArrRadText by remember { mutableStateOf("0.50") }
    var jrcSpeedText by remember { mutableStateOf("10.5") }
    var jrcTurnRadText by remember { mutableStateOf("2.50") }
    var jrcRotText by remember { mutableStateOf("5.50") }
    var jrcTzText by remember { mutableStateOf("00:00") }

    // Furuno Export Profile
    var furSpeedText by remember { mutableStateOf("10.0") }
    var furMaxSpeedText by remember { mutableStateOf("20.0") }
    var furTurnRadText by remember { mutableStateOf("0.2") }
    var furChnLimitText by remember { mutableStateOf("500") }

    // Tabs & Table filters
    var activeTab by remember { mutableIntStateOf(0) }
    var searchQuery by remember { mutableStateOf("") }
    var wpFilter by remember { mutableStateOf(WpFilterMode.ALL) }

    fun buildJrcOptions(): FfiJrcExportOptions {
        val xtd = (jrcXtdText.toDoubleOrNull() ?: 0.10).coerceAtLeast(0.01)
        return FfiJrcExportOptions(
            defaultPortXtdNm = xtd,
            defaultStbdXtdNm = xtd,
            defaultArrivalRadiusNm = (jrcArrRadText.toDoubleOrNull() ?: 0.50).coerceAtLeast(0.01),
            defaultSpeedKnots = (jrcSpeedText.toDoubleOrNull() ?: 10.5).coerceAtLeast(0.5),
            defaultRotDegPerMin = (jrcRotText.toDoubleOrNull() ?: 5.50).coerceAtLeast(0.1),
            defaultTurnRadiusNm = (jrcTurnRadText.toDoubleOrNull() ?: 2.50).coerceAtLeast(0.05),
            timeZone = jrcTzText.ifBlank { "00:00" },
            timeZoneHemi = "E",
            maxWpNameLen = 32u,
        )
    }

    fun buildFurunoOptions(): FfiFurunoExportOptions {
        val cal = Calendar.getInstance()
        return FfiFurunoExportOptions(
            maxPower = 100u,
            speedMaxKnots = (furMaxSpeedText.toDoubleOrNull() ?: 20.0).coerceAtLeast(1.0),
            speedMinKnots = 0.0,
            defaultSpeedKnots = (furSpeedText.toDoubleOrNull() ?: 10.0).coerceAtLeast(0.5),
            defaultTurnRadiusNm = (furTurnRadText.toDoubleOrNull() ?: 0.2).coerceAtLeast(0.1),
            defaultChannelLimitM = (furChnLimitText.toIntOrNull() ?: 500).coerceIn(10, 99999).toUInt(),
            fixedWpNameLen = 8u,
            etdYear = cal.get(Calendar.YEAR).toUInt(),
            etdMonth = (cal.get(Calendar.MONTH) + 1).toUInt(),
            etdDay = cal.get(Calendar.DAY_OF_MONTH).toUInt(),
            etdHour = cal.get(Calendar.HOUR_OF_DAY).toUInt(),
            etdMinute = cal.get(Calendar.MINUTE).toUInt(),
        )
    }

    fun recompute() {
        val xml = xmlContent ?: return
        scope.launch {
            try {
                val step = (stepText.toDoubleOrNull() ?: 5.0).coerceAtLeast(0.1)
                val criterion = when (criterionMode) {
                    CriterionMode.LONGITUDE -> FfiSubdivisionCriterion.LongitudeDeg(step)
                    CriterionMode.LATITUDE -> FfiSubdivisionCriterion.LatitudeDeg(step)
                    CriterionMode.DISTANCE -> FfiSubdivisionCriterion.DistanceNm(step)
                }
                val config = FfiSubdivisionConfig(
                    criterion = criterion,
                    minLegDistanceNm = (minLegText.toDoubleOrNull() ?: 100.0).coerceAtLeast(0.0),
                    onlyOrthodrome = onlyGc,
                    subdivideLongRl = subdivideLongRl,
                    rlMaxLegDistanceNm = (rlMaxText.toDoubleOrNull() ?: 400.0).coerceAtLeast(50.0),
                    rlTargetLegDistanceNm = (rlTargetText.toDoubleOrNull() ?: 300.0).coerceAtLeast(50.0),
                    insertVertex = insertVertex,
                    minPointGapNm = (gapText.toDoubleOrNull() ?: 5.0).coerceAtLeast(0.1),
                    serviceSpeedKnots = speedText.toDoubleOrNull()?.takeIf { it > 0.0 },
                )
                val jrcOpts = buildJrcOptions()
                val furOpts = buildFurunoOptions()

                val result = withContext(Dispatchers.Default) {
                    val c = processRtzRoute(xml, config)
                    val j = exportRouteJrcCsv(c.subdividedRoute, jrcOpts)
                    val f = exportRouteFurunoTxt(c.subdividedRoute, furOpts)
                    val r = exportRouteRtzXml(c.subdividedRoute)
                    val x = exportRouteXlsx(c.subdividedRoute)
                    ComputedExports(c, j, f, r, x)
                }
                comparison = result.comparison
                jrcPreview = result.jrc
                furunoPreview = result.furuno
                rtzPreview = result.rtz
                xlsxBytes = result.xlsx
                errorText = null
            } catch (e: Exception) {
                errorText = e.message ?: "Failed to process route"
            }
        }
    }

    // Auto-recalculate when any setting changes
    LaunchedEffect(
        xmlContent, criterionMode, stepText, minLegText, speedText, gapText,
        onlyGc, insertVertex, subdivideLongRl, rlMaxText, rlTargetText,
        jrcXtdText, jrcArrRadText, jrcSpeedText, jrcTurnRadText, jrcRotText, jrcTzText,
        furSpeedText, furMaxSpeedText, furTurnRadText, furChnLimitText
    ) {
        if (xmlContent != null) recompute()
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Column {
                        Text("PassagePlan", maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(
                            fileName ?: "WGS84 • IEC 61174 RTZ",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                    }
                },
                actions = {
                    TextButton(onClick = {
                        fileName = "DemoPassage.rtz"
                        xmlContent = DEMO_RTZ_XML
                        selectedWpId = null
                    }) { Text("Mẫu") }
                    TextButton(onClick = {
                        onPickRtzFile { name, xml ->
                            fileName = name
                            xmlContent = xml
                            selectedWpId = null
                        }
                    }) { Text("Mở .rtz") }
                    TextButton(onClick = onToggleNightVision) {
                        Text(if (nightVision) "Day" else "Night")
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerLow
                )
            )
        }
    ) { innerPadding ->
        val cmp = comparison
        val filteredWaypoints = remember(cmp, searchQuery, wpFilter) {
            if (cmp == null) emptyList()
            else {
                val wps = cmp.subdividedRoute.waypoints
                val legs = cmp.subdividedLegs
                val q = searchQuery.trim().lowercase()
                wps.mapIndexedNotNull { idx, wp ->
                    val leg = if (idx > 0) legs.getOrNull(idx - 1) else null
                    val passFilter = when (wpFilter) {
                        WpFilterMode.ALL -> true
                        WpFilterMode.GENERATED -> wp.isGenerated || wp.isVertex
                        WpFilterMode.NAMED -> wp.name.isNotBlank()
                    }
                    val passQuery = q.isEmpty() ||
                        "$idx ${wp.id} ${wp.name}".lowercase().contains(q)
                    if (passFilter && passQuery) Triple(idx, wp, leg) else null
                }
            }
        }

        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding)
                .padding(horizontal = 12.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
            contentPadding = PaddingValues(vertical = 10.dp)
        ) {
            // 1. Collapsible Subdivision Settings
            item {
                ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { showSettings = !showSettings },
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Text(
                                "Cấu hình chia chặng (${criterionMode.label}: $stepText | RL>${rlMaxText}→${rlTargetText} NM)",
                                style = MaterialTheme.typography.titleSmall
                            )
                            Text(if (showSettings) "▲" else "▼")
                        }

                        if (showSettings) {
                            SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                                CriterionMode.entries.forEachIndexed { idx, mode ->
                                    SegmentedButton(
                                        selected = criterionMode == mode,
                                        onClick = {
                                            criterionMode = mode
                                            val cur = stepText.toDoubleOrNull() ?: 5.0
                                            if (mode == CriterionMode.DISTANCE && cur <= 30.0) stepText = "300"
                                            if (mode != CriterionMode.DISTANCE && cur > 30.0) stepText = "5"
                                        },
                                        shape = SegmentedButtonDefaults.itemShape(idx, CriterionMode.entries.size)
                                    ) {
                                        Text(mode.label, fontSize = 11.sp, maxLines = 1)
                                    }
                                }
                            }

                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                NumberField("Bước chia", stepText, { stepText = it }, Modifier.weight(1f))
                                NumberField("Ngưỡng GC (NM)", minLegText, { minLegText = it }, Modifier.weight(1f))
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                NumberField("Tốc độ (kn)", speedText, { speedText = it }, Modifier.weight(1f))
                                NumberField("Khe Vertex (NM)", gapText, { gapText = it }, Modifier.weight(1f))
                            }

                            SwitchRow("Chia GC theo bước trên (GC → RL)", onlyGc) { onlyGc = it }
                            SwitchRow("Ưu tiên chèn đúng điểm Vertex", insertVertex) { insertVertex = it }
                            SwitchRow("Tự chia chặng RL dài theo Long/Lat", subdivideLongRl) { subdivideLongRl = it }

                            if (subdivideLongRl) {
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    NumberField("Ngưỡng RL (NM)", rlMaxText, { rlMaxText = it }, Modifier.weight(1f))
                                    NumberField("Mục tiêu (NM)", rlTargetText, { rlTargetText = it }, Modifier.weight(1f))
                                }
                            }
                        }
                    }
                }
            }

            // 2. Collapsible ECDIS Export Profile (JRC + Furuno)
            item {
                ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { showExportProfile = !showExportProfile },
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Text("Cấu hình xuất ECDIS (JRC / Furuno)", style = MaterialTheme.typography.titleSmall)
                            Text(if (showExportProfile) "▲" else "▼")
                        }
                        if (showExportProfile) {
                            Text("JRC CSV Profile", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                NumberField("XTD (NM)", jrcXtdText, { jrcXtdText = it }, Modifier.weight(1f))
                                NumberField("Arr.Rad", jrcArrRadText, { jrcArrRadText = it }, Modifier.weight(1f))
                                NumberField("Speed", jrcSpeedText, { jrcSpeedText = it }, Modifier.weight(1f))
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                NumberField("Turn Rad", jrcTurnRadText, { jrcTurnRadText = it }, Modifier.weight(1f))
                                NumberField("ROT", jrcRotText, { jrcRotText = it }, Modifier.weight(1f))
                                OutlinedTextField(
                                    value = jrcTzText,
                                    onValueChange = { jrcTzText = it.take(5) },
                                    label = { Text("TZ", fontSize = 11.sp) },
                                    singleLine = true,
                                    modifier = Modifier.weight(1f)
                                )
                            }
                            HorizontalDivider()
                            Text("Furuno TXT Profile", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.primary)
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                NumberField("Plan Spd", furSpeedText, { furSpeedText = it }, Modifier.weight(1f))
                                NumberField("Max Spd", furMaxSpeedText, { furMaxSpeedText = it }, Modifier.weight(1f))
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                NumberField("Turn Rad", furTurnRadText, { furTurnRadText = it }, Modifier.weight(1f))
                                NumberField("CHN (m)", furChnLimitText, { furChnLimitText = it }, Modifier.weight(1f))
                            }
                        }
                    }
                }
            }

            errorText?.let { err ->
                item {
                    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) {
                        Text(err, modifier = Modifier.padding(14.dp), color = MaterialTheme.colorScheme.onErrorContainer)
                    }
                }
            }

            if (cmp == null) {
                item {
                    ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(24.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(10.dp)
                        ) {
                            Text("Chưa nạp tuyến .rtz", style = MaterialTheme.typography.titleMedium)
                            Text(
                                "Mở file IEC 61174 (.rtz) để tính toán WGS84, tự động chia chặng GC/RL, xác định Vertex và xuất JRC CSV / Furuno TXT.",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Button(onClick = {
                                    onPickRtzFile { name, xml ->
                                        fileName = name
                                        xmlContent = xml
                                        selectedWpId = null
                                    }
                                }) { Text("Mở file .rtz") }
                                OutlinedButton(onClick = {
                                    fileName = "DemoPassage.rtz"
                                    xmlContent = DEMO_RTZ_XML
                                    selectedWpId = null
                                }) { Text("Nạp tuyến mẫu") }
                            }
                        }
                    }
                }
            } else {
                // 3. KPI Comparison Strip (matching Windows)
                item {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .horizontalScroll(rememberScrollState()),
                        horizontalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        KpiMiniCard(
                            "Waypoints",
                            "${cmp.originalRoute.waypoints.size} → ${cmp.subdividedRoute.waypoints.size}",
                            "+${cmp.addedWaypointsCount} mới"
                        )
                        KpiMiniCard(
                            "Cự ly gốc",
                            "${"%.2f".format(cmp.originalTotalNm)} NM",
                            cmp.originalRoute.name
                        )
                        KpiMiniCard(
                            "Sau chia RL",
                            "${"%.2f".format(cmp.subdividedTotalNm)} NM",
                            "Toàn bộ RL"
                        )
                        KpiMiniCard(
                            "Độ lệch",
                            "+${"%.3f".format(cmp.extraDistanceNm)} NM",
                            cmp.extraTimeHours?.let { "+${"%.4f".format(cmp.extraDistancePercent)}% • +${"%.2f".format(it)}h" }
                                ?: "+${"%.4f".format(cmp.extraDistancePercent)}%"
                        )
                        KpiMiniCard(
                            "VTX / Cảnh báo",
                            "${cmp.verticesOnRoute.size} / ${cmp.warnings.size}",
                            if (cmp.warnings.isEmpty()) "An toàn" else "Kiểm tra tab CB"
                        )
                    }
                }

                // 4. Direct Export Actions (JRC CSV, Furuno TXT, RTZ XML, Excel XLSX)
                item {
                    val baseName = (fileName ?: cmp.originalRoute.name).replace(Regex("\\.[^.]+$"), "")
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            Button(
                                onClick = {
                                    onSaveExport(
                                        "${baseName}_JRC.csv",
                                        "text/csv",
                                        jrcPreview.toByteArray(Charsets.UTF_8)
                                    )
                                },
                                modifier = Modifier.weight(1f)
                            ) { Text("Xuất JRC (.csv)", maxLines = 1) }
                            OutlinedButton(
                                onClick = {
                                    onSaveExport(
                                        "${baseName}_Furuno.txt",
                                        "text/plain",
                                        furunoPreview.toByteArray(Charsets.UTF_8)
                                    )
                                },
                                modifier = Modifier.weight(1f)
                            ) { Text("Xuất Furuno (.txt)", maxLines = 1) }
                        }
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            FilledTonalButton(
                                onClick = {
                                    onSaveExport(
                                        "${baseName}_Subdivided.rtz",
                                        "application/xml",
                                        rtzPreview.toByteArray(Charsets.UTF_8)
                                    )
                                },
                                modifier = Modifier.weight(1f)
                            ) { Text("Xuất RTZ (.rtz)", maxLines = 1) }
                            FilledTonalButton(
                                onClick = {
                                    xlsxBytes?.let { bytes ->
                                        onSaveExport(
                                            "${baseName}_PassagePlan.xlsx",
                                            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                                            bytes
                                        )
                                    }
                                },
                                enabled = xlsxBytes != null,
                                modifier = Modifier.weight(1f)
                            ) { Text("Xuất Excel (.xlsx)", maxLines = 1) }
                        }
                    }
                }

                // 5. Interactive Offline Mini-Map
                item {
                    RouteMiniMapCard(
                        comparison = cmp,
                        selectedWpId = selectedWpId,
                        nightVision = nightVision
                    )
                }

                // 6. 5-Tab Bar (Waypoints, Warnings, JRC Preview, Furuno Preview, RTZ Preview)
                item {
                    PrimaryTabRow(selectedTabIndex = activeTab) {
                        Tab(selected = activeTab == 0, onClick = { activeTab = 0 }, text = { Text("WP", fontSize = 11.sp, maxLines = 1) })
                        Tab(selected = activeTab == 1, onClick = { activeTab = 1 }, text = { Text("CB (${cmp.warnings.size})", fontSize = 11.sp, maxLines = 1) })
                        Tab(selected = activeTab == 2, onClick = { activeTab = 2 }, text = { Text("JRC", fontSize = 11.sp, maxLines = 1) })
                        Tab(selected = activeTab == 3, onClick = { activeTab = 3 }, text = { Text("Furuno", fontSize = 11.sp, maxLines = 1) })
                        Tab(selected = activeTab == 4, onClick = { activeTab = 4 }, text = { Text("RTZ", fontSize = 11.sp, maxLines = 1) })
                    }
                }

                when (activeTab) {
                    0 -> {
                        // Search + Filter chips
                        item {
                            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                OutlinedTextField(
                                    value = searchQuery,
                                    onValueChange = { searchQuery = it },
                                    placeholder = { Text("Tìm WP / tên (vd: Long 35, Vertex)...") },
                                    singleLine = true,
                                    modifier = Modifier.fillMaxWidth()
                                )
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    WpFilterMode.entries.forEach { mode ->
                                        FilterChip(
                                            selected = wpFilter == mode,
                                            onClick = { wpFilter = mode },
                                            label = { Text(mode.label, fontSize = 11.sp) }
                                        )
                                    }
                                }
                            }
                        }

                        itemsIndexed(filteredWaypoints, key = { _, item -> item.second.id.toInt() }) { _, (idx, wp, leg) ->
                            val isSelected = selectedWpId == wp.id
                            Card(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable { selectedWpId = wp.id },
                                colors = CardDefaults.cardColors(
                                    containerColor = if (isSelected) {
                                        MaterialTheme.colorScheme.secondaryContainer
                                    } else {
                                        MaterialTheme.colorScheme.surfaceContainerLow
                                    }
                                )
                            ) {
                                Column(
                                    modifier = Modifier.padding(10.dp),
                                    verticalArrangement = Arrangement.spacedBy(3.dp)
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween
                                    ) {
                                        Text(
                                            "${"%03d".format(idx)}  ${wp.name.ifBlank { "—" }}",
                                            fontWeight = FontWeight.SemiBold,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            modifier = Modifier.weight(1f)
                                        )
                                        val badge = when {
                                            wp.isVertex -> "VERTEX"
                                            wp.isGenerated -> "AUTO-RL"
                                            idx == 0 -> "DEP"
                                            wp.geometryType == FfiGeometryType.ORTHODROME -> "GC"
                                            else -> "RL"
                                        }
                                        Text(
                                            badge,
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.primary,
                                            fontFamily = FontFamily.Monospace
                                        )
                                    }
                                    Text(
                                        "${wp.latDmm}   ${wp.lonDmm}",
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 12.sp
                                    )
                                    if (leg != null) {
                                        Text(
                                            "Co: ${"%05.1f".format(leg.initialCourseDeg)}°T  |  Dist: ${"%.2f".format(leg.distanceNm)} NM" +
                                                if (leg.crossesAntimeridian) "  |  180°" else "",
                                            style = MaterialTheme.typography.bodySmall,
                                            fontFamily = FontFamily.Monospace,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant
                                        )
                                    }
                                }
                            }
                        }
                    }

                    1 -> {
                        if (cmp.warnings.isEmpty()) {
                            item {
                                Text(
                                    "Tuyến hợp lệ — không có cảnh báo an toàn.",
                                    modifier = Modifier.padding(16.dp),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                            }
                        } else {
                            itemsIndexed(cmp.warnings) { _, warn ->
                                Card(
                                    colors = CardDefaults.cardColors(
                                        containerColor = MaterialTheme.colorScheme.errorContainer
                                    ),
                                    modifier = Modifier.fillMaxWidth()
                                ) {
                                    Column(Modifier.padding(12.dp)) {
                                        Text(
                                            "[${warn.code}] • WP #${warn.waypointId}",
                                            style = MaterialTheme.typography.labelMedium,
                                            fontFamily = FontFamily.Monospace,
                                            color = MaterialTheme.colorScheme.onErrorContainer
                                        )
                                        Text(
                                            warn.message,
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onErrorContainer
                                        )
                                    }
                                }
                            }
                        }
                    }

                    2 -> {
                        item {
                            ExportPreviewCard(
                                title = "JRC ECDIS Route Sheet CSV (17 cột, CRLF)",
                                content = jrcPreview,
                                onCopy = {
                                    clipboard.setText(AnnotatedString(jrcPreview))
                                    onToast("Đã copy JRC CSV")
                                }
                            )
                        }
                    }

                    3 -> {
                        item {
                            ExportPreviewCard(
                                title = "Furuno ECDIS Route Table TXT (Tab-delimited, NAME 8 ký tự)",
                                content = furunoPreview,
                                onCopy = {
                                    clipboard.setText(AnnotatedString(furunoPreview))
                                    onToast("Đã copy Furuno TXT")
                                }
                            )
                        }
                    }

                    4 -> {
                        item {
                            ExportPreviewCard(
                                title = "IEC 61174 Annex S (.rtz XML)",
                                content = rtzPreview,
                                onCopy = {
                                    clipboard.setText(AnnotatedString(rtzPreview))
                                    onToast("Đã copy RTZ XML")
                                }
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun NumberField(
    label: String,
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        label = { Text(label, fontSize = 11.sp, maxLines = 1) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
        modifier = modifier
    )
}

@Composable
private fun SwitchRow(label: String, checked: Boolean, onCheckedChange: (Boolean) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically
    ) {
        Text(label, style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f))
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}

@Composable
private fun KpiMiniCard(title: String, value: String, subtitle: String) {
    ElevatedCard(modifier = Modifier.width(148.dp)) {
        Column(Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(value, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, fontSize = 14.sp, maxLines = 1)
            Text(subtitle, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun ExportPreviewCard(title: String, content: String, onCopy: () -> Unit) {
    ElevatedCard(modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text(title, style = MaterialTheme.typography.labelMedium, modifier = Modifier.weight(1f))
                FilledTonalButton(onClick = onCopy) { Text("Copy") }
            }
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
            ) {
                Text(
                    content.lines().take(60).joinToString("\n") +
                        if (content.lines().size > 60) "\n... (${content.lines().size} dòng tổng cộng)" else "",
                    fontFamily = FontFamily.Monospace,
                    fontSize = 11.sp,
                    lineHeight = 15.sp
                )
            }
        }
    }
}
