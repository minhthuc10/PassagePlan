package com.maritime.routeprocessor.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.route_ffi.*

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RouteProcessorScreen(
    nightVision: Boolean,
    onToggleNightVision: () -> Unit,
    onPickRtzFile: (onLoaded: (String) -> Unit) -> Unit,
    onShareExport: (fileName: String, content: String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var comparison by remember { mutableStateOf<FfiRouteComparison?>(null) }
    var stepDeg by remember { mutableFloatStateOf(5f) }
    var serviceSpeed by remember { mutableFloatStateOf(14f) }
    var subdivideLongRl by remember { mutableStateOf(true) }
    var errorText by remember { mutableStateOf<String?>(null) }

    Scaffold(
        topBar = {
            LargeTopAppBar(
                title = { Text("PassagePlan — WGS84") },
                actions = {
                    TextButton(onClick = onToggleNightVision) {
                        Text(if (nightVision) "Day" else "Night")
                    }
                },
                colors = TopAppBarDefaults.largeTopAppBarColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerLow
                )
            )
        },
        floatingActionButton = {
            ExtendedFloatingActionButton(
                onClick = {
                    onPickRtzFile { xmlContent ->
                        scope.launch {
                            try {
                                val config = FfiSubdivisionConfig(
                                    criterion = FfiSubdivisionCriterion.LongitudeDeg(stepDeg.toDouble()),
                                    minLegDistanceNm = 100.0,
                                    onlyOrthodrome = true,
                                    subdivideLongRl = subdivideLongRl,
                                    rlMaxLegDistanceNm = 400.0,
                                    rlTargetLegDistanceNm = 300.0,
                                    insertVertex = true,
                                    minPointGapNm = 5.0,
                                    serviceSpeedKnots = serviceSpeed.toDouble()
                                )
                                comparison = withContext(Dispatchers.Default) {
                                    processRtzRoute(xmlContent, config)
                                }
                                errorText = null
                            } catch (e: Exception) {
                                errorText = e.message ?: "Failed to process RTZ"
                            }
                        }
                    }
                }
            ) {
                Text("Import .rtz")
            }
        }
    ) { innerPadding ->
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding)
                .padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            item {
                ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            "GC Subdivision: ${stepDeg.toInt()}° Longitude",
                            style = MaterialTheme.typography.titleMedium
                        )
                        Slider(
                            value = stepDeg,
                            onValueChange = { stepDeg = it },
                            valueRange = 1f..15f,
                            steps = 13
                        )
                        Text(
                            "Service Speed: ${"%.1f".format(serviceSpeed)} kn",
                            style = MaterialTheme.typography.bodyMedium
                        )
                        Slider(
                            value = serviceSpeed,
                            onValueChange = { serviceSpeed = it },
                            valueRange = 8f..24f
                        )
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween
                        ) {
                            Text(
                                "Auto-split RL > 400 NM (~300 NM)",
                                style = MaterialTheme.typography.bodyMedium
                            )
                            Switch(
                                checked = subdivideLongRl,
                                onCheckedChange = { subdivideLongRl = it }
                            )
                        }
                    }
                }
            }

            errorText?.let { err ->
                item {
                    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) {
                        Text(
                            err,
                            modifier = Modifier.padding(16.dp),
                            color = MaterialTheme.colorScheme.onErrorContainer
                        )
                    }
                }
            }

            comparison?.let { cmp ->
                item {
                    ComparisonSummaryCard(
                        cmp = cmp,
                        speedKnots = serviceSpeed.toDouble(),
                        onShareExport = onShareExport
                    )
                }

                items(cmp.subdividedLegs) { leg ->
                    ListItem(
                        headlineContent = { Text("WP${leg.fromWpId} → WP${leg.toWpId} (${leg.toName})") },
                        supportingContent = {
                            Text(
                                "Co: ${"%05.1f".format(leg.initialCourseDeg)}° | Dist: ${"%.2f".format(leg.distanceNm)} NM | ${leg.geometryType}"
                            )
                        }
                    )
                    HorizontalDivider()
                }
            }
        }
    }
}

@Composable
private fun ComparisonSummaryCard(
    cmp: FfiRouteComparison,
    speedKnots: Double,
    onShareExport: (String, String) -> Unit
) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer)
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(cmp.originalRoute.name, style = MaterialTheme.typography.titleLarge)
            Text("WPs: ${cmp.originalRoute.waypoints.size} → ${cmp.subdividedRoute.waypoints.size} (+${cmp.addedWaypointsCount})")
            Text("Original: ${"%.2f".format(cmp.originalTotalNm)} NM → RL: ${"%.2f".format(cmp.subdividedTotalNm)} NM")
            Text(
                "Extra: +${"%.3f".format(cmp.extraDistanceNm)} NM (+${"%.4f".format(cmp.extraDistancePercent)}%)",
                style = MaterialTheme.typography.labelLarge
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = {
                    val csv = exportRouteJrcCsv(
                        cmp.subdividedRoute,
                        FfiJrcExportOptions(0.10, 0.10, 0.50, speedKnots, 5.50, 2.50, "00:00", "E", 32u)
                    )
                    onShareExport("${cmp.originalRoute.name}_JRC.csv", csv)
                }) {
                    Text("Export JRC CSV")
                }
                OutlinedButton(onClick = {
                    val txt = exportRouteFurunoTxt(
                        cmp.subdividedRoute,
                        FfiFurunoExportOptions(100u, 20.0, 0.0, speedKnots, 0.2, 500u, 8u, 2026u, 12u, 22u, 18u, 27u)
                    )
                    onShareExport("${cmp.originalRoute.name}_Furuno.txt", txt)
                }) {
                    Text("Export Furuno TXT")
                }
            }
        }
    }
}
