package xyz.spikers.plaivo

import androidx.compose.animation.core.Easing
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme as TouchMaterialTheme
import androidx.compose.material3.darkColorScheme as touchDarkScheme
import androidx.compose.material3.lightColorScheme as touchLightScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.tv.material3.Icon
import androidx.tv.material3.LocalTextStyle
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.darkColorScheme
import kotlin.math.pow
import uniffi.plaivo_ffi.GridSpacing
import uniffi.plaivo_ffi.Settings
import uniffi.plaivo_ffi.Theme
import uniffi.plaivo_ffi.ViewMode
import uniffi.plaivo_ffi.listPosterWidth
import uniffi.plaivo_ffi.listSummaryLines

data class Colors(val bg: Color, val surface: Color, val text: Color, val outline: Color)

val DarkColors = Colors(Color(0xFF0E0F12), Color(0xFF15171C), Color(0xFFEDEDED), Color(0x1FFFFFFF))
val OledColors = Colors(Color(0xFF000000), Color(0xFF0A0A0A), Color(0xFFEDEDED), Color(0x1FFFFFFF))
val LightColors = Colors(Color(0xFFF7F7F8), Color(0xFFFFFFFF), Color(0xFF111111), Color(0x19000000))

fun colorsFor(theme: Theme, systemDark: Boolean) =
    when (theme) {
        Theme.LIGHT -> LightColors
        Theme.DARK -> DarkColors
        Theme.OLED -> OledColors
        Theme.SYSTEM -> if (systemDark) DarkColors else LightColors
    }

object Palette {
    var theme by mutableStateOf(Theme.DARK)
    var systemDark by mutableStateOf(true)
    private val colors
        get() = colorsFor(theme, systemDark)

    val bg
        get() = colors.bg

    val surface
        get() = colors.surface

    val text
        get() = colors.text

    val muted
        get() = text.copy(alpha = 0.6f)

    val outline
        get() = colors.outline

    fun tint(alpha: Float) = text.copy(alpha = alpha)
}

@Composable
fun plaivoColors() =
    darkColorScheme(
        primary = Palette.text,
        onPrimary = Palette.bg,
        background = Palette.bg,
        onBackground = Palette.text,
        surface = Palette.bg,
        onSurface = Palette.text,
        surfaceVariant = Palette.surface,
        onSurfaceVariant = Palette.muted,
        border = Palette.outline,
    )

@Composable
fun PlaivoTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    SideEffect { Palette.systemDark = dark }
    MaterialTheme(colorScheme = plaivoColors()) {
        CompositionLocalProvider(LocalTextStyle provides LocalTextStyle.current.copy(lineHeight = 1.4.em)) {
            if (LocalTouch.current) TouchMaterialTheme(colorScheme = touchColors(), content = content) else content()
        }
    }
}

private fun touchColors() =
    (if (Palette.bg.luminance() < 0.5f) touchDarkScheme() else touchLightScheme()).copy(
        primary = Palette.text,
        onPrimary = Palette.bg,
        secondaryContainer = Palette.tint(0.12f),
        onSecondaryContainer = Palette.text,
        background = Palette.bg,
        onBackground = Palette.text,
        surface = Palette.bg,
        onSurface = Palette.text,
        surfaceVariant = Palette.surface,
        onSurfaceVariant = Palette.muted,
        surfaceContainerLow = Palette.surface,
        surfaceContainer = Palette.surface,
        surfaceContainerHigh = Palette.surface,
        surfaceContainerHighest = Palette.surface,
        outline = Palette.outline,
        outlineVariant = Palette.outline,
    )

val LocalTouch = staticCompositionLocalOf { false }

data class Appearance(
    val gap: Dp = 14.dp,
    val watchedIndicators: Boolean = true,
    val list: Boolean = false,
    val listPoster: Dp = 95.dp,
    val summaryLines: Int = 3,
)

val LocalAppearance = staticCompositionLocalOf { Appearance() }

fun appearanceOf(s: Settings) =
    Appearance(
        gap =
            when (s.gridSpacing) {
                GridSpacing.TIGHT -> 4.dp
                GridSpacing.NORMAL -> 14.dp
                GridSpacing.SPACIOUS -> 24.dp
            },
        watchedIndicators = s.watchedIndicators,
        list = s.viewMode == ViewMode.LIST,
        listPoster = listPosterWidth(s.density).dp,
        summaryLines = listSummaryLines(s.density).toInt(),
    )

object Dims {
    val sidebar = 188.dp
    val sidebarCompact = 62.dp
    val edge = 32.dp
    val poster = 112.dp
    val wide = 200.dp
    val gutter = 16.dp
}

val LocalCardScale = staticCompositionLocalOf { 1f }

val EaseOutQuart = Easing { 1f - (1f - it).pow(4) }

enum class Glyph(private val path: String) {
    Menu("M3 18h18v-2H3v2zm0-5h18v-2H3v2zm0-7v2h18V6H3z"),
    Home("M10 20v-6h4v6h5v-8h3L12 3 2 12h3v8z"),
    Search(
        "M15.5 14h-.79l-.28-.27A6.471 6.471 0 0 0 16 9.5 6.5 6.5 0 1 0 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z"
    ),
    Movie(
        "M18 4l2 4h-3l-2-4h-2l2 4h-3l-2-4H8l2 4H7L5 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V4h-4z"
    ),
    Tv("M21 3H3c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h5v2h8v-2h5c1.1 0 1.99-.9 1.99-2L23 5c0-1.1-.9-2-2-2zm0 14H3V5h18v12z"),
    Settings(
        "M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58a.49.49 0 0 0 .12-.61l-1.92-3.32a.488.488 0 0 0-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54a.484.484 0 0 0-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58a.49.49 0 0 0-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z"
    ),
    PlayCircle("M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-2 14.5v-9l6 4.5-6 4.5z"),
    Sparkle(
        "M19 9l1.25-2.75L23 5l-2.75-1.25L19 1l-1.25 2.75L15 5l2.75 1.25L19 9zm-7.5.5L9 4 6.5 9.5 1 12l5.5 2.5L9 20l2.5-5.5L17 12l-5.5-2.5zM19 15l-1.25 2.75L15 19l2.75 1.25L19 23l1.25-2.75L23 19l-2.75-1.25L19 15z"
    ),
    Check("M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z"),
    Person(
        "M12 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm0 2c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z"
    ),
    Link(
        "M3.9 12c0-1.71 1.39-3.1 3.1-3.1h4V7H7c-2.76 0-5 2.24-5 5s2.24 5 5 5h4v-1.9H7c-1.71 0-3.1-1.39-3.1-3.1zM8 13h8v-2H8v2zm9-6h-4v1.9h4c1.71 0 3.1 1.39 3.1 3.1s-1.39 3.1-3.1 3.1h-4V17h4c2.76 0 5-2.24 5-5s-2.24-5-5-5z"
    ),
    Logout(
        "M17 7l-1.41 1.41L18.17 11H8v2h10.17l-2.58 2.58L17 17l5-5zM4 5h8V3H4c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h8v-2H4V5z"
    ),
    Server(
        "M20 13H4c-.55 0-1 .45-1 1v6c0 .55.45 1 1 1h16c.55 0 1-.45 1-1v-6c0-.55-.45-1-1-1zM7 19c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2zM20 3H4c-.55 0-1 .45-1 1v6c0 .55.45 1 1 1h16c.55 0 1-.45 1-1V4c0-.55-.45-1-1-1zM7 9c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2z"
    ),
    Play("M8 5v14l11-7z"),
    Pause("M6 19h4V5H6v14zm8-14v14h4V5h-4z"),
    Replay("M12 5V1L7 6l5 5V7c3.31 0 6 2.69 6 6s-2.69 6-6 6-6-2.69-6-6H4c0 4.42 3.58 8 8 8s8-3.58 8-8-3.58-8-8-8z"),
    Forward("M18 13c0 3.31-2.69 6-6 6s-6-2.69-6-6 2.69-6 6-6v4l5-5-5-5v4c-4.42 0-8 3.58-8 8s3.58 8 8 8 8-3.58 8-8h-2z"),
    SkipPrevious("M6 6h2v12H6zm3.5 6l8.5 6V6z"),
    SkipNext("M6 18l8.5-6L6 6v12zM16 6v12h2V6h-2z"),
    Stop("M6 6h12v12H6z"),
    Tune(
        "M3 17v2h6v-2H3zM3 5v2h10V5H3zm10 16v-2h8v-2h-8v-2h-2v6h2zM7 9v2H3v2h4v2h2V9H7zm14 4v-2H11v2h10zm-6-4h2V7h4V5h-4V3h-2v6z"
    ),
    Subtitles(
        "M20 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zM4 12h4v2H4v-2zm10 6H4v-2h10v2zm6 0h-4v-2h4v2zm0-4H10v-2h10v2z"
    ),
    Queue("M19 9H2v2h17V9zm0-4H2v2h17V5zM2 15h13v-2H2v2zm15-2v6l5-3-5-3z"),
    HighQuality(
        "M19 4H5c-1.11 0-2 .9-2 2v12c0 1.1.89 2 2 2h14c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zm-8 11H9.5v-2h-2v2H6V9h1.5v2.5h2V9H11v6zm7-1c0 .55-.45 1-1 1h-.75v1.5h-1.5V15H14c-.55 0-1-.45-1-1v-4c0-.55.45-1 1-1h3c.55 0 1 .45 1 1v4zm-3.5-.5h2v-3h-2v3z"
    ),
    Speed(
        "M20.38 8.57l-1.23 1.85a8 8 0 0 1-.22 7.58H5.07A8 8 0 0 1 15.58 6.85l1.85-1.23A10 10 0 0 0 3.35 19a2 2 0 0 0 1.72 1h13.85a2 2 0 0 0 1.74-1 10 10 0 0 0-.27-10.44zm-9.79 6.84a2 2 0 0 0 2.83 0l5.66-8.49-8.49 5.66a2 2 0 0 0 0 2.83z"
    ),
    Info(
        "M11 7h2v2h-2zm0 4h2v6h-2zm1-9C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8z"
    ),
    Schedule(
        "M11.99 2C6.47 2 2 6.48 2 12s4.47 10 9.99 10C17.52 22 22 17.52 22 12S17.52 2 11.99 2zM12 20c-4.42 0-8-3.58-8-8s3.58-8 8-8 8 3.58 8 8-3.58 8-8 8zm.5-13H11v6l5.25 3.15.75-1.23-4.5-2.67z"
    ),
    ChevronLeft("M15.41 7.41L14 6l-6 6 6 6 1.41-1.41L10.83 12z"),
    ChevronRight("M10 6L8.59 7.41 13.17 12l-4.58 4.59L10 18l6-6z"),
    ExpandLess("M12 8l-6 6 1.41 1.41L12 10.83l4.59 4.58L18 14z"),
    ExpandMore("M16.59 8.59L12 13.17 7.41 8.59 6 10l6 6 6-6z"),
    Palette(
        "M12 3c-4.97 0-9 4.03-9 9s4.03 9 9 9c.83 0 1.5-.67 1.5-1.5 0-.39-.15-.74-.39-1.01-.23-.26-.38-.61-.38-.99 0-.83.67-1.5 1.5-1.5H16c2.76 0 5-2.24 5-5 0-4.42-4.03-8-9-8zm-5.5 9c-.83 0-1.5-.67-1.5-1.5S5.67 9 6.5 9 8 9.67 8 10.5 7.33 12 6.5 12zm3-4C8.67 8 8 7.33 8 6.5S8.67 5 9.5 5s1.5.67 1.5 1.5S10.33 8 9.5 8zm5 0c-.83 0-1.5-.67-1.5-1.5S13.67 5 14.5 5s1.5.67 1.5 1.5S15.33 8 14.5 8zm3 4c-.83 0-1.5-.67-1.5-1.5S16.67 9 17.5 9s1.5.67 1.5 1.5-.67 1.5-1.5 1.5z"
    ),
    Build(
        "M22.7 19l-9.1-9.1c.9-2.3.4-5-1.5-6.9-2-2-5-2.4-7.4-1.3L9 6 6 9 1.6 4.7C.4 7.1.9 10.1 2.9 12.1c1.9 1.9 4.6 2.4 6.9 1.5l9.1 9.1c.4.4 1 .4 1.4 0l2.3-2.3c.5-.4.5-1.1.1-1.4z"
    ),
    Close("M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z"),
    Add("M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z"),
    Download("M19 9h-4V3H9v6H5l7 7 7-7zM5 18v2h14v-2H5z"),
    Group(
        "M16 11c1.66 0 2.99-1.34 2.99-3S17.66 5 16 5c-1.66 0-3 1.34-3 3s1.34 3 3 3zm-8 0c1.66 0 2.99-1.34 2.99-3S9.66 5 8 5C6.34 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5zm8 0c-.29 0-.62.02-.97.05 1.16.84 1.97 1.97 1.97 3.45V19h6v-2.5c0-2.33-4.67-3.5-7-3.5z"
    ),
    Lock(
        "M18 8h-1V6c0-2.76-2.24-5-5-5S7 3.24 7 6v2H6c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V10c0-1.1-.9-2-2-2zm-6 9c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2zm3.1-9H8.9V6c0-1.71 1.39-3.1 3.1-3.1 1.71 0 3.1 1.39 3.1 3.1v2z"
    ),
    Sort("M3 18h6v-2H3v2zM3 6v2h18V6H3zm0 7h12v-2H3v2z"),
    Refresh(
        "M17.65 6.35C16.2 4.9 14.21 4 12 4c-4.42 0-7.99 3.58-7.99 8s3.57 8 7.99 8c3.73 0 6.84-2.55 7.73-6h-2.08c-.82 2.33-3.04 4-5.65 4-3.31 0-6-2.69-6-6s2.69-6 6-6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z"
    ),
    FastForward("M4 18l8.5-6L4 6v12zm9-12v12l8.5-6L13 6z"),
    ScaleFit(
        "M17 4h3c1.1 0 2 .9 2 2v2h-2V6h-3V4zM4 8V6h3V4H4c-1.1 0-2 .9-2 2v2h2zm16 8v2h-3v2h3c1.1 0 2-.9 2-2v-2h-2zM7 18H4v-2H2v2c0 1.1.9 2 2 2h3v-2zM18 8H6v8h12V8z"
    ),
    ScaleFill(
        "M3 5v4h2V5h4V3H5c-1.1 0-2 .9-2 2zm2 10H3v4c0 1.1.9 2 2 2h4v-2H5v-4zm14 4h-4v2h4c1.1 0 2-.9 2-2v-4h-2v4zm0-16h-4v2h4v4h2V5c0-1.1-.9-2-2-2z"
    ),
    ScaleStretch(
        "M10 9h4V6h3l-5-5-5 5h3v3zm-1 1H6V7l-5 5 5 5v-3h3v-4zm14 2l-5-5v3h-3v4h3v3l5-5zm-9 3h-4v3H7l5 5 5-5h-3v-3z"
    ),
    Remove("M19 13H5v-2h14v2z"),
    Star("M12 17.27L18.18 21l-1.64-7.03L22 9.24l-7.19-.61L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21z"),
    StarBorder(
        "M22 9.24l-7.19-.62L12 2 9.19 8.63 2 9.24l5.46 4.73L5.82 21 12 17.27 18.18 21l-1.63-7.03L22 9.24zM12 15.4l-3.76 2.27 1-4.28-3.32-2.88 4.38-.38L12 6.1l1.71 4.04 4.38.38-3.32 2.88 1 4.28L12 15.4z"
    ),
    BookmarkAdd("M21 7h-2v2h-2V7h-2V5h2V3h2v2h2v2zm-2 14-7-3-7 3V5c0-1.1.9-2 2-2h7a5.002 5.002 0 0 0 5 7.9V21z"),
    Bookmark("M17 3H7c-1.1 0-1.99.9-1.99 2L5 21l7-3 7 3V5c0-1.1-.9-2-2-2z"),
    MoreVert(
        "M12 8c1.1 0 2-.9 2-2s-.9-2-2-2-2 .9-2 2 .9 2 2 2zm0 2c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm0 6c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2z"
    ),
    Layers(
        "M11.99 18.54l-7.37-5.73L3 14.07l9 7 9-7-1.63-1.27-7.38 5.74zM12 16l7.36-5.73L21 9l-9-7-9 7 1.63 1.27L12 16z"
    );

    val vector: ImageVector by lazy {
        ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f)
            .addPath(addPathNodes(path), fill = SolidColor(Color.White))
            .build()
    }
}

@Composable
fun GlyphIcon(glyph: Glyph, size: Dp, tint: Color, modifier: Modifier = Modifier) {
    Icon(glyph.vector, contentDescription = null, modifier = modifier.size(size), tint = tint)
}
