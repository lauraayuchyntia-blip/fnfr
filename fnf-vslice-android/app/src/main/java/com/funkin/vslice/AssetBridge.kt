package com.funkin.vslice

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Log
import java.io.File

/**
 * Jembatan BYOA berbasis APK / Split APK (App Bundle).
 * Membaca aset resmi langsung dari base.apk dan split_*.apk milik me.funkin.fnf
 * tanpa mengekstraknya ke penyimpanan internal HP.
 */
object AssetBridge {
    const val FNF_PACKAGE = "me.funkin.fnf"
    private const val TAG = "FNFAssetBridge"

    data class ApkMountResult(
        val mounted: Boolean,
        val sourceLabel: String,
        val apkCount: Int,
        val summary: String,
        val errorMessage: String? = null
    )

    /**
     * Kumpulkan base.apk + seluruh Split APK (split_assets.apk, split_*_pack.apk, dll)
     * dari paket resmi me.funkin.fnf yang terpasang di /data/app/.
     */
    fun mountFromInstalledPackage(context: Context): ApkMountResult {
        val appInfo = try {
            context.packageManager.getApplicationInfo(FNF_PACKAGE, 0)
        } catch (_: PackageManager.NameNotFoundException) {
            val msg = "Aplikasi resmi $FNF_PACKAGE tidak terpasang di perangkat."
            Log.w(TAG, msg)
            return ApkMountResult(false, FNF_PACKAGE, 0, msg, msg)
        } catch (t: Throwable) {
            val msg = "Gagal membaca info paket $FNF_PACKAGE: ${t.message}"
            Log.e(TAG, msg, t)
            return ApkMountResult(false, FNF_PACKAGE, 0, msg, msg)
        }

        val apkPaths = LinkedHashSet<String>()

        // 1. base.apk utama
        appInfo.sourceDir?.takeIf { it.isNotBlank() }?.let { apkPaths.add(it) }

        // 2. Semua Split APK resmi yang didaftarkan Android (split_assets.apk, split_*_pack.apk, dll)
        appInfo.splitSourceDirs?.forEach { splitPath ->
            if (!splitPath.isNullOrBlank()) {
                apkPaths.add(splitPath)
            }
        }

        // 3. Fallback: pindai folder /data/app/me.funkin.fnf-<hash>/ jika ada split APK tambahan
        appInfo.sourceDir?.let { base ->
            val parent = File(base).parentFile
            if (parent != null && parent.isDirectory && parent.canRead()) {
                parent.listFiles { file ->
                    file.isFile && file.name.endsWith(".apk", ignoreCase = true)
                }?.sortedBy { it.name }?.forEach { f ->
                    apkPaths.add(f.absolutePath)
                }
            }
        }

        if (apkPaths.isEmpty()) {
            val msg = "Path base.apk untuk $FNF_PACKAGE kosong."
            Log.e(TAG, msg)
            return ApkMountResult(false, FNF_PACKAGE, 0, msg, msg)
        }

        // Prioritaskan split_assets / split_*_pack agar indeks aset besar cepat ditemukan,
        // lalu base.apk.
        val ordered = apkPaths.sortedWith(compareBy<String> { path ->
            val name = File(path).name.lowercase()
            when {
                name.contains("asset") || name.contains("pack") -> 0
                name == "base.apk" -> 1
                else -> 2
            }
        }.thenBy { it })

        NativeBridge.nativeClearApkSources()
        var mountedCount = 0
        val errors = mutableListOf<String>()

        for (path in ordered) {
            val ok = try {
                NativeBridge.nativeAddApkPath(path)
            } catch (t: Throwable) {
                errors.add("${File(path).name}: ${t.message}")
                false
            }
            if (ok) {
                mountedCount++
                Log.i(TAG, "Mounted APK: $path")
            } else {
                Log.w(TAG, "Skip/gagal mount APK: $path")
            }
        }

        if (mountedCount == 0) {
            val msg = "Tidak ada APK/Split APK yang bisa dibuka dari $FNF_PACKAGE. ${errors.joinToString("; ")}"
            Log.e(TAG, msg)
            return ApkMountResult(false, FNF_PACKAGE, 0, msg, msg)
        }

        val scanSummary = try {
            NativeBridge.nativeScanAssets()
        } catch (t: Throwable) {
            "Scan error: ${t.message}"
        }
        val sources = try {
            NativeBridge.nativeGetApkSourcesSummary()
        } catch (_: Throwable) {
            "$mountedCount APK"
        }

        return ApkMountResult(
            mounted = true,
            sourceLabel = sources,
            apkCount = mountedCount,
            summary = scanSummary
        )
    }

    /**
     * Intent Android Storage Access Framework untuk memilih satu atau beberapa file APK
     * (base.apk, split_assets.apk, split_*_pack.apk) dari folder Download/penyimpanan.
     */
    fun createApkPickerIntent(): Intent {
        return Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
            putExtra(
                Intent.EXTRA_MIME_TYPES,
                arrayOf(
                    "application/vnd.android.package-archive",
                    "application/zip",
                    "application/octet-stream"
                )
            )
            putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
    }

    /**
     * Buka URI hasil file picker via contentResolver.openFileDescriptor(..., "r")
     * lalu kirim Raw FD (detachFd) langsung ke Rust tanpa menyalin file.
     */
    fun mountFromPickerUris(context: Context, uris: List<Uri>): ApkMountResult {
        if (uris.isEmpty()) {
            return ApkMountResult(false, "picker", 0, "Tidak ada file APK dipilih.", "Dibatalkan")
        }

        NativeBridge.nativeClearApkSources()
        var mountedCount = 0
        val errors = mutableListOf<String>()

        for (uri in uris) {
            val label = queryDisplayName(context, uri) ?: uri.lastPathSegment ?: "selected.apk"
            try {
                val pfd = context.contentResolver.openFileDescriptor(uri, "r")
                if (pfd == null) {
                    errors.add("$label: openFileDescriptor null")
                    continue
                }
                // detachFd() menyerahkan kepemilikan FD ke Rust (std::fs::File::from_raw_fd)
                val fd = pfd.detachFd()
                val ok = NativeBridge.nativeAddApkFd(fd, label)
                if (ok) {
                    mountedCount++
                    Log.i(TAG, "Mounted picker APK FD=$fd ($label)")
                } else {
                    errors.add("$label: arsip APK/ZIP tidak valid")
                }
            } catch (t: Throwable) {
                errors.add("$label: ${t.message}")
                Log.e(TAG, "Gagal membuka URI APK $label", t)
            }
        }

        if (mountedCount == 0) {
            val msg = "Gagal memuat APK pilihan: ${errors.joinToString("; ")}"
            return ApkMountResult(false, "picker", 0, msg, msg)
        }

        val scanSummary = try {
            NativeBridge.nativeScanAssets()
        } catch (t: Throwable) {
            "Scan error: ${t.message}"
        }
        val sources = try {
            NativeBridge.nativeGetApkSourcesSummary()
        } catch (_: Throwable) {
            "$mountedCount APK"
        }

        return ApkMountResult(
            mounted = true,
            sourceLabel = sources,
            apkCount = mountedCount,
            summary = scanSummary
        )
    }

    private fun queryDisplayName(context: Context, uri: Uri): String? {
        return try {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { cursor ->
                    if (cursor.moveToFirst()) {
                        val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                        if (idx >= 0) cursor.getString(idx) else null
                    } else null
                }
        } catch (_: Exception) {
            null
        }
    }
}
