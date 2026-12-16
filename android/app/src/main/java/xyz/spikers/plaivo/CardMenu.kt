package xyz.spikers.plaivo

import android.content.Intent
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.tv.material3.Text
import kotlinx.coroutines.launch
import uniffi.plaivo_ffi.Action
import uniffi.plaivo_ffi.Card as MediaCard
import uniffi.plaivo_ffi.DownloadScope
import uniffi.plaivo_ffi.ItemKind
import uniffi.plaivo_ffi.ItemMenu
import uniffi.plaivo_ffi.actionLabel
import uniffi.plaivo_ffi.discoverId

private enum class MenuPage {
    Main,
    Versions,
    Info,
    Rate,
}

private val INFO_STEP = 120.dp
private val MENU_PEEK = 34.dp
private val CONFIRM_KEYS = setOf(Key.DirectionCenter, Key.Enter, Key.NumPadEnter)

private val Action.glyph
    get() =
        when (this) {
            Action.FROM_START -> Glyph.Replay
            Action.MARK_WATCHED -> Glyph.Check
            Action.MARK_UNWATCHED -> Glyph.Remove
            Action.CLEAR_PROGRESS -> Glyph.Close
            Action.TRAILER -> Glyph.Movie
            Action.RATE -> Glyph.StarBorder
            Action.VERSIONS -> Glyph.Layers
            Action.FILE_INFO -> Glyph.HighQuality
            Action.DOWNLOAD -> Glyph.Download
            Action.ADD_TO_WATCHLIST -> Glyph.BookmarkAdd
            Action.REMOVE_FROM_WATCHLIST -> Glyph.Bookmark
            Action.DETAILS -> Glyph.Info
            Action.SEASON -> Glyph.Tv
        }

private fun downloadScopes(kind: ItemKind) =
    when (kind) {
        ItemKind.MOVIE -> listOf("Download movie" to DownloadScope.ITEM)
        ItemKind.EPISODE ->
            listOf(
                "Download episode" to DownloadScope.ITEM,
                "Download season" to DownloadScope.SEASON,
                "Download show" to DownloadScope.SHOW,
            )
        ItemKind.SEASON -> listOf("Download season" to DownloadScope.ITEM, "Download show" to DownloadScope.SHOW)
        ItemKind.SHOW -> listOf("Download show" to DownloadScope.ITEM)
        else -> emptyList()
    }

@Composable
fun CardMenu(card: MediaCard, onDismiss: () -> Unit, onChanged: () -> Unit, onDetails: (() -> Unit)?) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val entries by DownloadQueue.entries.collectAsState()
    val saved = entries.any { it.server == card.server && it.key == card.key }
    var menu by remember { mutableStateOf<ItemMenu?>(null) }
    var failed by remember { mutableStateOf<String?>(null) }
    var page by remember { mutableStateOf(MenuPage.Main) }
    var pressed by remember { mutableStateOf(false) }
    val first = remember { FocusRequester() }
    val local = remember(card.server) { card.server != discoverId() }
    LaunchedEffect(card) {
        suspend fun load(cached: Boolean, watchlisted: Boolean = false) = io {
            runCatching { core.itemMenu(card.server, card.key, cached, watchlisted) }
        }
        load(cached = true).onSuccess { menu = it }
        load(cached = false).onSuccess { menu = it }.onFailure { failed = it.message }
        if (io { core.onWatchlist(card.server, card.key) })
            load(cached = true, watchlisted = true).onSuccess { menu = it }
    }
    fun player(key: String = card.key, extras: Intent.() -> Unit = {}) {
        context.startActivity(
            Intent(context, PlayerActivity::class.java)
                .putExtra("server", card.server)
                .putExtra("key", key)
                .apply(extras)
        )
        onDismiss()
    }
    var busy by remember { mutableStateOf(false) }
    fun run(action: Action) {
        if (busy) return
        busy = true
        scope.launch {
            val result = io { runCatching { core.menuAction(card.server, card.key, action) } }
            Toast.makeText(context, result.getOrElse { "Could not update: ${it.message}" }, Toast.LENGTH_SHORT).show()
            if (result.isSuccess) onChanged()
            onDismiss()
        }
    }
    fun rate(stars: UByte?) {
        if (busy) return
        busy = true
        scope.launch {
            val result = io { runCatching { core.rate(card.server, card.key, stars) } }
            Toast.makeText(
                    context,
                    result.fold(
                        { stars?.let { "Rated $it of 5" } ?: "Rating cleared" },
                        { "Could not rate: ${it.message}" },
                    ),
                    Toast.LENGTH_SHORT,
                )
                .show()
            onDismiss()
        }
    }
    val touch = LocalTouch.current
    val scroll = remember(page) { ScrollState(0) }
    MenuFrame(
        card.title,
        card.subtitle,
        scroll,
        page != MenuPage.Main,
        { page = MenuPage.Main },
        onDismiss,
        Modifier.onPreviewKeyEvent { e ->
            if (touch || e.key !in CONFIRM_KEYS) return@onPreviewKeyEvent false
            when (e.type) {
                KeyEventType.KeyDown ->
                    if (e.nativeKeyEvent.repeatCount == 0) {
                        pressed = true
                        false
                    } else !pressed
                KeyEventType.KeyUp -> !pressed
                else -> false
            }
        },
    ) {
        val m = menu
        when (page) {
            MenuPage.Main -> {
                var focus = true
                fun mod() = if (focus) Modifier.focusRequester(first).also { focus = false } else Modifier
                if (m == null)
                    Text(failed?.let { "Could not load: $it" } ?: "Loading…", fontSize = 14.sp, color = Palette.muted)
                m?.actions?.forEach { a ->
                    when (a) {
                        Action.DETAILS ->
                            onDetails?.let { details ->
                                SettingsRow(
                                    a.glyph,
                                    actionLabel(a),
                                    "",
                                    mod(),
                                    onClick = {
                                        details()
                                        onDismiss()
                                    },
                                )
                            }
                        Action.SEASON -> Unit
                        Action.DOWNLOAD ->
                            if (saved) {
                                SettingsRow(
                                    Glyph.Close,
                                    "Remove download",
                                    "Deletes it from this device",
                                    mod(),
                                    onClick = {
                                        background.launch { core.removeDownload(card.server, card.key) }
                                        onDismiss()
                                    },
                                )
                            } else {
                                downloadScopes(card.kind).forEach { (label, s) ->
                                    SettingsRow(
                                        Glyph.Download,
                                        label,
                                        "",
                                        mod(),
                                        onClick = {
                                            download(context, card, s)
                                            onDismiss()
                                        },
                                    )
                                }
                            }
                        else ->
                            SettingsRow(
                                a.glyph,
                                actionLabel(a),
                                "",
                                mod(),
                                onClick = {
                                    when (a) {
                                        Action.FROM_START -> player { putExtra("fromStart", true) }
                                        Action.TRAILER -> m.trailerKey?.let { player(it) }
                                        Action.RATE -> page = MenuPage.Rate
                                        Action.VERSIONS -> page = MenuPage.Versions
                                        Action.FILE_INFO -> page = MenuPage.Info
                                        else -> run(a)
                                    }
                                },
                            )
                    }
                }
                if (local && downloadScopes(card.kind).isNotEmpty() && (!Watch.inRoom || Watch.state?.host == true)) {
                    SettingsRow(
                        Glyph.Group,
                        "Watch together",
                        if (Watch.inRoom) "Plays it for everyone in the room" else "Starts a room and plays it there",
                        mod(),
                        onClick = {
                            Watch.share(card)
                            onDismiss()
                        },
                    )
                }
            }
            MenuPage.Versions ->
                m?.versions?.forEachIndexed { i, version ->
                    SettingsRow(
                        Glyph.Layers,
                        version.label,
                        version.value,
                        if (i == 0) Modifier.focusRequester(first) else Modifier,
                        onClick = { player { putExtra("version", i) } },
                    )
                }
            MenuPage.Info -> {
                val step = with(LocalDensity.current) { INFO_STEP.toPx() }
                SettingsRow(
                    Glyph.ChevronLeft,
                    "Back",
                    "",
                    Modifier.focusRequester(first).onKeyEvent { e ->
                        val by =
                            when (e.key) {
                                Key.DirectionDown -> step
                                Key.DirectionUp -> -step
                                else -> return@onKeyEvent false
                            }
                        if (e.type == KeyEventType.KeyDown) scope.launch { scroll.animateScrollBy(by) }
                        true
                    },
                    onClick = { page = MenuPage.Main },
                )
                m?.fileInfo?.forEach { line ->
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                        modifier = if (line.header) Modifier.padding(top = 8.dp) else Modifier,
                    ) {
                        Text(
                            line.label,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = if (line.header) Palette.text else Palette.muted,
                            modifier = Modifier.width(96.dp),
                        )
                        Text(line.value, fontSize = 13.sp, color = Palette.text)
                    }
                }
            }
            MenuPage.Rate -> {
                val current = m?.stars?.toInt() ?: 0
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    (1..5).forEach { n ->
                        StarButton(
                            n <= current,
                            (if (n == maxOf(current, 1)) Modifier.focusRequester(first) else Modifier).semantics {
                                contentDescription = "Rate $n of 5"
                            },
                        ) {
                            rate(n.toUByte())
                        }
                    }
                }
                if (current > 0) SettingsRow(Glyph.Close, "Clear rating", "", onClick = { rate(null) })
            }
        }
        if (!touch) LaunchedEffect(page, menu != null) { runCatching { first.requestFocus() } }
    }
}

@OptIn(ExperimentalFoundationApi::class)
private class PeekNext(private val margin: Float) : BringIntoViewSpec {
    override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float {
        val below = offset + size + margin - containerSize
        return if (offset < margin) offset - margin else below.coerceAtLeast(0f)
    }
}

private fun Modifier.scrollbar(scroll: ScrollState) = drawWithContent {
    drawContent()
    if (scroll.viewportSize == 0 || scroll.maxValue == 0) return@drawWithContent
    val inset = 6.dp.toPx()
    val width = 4.dp.toPx()
    val track = size.height - inset * 2
    val thumb = track * size.height / (size.height + scroll.maxValue)
    val top = inset + (track - thumb) * scroll.value / scroll.maxValue
    drawRoundRect(
        Palette.tint(0.4f),
        Offset(size.width - width - 6.dp.toPx(), top),
        Size(width, thumb),
        CornerRadius(width / 2),
    )
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun MenuFrame(
    title: String,
    subtitle: String,
    scroll: ScrollState,
    subpage: Boolean,
    onBack: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val shape = RoundedCornerShape(16.dp)
    val rows = Arrangement.spacedBy(10.dp)
    val header: @Composable () -> Unit = {
        Text(title, fontSize = 18.sp, fontWeight = FontWeight.Bold, color = Palette.text, maxLines = 1)
        if (subtitle.isNotEmpty()) Text(subtitle, fontSize = 13.sp, color = Palette.muted, maxLines = 1)
    }
    val window = LocalWindowInfo.current.containerSize
    val maxHeight = with(LocalDensity.current) { window.height.toDp() } * 0.85f
    if (!LocalTouch.current)
        Dialog(onDismissRequest = { if (subpage) onBack() else onDismiss() }) {
            Column(
                modifier
                    .width(460.dp)
                    .heightIn(max = maxHeight)
                    .background(Palette.bg, shape)
                    .border(1.dp, Palette.outline, shape)
                    .padding(vertical = 14.dp)
            ) {
                Column(Modifier.padding(horizontal = 20.dp, vertical = 6.dp), verticalArrangement = rows) { header() }
                val density = LocalDensity.current
                val spec = remember(density) { PeekNext(with(density) { MENU_PEEK.toPx() }) }
                CompositionLocalProvider(LocalBringIntoViewSpec provides spec) {
                    Column(
                        Modifier.weight(1f, fill = false)
                            .scrollbar(scroll)
                            .verticalScroll(scroll)
                            .padding(horizontal = 20.dp, vertical = 6.dp),
                        verticalArrangement = rows,
                        content = content,
                    )
                }
            }
        }
    else
        ModalBottomSheet(
            onDismissRequest = onDismiss,
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = Palette.bg,
        ) {
            BackHandler(subpage, onBack)
            Column(
                modifier.scrollbar(scroll).verticalScroll(scroll).padding(Dims.gutter, 0.dp, Dims.gutter, 16.dp),
                verticalArrangement = rows,
            ) {
                header()
                content()
            }
        }
}

@Composable
private fun StarButton(filled: Boolean, modifier: Modifier, onClick: () -> Unit) {
    if (LocalTouch.current)
        return Tap(onClick, modifier.size(52.dp), CircleShape, Palette.surface, Palette.text) {
            GlyphIcon(if (filled) Glyph.Star else Glyph.StarBorder, 28.dp, Palette.text)
        }
    FocusSurface(onClick, modifier.size(52.dp), CircleShape, Palette.surface, Palette.text, Palette.tint(0.12f)) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            GlyphIcon(if (filled) Glyph.Star else Glyph.StarBorder, 28.dp, Palette.text)
        }
    }
}
