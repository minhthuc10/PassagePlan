package com.maritime.routeprocessor

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContract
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

private class CreateExportDocumentContract : ActivityResultContract<Pair<String, String>, Uri?>() {
    override fun createIntent(context: Context, input: Pair<String, String>): Intent {
        val (fileName, mimeType) = input
        return Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = mimeType
            putExtra(Intent.EXTRA_TITLE, fileName)
        }
    }

    override fun parseResult(resultCode: Int, intent: Intent?): Uri? {
        return if (resultCode == Activity.RESULT_OK) intent?.data else null
    }
}

class MainActivity : ComponentActivity() {

    private var onRtzLoaded: ((fileName: String, xml: String) -> Unit)? = null
    private var pendingExportBytes: ByteArray? = null
    private var nightVisionMode by mutableStateOf(false)

    private val openRtzLauncher =
        registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri == null) return@registerForActivityResult
            try {
                var displayName = "route.rtz"
                contentResolver.query(uri, null, null, null, null)?.use { cursor ->
                    val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (idx >= 0 && cursor.moveToFirst()) {
                        displayName = cursor.getString(idx) ?: displayName
                    }
                }
                val xml = contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() }
                if (xml != null) {
                    onRtzLoaded?.invoke(displayName, xml)
                }
            } catch (e: Exception) {
                Toast.makeText(this, "Cannot read file: ${e.message}", Toast.LENGTH_LONG).show()
            }
        }

    private val createExportLauncher =
        registerForActivityResult(CreateExportDocumentContract()) { uri ->
            val bytes = pendingExportBytes ?: return@registerForActivityResult
            if (uri == null) return@registerForActivityResult
            try {
                contentResolver.openOutputStream(uri)?.use { stream ->
                    stream.write(bytes)
                }
                Toast.makeText(this, "Export saved successfully", Toast.LENGTH_SHORT).show()
            } catch (e: Exception) {
                Toast.makeText(this, "Export failed: ${e.message}", Toast.LENGTH_LONG).show()
            } finally {
                pendingExportBytes = null
            }
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val bridgeNightScheme = darkColorScheme(
            primary = Color(0xFFEF4444),
            onPrimary = Color.Black,
            secondary = Color(0xFFFF8533),
            secondaryContainer = Color(0xFF280606),
            onSecondaryContainer = Color(0xFFFF6B6B),
            background = Color.Black,
            surface = Color(0xFF0C0202),
            surfaceContainerLow = Color(0xFF140404),
            surfaceVariant = Color(0xFF1E0505),
            onBackground = Color(0xFFFF5C5C),
            onSurface = Color(0xFFFF5C5C),
            onSurfaceVariant = Color(0xFFCC4444),
            outline = Color(0xFF6E1717),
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
                    onSaveExport = { fileName, mimeType, bytes ->
                        pendingExportBytes = bytes
                        createExportLauncher.launch(fileName to mimeType)
                    },
                    onToast = { msg ->
                        Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
                    }
                )
            }
        }
    }
}
