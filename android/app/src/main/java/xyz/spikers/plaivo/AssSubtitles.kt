@file:OptIn(UnstableApi::class)

package xyz.spikers.plaivo

import android.content.Context
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.extractor.DefaultExtractorsFactory
import androidx.media3.extractor.ExtractorsFactory
import androidx.media3.extractor.mkv.MatroskaExtractor
import androidx.media3.ui.PlayerView
import com.nuvio.tv.libass.media.AssHandler
import com.nuvio.tv.libass.media.extractor.AssMatroskaExtractor
import com.nuvio.tv.libass.media.parser.AssSubtitleParserFactory
import com.nuvio.tv.libass.media.widget.AssSubtitleSurfaceView
import uniffi.plaivo_ffi.Settings

fun assHandler(s: Settings) =
    AssHandler().apply { renderCallback = { it?.setFontScale(s.subtitleSize.toFloat() / 100f) } }

fun assMediaSources(context: Context, ass: AssHandler): DefaultMediaSourceFactory {
    val parsers = AssSubtitleParserFactory(ass)
    val defaults = DefaultExtractorsFactory()
    val extractors = ExtractorsFactory {
        defaults
            .createExtractors()
            .map { if (it is MatroskaExtractor) AssMatroskaExtractor(parsers, ass) else it }
            .toTypedArray()
    }
    return DefaultMediaSourceFactory(context, extractors).setSubtitleParserFactory(parsers)
}

// Directly above the video: a SurfaceView erases whatever the views below it drew, SRT text included.
fun PlayerView.addAssSurface(ass: AssHandler) =
    AssSubtitleSurfaceView(context, ass).also {
        ass.videoFrameCallback = { presentationUs, releaseNs ->
            if (ass.track != null) it.requestRender(presentationUs, releaseNs)
        }
        val video = checkNotNull(videoSurfaceView)
        val frame = video.parent as ViewGroup
        frame.addView(it, frame.indexOfChild(video) + 1, LayoutParams(MATCH_PARENT, MATCH_PARENT))
    }
