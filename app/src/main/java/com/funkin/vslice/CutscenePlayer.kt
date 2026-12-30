package com.funkin.vslice

import android.content.Context
import android.content.res.AssetFileDescriptor
import android.net.Uri
import android.util.Log
import android.view.View
import org.videolan.libvlc.LibVLC
import org.videolan.libvlc.Media
import org.videolan.libvlc.MediaPlayer
import org.videolan.libvlc.util.VLCVideoLayout

/**
 * Pemutar cutscene video (.mp4) berbasis LibVLC resmi.
 * Lazy-init agar hemat RAM (4 GB) dan langsung melepas resource setelah cutscene selesai/di-skip.
 */
class CutscenePlayer(
    private val context: Context,
    private val videoLayout: VLCVideoLayout,
    private val onFinished: () -> Unit
) {
    private var libVLC: LibVLC? = null
    private var mediaPlayer: MediaPlayer? = null
    private var activeAfd: AssetFileDescriptor? = null
    var isPlaying: Boolean = false
        private set

    fun playFromAsset(assetRelPath: String): Boolean {
        stop()
        return try {
            val normalized = assetRelPath.trimStart('/')
            val vlc = LibVLC(
                context,
                arrayListOf(
                    "--no-drop-late-frames",
                    "--no-skip-frames",
                    "--avcodec-hw=any"
                )
            )
            val player = MediaPlayer(vlc)
            libVLC = vlc
            mediaPlayer = player

            videoLayout.visibility = View.VISIBLE
            videoLayout.setOnClickListener {
                stop()
            }

            player.attachViews(videoLayout, null, false, false)
            player.setEventListener { event ->
                when (event.type) {
                    MediaPlayer.Event.EndReached,
                    MediaPlayer.Event.EncounteredError -> {
                        if (event.type == MediaPlayer.Event.EncounteredError) {
                            Log.e(TAG, "LibVLC error playing $normalized")
                        }
                        videoLayout.post { stop() }
                    }
                }
            }

            val media = try {
                val afd = context.assets.openFd(normalized)
                activeAfd = afd
                Media(vlc, afd)
            } catch (_: Exception) {
                Media(vlc, Uri.parse("file:///android_asset/$normalized"))
            }
            media.setHWDecoderEnabled(true, false)
            player.media = media
            media.release()

            isPlaying = true
            player.play()
            Log.i(TAG, "LibVLC playing cutscene: $normalized")
            true
        } catch (t: Throwable) {
            Log.e(TAG, "Failed to start LibVLC cutscene '$assetRelPath'", t)
            stop()
            false
        }
    }

    fun stop() {
        val wasPlaying = isPlaying
        isPlaying = false
        try {
            mediaPlayer?.stop()
            mediaPlayer?.detachViews()
            mediaPlayer?.release()
        } catch (_: Throwable) {
        }
        mediaPlayer = null

        try {
            libVLC?.release()
        } catch (_: Throwable) {
        }
        libVLC = null

        try {
            activeAfd?.close()
        } catch (_: Throwable) {
        }
        activeAfd = null

        videoLayout.setOnClickListener(null)
        videoLayout.visibility = View.GONE

        if (wasPlaying) {
            onFinished()
        }
    }

    fun release() {
        stop()
    }

    companion object {
        private const val TAG = "FNFCutsceneVLC"
    }
}
