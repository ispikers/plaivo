package xyz.spikers.plaivo

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Text
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.plaivo_ffi.JellyfinProbe
import uniffi.plaivo_ffi.PlaivoException

private const val QUICK_CONNECT_POLL_MS = 2000L
private val ERROR = Color(0xFFFF8A80)
private val FORM_WIDTH = 520.dp

@Composable
fun AddServerScreen(onBack: (() -> Unit)?, takeFocus: Boolean, onAdded: (name: String) -> Unit, onDone: () -> Unit) {
    val scope = rememberCoroutineScope()
    val added by rememberUpdatedState(onAdded)
    val done by rememberUpdatedState(onDone)
    var address by rememberSaveable { mutableStateOf("") }
    var username by rememberSaveable { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<JellyfinProbe?>(null) }
    var code by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var job by remember { mutableStateOf<Job?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    val addressFocus = remember { FocusRequester() }
    val userFocus = remember { FocusRequester() }
    val passwordFocus = remember { FocusRequester() }
    val touch = LocalTouch.current
    if (onBack != null) BackHandler(onBack = onBack)
    LaunchedEffect(Unit) { if (takeFocus) addressFocus.requestFocus() }
    LaunchedEffect(found) { if (found != null) userFocus.requestFocus() }
    fun attemptJob(block: suspend () -> Unit) {
        job?.cancel()
        val mine = ++attempt
        error = null
        code = null
        busy = true
        job =
            scope.launch {
                try {
                    block()
                } catch (e: PlaivoException) {
                    if (mine == attempt) {
                        error = e.message
                        code = null
                    }
                } finally {
                    if (mine == attempt) busy = false
                }
            }
    }
    suspend fun add(server: JellyfinProbe, call: () -> Boolean): Boolean {
        var saved = false
        try {
            return io { call().also { saved = it } }
        } finally {
            // core saves the server even when this attempt was cancelled, by Back or a newer attempt
            if (saved) {
                added(server.name)
                if (scope.isActive) done()
            }
        }
    }
    fun probe() {
        if (address.isBlank()) return
        found = null
        attemptJob { found = io { core.jellyfinProbe(address) } }
    }
    fun signIn() {
        val server = found ?: return probe()
        if (username.isBlank()) {
            error = "Enter your username"
            return
        }
        attemptJob {
            add(server) {
                core.jellyfinSignIn(server, username, password)
                true
            }
        }
    }
    fun quickConnect() {
        val server = found ?: return
        attemptJob {
            val qc = io { core.jellyfinQuickConnect(server) }
            code = qc.code
            busy = false
            do {
                delay(QUICK_CONNECT_POLL_MS)
            } while (!add(server) { core.jellyfinQuickConnectPoll(server, qc.secret) })
        }
    }
    Column(
        Modifier.fillMaxSize()
            .then(if (touch) Modifier.imePadding() else Modifier)
            .verticalScroll(rememberScrollState())
            .then(
                if (touch)
                    Modifier.wrapContentWidth()
                        .widthIn(max = FORM_WIDTH + Dims.gutter * 2)
                        .padding(horizontal = Dims.gutter, vertical = 8.dp)
                else Modifier.padding(horizontal = Dims.edge, vertical = 28.dp)
            ),
        verticalArrangement = Arrangement.spacedBy(if (touch) 12.dp else 10.dp),
    ) {
        if (touch && onBack != null)
            IconButton(onClick = onBack, modifier = Modifier.offset(x = (-12).dp)) {
                Icon(Glyph.ChevronLeft.vector, "Back", tint = Palette.text)
            }
        Heading(if (touch) "Add a Jellyfin server" else "Add Library")
        Text(
            "Enter the address you open Jellyfin with in a browser, like 192.168.1.10:8096.",
            fontSize = if (touch) 15.sp else 13.sp,
            color = Palette.muted,
        )
        val fieldHeight = if (touch) 52.dp else 44.dp
        val addressField: @Composable () -> Unit = {
            Field(
                address,
                {
                    address = it
                    job?.cancel()
                    found = null
                    code = null
                    busy = false
                },
                "Server address",
                KeyboardType.Uri,
                ImeAction.Go,
                ::probe,
                Modifier.focusRequester(addressFocus),
                height = fieldHeight,
                readOnly = busy,
            )
        }
        if (touch) {
            addressField()
            if (found == null)
                PrimaryButton(if (busy) "Connecting…" else "Connect", address.isNotBlank() && !busy, ::probe)
        } else
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                addressField()
                ActionButton("Connect", ::probe, enabled = !busy)
            }
        found?.let { server ->
            SettingsRow(Glyph.Server, server.name, "Jellyfin ${server.version} · ${server.uri}") {
                GlyphIcon(Glyph.Check, 20.dp, Palette.text)
            }
            Text(
                "Sign in",
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                color = Palette.muted,
                modifier = Modifier.padding(top = 8.dp),
            )
            Field(
                username,
                { username = it },
                "Username",
                KeyboardType.Text,
                ImeAction.Next,
                { if (touch) passwordFocus.requestFocus() },
                Modifier.focusRequester(userFocus),
                height = fieldHeight,
            )
            Field(
                password,
                { password = it },
                "Password",
                KeyboardType.Password,
                ImeAction.Done,
                ::signIn,
                Modifier.focusRequester(passwordFocus),
                password = true,
                height = fieldHeight,
            )
            if (touch) {
                PrimaryButton(if (busy) "Connecting…" else "Sign in", username.isNotBlank() && !busy, ::signIn)
                ActionButton("Use Quick Connect", ::quickConnect, Modifier.fillMaxWidth(), !busy)
            } else
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    ActionButton("Sign in", ::signIn, enabled = !busy)
                    ActionButton("Use Quick Connect", ::quickConnect, enabled = !busy)
                }
            code?.let {
                Text(
                    "In Jellyfin on a signed-in device, open your profile → Quick Connect and enter this code for ${server.name}.",
                    fontSize = 13.sp,
                    color = Palette.muted,
                )
                Text(it, fontSize = 40.sp, fontWeight = FontWeight.Bold, color = Palette.text, letterSpacing = 8.sp)
                Text("Waiting for approval…", fontSize = 13.sp, color = Palette.muted)
            }
        }
        if (busy && !touch) Text("Connecting…", fontSize = 13.sp, color = Palette.muted)
        error?.let { Text(it, fontSize = 13.sp, color = ERROR) }
    }
}

@Composable
fun Field(
    value: String,
    onChange: (String) -> Unit,
    hint: String,
    type: KeyboardType,
    ime: ImeAction,
    onIme: () -> Unit,
    modifier: Modifier = Modifier,
    password: Boolean = false,
    height: Dp = 44.dp,
    readOnly: Boolean = false,
) {
    var focused by remember { mutableStateOf(false) }
    BasicTextField(
        value = value,
        onValueChange = onChange,
        readOnly = readOnly,
        singleLine = true,
        textStyle = TextStyle(fontSize = 16.sp, color = Palette.text),
        cursorBrush = SolidColor(Palette.text),
        visualTransformation = if (password) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(keyboardType = type, imeAction = ime, autoCorrectEnabled = false),
        keyboardActions = KeyboardActions(onAny = { onIme() }),
        modifier = modifier.widthIn(max = FORM_WIDTH).fillMaxWidth().onFocusChanged { focused = it.isFocused },
        decorationBox = { field ->
            Box(
                Modifier.height(height)
                    .background(Palette.surface, CircleShape)
                    .border(
                        BorderStroke(if (focused) 2.dp else 1.dp, if (focused) Palette.text else Palette.outline),
                        CircleShape,
                    )
                    .padding(horizontal = 16.dp),
                contentAlignment = Alignment.CenterStart,
            ) {
                if (value.isEmpty())
                    Text(hint, fontSize = 16.sp, color = Palette.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                field()
            }
        },
    )
}

@Composable
fun ActionButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true) {
    if (LocalTouch.current)
        return Button(
            onClick = onClick,
            modifier = modifier.height(44.dp).alpha(if (enabled) 1f else 0.4f),
            enabled = enabled,
            shape = CircleShape,
            colors =
                ButtonDefaults.buttonColors(
                    containerColor = Palette.surface,
                    contentColor = Palette.text,
                    disabledContainerColor = Palette.surface,
                    disabledContentColor = Palette.text,
                ),
            border = BorderStroke(1.dp, Palette.outline),
            contentPadding = PaddingValues(horizontal = 20.dp),
        ) {
            Text(text, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = Palette.text)
        }
    FocusSurface(
        { if (enabled) onClick() },
        modifier.height(44.dp).alpha(if (enabled) 1f else 0.4f),
        CircleShape,
        Palette.surface,
        Palette.text,
        Palette.tint(0.12f),
        outline = Palette.outline,
    ) {
        Box(Modifier.fillMaxHeight().padding(horizontal = 20.dp), contentAlignment = Alignment.Center) {
            Text(text, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}
