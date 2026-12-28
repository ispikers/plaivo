package xyz.spikers.plaivo

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.LocalContentColor as M3ContentColor
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text as M3Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import uniffi.plaivo_ffi.Card as MediaCard
import uniffi.plaivo_ffi.HubList
import uniffi.plaivo_ffi.LetterStart
import uniffi.plaivo_ffi.Listing
import uniffi.plaivo_ffi.Row as MediaRow
import uniffi.plaivo_ffi.Section
import uniffi.plaivo_ffi.Sort
import uniffi.plaivo_ffi.gridColumns
import uniffi.plaivo_ffi.librarySorts

private const val PAGE = 120
private const val PREFETCH = 30
private val SEARCH_DEBOUNCE = 500.milliseconds
private val TOUCH_POSTER = 150.dp
private const val GRID_HEADER = "header"

private fun gridKeys(ids: List<String>) = listOf(GRID_HEADER) + ids

private fun cardKeys(cards: List<MediaCard>) = gridKeys(cards.map { it.id })

@Composable
private fun posterFocus(keys: List<String>, focusFirst: Boolean): KeptFocus {
    val first = remember { FocusRequester() }
    val any = keys.size > 1
    if (focusFirst) LaunchedEffect(any) { if (any) first.requestFocus() }
    val (tracked, restore) = keepFocus(keys, first, enterFromSide)
    val item: Modifier.(String, Int) -> Modifier =
        remember(tracked) { { key, index -> (if (index == 1) focusRequester(first) else this).tracked(key, index) } }
    return KeptFocus(item, restore)
}

@Composable
private fun PosterGrid(
    cards: List<MediaCard?>,
    keys: List<String>,
    play: (MediaCard) -> Unit,
    header: @Composable () -> Unit,
    focusFirst: Boolean = false,
    refreshing: Boolean = false,
    onRefresh: (() -> Unit)? = null,
    state: LazyGridState = rememberLazyGridState(),
) {
    if (LocalTouch.current) return TouchPosterGrid(cards, keys, play, header, refreshing, onRefresh, state)
    val (tracked, restore) = posterFocus(keys, focusFirst)
    LazyVerticalGrid(
        columns = GridCells.FixedSize(Dims.poster * LocalCardScale.current + LocalAppearance.current.gap),
        state = state,
        modifier = Modifier.fillMaxSize().then(restore),
        contentPadding = PaddingValues(start = Dims.edge - 7.dp, end = Dims.edge - 7.dp, top = 28.dp, bottom = 28.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        item(span = { GridItemSpan(maxLineSpan) }) {
            Box(Modifier.padding(start = 7.dp).tracked(GRID_HEADER, 0)) { header() }
        }
        items(cards.size, key = { keys[it + 1] }) { i ->
            val card = cards[i]
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
                MediaTile(card, wide = false, Modifier.tracked(keys[i + 1], i + 1)) { card?.let(play) }
            }
        }
    }
}

@Composable
internal fun touchColumns(width: Dp): Int {
    val card = TOUCH_POSTER * LocalCardScale.current
    val gap = LocalAppearance.current.gap
    return remember(width, card, gap) { gridColumns((width - Dims.gutter * 2).value, card.value, gap.value) }
}

@Composable
private fun TouchPosterGrid(
    cards: List<MediaCard?>,
    keys: List<String>,
    play: (MediaCard) -> Unit,
    header: @Composable () -> Unit,
    refreshing: Boolean,
    onRefresh: (() -> Unit)?,
    state: LazyGridState,
) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val columns = touchColumns(maxWidth)
        Refreshable(refreshing, onRefresh) {
            LazyVerticalGrid(
                columns = GridCells.Fixed(columns),
                state = state,
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(Dims.gutter),
                horizontalArrangement = Arrangement.spacedBy(LocalAppearance.current.gap),
                verticalArrangement = Arrangement.spacedBy(18.dp),
            ) {
                item(span = { GridItemSpan(maxLineSpan) }) { header() }
                items(cards.size, key = { keys[it + 1] }) { i ->
                    val card = cards[i]
                    MediaTile(card, wide = false, Modifier.fillMaxWidth()) { card?.let(play) }
                }
            }
        }
    }
}

@Composable
private fun Refreshable(refreshing: Boolean, onRefresh: (() -> Unit)?, content: @Composable () -> Unit) {
    if (onRefresh == null) content()
    else
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = onRefresh, modifier = Modifier.fillMaxSize()) {
            content()
        }
}

@Composable
fun Heading(text: String) {
    Text(text, fontSize = 24.sp, fontWeight = FontWeight.Bold, color = Palette.text)
}

enum class LibTab(val label: String) {
    Recommended("Recommended"),
    Browse("Browse"),
    Collections("Collections"),
}

@Composable
fun LibraryScreen(
    library: Section,
    tab: LibTab,
    onTab: (LibTab) -> Unit,
    open: (MediaCard) -> Unit,
    openRow: (MediaRow) -> Unit,
) {
    val sorts = remember { librarySorts() }
    var sort by remember { mutableStateOf(sorts.first().sort) }
    Column(Modifier.fillMaxSize()) {
        TabHeader(library.title, LibTab.entries.map { it.label }, tab.ordinal) { onTab(LibTab.entries[it]) }
        Box(Modifier.weight(1f)) {
            when (tab) {
                LibTab.Recommended -> Recommended(library, open, openRow)
                LibTab.Browse ->
                    PagedGrid(library.server, library.key, Listing.Items(sort), open, jump = sort == Sort.TITLE) {
                        status ->
                        SortRow(status, sorts.map { it.label }, sorts.indexOfFirst { it.sort == sort }) {
                            sort = sorts[it].sort
                        }
                    }
                LibTab.Collections -> PagedGrid(library.server, library.key, Listing.Collections, open) { Status(it) }
            }
        }
    }
}

@Composable
fun TabHeader(title: String, labels: List<String>, selected: Int, onSelect: (Int) -> Unit) {
    if (LocalTouch.current)
        Column(Modifier.padding(top = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Box(Modifier.padding(horizontal = Dims.gutter)) { Heading(title) }
            FilterChips(labels, selected, onSelect, Dims.gutter)
        }
    else
        Row(
            Modifier.padding(start = Dims.edge, end = Dims.edge, top = 24.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            Heading(title)
            Chips(labels, selected, onSelect)
        }
}

@Composable
fun SortRow(status: String, labels: List<String>, selected: Int, onSelect: (Int) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Status(status, Modifier.weight(1f))
        if (LocalTouch.current) SortMenu(labels, selected, onSelect) else Chips(labels, selected, onSelect)
    }
}

@Composable
private fun SortMenu(labels: List<String>, selected: Int, onSelect: (Int) -> Unit) {
    if (labels.isEmpty()) return
    var open by remember { mutableStateOf(false) }
    Box {
        FilterChip(
            selected = false,
            onClick = { open = true },
            label = { M3Text(labels.getOrNull(selected) ?: "Sort") },
            leadingIcon = { GlyphIcon(Glyph.Sort, 18.dp, M3ContentColor.current) },
        )
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            labels.forEachIndexed { i, label ->
                DropdownMenuItem(
                    text = { M3Text(label) },
                    onClick = {
                        open = false
                        onSelect(i)
                    },
                    trailingIcon =
                        if (i == selected) {
                            { GlyphIcon(Glyph.Check, 18.dp, M3ContentColor.current) }
                        } else null,
                )
            }
        }
    }
}

@Composable
private fun Recommended(library: Section, open: (MediaCard) -> Unit, openRow: (MediaRow) -> Unit) {
    var rows by remember { mutableStateOf<List<MediaRow>?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var loads by remember { mutableIntStateOf(0) }
    var refreshing by remember { mutableStateOf(false) }
    LaunchedEffect(loads) {
        if (loads == 0)
            io { runCatching { core.libraryHubs(library.server, library.key, library.movies, true) } }
                .onSuccess { if (it.isNotEmpty()) rows = it }
        io { runCatching { core.libraryHubs(library.server, library.key, library.movies, false) } }
            .onSuccess {
                rows = it
                error = null
            }
            .onFailure { if (rows == null) error = it.message }
        refreshing = false
    }
    val r = rows
    val message = error ?: if (r == null) "Loading…" else "Nothing to recommend yet"
    if (LocalTouch.current)
        Refreshable(
            refreshing,
            {
                refreshing = true
                loads++
            },
        ) {
            if (r.isNullOrEmpty())
                LazyColumn(Modifier.fillMaxSize()) { item { Box(Modifier.fillParentMaxSize()) { Message(message) } } }
            else TouchRows(r, open, openRow)
        }
    else if (r.isNullOrEmpty()) Message(message) else Rails(r, false, {}, {}, open, openRow, Modifier.fillMaxSize())
}

@Composable
private fun TouchRows(rows: List<MediaRow>, open: (MediaCard) -> Unit, openRow: (MediaRow) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(top = 12.dp)) { touchRows(rows, open, openRow) }
}

fun LazyListScope.touchRows(rows: List<MediaRow>, open: (MediaCard) -> Unit, openRow: (MediaRow) -> Unit) {
    items(rows, key = { it.id }) { row -> TouchRow(row, open, openRow) }
}

val MediaRow.id
    get() = "$title|$source"

@Composable
private fun TouchRow(row: MediaRow, open: (MediaCard) -> Unit, openRow: (MediaRow) -> Unit) {
    val playNow = LocalPlay.current
    Column(Modifier.padding(bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        val more = row.key.isNotEmpty()
        Row(
            Modifier.fillMaxWidth()
                .then(if (more) Modifier.clickable { openRow(row) } else Modifier)
                .padding(horizontal = Dims.gutter, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (row.resume) GlyphIcon(Glyph.PlayCircle, 18.dp, Palette.text)
            Text(
                row.title,
                fontSize = 17.sp,
                fontWeight = FontWeight.Bold,
                color = Palette.text,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            if (row.source.isNotEmpty()) Text(row.source, fontSize = 13.sp, color = Palette.muted, maxLines = 1)
            if (more) GlyphIcon(Glyph.ChevronRight, 20.dp, Palette.text)
        }
        LazyRow(
            contentPadding = PaddingValues(horizontal = Dims.gutter),
            horizontalArrangement = Arrangement.spacedBy(LocalAppearance.current.gap),
        ) {
            items(row.cards, key = { it.id }) { card ->
                MediaTile(card, row.wide) { if (row.resume) playNow(card.server, card.key) else open(card) }
            }
        }
    }
}

@Composable
fun HubListScreen(server: String, key: String, title: String, open: (MediaCard) -> Unit) {
    var list by remember { mutableStateOf<HubList?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var sort by remember { mutableStateOf<Sort?>(null) }
    var loads by remember { mutableIntStateOf(0) }
    var refreshing by remember { mutableStateOf(false) }
    LaunchedEffect(loads) {
        io { runCatching { core.hubList(server, key) } }
            .onSuccess {
                list = it
                if (loads == 0) sort = it.initial
                error = null
            }
            .onFailure { error = it.message }
        refreshing = false
    }
    val l = list
    val cards =
        remember(l, sort) {
            val order = l?.sorts?.firstOrNull { it.sort == sort }?.order
            (order?.map { l.cards[it.toInt()] } ?: l?.cards.orEmpty()).distinctBy { it.id }
        }
    val status =
        error
            ?: when {
                l == null -> "Loading…"
                cards.isEmpty() -> "Nothing here"
                else -> "${cards.size} items"
            }
    val labels = remember(l) { l?.sorts?.map { it.label }.orEmpty() }
    PosterGrid(
        cards,
        remember(cards) { cardKeys(cards) },
        open,
        focusFirst = true,
        refreshing = refreshing,
        onRefresh = {
            refreshing = true
            loads++
        },
        header = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Heading(title)
                SortRow(status, labels, l?.sorts?.indexOfFirst { it.sort == sort } ?: -1) { i ->
                    l?.let { sort = it.sorts[i].sort }
                }
            }
        },
    )
}

@Composable
fun CollectionScreen(server: String, key: String, title: String, open: (MediaCard) -> Unit) {
    PagedGrid(server, key, Listing.CollectionItems, open, focusFirst = true) { status ->
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Heading(title)
            Status(status)
        }
    }
}

private data class Wanted(val reloads: Int, val page: Int, val visible: IntRange)

@Stable
private class PagedCards(private val server: String, private val key: String, private val listing: Listing) {
    var cards by mutableStateOf<List<MediaCard?>>(emptyList())
        private set

    var total by mutableIntStateOf(-1)
        private set

    var error by mutableStateOf<String?>(null)
        private set

    var refreshing by mutableStateOf(false)
        private set

    private var reloads by mutableIntStateOf(0)
    private val loaded = HashSet<Int>()

    fun reload() {
        refreshing = true
        loaded.clear()
        reloads++
    }

    suspend fun load(visible: () -> IntRange) {
        var failed: Wanted? = null
        while (true) {
            val wanted =
                snapshotFlow {
                        val generation = reloads
                        val range = visible()
                        missing(range)?.let { Wanted(generation, it, range) }
                    }
                    .filterNotNull()
                    .first { it != failed }
            failed = if (fetch(wanted.page)) null else wanted
        }
    }

    private fun missing(visible: IntRange): Int? {
        if (0 !in loaded) return 0
        if (cards.isEmpty() || visible.isEmpty()) return null
        fun pages(from: Int, to: Int) = from.coerceIn(0, cards.lastIndex) / PAGE..to.coerceIn(0, cards.lastIndex) / PAGE
        return pages(visible.first, visible.last).firstOrNull { it !in loaded }
            ?: pages(visible.first - PREFETCH, visible.last + PREFETCH).firstOrNull { it !in loaded }
    }

    private suspend fun fetch(page: Int): Boolean {
        val start = page * PAGE
        val generation = reloads
        val result = io { runCatching { core.libraryPage(server, key, listing, start.toULong(), PAGE.toULong()) } }
        if (generation == reloads) refreshing = false
        return result.fold(
            { fetched ->
                val size = fetched.total.toInt()
                if (size != cards.size) loaded.clear()
                cards =
                    MutableList(size) { cards.getOrNull(it) }
                        .apply {
                            fetched.cards.forEachIndexed { i, card -> if (start + i < size) set(start + i, card) }
                        }
                total = size
                loaded += page
                error = null
                true
            },
            {
                error = it.message
                false
            },
        )
    }
}

private fun positions(first: Int?, last: Int?) = if (first == null || last == null) IntRange.EMPTY else first - 1..<last

@Composable
fun PagedGrid(
    server: String,
    key: String,
    listing: Listing,
    open: (MediaCard) -> Unit,
    focusFirst: Boolean = false,
    jump: Boolean = false,
    header: @Composable (String) -> Unit,
) {
    val paged = remember(server, key, listing) { PagedCards(server, key, listing) }
    val asList = LocalAppearance.current.list
    val list by rememberUpdatedState(asList)
    val gridState = rememberLazyGridState()
    val listState = rememberLazyListState()
    LaunchedEffect(paged) {
        paged.load {
            if (list)
                listState.layoutInfo.visibleItemsInfo.let { positions(it.firstOrNull()?.index, it.lastOrNull()?.index) }
            else
                gridState.layoutInfo.visibleItemsInfo.let { positions(it.firstOrNull()?.index, it.lastOrNull()?.index) }
        }
    }
    var target by remember(paged) { mutableStateOf<Int?>(null) }
    val total = paged.total
    LaunchedEffect(target, total) {
        val index = target ?: return@LaunchedEffect
        if (total < 0) return@LaunchedEffect
        val item = index.coerceAtMost(total - 1) + 1
        if (asList) listState.scrollToItem(item) else gridState.scrollToItem(item)
        target = null
    }
    var letters by remember(paged) { mutableStateOf<List<LetterStart>>(emptyList()) }
    LaunchedEffect(paged, jump) {
        if (jump) io { runCatching { core.titleLetters(server, key) } }.onSuccess { letters = it }
    }
    val current =
        remember(letters, asList) {
            derivedStateOf {
                val first = (if (asList) listState.firstVisibleItemIndex else gridState.firstVisibleItemIndex) - 1
                letters.lastOrNull { it.start.toLong() <= first.coerceAtLeast(0) }
            }
        }
    val status =
        paged.error
            ?: when {
                total < 0 -> "Loading…"
                total == 0 && listing == Listing.Collections -> "No collections"
                total == 0 && listing is Listing.Watchlist -> "Nothing on your watchlist"
                total == 0 -> "Nothing here"
                else -> "$total items"
            }
    val cards = paged.cards
    val keys = remember(cards.size) { gridKeys(List(cards.size) { it.toString() }) }
    Row(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f)) {
            if (asList)
                PosterList(
                    cards,
                    keys,
                    open,
                    { header(status) },
                    focusFirst,
                    paged.refreshing,
                    paged::reload,
                    listState,
                )
            else
                PosterGrid(
                    cards,
                    keys,
                    open,
                    { header(status) },
                    focusFirst,
                    paged.refreshing,
                    paged::reload,
                    gridState,
                )
        }
        if (jump) JumpBar(letters, { current.value }) { target = it.start.toInt() }
    }
}

@Composable
private fun JumpBar(letters: List<LetterStart>, current: () -> LetterStart?, onJump: (LetterStart) -> Unit) {
    val touch = LocalTouch.current
    val selected = current()
    val jump by rememberUpdatedState(onJump)
    val drag =
        if (touch)
            Modifier.pointerInput(letters) {
                if (letters.isEmpty()) return@pointerInput
                awaitEachGesture {
                    var last = -1
                    fun pick(y: Float) {
                        val i = (y / size.height * letters.size).toInt().coerceIn(0, letters.size - 1)
                        if (i != last) {
                            last = i
                            jump(letters[i])
                        }
                    }
                    val down = awaitFirstDown()
                    down.consume()
                    pick(down.position.y)
                    do {
                        val event = awaitPointerEvent()
                        event.changes.forEach { it.consume() }
                        event.changes.firstOrNull()?.let { pick(it.position.y) }
                    } while (event.changes.any { it.pressed })
                }
            }
        else Modifier
    Column(Modifier.fillMaxHeight().width(28.dp).padding(vertical = 12.dp).then(drag)) {
        letters.forEach { letter ->
            val on = letter == selected
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                if (touch)
                    Box(
                        Modifier.requiredSize(22.dp)
                            .background(if (on) Palette.text else Color.Transparent, CircleShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        JumpLetter(letter.letter, if (on) Palette.bg else Palette.text)
                    }
                else
                    FocusSurface(
                        { onJump(letter) },
                        Modifier.requiredSize(22.dp),
                        CircleShape,
                        if (on) Palette.text else Color.Transparent,
                        if (on) Palette.bg else Palette.text,
                        if (on) Palette.text else Palette.tint(0.16f),
                        ringInset = (-2).dp,
                    ) {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            JumpLetter(letter.letter, if (on) Palette.bg else Palette.text)
                        }
                    }
            }
        }
    }
}

@Composable
private fun JumpLetter(letter: String, color: Color) {
    Text(letter, fontSize = 11.sp, fontWeight = FontWeight.SemiBold, color = color)
}

@Composable
private fun Status(text: String, modifier: Modifier = Modifier) {
    Text(text, fontSize = 13.sp, color = Palette.muted, modifier = modifier)
}

@Composable
fun Chips(labels: List<String>, selected: Int, onSelect: (Int) -> Unit) {
    if (LocalTouch.current) return FilterChips(labels, selected, onSelect)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        labels.forEachIndexed { i, label ->
            val on = i == selected
            FocusSurface(
                { onSelect(i) },
                Modifier.height(36.dp),
                CircleShape,
                if (on) Palette.text else Palette.surface,
                if (on) Palette.bg else Palette.text,
                if (on) Palette.text else Palette.tint(0.12f),
                ringInset = (-3).dp,
                outline = if (on) Palette.text else Palette.outline,
            ) {
                Box(Modifier.fillMaxHeight().padding(horizontal = 16.dp), contentAlignment = Alignment.Center) {
                    Text(label, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

@Composable
private fun FilterChips(labels: List<String>, selected: Int, onSelect: (Int) -> Unit, inset: Dp = 0.dp) {
    Row(
        Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = inset),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        labels.forEachIndexed { i, label ->
            FilterChip(selected = i == selected, onClick = { onSelect(i) }, label = { M3Text(label) })
        }
    }
}

@Composable
fun FullPage(onBack: () -> Unit, content: @Composable () -> Unit) {
    Dialog(
        onDismissRequest = onBack,
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        Box(Modifier.fillMaxSize().background(Palette.bg)) {
            content()
            ToastHost()
        }
    }
}

@Composable
private fun PosterList(
    cards: List<MediaCard?>,
    keys: List<String>,
    play: (MediaCard) -> Unit,
    header: @Composable () -> Unit,
    focusFirst: Boolean,
    refreshing: Boolean,
    onRefresh: () -> Unit,
    state: LazyListState,
) {
    val touch = LocalTouch.current
    val look = LocalAppearance.current
    val focus = if (touch) null else posterFocus(keys, focusFirst)
    fun Modifier.track(key: String, index: Int) = focus?.tracked?.invoke(this, key, index) ?: this
    val menu = LocalCardMenu.current
    val shape = RoundedCornerShape(12.dp)
    val scale = (look.listPoster.value - 70f) / 50f
    Refreshable(refreshing, if (touch) onRefresh else null) {
        LazyColumn(
            modifier = Modifier.fillMaxSize().then(focus?.restore ?: Modifier),
            state = state,
            contentPadding =
                if (touch) PaddingValues(Dims.gutter) else PaddingValues(horizontal = Dims.edge, vertical = 28.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            item(key = GRID_HEADER) { Box(Modifier.track(GRID_HEADER, 0).padding(bottom = 10.dp)) { header() } }
            items(cards.size, key = { keys[it + 1] }) { i ->
                val card = cards[i]
                val onClick = { if (card != null) play(card) }
                val onLongClick = card?.let { c -> menu?.let { { it(c.menuTarget) } } }
                if (touch)
                    Box(
                        Modifier.fillMaxWidth()
                            .clip(shape)
                            .combinedClickable(onLongClick = onLongClick, onClick = onClick)
                    ) {
                        ListRow(card, look, scale)
                    }
                else
                    FocusSurface(
                        onClick,
                        Modifier.fillMaxWidth().track(keys[i + 1], i + 1),
                        shape,
                        Palette.bg,
                        Palette.text,
                        Palette.tint(0.08f),
                        onLongClick = onLongClick,
                    ) {
                        ListRow(card, look, scale)
                    }
            }
        }
    }
}

@Composable
private fun ListRow(card: MediaCard?, look: Appearance, scale: Float) {
    Row(Modifier.padding(8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(
            Modifier.width(look.listPoster)
                .aspectRatio(2f / 3f)
                .clip(RoundedCornerShape(8.dp))
                .background(Palette.surface)
        ) {
            AsyncImage(
                model = card?.image,
                contentDescription = card?.title,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
            if (card?.watched == true && look.watchedIndicators) {
                Box(
                    Modifier.align(Alignment.TopEnd).padding(4.dp).size(20.dp).background(Palette.text, CircleShape),
                    contentAlignment = Alignment.Center,
                ) {
                    GlyphIcon(Glyph.Check, 14.dp, Palette.bg)
                }
            }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                card?.title.orEmpty(),
                fontSize = (13 + 3 * scale).sp,
                fontWeight = FontWeight.SemiBold,
                color = Palette.text,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                card?.meta.orEmpty(),
                fontSize = (10 + 3 * scale).sp,
                color = Palette.muted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                card?.summary.orEmpty(),
                fontSize = (10 + 3 * scale).sp,
                lineHeight = ((10 + 3 * scale) * 1.3f).sp,
                color = Palette.tint(0.5f),
                maxLines = look.summaryLines,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

private fun searchStatus(searching: Boolean, query: String, results: List<MediaCard>) =
    when {
        searching -> "Searching…"
        query.isNotBlank() && results.isEmpty() -> "No results"
        else -> ""
    }

@Composable
private fun SearchHeader(
    query: String,
    recent: List<String>,
    status: String,
    suggested: Boolean,
    onPick: (String) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        // on TV the picked chip holds focus, so the chips can't disappear once there is a query
        if (recent.isNotEmpty() && (query.isEmpty() || !LocalTouch.current)) {
            SectionTitle("Recent searches")
            Chips(recent, recent.indexOf(query)) { onPick(recent[it]) }
        }
        if (suggested) SectionTitle("Suggested for you") else if (status.isNotEmpty()) Status(status)
    }
}

@Composable
fun SearchScreen(
    recent: List<String>,
    suggestions: List<MediaCard>,
    onSearched: (String) -> Unit,
    open: (MediaCard) -> Unit,
) {
    val query = rememberTextFieldState()
    var results by remember { mutableStateOf<List<MediaCard>>(emptyList()) }
    var searching by remember { mutableStateOf(false) }
    var focused by remember { mutableStateOf(false) }
    LaunchedEffect(query) {
        snapshotFlow { query.text.trim().toString() }
            .collectLatest { q ->
                if (q.isEmpty()) {
                    searching = false
                    results = emptyList()
                    return@collectLatest
                }
                searching = true
                delay(SEARCH_DEBOUNCE)
                // cancelling io {} waits for the blocking call, which would hold up the next search
                results = background.async { io { core.search(q) } }.await()
                searching = false
            }
    }
    val typed = query.text.trim().toString()
    val cards = if (typed.isEmpty()) suggestions else results
    val keyboard = LocalSoftwareKeyboardController.current
    val header: @Composable () -> Unit = {
        SearchHeader(
            typed,
            recent,
            searchStatus(searching, typed, results),
            suggested = typed.isEmpty() && suggestions.isNotEmpty(),
        ) {
            query.setTextAndPlaceCursorAtEnd(it)
            keyboard?.hide()
        }
    }
    val openCard = { card: MediaCard ->
        if (typed.isNotEmpty()) onSearched(typed)
        open(card)
    }
    if (LocalTouch.current) return TouchSearch(query, cards, header, openCard)
    PosterGrid(
        cards,
        remember(cards) { cardKeys(cards) },
        openCard,
        header = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                BasicTextField(
                    query,
                    Modifier.widthIn(max = 520.dp).fillMaxWidth().onFocusChanged { focused = it.isFocused },
                    lineLimits = TextFieldLineLimits.SingleLine,
                    textStyle = TextStyle(fontSize = 16.sp, color = Palette.text),
                    cursorBrush = SolidColor(Palette.text),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    onKeyboardAction = {},
                    decorator = { field ->
                        Row(
                            Modifier.height(44.dp)
                                .background(Palette.surface, CircleShape)
                                .border(
                                    BorderStroke(
                                        if (focused) 2.dp else 1.dp,
                                        if (focused) Palette.text else Palette.outline,
                                    ),
                                    CircleShape,
                                )
                                .padding(horizontal = 16.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            GlyphIcon(Glyph.Search, 20.dp, Palette.muted)
                            Box(Modifier.weight(1f)) {
                                if (query.text.isEmpty())
                                    Text("Search movies and shows", fontSize = 16.sp, color = Palette.muted)
                                field()
                            }
                        }
                    },
                )
                header()
            }
        },
    )
}

@Composable
private fun TouchSearch(
    query: TextFieldState,
    cards: List<MediaCard>,
    header: @Composable () -> Unit,
    open: (MediaCard) -> Unit,
) {
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(Unit) {
        focus.requestFocus()
        keyboard?.show()
    }
    Column(Modifier.fillMaxSize()) {
        OutlinedTextField(
            query,
            modifier =
                Modifier.fillMaxWidth()
                    .padding(start = Dims.gutter, end = Dims.gutter, top = 12.dp)
                    .focusRequester(focus),
            placeholder = { M3Text("Search movies and shows") },
            leadingIcon = { GlyphIcon(Glyph.Search, 20.dp, Palette.muted) },
            lineLimits = TextFieldLineLimits.SingleLine,
            shape = CircleShape,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            onKeyboardAction = { keyboard?.hide() },
        )
        Box(Modifier.weight(1f)) { PosterGrid(cards, remember(cards) { cardKeys(cards) }, open, header) }
    }
}
