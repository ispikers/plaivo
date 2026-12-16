package xyz.spikers.plaivo

import android.os.Build
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Surface as TouchSurface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.LocalTextStyle
import androidx.tv.material3.Text
import coil3.SingletonImageLoader
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.plaivo_ffi.EpisodePoster
import uniffi.plaivo_ffi.GridSpacing
import uniffi.plaivo_ffi.Language
import uniffi.plaivo_ffi.LanguagePrefs
import uniffi.plaivo_ffi.LanguageRule
import uniffi.plaivo_ffi.PlaybackRule
import uniffi.plaivo_ffi.Section
import uniffi.plaivo_ffi.ServerInfo
import uniffi.plaivo_ffi.Service
import uniffi.plaivo_ffi.Settings
import uniffi.plaivo_ffi.SkipMode
import uniffi.plaivo_ffi.Status
import uniffi.plaivo_ffi.Steps
import uniffi.plaivo_ffi.SubtitleMode
import uniffi.plaivo_ffi.Theme as CoreTheme
import uniffi.plaivo_ffi.ViewMode
import uniffi.plaivo_ffi.defaultSettings
import uniffi.plaivo_ffi.densityLabels
import uniffi.plaivo_ffi.episodePosterLabel
import uniffi.plaivo_ffi.gridSpacingLabel
import uniffi.plaivo_ffi.hideLibrary
import uniffi.plaivo_ffi.hideServer
import uniffi.plaivo_ffi.languageName
import uniffi.plaivo_ffi.languages
import uniffi.plaivo_ffi.moveLibrary
import uniffi.plaivo_ffi.settingSteps
import uniffi.plaivo_ffi.skipModeLabel
import uniffi.plaivo_ffi.subtitleColors
import uniffi.plaivo_ffi.subtitleModeLabel
import uniffi.plaivo_ffi.themeLabel
import uniffi.plaivo_ffi.validRelay
import uniffi.plaivo_ffi.viewModeLabel

private enum class Picker {
    Theme,
    Relay,
    Quality,
    HomeServer,
    RuleQuality,
}

private val PREVIEW_HEIGHT = 120.dp

// Mirrors the player's CaptionStyleCompat: outline and background box can both show.
@Composable
private fun SubtitlePreview(s: Settings) {
    val color = runCatching { Color(("FF" + s.subtitleColor).toLong(16)) }.getOrDefault(Color.White)
    val size = (16f * s.subtitleSize.toFloat() / 100f).sp
    val lift = s.subtitleLift.toFloat() / 100f
    val back = s.subtitleBackground.toInt().coerceAtMost(100) / 100f
    val text = "Subtitles will look like this"
    Box(
        Modifier.fillMaxWidth().height(PREVIEW_HEIGHT).clip(RoundedCornerShape(12.dp)).background(Color(0xFF242833)),
        contentAlignment = Alignment.BottomCenter,
    ) {
        Box(
            Modifier.padding(bottom = 10.dp + PREVIEW_HEIGHT * lift)
                .background(Color.Black.copy(alpha = back))
                .padding(horizontal = 6.dp)
        ) {
            if (s.subtitleOutline > 0u)
                Text(
                    text,
                    color = Color.Black,
                    fontSize = size,
                    fontWeight = FontWeight.SemiBold,
                    style = LocalTextStyle.current.copy(drawStyle = Stroke(width = 6f)),
                )
            Text(text, color = color, fontSize = size, fontWeight = FontWeight.SemiBold)
        }
    }
}

@Composable
private fun PickRow(label: String, detail: String, selected: Boolean, focus: FocusRequester, onPick: () -> Unit) {
    SettingsRow(null, label, detail, if (selected) Modifier.focusRequester(focus) else Modifier, selected, onPick) {
        Radio(selected)
    }
}

@Composable
private fun ChoiceModal(
    title: String,
    onDismiss: () -> Unit,
    content: @Composable ColumnScope.(FocusRequester) -> Unit,
) {
    val touch = LocalTouch.current
    val shape = RoundedCornerShape(16.dp)
    val first = remember { FocusRequester() }
    MenuFrame(false, onDismiss, onDismiss) {
        Column(
            if (touch) Modifier.verticalScroll(rememberScrollState()).padding(Dims.gutter, 0.dp, Dims.gutter, 16.dp)
            else
                Modifier.width(460.dp)
                    .background(Palette.bg, shape)
                    .border(1.dp, Palette.outline, shape)
                    .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(title, fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Palette.text, maxLines = 1)
            content(first)
        }
    }
    if (!touch) LaunchedEffect(Unit) { runCatching { first.requestFocus() } }
}

private enum class Category(val title: String, val glyph: Glyph, val parent: Category? = null) {
    General("General", Glyph.Settings),
    Libraries("Manage libraries", Glyph.Sort, General),
    Appearance("Appearance", Glyph.Palette),
    Playback("Playback", Glyph.PlayCircle),
    PlaybackOverride("Playback override", Glyph.Sort, Playback),
    PlaybackOverrideLibraries("Libraries", Glyph.Sort, PlaybackOverride),
    AudioSubtitles("Audio & Subtitles", Glyph.Subtitles),
    AudioLanguage("Audio language", Glyph.Subtitles, AudioSubtitles),
    SubtitleLanguage("Subtitle language", Glyph.Subtitles, AudioSubtitles),
    Override("Language override", Glyph.Sort, AudioSubtitles),
    OverrideLibraries("Libraries", Glyph.Sort, Override),
    OverrideAudio("Audio languages", Glyph.Subtitles, Override),
    OverrideSubtitles("Subtitle languages", Glyph.Subtitles, Override),
    Services("Services", Glyph.Check),
    Downloads("Downloads", Glyph.Download),
    Advanced("Advanced", Glyph.Build),
    About("About", Glyph.Info),
}

private val STEPS = settingSteps()
private val DEFAULTS = defaultSettings()
private val SUBTITLE_OUTLINES = listOf(0u, 3u)
private val SUBTITLE_COLORS = subtitleColors()
private val accountWrites = Mutex()
private val DENSITIES = densityLabels()
private val DENSITY_STEPS = Steps(1u, DENSITIES.size.toUInt(), 1u)
private val WIDE_VALUE = 72.dp

private fun <T> List<T>.after(value: T, by: Int = 1) = this[(indexOf(value) + by).mod(size)]

private fun Steps.nudge(value: UInt, direction: Int) =
    (value.toInt() + direction * by.toInt()).coerceIn(min.toInt(), max.toInt()).toUInt()

private fun densityLabel(density: UInt) = DENSITIES[density.toInt().coerceIn(1, DENSITIES.size) - 1]

private val SkipMode.label
    get() = skipModeLabel(this)

private fun ruleTargets(ids: List<String>, libraries: List<Section>) =
    ids.map { id -> libraries.firstOrNull { it.id == id }?.title ?: "Missing library" }.joinToString()

private fun ruleDetail(r: LanguageRule) =
    listOfNotNull(
            r.audio.takeIf { it.isNotEmpty() }?.joinToString(prefix = "Audio: ") { languageName(it) },
            r.subtitles.takeIf { it.isNotEmpty() }?.joinToString(prefix = "Subtitles: ") { languageName(it) },
            r.subtitleMode.label,
        )
        .joinToString(" · ")

private val CoreTheme.label
    get() = themeLabel(this)

private val ViewMode.label
    get() = viewModeLabel(this)

private val GridSpacing.label
    get() = gridSpacingLabel(this)

private val EpisodePoster.label
    get() = episodePosterLabel(this)

@Composable
private fun LibraryPicker(
    libraries: List<Section>,
    selected: List<String>,
    focus: (Boolean) -> Modifier,
    onChange: (List<String>) -> Unit,
) =
    libraries.forEachIndexed { i, l ->
        val on = l.id in selected
        SettingsRow(
            null,
            l.title,
            l.serverName,
            focus(i == 0),
            on,
            { onChange(if (on) selected - l.id else selected + l.id) },
        ) {
            if (on) GlyphIcon(Glyph.Check, 20.dp, Palette.text)
        }
    }

@Composable
private fun Radio(on: Boolean) {
    Box(
        Modifier.size(22.dp).border(2.dp, if (on) Palette.text else Palette.muted, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        if (on) Box(Modifier.size(10.dp).background(Palette.text, CircleShape))
    }
}

@Composable
private fun ThemeSwatch(theme: CoreTheme) {
    val shape = RoundedCornerShape(9.dp)
    Canvas(Modifier.size(36.dp).clip(shape).border(1.dp, Palette.outline, shape)) {
        val (w, h) = size.width to size.height
        fun paint(c: Colors) {
            drawRect(c.bg)
            drawRoundRect(c.surface, Offset(0.16f * w, 0.44f * h), Size(0.68f * w, 0.40f * h), CornerRadius(0.08f * w))
            drawRoundRect(
                c.outline,
                Offset(0.16f * w, 0.44f * h),
                Size(0.68f * w, 0.40f * h),
                CornerRadius(0.08f * w),
                style = Stroke(1.dp.toPx()),
            )
            drawRoundRect(c.text, Offset(0.26f * w, 0.54f * h), Size(0.40f * w, 0.07f * h), CornerRadius(0.04f * h))
            drawRoundRect(
                c.text.copy(alpha = 0.6f),
                Offset(0.26f * w, 0.68f * h),
                Size(0.26f * w, 0.06f * h),
                CornerRadius(0.04f * h),
            )
            drawCircle(c.text, 0.11f * w, Offset(0.30f * w, 0.24f * h))
        }
        if (theme != CoreTheme.SYSTEM) return@Canvas paint(colorsFor(theme, true))
        paint(LightColors)
        clipPath(
            Path().apply {
                moveTo(w, 0f)
                lineTo(w, h)
                lineTo(0f, h)
                close()
            }
        ) {
            paint(DarkColors)
        }
    }
}

private val SubtitleMode.label
    get() = subtitleModeLabel(this)

private val Settings.languages
    get() = LanguagePrefs(audioLanguage, subtitleLanguage, subtitleMode)

private val Settings.subtitleLift
    get() = 100u - subtitlePosition.coerceAtMost(100u)

private fun offOr(value: UInt, text: String) = if (value == 0u) "Off" else text

private fun onOff(on: Boolean) = if (on) "on" else "off"

private val Status.label
    get() = if (!configured) "Not configured" else if (signedIn) "Signed in" else "Not signed in"

@Composable
fun SettingsScreen(
    servers: List<ServerInfo>,
    home: ServerInfo?,
    settings: Settings,
    libraries: List<Section>,
    onEdit: ((Settings) -> Settings) -> Unit,
    onSignOut: () -> Unit,
    onPlexSignIn: () -> Unit,
    onServersChanged: () -> Unit,
    connections: Boolean = false,
) {
    val context = LocalContext.current
    val touch = LocalTouch.current
    val scope = rememberCoroutineScope()
    val version = remember {
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() ?: ""
    }
    val qualities = remember { core.qualities() }
    val quality = settings.quality.toInt()
    val qualityLabel =
        qualities.firstOrNull { it.kbps.toInt() == quality }?.let { "${it.label} · ${it.bitrate}" } ?: "Original"
    var category by rememberSaveable { mutableStateOf(if (connections) Category.General else null) }
    LaunchedEffect(connections) { if (connections) category = Category.General }
    var draft by remember { mutableStateOf<Pair<Int?, LanguageRule>?>(null) }
    var playbackDraft by remember { mutableStateOf<Pair<Int?, PlaybackRule>?>(null) }
    fun qualityName(kbps: UInt?) =
        when (kbps) {
            null -> "Default · $qualityLabel"
            else -> qualities.firstOrNull { it.kbps == kbps }?.let { "${it.label} · ${it.bitrate}" } ?: "Original"
        }
    var last by rememberSaveable { mutableStateOf(Category.General) }
    var navigated by remember { mutableStateOf(false) }
    var focused by remember { mutableStateOf(false) }
    var cacheCleared by remember { mutableStateOf(false) }
    val first = remember { FocusRequester() }
    var fromLicenses by rememberSaveable { mutableStateOf(false) }
    var picker by rememberSaveable { mutableStateOf<Picker?>(null) }
    fun open(c: Category?) {
        navigated = true
        fromLicenses = false
        category = c
    }
    var jellyfin by remember { mutableStateOf(core.jellyfinServers()) }
    val addServerFocus = remember { FocusRequester() }
    var adding by rememberSaveable { mutableStateOf(false) }
    if (adding) {
        AddServerScreen(onBack = { adding = false }) {
            adding = false
            jellyfin = core.jellyfinServers()
            onServersChanged()
        }
        return
    }
    var trackerTick by remember { mutableIntStateOf(0) }
    val trackers = remember(trackerTick) { Service.entries.associateWith { core.trackerStatus(it) } }
    val traktProgress = remember(trackerTick) { core.traktProgress() }
    fun editTrackers(write: () -> Unit) =
        scope.launch {
            io(write)
            trackerTick++
        }
    var lastService by rememberSaveable { mutableStateOf(Service.TRAKT) }
    var connecting by rememberSaveable { mutableStateOf<Service?>(null) }
    connecting?.let {
        TrackerSignInScreen(it) {
            connecting = null
            trackerTick++
        }
        return
    }
    var licenses by rememberSaveable { mutableStateOf(false) }
    if (licenses) {
        LicensesScreen {
            licenses = false
            fromLicenses = true
        }
        return
    }
    BackHandler(enabled = category != null && (focused || touch)) { open(category?.parent) }
    LaunchedEffect(category) { if (navigated && !touch) runCatching { first.requestFocus() } }
    fun Modifier.takeFocus(take: Boolean) = if (take) focusRequester(first) else this
    val close = { picker = null }
    when (picker) {
        Picker.Theme ->
            ChoiceModal("Theme", close) { focus ->
                CoreTheme.entries.forEach { t ->
                    val selected = t == settings.theme
                    SettingsRow(
                        null,
                        t.label,
                        "",
                        if (selected) Modifier.focusRequester(focus) else Modifier,
                        selected,
                        {
                            onEdit { it.copy(theme = t) }
                            close()
                        },
                        leading = { ThemeSwatch(t) },
                    ) {
                        Radio(selected)
                    }
                }
            }
        Picker.Relay ->
            ChoiceModal("Watch Together relay", close) { focus ->
                var custom by remember { mutableStateOf(settings.watchRelay.isNotBlank()) }
                SettingsRow(
                    null,
                    "Public relays",
                    "",
                    if (!custom) Modifier.focusRequester(focus) else Modifier,
                    !custom,
                    {
                        onEdit { it.copy(watchRelay = "") }
                        close()
                    },
                ) {
                    Radio(!custom)
                }
                SettingsRow(
                    null,
                    "Custom relay",
                    "",
                    if (custom) Modifier.focusRequester(focus) else Modifier,
                    custom,
                    { custom = true },
                ) {
                    Radio(custom)
                }
                if (custom) {
                    var url by remember { mutableStateOf(settings.watchRelay) }
                    Field(
                        url,
                        { v ->
                            url = v
                            onEdit { it.copy(watchRelay = v.trim()) }
                        },
                        "https://relay.example.com",
                        KeyboardType.Uri,
                        ImeAction.Done,
                        close,
                    )
                    if (url.isNotBlank() && !validRelay(url))
                        Note("That address isn't valid. It needs to start with http:// or https://")
                }
            }
        Picker.Quality ->
            ChoiceModal("Default quality", close) { focus ->
                val original = qualities.none { it.kbps.toInt() == quality }
                PickRow("Original", "Direct play, no transcoding", original, focus) {
                    onEdit { it.copy(quality = 0u) }
                    close()
                }
                qualities.forEach { q ->
                    PickRow(q.label, q.bitrate, q.kbps.toInt() == quality, focus) {
                        onEdit { it.copy(quality = q.kbps) }
                        close()
                    }
                }
            }
        Picker.HomeServer ->
            ChoiceModal("Home server", close) { focus ->
                servers.forEach { s ->
                    PickRow(
                        s.name,
                        if (s.jellyfin) "Jellyfin" else if (s.owned) "Owned" else "Shared with you",
                        s.id == home?.id,
                        focus,
                    ) {
                        onEdit { it.copy(homeServer = s.id) }
                        close()
                    }
                }
            }
        Picker.RuleQuality ->
            ChoiceModal("Quality", close) { focus ->
                playbackDraft?.let { (index, r) ->
                    (listOf(null, 0u) + qualities.map { it.kbps }).forEach { kbps ->
                        PickRow(qualityName(kbps), "", r.quality == kbps, focus) {
                            playbackDraft = index to r.copy(quality = kbps)
                            close()
                        }
                    }
                }
            }
        null -> {}
    }
    fun syncLanguages() =
        scope.launch {
            val before = settings.languages
            val p =
                accountWrites.withLock { io { runCatching { core.accountLanguages() }.getOrNull() } } ?: return@launch
            onEdit {
                if (it.languages == before)
                    it.copy(audioLanguage = p.audio, subtitleLanguage = p.subtitles, subtitleMode = p.mode)
                else it
            }
        }
    fun editLanguages(change: (LanguagePrefs) -> LanguagePrefs) {
        val p = change(settings.languages)
        onEdit { it.copy(audioLanguage = p.audio, subtitleLanguage = p.subtitles, subtitleMode = p.mode) }
        scope.launch {
            accountWrites
                .withLock { io { runCatching { core.setAccountLanguages(p) } } }
                .onFailure {
                    Toast.makeText(context, "Could not save to your account: ${it.message}", Toast.LENGTH_LONG).show()
                }
        }
    }
    key(category) {
        Column(
            Modifier.fillMaxSize()
                .onFocusChanged { focused = it.hasFocus }
                .verticalScroll(rememberScrollState())
                .padding(
                    if (touch) PaddingValues(horizontal = Dims.gutter, vertical = 16.dp)
                    else PaddingValues(horizontal = Dims.edge, vertical = 28.dp)
                ),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Heading(category?.title ?: "Settings")
            when (category) {
                null ->
                    Category.entries
                        .filter { it.parent == null }
                        .forEach { c ->
                            val summary =
                                when (c) {
                                    Category.General -> {
                                        fun count(n: Int) = if (n == 1) "1 server" else "$n servers"
                                        val plex =
                                            if (core.signedIn()) count(servers.count { !it.jellyfin })
                                            else "Not signed in"
                                        val server = home?.let { "Home server: ${it.name}" } ?: "No home server"
                                        "$server · Plex: $plex · Jellyfin: ${count(jellyfin.size)}"
                                    }
                                    Category.Libraries,
                                    Category.AudioLanguage,
                                    Category.SubtitleLanguage,
                                    Category.Override,
                                    Category.OverrideLibraries,
                                    Category.PlaybackOverride,
                                    Category.PlaybackOverrideLibraries,
                                    Category.OverrideAudio,
                                    Category.OverrideSubtitles -> ""
                                    Category.AudioSubtitles ->
                                        "Audio: ${languageName(settings.audioLanguage)} · Subtitles: ${settings.subtitleMode.label}"
                                    Category.Appearance ->
                                        "Theme: ${settings.theme.label} · Library density: ${densityLabel(settings.density)}"
                                    Category.Playback ->
                                        "Default quality: $qualityLabel · Autoplay ${onOff(settings.autoplayNext)}"
                                    Category.Services ->
                                        Service.entries.joinToString(" · ") {
                                            "${it.title}: ${trackers.getValue(it).label}"
                                        }
                                    Category.Downloads -> "Auto-remove watched ${onOff(settings.autoRemoveWatched)}"
                                    Category.Advanced -> "Image cache · Debug logging ${onOff(settings.debugLogging)}"
                                    Category.About -> "Version $version"
                                }
                            SettingsRow(
                                c.glyph,
                                c.title,
                                summary,
                                modifier = Modifier.takeFocus(c == last),
                                onClick = {
                                    last = c
                                    if (c == Category.AudioSubtitles) syncLanguages()
                                    open(c)
                                },
                            ) {
                                GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                            }
                        }
                Category.General -> {
                    val plexName by produceState<String?>(null) { value = io { core.plexUser()?.name } }
                    SectionTitle("Servers")
                    if (home != null)
                        SettingsRow(
                            Glyph.Home,
                            "Home server",
                            home.name,
                            Modifier.takeFocus(true),
                            onClick = { picker = Picker.HomeServer },
                        )
                    else
                        SettingsRow(
                            Glyph.Server,
                            "No servers found",
                            "Sign in to Plex or add a Jellyfin server below",
                            Modifier.takeFocus(true),
                        )
                    SettingsRow(
                        Glyph.Sort,
                        "Manage libraries",
                        "Choose which libraries and servers Plaivo uses, and their order",
                        onClick = { open(Category.Libraries) },
                    ) {
                        GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                    }
                    SettingsRow(
                        Glyph.Group,
                        "Watch Together relay",
                        settings.watchRelay.ifBlank { "Public relays" },
                        onClick = { picker = Picker.Relay },
                    )
                    SectionTitle("Accounts")
                    if (core.signedIn()) {
                        SettingsRow(Glyph.Person, "Plex", plexName ?: "Signed in")
                        SettingsRow(
                            Glyph.Logout,
                            "Sign out of Plex",
                            "Removes this device's Plex sign-in",
                            onClick = onSignOut,
                        )
                    } else {
                        SettingsRow(
                            Glyph.Person,
                            "Sign in with Plex",
                            "Link this device at plex.tv/link",
                            onClick = onPlexSignIn,
                        )
                    }
                    jellyfin.forEach { s ->
                        key(s.id) {
                            Row(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                SettingsRow(
                                    Glyph.Server,
                                    s.name,
                                    listOf("Jellyfin", s.user, s.address)
                                        .filter { it.isNotEmpty() }
                                        .joinToString(" · "),
                                    Modifier.weight(1f),
                                )
                                MoveButton(Glyph.Close, true) {
                                    scope.launch {
                                        io { core.removeJellyfin(s.id) }
                                        jellyfin = core.jellyfinServers()
                                        onServersChanged()
                                        runCatching { addServerFocus.requestFocus() }
                                    }
                                }
                            }
                        }
                    }
                    SettingsRow(
                        Glyph.Add,
                        "Add Jellyfin server",
                        "Sign in with a username and password, or Quick Connect",
                        Modifier.focusRequester(addServerFocus),
                        onClick = { adding = true },
                    ) {
                        GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                    }
                }
                Category.Libraries -> {
                    val ids = libraries.map { it.id }
                    libraries
                        .groupBy { it.serverName }
                        .forEach { (server, libs) ->
                            SectionTitle(server)
                            libs.forEachIndexed { i, lib ->
                                key(lib.id) {
                                    val hidden = lib.id in settings.hiddenLibraries
                                    Row(
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        SettingsRow(
                                            if (lib.movies) Glyph.Movie else Glyph.Tv,
                                            lib.title,
                                            if (hidden) "Hidden" else "Shown",
                                            Modifier.weight(1f).takeFocus(lib.id == ids.firstOrNull()),
                                            onClick = {
                                                val siblings =
                                                    libraries.filter { it.server == lib.server }.map { it.id }
                                                onEdit { hideLibrary(it, lib.server, siblings, lib.id, !hidden) }
                                            },
                                        ) {
                                            Switch(!hidden)
                                        }
                                        MoveButton(Glyph.ExpandLess, i > 0) {
                                            onEdit { moveLibrary(it, ids, lib.id, -1) }
                                        }
                                        MoveButton(Glyph.ExpandMore, i < libs.lastIndex) {
                                            onEdit { moveLibrary(it, ids, lib.id, 1) }
                                        }
                                    }
                                }
                            }
                        }
                    val offline = remember { core.offlineServers() }
                    val unlisted =
                        servers.filter { s -> libraries.none { it.server == s.id } } +
                            offline.filter { o -> servers.none { it.id == o.id } }
                    unlisted.forEachIndexed { i, s ->
                        val hidden = s.id in settings.hiddenServers
                        SectionTitle(s.name)
                        SettingsRow(
                            Glyph.Server,
                            "All libraries",
                            if (hidden) "Hidden · Plaivo won't connect to this server"
                            else "Couldn't connect, so its libraries aren't listed",
                            Modifier.takeFocus(libraries.isEmpty() && i == 0),
                            onClick = {
                                onEdit { hideServer(it, s.id, !hidden) }
                                if (hidden) onServersChanged()
                            },
                        ) {
                            Switch(!hidden)
                        }
                    }
                    if (libraries.isEmpty() && unlisted.isEmpty())
                        SettingsRow(
                            Glyph.Sort,
                            "No libraries yet",
                            "Libraries appear here once your servers load",
                            Modifier.takeFocus(true),
                        )
                }
                Category.Appearance -> {
                    SectionTitle("Display")
                    SettingsRow(
                        Glyph.Palette,
                        "Theme",
                        settings.theme.label,
                        Modifier.takeFocus(true),
                        onClick = { picker = Picker.Theme },
                    )
                    SectionTitle("Library & cards")
                    ChoiceRow(
                        "View mode",
                        "How libraries are shown",
                        ViewMode.entries,
                        settings.viewMode.label,
                        DEFAULTS.viewMode,
                        Glyph.Sort,
                        WIDE_VALUE,
                    ) { next ->
                        onEdit { it.copy(viewMode = next(it.viewMode)) }
                    }
                    RangeRow(
                        "Library density",
                        "Size of posters on Home, in libraries and in search",
                        settings.density,
                        densityLabel(settings.density),
                        DENSITY_STEPS,
                        DEFAULTS.density,
                        Glyph.Movie,
                        WIDE_VALUE,
                    ) { next ->
                        onEdit { it.copy(density = next(it.density)) }
                    }
                    ChoiceRow(
                        "Grid spacing",
                        "Space between posters",
                        GridSpacing.entries,
                        settings.gridSpacing.label,
                        DEFAULTS.gridSpacing,
                        Glyph.ScaleFit,
                        WIDE_VALUE,
                    ) { next ->
                        onEdit { it.copy(gridSpacing = next(it.gridSpacing)) }
                    }
                    ChoiceRow(
                        "Episode poster style",
                        "Art used for episode cards",
                        EpisodePoster.entries,
                        settings.episodePoster.label,
                        DEFAULTS.episodePoster,
                        Glyph.Tv,
                        WIDE_VALUE,
                    ) { next ->
                        onEdit { it.copy(episodePoster = next(it.episodePoster)) }
                    }
                    SettingsRow(
                        null,
                        "Show episode numbers on cards",
                        "Show season and episode number on episode cards",
                        onClick = { onEdit { it.copy(episodeNumbers = !it.episodeNumbers) } },
                    ) {
                        Switch(settings.episodeNumbers)
                    }
                    SettingsRow(
                        null,
                        "Hide spoilers for unwatched episodes",
                        "Blur thumbnails and hide descriptions of unwatched episodes",
                        onClick = { onEdit { it.copy(hideSpoilers = !it.hideSpoilers) } },
                    ) {
                        Switch(settings.hideSpoilers)
                    }
                    SettingsRow(
                        null,
                        "Show watched indicators",
                        "Show a checkmark on watched movies, shows and episodes",
                        onClick = { onEdit { it.copy(watchedIndicators = !it.watchedIndicators) } },
                    ) {
                        Switch(settings.watchedIndicators)
                    }
                }
                Category.Playback -> {
                    SectionTitle("Video")
                    SettingsRow(
                        Glyph.HighQuality,
                        "Default quality",
                        qualityLabel,
                        Modifier.takeFocus(true),
                        onClick = { picker = Picker.Quality },
                    )
                    SectionTitle("Overrides")
                    settings.playbackRules.forEachIndexed { i, r ->
                        SettingsRow(
                            Glyph.Sort,
                            ruleTargets(r.libraries, libraries),
                            r.quality?.let { "Quality: ${qualityName(it)}" } ?: "Uses your defaults",
                            onClick = {
                                playbackDraft = i to r
                                open(Category.PlaybackOverride)
                            },
                        ) {
                            GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                        }
                    }
                    SettingsRow(
                        Glyph.Add,
                        "Add override",
                        "Pick libraries and the quality to use",
                        onClick = {
                            playbackDraft = null to PlaybackRule(emptyList(), null, null)
                            open(Category.PlaybackOverride)
                        },
                    )
                    SectionTitle("Up next")
                    SettingsRow(
                        Glyph.PlayCircle,
                        "Autoplay next episode",
                        "Plays the next episode in the queue when one ends",
                        onClick = { onEdit { it.copy(autoplayNext = !it.autoplayNext) } },
                    ) {
                        Switch(settings.autoplayNext)
                    }
                    if (settings.autoplayNext) {
                        RangeRow(
                            "Countdown",
                            "Seconds before the next video plays",
                            settings.autoplayCountdown,
                            "${settings.autoplayCountdown} s",
                            STEPS.countdown,
                            DEFAULTS.autoplayCountdown,
                        ) { next ->
                            onEdit { it.copy(autoplayCountdown = next(it.autoplayCountdown)) }
                        }
                    }
                    SectionTitle("Skip markers")
                    ChoiceRow(
                        "Intro",
                        "Opening titles and recaps",
                        SkipMode.entries,
                        settings.skipIntro.label,
                        DEFAULTS.skipIntro,
                    ) { next ->
                        onEdit { it.copy(skipIntro = next(it.skipIntro)) }
                    }
                    if (settings.skipIntro == SkipMode.AUTO) {
                        DelayRow(
                            "Seconds after the intro starts to skip it; negative skips earlier",
                            settings.skipIntroDelay,
                            DEFAULTS.skipIntroDelay,
                        ) { next ->
                            onEdit { it.copy(skipIntroDelay = next(it.skipIntroDelay)) }
                        }
                    }
                    ChoiceRow(
                        "Credits",
                        "End credits",
                        SkipMode.entries,
                        settings.skipCredits.label,
                        DEFAULTS.skipCredits,
                    ) { next ->
                        onEdit { it.copy(skipCredits = next(it.skipCredits)) }
                    }
                    if (settings.skipCredits == SkipMode.AUTO) {
                        DelayRow(
                            "Seconds after the credits start to skip them; negative skips earlier",
                            settings.skipCreditsDelay,
                            DEFAULTS.skipCreditsDelay,
                        ) { next ->
                            onEdit { it.copy(skipCreditsDelay = next(it.skipCreditsDelay)) }
                        }
                    }
                    SectionTitle("Seeking")
                    RangeRow(
                        "Small step",
                        "Left and right on the remote",
                        settings.seekSmall,
                        "${settings.seekSmall} s",
                        STEPS.seekSmall,
                        DEFAULTS.seekSmall,
                    ) { next ->
                        onEdit { it.copy(seekSmall = next(it.seekSmall)) }
                    }
                    RangeRow(
                        "Large step",
                        "Holding left or right, and fast-forward or rewind",
                        settings.seekLarge,
                        "${settings.seekLarge} s",
                        STEPS.seekLarge,
                        DEFAULTS.seekLarge,
                    ) { next ->
                        onEdit { it.copy(seekLarge = next(it.seekLarge)) }
                    }
                }
                Category.PlaybackOverride ->
                    playbackDraft?.let { (index, r) ->
                        val targeted = r.libraries.isNotEmpty()
                        SettingsRow(
                            null,
                            "Libraries",
                            ruleTargets(r.libraries, libraries).ifEmpty { "None" },
                            Modifier.takeFocus(true),
                            onClick = { open(Category.PlaybackOverrideLibraries) },
                        ) {
                            GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                        }
                        SettingsRow(null, "Quality", qualityName(r.quality), onClick = { picker = Picker.RuleQuality })
                        SettingsRow(
                            Glyph.Check,
                            "Save",
                            if (targeted) "" else "Pick at least one library",
                            Modifier.alpha(if (targeted) 1f else 0.4f),
                            onClick = {
                                if (targeted) {
                                    onEdit { s ->
                                        s.copy(
                                            playbackRules =
                                                if (index == null) s.playbackRules + r
                                                else s.playbackRules.mapIndexed { i, old -> if (i == index) r else old }
                                        )
                                    }
                                    playbackDraft = null
                                    open(Category.Playback)
                                }
                            },
                        )
                        if (index != null)
                            SettingsRow(
                                Glyph.Close,
                                "Delete override",
                                "",
                                onClick = {
                                    onEdit { s ->
                                        s.copy(playbackRules = s.playbackRules.filterIndexed { i, _ -> i != index })
                                    }
                                    playbackDraft = null
                                    open(Category.Playback)
                                },
                            )
                    }
                Category.PlaybackOverrideLibraries ->
                    playbackDraft?.let { (index, r) ->
                        LibraryPicker(libraries, r.libraries, { Modifier.takeFocus(it) }) {
                            playbackDraft = index to r.copy(libraries = it)
                        }
                    }
                Category.AudioSubtitles -> {
                    SectionTitle("Languages")
                    SettingsRow(
                        null,
                        "Audio language",
                        languageName(settings.audioLanguage),
                        Modifier.takeFocus(true),
                        onClick = { open(Category.AudioLanguage) },
                    ) {
                        GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                    }
                    SettingsRow(
                        null,
                        "Subtitle language",
                        languageName(settings.subtitleLanguage),
                        onClick = { open(Category.SubtitleLanguage) },
                    ) {
                        GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                    }
                    SettingsRow(
                        null,
                        "Show subtitles",
                        "Forced subtitles always show",
                        onClick = { editLanguages { it.copy(mode = SubtitleMode.entries.after(it.mode)) } },
                    ) {
                        Value(settings.subtitleMode.label)
                    }
                    SectionTitle("Overrides")
                    settings.languageRules.forEachIndexed { i, r ->
                        SettingsRow(
                            Glyph.Sort,
                            ruleTargets(r.libraries, libraries),
                            ruleDetail(r),
                            onClick = {
                                draft = i to r
                                open(Category.Override)
                            },
                        ) {
                            GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                        }
                    }
                    SettingsRow(
                        Glyph.Add,
                        "Add override",
                        "Pick libraries and the languages to use",
                        onClick = {
                            draft = null to LanguageRule(emptyList(), emptyList(), emptyList(), SubtitleMode.ALWAYS)
                            open(Category.Override)
                        },
                    )
                    SectionTitle("Subtitle style")
                    SubtitlePreview(settings)
                    RangeRow(
                        "Size",
                        "Text size",
                        settings.subtitleSize,
                        "${settings.subtitleSize}%",
                        STEPS.subtitleSize,
                        DEFAULTS.subtitleSize,
                    ) { next ->
                        onEdit { it.copy(subtitleSize = next(it.subtitleSize)) }
                    }
                    ChoiceRow(
                        "Colour",
                        "Text colour",
                        SUBTITLE_COLORS.map { it.hex },
                        SUBTITLE_COLORS.firstOrNull { it.hex.equals(settings.subtitleColor, ignoreCase = true) }?.name
                            ?: settings.subtitleColor,
                        DEFAULTS.subtitleColor,
                    ) { next ->
                        onEdit { it.copy(subtitleColor = next(it.subtitleColor.uppercase())) }
                    }
                    ChoiceRow(
                        "Outline",
                        "Black outline around the text",
                        SUBTITLE_OUTLINES,
                        offOr(settings.subtitleOutline, "On"),
                        DEFAULTS.subtitleOutline,
                    ) { next ->
                        onEdit { it.copy(subtitleOutline = next(it.subtitleOutline)) }
                    }
                    RangeRow(
                        "Background",
                        "Opacity of the box behind the text",
                        settings.subtitleBackground,
                        offOr(settings.subtitleBackground, "${settings.subtitleBackground}%"),
                        STEPS.subtitleBackground,
                        DEFAULTS.subtitleBackground,
                    ) { next ->
                        onEdit { it.copy(subtitleBackground = next(it.subtitleBackground)) }
                    }
                    val lift = settings.subtitleLift
                    RangeRow(
                        "Position",
                        "Height above the bottom of the video",
                        lift,
                        if (lift == 0u) "Bottom" else "$lift% up",
                        STEPS.subtitleLift,
                        DEFAULTS.subtitleLift,
                    ) { next ->
                        onEdit { it.copy(subtitlePosition = 100u - next(it.subtitleLift)) }
                    }
                }
                Category.Override ->
                    draft?.let { (index, r) ->
                        val targeted = r.libraries.isNotEmpty()
                        SettingsRow(
                            null,
                            "Libraries",
                            r.libraries
                                .mapNotNull { id -> libraries.firstOrNull { it.id == id }?.title }
                                .joinToString()
                                .ifEmpty { "None" },
                            Modifier.takeFocus(true),
                            onClick = { open(Category.OverrideLibraries) },
                        ) {
                            GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                        }
                        SettingsRow(
                            null,
                            "Audio languages",
                            r.audio.joinToString { languageName(it) }.ifEmpty { "Account default" },
                            onClick = { open(Category.OverrideAudio) },
                        ) {
                            GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                        }
                        SettingsRow(
                            null,
                            "Subtitle languages",
                            r.subtitles.joinToString { languageName(it) }.ifEmpty { "Account default" },
                            onClick = { open(Category.OverrideSubtitles) },
                        ) {
                            GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                        }
                        SettingsRow(
                            null,
                            "Show subtitles",
                            "",
                            onClick = {
                                draft = index to r.copy(subtitleMode = SubtitleMode.entries.after(r.subtitleMode))
                            },
                        ) {
                            Value(r.subtitleMode.label)
                        }
                        SettingsRow(
                            Glyph.Check,
                            "Save",
                            if (targeted) "" else "Pick at least one library",
                            Modifier.alpha(if (targeted) 1f else 0.4f),
                            onClick = {
                                if (targeted) {
                                    onEdit { s ->
                                        s.copy(
                                            languageRules =
                                                if (index == null) s.languageRules + r
                                                else s.languageRules.mapIndexed { i, old -> if (i == index) r else old }
                                        )
                                    }
                                    draft = null
                                    open(Category.AudioSubtitles)
                                }
                            },
                        )
                        if (index != null)
                            SettingsRow(
                                Glyph.Close,
                                "Delete override",
                                "",
                                onClick = {
                                    onEdit { s ->
                                        s.copy(languageRules = s.languageRules.filterIndexed { i, _ -> i != index })
                                    }
                                    draft = null
                                    open(Category.AudioSubtitles)
                                },
                            )
                    }
                Category.OverrideLibraries ->
                    draft?.let { (index, r) ->
                        LibraryPicker(libraries, r.libraries, { Modifier.takeFocus(it) }) {
                            draft = index to r.copy(libraries = it)
                        }
                    }
                Category.OverrideAudio,
                Category.OverrideSubtitles ->
                    draft?.let { (index, r) ->
                        val subtitles = category == Category.OverrideSubtitles
                        val order = if (subtitles) r.subtitles else r.audio
                        languages().forEachIndexed { i, l ->
                            val at = order.indexOf(l.code)
                            SettingsRow(
                                null,
                                l.name,
                                "",
                                Modifier.takeFocus(i == 0),
                                at >= 0,
                                {
                                    val next = if (at >= 0) order - l.code else order + l.code
                                    draft = index to if (subtitles) r.copy(subtitles = next) else r.copy(audio = next)
                                },
                            ) {
                                if (at >= 0) Value("${at + 1}")
                            }
                        }
                    }
                Category.AudioLanguage,
                Category.SubtitleLanguage -> {
                    val subtitles = category == Category.SubtitleLanguage
                    val all = remember { listOf(Language("", "Any")) + languages() }
                    val current = if (subtitles) settings.subtitleLanguage else settings.audioLanguage
                    val focus = if (all.any { it.code == current }) current else ""
                    all.forEach { l ->
                        val selected = l.code == current
                        SettingsRow(
                            null,
                            l.name,
                            "",
                            Modifier.takeFocus(l.code == focus),
                            selected,
                            {
                                editLanguages {
                                    if (subtitles) it.copy(subtitles = l.code) else it.copy(audio = l.code)
                                }
                            },
                        ) {
                            if (selected) GlyphIcon(Glyph.Check, 20.dp, Palette.text)
                        }
                    }
                }
                Category.Services -> {
                    Service.entries.forEach { s ->
                        val status = trackers.getValue(s)
                        SectionTitle(s.title)
                        if (!status.configured) {
                            SettingsRow(
                                Glyph.Person,
                                s.title,
                                "Not configured in this build",
                                Modifier.takeFocus(s == lastService),
                            )
                            return@forEach
                        }
                        SettingsRow(
                            Glyph.Person,
                            "Account",
                            status.label,
                            Modifier.takeFocus(s == lastService),
                            onClick = {
                                lastService = s
                                if (status.signedIn) {
                                    editTrackers { core.trackerSignOut(s) }
                                } else {
                                    connecting = s
                                }
                            },
                        ) {
                            Value(if (status.signedIn) "Disconnect" else "Connect")
                        }
                        SettingsRow(
                            Glyph.Check,
                            "Scrobble",
                            "Send what you watch to ${s.title}",
                            onClick = { editTrackers { core.setTrackerScrobble(s, !status.scrobble) } },
                        ) {
                            Switch(status.scrobble)
                        }
                        if (s == Service.TRAKT) {
                            SettingsRow(
                                Glyph.PlayCircle,
                                "Scrobble progress",
                                "Shows what you are watching now. Off sends a play only once you finish.",
                                onClick = { editTrackers { core.setTraktProgress(!traktProgress) } },
                            ) {
                                Switch(traktProgress)
                            }
                        }
                    }
                }
                Category.Downloads -> {
                    SectionTitle("Location")
                    val root = DownloadQueue.root
                    val free by produceState<ULong?>(null) { value = io { freeSpace(root) } }
                    SettingsRow(Glyph.Download, "Download folder", root.absolutePath, Modifier.takeFocus(true)) {
                        free?.let { Value("${fmtSize(it)} free") }
                    }
                    SectionTitle("Cleanup")
                    SettingsRow(
                        Glyph.Check,
                        "Auto-remove watched",
                        "Deletes a download once you finish watching it",
                        onClick = { onEdit { it.copy(autoRemoveWatched = !it.autoRemoveWatched) } },
                    ) {
                        Switch(settings.autoRemoveWatched)
                    }
                }
                Category.Advanced -> {
                    SectionTitle("Storage")
                    SettingsRow(
                        Glyph.Refresh,
                        "Clear cache",
                        if (cacheCleared) "Cleared" else "Removes cached artwork and library data",
                        Modifier.takeFocus(true),
                        onClick = {
                            val images = SingletonImageLoader.get(context)
                            images.memoryCache?.clear()
                            scope.launch {
                                io {
                                    images.diskCache?.clear()
                                    core.clearCache()
                                }
                                cacheCleared = true
                            }
                        },
                    )
                    SectionTitle("Logging")
                    SettingsRow(
                        Glyph.Info,
                        "Debug logging",
                        "More detail in logcat. Turn it on when reporting a problem.",
                        onClick = { onEdit { it.copy(debugLogging = !it.debugLogging) } },
                    ) {
                        Switch(settings.debugLogging)
                    }
                }
                Category.About -> {
                    SectionTitle("Plaivo")
                    SettingsRow(
                        Glyph.PlayCircle,
                        "Plaivo",
                        "Version $version",
                        modifier = Modifier.takeFocus(!fromLicenses),
                    )
                    SettingsRow(
                        Glyph.Info,
                        "Open-source licenses",
                        "Kotlin, AndroidX, Media3 and the Rust crates",
                        Modifier.takeFocus(fromLicenses),
                        onClick = { licenses = true },
                    ) {
                        GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                    }
                    Note("Plaivo uses Trakt but is not endorsed or certified by Trakt.")
                }
            }
        }
    }
}

@Composable
private fun StepperRow(
    title: String,
    detail: String,
    value: String,
    glyph: Glyph? = null,
    valueWidth: Dp = 52.dp,
    canLower: Boolean = true,
    canRaise: Boolean = true,
    onReset: () -> Unit,
    onStep: (Int) -> Unit,
) {
    val touch = LocalTouch.current
    val step = { by: Int -> if (if (by < 0) canLower else canRaise) onStep(by) }
    val keys =
        if (touch) Modifier
        else
            Modifier.onKeyEvent { e ->
                val by =
                    when (e.key) {
                        Key.DirectionLeft -> -1
                        Key.DirectionRight -> 1
                        else -> return@onKeyEvent false
                    }
                if (e.type == KeyEventType.KeyDown) step(by)
                true
            }
    SettingsRow(glyph, title, detail, keys, onClick = { if (!touch) onReset() }) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            StepArrow(Glyph.ChevronLeft, canLower) { step(-1) }
            Text(
                value,
                Modifier.widthIn(min = valueWidth)
                    .then(if (touch) Modifier.clickable(onClickLabel = "Reset", onClick = onReset) else Modifier),
                fontSize = 14.sp,
                color = Palette.muted,
                textAlign = TextAlign.Center,
            )
            StepArrow(Glyph.ChevronRight, canRaise) { step(1) }
        }
    }
}

@Composable
private fun StepArrow(glyph: Glyph, enabled: Boolean, onClick: () -> Unit) {
    if (LocalTouch.current) MoveButton(glyph, enabled, onClick)
    else GlyphIcon(glyph, 22.dp, Palette.muted, Modifier.alpha(if (enabled) 1f else 0.35f))
}

@Composable
private fun RangeRow(
    title: String,
    detail: String,
    value: UInt,
    label: String,
    steps: Steps,
    default: UInt,
    glyph: Glyph? = null,
    valueWidth: Dp = 52.dp,
    onChange: ((UInt) -> UInt) -> Unit,
) {
    val reset = { onChange { default } }
    StepperRow(title, detail, label, glyph, valueWidth, value > steps.min, value < steps.max, reset) { by ->
        onChange { steps.nudge(it, by) }
    }
}

@Composable
private fun <T> ChoiceRow(
    title: String,
    detail: String,
    options: List<T>,
    label: String,
    default: T,
    glyph: Glyph? = null,
    valueWidth: Dp = 52.dp,
    onChange: ((T) -> T) -> Unit,
) {
    StepperRow(title, detail, label, glyph, valueWidth, onReset = { onChange { default } }) { by ->
        onChange { options.after(it, by) }
    }
}

@Composable
private fun DelayRow(detail: String, seconds: Int, default: Int, onChange: ((Int) -> Int) -> Unit) {
    val max = STEPS.skipDelayMax
    StepperRow(
        "Delay",
        detail,
        "%+d s".format(seconds),
        canLower = seconds > -max,
        canRaise = seconds < max,
        onReset = { onChange { default } },
    ) { by ->
        onChange { (it + by).coerceIn(-max, max) }
    }
}

@Composable
fun Value(text: String) {
    Text(text, fontSize = 14.sp, color = Palette.muted)
}

@Composable
fun Switch(on: Boolean) {
    Box(
        Modifier.width(40.dp)
            .height(24.dp)
            .background(if (on) Palette.text else Palette.tint(0.2f), CircleShape)
            .padding(3.dp),
        contentAlignment = if (on) Alignment.CenterEnd else Alignment.CenterStart,
    ) {
        Box(Modifier.size(18.dp).background(if (on) Palette.bg else Palette.text, CircleShape))
    }
}

@Composable
fun MoveButton(glyph: Glyph, enabled: Boolean, onClick: () -> Unit) {
    val label =
        when (glyph) {
            Glyph.ExpandLess -> "Move up"
            Glyph.ExpandMore -> "Move down"
            Glyph.Close -> "Remove"
            Glyph.ChevronLeft -> "Previous value"
            Glyph.ChevronRight -> "Next value"
            else -> glyph.name
        }
    if (LocalTouch.current) {
        TouchSurface(
            onClick = onClick,
            modifier = Modifier.size(44.dp).alpha(if (enabled) 1f else 0.35f).semantics { contentDescription = label },
            enabled = enabled,
            shape = CircleShape,
            color = Palette.surface,
            contentColor = Palette.text,
        ) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { GlyphIcon(glyph, 24.dp, Palette.text) }
        }
        return
    }
    FocusSurface(
        onClick,
        Modifier.size(44.dp).alpha(if (enabled) 1f else 0.35f).semantics { contentDescription = label },
        CircleShape,
        Palette.surface,
        Palette.text,
        Palette.tint(0.12f),
        enabled = enabled,
    ) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { GlyphIcon(glyph, 24.dp, Palette.text) }
    }
}

@Composable
fun SectionTitle(text: String) {
    Text(
        text,
        fontSize = 13.sp,
        fontWeight = FontWeight.SemiBold,
        color = Palette.muted,
        modifier = Modifier.padding(top = 8.dp),
    )
}

@Composable
fun Note(text: String) {
    Text(text, fontSize = 13.sp, color = Palette.muted)
}

@Composable
fun SettingsRow(
    glyph: Glyph?,
    title: String,
    detail: String,
    modifier: Modifier = Modifier,
    selected: Boolean = false,
    onClick: () -> Unit = {},
    leading: (@Composable () -> Unit)? = null,
    trailing: @Composable () -> Unit = {},
) {
    val touch = LocalTouch.current
    val shape = RoundedCornerShape(12.dp)
    val content: @Composable () -> Unit = {
        Row(
            if (touch) Modifier.fillMaxWidth().heightIn(min = 58.dp).padding(horizontal = 16.dp, vertical = 8.dp)
            else Modifier.fillMaxWidth().height(58.dp).padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            leading?.invoke()
            if (glyph != null) GlyphIcon(glyph, 22.dp, Palette.muted)
            Column(Modifier.weight(1f)) {
                Text(title, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = Palette.text, maxLines = 1)
                if (detail.isNotEmpty())
                    Text(detail, fontSize = 12.sp, color = Palette.muted, maxLines = if (touch) 3 else 1)
            }
            trailing()
        }
    }
    if (touch) {
        TouchSurface(
            onClick = onClick,
            modifier = modifier.fillMaxWidth(),
            shape = shape,
            color = if (selected) Palette.tint(0.10f) else Palette.surface,
            contentColor = Palette.text,
            content = content,
        )
        return
    }
    FocusSurface(
        onClick,
        modifier.fillMaxWidth(),
        shape,
        if (selected) Palette.tint(0.10f) else Palette.surface,
        Palette.text,
        Palette.tint(0.12f),
    ) {
        content()
    }
}
