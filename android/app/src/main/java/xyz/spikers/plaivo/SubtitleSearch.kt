package xyz.spikers.plaivo

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import uniffi.plaivo_ffi.FoundSubtitle
import uniffi.plaivo_ffi.PlaivoException
import uniffi.plaivo_ffi.Playback
import uniffi.plaivo_ffi.SubtitleResult
import uniffi.plaivo_ffi.subtitleSearchLanguages

sealed interface SubtitleResults {
    data object Searching : SubtitleResults

    data class Found(val subtitles: List<FoundSubtitle>) : SubtitleResults

    data class Failed(val message: String) : SubtitleResults
}

class SubtitleSearch(private val player: PlayerActivity) {
    private data class Download(val server: String, val key: String, val result: String)

    val languages by lazy { subtitleSearchLanguages() }

    var language by mutableStateOf("")
        private set

    var results by mutableStateOf<SubtitleResults>(SubtitleResults.Searching)
        private set

    private var download by mutableStateOf<Download?>(null)
    private var searching: Job? = null

    fun search(language: String) {
        val p = player.playback ?: return
        this.language = language
        results = SubtitleResults.Searching
        searching?.cancel()
        searching =
            player.lifecycleScope.launch {
                results =
                    try {
                        SubtitleResults.Found(io { core.searchSubtitles(p.server, p.key, language) })
                    } catch (e: PlaivoException) {
                        SubtitleResults.Failed(e.message.orEmpty())
                    }
            }
    }

    fun isDownloading(result: SubtitleResult) = download?.let { it.playing() && it.result == result.key } == true

    fun isDownloaded(result: SubtitleResult) = downloadedAt(result) != null

    fun pick(result: SubtitleResult, onShown: () -> Unit) {
        val p = player.playback ?: return
        val downloaded = downloadedAt(result)
        when {
            subtitleMime(result.codec) == null -> Messages.toast("Could not load this subtitle")
            downloaded != null -> {
                player.selectSourceSubtitle(downloaded)
                onShown()
            }
            download?.playing() == true -> Messages.toast("A subtitle is already downloading")
            else -> download(p, result)
        }
    }

    private fun download(p: Playback, result: SubtitleResult) {
        val started = Download(p.server, p.key, result.key)
        val searched = language
        download = started
        player.lifecycleScope.launch {
            val message =
                try {
                    val stream = io {
                        core.downloadSubtitle(p.server, p.key, player.version.toUInt(), result, searched)
                    }
                    when {
                        stream == null ->
                            "Plex is still fetching the subtitle. It will be listed next time you play this."
                        player.addSubtitle(p.server, p.key, stream) -> "Subtitle added"
                        else -> return@launch
                    }
                } catch (e: PlaivoException) {
                    "Could not download the subtitle: ${e.message}"
                } finally {
                    if (download == started) download = null
                }
            if (started.playing()) Messages.toast(message)
        }
    }

    private fun downloadedAt(result: SubtitleResult): Int? =
        player.playback?.subtitleStreams?.indexOfFirst { it.sourceKey == result.sourceKey }?.takeIf { it >= 0 }

    private fun Download.playing() = player.playback?.let { it.server == server && it.key == key } == true
}
