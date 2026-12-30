package com.funkin.vslice

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.opengl.GLSurfaceView
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.MotionEvent
import android.view.PixelCopy
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.Toast
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import java.io.File
import java.io.PrintWriter
import java.io.StringWriter
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10

class MainActivity : AppCompatActivity() {

    private lateinit var glSurfaceView: GLSurfaceView
    private lateinit var snapshotView: ImageView
    private lateinit var crashLogFile: File
    private val mainHandler = Handler(Looper.getMainLooper())
    private var lastFrameBitmap: Bitmap? = null
    private var showingCrashDialog = false

    @SuppressLint("ClickableViewAccessibility")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val externalBase = getExternalFilesDir(null) ?: filesDir
        crashLogFile = File(externalBase, "crash_log.txt")
        installCrashHandler()

        // Pasang panic hook & crash_log.txt Rust paling awal sebelum inisialisasi engine
        try {
            NativeBridge.nativeInitLogger(crashLogFile.absolutePath)
        } catch (t: Throwable) {
            appendKotlinCrashLog("Gagal inisialisasi logger native", t)
        }

        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        applyFullscreen()

        try {
            val rustGreeting = NativeBridge.nativeInit()
            Log.i(TAG, "JNI bridge OK: $rustGreeting")

            val assetsDirFile = File(externalBase, "assets")
            NativeBridge.nativeSetAssetsDir(assetsDirFile.absolutePath)

            // Prioritas BYOA: langsung mount base.apk + split APK milik me.funkin.fnf
            val apkResult = AssetBridge.mountFromInstalledPackage(this)
            if (apkResult.mounted) {
                Log.i(TAG, "BYOA APK mounted (${apkResult.apkCount} file): ${apkResult.sourceLabel} -> ${apkResult.summary}")
                appendInfoLog("BYOA APK mounted (${apkResult.apkCount}): ${apkResult.sourceLabel} -> ${apkResult.summary}")
            } else {
                appendKotlinCrashLog("BYOA APK fallback: ${apkResult.errorMessage ?: "tidak ditemukan"}", RuntimeException("me.funkin.fnf not mounted"))
                val diskScan = NativeBridge.nativeScanAssets()
                Log.i(TAG, "BYOA disk fallback scan: $diskScan")
                if (!assetsDirFile.isDirectory) {
                    mainHandler.post { showApkPickerDialog(apkResult.errorMessage) }
                }
            }

            val modsDir = File(externalBase, "mods").absolutePath
            NativeBridge.nativeSetModsDir(modsDir)
            val modsResult = NativeBridge.nativeScanMods()
            Log.i(TAG, "Polymod scan result: $modsResult")
        } catch (t: Throwable) {
            val summary = appendKotlinCrashLog("Error inisialisasi engine", t)
            showFatalErrorDialog(summary)
        }

        val root = FrameLayout(this).apply {
            setBackgroundColor(Color.BLACK)
        }

        glSurfaceView = GLSurfaceView(this).apply {
            setEGLContextClientVersion(3)
            preserveEGLContextOnPause = true
            setEGLConfigChooser(8, 8, 8, 8, 16, 0)
            setRenderer(EngineRenderer {
                checkNativeFatalError()
            })
            renderMode = GLSurfaceView.RENDERMODE_CONTINUOUSLY

            setOnTouchListener { view, event ->
                forwardTouchEvent(view, event)
                true
            }
        }

        snapshotView = ImageView(this).apply {
            scaleType = ImageView.ScaleType.FIT_XY
            setBackgroundColor(Color.BLACK)
            visibility = View.GONE
        }

        root.addView(
            glSurfaceView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )
        root.addView(
            snapshotView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )

        setContentView(root)
        checkNativeFatalError()
    }

    private fun installCrashHandler() {
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, throwable ->
            val summary = appendKotlinCrashLog("Uncaught exception on ${thread.name}", throwable)
            if (Looper.myLooper() == Looper.getMainLooper()) {
                showFatalErrorDialog(summary)
            } else {
                mainHandler.post { showFatalErrorDialog(summary) }
                try {
                    Thread.sleep(200)
                } catch (_: InterruptedException) {
                }
            }
            // Jangan langsung kill bila bukan error fatal di UI agar dialog Copy Log sempat tampil
            if (thread.name != "main" && previous != null) {
                Log.e(TAG, "Background crash captured to ${crashLogFile.absolutePath}")
            }
        }
    }

    private fun appendInfoLog(msg: String) {
        try {
            crashLogFile.parentFile?.mkdirs()
            crashLogFile.appendText("[${System.currentTimeMillis() / 1000}] [INFO] $msg\n")
        } catch (_: Exception) {
        }
    }

    private fun appendKotlinCrashLog(contextMsg: String, t: Throwable): String {
        val sw = StringWriter()
        t.printStackTrace(PrintWriter(sw))
        val entry = "[${System.currentTimeMillis() / 1000}] [KOTLIN ERROR] $contextMsg\n$sw\n"
        try {
            crashLogFile.parentFile?.mkdirs()
            crashLogFile.appendText(entry)
        } catch (_: Exception) {
        }
        Log.e(TAG, entry)
        return "$contextMsg: ${t.javaClass.simpleName}: ${t.message ?: "(tanpa pesan)"}"
    }

    private fun checkNativeFatalError() {
        val fatalMsg = try {
            NativeBridge.nativeTakeFatalError()
        } catch (_: Throwable) {
            null
        } ?: return

        mainHandler.post {
            showFatalErrorDialog(fatalMsg)
        }
    }

    private fun showFatalErrorDialog(summary: String) {
        if (isFinishing || showingCrashDialog) return
        showingCrashDialog = true

        val trimmed = if (summary.length > 420) summary.take(420) + "..." else summary
        AlertDialog.Builder(this)
            .setTitle("Terjadi Error")
            .setMessage("$trimmed\n\nLog lengkap:\n${crashLogFile.absolutePath}")
            .setPositiveButton("Copy Log") { _, _ ->
                copyCrashLogToClipboard(trimmed)
                showingCrashDialog = false
            }
            .setNegativeButton("Tutup") { _, _ ->
                showingCrashDialog = false
            }
            .setOnDismissListener {
                showingCrashDialog = false
            }
            .show()
    }

    private fun copyCrashLogToClipboard(fallbackSummary: String) {
        val content = try {
            if (crashLogFile.exists()) {
                val full = crashLogFile.readText()
                if (full.length > 16000) full.takeLast(16000) else full
            } else {
                fallbackSummary
            }
        } catch (_: Exception) {
            fallbackSummary
        }

        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        clipboard.setPrimaryClip(ClipData.newPlainText("FNF Crash Log", content))
        Toast.makeText(this, "Log disalin ke clipboard", Toast.LENGTH_SHORT).show()
    }

    private fun forwardTouchEvent(view: View, event: MotionEvent) {
        val w = view.width
        val h = view.height
        if (w <= 0 || h <= 0) return

        val invW = 1f / w.toFloat()
        val invH = 1f / h.toFloat()

        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val idx = event.actionIndex
                NativeBridge.nativeOnTouch(
                    TOUCH_ACTION_DOWN,
                    event.getPointerId(idx),
                    event.getX(idx) * invW,
                    event.getY(idx) * invH
                )
            }
            MotionEvent.ACTION_MOVE -> {
                val count = event.pointerCount
                for (i in 0 until count) {
                    NativeBridge.nativeOnTouch(
                        TOUCH_ACTION_MOVE,
                        event.getPointerId(i),
                        event.getX(i) * invW,
                        event.getY(i) * invH
                    )
                }
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> {
                val idx = event.actionIndex
                NativeBridge.nativeOnTouch(
                    TOUCH_ACTION_UP,
                    event.getPointerId(idx),
                    event.getX(idx) * invW,
                    event.getY(idx) * invH
                )
            }
            MotionEvent.ACTION_CANCEL -> {
                NativeBridge.nativeOnTouch(TOUCH_ACTION_CANCEL, -1, 0f, 0f)
            }
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            applyFullscreen()
        }
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        captureLastFrameForRecents()
    }

    override fun onPause() {
        captureLastFrameForRecents()
        NativeBridge.nativeOnPause()
        glSurfaceView.onPause()
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        applyFullscreen()
        glSurfaceView.onResume()
        NativeBridge.nativeOnResume()
        snapshotView.visibility = View.GONE
        checkNativeFatalError()
        Log.i(TAG, "Resumed from RAM, frameCount=${NativeBridge.nativeGetFrameCount()}")
    }

    override fun onDestroy() {
        if (isFinishing) {
            NativeBridge.nativeOnDestroy()
            lastFrameBitmap?.recycle()
            lastFrameBitmap = null
        }
        super.onDestroy()
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        moveTaskToBack(true)
    }

    private fun captureLastFrameForRecents() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N) return
        val w = glSurfaceView.width
        val h = glSurfaceView.height
        if (w <= 0 || h <= 0) return

        val bitmap = lastFrameBitmap?.takeIf { it.width == w && it.height == h && !it.isRecycled }
            ?: Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also {
                lastFrameBitmap?.recycle()
                lastFrameBitmap = it
            }

        try {
            PixelCopy.request(glSurfaceView, bitmap, { copyResult ->
                if (copyResult == PixelCopy.SUCCESS) {
                    snapshotView.setImageBitmap(bitmap)
                    snapshotView.visibility = View.VISIBLE
                }
            }, mainHandler)
        } catch (e: Exception) {
            Log.w(TAG, "PixelCopy skipped: ${e.message}")
        }
    }

    @Suppress("DEPRECATION")
    private fun applyFullscreen() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false)
            window.insetsController?.let { controller ->
                controller.hide(WindowInsets.Type.statusBars() or WindowInsets.Type.navigationBars())
                controller.systemBarsBehavior =
                    WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            }
        } else {
            window.decorView.systemUiVisibility = (
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                    or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    or View.SYSTEM_UI_FLAG_FULLSCREEN
                )
        }
    }

    private class EngineRenderer(
        private val onFrameCheckError: () -> Unit
    ) : GLSurfaceView.Renderer {
        private var frameCounter = 0

        override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
            NativeBridge.nativeOnSurfaceCreated()
        }

        override fun onSurfaceChanged(gl: GL10?, width: Int, height: Int) {
            NativeBridge.nativeOnSurfaceChanged(width, height)
        }

        override fun onDrawFrame(gl: GL10?) {
            NativeBridge.nativeOnDrawFrame()
            frameCounter++
            if (frameCounter % 60 == 0) {
                onFrameCheckError()
            }
        }
    }


    private fun showApkPickerDialog(reason: String?) {
        if (isFinishing || showingCrashDialog) return
        val msg = buildString {
            append("Friday Night Funkin' resmi (${AssetBridge.FNF_PACKAGE}) tidak ditemukan.")
            if (!reason.isNullOrBlank()) {
                append("\n\n")
                append(reason)
            }
            append("\n\nPilih base.apk dan split APK (split_assets.apk / split_*_pack.apk) dari folder Download untuk membaca aset secara langsung tanpa ekstrak.")
        }
        AlertDialog.Builder(this)
            .setTitle("Pilih APK FNF (BYOA)")
            .setMessage(msg)
            .setPositiveButton("Pilih APK") { _, _ ->
                try {
                    @Suppress("DEPRECATION")
                    startActivityForResult(AssetBridge.createApkPickerIntent(), REQ_PICK_FNF_APKS)
                } catch (t: Throwable) {
                    val summary = appendKotlinCrashLog("Gagal membuka file picker APK", t)
                    showFatalErrorDialog(summary)
                }
            }
            .setNegativeButton("Nanti", null)
            .show()
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != REQ_PICK_FNF_APKS || resultCode != RESULT_OK || data == null) return

        val uris = mutableListOf<Uri>()
        data.clipData?.let { clip ->
            for (i in 0 until clip.itemCount) {
                clip.getItemAt(i).uri?.let { uris.add(it) }
            }
        }
        if (uris.isEmpty()) {
            data.data?.let { uris.add(it) }
        }

        val result = AssetBridge.mountFromPickerUris(this, uris)
        if (result.mounted) {
            Toast.makeText(
                this,
                "BYOA OK: ${result.apkCount} APK dimuat",
                Toast.LENGTH_LONG
            ).show()
            Log.i(TAG, "BYOA picker mounted: ${result.sourceLabel} -> ${result.summary}")
        } else {
            val errMsg = result.errorMessage ?: "Gagal membuka APK pilihan"
            appendKotlinCrashLog(errMsg, RuntimeException("APK picker mount failed"))
            showFatalErrorDialog(errMsg)
        }
    }

    companion object {
        private const val TAG = "FNFVSlice"
        private const val TOUCH_ACTION_DOWN = 0
        private const val TOUCH_ACTION_UP = 1
        private const val TOUCH_ACTION_MOVE = 2
        private const val TOUCH_ACTION_CANCEL = 3
        private const val REQ_PICK_FNF_APKS = 4102
    }
}
