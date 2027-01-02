package xyz.spikers.plaivo

import android.app.Activity
import android.app.Application
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.allCaps
import androidx.compose.foundation.text.input.maxLengthTrim
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.intl.Locale
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Text
import kotlinx.coroutines.launch
import uniffi.plaivo_ffi.WatchCommand
import uniffi.plaivo_ffi.WatchConnection
import uniffi.plaivo_ffi.WatchListener
import uniffi.plaivo_ffi.WatchRoomSetting
import uniffi.plaivo_ffi.WatchState
import uniffi.plaivo_ffi.forgetRoom
import uniffi.plaivo_ffi.formatRoomCode
import uniffi.plaivo_ffi.rememberRoom
import uniffi.plaivo_ffi.watchMismatchText

private const val BACKGROUND_LEAVE_MS = 5 * 60_000L

object Watch : WatchListener {
    data class Bound(val epoch: Long, val server: String, val key: String)

    data class Mismatch(val bound: Bound, val deltaMs: Long)

    private val main = Handler(Looper.getMainLooper())
    var state by mutableStateOf<WatchState?>(null)
        private set

    var item by mutableStateOf<Bound?>(null)
        private set

    var rooms by mutableStateOf<List<String>>(emptyList())
        private set

    var mismatch by mutableStateOf<Mismatch?>(null)
        private set

    var player: PlayerActivity? = null
    private var resolving: Pair<String, Long>? = null
    private var roomCode: String? = null

    val inRoom
        get() = state?.connection.let { it == WatchConnection.CONNECTED || it == WatchConnection.RECONNECTING }

    private var started = 0

    val appVisible
        get() = started > 0

    private val leaveIdle = Runnable { core.watchLeave() }

    fun start() {
        rooms = core.settings().watchRooms
        core.watchListen(this)
        App.instance.registerActivityLifecycleCallbacks(
            object : Application.ActivityLifecycleCallbacks {
                override fun onActivityStarted(activity: Activity) {
                    if (started++ == 0) main.removeCallbacks(leaveIdle)
                }

                override fun onActivityStopped(activity: Activity) {
                    if (--started == 0) main.postDelayed(leaveIdle, BACKGROUND_LEAVE_MS)
                }

                override fun onActivityDestroyed(activity: Activity) {
                    if (activity is MainActivity && activity.isFinishing && !activity.isChangingConfigurations)
                        core.watchLeave()
                }

                override fun onActivityCreated(activity: Activity, state: Bundle?) {}

                override fun onActivityResumed(activity: Activity) {}

                override fun onActivityPaused(activity: Activity) {}

                override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) {}
            }
        )
    }

    override fun state(state: WatchState) {
        main.post { onState(state) }
    }

    override fun notice(text: String) {
        main.post { Messages.toast(text) }
    }

    override fun interrupted(text: String) {
        main.post { Messages.notice("Watch Together", text) }
    }

    override fun roomGone() {
        main.post { roomCode?.let(::forget) }
    }

    private fun forget(code: String) {
        rooms = editSettings { forgetRoom(it, code) }.watchRooms
    }

    override fun command(command: WatchCommand) {
        main.post { player?.follow(command) }
    }

    fun create() {
        roomCode = null
        background.launch { runCatching { core.watchCreate() }.onFailure { main.post { Messages.toast(it.message) } } }
    }

    fun join(code: String, create: Boolean = false) {
        roomCode = code
        background.launch {
            runCatching { core.watchJoin(code, create) }.onFailure { main.post { Messages.toast(it.message) } }
        }
    }

    fun share(server: String, key: String, autoplay: Boolean, positionMs: Long? = null) {
        val create = !inRoom && state?.connection != WatchConnection.CONNECTING
        if (create) roomCode = null
        background.launch {
            runCatching {
                    if (create) core.watchCreate()
                    core.watchShare(server, key, positionMs, autoplay)
                }
                .onFailure { main.post { Messages.toast(it.message) } }
        }
    }

    fun refuse(server: String, key: String): Boolean {
        val text = core.watchRefusal(roomItem = epochFor(server, key) != null) ?: return false
        Messages.toast(text)
        return true
    }

    fun started(server: String, key: String, positionMs: Long, autoplay: Boolean) {
        if (inRoom && epochFor(server, key) == null) share(server, key, autoplay, positionMs)
    }

    fun epochFor(server: String, key: String): Long? = item?.takeIf { it.server == server && it.key == key }?.epoch

    fun loaded(server: String, key: String, durationMs: Long) {
        epochFor(server, key)?.let { core.watchMatched(it, durationMs) }
    }

    fun failed(server: String, key: String) {
        epochFor(server, key)?.let { core.watchUnavailable(it) }
    }

    fun open() {
        val b = item ?: return
        val p = player
        if (p != null) return if (p.started()) p.watch(b) else Unit
        App.instance.startActivity(
            PlayerActivity.intent(App.instance, b.server, b.key).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        )
    }

    private fun onState(s: WatchState) {
        val before = state
        state = s
        if (!inRoom) {
            item = null
            resolving = null
            mismatch = null
            return
        }
        if (s.code != before?.code) {
            roomCode = s.code
            rooms = editSettings { rememberRoom(it, s.code) }.watchRooms
        }
        val target = s.code to s.epoch
        if (s.media == null) {
            item = null
            resolving = target
            return
        }
        if (target == resolving) return
        resolving = target
        item = null
        mismatch = null
        background.launch {
            val found = runCatching { core.watchResolve(s.epoch) }.getOrNull()
            main.post {
                if (resolving != target) return@post
                if (found == null) {
                    Messages.toast(core.watchUnavailable(s.epoch))
                } else {
                    val bound = Bound(s.epoch, found.server, found.key)
                    val delta = found.mismatchMs
                    if (delta != null) {
                        mismatch = Mismatch(bound, delta)
                        Messages.toast("Your copy is a different cut. Choose in Watch Together.")
                    } else {
                        item = bound
                        open()
                    }
                }
            }
        }
    }

    fun answerMismatch(accept: Boolean) {
        val m = mismatch ?: return
        mismatch = null
        core.watchAnswerMismatch(m.bound.epoch, m.deltaMs, accept)
        if (accept) {
            item = m.bound
            open()
        }
    }
}

private val roomCodeInput = InputTransformation.allCaps(Locale("en")).maxLengthTrim(12)

@Composable
fun WatchTogetherScreen() {
    val s = Watch.state
    val touch = LocalTouch.current
    val connection = s?.connection ?: WatchConnection.IDLE
    val anchor = remember { FocusRequester() }
    var focused by remember { mutableStateOf(false) }
    if (!touch) {
        val hadFocus = remember(s, Watch.item, Watch.mismatch, Watch.rooms) { focused }
        LaunchedEffect(s, Watch.item, Watch.mismatch, Watch.rooms) { if (hadFocus && !focused) anchor.requestFocus() }
    }
    val code = rememberTextFieldState()
    fun join() {
        val room = code.text.toString()
        if (room.isNotBlank()) Watch.join(room)
    }
    Column(
        Modifier.fillMaxSize()
            .onFocusChanged { focused = it.hasFocus }
            .restoreFromSide()
            .verticalScroll(rememberScrollState())
            .padding(
                if (touch) PaddingValues(horizontal = Dims.gutter, vertical = 16.dp)
                else PaddingValues(horizontal = Dims.edge, vertical = 28.dp)
            ),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Heading("Watch Together")
        when {
            s != null && Watch.inRoom -> {
                val roomCode: @Composable (Modifier) -> Unit = { m ->
                    Column(m, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text("Room code", fontSize = 13.sp, color = Palette.muted)
                        Text(
                            s.displayCode,
                            fontSize = if (touch) 44.sp else 64.sp,
                            fontWeight = FontWeight.Bold,
                            color = Palette.text,
                            letterSpacing = 6.sp,
                        )
                        Note(
                            if (connection == WatchConnection.RECONNECTING) "Reconnecting…"
                            else "Friends join with this code in Plaivo or Plezy."
                        )
                    }
                }
                if (touch) roomCode(Modifier)
                else
                    FocusSurface(
                        {},
                        Modifier.focusRequester(anchor).fillMaxWidth(),
                        RoundedCornerShape(12.dp),
                        Palette.surface,
                        Palette.text,
                        Palette.tint(0.12f),
                    ) {
                        roomCode(Modifier.padding(16.dp))
                    }
                SectionTitle("Watching")
                val media = s.media
                if (media == null) {
                    s.pickNote?.let { Note(it) }
                } else {
                    SettingsRow(
                        Glyph.PlayCircle,
                        media,
                        s.status,
                        onClick = if (Watch.item != null) Watch::open else null,
                    )
                    Watch.mismatch?.let { m ->
                        SettingsRow(
                            Glyph.Info,
                            watchMismatchText(m.deltaMs),
                            "Play it anyway and line it up with the offset, or sit this one out",
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            ActionButton("Play anyway", { Watch.answerMismatch(true) })
                            ActionButton("Skip", { Watch.answerMismatch(false) })
                        }
                    }
                    if (s.adjustable) {
                        SettingsRow(
                            Glyph.Tune,
                            "Offset ${seconds(s.offsetMs)}",
                            "Shift your video when it runs ahead of or behind the room",
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            listOf("−1 s" to -1000L, "−0.1 s" to -100L, "+0.1 s" to 100L, "+1 s" to 1000L).forEach {
                                (label, ms) ->
                                ActionButton(label, { core.watchSetOffset(s.offsetMs + ms) })
                            }
                            s.mismatchMs?.let {
                                ActionButton(
                                    "Use ${seconds(it)}",
                                    { core.watchSetOffset(it) },
                                    enabled = it != s.offsetMs,
                                )
                            }
                            ActionButton("Reset", { core.watchSetOffset(0) }, enabled = s.offsetMs != 0L)
                        }
                    }
                }
                SectionTitle("People")
                s.peers.forEach { p ->
                    key(p.peerId) {
                        val peer: @Composable (Modifier) -> Unit = { m ->
                            SettingsRow(Glyph.Person, if (p.me) "${p.name} (you)" else p.name, p.status, m) {
                                if (p.host)
                                    Text(
                                        "Host",
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        color = Palette.bg,
                                        modifier =
                                            Modifier.background(Palette.text, CircleShape)
                                                .padding(horizontal = 10.dp, vertical = 3.dp),
                                    )
                            }
                        }
                        val actions = s.host && !p.me
                        val hostActions: @Composable () -> Unit = {
                            ActionButton("Make host", { core.watchTransferHost(p.peerId) })
                            ActionButton("Remove", { core.watchKick(p.peerId) })
                        }
                        if (touch) {
                            peer(Modifier)
                            if (actions) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { hostActions() }
                        } else
                            Row(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                peer(Modifier.weight(1f))
                                if (actions) hostActions()
                            }
                    }
                }
                SectionTitle("Room settings")
                s.settings.forEach { setting ->
                    key(setting.setting) {
                        val glyph =
                            when (setting.setting) {
                                WatchRoomSetting.CONTROL -> Glyph.PlayCircle
                                WatchRoomSetting.MEDIA_CONTROL -> Glyph.Movie
                                WatchRoomSetting.LOCK -> Glyph.Lock
                            }
                        SettingsRow(
                            glyph,
                            setting.title,
                            setting.detail,
                            onClick = if (s.host) ({ core.watchSetRoom(setting.setting, !setting.on) }) else null,
                        ) {
                            if (s.host) Switch(setting.on) else Value(setting.value)
                        }
                    }
                }
                s.settingsNote?.let { Note(it) }
                if (s.host) {
                    SettingsRow(Glyph.Close, "End room", "Closes the room for everyone.", onClick = core::watchEnd)
                }
                SettingsRow(Glyph.Logout, "Leave room", "", onClick = core::watchLeave)
            }
            connection == WatchConnection.CONNECTING -> {
                Note("Connecting…")
                ActionButton("Cancel", core::watchLeave, Modifier.focusRequester(anchor))
            }
            else -> {
                Note("Watch in sync with friends. Rooms work with Plaivo and Plezy.")
                SettingsRow(
                    Glyph.Add,
                    "Create a room",
                    "You pick what everyone watches",
                    Modifier.focusRequester(anchor),
                    onClick = { Watch.create() },
                )
                SectionTitle("Join a room")
                Row(
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Field(
                        code,
                        "Room code, like ABC-234",
                        KeyboardType.Ascii,
                        ImeAction.Go,
                        ::join,
                        if (touch) Modifier.weight(1f) else Modifier,
                        inputTransformation = roomCodeInput,
                    )
                    ActionButton("Join", ::join)
                }
                if (Watch.rooms.isNotEmpty()) {
                    SectionTitle("Recent rooms")
                    Watch.rooms.forEach { c ->
                        SettingsRow(Glyph.Group, formatRoomCode(c), "", onClick = { Watch.join(c, create = true) })
                    }
                }
            }
        }
    }
}

@Composable
fun WatchPill(s: WatchState, modifier: Modifier = Modifier) {
    val status = if (s.connection == WatchConnection.RECONNECTING) "Reconnecting" else s.status
    Row(
        modifier.background(Color.Black.copy(alpha = 0.6f), CircleShape).padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        GlyphIcon(Glyph.Group, 16.dp, Color.White)
        Text(
            listOf(s.displayCode, "${s.peers.size} watching", status).filter { it.isNotEmpty() }.joinToString(" · "),
            fontSize = 13.sp,
            color = Color.White,
        )
    }
}

private fun seconds(ms: Long): String = String.format(java.util.Locale.ROOT, "%+.1f s", ms / 1000.0)
