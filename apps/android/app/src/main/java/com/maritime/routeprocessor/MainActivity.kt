package com.maritime.routeprocessor

import android.os.Build
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import com.maritime.routeprocessor.ui.RouteProcessorScreen

class MainActivity : ComponentActivity() {

    private var onRtzLoaded: ((String) -> Unit)? = null
    private var pendingExportContent: String? = null
    private var nightVisionMode by mutableStateOf(false)

    private val openRtzLauncher =
        registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri == null) return@registerForActivityResult
            try {
                val xml = contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() }
                if (xml != null) {
                    onRtzLoaded?.invoke(xml)
                }
            } catch (e: Exception) {
                Toast.makeText(this, "Cannot read file: ${e.message}", Toast.LENGTH_LONG).show()
            }
        }

    private val createExportLauncher =
        registerForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
            val content = pendingExportContent ?: return@registerForActivityResult
            if (uri == null) return@registerForActivityResult
            try {
                contentResolver.openOutputStream(uri)?.use { stream ->
                    stream.write(content.toByteArray(Charsets.UTF_8))
                }
                Toast.makeText(this, "Export saved successfully", Toast.LENGTH_SHORT).show()
            } catch (e: Exception) {
                Toast.makeText(this, "Export failed: ${e.message}", Toast.LENGTH_LONG).show()
            } finally {
                pendingExportContent = null
            }
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val bridgeNightScheme = darkColorScheme(
            primary = Color(0xFFEF4444),
            onPrimary = Color.Black,
            secondary = Color(0xFFFF8533),
            secondaryContainer = Color(0xFF2B0707),
            onSecondaryContainer = Color(0xFFFF6B6B),
            background = Color.Black,
            surface = Color(0xFF0C0202),
            surfaceContainerLow = Color(0xFF140404),
            onBackground = Color(0xFFFF5C5C),
            onSurface = Color(0xFFFF5C5C),
        )

        setContent {
            val darkTheme = isSystemInDarkTheme()
            val colorScheme = when {
                nightVisionMode -> bridgeNightScheme
                Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> {
                    if (darkTheme) dynamicDarkColorScheme(this) else dynamicLightColorScheme(this)
                }
                darkTheme -> darkColorScheme()
                else -> lightColorScheme()
            }

            MaterialTheme(colorScheme = colorScheme) {
                RouteProcessorScreen(
                    nightVision = nightVisionMode,
                    onToggleNightVision = { nightVisionMode = !nightVisionMode },
                    onPickRtzFile = { callback ->
                        onRtzLoaded = callback
                        openRtzLauncher.launch(arrayOf("*/*"))
                    },
                    onShareExport = { fileName, content ->
                        pendingExportContent = content
                        createExportLauncher.launch(fileName)
                    }
                )
            }
        }
    }
}
