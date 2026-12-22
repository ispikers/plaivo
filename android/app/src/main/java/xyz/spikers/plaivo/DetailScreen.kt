package xyz.spikers.plaivo

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.LocalContentColor
import androidx.tv.material3.LocalTextStyle
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import uniffi.plaivo_ffi.Action
import uniffi.plaivo_ffi.Card as MediaCard
import uniffi.plaivo_ffi.CastMember
import uniffi.plaivo_ffi.Detail
import uniffi.plaivo_ffi.EpisodeStep
import uniffi.plaivo_ffi.ItemKind
import uniffi.plaivo_ffi.RatingSource
import uniffi.plaivo_ffi.Related
import uniffi.plaivo_ffi.Row as MediaRow
import uniffi.plaivo_ffi.discoverId

private val rowShape = RoundedCornerShape(10.dp)

enum class Step {
    Previous,
    Next,
}

private val TV_WIDTH = 960.dp
private const val SHELF = "shelf"
private const val FIRST_ROW = "related/0"
private const val SUMMARY_LINES = 4

private enum class HeroAction {
    WatchTogether,
    Trailer,
    Watched,
    More;

    fun label(d: Detail) =
        when (this) {
            WatchTogether -> "Watch together"
            Trailer -> "Play trailer"
            Watched -> if (d.watched) "Mark as unwatched" else "Mark as watched"
            More -> "More"
        }
}

@Composable
fun DetailScreen(
    server: String,
    key: String,
    refresh: Int,
    open: (MediaCard) -> Unit,
    openRow: (MediaRow) -> Unit,
    openPerson: (server: String, id: String, name: String) -> Unit,
    person: String? = null,
    step: ((key: String) -> Unit)? = null,
    onChanged: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val play = LocalPlay.current
    val actions = rememberItemActions(onChanged)
    var detail by remember { mutableStateOf<Detail?>(null) }
    var loadedFor by remember { mutableStateOf<String?>(null) }
    var carried by remember { mutableStateOf<Detail?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var season by remember { mutableStateOf<String?>(null) }
    var episodes by remember { mutableStateOf<List<MediaCard>>(emptyList()) }
    var episodesOf by remember { mutableStateOf<String?>(null) }
    var related by remember { mutableStateOf<Related?>(null) }
    var relatedFor by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    val discover = remember { discoverId() }
    fun fetch(cached: Boolean) =
        if (person != null) core.person(server, key, person, cached) else core.detail(server, key, cached)
    fun show(next: Detail) {
        val prev = detail
        if (loadedFor != key) {
            carried = prev?.takeIf { it.server == discover && next.server != discover }
            season = null
        }
        val owned = carried
        detail =
            when {
                owned != null ->
                    next.copy(
                        title = owned.title,
                        logo = owned.logo,
                        backdrop = owned.backdrop,
                        summary = owned.summary,
                        genres = owned.genres,
                        ratings = owned.ratings,
                        info = owned.info,
                        cast = owned.cast,
                    )
                prev != null &&
                    prev.kind == ItemKind.EPISODE &&
                    next.kind == ItemKind.EPISODE &&
                    prev.server == next.server &&
                    prev.showKey == next.showKey -> next.copy(logo = prev.logo, backdrop = prev.backdrop)
                else -> next
            }
        loadedFor = key
        error = null
    }
    LaunchedEffect(key, refresh) {
        if (loadedFor != key) io { runCatching { fetch(true) } }.onSuccess { show(it) }
        io { runCatching { fetch(false) } }
            .onSuccess { show(it) }
            .onFailure {
                if (loadedFor != key) {
                    detail = null
                    error = it.message
                }
            }
    }
    val d = detail
    val chosen = season ?: d?.season
    LaunchedEffect(d?.server, d?.kind, d?.showKey ?: d?.key, refresh) {
        if (d == null) return@LaunchedEffect
        io { runCatching { core.related(d.server, d.key) } }
            .onSuccess {
                related = it
                relatedFor = d.key
            }
    }
    LaunchedEffect(chosen, refresh) {
        val srv = d?.server
        if (chosen == null || srv == null) return@LaunchedEffect
        if (episodesOf != chosen) {
            io { runCatching { core.episodes(srv, chosen, true) } }
                .onSuccess { episodes = it }
                .onFailure { episodes = emptyList() }
            episodesOf = chosen
        }
        io { runCatching { core.episodes(srv, chosen, false) } }.onSuccess { episodes = it }
    }
    val touch = LocalTouch.current
    val list = rememberLazyListState()
    LaunchedEffect(d != null) {
        if (d == null || touch) return@LaunchedEffect
        val layout = snapshotFlow { list.layoutInfo }.first { it.totalItemsCount > 0 }
        val rows = if (d.kind == ItemKind.PERSON) d.rows.size else 0
        if (rows > 0 && layout.visibleItemsInfo.none { it.key == FIRST_ROW })
            list.scrollToItem(layout.totalItemsCount - rows, 1 - layout.viewportSize.height)
        focus.requestFocus()
    }
    val stepper = step != null && d?.kind == ItemKind.EPISODE && d.showKey != null
    var stepMap by remember { mutableStateOf<Map<String, EpisodeStep>>(emptyMap()) }
    var stepped by remember { mutableStateOf<Step?>(null) }
    val previousFocus = remember { FocusRequester() }
    val nextFocus = remember { FocusRequester() }
    LaunchedEffect(stepper, d?.server, d?.showKey) {
        if (!stepper) return@LaunchedEffect
        val show = d.showKey
        io {
                runCatching { core.episodeSteps(d.server, show, true) }
                    .recoverCatching { core.episodeSteps(d.server, show, false) }
                    .getOrNull()
            }
            ?.let { found -> stepMap = found.associateBy { it.key } }
    }
    val target = stepMap[key]
    LaunchedEffect(target) {
        val n = target ?: return@LaunchedEffect
        if (touch || stepped == null) return@LaunchedEffect
        val order =
            if (stepped == Step.Next) listOf(n.next to nextFocus, n.previous to previousFocus)
            else listOf(n.previous to previousFocus, n.next to nextFocus)
        order.firstOrNull { it.first != null }?.second?.requestFocus()
    }
    val steps: @Composable (Modifier) -> Unit = { modifier ->
        EpisodeSteps(target, previousFocus, nextFocus, modifier) { k, f ->
            stepped = f
            step?.invoke(k)
        }
    }
    if (d == null) return Message(error ?: "Loading…")
    val isPerson = d.kind == ItemKind.PERSON
    val toggleWatched: () -> Unit = {
        actions.menuAction(d.server, d.key, if (d.watched) Action.MARK_UNWATCHED else Action.MARK_WATCHED)
    }
    val window = LocalWindowInfo.current.containerSize
    val portrait = touch && window.width < window.height
    val sideInfo = d.info.isNotEmpty() && (!touch || with(LocalDensity.current) { window.width.toDp() } >= TV_WIDTH)
    val edge = if (portrait) Dims.gutter else Dims.edge
    val screenH = with(LocalDensity.current) { window.height.toDp() }
    var hint by remember { mutableStateOf<HeroAction?>(null) }
    val onHint = { action: HeroAction, focused: Boolean ->
        if (focused) hint = action else if (hint == action) hint = null
    }
    val focusManager = LocalFocusManager.current
    LazyColumn(
        Modifier.fillMaxSize()
            .testTag("detail")
            .then(if (isPerson) Modifier.focusRequester(focus) else Modifier)
            .onKeyEvent {
                if (it.type != KeyEventType.KeyDown || it.key != Key.DirectionUp) return@onKeyEvent false
                if (!focusManager.moveFocus(FocusDirection.Up)) scope.launch { list.animateScrollToItem(0) }
                true
            },
        state = list,
        contentPadding = PaddingValues(bottom = 48.dp),
    ) {
        if (portrait)
            item(key = "hero", contentType = "hero") {
                Column(Modifier.padding(bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f)) {
                        AsyncImage(
                            model = d.backdrop,
                            contentDescription = null,
                            contentScale = ContentScale.Crop,
                            modifier = Modifier.fillMaxSize(),
                        )
                        Box(
                            Modifier.fillMaxSize()
                                .background(Brush.verticalGradient(0.4f to Color.Transparent, 1f to Palette.bg))
                        )
                        if (stepper) steps(Modifier.align(Alignment.TopEnd).padding(12.dp))
                    }
                    Column(Modifier.padding(horizontal = edge), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        if (d.eyebrow.isNotEmpty())
                            Text(d.eyebrow, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, color = Palette.muted)
                        Heading(d)
                        Badges(d)
                        d.playKey?.let { k ->
                            PlayButton(d.playLabel, d.progress, Modifier.padding(top = 6.dp).fillMaxWidth()) {
                                play(d.server, k)
                            }
                        }
                        if (!isPerson)
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                RoundActions(d, { _, _ -> }, Modifier, toggleWatched)
                                Spacer(Modifier.weight(1f))
                                MediaLine(d)
                            }
                        if (d.info.isNotEmpty())
                            Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                InfoRows(d)
                            }
                    }
                }
            }
        else
            item(key = "hero", contentType = "hero") {
                Box(Modifier.fillMaxWidth().heightIn(min = screenH * 0.62f)) {
                    AsyncImage(
                        model = d.backdrop,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxWidth().height(screenH * 0.86f),
                    )
                    Box(
                        Modifier.fillMaxWidth()
                            .height(screenH * 0.86f)
                            .background(
                                Brush.verticalGradient(0f to Palette.bg.copy(alpha = 0.25f), 0.94f to Palette.bg)
                            )
                    )
                    Box(
                        Modifier.fillMaxWidth()
                            .height(screenH * 0.86f)
                            .background(
                                Brush.horizontalGradient(
                                    0f to Palette.bg.copy(alpha = 0.6f),
                                    0.55f to Color.Transparent,
                                )
                            )
                    )
                    if (sideInfo || stepper) {
                        Column(
                            Modifier.align(Alignment.TopEnd)
                                .padding(top = if (stepper) 16.dp else 40.dp, end = Dims.edge),
                            horizontalAlignment = Alignment.End,
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            if (stepper) steps(Modifier)
                            if (sideInfo)
                                Column(
                                    Modifier.width(260.dp)
                                        .background(Palette.bg.copy(alpha = 0.6f), RoundedCornerShape(12.dp))
                                        .padding(16.dp),
                                    verticalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    InfoRows(d)
                                }
                        }
                    }
                    Column(
                        Modifier.align(Alignment.BottomStart)
                            .padding(start = Dims.edge, end = Dims.edge, top = 48.dp, bottom = 16.dp)
                            .fillMaxWidth(if (sideInfo) 0.68f else 1f),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        if (d.eyebrow.isNotEmpty())
                            Text(d.eyebrow, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, color = Palette.muted)
                        Heading(d)
                        Badges(d)
                        if (!isPerson)
                            Row(
                                Modifier.padding(top = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                d.playKey?.let { k ->
                                    PlayButton(d.playLabel, d.progress, Modifier.focusRequester(focus)) {
                                        play(d.server, k)
                                    }
                                }
                                RoundActions(
                                    d,
                                    onHint,
                                    if (d.playKey == null) Modifier.focusRequester(focus) else Modifier,
                                    toggleWatched,
                                )
                                ActionHint(d, { hint }, Modifier.weight(1f))
                            }
                        MediaLine(d)
                        if (!sideInfo && d.info.isNotEmpty())
                            Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                InfoRows(d)
                            }
                    }
                }
            }
        if (d.summary.isNotEmpty())
            item(key = "overview", contentType = "overview") {
                var expanded by remember(d.key) { mutableStateOf(false) }
                var long by remember(d.key) { mutableStateOf(false) }
                Column(Modifier.padding(horizontal = edge)) {
                    SectionHeading(if (isPerson) "Biography" else "Overview", top = 0.dp)
                    Text(
                        d.summary,
                        fontSize = 16.sp,
                        lineHeight = 25.sp,
                        color = Palette.text,
                        maxLines = if (expanded) Int.MAX_VALUE else SUMMARY_LINES,
                        overflow = TextOverflow.Ellipsis,
                        onTextLayout = { if (!expanded) long = it.hasVisualOverflow },
                        modifier = Modifier.widthIn(max = 900.dp),
                    )
                    if (long || expanded) TextAction(if (expanded) "Less" else "More") { expanded = !expanded }
                }
            }
        if (d.kind == ItemKind.SHOW && d.seasons.isNotEmpty()) {
            item(key = "seasons", contentType = "seasons") {
                Column(Modifier.padding(horizontal = edge)) {
                    SectionHeading("Episodes")
                    val labels = d.seasons.map { it.title }
                    val selected = d.seasons.indexOfFirst { it.key == chosen }
                    val pick = { i: Int -> season = d.seasons[i].key }
                    if (touch) Chips(labels, selected, pick)
                    else Box(Modifier.horizontalScroll(rememberScrollState())) { Chips(labels, selected, pick) }
                }
            }
            items(episodes, key = { "ep/${it.key}" }, contentType = { "episode" }) {
                EpisodeRow(it, edge) { play(it.server, it.key) }
            }
        }
        val cast = related?.cast?.takeIf { relatedFor == d.key && carried == null } ?: d.cast
        if (cast.isNotEmpty())
            item(key = "cast", contentType = SHELF) {
                Shelf("Cast", edge, remember(cast.size) { List(cast.size) { "cast/$it" } }) { tracked ->
                    itemsIndexed(cast) { i, p ->
                        CastCard(
                            p,
                            if (p.id.isEmpty()) null
                            else {
                                { openPerson(carried?.server ?: d.server, p.id, p.name) }
                            },
                            Modifier.tracked("cast/$i", i),
                        )
                    }
                }
            }
        if (d.extras.isNotEmpty())
            item(key = "extras", contentType = SHELF) {
                Shelf("Trailers & Extras", edge, remember(d.extras) { d.extras.map { it.key } }) { tracked ->
                    itemsIndexed(d.extras, key = { _, e -> e.key }) { i, e ->
                        MediaTile(e, wide = true, Modifier.tracked(e.key, i)) { play(e.server, e.key) }
                    }
                }
            }
        itemsIndexed(
            if (isPerson) d.rows else related?.rows.orEmpty(),
            key = { i, _ -> "related/$i" },
            contentType = { _, _ -> SHELF },
        ) { _, row ->
            Shelf(row.title, edge, remember(row.cards) { row.cards.map { it.id } }) { tracked ->
                itemsIndexed(row.cards, key = { _, c -> c.id }) { i, c ->
                    MediaTile(c, wide = false, Modifier.tracked(c.id, i)) { open(c) }
                }
                if (row.more && row.key.isNotEmpty()) item(key = "see-all") { SeeAll(wide = false) { openRow(row) } }
            }
        }
    }
}

@Composable
private fun Heading(d: Detail) {
    if (d.kind != ItemKind.PERSON) return Title(d)
    Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(20.dp)) {
        Box(
            Modifier.width(120.dp).aspectRatio(2f / 3f).clip(RoundedCornerShape(12.dp)).background(Palette.surface),
            contentAlignment = Alignment.Center,
        ) {
            if (d.photo != null)
                AsyncImage(
                    model = d.photo,
                    contentDescription = d.title,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            else GlyphIcon(Glyph.Person, 48.dp, Palette.muted)
        }
        Title(d)
    }
}

@Composable
private fun TextAction(label: String, onClick: () -> Unit) {
    val content: @Composable BoxScope.() -> Unit = {
        Text(label, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(horizontal = 14.dp))
    }
    val modifier = Modifier.padding(top = 8.dp).height(32.dp)
    if (LocalTouch.current)
        return Tap(onClick, modifier, CircleShape, Palette.tint(0.08f), Palette.text, content = content)
    FocusSurface(
        onClick,
        modifier,
        CircleShape,
        Palette.tint(0.08f),
        Palette.text,
        Palette.tint(0.16f),
        ringInset = (-3).dp,
    ) {
        Box(Modifier.fillMaxHeight(), contentAlignment = Alignment.Center, content = content)
    }
}

@Composable
private fun Title(d: Detail) {
    var failed by remember(d.logo) { mutableStateOf(false) }
    if (d.logo != null && !failed) {
        AsyncImage(
            model = d.logo,
            contentDescription = d.title,
            contentScale = ContentScale.Fit,
            alignment = Alignment.CenterStart,
            onError = { failed = true },
            modifier = Modifier.padding(bottom = 4.dp).sizeIn(maxWidth = 360.dp, maxHeight = 120.dp),
        )
    } else {
        Text(
            d.title,
            fontSize = 36.sp,
            lineHeight = 42.sp,
            fontWeight = FontWeight.Bold,
            color = Palette.text,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun Badges(d: Detail) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        d.chips.forEach { Badge { Text(it) } }
        if (d.ratings.isNotEmpty())
            Badge {
                d.ratings.forEach {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(5.dp),
                    ) {
                        SourceTag(it.source)
                        Text(it.value)
                    }
                }
            }
    }
    if (d.genres.isNotEmpty())
        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) { d.genres.forEach { Badge { Text(it) } } }
}

@Composable
private fun InfoRows(d: Detail) {
    d.info.forEach {
        Column {
            Text(it.label, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = Palette.tint(0.6f))
            Text(it.value, fontSize = 14.sp, color = Palette.text)
        }
    }
}

@Composable
private fun MediaLine(d: Detail) {
    if (d.mediaLine.isNotEmpty())
        Text(d.mediaLine, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = Palette.tint(0.8f))
}

@Composable
private fun RoundActions(
    d: Detail,
    onHint: (HeroAction, Boolean) -> Unit,
    modifier: Modifier = Modifier,
    toggleWatched: () -> Unit,
) {
    val play = LocalPlay.current
    val menu = LocalCardMenu.current
    d.playKey?.let { k ->
        RoundAction(HeroAction.WatchTogether, Glyph.Group, d, onHint) { Watch.share(d.server, k, autoplay = false) }
    }
    d.trailerKey?.let { t -> RoundAction(HeroAction.Trailer, Glyph.Movie, d, onHint) { play(d.server, t) } }
    if (d.canMarkWatched)
        RoundAction(
            HeroAction.Watched,
            if (d.watched) Glyph.Remove else Glyph.Check,
            d,
            onHint,
            onClick = toggleWatched,
        )
    RoundAction(HeroAction.More, Glyph.MoreVert, d, onHint, modifier) {
        menu?.invoke(MenuTarget(d.server, d.key, d.kind, d.title, ""))
    }
}

@Composable
private fun ActionHint(d: Detail, hint: () -> HeroAction?, modifier: Modifier) {
    Text(
        hint()?.label(d).orEmpty(),
        fontSize = 13.sp,
        color = Palette.muted,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

@Composable
private fun EpisodeSteps(
    n: EpisodeStep?,
    previousFocus: FocusRequester,
    nextFocus: FocusRequester,
    modifier: Modifier,
    onStep: (String, Step) -> Unit,
) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        StepButton(Glyph.ChevronLeft, "Previous episode", n?.previous, Modifier.focusRequester(previousFocus)) {
            onStep(it, Step.Previous)
        }
        StepButton(Glyph.ChevronRight, "Next episode", n?.next, Modifier.focusRequester(nextFocus)) {
            onStep(it, Step.Next)
        }
    }
}

@Composable
private fun StepButton(glyph: Glyph, label: String, key: String?, modifier: Modifier, onClick: (String) -> Unit) {
    val idle = Color.Black.copy(alpha = 0.3f)
    val look = modifier.size(40.dp).alpha(if (key == null) 0.35f else 1f).semantics { contentDescription = label }
    val icon: @Composable BoxScope.() -> Unit = {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { GlyphIcon(glyph, 24.dp, Color.White) }
    }
    if (LocalTouch.current) {
        if (key == null) return Box(look.clip(CircleShape).background(idle), content = icon)
        return Tap({ onClick(key) }, look, CircleShape, idle, Color.White, content = icon)
    }
    FocusSurface(
        { key?.let(onClick) },
        look,
        CircleShape,
        idle,
        Color.White,
        Color.Black.copy(alpha = 0.5f),
        ringInset = (-3).dp,
        enabled = key != null,
        content = icon,
    )
}

@Composable
private fun SectionHeading(text: String, top: Dp = 16.dp) {
    Text(
        text,
        fontSize = 22.sp,
        fontWeight = FontWeight.Bold,
        color = Palette.text,
        modifier = Modifier.padding(top = top, bottom = 8.dp),
    )
}

@Composable
private fun Badge(content: @Composable () -> Unit) {
    Row(
        Modifier.height(26.dp).background(Palette.bg.copy(alpha = 0.55f), CircleShape).padding(horizontal = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        CompositionLocalProvider(
            LocalContentColor provides Palette.text,
            LocalTextStyle provides TextStyle(fontSize = 13.sp, fontWeight = FontWeight.SemiBold),
        ) {
            content()
        }
    }
}

@Composable
private fun SourceTag(source: RatingSource) {
    @Composable
    fun tag(label: String, bg: Color, fg: Color) =
        Box(
            Modifier.height(16.dp).background(bg, RoundedCornerShape(3.dp)).padding(horizontal = 4.dp),
            contentAlignment = Alignment.Center,
        ) {
            Text(label, fontSize = 10.sp, fontWeight = FontWeight.ExtraBold, color = fg)
        }
    when (source) {
        RatingSource.IMDB -> tag("IMDb", Color(0xFFF5C518), Color.Black)
        RatingSource.TMDB -> tag("TMDB", Color(0xFF01B4E4), Color(0xFF0D253F))
        RatingSource.CRITICS -> Text("🍅", fontSize = 13.sp)
        RatingSource.AUDIENCE -> Text("🍿", fontSize = 13.sp)
        RatingSource.STARS -> GlyphIcon(Glyph.Star, 14.dp, Palette.text)
    }
}

@Composable
private fun PlayButton(label: String, progress: Float, modifier: Modifier, onClick: () -> Unit) {
    val content: @Composable BoxScope.() -> Unit = {
        Row(
            Modifier.fillMaxHeight().padding(horizontal = 22.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            GlyphIcon(Glyph.Play, 22.dp, Palette.bg)
            if (progress > 0f) {
                Box(Modifier.width(40.dp).height(4.dp).background(Palette.bg.copy(alpha = 0.25f), CircleShape)) {
                    Box(Modifier.fillMaxWidth(progress).height(4.dp).background(Palette.bg, CircleShape))
                }
            }
            Text(label, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        }
    }
    if (LocalTouch.current)
        return Tap(onClick, modifier.height(48.dp), CircleShape, Palette.text, Palette.bg, content = content)
    FocusSurface(
        onClick,
        modifier.height(48.dp),
        CircleShape,
        Palette.text,
        Palette.bg,
        Palette.text,
        ringInset = (-4).dp,
        content = content,
    )
}

@Composable
private fun RoundAction(
    action: HeroAction,
    glyph: Glyph,
    d: Detail,
    onHint: (HeroAction, Boolean) -> Unit,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val label = action.label(d)
    if (LocalTouch.current)
        return Tap(
            onClick,
            modifier.size(48.dp).semantics { contentDescription = label },
            CircleShape,
            Palette.tint(0.08f),
            Palette.text,
        ) {
            GlyphIcon(glyph, 24.dp, Palette.text)
        }
    FocusSurface(
        onClick,
        modifier.size(48.dp).onFocusChanged { onHint(action, it.isFocused) },
        CircleShape,
        Palette.tint(0.08f),
        Palette.text,
        Palette.tint(0.16f),
        ringInset = (-3).dp,
    ) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { GlyphIcon(glyph, 24.dp, Palette.text) }
    }
}

@Composable
private fun EpisodeRow(card: MediaCard, edge: Dp, onClick: () -> Unit) {
    val menu = LocalCardMenu.current
    val look = LocalAppearance.current
    val onLongClick = menu?.let { { it(card.menuTarget) } }
    val modifier = Modifier.padding(horizontal = edge - 6.dp, vertical = 2.dp).fillMaxWidth()
    val content: @Composable BoxScope.() -> Unit = {
        Row(Modifier.padding(6.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(
                Modifier.width(160.dp).aspectRatio(16f / 9f).clip(RoundedCornerShape(6.dp)).background(Palette.surface)
            ) {
                AsyncImage(
                    model = card.image,
                    contentDescription = card.title,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
                if (card.watched && look.watchedIndicators) {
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
                if (card.progress > 0f && !card.watched) {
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
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    card.title,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (card.summary.isNotEmpty())
                    Text(
                        card.summary,
                        fontSize = 13.sp,
                        lineHeight = 17.sp,
                        color = Palette.muted,
                        maxLines = 3,
                        overflow = TextOverflow.Ellipsis,
                    )
                if (card.meta.isNotEmpty()) Text(card.meta, fontSize = 12.sp, color = Palette.muted)
            }
        }
    }
    if (LocalTouch.current) return Tap(onClick, modifier, rowShape, Palette.bg, Palette.text, onLongClick, content)
    FocusSurface(
        onClick,
        modifier,
        rowShape,
        Palette.bg,
        Palette.text,
        Palette.tint(0.08f),
        onLongClick = onLongClick,
        content = content,
    )
}

@Composable
private fun Shelf(
    title: String,
    edge: Dp,
    keys: List<String>,
    content: LazyListScope.(tracked: Modifier.(String, Int) -> Modifier) -> Unit,
) {
    val (tracked, restore) = keepFocus(keys, restoreFrom = enterAcross)
    Column {
        Box(Modifier.padding(horizontal = edge)) { SectionHeading(title) }
        LazyRow(
            modifier = restore,
            contentPadding = PaddingValues(horizontal = edge, vertical = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(LocalAppearance.current.gap),
        ) {
            content(tracked)
        }
    }
}

@Composable
private fun CastCard(p: CastMember, onClick: (() -> Unit)?, modifier: Modifier) {
    val shape = RoundedCornerShape(8.dp)
    Column(Modifier.width(120.dp)) {
        val photo: @Composable BoxScope.() -> Unit = {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                if (p.image != null)
                    AsyncImage(
                        model = p.image,
                        contentDescription = p.name,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                else GlyphIcon(Glyph.Person, 48.dp, Palette.muted)
            }
        }
        if (LocalTouch.current) {
            if (onClick != null)
                Tap(onClick, Modifier.size(120.dp), shape, Palette.surface, Palette.text, content = photo)
            else Box(Modifier.size(120.dp).clip(shape).background(Palette.surface), content = photo)
        } else PosterSurface(onClick ?: {}, modifier.size(120.dp), shape, content = photo)
        Text(
            p.name,
            fontSize = 13.sp,
            fontWeight = FontWeight.SemiBold,
            color = Palette.text,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(top = 6.dp),
        )
        Text(p.role, fontSize = 12.sp, color = Palette.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
