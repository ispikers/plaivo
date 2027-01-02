@file:OptIn(UnstableApi::class)

package xyz.spikers.plaivo

import android.text.format.DateFormat
import androidx.activity.compose.BackHandler
import androidx.annotation.OptIn
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.CaptionStyleCompat
import androidx.media3.ui.PlayerView
import androidx.media3.ui.SubtitleView
import androidx.media3.ui.compose.state.rememberPlaybackSpeedState
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import com.nuvio.tv.libass.media.widget.AssSubtitleSurfaceView
import java.util.Date
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.sign
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import uniffi.plaivo_ffi.Card as MediaCard
import uniffi.plaivo_ffi.Settings
import uniffi.plaivo_ffi.SkipMarker
import uniffi.plaivo_ffi.SkipMode
import uniffi.plaivo_ffi.WatchConnection
import uniffi.plaivo_ffi.autoSkipNoticeShown
import uniffi.plaivo_ffi.qualityLabel
import uniffi.plaivo_ffi.skipButtonShown
import uniffi.plaivo_ffi.speedLabel

private val CONTROLS_FOR = 3.seconds
private const val HOLD_EVERY = 5
private val HINT = 1200.milliseconds
private const val HOLD_SPEED = 2f
private const val SLEEP_WARNING_S = 30
const val MINUTE_MS = 60_000L
private const val ENDS_DRIFT_MS = 2_000L

private enum class Panel(val title: String, val parent: Panel? = null) {
    Settings("Playback settings"),
    Quality("Quality", Settings),
    Speed("Playback Speed", Settings),
    Sleep("Sleep Timer", Settings),
    Info("File Info", Settings),
    Tracks("Audio & subtitles"),
    SubtitleSearch("Search subtitles", Tracks),
    SubtitleLanguage("Language", SubtitleSearch),
    Queue("Queue");

    fun isWithin(other: Panel): Boolean = this == other || parent?.isWithin(other) == true
}

private enum class Target {
    Play,
    Timeline,
}

private val white = Color.White
private val topShade = Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.75f), Color.Transparent))
private val bottomShade = Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.75f)))

@Composable
fun PlayerScreen(player: PlayerActivity) {
    val exo = player.exo
    val p = player.playback
    var position by remember { mutableLongStateOf(0L) }
    var buffered by remember { mutableLongStateOf(0L) }
    var duration by remember { mutableLongStateOf(0L) }
    var paused by remember { mutableStateOf(false) }
    var ends by remember { mutableLongStateOf(0L) }
    var controls by remember { mutableStateOf(true) }
    var lastInput by remember { mutableLongStateOf(0L) }
    var panel by remember { mutableStateOf<Panel?>(null) }
    var from by remember { mutableStateOf<Panel?>(null) }
    var target by remember { mutableStateOf<Target?>(Target.Play) }
    var stranded by remember { mutableStateOf(false) }
    var swallow by remember { mutableStateOf<Key?>(null) }
    var hint by remember { mutableStateOf<Pair<Glyph, String>?>(null) }
    var held by remember { mutableStateOf(false) }
    val speedState = rememberPlaybackSpeedState(exo)
    var upNext by remember { mutableStateOf<Int?>(null) }
    var sleepIn by remember { mutableStateOf<Int?>(null) }
    var scrub by remember { mutableStateOf<Float?>(null) }
    var cue by remember { mutableLongStateOf(0L) }
    val touch = LocalTouch.current
    val small = player.prefs.seekSmall.toLong() * 1000
    val large = player.prefs.seekLarge.toLong() * 1000
    val root = remember { FocusRequester() }
    val playButton = remember { FocusRequester() }
    val timeline = remember { FocusRequester() }
    val room = Watch.state?.takeIf { Watch.inRoom }

    LaunchedEffect(Unit) {
        player.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                position = exo.currentPosition.coerceAtLeast(0)
                buffered = exo.bufferedPosition.coerceAtLeast(0)
                duration = exo.duration.takeIf { it > 0 } ?: (player.playback?.durationMs?.toLong() ?: 0L)
                paused = !exo.playWhenReady
                val endsAt = System.currentTimeMillis() + ((duration - position) / player.speed).toLong()
                if (abs(endsAt - ends) > ENDS_DRIFT_MS) ends = endsAt
                player.feedWatch()
                val sleepLeft = SleepTimer.leftMs()
                if (sleepLeft != null && sleepLeft <= 0) {
                    if (!paused) return@repeatOnLifecycle player.sleep()
                    SleepTimer.mode = null
                }
                sleepIn = sleepLeft?.let { ceil(it / 1000.0).toInt() }?.takeIf { !paused && it in 1..SLEEP_WARNING_S }
                when {
                    scrub != null -> upNext = null
                    !paused -> {
                        player.autoSkip(position)?.let { hint = Glyph.FastForward to it }
                        val left = player.upNextIn(position, duration)
                        upNext = left?.let { ceil(it).toInt().coerceAtLeast(0) }
                        if (left != null && left <= 0.0) player.playNext()
                    }
                    player.upNextCancelled -> upNext = null
                }
                delay(250.milliseconds)
            }
        }
    }
    val skipState = remember {
        derivedStateOf {
            player.playback
                ?.markers
                ?.withIndex()
                ?.firstNotNullOfOrNull { (i, m) ->
                    val pending = player.autoPending(i, m)
                    Triple(i, m, pending).takeIf { m.shown(position, pending) }
                }
                ?.takeIf { upNext == null && sleepIn == null }
        }
    }
    val skip = skipState.value?.second
    val skipPending = skipState.value?.third == true
    val skipNow: () -> Unit = {
        skipState.value?.let { (i, m, _) ->
            player.cancelAutoSkip(i)
            player.seekTo(m.endMs.toLong())
        }
    }
    val skipCancel: () -> Unit = { skipState.value?.let { (i, _, _) -> player.cancelAutoSkip(i) } }
    val skipIn by remember {
        derivedStateOf {
            skipState.value
                ?.takeIf { it.third }
                ?.let { ceil((it.second.autoAtMs.toLong() - position) / 1000.0).toInt().coerceAtLeast(0) }
        }
    }
    fun shownMs() = scrub?.let { (it * duration).toLong() } ?: position
    val elapsedS by remember { derivedStateOf { shownMs() / 1000 } }
    val remainingS by remember { derivedStateOf { (duration - shownMs()).coerceAtLeast(0) / 1000 } }
    val scrubbing by remember { derivedStateOf { scrub != null } }
    val hideable = !paused && panel == null && !scrubbing
    LaunchedEffect(controls, hideable) {
        if (!controls || !hideable) return@LaunchedEffect
        snapshotFlow { lastInput }
            .collectLatest {
                delay(CONTROLS_FOR)
                controls = false
                root.requestFocus()
            }
    }
    LaunchedEffect(hint) {
        if (hint != null) {
            delay(HINT)
            hint = null
        }
    }
    LaunchedEffect(controls, p?.key) { scrub = null }
    val sleepWarning = sleepIn != null
    fun showPanel(next: Panel?) {
        from = panel
        panel = next
    }
    fun closePanel() {
        showPanel(null)
        target = Target.Play
    }
    LaunchedEffect(p) { if (panel?.isWithin(Panel.SubtitleSearch) == true) closePanel() }
    LaunchedEffect(sleepWarning) {
        if (sleepWarning && (panel != null || controls)) {
            showPanel(null)
            controls = false
            root.requestFocus()
        }
    }
    LaunchedEffect(cue) {
        if (cue != 0L) {
            delay(HINT)
            cue = 0L
        }
    }
    fun show(focus: Target) {
        controls = true
        target = focus
    }
    fun back() {
        val current = panel
        when {
            current != null -> {
                showPanel(current.parent)
                if (current.parent == null) target = Target.Play
            }
            sleepIn != null -> SleepTimer.restart()
            upNext != null && !controls -> player.cancelUpNext()
            skipPending && !controls -> skipCancel()
            controls && !paused -> {
                controls = false
                root.requestFocus()
            }
            else -> player.finish()
        }
    }
    BackHandler(onBack = ::back)

    val density = LocalDensity.current
    val direction = LocalLayoutDirection.current
    val notch = WindowInsets.displayCutout
    val cutout = with(density) { maxOf(notch.getLeft(density, direction), notch.getRight(density, direction)).toDp() }
    Box(
        Modifier.fillMaxSize()
            .background(Color.Black)
            .then(
                if (touch)
                    Modifier.pointerInput(Unit) {
                        awaitPointerEventScope {
                            while (true) {
                                val e = awaitPointerEvent(PointerEventPass.Initial)
                                if (e.type == PointerEventType.Release) {
                                    lastInput = System.nanoTime()
                                    if (sleepIn != null) SleepTimer.restart()
                                }
                            }
                        }
                    }
                else Modifier
            )
            .onPreviewKeyEvent { e ->
                lastInput = System.nanoTime()
                if (e.type == KeyEventType.KeyUp) {
                    if (swallow == e.key) {
                        swallow = null
                        return@onPreviewKeyEvent true
                    }
                    return@onPreviewKeyEvent false
                }
                if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                if (sleepIn != null) {
                    SleepTimer.restart()
                    swallow = e.key
                    return@onPreviewKeyEvent true
                }
                when (e.key) {
                    // Compose turns an unhandled Back into a focus exit, which would eat it before BackHandler
                    Key.Back -> {
                        if (isFirstPress(e)) back()
                        swallow = e.key
                        return@onPreviewKeyEvent true
                    }
                    Key.MediaPlayPause,
                    Key.MediaPlay,
                    Key.MediaPause -> {
                        if (isFirstPress(e)) {
                            if (e.key == Key.MediaPlayPause) player.togglePause()
                            else player.setPlaying(e.key == Key.MediaPlay)
                            show(Target.Play)
                        }
                        return@onPreviewKeyEvent true
                    }
                    Key.MediaFastForward -> {
                        player.seekBy(large)
                        return@onPreviewKeyEvent true
                    }
                    Key.MediaRewind -> {
                        player.seekBy(-large)
                        return@onPreviewKeyEvent true
                    }
                    Key.MediaNext -> {
                        if (isFirstPress(e)) player.playNeighbor(1)
                        return@onPreviewKeyEvent true
                    }
                    Key.MediaPrevious -> {
                        if (isFirstPress(e)) player.playNeighbor(-1)
                        return@onPreviewKeyEvent true
                    }
                }
                if (controls) return@onPreviewKeyEvent false
                swallow = e.key
                val step = seekStep(e, small, large)
                when (e.key) {
                    Key.DirectionCenter,
                    Key.Enter,
                    Key.NumPadEnter ->
                        if (isFirstPress(e))
                            when {
                                upNext != null -> player.playNext()
                                skip != null -> skipNow()
                                else -> {
                                    player.togglePause()
                                    show(Target.Play)
                                }
                            }
                    Key.DirectionLeft -> {
                        if (step != 0L) player.seekBy(-step)
                        show(Target.Timeline)
                    }
                    Key.DirectionRight -> {
                        if (step != 0L) player.seekBy(step)
                        show(Target.Timeline)
                    }
                    Key.DirectionUp,
                    Key.DirectionDown -> show(Target.Play)
                    else -> {
                        swallow = null
                        return@onPreviewKeyEvent false
                    }
                }
                true
            }
            .onFocusChanged { stranded = it.isFocused }
            .focusRequester(root)
            .focusable()
    ) {
        var assSurface by remember { mutableStateOf<AssSubtitleSurfaceView?>(null) }
        LaunchedEffect(player.tracksVersion) { assSurface?.invalidateSubtitles() }
        AndroidView(
            factory = { ctx ->
                PlayerView(ctx).apply {
                    useController = false
                    isFocusable = false
                    setShowBuffering(PlayerView.SHOW_BUFFERING_WHEN_PLAYING)
                    setKeepContentOnPlayerReset(true)
                    subtitleView?.let { styleSubtitles(it, player.prefs) }
                    assSurface = addAssSurface(player.ass)
                    this.player = exo
                }
            },
            update = { it.resizeMode = player.scale.resize },
            modifier = Modifier.fillMaxSize().then(if (!paused || room != null) Modifier.keepScreenOn() else Modifier),
        )

        if (touch)
            Box(
                Modifier.fillMaxSize().pointerInput(small) {
                    fun toggle() {
                        if (panel != null) showPanel(null) else controls = !controls
                    }
                    detectTapGestures(
                        onPress = {
                            try {
                                tryAwaitRelease()
                            } finally {
                                if (held) {
                                    held = false
                                    speedState.restoreOverriddenSpeed()
                                }
                            }
                        },
                        onLongPress = {
                            if (!player.watching()) {
                                held = true
                                speedState.temporarilyOverrideSpeedWith(HOLD_SPEED)
                            }
                        },
                        onTap = { toggle() },
                        onDoubleTap = { o ->
                            val side =
                                when {
                                    o.x < size.width / 3f -> -1
                                    o.x > size.width * 2 / 3f -> 1
                                    else -> 0
                                }
                            if (side == 0 || panel != null) return@detectTapGestures toggle()
                            val step = side * small
                            player.seekBy(step)
                            if (duration > 0) position = (position + step).coerceIn(0, duration)
                            cue = if (cue.sign == side) cue + step else step
                        },
                    )
                }
            )

        AnimatedVisibility(controls, enter = fadeIn(), exit = fadeOut()) {
            if (!touch)
                LaunchedEffect(controls, target, stranded) {
                    if (!controls || (target == null && !stranded)) return@LaunchedEffect
                    if (target == Target.Timeline) timeline.requestFocus() else playButton.requestFocus()
                    target = null
                }
            Box(Modifier.fillMaxSize()) {
                if (touch) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.3f)))
                Box(Modifier.fillMaxWidth().height(140.dp).background(topShade))
                Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(220.dp).background(bottomShade))
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = cutout).padding(horizontal = 40.dp, vertical = 24.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(
                            p?.title ?: "",
                            fontSize = 18.sp,
                            fontWeight = FontWeight.Bold,
                            color = white,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        p?.subtitle
                            ?.takeIf { it.isNotEmpty() }
                            ?.let {
                                Text(
                                    it,
                                    fontSize = 14.sp,
                                    color = white.copy(alpha = 0.7f),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                    }
                    room?.let { WatchPill(it, Modifier.padding(end = 16.dp)) }
                    Text(rememberClockText(), fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = white)
                }
                val episodic = player.queueIndex() >= 0
                val prev = player.neighbor(-1)
                val next = player.neighbor(1)
                val playPrev: () -> Unit = { prev?.let { player.play(it.server, it.key) } }
                val playNext: () -> Unit = { next?.let { player.play(it.server, it.key) } }
                if (touch)
                    Row(
                        Modifier.align(Alignment.Center),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(40.dp),
                    ) {
                        if (episodic)
                            Control(
                                Glyph.SkipPrevious,
                                "Previous episode",
                                size = 60.dp,
                                icon = 34.dp,
                                enabled = prev != null,
                                onClick = playPrev,
                            )
                        Control(
                            if (paused) Glyph.Play else Glyph.Pause,
                            if (paused) "Play" else "Pause",
                            size = 76.dp,
                            icon = 46.dp,
                        ) {
                            player.togglePause()
                        }
                        if (episodic)
                            Control(
                                Glyph.SkipNext,
                                "Next episode",
                                size = 60.dp,
                                icon = 34.dp,
                                enabled = next != null,
                                onClick = playNext,
                            )
                    }
                Column(
                    Modifier.align(Alignment.BottomCenter)
                        .fillMaxWidth()
                        .padding(horizontal = cutout)
                        .padding(start = 40.dp, end = 40.dp, bottom = 20.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        TimeText({ fmtTime(elapsedS) }, Modifier.widthIn(min = 48.dp))
                        if (touch)
                            Scrubber(
                                { scrub ?: frac(position, duration) },
                                { frac(buffered, duration) },
                                enabled = duration > 0,
                                modifier = Modifier.weight(1f),
                                onScrub = { if (controls) scrub = it },
                                onDone = {
                                    scrub?.let {
                                        position = (it * duration).toLong()
                                        player.jumpTo(position)
                                    }
                                    scrub = null
                                },
                            )
                        else
                            Timeline(
                                { position },
                                { buffered },
                                duration,
                                small,
                                large,
                                Modifier.weight(1f).focusRequester(timeline),
                                onSeek = {
                                    player.seekBy(it)
                                    position = (position + it).coerceIn(0, duration)
                                },
                                onToggle = player::togglePause,
                            )
                        TimeText({ "-${fmtTime(remainingS)}" }, Modifier.widthIn(min = 52.dp))
                    }
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        if (!touch) {
                            if (episodic)
                                Control(
                                    Glyph.SkipPrevious,
                                    "Previous episode",
                                    enabled = prev != null,
                                    onClick = playPrev,
                                )
                            Control(Glyph.Replay, "Back ${small / 1000} seconds", badge = "${small / 1000}") {
                                player.seekBy(-small)
                            }
                            Control(
                                if (paused) Glyph.Play else Glyph.Pause,
                                if (paused) "Play" else "Pause",
                                size = 52.dp,
                                icon = 30.dp,
                                modifier = Modifier.focusRequester(playButton),
                            ) {
                                player.togglePause()
                            }
                            Control(Glyph.Forward, "Forward ${small / 1000} seconds", badge = "${small / 1000}") {
                                player.seekBy(small)
                            }
                            if (episodic)
                                Control(Glyph.SkipNext, "Next episode", enabled = next != null, onClick = playNext)
                        }
                        Control(Glyph.Stop, "Stop") { player.finish() }
                        EndsAt({ ends }, duration > 0, Modifier.weight(1f).padding(start = 12.dp))
                        Control(Glyph.Tune, Panel.Settings.title, selected = panel?.isWithin(Panel.Settings) == true) {
                            showPanel(if (panel == Panel.Settings) null else Panel.Settings)
                        }
                        Control(Glyph.Subtitles, Panel.Tracks.title, selected = panel?.isWithin(Panel.Tracks) == true) {
                            showPanel(if (panel == Panel.Tracks) null else Panel.Tracks)
                        }
                        if (episodic)
                            Control(Glyph.Queue, Panel.Queue.title, selected = panel == Panel.Queue) {
                                showPanel(if (panel == Panel.Queue) null else Panel.Queue)
                            }
                        Control(player.scale.glyph, "Video scale: ${player.scale.label}") {
                            val s = player.cycleScale()
                            hint = s.glyph to s.label
                        }
                    }
                }
                panel?.let { shown ->
                    Box(
                        Modifier.align(Alignment.BottomEnd)
                            .padding(horizontal = cutout)
                            .padding(end = 40.dp, bottom = 128.dp, top = if (touch) 24.dp else 0.dp)
                    ) {
                        key(shown) { PanelView(shown, from, player, onOpen = ::showPanel, onClose = ::closePanel) }
                    }
                }
            }
        }

        if (!controls && room != null && (room.status.isNotEmpty() || room.connection != WatchConnection.CONNECTED)) {
            WatchPill(
                room,
                Modifier.align(Alignment.TopEnd).padding(horizontal = cutout).padding(top = 24.dp, end = 40.dp),
            )
        }

        val corner =
            if (touch && controls)
                Modifier.align(Alignment.TopEnd).padding(horizontal = cutout).padding(top = 72.dp, end = 40.dp)
            else
                Modifier.align(Alignment.BottomEnd)
                    .padding(horizontal = cutout)
                    .padding(end = 40.dp, bottom = if (controls) 128.dp else 40.dp)
        if (skip != null && skipPending && panel == null) {
            Countdown(
                null,
                "${skip.skippingLabel} in ${skipIn ?: 0}s",
                "Jumps to ${fmtTime(skip.endMs.toLong() / 1000)}",
                "Skip now",
                Glyph.FastForward,
                skipNow,
                skipCancel,
                corner,
            )
        } else if (skip != null && panel == null) {
            val source = remember { MutableInteractionSource() }
            FocusSurface(
                skipNow,
                corner.tap(touch, source, onClick = skipNow),
                CircleShape,
                Palette.text,
                Palette.bg,
                Palette.text,
                ring = white,
                ringInset = 3.dp,
                interactionSource = source,
            ) {
                Row(
                    Modifier.height(if (touch) 48.dp else 44.dp).padding(horizontal = 18.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    GlyphIcon(Glyph.FastForward, 20.dp, Palette.bg)
                    Text(skip.label, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = Palette.bg)
                }
            }
        }

        val next = player.neighbor(1)
        val left = upNext
        val sleepLeft = sleepIn
        if (sleepLeft != null && panel == null) {
            Countdown(
                null,
                if (room != null) "Leaving the party in ${sleepLeft}s" else "Sleeping in ${sleepLeft}s",
                "Still watching?",
                "Continue",
                Glyph.Check,
                SleepTimer::restart,
                player::sleep,
                corner,
                cancel = "Stop now",
                cancelGlyph = Glyph.Stop,
            )
        } else if (left != null && next != null && panel == null) {
            Countdown(
                next.image,
                "Up next in ${left}s",
                next.subtitle,
                "Play now",
                Glyph.Play,
                player::playNext,
                player::cancelUpNext,
                corner,
            )
        }

        if (cue != 0L)
            Row(
                Modifier.align(if (cue < 0) Alignment.CenterStart else Alignment.CenterEnd)
                    .padding(horizontal = cutout)
                    .padding(horizontal = 64.dp)
                    .background(Color.Black.copy(alpha = 0.7f), CircleShape)
                    .padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                GlyphIcon(if (cue < 0) Glyph.Replay else Glyph.Forward, 22.dp, white)
                Text("${abs(cue) / 1000}s", fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = white)
            }

        (if (held) Glyph.FastForward to speedLabel(HOLD_SPEED.toDouble()) else hint)?.let { (glyph, label) ->
            Row(
                Modifier.align(Alignment.TopCenter)
                    .padding(top = 32.dp)
                    .background(Color.Black.copy(alpha = 0.7f), RoundedCornerShape(12.dp))
                    .padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                GlyphIcon(glyph, 22.dp, white)
                Text(label, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = white)
            }
        }
    }
}

@Composable
private fun Control(
    glyph: Glyph,
    label: String,
    modifier: Modifier = Modifier,
    size: Dp = 44.dp,
    icon: Dp = 24.dp,
    badge: String? = null,
    enabled: Boolean = true,
    selected: Boolean = false,
    onClick: () -> Unit,
) {
    val touch = LocalTouch.current
    val source = remember { MutableInteractionSource() }
    FocusSurface(
        onClick,
        modifier
            .size(if (touch) size.coerceAtLeast(48.dp) else size)
            .alpha(if (enabled) 1f else 0.4f)
            .semantics { contentDescription = label }
            .tap(touch, source, enabled, onClick),
        CircleShape,
        if (selected) white.copy(alpha = 0.18f) else Color.Transparent,
        white,
        white.copy(alpha = 0.22f),
        ring = white,
        enabled = enabled,
        interactionSource = source,
    ) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            GlyphIcon(glyph, icon, white)
            if (badge != null)
                Text(
                    badge,
                    fontSize = 7.sp,
                    fontWeight = FontWeight.Bold,
                    color = white,
                    modifier = Modifier.padding(top = 3.dp),
                )
        }
    }
}

private fun isFirstPress(e: KeyEvent) = e.nativeKeyEvent.repeatCount == 0

private fun seekStep(e: KeyEvent, small: Long, large: Long): Long {
    val repeat = e.nativeKeyEvent.repeatCount
    return if (repeat == 0) small else if (repeat % HOLD_EVERY == 0) large else 0L
}

@Composable
private fun Countdown(
    image: String?,
    heading: String,
    title: String,
    action: String,
    glyph: Glyph,
    onAction: () -> Unit,
    onCancel: () -> Unit,
    modifier: Modifier,
    cancel: String = "Cancel",
    cancelGlyph: Glyph = Glyph.Close,
) {
    if (LocalTouch.current) {
        Row(
            modifier
                .widthIn(max = 360.dp)
                .background(Palette.surface.copy(alpha = 0.97f), RoundedCornerShape(12.dp))
                .padding(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f, fill = false).padding(horizontal = 8.dp)) {
                Text(heading, fontSize = 12.sp, color = Palette.muted)
                Text(
                    title,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = Palette.text,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            TapIcon(glyph, action, onAction)
            TapIcon(cancelGlyph, cancel, onCancel)
        }
        return
    }
    Row(
        modifier
            .widthIn(max = 440.dp)
            .background(Palette.surface.copy(alpha = 0.97f), RoundedCornerShape(12.dp))
            .padding(12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (image != null)
            AsyncImage(
                model = image,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.width(128.dp).height(72.dp).clip(RoundedCornerShape(6.dp)).background(Palette.bg),
            )
        Column(Modifier.weight(1f, fill = false)) {
            Text(heading, fontSize = 12.sp, color = Palette.muted)
            Text(
                title,
                fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold,
                color = Palette.text,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun Timeline(
    position: () -> Long,
    buffered: () -> Long,
    duration: Long,
    small: Long,
    large: Long,
    modifier: Modifier,
    onSeek: (Long) -> Unit,
    onToggle: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    Box(
        modifier
            .height(24.dp)
            .onFocusChanged { focused = it.isFocused }
            .onKeyEvent { e ->
                if (e.type != KeyEventType.KeyDown) return@onKeyEvent false
                val step = seekStep(e, small, large)
                when (e.key) {
                    Key.DirectionLeft -> {
                        if (step != 0L) onSeek(-step)
                        true
                    }
                    Key.DirectionRight -> {
                        if (step != 0L) onSeek(step)
                        true
                    }
                    Key.DirectionCenter,
                    Key.Enter,
                    Key.NumPadEnter -> {
                        if (isFirstPress(e)) onToggle()
                        true
                    }
                    else -> false
                }
            }
            .focusable(),
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.fillMaxWidth().height(24.dp)) {
            val played = frac(position(), duration)
            drawBar(if (focused) 6.dp.toPx() else 4.dp.toPx(), played, frac(buffered(), duration))
            drawCircle(
                white,
                radius = if (focused) 9.dp.toPx() else 6.dp.toPx(),
                center = Offset(size.width * played, size.height / 2),
            )
        }
    }
}

@kotlin.OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Scrubber(
    played: () -> Float,
    buffered: () -> Float,
    enabled: Boolean,
    modifier: Modifier,
    onScrub: (Float) -> Unit,
    onDone: () -> Unit,
) {
    val state = remember { SliderState(Snapshot.withoutReadObservation(played)) }
    val latest by rememberUpdatedState(played)
    LaunchedEffect(state) { snapshotFlow { latest() }.collect { state.value = it } }
    Slider(
        state = state,
        onValueChange = {
            state.value = it
            onScrub(it)
        },
        modifier = modifier.height(48.dp),
        enabled = enabled,
        onValueChangeFinished = onDone,
        thumb = { Box(Modifier.size(16.dp).background(white, CircleShape)) },
        track = { Canvas(Modifier.fillMaxWidth().height(24.dp)) { drawBar(4.dp.toPx(), played(), buffered()) } },
    )
}

@Composable
private fun TimeText(text: () -> String, modifier: Modifier) {
    Text(text(), fontSize = 13.sp, color = white, modifier = modifier)
}

@Composable
private fun EndsAt(ends: () -> Long, timed: Boolean, modifier: Modifier) {
    val context = LocalContext.current
    val format = remember(context) { DateFormat.getTimeFormat(context) }
    val at = ends()
    val endsText = remember(format, at) { format.format(Date(at)) }
    val sleeps =
        remember(format, SleepTimer.mode) {
            when (SleepTimer.mode) {
                is Sleep.After -> {
                    val wake = System.currentTimeMillis() + (SleepTimer.leftMs() ?: 0)
                    "Sleeps at ${format.format(Date(wake))}"
                }
                Sleep.EpisodeEnd -> "Sleeps after this episode"
                null -> null
            }
        }
    Text(
        listOfNotNull("Ends at $endsText".takeIf { timed }, sleeps).joinToString(" · "),
        fontSize = 13.sp,
        color = white.copy(alpha = 0.7f),
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

private fun frac(v: Long, duration: Long) = if (duration > 0) (v.toFloat() / duration).coerceIn(0f, 1f) else 0f

private fun DrawScope.drawBar(bar: Float, played: Float, buffered: Float) {
    val y = (size.height - bar) / 2
    val r = CornerRadius(bar / 2)
    drawRoundRect(white.copy(alpha = 0.2f), Offset(0f, y), Size(size.width, bar), r)
    drawRoundRect(white.copy(alpha = 0.4f), Offset(0f, y), Size(size.width * buffered, bar), r)
    drawRoundRect(white, Offset(0f, y), Size(size.width * played, bar), r)
}

@Composable
private fun TapIcon(glyph: Glyph, label: String, onClick: () -> Unit) {
    Box(
        Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button, onClick = onClick).semantics {
            contentDescription = label
        },
        contentAlignment = Alignment.Center,
    ) {
        GlyphIcon(glyph, 22.dp, Palette.text)
    }
}

private fun Modifier.tap(
    touch: Boolean,
    source: MutableInteractionSource?,
    enabled: Boolean = true,
    onClick: () -> Unit,
) = if (touch) clickable(source, null, enabled, onClick = onClick) else this

@Composable
private fun PanelView(
    panel: Panel,
    from: Panel?,
    player: PlayerActivity,
    onOpen: (Panel?) -> Unit,
    onClose: () -> Unit,
) {
    val touch = LocalTouch.current
    val initial = remember { InitialFocus() }
    val width =
        when (panel) {
            Panel.Tracks,
            Panel.SubtitleSearch -> 600.dp
            Panel.Queue -> 440.dp
            else -> 360.dp
        }
    Column(
        Modifier.width(width)
            .background(Palette.surface.copy(alpha = 0.97f), RoundedCornerShape(16.dp))
            // keeps taps on the panel's padding from reaching the video's tap-to-close layer
            .then(if (touch) Modifier.pointerInput(Unit) { detectTapGestures() } else Modifier)
            .padding(vertical = 10.dp)
    ) {
        val parent = panel.parent
        Row(
            Modifier.fillMaxWidth()
                .then(
                    if (touch && parent != null) Modifier.heightIn(min = 48.dp).tap(true, null) { onOpen(parent) }
                    else Modifier
                )
                .padding(horizontal = 18.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (panel.parent != null) GlyphIcon(Glyph.ChevronLeft, 20.dp, Palette.muted)
            Text(panel.title, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = Palette.text)
        }
        when (panel) {
            Panel.Settings -> {
                val opener = from?.takeIf { it.parent == Panel.Settings } ?: Panel.Quality
                @Composable
                fun Opens(target: Panel, glyph: Glyph, detail: String) =
                    PanelRow(
                        glyph,
                        target.title,
                        detail,
                        chevron = true,
                        modifier = Modifier.initialFocus(initial, target == opener),
                    ) {
                        onOpen(target)
                    }
                Opens(
                    Panel.Quality,
                    Glyph.HighQuality,
                    qualityLabel(player.quality.toUInt(), player.playback?.source?.ifEmpty { null }),
                )
                Opens(Panel.Speed, Glyph.Speed, speedLabel(player.speed.toDouble()))
                Opens(Panel.Sleep, Glyph.Schedule, SleepTimer.mode?.label ?: "Off")
                Opens(Panel.Info, Glyph.Info, "")
            }
            Panel.Quality -> {
                val selected = player.qualities.indexOfFirst { it.kbps.toInt() == player.quality }
                val list = rememberLazyListState(initialFirstVisibleItemIndex = selected.coerceAtLeast(0))
                LazyColumn(Modifier.heightIn(max = 420.dp), state = list) {
                    item {
                        PanelRow(
                            null,
                            "Original",
                            player.playback?.source.orEmpty(),
                            selected = selected < 0,
                            modifier = Modifier.initialFocus(initial, selected < 0),
                        ) {
                            player.changeQuality(0)
                            onOpen(Panel.Settings)
                        }
                    }
                    itemsIndexed(player.qualities) { i, q ->
                        PanelRow(
                            null,
                            q.label,
                            q.bitrate,
                            selected = i == selected,
                            modifier = Modifier.initialFocus(initial, i == selected),
                        ) {
                            player.changeQuality(q.kbps.toInt())
                            onOpen(Panel.Settings)
                        }
                    }
                }
            }
            Panel.Speed ->
                Column(if (touch) Modifier.verticalScroll(rememberScrollState()) else Modifier) {
                    player.speeds.forEach { s ->
                        PanelRow(
                            null,
                            speedLabel(s.toDouble()),
                            "",
                            selected = s == player.speed,
                            modifier = Modifier.initialFocus(initial, s == player.speed),
                        ) {
                            player.changeSpeed(s)
                            onOpen(Panel.Settings)
                        }
                    }
                }
            Panel.Sleep -> {
                val mode = SleepTimer.mode
                Column(if (touch) Modifier.verticalScroll(rememberScrollState()) else Modifier) {
                    @Composable
                    fun Option(label: String, selected: Boolean, pick: () -> Unit) =
                        PanelRow(
                            null,
                            label,
                            "",
                            selected = selected,
                            modifier = Modifier.initialFocus(initial, selected),
                        ) {
                            pick()
                            onOpen(Panel.Settings)
                        }
                    Option("Off", mode == null) { SleepTimer.mode = null }
                    if (mode == Sleep.EpisodeEnd || player.canStopAfterEpisode())
                        Option(Sleep.EpisodeEnd.label, mode == Sleep.EpisodeEnd) { SleepTimer.mode = Sleep.EpisodeEnd }
                    SLEEP_MINUTES.forEach { m ->
                        Option(fmtSleep(m), (mode as? Sleep.After)?.minutes == m) { SleepTimer.start(m) }
                    }
                }
            }
            Panel.Info -> {
                val rows = remember(player.tracksVersion, player.videoDecoder) { player.fileInfo() }
                Column(
                    Modifier.padding(horizontal = 18.dp, vertical = 8.dp)
                        .initialFocus(initial, true)
                        .focusable()
                        .then(if (touch) Modifier.verticalScroll(rememberScrollState()) else Modifier),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    rows.forEach { (k, v) ->
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text(k, fontSize = 13.sp, color = Palette.muted, modifier = Modifier.width(84.dp))
                            Text(v, fontSize = 13.sp, color = Palette.text)
                        }
                    }
                }
            }
            Panel.Tracks -> {
                val audio = remember(player.tracksVersion) { player.tracks(C.TRACK_TYPE_AUDIO) }
                val text = remember(player.tracksVersion) { player.tracks(C.TRACK_TYPE_TEXT) }
                val textOff = player.textDisabled() || text.none { it.selected }
                val sourceAudio = player.playback?.takeIf { it.transcodeAudio != null }
                val transcode = player.playback?.takeIf { it.transcodeSession != null }
                val showing = remember(player.tracksVersion, transcode) { player.currentSubtitle() }
                val playing = sourceAudio?.transcodeAudio?.toInt()
                val audioAt =
                    if (sourceAudio != null) playing ?: 0 else audio.indexOfFirst { it.selected }.coerceAtLeast(0)
                val audioList = rememberLazyListState(initialFirstVisibleItemIndex = audioAt)
                val searched = from == Panel.SubtitleSearch
                val searchAt = 2 + (transcode?.subtitleStreams?.size ?: text.size)
                val subtitleList = rememberLazyListState(initialFirstVisibleItemIndex = if (searched) searchAt else 0)
                Row(Modifier.heightIn(max = 380.dp)) {
                    LazyColumn(Modifier.weight(1f), state = audioList) {
                        item { ColumnTitle("Audio") }
                        if (sourceAudio != null) {
                            itemsIndexed(sourceAudio.audioStreams) { i, s ->
                                PanelRow(
                                    null,
                                    s.label,
                                    "",
                                    selected = i == playing,
                                    modifier = Modifier.initialFocus(initial, !searched && i == audioAt),
                                ) {
                                    player.selectSourceAudio(i)
                                }
                            }
                        } else {
                            if (audio.isEmpty()) item { PanelNote("No audio tracks") }
                            itemsIndexed(audio) { i, t ->
                                PanelRow(
                                    null,
                                    t.label,
                                    t.detail,
                                    selected = t.selected,
                                    modifier = Modifier.initialFocus(initial, !searched && i == audioAt),
                                ) {
                                    player.select(C.TRACK_TYPE_AUDIO, t)
                                }
                            }
                        }
                    }
                    LazyColumn(Modifier.weight(1f), state = subtitleList) {
                        item { ColumnTitle("Subtitles") }
                        if (transcode != null) {
                            item {
                                PanelRow(null, "Off", "", selected = showing == null) {
                                    player.selectSourceSubtitle(null)
                                }
                            }
                            itemsIndexed(transcode.subtitleStreams) { i, s ->
                                PanelRow(null, s.label, s.detail, selected = i == showing) {
                                    player.selectSourceSubtitle(i)
                                }
                            }
                        } else {
                            item {
                                PanelRow(null, "Off", "", selected = textOff) { player.select(C.TRACK_TYPE_TEXT, null) }
                            }
                            itemsIndexed(text) { _, t ->
                                PanelRow(null, t.label, t.detail, selected = t.selected && !textOff) {
                                    player.select(C.TRACK_TYPE_TEXT, t)
                                }
                            }
                        }
                        player.playback?.subtitleSearchLanguage?.let { language ->
                            item {
                                PanelRow(
                                    Glyph.Search,
                                    Panel.SubtitleSearch.title,
                                    "",
                                    chevron = true,
                                    modifier = Modifier.initialFocus(initial, searched),
                                ) {
                                    player.subtitleSearch.search(language)
                                    onOpen(Panel.SubtitleSearch)
                                }
                            }
                        }
                    }
                }
            }
            Panel.SubtitleSearch -> {
                val search = player.subtitleSearch
                LazyColumn(Modifier.height(400.dp)) {
                    item {
                        PanelRow(
                            null,
                            Panel.SubtitleLanguage.title,
                            search.languages.firstOrNull { it.code == search.language }?.name.orEmpty(),
                            chevron = true,
                            modifier = Modifier.initialFocus(initial, true),
                        ) {
                            onOpen(Panel.SubtitleLanguage)
                        }
                    }
                    when (val results = search.results) {
                        SubtitleResults.Searching -> item { PanelNote("Searching…") }
                        is SubtitleResults.Failed -> item { PanelNote("Search failed: ${results.message}") }
                        is SubtitleResults.Found -> {
                            if (results.subtitles.isEmpty()) item { PanelNote("No subtitles found for this language.") }
                            items(results.subtitles) { s ->
                                PanelRow(
                                    null,
                                    s.label,
                                    s.detail,
                                    trailing = {
                                        when {
                                            search.isDownloading(s.result) ->
                                                Text("Downloading…", fontSize = 12.sp, color = Palette.muted)
                                            search.isDownloaded(s.result) ->
                                                GlyphIcon(Glyph.DownloadDone, 20.dp, Palette.text)
                                            else -> GlyphIcon(Glyph.Download, 20.dp, Palette.muted)
                                        }
                                    },
                                ) {
                                    search.pick(s.result, onShown = onClose)
                                }
                            }
                        }
                    }
                }
            }
            Panel.SubtitleLanguage -> {
                val search = player.subtitleSearch
                val current = search.languages.indexOfFirst { it.code == search.language }.coerceAtLeast(0)
                val list = rememberLazyListState(initialFirstVisibleItemIndex = current)
                LazyColumn(Modifier.heightIn(max = 420.dp), state = list) {
                    itemsIndexed(search.languages, key = { _, l -> l.code }) { i, l ->
                        PanelRow(
                            null,
                            l.name,
                            "",
                            selected = i == current,
                            modifier = Modifier.initialFocus(initial, i == current),
                        ) {
                            search.search(l.code)
                            onOpen(Panel.SubtitleSearch)
                        }
                    }
                }
            }
            Panel.Queue -> {
                val current = player.queueIndex().coerceAtLeast(0)
                val list = rememberLazyListState(initialFirstVisibleItemIndex = (current - 1).coerceAtLeast(0))
                LazyColumn(Modifier.heightIn(max = 420.dp), state = list) {
                    itemsIndexed(player.queue, key = { _, c -> c.key }) { i, card ->
                        QueueRow(
                            card,
                            playing = i == current,
                            modifier = Modifier.initialFocus(initial, i == current),
                        ) {
                            if (i != current) player.play(card.server, card.key)
                            onClose()
                        }
                    }
                }
            }
        }
    }
}

private fun SkipMarker.shown(positionMs: Long, pending: Boolean): Boolean {
    val position = positionMs.toULong()
    return if (pending) autoSkipNoticeShown(position, noticeAtMs, autoAtMs, endMs)
    else mode != SkipMode.OFF && skipButtonShown(position, startMs, endMs)
}

private class InitialFocus {
    var pending = true
}

@Composable
private fun Modifier.initialFocus(initial: InitialFocus, take: Boolean): Modifier {
    if (!take || !initial.pending || LocalTouch.current) return this
    val requester = remember { FocusRequester() }
    LaunchedEffect(requester) { if (requester.requestFocus()) initial.pending = false }
    return focusRequester(requester)
}

@Composable
private fun ColumnTitle(text: String) {
    Text(
        text.uppercase(),
        fontSize = 11.sp,
        fontWeight = FontWeight.SemiBold,
        color = Palette.muted,
        modifier = Modifier.padding(start = 18.dp, top = 6.dp, bottom = 4.dp),
    )
}

@Composable
private fun PanelNote(text: String) {
    Text(
        text,
        fontSize = 13.sp,
        color = Palette.muted,
        modifier = Modifier.padding(horizontal = 18.dp, vertical = 8.dp),
    )
}

@Composable
private fun PanelRow(
    glyph: Glyph?,
    label: String,
    detail: String,
    modifier: Modifier = Modifier,
    selected: Boolean = false,
    chevron: Boolean = false,
    trailing: @Composable () -> Unit = {},
    onClick: () -> Unit,
) {
    val touch = LocalTouch.current
    val source = remember { MutableInteractionSource() }
    FocusSurface(
        onClick,
        modifier.fillMaxWidth().padding(horizontal = 8.dp).tap(touch, source, onClick = onClick),
        RoundedCornerShape(10.dp),
        Color.Transparent,
        Palette.text,
        Palette.tint(0.12f),
        ring = null,
        interactionSource = source,
    ) {
        Row(
            Modifier.fillMaxWidth()
                .heightIn(min = if (touch) 48.dp else 44.dp)
                .padding(horizontal = 10.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (glyph != null) GlyphIcon(glyph, 20.dp, Palette.muted)
            Column(Modifier.weight(1f)) {
                Text(label, fontSize = 14.sp, color = Palette.text, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (detail.isNotEmpty() && !chevron)
                    Text(
                        detail,
                        fontSize = 12.sp,
                        color = Palette.muted,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
            }
            if (chevron && detail.isNotEmpty()) Text(detail, fontSize = 13.sp, color = Palette.muted)
            if (chevron) GlyphIcon(Glyph.ChevronRight, 18.dp, Palette.muted)
            if (selected) GlyphIcon(Glyph.Check, 20.dp, Palette.text)
            trailing()
        }
    }
}

@Composable
private fun QueueRow(card: MediaCard, playing: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val source = remember { MutableInteractionSource() }
    FocusSurface(
        onClick,
        modifier.fillMaxWidth().padding(horizontal = 8.dp).tap(LocalTouch.current, source, onClick = onClick),
        RoundedCornerShape(10.dp),
        if (playing) Palette.tint(0.08f) else Color.Transparent,
        Palette.text,
        Palette.tint(0.12f),
        ring = null,
        interactionSource = source,
    ) {
        Row(
            Modifier.fillMaxWidth().padding(8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(Modifier.width(112.dp).height(63.dp).background(Palette.bg, RoundedCornerShape(6.dp))) {
                AsyncImage(
                    model = card.image,
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize().clip(RoundedCornerShape(6.dp)),
                )
                if (playing) {
                    Box(
                        Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.5f), RoundedCornerShape(6.dp)),
                        contentAlignment = Alignment.Center,
                    ) {
                        GlyphIcon(Glyph.Play, 24.dp, white)
                    }
                } else if (card.watched) {
                    Box(
                        Modifier.align(Alignment.TopEnd)
                            .padding(3.dp)
                            .size(18.dp)
                            .background(Palette.text, CircleShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        GlyphIcon(Glyph.Check, 12.dp, Palette.bg)
                    }
                }
                if (card.progress > 0f && !card.watched && !playing) {
                    Box(
                        Modifier.align(Alignment.BottomCenter)
                            .padding(6.dp)
                            .fillMaxWidth()
                            .height(3.dp)
                            .background(Palette.surface, CircleShape)
                    ) {
                        Box(Modifier.fillMaxWidth(card.progress).height(3.dp).background(Palette.text, CircleShape))
                    }
                }
            }
            Text(
                card.subtitle,
                fontSize = 13.sp,
                color = Palette.text,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
        }
    }
}

private fun fmtTime(s: Long): String {
    val (h, m, sec) = Triple(s / 3600, s % 3600 / 60, s % 60)
    return if (h > 0) "%d:%02d:%02d".format(h, m, sec) else "%d:%02d".format(m, sec)
}

private fun styleSubtitles(view: SubtitleView, s: Settings) {
    val style = s.subtitleStyle
    val back = android.graphics.Color.argb(style.backgroundAlpha, 0, 0, 0)
    val edge = if (style.outline) CaptionStyleCompat.EDGE_TYPE_OUTLINE else CaptionStyleCompat.EDGE_TYPE_NONE
    view.setStyle(
        CaptionStyleCompat(
            style.color,
            back,
            android.graphics.Color.TRANSPARENT,
            edge,
            android.graphics.Color.BLACK,
            null,
        )
    )
    view.setFractionalTextSize(SubtitleView.DEFAULT_TEXT_SIZE_FRACTION * style.scale)
    view.setBottomPaddingFraction(SubtitleView.DEFAULT_BOTTOM_PADDING_FRACTION + style.lift)
}
