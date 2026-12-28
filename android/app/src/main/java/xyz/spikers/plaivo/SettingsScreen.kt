package xyz.spikers.plaivo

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
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.TextFieldState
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
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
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
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.tv.material3.LocalTextStyle
import androidx.tv.material3.Text
import coil3.SingletonImageLoader
import kotlinx.coroutines.flow.drop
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
import uniffi.plaivo_ffi.ServerSections
import uniffi.plaivo_ffi.Service
import uniffi.plaivo_ffi.Settings
import uniffi.plaivo_ffi.SkipMode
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
import uniffi.plaivo_ffi.qualityLabel
import uniffi.plaivo_ffi.serverSummary
import uniffi.plaivo_ffi.serviceLabel
import uniffi.plaivo_ffi.settingSteps
import uniffi.plaivo_ffi.skipModeLabel
import uniffi.plaivo_ffi.subtitleColors
import uniffi.plaivo_ffi.subtitleModeLabel
import uniffi.plaivo_ffi.themeLabel
import uniffi.plaivo_ffi.trackerStatusLabel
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

class SubtitleStyle(val color: Int, val backgroundAlpha: Int, val outline: Boolean, val scale: Float, val lift: Float)

val Settings.subtitleStyle
    get() =
        SubtitleStyle(
            (subtitleColor.toIntOrNull(16) ?: 0xFFFFFF) or 0xFF000000.toInt(),
            subtitleBackground.coerceAtMost(100u).toInt() * 255 / 100,
            subtitleOutline > 0u,
            subtitleSize.toFloat() / 100f,
            subtitleLift.toFloat() / 100f,
        )

@Composable
private fun SubtitlePreview(s: Settings) {
    val style = s.subtitleStyle
    val color = Color(style.color)
    val size = (16f * style.scale).sp
    val text = "Subtitles will look like this"
    Box(
        Modifier.fillMaxWidth().height(PREVIEW_HEIGHT).clip(RoundedCornerShape(12.dp)).background(Color(0xFF242833)),
        contentAlignment = Alignment.BottomCenter,
    ) {
        Box(
            Modifier.padding(bottom = 10.dp + PREVIEW_HEIGHT * style.lift)
                .background(Color.Black.copy(alpha = style.backgroundAlpha / 255f))
                .padding(horizontal = 6.dp)
        ) {
            if (style.outline)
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
fun ChoiceModal(title: String, onDismiss: () -> Unit, content: @Composable ColumnScope.(FocusRequester) -> Unit) {
    val touch = LocalTouch.current
    val first = remember { FocusRequester() }
    MenuFrame(title, "", rememberScrollState(), false, onDismiss, onDismiss) { content(first) }
    if (!touch) LaunchedEffect(Unit) { first.requestFocus() }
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
private val SUBTITLE_OUTLINES = listOf(0u, DEFAULTS.subtitleOutline)
private val LANGUAGES = languages()
private val ANY_LANGUAGES = listOf(Language("", languageName(""))) + LANGUAGES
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
    ids.joinToString { id -> libraries.firstOrNull { it.id == id }?.title ?: "Missing library" }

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

private fun Any?.strings() = (this as Array<*>).map { it as String }

private val LanguageDraftSaver =
    Saver<Pair<Int?, LanguageRule>?, ArrayList<Any?>>(
        save = { d ->
            d?.let { (i, r) ->
                arrayListOf(
                    i,
                    r.libraries.toTypedArray(),
                    r.audio.toTypedArray(),
                    r.subtitles.toTypedArray(),
                    r.subtitleMode,
                )
            }
        },
        restore = {
            (it[0] as Int?) to LanguageRule(it[1].strings(), it[2].strings(), it[3].strings(), it[4] as SubtitleMode)
        },
    )

private val PlaybackDraftSaver =
    Saver<Pair<Int?, PlaybackRule>?, ArrayList<Any?>>(
        save = { d -> d?.let { (i, r) -> arrayListOf(i, r.libraries.toTypedArray(), r.shader, r.quality?.toLong()) } },
        restore = { (it[0] as Int?) to PlaybackRule(it[1].strings(), it[2] as String?, (it[3] as Long?)?.toUInt()) },
    )

@Composable
private fun Page(title: String, modifier: Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(pagePadding(LocalTouch.current)),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Heading(title)
        content()
    }
}

@Composable
private fun LazyPage(title: String, modifier: Modifier, state: LazyListState, content: LazyListScope.() -> Unit) {
    LazyColumn(
        modifier.fillMaxSize(),
        state,
        pagePadding(LocalTouch.current),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item { Heading(title) }
        content()
    }
}

private fun pagePadding(touch: Boolean) =
    if (touch) PaddingValues(horizontal = Dims.gutter, vertical = 16.dp)
    else PaddingValues(horizontal = Dims.edge, vertical = 28.dp)

@Composable
fun BackWhen(enabled: () -> Boolean, onBack: () -> Unit) {
    BackHandler(enabled(), onBack)
}

@Composable
fun SettingsScreen(
    servers: List<ServerInfo>,
    home: ServerInfo?,
    settings: Settings,
    libraries: List<Section>,
    groups: List<ServerSections>,
    loadingServers: Boolean,
    signInExpired: Boolean,
    onEdit: ((Settings) -> Settings) -> Unit,
    onSignOut: () -> Unit,
    onPlexSignIn: () -> Unit,
    onServersChanged: () -> Unit,
    onServerShown: () -> Unit,
    connections: Boolean = false,
) {
    val context = LocalContext.current
    val touch = LocalTouch.current
    val scope = rememberCoroutineScope()
    val qualities = remember { core.qualities() }
    val defaultQuality = qualityLabel(settings.quality, null)
    var category by rememberSaveable { mutableStateOf(if (connections) Category.General else null) }
    LaunchedEffect(connections) { if (connections) category = Category.General }
    var draft by rememberSaveable(stateSaver = LanguageDraftSaver) { mutableStateOf(null) }
    var playbackDraft by rememberSaveable(stateSaver = PlaybackDraftSaver) { mutableStateOf(null) }
    fun qualityName(kbps: UInt?) = if (kbps == null) "Default · $defaultQuality" else qualityLabel(kbps, null)
    var openers by rememberSaveable { mutableStateOf(emptyMap<Category?, String>()) }
    var navigated by remember { mutableStateOf(false) }
    var focused by remember { mutableStateOf(false) }
    var cacheCleared by remember { mutableStateOf(false) }
    val first = remember { FocusRequester() }
    val restored = remember { FocusRequester() }
    var picker by rememberSaveable { mutableStateOf<Picker?>(null) }
    fun go(c: Category?) {
        navigated = true
        category = c
    }
    fun leave(from: String) {
        openers = openers + (category to from)
    }
    fun enter(c: Category, from: String = c.name) {
        openers = openers - c + (category to from)
        go(c)
    }
    var jellyfin by remember { mutableStateOf(core.jellyfinServers()) }
    val addServerFocus = remember { FocusRequester() }
    var adding by rememberSaveable { mutableStateOf(false) }
    if (adding) {
        AddServerScreen(
            onBack = { adding = false },
            takeFocus = true,
            onAdded = {
                jellyfin = core.jellyfinServers()
                onServersChanged()
            },
            onDone = { adding = false },
        )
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
        LicensesScreen { licenses = false }
        return
    }
    BackWhen({ category != null && (focused || touch) }) { go(category?.parent) }
    LaunchedEffect(category) {
        if (navigated && !touch && (category !in openers || !restored.requestFocus())) first.requestFocus()
    }
    fun Modifier.takeFocus(take: Boolean) = if (take) focusRequester(first) else this
    @Composable
    fun ServerRow(id: String, name: String, libraries: List<String>, modifier: Modifier) {
        val hidden = id in settings.hiddenServers
        SettingsRow(
            Glyph.Server,
            name,
            remember(settings, libraries, loadingServers) { serverSummary(settings, id, libraries, loadingServers) },
            modifier,
            onClick = {
                onEdit { hideServer(it, id, !hidden) }
                if (hidden) onServerShown()
            },
        ) {
            Switch(!hidden)
        }
    }
    fun Modifier.opener(key: String) = if (openers[category] == key) focusRequester(restored) else this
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
                    val url = remember { TextFieldState(settings.watchRelay) }
                    val edit by rememberUpdatedState(onEdit)
                    LaunchedEffect(url) {
                        snapshotFlow { url.text.trim().toString() }
                            .drop(1)
                            .collect { v -> edit { it.copy(watchRelay = v) } }
                    }
                    Field(url, "https://relay.example.com", KeyboardType.Uri, ImeAction.Done, close)
                    if (url.text.isNotBlank() && !validRelay(url.text.toString()))
                        Note("That address isn't valid. It needs to start with http:// or https://")
                }
            }
        Picker.Quality ->
            ChoiceModal("Default quality", close) { focus ->
                val original = qualities.none { it.kbps == settings.quality }
                PickRow(qualityLabel(0u, null), "Direct play, no transcoding", original, focus) {
                    onEdit { it.copy(quality = 0u) }
                    close()
                }
                qualities.forEach { q ->
                    PickRow(q.label, q.bitrate, q.kbps == settings.quality, focus) {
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
                .onFailure { Messages.toast("Could not save to your account: ${it.message}") }
        }
    }
    fun toggleLanguage(code: String, subtitles: Boolean) {
        draft =
            draft?.let { (index, r) ->
                val order = if (subtitles) r.subtitles else r.audio
                val next = if (code in order) order - code else order + code
                index to if (subtitles) r.copy(subtitles = next) else r.copy(audio = next)
            }
    }
    fun pickLanguage(code: String, subtitles: Boolean) = editLanguages {
        if (subtitles) it.copy(subtitles = code) else it.copy(audio = code)
    }
    key(category) {
        val title = category?.title ?: "Settings"
        val page = Modifier.onFocusChanged { focused = it.hasFocus }.restoreFromSide()
        when (category) {
            null ->
                Page(title, page) {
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
                                        "Default quality: $defaultQuality · Autoplay ${onOff(settings.autoplayNext)}"
                                    Category.Services ->
                                        Service.entries.joinToString(" · ") {
                                            "${serviceLabel(it)}: ${trackerStatusLabel(trackers.getValue(it))}"
                                        }
                                    Category.Downloads -> "Auto-remove watched ${onOff(settings.autoRemoveWatched)}"
                                    Category.Advanced -> "Image cache · Debug logging ${onOff(settings.debugLogging)}"
                                    Category.About -> "Version ${BuildConfig.VERSION_NAME}"
                                }
                            SettingsRow(
                                c.glyph,
                                c.title,
                                summary,
                                modifier = Modifier.takeFocus(c == Category.General).opener(c.name),
                                onClick = {
                                    if (c == Category.AudioSubtitles) syncLanguages()
                                    enter(c)
                                },
                            ) {
                                GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                            }
                        }
                }
            Category.General ->
                Page(title, page) {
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
                        Modifier.opener(Category.Libraries.name),
                        onClick = { enter(Category.Libraries) },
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
                    val signedIn = core.signedIn()
                    if (signedIn)
                        SettingsRow(
                            Glyph.Person,
                            "Plex",
                            if (signInExpired) "Sign-in expired" else plexName ?: "Signed in",
                        )
                    if (!signedIn || signInExpired)
                        SettingsRow(
                            Glyph.Person,
                            if (signedIn) "Sign in again" else "Sign in with Plex",
                            if (touch) "Sign in with your browser" else "Link this device at plex.tv/link",
                            onClick = onPlexSignIn,
                        )
                    if (signedIn)
                        SettingsRow(
                            Glyph.Logout,
                            "Sign out of Plex",
                            "Removes this device's Plex sign-in",
                            onClick = onSignOut,
                        )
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
                                        addServerFocus.requestFocus()
                                    }
                                }
                            }
                        }
                    }
                    SettingsRow(
                        Glyph.Add,
                        "Add Jellyfin server",
                        "Sign in with a username and password, or Quick Connect",
                        Modifier.focusRequester(addServerFocus).opener("add"),
                        onClick = {
                            leave("add")
                            adding = true
                        },
                    ) {
                        GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                    }
                }
            Category.Libraries ->
                Page(title, page) {
                    val ids = remember(groups) { groups.flatMap { g -> g.sections.map { it.id } } }
                    groups.forEachIndexed { g, group ->
                        key(group.server) {
                            val libs = group.sections
                            val siblings = libs.map { it.id }
                            val serverFocus = remember { FocusRequester() }
                            ServerRow(
                                group.server,
                                group.name,
                                siblings,
                                Modifier.focusRequester(serverFocus).takeFocus(g == 0),
                            )
                            if (group.server !in settings.hiddenServers)
                                libs.forEachIndexed { i, lib ->
                                    key(lib.id) {
                                        val hidden = lib.id in settings.hiddenLibraries
                                        Row(
                                            Modifier.padding(start = if (touch) 0.dp else 24.dp),
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            SettingsRow(
                                                if (lib.movies) Glyph.Movie else Glyph.Tv,
                                                lib.title,
                                                if (hidden) "Hidden" else "Shown",
                                                Modifier.weight(1f),
                                                onClick = {
                                                    val collapses =
                                                        siblings.all { it == lib.id || it in settings.hiddenLibraries }
                                                    if (!touch && !hidden && collapses) serverFocus.requestFocus()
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
                            Spacer(Modifier.height(8.dp))
                        }
                    }
                    if (groups.isEmpty())
                        SettingsRow(
                            Glyph.Sort,
                            "No libraries yet",
                            "Libraries appear here once your servers load",
                            Modifier.takeFocus(true),
                        )
                }
            Category.Appearance ->
                Page(title, page) {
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
            Category.Playback ->
                Page(title, page) {
                    SectionTitle("Video")
                    SettingsRow(
                        Glyph.HighQuality,
                        "Default quality",
                        defaultQuality,
                        Modifier.takeFocus(true),
                        onClick = { picker = Picker.Quality },
                    )
                    SectionTitle("Overrides")
                    settings.playbackRules.forEachIndexed { i, r ->
                        SettingsRow(
                            Glyph.Sort,
                            ruleTargets(r.libraries, libraries),
                            r.quality?.let { "Quality: ${qualityName(it)}" } ?: "Uses your defaults",
                            Modifier.opener("rule$i"),
                            onClick = {
                                playbackDraft = i to r
                                enter(Category.PlaybackOverride, "rule$i")
                            },
                        ) {
                            GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                        }
                    }
                    SettingsRow(
                        Glyph.Add,
                        "Add override",
                        "Pick libraries and the quality to use",
                        Modifier.opener("add"),
                        onClick = {
                            playbackDraft = null to PlaybackRule(emptyList(), null, null)
                            enter(Category.PlaybackOverride, "add")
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
                        if (touch) "Double-tap the left or right side of the video" else "Left and right on the remote",
                        settings.seekSmall,
                        "${settings.seekSmall} s",
                        STEPS.seekSmall,
                        DEFAULTS.seekSmall,
                    ) { next ->
                        onEdit { it.copy(seekSmall = next(it.seekSmall)) }
                    }
                    RangeRow(
                        "Large step",
                        if (touch) "Fast-forward and rewind keys"
                        else "Holding left or right, and fast-forward or rewind",
                        settings.seekLarge,
                        "${settings.seekLarge} s",
                        STEPS.seekLarge,
                        DEFAULTS.seekLarge,
                    ) { next ->
                        onEdit { it.copy(seekLarge = next(it.seekLarge)) }
                    }
                }
            Category.PlaybackOverride ->
                Page(title, page) {
                    playbackDraft?.let { (index, r) ->
                        val targeted = r.libraries.isNotEmpty()
                        SettingsRow(
                            null,
                            "Libraries",
                            ruleTargets(r.libraries, libraries).ifEmpty { "None" },
                            Modifier.takeFocus(true).opener(Category.PlaybackOverrideLibraries.name),
                            onClick = { enter(Category.PlaybackOverrideLibraries) },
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
                                    go(Category.Playback)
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
                                    go(Category.Playback)
                                },
                            )
                    }
                }
            Category.PlaybackOverrideLibraries ->
                Page(title, page) {
                    playbackDraft?.let { (index, r) ->
                        LibraryPicker(libraries, r.libraries, { Modifier.takeFocus(it) }) {
                            playbackDraft = index to r.copy(libraries = it)
                        }
                    }
                }
            Category.AudioSubtitles ->
                Page(title, page) {
                    SectionTitle("Languages")
                    SettingsRow(
                        null,
                        "Audio language",
                        languageName(settings.audioLanguage),
                        Modifier.takeFocus(true).opener(Category.AudioLanguage.name),
                        onClick = { enter(Category.AudioLanguage) },
                    ) {
                        GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                    }
                    SettingsRow(
                        null,
                        "Subtitle language",
                        languageName(settings.subtitleLanguage),
                        Modifier.opener(Category.SubtitleLanguage.name),
                        onClick = { enter(Category.SubtitleLanguage) },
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
                            Modifier.opener("rule$i"),
                            onClick = {
                                draft = i to r
                                enter(Category.Override, "rule$i")
                            },
                        ) {
                            GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                        }
                    }
                    SettingsRow(
                        Glyph.Add,
                        "Add override",
                        "Pick libraries and the languages to use",
                        Modifier.opener("add"),
                        onClick = {
                            draft = null to LanguageRule(emptyList(), emptyList(), emptyList(), SubtitleMode.ALWAYS)
                            enter(Category.Override, "add")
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
                Page(title, page) {
                    draft?.let { (index, r) ->
                        val targeted = r.libraries.isNotEmpty()
                        SettingsRow(
                            null,
                            "Libraries",
                            ruleTargets(r.libraries, libraries).ifEmpty { "None" },
                            Modifier.takeFocus(true).opener(Category.OverrideLibraries.name),
                            onClick = { enter(Category.OverrideLibraries) },
                        ) {
                            GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                        }
                        SettingsRow(
                            null,
                            "Audio languages",
                            r.audio.joinToString { languageName(it) }.ifEmpty { "Account default" },
                            Modifier.opener(Category.OverrideAudio.name),
                            onClick = { enter(Category.OverrideAudio) },
                        ) {
                            GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                        }
                        SettingsRow(
                            null,
                            "Subtitle languages",
                            r.subtitles.joinToString { languageName(it) }.ifEmpty { "Account default" },
                            Modifier.opener(Category.OverrideSubtitles.name),
                            onClick = { enter(Category.OverrideSubtitles) },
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
                                    go(Category.AudioSubtitles)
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
                                    go(Category.AudioSubtitles)
                                },
                            )
                    }
                }
            Category.OverrideLibraries ->
                Page(title, page) {
                    draft?.let { (index, r) ->
                        LibraryPicker(libraries, r.libraries, { Modifier.takeFocus(it) }) {
                            draft = index to r.copy(libraries = it)
                        }
                    }
                }
            Category.OverrideAudio,
            Category.OverrideSubtitles ->
                draft?.let { (_, r) ->
                    val subtitles = category == Category.OverrideSubtitles
                    val order = if (subtitles) r.subtitles else r.audio
                    LazyPage(title, page, rememberLazyListState()) {
                        itemsIndexed(LANGUAGES, key = { _, l -> l.code }) { i, l ->
                            val at = order.indexOf(l.code)
                            SettingsRow(
                                null,
                                l.name,
                                "",
                                Modifier.takeFocus(i == 0),
                                at >= 0,
                                { toggleLanguage(l.code, subtitles) },
                            ) {
                                if (at >= 0) Value("${at + 1}")
                            }
                        }
                    }
                }
            Category.AudioLanguage,
            Category.SubtitleLanguage -> {
                val subtitles = category == Category.SubtitleLanguage
                val current = if (subtitles) settings.subtitleLanguage else settings.audioLanguage
                val target = ANY_LANGUAGES.indexOfFirst { it.code == current }.coerceAtLeast(0)
                LazyPage(title, page, rememberLazyListState(target)) {
                    itemsIndexed(ANY_LANGUAGES, key = { _, l -> l.code }) { i, l ->
                        val selected = l.code == current
                        SettingsRow(
                            null,
                            l.name,
                            "",
                            Modifier.takeFocus(i == target),
                            selected,
                            { pickLanguage(l.code, subtitles) },
                        ) {
                            if (selected) GlyphIcon(Glyph.Check, 20.dp, Palette.text)
                        }
                    }
                }
            }
            Category.Services ->
                Page(title, page) {
                    Service.entries.forEach { s ->
                        val status = trackers.getValue(s)
                        SectionTitle(serviceLabel(s))
                        if (!status.configured) {
                            SettingsRow(
                                Glyph.Person,
                                serviceLabel(s),
                                "Not configured in this build",
                                Modifier.takeFocus(s == Service.entries.first()),
                            )
                            return@forEach
                        }
                        SettingsRow(
                            Glyph.Person,
                            "Account",
                            trackerStatusLabel(status),
                            Modifier.takeFocus(s == Service.entries.first()).opener(s.name),
                            onClick = {
                                if (status.signedIn) {
                                    editTrackers { core.trackerSignOut(s) }
                                } else {
                                    leave(s.name)
                                    connecting = s
                                }
                            },
                        ) {
                            Value(if (status.signedIn) "Disconnect" else "Connect")
                        }
                        SettingsRow(
                            Glyph.Check,
                            "Scrobble",
                            "Send what you watch to ${serviceLabel(s)}",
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
            Category.Downloads ->
                Page(title, page) {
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
            Category.Advanced ->
                Page(title, page) {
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
            Category.About ->
                Page(title, page) {
                    SectionTitle("Plaivo")
                    SettingsRow(
                        Glyph.PlayCircle,
                        "Plaivo",
                        "Version ${BuildConfig.VERSION_NAME}",
                        Modifier.takeFocus(true),
                    )
                    SettingsRow(
                        Glyph.Info,
                        "Open-source licenses",
                        "Kotlin, AndroidX, Media3 and the Rust crates",
                        Modifier.opener("licenses"),
                        onClick = {
                            leave("licenses")
                            licenses = true
                        },
                    ) {
                        GlyphIcon(Glyph.ChevronRight, 22.dp, Palette.muted)
                    }
                    Note("Plaivo uses Trakt but is not endorsed or certified by Trakt.")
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
    SettingsRow(glyph, title, detail, keys, onClick = onReset.takeUnless { touch }) {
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
    onClick: (() -> Unit)? = null,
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
                    Text(
                        detail,
                        fontSize = 12.sp,
                        lineHeight = 1.2.em,
                        color = Palette.muted,
                        maxLines = if (touch) 3 else 1,
                    )
            }
            trailing()
        }
    }
    val color = if (selected) Palette.tint(0.10f) else Palette.surface
    if (touch) {
        if (onClick == null) TouchSurface(modifier.fillMaxWidth(), shape, color, Palette.text, content = content)
        else
            TouchSurface(
                onClick = onClick,
                modifier = modifier.fillMaxWidth(),
                shape = shape,
                color = color,
                contentColor = Palette.text,
                content = content,
            )
        return
    }
    FocusSurface(onClick ?: {}, modifier.fillMaxWidth(), shape, color, Palette.text, Palette.tint(0.12f)) { content() }
}
