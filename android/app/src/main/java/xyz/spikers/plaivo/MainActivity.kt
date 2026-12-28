package xyz.spikers.plaivo

import android.Manifest
import android.app.UiModeManager
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.constrainWidth
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import kotlin.math.floor
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.plaivo_ffi.Card as MediaCard
import uniffi.plaivo_ffi.ItemKind
import uniffi.plaivo_ffi.PlaivoException
import uniffi.plaivo_ffi.PlexUser
import uniffi.plaivo_ffi.Row as MediaRow
import uniffi.plaivo_ffi.Section
import uniffi.plaivo_ffi.ServerInfo
import uniffi.plaivo_ffi.SignIn as Pin
import uniffi.plaivo_ffi.cardScale
import uniffi.plaivo_ffi.discoverId
import uniffi.plaivo_ffi.rememberSearch

class MainActivity : ComponentActivity() {
    private var resumes by mutableIntStateOf(0)
    private var session by mutableIntStateOf(0)
    private var localNetworkBlocked = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        localNetworkBlocked = localNetworkDenied()
        if (localNetworkBlocked) requestPermissions(arrayOf(Manifest.permission.ACCESS_LOCAL_NETWORK), 0)
        val touch = getSystemService(UiModeManager::class.java).currentModeType != Configuration.UI_MODE_TYPE_TELEVISION
        if (touch) enableEdgeToEdge()
        setContent {
            CompositionLocalProvider(LocalTouch provides touch) {
                PlaivoTheme {
                    if (touch) {
                        val dark = Palette.bg.luminance() < 0.5f
                        LaunchedEffect(dark) {
                            val transparent = android.graphics.Color.TRANSPARENT
                            val bars =
                                if (dark) SystemBarStyle.dark(transparent)
                                else SystemBarStyle.light(transparent, transparent)
                            enableEdgeToEdge(bars, bars)
                        }
                    }
                    Surface(Modifier.fillMaxSize().semantics { testTagsAsResourceId = true }) {
                        var signedIn by remember { mutableStateOf(core.hasServers()) }
                        var addingFirst by remember { mutableStateOf(false) }
                        val enter: () -> Unit = {
                            addingFirst = false
                            signedIn = true
                            session++
                        }
                        when {
                            signedIn ->
                                key(session) {
                                    Shell(
                                        resumes,
                                        ::play,
                                        onAccountChanged = {
                                            signedIn = core.hasServers()
                                            session++
                                        },
                                        onPlexSignIn = { signedIn = false },
                                    )
                                }
                            addingFirst ->
                                Box(
                                    if (touch) Modifier.safeDrawingPadding() else Modifier,
                                    propagateMinConstraints = true,
                                ) {
                                    AddServerScreen(
                                        onBack = { addingFirst = false },
                                        takeFocus = true,
                                        onAdded = {},
                                        onDone = enter,
                                    )
                                }
                            else ->
                                SignInScreen(
                                    onJellyfin = { addingFirst = true },
                                    onBack = if (core.hasServers()) enter else null,
                                    onDone = enter,
                                )
                        }
                        ToastHost(if (touch) Modifier.padding(bottom = 80.dp) else Modifier)
                        NoticeHost()
                    }
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        DownloadService.unblock()
        if (localNetworkBlocked && !localNetworkDenied()) {
            localNetworkBlocked = false
            session++
        }
        lifecycleScope.launch {
            stopReport?.join()
            resumes++
        }
    }

    private fun play(server: String, key: String) {
        if (!Watch.refuse(server, key)) startActivity(PlayerActivity.intent(this, server, key))
    }
}

private fun Context.localNetworkDenied() =
    Build.VERSION.SDK_INT >= 37 &&
        checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED

private val POLL = 2.seconds
private val RETRY = 3.seconds
private const val REDISCOVER_MS = 10 * 60 * 1000L

@Composable
private fun SignInScreen(onJellyfin: () -> Unit, onBack: (() -> Unit)?, onDone: () -> Unit) {
    if (onBack != null) BackHandler(onBack = onBack)
    var pin by remember { mutableStateOf<Pin?>(null) }
    var expiresAt by remember { mutableLongStateOf(0L) }
    var problem by remember { mutableStateOf<String?>(null) }
    val touch = LocalTouch.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                val current = pin?.takeIf { SystemClock.elapsedRealtime() < expiresAt }
                if (current == null) {
                    val next =
                        try {
                            io { core.startSignIn(withCode = !touch) }
                        } catch (e: PlaivoException) {
                            problem = e.message
                            delay(RETRY)
                            continue
                        }
                    pin = next
                    expiresAt = SystemClock.elapsedRealtime() + next.expiresInS.toLong() * 1000
                    problem = null
                } else {
                    val linked =
                        try {
                            io { core.finishSignIn(current.id, current.link?.id) }.also { problem = null }
                        } catch (e: PlaivoException) {
                            problem = e.message
                            false
                        }
                    if (linked) {
                        onDone()
                        awaitCancellation()
                    }
                }
                delay(POLL)
            }
        }
    }
    if (touch) return TouchSignIn(pin, problem, onJellyfin)
    val colors = MaterialTheme.colorScheme
    Column(
        Modifier.fillMaxSize(),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text("Sign in to Plex", style = MaterialTheme.typography.headlineMedium)
        Spacer(Modifier.height(48.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.width(360.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(
                    "On your phone or computer, go to",
                    style = MaterialTheme.typography.titleMedium,
                    color = colors.onSurfaceVariant,
                )
                Text("plex.tv/link", style = MaterialTheme.typography.headlineSmall, color = colors.primary)
                Spacer(Modifier.height(24.dp))
                Text(
                    "and enter this code",
                    style = MaterialTheme.typography.titleMedium,
                    color = colors.onSurfaceVariant,
                )
                Spacer(Modifier.height(8.dp))
                Text(pin?.link?.code ?: "····", style = MaterialTheme.typography.displayLarge, letterSpacing = 12.sp)
            }
            Column(Modifier.padding(horizontal = 40.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Box(Modifier.width(1.dp).height(88.dp).background(colors.border))
                Text(
                    "OR",
                    style = MaterialTheme.typography.labelLarge,
                    color = colors.onSurfaceVariant,
                    modifier = Modifier.padding(vertical = 12.dp),
                )
                Box(Modifier.width(1.dp).height(88.dp).background(colors.border))
            }
            Column(Modifier.width(360.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(
                    "Scan with your phone's camera",
                    style = MaterialTheme.typography.titleMedium,
                    color = colors.onSurfaceVariant,
                )
                Spacer(Modifier.height(16.dp))
                val qr = pin
                if (qr != null) QrCode(qr.qrSize.toInt(), qr.qr, Modifier.size(220.dp))
                else Box(Modifier.size(220.dp).background(colors.surfaceVariant, RoundedCornerShape(12.dp)))
            }
        }
        Text(
            problem?.let { "Can't reach Plex, retrying… ($it)" } ?: "",
            style = MaterialTheme.typography.bodyMedium,
            color = colors.onSurfaceVariant,
            modifier = Modifier.padding(top = 40.dp),
        )
        Spacer(Modifier.height(16.dp))
        ActionButton("Add a Jellyfin server instead", onJellyfin)
    }
}

@Composable
fun QrCode(modules: Int, dark: List<Boolean>, modifier: Modifier) {
    Canvas(modifier.background(Color.White, RoundedCornerShape(12.dp))) {
        val quiet = 4
        val cell = floor(size.minDimension / (modules + quiet * 2))
        val origin = (size.minDimension - cell * modules) / 2
        for (y in 0 until modules) for (x in 0 until modules) {
            if (dark[y * modules + x])
                drawRect(Color.Black, Offset(origin + x * cell, origin + y * cell), Size(cell, cell))
        }
    }
}

@Composable
private fun Shell(
    refresh: Int,
    play: (server: String, key: String) -> Unit,
    onAccountChanged: () -> Unit,
    onPlexSignIn: () -> Unit,
) {
    val touch = LocalTouch.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var settings by remember(refresh) { mutableStateOf(core.settings()) }
    val pinned = !settings.sidebarCompact
    var screen by remember { mutableStateOf<Screen>(Screen.Home) }
    var servers by remember { mutableStateOf(core.servers()) }
    var serversLoaded by remember { mutableStateOf(false) }
    var libraries by remember { mutableStateOf<List<Section>>(emptyList()) }
    val sidebarFocused = remember { mutableStateOf(false) }
    var focusHome by remember { mutableStateOf(true) }
    val sidebarFocus = remember { FocusRequester() }
    var menu by remember { mutableStateOf<MenuTarget?>(null) }
    var changes by remember { mutableIntStateOf(0) }
    val openMenu = remember { { target: MenuTarget -> menu = target } }
    var libTab by remember { mutableStateOf(LibTab.Recommended) }
    var pages by remember { mutableStateOf(listOf<SubPage>()) }
    var tab by remember { mutableStateOf(PhoneTab.Home) }
    var library by remember { mutableStateOf<Section?>(null) }
    val discover = remember { discoverId() }
    var connections by remember { mutableStateOf(false) }
    var settingsVisit by remember { mutableIntStateOf(0) }
    val plex = remember { core.signedIn() }
    val tabs = remember { PhoneTab.entries.filter { it != PhoneTab.Watchlist || plex } }
    val open = { card: MediaCard ->
        when (card.kind) {
            ItemKind.COLLECTION -> pages = pages + SubPage.Collection(card.server, card.key, card.title)
            ItemKind.MOVIE,
            ItemKind.SHOW,
            ItemKind.SEASON -> {
                val page = SubPage.Detail(card.server, card.key)
                pages = pages + page
                if (card.server == discover)
                    scope.launch {
                        val owned =
                            io { runCatching { core.findOwned(card.server, card.key) }.getOrNull() } ?: return@launch
                        pages = pages.map { if (it === page) SubPage.Detail(owned.server, owned.key) else it }
                    }
            }
            else -> play(card.server, card.key)
        }
    }
    val openPerson = { server: String, id: String, name: String -> pages = pages + SubPage.Person(server, id, name) }
    val openRow = { server: String, row: MediaRow ->
        pages = pages + SubPage.Hub(server, row.key, row.title, row.resume)
    }
    fun reloadServers() {
        if (!core.hasServers()) return onAccountChanged()
        servers = core.servers()
        val ids = servers.map { it.id }.toSet()
        libraries = libraries.filter { it.server in ids }
        (screen as? Screen.Browse)?.let { if (it.library.server !in ids) screen = Screen.Home }
        library?.let { if (it.server !in ids) library = null }
        scope.launch { libraries = io { core.libraries(false) } }
    }
    val serverAdded = { name: String ->
        Messages.toast("Added $name")
        reloadServers()
    }
    var discoveredAt by remember { mutableLongStateOf(0L) }
    var discoveryError by remember { mutableStateOf<Throwable?>(null) }
    val signInExpired = (discoveryError as? PlaivoException.PlexSignInExpired)?.message
    var askSignIn by remember { mutableStateOf(false) }
    var refreshing by remember { mutableIntStateOf(0) }
    val discovery = remember { Mutex() }
    var offline by remember { mutableStateOf<List<ServerInfo>>(emptyList()) }
    suspend fun discover() =
        discovery.withLock {
            settingsApplied()
            val found = io { runCatching { core.refreshServers() } }
            settings = core.settings()
            found
                .onSuccess {
                    if (servers != it) changes++
                    servers = it
                    discoveredAt = SystemClock.elapsedRealtime()
                }
                .onFailure {
                    if (
                        it is PlaivoException.PlexSignInExpired &&
                            (refreshing > 0 || discoveryError !is PlaivoException.PlexSignInExpired)
                    )
                        askSignIn = true
                }
            discoveryError = found.exceptionOrNull()
            offline = core.offlineServers()
            serversLoaded = true
        }
    LaunchedEffect(refresh) {
        if (libraries.isEmpty()) libraries = io { core.libraries(true) }
        if (serversLoaded && SystemClock.elapsedRealtime() - discoveredAt < REDISCOVER_MS) return@LaunchedEffect
        discover()
        libraries = io { core.libraries(false) }
    }
    fun rediscover() {
        refreshing++
        scope.launch {
            discover()
            changes++
            libraries = io { core.libraries(false) }
            refreshing--
        }
    }
    val retrying = refreshing > 0
    val retry = remember(retrying) { Retry(retrying) { if (refreshing == 0) rediscover() } }
    val unreachable = offline.filter { it.id !in settings.hiddenServers }
    val noServer =
        when {
            signInExpired != null -> signInExpired
            discoveryError != null -> "Couldn't load your Plex servers."
            unreachable.isNotEmpty() && context.localNetworkDenied() ->
                "Allow Nearby devices for Plaivo in Android settings to reach servers on your network."
            unreachable.size == 1 -> "Can't reach ${unreachable.single().name} right now."
            unreachable.isNotEmpty() -> "Can't reach any of your ${unreachable.size} servers right now."
            offline.isNotEmpty() -> "Your servers are hidden in Settings."
            else -> "This Plex account has no servers."
        }
    val openAddServer = {
        if (touch) pages = pages + SubPage.AddServer else screen = Screen.AddServer(fromContent = true)
    }
    val addServer = openAddServer.takeIf { servers.isEmpty() && discoveryError == null && offline.isEmpty() }
    val sections = remember(servers, offline, libraries, settings) { core.libraryLayout(settings, libraries) }
    val home = servers.firstOrNull { it.id == sections.home }
    val allLibraries = remember(sections) { sections.all.flatMap { it.sections } }
    val homeRows = remember(home?.id) { HomeRows() }
    val homeKey = HomeKey(refresh + changes, settings.hiddenLibraries, settings.libraryOrder)
    val cardScale = remember(settings.density) { cardScale(settings.density) }
    val appearance = remember(settings) { appearanceOf(settings) }
    val libraryScreen: @Composable (Section) -> Unit = { lib ->
        key(lib.id) { LibraryScreen(lib, libTab, { libTab = it }, open) { row -> openRow(lib.server, row) } }
    }
    val searchScreen: @Composable () -> Unit = {
        SearchScreen(
            settings.recentSearches,
            homeRows.suggestions,
            onSearched = { query -> settings = editSettings { rememberSearch(it, query) } },
            open = open,
        )
    }
    val signOut: () -> Unit = {
        scope.launch {
            io { core.signOut() }
            onAccountChanged()
        }
    }
    val settingsScreen: @Composable () -> Unit = {
        SettingsScreen(
            servers,
            home,
            settings,
            allLibraries,
            sections.all,
            loadingServers = retrying || !serversLoaded,
            signInExpired = signInExpired != null,
            onEdit = { change -> settings = editSettings(change) },
            onSignOut = signOut,
            onPlexSignIn = onPlexSignIn,
            onServersChanged = ::reloadServers,
            onServerShown = ::rediscover,
            connections = connections,
        )
    }
    val locals =
        arrayOf(
            LocalCardScale provides cardScale,
            LocalCardMenu provides openMenu,
            LocalPlay provides play,
            LocalAppearance provides appearance,
        )
    if (touch) {
        val tabStates = rememberSaveableStateHolder()
        val user by produceState<PlexUser?>(null) { value = io { core.plexUser() } }
        BackHandler(enabled = tab != PhoneTab.Home) {
            if (tab == PhoneTab.Libraries && library != null) library = null else tab = PhoneTab.Home
        }
        LaunchedEffect(tab) { if (tab != PhoneTab.Settings) connections = false }
        CompositionLocalProvider(*locals) {
            PhoneShell(
                tab,
                tabs,
                onTab = {
                    if (it == tab && it == PhoneTab.Libraries) library = null
                    if (it == tab && it == PhoneTab.Settings) {
                        connections = false
                        settingsVisit++
                    }
                    tab = it
                },
            ) {
                tabStates.SaveableStateProvider(it.name) {
                    when (it) {
                        PhoneTab.Home ->
                            PhoneHome(
                                home,
                                serversLoaded,
                                noServer,
                                retry,
                                addServer,
                                homeRows,
                                homeKey,
                                user,
                                open,
                                openRow,
                                { changes++ },
                                { pages = pages + SubPage.Search },
                                { pages = pages + SubPage.WatchTogether },
                                { tab = PhoneTab.Downloads },
                                {
                                    connections = true
                                    tab = PhoneTab.Settings
                                },
                                signOut,
                            )
                        PhoneTab.Libraries ->
                            library?.let { lib -> libraryScreen(lib) }
                                ?: PhoneLibraries(
                                    sections.shown,
                                    empty = {
                                        if (serversLoaded)
                                            Message(
                                                if (home == null) noServer else "No libraries to show.",
                                                { tab = PhoneTab.Downloads },
                                                retry,
                                                addServer,
                                            )
                                        else Message("Loading…")
                                    },
                                ) { opened ->
                                    library = opened
                                }
                        PhoneTab.Watchlist -> WatchlistScreen(open)
                        PhoneTab.Downloads -> DownloadsScreen(play)
                        PhoneTab.Settings -> key(settingsVisit) { settingsScreen() }
                    }
                }
            }
        }
    } else {
        BackWhen({ !sidebarFocused.value || screen != Screen.Home }) {
            if (sidebarFocused.value || !sidebarFocus.requestFocus()) screen = Screen.Home
        }
        val inset =
            animateDpAsState(
                if (pinned) Dims.sidebar else Dims.sidebarCompact,
                tween(180, easing = EaseOutQuart),
                label = "inset",
            )
        Box(Modifier.fillMaxSize().background(Palette.bg)) {
            Box(
                Modifier.fillMaxSize().layout { measurable, constraints ->
                    val start = inset.value.roundToPx()
                    val placeable = measurable.measure(constraints.offset(horizontal = -start))
                    layout(
                        constraints.constrainWidth(placeable.width + start),
                        constraints.constrainHeight(placeable.height),
                    ) {
                        placeable.placeRelative(start, 0)
                    }
                }
            ) {
                CompositionLocalProvider(*locals) {
                    when (val s = screen) {
                        Screen.Home ->
                            HomeScreen(
                                home,
                                serversLoaded,
                                noServer,
                                retry,
                                addServer,
                                homeRows,
                                homeKey,
                                focusHome,
                                { focusHome = false },
                                open,
                                { row -> openRow(row.server, row) },
                            ) {
                                screen = Screen.Downloads
                            }
                        Screen.Search -> searchScreen()
                        Screen.Watchlist -> WatchlistScreen(open)
                        Screen.Downloads -> DownloadsScreen(play)
                        Screen.WatchTogether -> WatchTogetherScreen()
                        Screen.Settings -> settingsScreen()
                        is Screen.AddServer ->
                            AddServerScreen(
                                onBack = null,
                                takeFocus = s.fromContent,
                                onAdded = serverAdded,
                                onDone = {
                                    focusHome = true
                                    screen = Screen.Home
                                },
                            )
                        is Screen.Browse -> libraryScreen(s.library)
                    }
                }
            }
            Sidebar(
                pinned = pinned,
                screen = screen,
                libraries = sections.shown,
                watchlist = plex,
                focus = sidebarFocus,
                focused = sidebarFocused,
                onTogglePin = { settings = editSettings { it.copy(sidebarCompact = !it.sidebarCompact) } },
                onNavigate = { screen = it },
            )
        }
    }
    CompositionLocalProvider(*locals) {
        pages.forEachIndexed { i, p ->
            key(i) {
                FullPage(onBack = { pages = pages.take(i) }) {
                    Box(if (touch) Modifier.safeDrawingPadding() else Modifier) {
                        key(if (p is SubPage.Detail) SubPage.Detail::class else p) {
                            when (p) {
                                is SubPage.Hub ->
                                    HubListScreen(
                                        p.server,
                                        p.key,
                                        p.title,
                                        if (p.resume) { c -> play(c.server, c.key) } else open,
                                    )
                                is SubPage.Detail ->
                                    DetailScreen(
                                        p.server,
                                        p.key,
                                        changes,
                                        open,
                                        { row -> openRow(p.server, row) },
                                        openPerson,
                                        step = { k ->
                                            pages = pages.map { if (it === p) SubPage.Detail(p.server, k) else it }
                                        },
                                    ) {
                                        changes++
                                    }
                                is SubPage.Person ->
                                    DetailScreen(
                                        p.server,
                                        p.id,
                                        changes,
                                        open,
                                        { row -> openRow(p.server, row) },
                                        openPerson,
                                        p.name,
                                    ) {
                                        changes++
                                    }
                                is SubPage.Collection -> CollectionScreen(p.server, p.key, p.title, open)
                                SubPage.WatchTogether -> WatchTogetherScreen()
                                SubPage.Search -> searchScreen()
                                SubPage.AddServer ->
                                    AddServerScreen(
                                        onBack = { pages = pages.take(i) },
                                        takeFocus = true,
                                        onAdded = serverAdded,
                                        onDone = { pages = pages.take(i) },
                                    )
                            }
                        }
                    }
                }
            }
        }
    }
    menu?.let { card ->
        val here = (pages.lastOrNull() as? SubPage.Detail)?.let { it.server == card.server && it.key == card.key }
        CardMenu(
            card,
            here = here == true,
            onDismiss = { menu = null },
            onChanged = { changes++ },
            openDetail = { pages = pages + SubPage.Detail(card.server, it) },
        )
    }
    if (askSignIn && signInExpired != null)
        SignInExpiredModal(signInExpired, onPlexSignIn, signOut, onDismiss = { askSignIn = false })
}

@Composable
private fun SignInExpiredModal(message: String, onSignIn: () -> Unit, onSignOut: () -> Unit, onDismiss: () -> Unit) {
    ChoiceModal("Sign in to Plex again", onDismiss) { first ->
        Text(message, color = Palette.muted)
        if (LocalTouch.current) {
            PrimaryButton("Sign in", true, onSignIn)
            ActionButton("Sign out", onSignOut, Modifier.fillMaxWidth())
        } else
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                ActionButton("Sign in", onSignIn, Modifier.focusRequester(first))
                ActionButton("Sign out", onSignOut)
            }
    }
}

sealed interface SubPage {
    data class Hub(val server: String, val key: String, val title: String, val resume: Boolean) : SubPage

    data class Detail(val server: String, val key: String) : SubPage

    data class Person(val server: String, val id: String, val name: String) : SubPage

    data class Collection(val server: String, val key: String, val title: String) : SubPage

    data object WatchTogether : SubPage

    data object Search : SubPage

    data object AddServer : SubPage
}
