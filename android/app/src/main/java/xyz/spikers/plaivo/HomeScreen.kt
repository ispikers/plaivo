package xyz.spikers.plaivo

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.tv.material3.Text
import coil3.SingletonImageLoader
import coil3.compose.AsyncImage
import coil3.compose.LocalPlatformContext
import coil3.request.ImageRequest
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import uniffi.plaivo_ffi.Card as MediaCard
import uniffi.plaivo_ffi.DownloadState
import uniffi.plaivo_ffi.Home
import uniffi.plaivo_ffi.ItemKind
import uniffi.plaivo_ffi.Row as MediaRow
import uniffi.plaivo_ffi.ServerInfo

private val SPOTLIGHT_DEBOUNCE = 150.milliseconds
private const val CROSSFADE_MS = 280

private val keepScroll =
    object : BringIntoViewSpec {
        override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float) = 0f
    }

private val centerFocused =
    object : BringIntoViewSpec {
        override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float) =
            offset - (containerSize - size) / 2f
    }

class Retry(val running: Boolean, val run: () -> Unit)

@Immutable data class HomeKey(val refresh: Int, val hidden: List<String>, val order: List<String>)

@Composable
fun HomeScreen(
    server: ServerInfo?,
    serversLoaded: Boolean,
    noServer: String,
    retry: Retry,
    addServer: (() -> Unit)?,
    home: HomeRows,
    key: HomeKey,
    takeFocus: Boolean,
    onFocusTaken: () -> Unit,
    play: (MediaCard) -> Unit,
    openRow: (MediaRow) -> Unit,
    openDownloads: () -> Unit,
) {
    LoadHome(home, server, serversLoaded, key)
    var messageFocused by remember { mutableStateOf(false) }
    val messageTookFocus = {
        messageFocused = true
        onFocusTaken()
    }
    when {
        server == null && serversLoaded ->
            Message(noServer, openDownloads, retry, addServer, takeFocus, messageTookFocus)
        home.rows.isEmpty() ->
            home.error?.let {
                Message(it, openDownloads, retry, takeFocus = takeFocus, onFocusTaken = messageTookFocus)
            } ?: Message("Loading…")
        else ->
            Spotlight(
                home.rows,
                takeFocus || messageFocused,
                {
                    messageFocused = false
                    onFocusTaken()
                },
                play,
                openRow,
            )
    }
}

class HomeRows {
    var rows by mutableStateOf<List<MediaRow>>(emptyList())
        private set

    var hero by mutableStateOf<List<MediaCard>>(emptyList())
        private set

    var suggestions by mutableStateOf<List<MediaCard>>(emptyList())
        private set

    var error by mutableStateOf<String?>(null)
        private set

    var loads by mutableIntStateOf(0)
        private set

    private var loadedFor: HomeKey? = null

    private fun show(home: Home, resume: MediaRow?) {
        rows = listOfNotNull(resume) + home.rows
        hero = home.hero
        suggestions = home.suggestions
    }

    suspend fun load(server: ServerInfo, discovered: State<Boolean>, key: HomeKey) {
        if (loadedFor == key) return
        val early = !discovered.value
        fetch(server)
        if (early && error != null) {
            snapshotFlow { discovered.value }.first { it }
            fetch(server)
        }
        loaded(key)
    }

    fun loaded(key: HomeKey) {
        loadedFor = key
        loads++
    }

    private suspend fun fetch(server: ServerInfo) {
        val id = server.id
        if (rows.isEmpty()) {
            val cached = withContinue(cached = true) { core.home(id, true) }
            cached.onSuccess { if (it.rows.isNotEmpty()) show(it, io { core.continueRow(id) }) }
        }
        withContinue(cached = false) { core.home(id, false) }
            .onSuccess {
                show(it, io { core.continueRow(id) })
                error = null
            }
            .onFailure {
                val offline = io { core.serverOffline(id) }
                if (offline) show(Home(emptyList(), emptyList(), emptyList()), io { core.continueRow(id) })
                if (rows.isEmpty()) error = if (offline) "Can't reach ${server.name} right now." else it.message
            }
    }

    private suspend fun withContinue(cached: Boolean, home: () -> Home) = coroutineScope {
        io { core.servers() }.forEach { launch { io { core.refreshContinue(it.id, cached) } } }
        io { runCatching(home) }
    }
}

@Composable
internal fun LoadHome(home: HomeRows, server: ServerInfo?, serversLoaded: Boolean, key: HomeKey) {
    val discovered = rememberUpdatedState(serversLoaded)
    LaunchedEffect(home, server, key) { if (server == null) home.loaded(key) else home.load(server, discovered, key) }
}

@Composable
fun Message(
    text: String,
    openDownloads: (() -> Unit)? = null,
    retry: Retry? = null,
    addServer: (() -> Unit)? = null,
    takeFocus: Boolean = false,
    onFocusTaken: () -> Unit = {},
) {
    val first = remember { FocusRequester() }
    Column(
        Modifier.fillMaxSize().focusRequester(first),
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(text, Modifier.padding(horizontal = 24.dp), color = Palette.muted, textAlign = TextAlign.Center)
        if (addServer != null) ActionButton("Add a Jellyfin server", addServer)
        if (retry != null) {
            val label =
                if (addServer != null) if (retry.running) "Checking…" else "Check again"
                else if (retry.running) "Retrying…" else "Retry"
            ActionButton(label, retry.run)
        }
        if (openDownloads != null) WatchDownloads(openDownloads)
    }
    if (takeFocus && !LocalTouch.current) LaunchedEffect(Unit) { if (first.requestFocus()) onFocusTaken() }
}

@Composable
private fun WatchDownloads(open: () -> Unit) {
    val entries = DownloadQueue.entries.collectAsStateWithLifecycle()
    val any by remember { derivedStateOf { entries.value.any { it.state == DownloadState.DONE } } }
    if (any) ActionButton("Watch your downloads", open)
}

@Composable
fun Spotlight(
    rows: List<MediaRow>,
    takeFocus: Boolean,
    onFocusTaken: () -> Unit,
    play: (MediaCard) -> Unit,
    openRow: (MediaRow) -> Unit,
) {
    var focused by remember { mutableStateOf(rows.first().cards.firstOrNull()) }
    var shown by remember { mutableStateOf(focused) }
    var backdrop by remember { mutableStateOf(focused?.backdrop) }
    val context = LocalPlatformContext.current
    LaunchedEffect(focused) {
        delay(SPOTLIGHT_DEBOUNCE)
        val card = focused
        shown = card
        val url = card?.backdrop
        if (url != null) SingletonImageLoader.get(context).execute(ImageRequest.Builder(context).data(url).build())
        backdrop = url
    }
    Box(Modifier.fillMaxSize()) {
        Crossfade(backdrop, animationSpec = tween(CROSSFADE_MS), label = "backdrop") { url ->
            if (url != null)
                AsyncImage(
                    model = url,
                    contentDescription = null,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
        }
        Box(
            Modifier.fillMaxSize()
                .background(
                    Brush.horizontalGradient(
                        0f to Palette.bg.copy(alpha = 0.86f),
                        0.56f to Palette.bg.copy(alpha = 0.32f),
                        1f to Color.Transparent,
                    )
                )
        )
        Box(
            Modifier.fillMaxSize()
                .background(
                    Brush.verticalGradient(
                        0f to Color.Black.copy(alpha = 0.45f),
                        0.38f to Color.Transparent,
                        1f to Palette.bg.copy(alpha = 0.96f),
                    )
                )
        )
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val railHeight = maxHeight * 0.52f
            val top = maxHeight * 0.075f
            Info(
                shown,
                Modifier.align(Alignment.TopStart)
                    .padding(start = Dims.edge, top = top)
                    .width(maxWidth * 0.57f)
                    .height(maxHeight - railHeight - top - 8.dp),
            )
            Rails(
                rows,
                takeFocus,
                onFocusTaken,
                { focused = it },
                play,
                openRow,
                Modifier.align(Alignment.BottomStart).fillMaxWidth().height(railHeight),
            )
            Clock(Modifier.align(Alignment.TopEnd).padding(end = Dims.edge, top = top))
        }
    }
}

@Composable
private fun Clock(modifier: Modifier) {
    Text(
        rememberClockText(),
        modifier = modifier,
        style =
            TextStyle(
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                color = Palette.text,
                shadow = Shadow(Color.Black.copy(alpha = 0.5f), blurRadius = 12f),
            ),
    )
}

@Composable
private fun Info(card: MediaCard?, modifier: Modifier) {
    Crossfade(card, animationSpec = tween(CROSSFADE_MS), modifier = modifier, label = "info") { c ->
        if (c == null) return@Crossfade
        Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.Bottom)) {
            Text(
                c.title,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style =
                    TextStyle(
                        fontSize = 30.sp,
                        fontWeight = FontWeight.Bold,
                        color = Palette.text,
                        shadow = Shadow(Color.Black.copy(alpha = 0.5f), blurRadius = 12f),
                    ),
            )
            val meta =
                listOf(c.subtitle.takeIf { c.kind == ItemKind.EPISODE }, c.meta)
                    .filterNot { it.isNullOrEmpty() }
                    .joinToString(" · ")
            if (meta.isNotEmpty())
                Text(
                    meta,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                    color = Palette.text,
                )
            if (c.summary.isNotEmpty()) {
                Text(
                    c.summary,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                    fontSize = 15.sp,
                    lineHeight = 1.34.em,
                    color = Palette.text.copy(alpha = 0.78f),
                )
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun Rails(
    rows: List<MediaRow>,
    takeFocus: Boolean,
    onFocusTaken: () -> Unit,
    onFocus: (MediaCard) -> Unit,
    play: (MediaCard) -> Unit,
    openRow: (MediaRow) -> Unit,
    modifier: Modifier,
) {
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val playNow = LocalPlay.current
    var active by remember { mutableStateOf(rows.firstOrNull()?.id) }
    val first = remember { FocusRequester() }
    LaunchedEffect(takeFocus) {
        if (takeFocus) {
            if (first.requestFocus()) onFocusTaken()
        }
    }
    val top = rows.firstOrNull()?.id
    LaunchedEffect(top) { if (rows.getOrNull(1)?.id == active) list.scrollToItem(0) }
    val rowKeys = remember(rows) { rows.map { it.id } }
    val rowFocus = keepFocus(rowKeys, first, enterFromSide)
    val trackRow = rowFocus.tracked
    CompositionLocalProvider(LocalBringIntoViewSpec provides keepScroll) {
        LazyColumn(
            state = list,
            modifier = modifier.testTag("rails").then(rowFocus.restore),
            contentPadding = PaddingValues(top = 12.dp, bottom = 400.dp),
            userScrollEnabled = false,
        ) {
            itemsIndexed(rows, key = { _, row -> row.id }) { index, row ->
                Column(
                    Modifier.onFocusChanged {
                        if (it.hasFocus && active != row.id) {
                            active = row.id
                            scope.launch { list.animateScrollToItem(index) }
                        }
                    }
                ) {
                    val dimmed = remember(row.id) { derivedStateOf { active != row.id } }
                    val dim = { dimmed.value }
                    val header = Modifier.graphicsLayer { alpha = if (dimmed.value) 0.54f else 1f }
                    Row(
                        Modifier.padding(start = Dims.edge).height(30.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (row.resume) GlyphIcon(Glyph.PlayCircle, 18.dp, Palette.text, header)
                        Text(row.title, fontSize = 17.sp, color = Palette.text, modifier = header.alignByBaseline())
                        if (row.source.isNotEmpty())
                            Text(
                                row.source,
                                fontSize = 12.sp,
                                color = Palette.muted,
                                modifier = Modifier.alignByBaseline(),
                            )
                    }
                    val cardKeys = remember(row.cards) { row.cards.map { it.id } }
                    val (tracked, restore) = keepFocus(cardKeys, restoreFrom = enterAcross)
                    CompositionLocalProvider(LocalBringIntoViewSpec provides centerFocused) {
                        LazyRow(
                            modifier = Modifier.fillMaxWidth().trackRow(row.id, index).then(restore),
                            contentPadding = PaddingValues(horizontal = Dims.edge, vertical = 6.dp),
                            horizontalArrangement = Arrangement.spacedBy(LocalAppearance.current.gap),
                        ) {
                            itemsIndexed(row.cards, key = { _, c -> c.id }) { i, card ->
                                MediaTile(
                                    card,
                                    row.wide,
                                    modifier =
                                        (if (index == 0 && i == 0) Modifier.focusRequester(first) else Modifier)
                                            .tracked(card.id, i),
                                    dim = dim,
                                    onFocus = { onFocus(card) },
                                ) {
                                    if (row.resume) playNow(card.server, card.key) else play(card)
                                }
                            }
                            if (row.more && row.key.isNotEmpty())
                                item(key = "see-all") { SeeAll(row.wide, dim) { openRow(row) } }
                        }
                    }
                }
            }
        }
    }
}
