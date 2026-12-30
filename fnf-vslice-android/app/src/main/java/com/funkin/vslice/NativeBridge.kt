package com.funkin.vslice

object NativeBridge {
    init {
        System.loadLibrary("fnf_core")
    }

    external fun nativeInitLogger(logFilePath: String)
    external fun nativeTakeFatalError(): String?
    external fun nativeInit(): String
    external fun nativeSetAssetsDir(path: String)
    external fun nativeClearApkSources()
    external fun nativeAddApkPath(apkPath: String): Boolean
    external fun nativeAddApkFd(fd: Int, label: String): Boolean
    external fun nativeGetApkSourcesSummary(): String
    external fun nativeScanAssets(): String
    external fun nativeSetModsDir(path: String)
    external fun nativeScanMods(): String
    external fun nativeSetModEnabled(folderName: String, enabled: Boolean)
    external fun nativeResolveAssetPath(relPath: String): String
    external fun nativeLoadChartAndPlay(
        chartRelPath: String,
        difficulty: String,
        instPath: String,
        voicesPath: String?
    ): Boolean
    external fun nativeSetScreen(screenIndex: Int)
    external fun nativeSetActiveWeek(weekId: Int)
    external fun nativeGetPerfStats(): String
    external fun nativeSetHealth(health: Float)
    external fun nativeSetDownscroll(enabled: Boolean)
    external fun nativeOnTouch(action: Int, pointerId: Int, normX: Float, normY: Float)
    external fun nativeSetHitboxBottomOnly(bottomOnly: Boolean)
    external fun nativePlaySong(instPath: String, voicesPath: String?): Boolean
    external fun nativePauseSong()
    external fun nativeResumeSong()
    external fun nativeStopSong()
    external fun nativeGetSongPositionMs(): Double
    external fun nativeOnSurfaceCreated()
    external fun nativeOnSurfaceChanged(width: Int, height: Int)
    external fun nativeOnDrawFrame()
    external fun nativeOnPause()
    external fun nativeOnResume()
    external fun nativeGetFrameCount(): Long
    external fun nativeOnDestroy()
}
