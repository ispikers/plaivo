@file:OptIn(UnstableApi::class)

package xyz.spikers.plaivo

import android.app.UiModeManager
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.os.Bundle
import android.os.SystemClock
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.annotation.OptIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.HttpDataSource
import androidx.media3.exoplayer.DecoderReuseEvaluation
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.analytics.AnalyticsListener
import androidx.media3.exoplayer.mediacodec.MediaCodecUtil
import androidx.media3.session.MediaSession
import androidx.media3.ui.AspectRatioFrameLayout
import java.util.UUID
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.plaivo_ffi.Card as MediaCard
import uniffi.plaivo_ffi.MarkerKind
import uniffi.plaivo_ffi.PlaivoException
import uniffi.plaivo_ffi.PlayState
import uniffi.plaivo_ffi.Playback
import uniffi.plaivo_ffi.Scale
import uniffi.plaivo_ffi.Settings
import uniffi.plaivo_ffi.SkipMarker
import uniffi.plaivo_ffi.SkipMode
import uniffi.plaivo_ffi.SubtitleMode
import uniffi.plaivo_ffi.TrackInfo
import uniffi.plaivo_ffi.TrackRequest
import uniffi.plaivo_ffi.WatchCommand
import uniffi.plaivo_ffi.WatchFeed
import uniffi.plaivo_ffi.autoSkipDue
import uniffi.plaivo_ffi.channelLayout
import uniffi.plaivo_ffi.fmtBitrate
import uniffi.plaivo_ffi.nextScale
import uniffi.plaivo_ffi.pickTracks
import uniffi.plaivo_ffi.playbackSpeeds
import uniffi.plaivo_ffi.scaleLabel
import uniffi.plaivo_ffi.seekCancelsAutoSkip
import uniffi.plaivo_ffi.setPlaybackQuality
import uniffi.plaivo_ffi.settingSteps

val Scale.label
    get() = scaleLabel(this)

val Scale.glyph
    get() =
        when (this) {
            Scale.FIT -> Glyph.ScaleFit
            Scale.FILL -> Glyph.ScaleFill
            Scale.STRETCH -> Glyph.ScaleStretch
        }

val Scale.resize
    get() =
        when (this) {
            Scale.FIT -> AspectRatioFrameLayout.RESIZE_MODE_FIT
            Scale.FILL -> AspectRatioFrameLayout.RESIZE_MODE_ZOOM
            Scale.STRETCH -> AspectRatioFrameLayout.RESIZE_MODE_FILL
        }

private const val WATCH_FEED_MS = 500L
private const val WATCH_SEEK_MS = 2000L
private const val SUBTITLE_TAG = "plaivo-sub-"
private val COUNTDOWN_MAX_MS = settingSteps().countdown.max.toLong() * 1000
private val INTERRUPTIONS =
    setOf(
        Player.PLAY_WHEN_READY_CHANGE_REASON_AUDIO_FOCUS_LOSS,
        Player.PLAY_WHEN_READY_CHANGE_REASON_AUDIO_BECOMING_NOISY,
    )
private val reports = Dispatchers.IO.limitedParallelism(1)
private val trackWriter = Dispatchers.IO.limitedParallelism(1)

var stopReport: Job? = null
    private set

data class TrackChoice(
    val group: Tracks.Group,
    val index: Int,
    val label: String,
    val detail: String,
    val selected: Boolean,
)

class PlayerActivity : ComponentActivity() {
    lateinit var exo: ExoPlayer
        private set

    var playback by mutableStateOf<Playback?>(null)
        private set

    var queue by mutableStateOf<List<MediaCard>>(emptyList())
        private set

    var scale by mutableStateOf(Scale.FIT)
        private set

    var speed by mutableFloatStateOf(1f)
        private set

    var tracksVersion by mutableIntStateOf(0)
        private set

    var videoDecoder by mutableStateOf("")
        private set

    var quality by mutableIntStateOf(0)
        private set

    val qualities by lazy { core.qualities() }
    val speeds by lazy { playbackSpeeds().map { it.toFloat() } }
    val prefs: Settings = core.settings()
    val ass = assHandler(prefs)
    val subtitleSearch = SubtitleSearch(this)
    var upNextCancelled by mutableStateOf(false)
        private set

    var advancing = false
        private set

    private lateinit var sessionPlayer: SessionPlayer
    private var session: MediaSession? = null
    private var upNextAnchor: ULong? = null
    private var lastSeek: ULong? = null
    val autoSkipped = mutableStateListOf<Int>()

    private var queueShow: String? = null
    private var fellBack = false
    private var loading: Job? = null
    private var lastReport: Job? = null
    private var reported: PlayState? = null
    private var ended: Playback? = null
    private val audioCodecs by lazy {
        val dolby =
            listOf("ac3" to MimeTypes.AUDIO_AC3, "eac3" to MimeTypes.AUDIO_E_AC3).filter { (_, mime) ->
                runCatching { MediaCodecUtil.getDecoderInfos(mime, false, false).isNotEmpty() }.getOrDefault(false)
            }
        (listOf("aac", "mp3") + dolby.map { it.first }).joinToString(",")
    }
    var version = 0
        private set

    private var manualTracks = false
    private var tracksPending = false
    private var requestedTracks: TrackRequest? = null
    private var firstFrame = false
    private var watchAttached = false
    private var wasPlaying = false
    private var interrupted = false
    private var watchFedAt = 0L
    private var watchSeek: Pair<Long, Long>? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val touch = getSystemService(UiModeManager::class.java).currentModeType != Configuration.UI_MODE_TYPE_TELEVISION
        if (touch) {
            requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            WindowCompat.setDecorFitsSystemWindows(window, false)
            window.attributes =
                window.attributes.apply {
                    layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
                }
            WindowCompat.getInsetsController(window, window.decorView).run {
                systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                hide(WindowInsetsCompat.Type.systemBars())
            }
        }
        val server = intent.getStringExtra(EXTRA_SERVER) ?: return finish()
        val key = intent.getStringExtra(EXTRA_KEY) ?: return finish()
        version = intent.getIntExtra(EXTRA_VERSION, 0)
        quality = prefs.quality.toInt()
        scale = prefs.scale
        val renderers =
            DefaultRenderersFactory(this).setMediaCodecSelector { mime, secure, tunneling ->
                // the emulator's host-backed decoders fail mid-stream; its software ones work
                MediaCodecUtil.getDecoderInfos(mime, secure, tunneling).filterNot { it.name.startsWith("c2.goldfish.") }
            }
        exo =
            ExoPlayer.Builder(this, renderers, assMediaSources(this, ass))
                .setAudioAttributes(AudioAttributes.DEFAULT, true)
                // on a TV this also fires when HDMI renegotiates, which would pause the video
                .setHandleAudioBecomingNoisy(touch)
                .build()
        ass.init(exo)
        sessionPlayer = SessionPlayer(this)
        Watch.player = this
        SleepTimer.playerOpened()
        exo.addListener(
            object : Player.Listener {
                override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                    reportChange()
                    val stopped = wasPlaying && !playWhenReady
                    wasPlaying = playWhenReady
                    if (playWhenReady) interrupted = false
                    if (!stopped || reason !in INTERRUPTIONS || !watching()) return
                    if (Watch.state?.canControl == true) core.watchPause() else interrupted = true
                }

                override fun onIsPlayingChanged(isPlaying: Boolean) {
                    feedWatch(force = true)
                }

                override fun onRenderedFirstFrame() {
                    firstFrame = true
                    feedWatch(force = true)
                }

                override fun onTracksChanged(tracks: Tracks) {
                    tracksVersion++
                    val p = playback
                    if (p != null && !tracks.isEmpty && tracksPending) {
                        tracksPending = false
                        applyTracks(p, requestedTracks)
                    }
                    val unsupported =
                        listOf(C.TRACK_TYPE_VIDEO, C.TRACK_TYPE_AUDIO).filter {
                            tracks.containsType(it) && !tracks.isTypeSupported(it)
                        }
                    if (unsupported.isNotEmpty()) fallBack(if (C.TRACK_TYPE_VIDEO in unsupported) "video" else "audio")
                }

                override fun onPlaybackStateChanged(state: Int) {
                    feedWatch(force = true)
                    reportChange()
                    if (state != Player.STATE_ENDED || advancing) return
                    if (SleepTimer.mode == Sleep.EpisodeEnd) return sleep()
                    if (watching()) return
                    val next = neighbor(1)?.takeIf { prefs.autoplayNext && !upNextCancelled }
                    if (next != null) playNext() else finish()
                }

                override fun onPlayerError(error: PlaybackException) {
                    (error.cause as? HttpDataSource.InvalidResponseCodeException)?.let {
                        android.util.Log.w(
                            "Plaivo",
                            "HTTP ${it.responseCode} ${it.dataSpec.uri.buildUpon().clearQuery()}: ${String(it.responseBody).take(300)}",
                        )
                    }
                    if (fellBack && playback?.transcodeSession == null) return
                    if (error.errorCode in 3000..5999 && fallBack(error.errorCodeName)) return
                    Messages.notice("Playback stopped", "Playback error: ${error.errorCodeName}")
                    finish()
                }
            }
        )
        exo.addAnalyticsListener(
            object : AnalyticsListener {
                override fun onVideoDecoderInitialized(
                    eventTime: AnalyticsListener.EventTime,
                    decoderName: String,
                    initializedTimestampMs: Long,
                    initializationDurationMs: Long,
                ) {
                    videoDecoder = decoderName
                }

                override fun onVideoInputFormatChanged(
                    eventTime: AnalyticsListener.EventTime,
                    format: androidx.media3.common.Format,
                    decoderReuseEvaluation: DecoderReuseEvaluation?,
                ) {
                    tracksVersion++
                }
            }
        )
        setContent {
            CompositionLocalProvider(LocalTouch provides touch) {
                PlaivoTheme {
                    PlayerScreen(this)
                    ToastHost(Modifier.padding(top = 64.dp), Alignment.TopCenter)
                    NoticeHost()
                }
            }
        }
        play(server, key, if (intent.getBooleanExtra(EXTRA_FROM_START, false)) 0L else null)
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                while (true) {
                    delay(10_000.milliseconds)
                    if (lastReport?.isActive != true) {
                        report(playState())
                    }
                }
            }
        }
    }

    private fun fallBack(reason: String): Boolean {
        val p = playback ?: return false
        if (p.transcodeSession != null || fellBack) return false
        fellBack = true
        android.util.Log.i("Plaivo", "direct play failed ($reason), transcoding ${p.key}")
        Messages.toast("This device can't play the file directly. Transcoding…")
        val at = exo.currentPosition.coerceAtLeast(0)
        val tracks = carriedTracks()
        exo.stop()
        play(p.server, p.key, at, forceTranscode = true, tracks = tracks)
        return true
    }

    fun play(
        server: String,
        key: String,
        startAt: Long? = null,
        forceTranscode: Boolean = false,
        tracks: TrackRequest? = null,
    ) {
        val current = playback
        val switching = current == null || current.server != server || current.key != key
        if (switching && Watch.refuse(server, key)) {
            if (current == null) finish()
            return
        }
        if (current != null && switching) version = 0
        loading?.cancel()
        loading =
            lifecycleScope.launch {
                val p =
                    try {
                        io { core.playback(server, key, forceTranscode, version.toUInt(), audioCodecs, tracks) }
                    } catch (e: PlaivoException) {
                        Watch.failed(server, key)
                        if (advancing) upNextCancelled = true
                        advancing = false
                        Messages.toast(e.message)
                        if (playback == null || forceTranscode) finish()
                        return@launch
                    }
                val previous = playback
                val same = previous?.server == p.server && previous.key == p.key
                if (!same) fellBack = false
                if (previous != null && (!same || previous.transcodeSession != null)) {
                    val ending = end(previous, release = same)
                    if (previous.transcodeSession != null) {
                        exo.stop()
                        ending.join()
                    }
                }
                playback = p
                reported = null
                quality = p.qualityKbps.toInt()
                if (!same) manualTracks = false
                requestedTracks = tracks.takeIf { manualTracks }
                tracksPending = true
                if (!manualTracks) {
                    val l = p.languages
                    exo.trackSelectionParameters =
                        exo.trackSelectionParameters
                            .buildUpon()
                            .clearOverrides()
                            .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
                            .setPreferredAudioLanguage(l.audio.ifEmpty { null })
                            .setPreferredTextLanguage(
                                l.subtitles.ifEmpty { null }.takeIf { l.mode != SubtitleMode.OFF }
                            )
                            .build()
                }
                advancing = false
                upNextCancelled = false
                upNextAnchor = null
                lastSeek = null
                autoSkipped.clear()
                firstFrame = false
                val start = startAt ?: p.startMs.toLong()
                exo.setMediaItem(mediaItem(p), start)
                exo.prepare()
                if (same || exo.playWhenReady) reportChange() else if (started()) exo.playWhenReady = true
                Watch.loaded(p.server, p.key, p.durationMs.toLong())
                if (!same) Watch.started(p.server, p.key, start, autoplay = previous != null)
                val show = p.showKey
                if (show == null) {
                    queueShow = null
                    queue = emptyList()
                } else if (show != queueShow) {
                    queue = io { runCatching { core.queue(p.server, show) } }.getOrDefault(emptyList())
                    queueShow = show
                }
                sessionPlayer.queueChanged()
            }
    }

    fun changeQuality(kbps: Int) {
        if (kbps == quality) return
        quality = kbps
        editSettings { setPlaybackQuality(it, playback?.library ?: "", kbps.toUInt()) }
        reload(carriedTracks())
    }

    private fun reload(tracks: TrackRequest?) {
        val p = playback ?: return
        play(p.server, p.key, exo.currentPosition.coerceAtLeast(0), forceTranscode = fellBack, tracks = tracks)
    }

    suspend fun addSubtitle(server: String, key: String, stream: UInt): Boolean {
        while (loading?.isActive == true) loading?.join()
        val p = playback?.takeIf { it.server == server && it.key == key } ?: return false
        manualTracks = true
        reload(currentTracks().copy(subtitle = stream))
        loading?.join()
        return playback !== p
    }

    fun selectSourceAudio(i: Int) {
        playback?.audioStreams?.getOrNull(i)?.let { rememberAudio(it.track) }
        if (playback?.transcodeAudio?.toInt() == i) return
        manualTracks = true
        reload(currentTracks().copy(audio = i.toUInt()))
    }

    fun selectSourceSubtitle(i: Int?) {
        val p = playback ?: return
        rememberSubtitle(i?.let { p.subtitleStreams[it].track })
        if (i == currentSubtitle()) return
        manualTracks = true
        val burns = i != null && p.subtitleStreams.getOrNull(i)?.burns == true
        if (burns || p.burnedSubtitle != null) reload(currentTracks().copy(subtitle = i?.toUInt()))
        else showSubtitle(p, i)
    }

    fun currentSubtitle(): Int? {
        val p = playback ?: return null
        p.burnedSubtitle?.let {
            return it.toInt()
        }
        if (textDisabled()) return null
        val group = textGroups().firstOrNull { it.isSelected } ?: return null
        val id = group.getTrackFormat(0).id
        p.subtitleStreams.indices
            .firstOrNull { isSubtitleTag(id, it) }
            ?.let {
                return it
            }
        if (p.transcodeSession != null) return null
        val k = textGroups().filterNot { it.sideLoaded() }.indexOf(group)
        return p.subtitleStreams.indices.filter { p.subtitleStreams[it].embedded }.getOrNull(k)
    }

    private fun carriedTracks() = currentTracks().takeIf { manualTracks }

    private fun currentTracks() = TrackRequest(currentAudio()?.toUInt(), currentSubtitle()?.toUInt())

    private fun audioGroups() = exo.currentTracks.groups.filter { it.type == C.TRACK_TYPE_AUDIO }

    private fun textGroups() = exo.currentTracks.groups.filter { it.type == C.TRACK_TYPE_TEXT }

    private fun Tracks.Group.sideLoaded() = getTrackFormat(0).id?.let { SUBTITLE_TAG in it } == true

    private fun isSubtitleTag(id: String?, stream: Int) =
        id != null && (id == "$SUBTITLE_TAG$stream" || id.endsWith(":$SUBTITLE_TAG$stream"))

    private fun currentAudio(): Int? {
        val p = playback ?: return null
        if (p.transcodeSession != null) return p.transcodeAudio?.toInt()
        return audioGroups().indexOfFirst { it.isSelected }.takeIf { it >= 0 }
    }

    private fun applyTracks(p: Playback, request: TrackRequest?) {
        when {
            p.transcodeSession != null -> showSubtitle(p, p.subtitlePick?.toInt())
            request == null -> autoSelectTracks(p)
            else -> {
                request.audio?.let { selectAudioAt(it.toInt()) }
                showSubtitle(p, request.subtitle?.toInt())
            }
        }
    }

    private fun selectAudioAt(i: Int) {
        val group = audioGroups().getOrNull(i) ?: return
        exo.trackSelectionParameters =
            exo.trackSelectionParameters
                .buildUpon()
                .setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, false)
                .setOverrideForType(TrackSelectionOverride(group.mediaTrackGroup, 0))
                .build()
    }

    private fun subtitleGroup(p: Playback, i: Int): Tracks.Group? {
        textGroups()
            .firstOrNull { isSubtitleTag(it.getTrackFormat(0).id, i) }
            ?.let {
                return it
            }
        if (p.transcodeSession != null || p.subtitleStreams.getOrNull(i)?.embedded != true) return null
        val k = p.subtitleStreams.take(i).count { it.embedded }
        return textGroups().filterNot { it.sideLoaded() }.getOrNull(k)
    }

    private fun showSubtitle(p: Playback, i: Int?) {
        val group = i?.takeIf { p.burnedSubtitle == null }?.let { subtitleGroup(p, it) }
        val params = exo.trackSelectionParameters.buildUpon().setTrackTypeDisabled(C.TRACK_TYPE_TEXT, group == null)
        group?.let { params.setOverrideForType(TrackSelectionOverride(it.mediaTrackGroup, 0)) }
        exo.trackSelectionParameters = params.build()
    }

    fun queueIndex(): Int {
        val key = playback?.key ?: return -1
        return queue.indexOfFirst { it.key == key }
    }

    fun neighbor(step: Int): MediaCard? {
        val i = queueIndex()
        return if (i < 0) null else queue.getOrNull(i + step)
    }

    fun playNeighbor(step: Int) {
        neighbor(step)?.let { play(it.server, it.key) }
    }

    fun playNext() {
        val next = neighbor(1) ?: return
        advancing = true
        play(next.server, next.key)
    }

    fun cancelUpNext() {
        upNextCancelled = true
    }

    fun canStopAfterEpisode() = !Watch.inRoom && prefs.autoplayNext && neighbor(1) != null

    fun sleep() {
        SleepTimer.mode = null
        if (Watch.inRoom) core.watchLeave()
        finish()
    }

    fun upNextIn(positionMs: Long, durationMs: Long): Double? {
        val p = playback ?: return null
        if (watching() || upNextCancelled || advancing || durationMs <= 0) return null
        if (SleepTimer.mode == Sleep.EpisodeEnd || neighbor(1) == null) return null
        val credits = p.markers.firstOrNull { it.kind == MarkerKind.CREDITS }?.startMs
        if (positionMs < minOf(credits?.toLong() ?: durationMs, durationMs - COUNTDOWN_MAX_MS)) {
            upNextAnchor = null
            return null
        }
        val position = positionMs.coerceAtLeast(0).toULong()
        val next = core.upNextIn(position, durationMs.toULong(), credits, lastSeek, upNextAnchor)
        upNextAnchor = next?.anchorMs
        return next?.leftS
    }

    fun autoSkip(positionMs: Long): String? {
        val markers = playback?.markers?.takeIf { !watching() } ?: return null
        val i =
            markers.indexOfFirst {
                it.mode == SkipMode.AUTO && autoSkipDue(positionMs.toULong(), it.autoAtMs, it.endMs)
            }
        if (i < 0 || i in autoSkipped) return null
        autoSkipped.add(i)
        exo.seekTo(markers[i].endMs.toLong())
        return markers[i].skippedLabel
    }

    fun autoPending(i: Int, m: SkipMarker) = m.mode == SkipMode.AUTO && i !in autoSkipped && !watching()

    fun cancelAutoSkip(i: Int) {
        if (i !in autoSkipped) autoSkipped.add(i)
    }

    fun togglePause() = setPlaying(!exo.playWhenReady)

    fun setPlaying(on: Boolean) {
        if (!watching()) exo.playWhenReady = on else if (on) core.watchPlay() else core.watchPause()
    }

    fun seekBy(ms: Long) {
        val duration = exo.duration.takeIf { it > 0 } ?: Long.MAX_VALUE
        val from =
            watchSeek?.takeIf { (_, at) -> SystemClock.elapsedRealtime() - at < WATCH_SEEK_MS }?.first
                ?: exo.currentPosition
        jumpTo((from + ms).coerceIn(0, duration))
    }

    fun jumpTo(ms: Long) {
        val to = ms.toULong()
        lastSeek = to
        playback?.markers?.forEachIndexed { i, m -> if (seekCancelsAutoSkip(m, to)) cancelAutoSkip(i) }
        seekTo(ms)
    }

    fun seekTo(ms: Long) {
        if (!watching()) return exo.seekTo(ms)
        watchSeek = ms to SystemClock.elapsedRealtime()
        core.watchSeek(ms)
    }

    fun watching() = watchEpoch() != null

    private fun watchEpoch(): Long? {
        val p = playback ?: return null
        if (!started() || interrupted) return null
        if (exo.playbackSuppressionReason != Player.PLAYBACK_SUPPRESSION_REASON_NONE) return null
        return Watch.epochFor(p.server, p.key)
    }

    fun started() = lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    fun watch(b: Watch.Bound) {
        val p = playback
        if (p?.server == b.server && p.key == b.key) Watch.loaded(p.server, p.key, p.durationMs.toLong())
        else play(b.server, b.key)
    }

    fun feedWatch(force: Boolean = false) {
        val epoch = watchEpoch()
        if (epoch == null) {
            if (watchAttached) {
                core.watchDetach()
                exo.setPlaybackSpeed(speed)
            }
            watchAttached = false
            return
        }
        val now = SystemClock.elapsedRealtime()
        if (!force && now - watchFedAt < WATCH_FEED_MS) return
        watchFedAt = now
        watchAttached = true
        val state = exo.playbackState
        val loading = !firstFrame || state == Player.STATE_IDLE
        core.watchFeed(
            epoch,
            WatchFeed(
                exo.currentPosition.coerceAtLeast(0),
                exo.duration.takeIf { it > 0 },
                !exo.playWhenReady,
                !loading && state == Player.STATE_BUFFERING,
                loading,
            ),
        )
    }

    fun follow(c: WatchCommand) {
        if (!watchAttached) return
        when (c) {
            is WatchCommand.Pause -> exo.playWhenReady = false
            is WatchCommand.Play -> exo.playWhenReady = true
            is WatchCommand.Seek -> exo.seekTo(c.positionMs)
            is WatchCommand.SetRate -> {
                exo.setPlaybackSpeed(c.rate.toFloat())
                if (c.rate.toFloat() in speeds) speed = c.rate.toFloat()
            }
        }
        feedWatch(force = true)
    }

    fun cycleScale(): Scale {
        scale = nextScale(scale)
        editSettings { it.copy(scale = scale) }
        return scale
    }

    fun changeSpeed(s: Float) {
        if (watching()) return core.watchSetRate(s.toDouble())
        speed = s
        exo.setPlaybackSpeed(s)
    }

    fun tracks(type: Int): List<TrackChoice> =
        exo.currentTracks.groups
            .filter { it.type == type }
            .flatMap { g ->
                (0 until g.length)
                    .filter { g.isTrackSupported(it) }
                    .map { i ->
                        val f = g.getTrackFormat(i)
                        val language =
                            f.language
                                ?.takeIf { it != "und" }
                                ?.let { java.util.Locale.forLanguageTag(it).displayLanguage }
                        val label = language ?: f.label ?: "Track ${i + 1}"
                        val detail =
                            listOfNotNull(
                                    f.label?.takeIf { language != null && it != language },
                                    codecName(
                                        f.sampleMimeType.takeIf { it != MimeTypes.APPLICATION_MEDIA3_CUES } ?: f.codecs
                                    ),
                                    if (type == C.TRACK_TYPE_AUDIO) channels(f.channelCount) else null,
                                    "Forced".takeIf { f.selectionFlags and C.SELECTION_FLAG_FORCED != 0 },
                                    playback?.subtitles?.firstOrNull { isSubtitleTag(f.id, it.stream.toInt()) }?.detail,
                                )
                                .filter { it.isNotEmpty() }
                                .joinToString(" · ")
                        TrackChoice(g, i, label, detail, g.isTrackSelected(i))
                    }
            }

    private fun TrackChoice.info(): TrackInfo {
        val f = group.getTrackFormat(index)
        return TrackInfo(
            f.language ?: "",
            f.label ?: "",
            f.selectionFlags and C.SELECTION_FLAG_FORCED != 0,
            f.selectionFlags and C.SELECTION_FLAG_DEFAULT != 0,
        )
    }

    private fun rememberAudio(track: TrackInfo) = rememberTrack { server, show ->
        core.rememberAudio(server, show, track)
    }

    private fun rememberSubtitle(track: TrackInfo?) = rememberTrack { server, show ->
        core.rememberSubtitle(server, show, track)
    }

    private fun rememberTrack(save: (server: String, show: String) -> Unit) {
        val p = playback ?: return
        val show = p.showKey ?: return
        background.launch(trackWriter) { save(p.server, show) }
    }

    private fun autoSelectTracks(p: Playback) {
        val audio = tracks(C.TRACK_TYPE_AUDIO)
        val text = tracks(C.TRACK_TYPE_TEXT)
        val pick =
            pickTracks(audio.map { it.info() }, text.map { it.info() }, p.languages, p.languageRule, p.trackChoices)
        val params = exo.trackSelectionParameters.buildUpon()
        pick.audio
            ?.let { audio[it.toInt()] }
            ?.let { params.setOverrideForType(TrackSelectionOverride(it.group.mediaTrackGroup, it.index)) }
        val sub = pick.text?.let { text[it.toInt()] }
        params.setTrackTypeDisabled(C.TRACK_TYPE_TEXT, sub == null)
        sub?.let { params.setOverrideForType(TrackSelectionOverride(it.group.mediaTrackGroup, it.index)) }
        exo.trackSelectionParameters = params.build()
    }

    fun select(type: Int, choice: TrackChoice?) {
        manualTracks = true
        val track = choice?.info()
        if (type == C.TRACK_TYPE_TEXT) rememberSubtitle(track) else track?.let(::rememberAudio)
        val params = exo.trackSelectionParameters.buildUpon()
        if (choice == null) {
            params.setTrackTypeDisabled(type, true)
        } else {
            params
                .setTrackTypeDisabled(type, false)
                .setOverrideForType(TrackSelectionOverride(choice.group.mediaTrackGroup, choice.index))
        }
        exo.trackSelectionParameters = params.build()
    }

    fun textDisabled() = C.TRACK_TYPE_TEXT in exo.trackSelectionParameters.disabledTrackTypes

    fun fileInfo(): List<Pair<String, String>> {
        val p = playback ?: return emptyList()
        val v = exo.videoFormat
        val a = exo.audioFormat
        val color =
            v?.colorInfo?.let {
                when (it.colorTransfer) {
                    C.COLOR_TRANSFER_ST2084 -> "HDR10 (PQ)"
                    C.COLOR_TRANSFER_HLG -> "HLG"
                    else -> "SDR"
                }
            } ?: ""
        val rows =
            listOf(
                "Playback" to if (p.transcodeSession != null) "Transcode · ${p.transcodeLabel}" else "Direct play",
                "File" to p.file,
                "Container" to
                    join(p.container.uppercase(), if (p.bitrateKbps > 0uL) fmtBitrate(p.bitrateKbps) else ""),
                "Video" to
                    join(
                        codecName(v?.sampleMimeType),
                        v?.takeIf { it.width > 0 }?.let { "${it.width}×${it.height}" } ?: "",
                        v?.frameRate
                            ?.takeIf { it > 0 }
                            ?.let { "${"%.3f".format(it).trimEnd('0').trimEnd('.', ',')} fps" } ?: "",
                        v?.bitrate?.takeIf { it > 0 }?.let { fmtBitrate((it / 1000).toULong()) } ?: "",
                    ),
                "Color" to color,
                "Decoder" to videoDecoder,
                "Audio" to
                    join(
                        codecName(a?.sampleMimeType),
                        channels(a?.channelCount ?: 0),
                        a?.sampleRate?.takeIf { it > 0 }?.let { "${it / 1000.0} kHz" } ?: "",
                    ),
                "Subtitles" to
                    tracks(C.TRACK_TYPE_TEXT).let { subs ->
                        subs.firstOrNull { it.selected }?.let { join(it.label, it.detail) }
                            ?: if (subs.isEmpty()) "" else "Off"
                    },
            )
        return rows.filter { it.second.isNotEmpty() }
    }

    override fun onStart() {
        super.onStart()
        session =
            MediaSession.Builder(this, sessionPlayer)
                .setId(UUID.randomUUID().toString())
                .setPeriodicPositionUpdateEnabled(false)
                .build()
        val b = Watch.item ?: return
        val p = playback ?: return
        if (p.server != b.server || p.key != b.key) watch(b)
    }

    override fun onPause() {
        super.onPause()
        if (isFinishing) playback?.takeIf { it !== ended }?.let { end(it) }
    }

    override fun onStop() {
        super.onStop()
        session?.release()
        session = null
        feedWatch()
        exo.pause()
    }

    override fun onDestroy() {
        if (Watch.player === this) Watch.player = null
        playback?.takeIf { it !== ended }?.let { end(it) }
        if (::exo.isInitialized) exo.release()
        ass.release()
        super.onDestroy()
    }

    private fun end(p: Playback, release: Boolean = false): Job {
        ended = p
        val time = exo.currentPosition.coerceAtLeast(0).toULong()
        val session = p.transcodeSession
        return background
            .launch(reports) {
                if (release && session != null) {
                    core.releaseTranscode(p.server, p.key, time, p.durationMs, session)
                } else {
                    core.report(p.server, p.key, PlayState.STOPPED, time, p.durationMs, session)
                    session?.let { core.stopTranscode(p.server, it) }
                }
            }
            .also { stopReport = it }
    }

    private fun playState() =
        when {
            !exo.playWhenReady || exo.playbackState == Player.STATE_ENDED -> PlayState.PAUSED
            exo.playbackState == Player.STATE_READY -> PlayState.PLAYING
            else -> PlayState.BUFFERING
        }

    private fun reportChange() {
        val state = playState()
        if (state != reported) report(state)
    }

    private fun report(state: PlayState) {
        val p = playback ?: return
        if (p === ended) return
        val time = exo.currentPosition.coerceAtLeast(0).toULong()
        reported = state
        lastReport =
            lifecycleScope.launch {
                val terminated =
                    withContext(reports) { core.report(p.server, p.key, state, time, p.durationMs, p.transcodeSession) }
                        ?: return@launch
                if (playback !== p || ended === p) return@launch
                Messages.notice("Playback stopped", terminated)
                finish()
            }
    }

    private fun mediaItem(p: Playback): MediaItem {
        val subtitles =
            p.subtitles.mapNotNull { s ->
                val mime = subtitleMime(s.codec) ?: return@mapNotNull null
                MediaItem.SubtitleConfiguration.Builder(s.url.toUri())
                    .setId("$SUBTITLE_TAG${s.stream}")
                    .setMimeType(mime)
                    .setLanguage(s.language)
                    .setLabel(s.title)
                    .setSelectionFlags(if (s.forced) C.SELECTION_FLAG_FORCED else 0)
                    .build()
            }
        return MediaItem.Builder()
            .setUri(p.url)
            .apply { if (p.transcodeSession != null) setMimeType(MimeTypes.APPLICATION_M3U8) }
            .setSubtitleConfigurations(subtitles)
            .setMediaMetadata(MediaMetadata.Builder().setTitle(p.title).setSubtitle(p.subtitle).build())
            .build()
    }

    companion object {
        private const val EXTRA_SERVER = "server"
        private const val EXTRA_KEY = "key"
        private const val EXTRA_FROM_START = "fromStart"
        private const val EXTRA_VERSION = "version"

        fun intent(context: Context, server: String, key: String, fromStart: Boolean = false, version: Int = 0) =
            Intent(context, PlayerActivity::class.java)
                .putExtra(EXTRA_SERVER, server)
                .putExtra(EXTRA_KEY, key)
                .putExtra(EXTRA_FROM_START, fromStart)
                .putExtra(EXTRA_VERSION, version)
    }
}

fun subtitleMime(codec: String): String? =
    when (codec.lowercase()) {
        "srt",
        "subrip" -> MimeTypes.APPLICATION_SUBRIP
        "ass",
        "ssa" -> MimeTypes.TEXT_SSA
        "vtt",
        "webvtt" -> MimeTypes.TEXT_VTT
        else -> null
    }

private fun join(vararg parts: String) = parts.filter { it.isNotEmpty() }.joinToString(" · ")

private fun channels(n: Int) = n.takeIf { it > 0 }?.let { channelLayout(it.toUInt()) }.orEmpty()

private fun codecName(mime: String?): String =
    when (mime?.substringAfter('/')?.lowercase()) {
        null,
        "" -> ""
        "avc" -> "H.264"
        "hevc" -> "HEVC"
        "dolby-vision" -> "Dolby Vision"
        "x-vnd.on2.vp9" -> "VP9"
        "av01" -> "AV1"
        "mp4a-latm" -> "AAC"
        "ac3" -> "AC3"
        "eac3" -> "EAC3"
        "eac3-joc" -> "EAC3 Atmos"
        "true-hd" -> "TrueHD"
        "vnd.dts",
        "vnd.dts.hd" -> "DTS"
        "opus" -> "Opus"
        "flac" -> "FLAC"
        "x-subrip" -> "SRT"
        "x-ssa" -> "ASS"
        "vtt" -> "WebVTT"
        "x-quicktime-tx3g" -> "TX3G"
        "pgs" -> "PGS"
        else -> mime.substringAfter('/').removePrefix("x-").uppercase()
    }
