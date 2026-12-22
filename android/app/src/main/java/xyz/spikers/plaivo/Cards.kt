package xyz.spikers.plaivo

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Border
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.LocalContentColor
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import coil3.compose.AsyncImage
import uniffi.plaivo_ffi.Card as MediaCard
import uniffi.plaivo_ffi.Download
import uniffi.plaivo_ffi.ItemKind

private val cardShape = RoundedCornerShape(8.dp)

val LocalCardMenu = staticCompositionLocalOf<((MenuTarget) -> Unit)?> { null }

val LocalPlay = staticCompositionLocalOf<(server: String, key: String) -> Unit> { { _, _ -> } }

val MediaCard.id
    get() = "$server/$key"

val Download.id
    get() = "$server/$key"

private val dimScrim = Color.Black.copy(alpha = 0.3f)

private fun tileRatio(wide: Boolean) = if (wide) 16f / 9f else 2f / 3f

@Composable
@ReadOnlyComposable
private fun tileWidth(wide: Boolean) = (if (wide) Dims.wide else Dims.poster) * LocalCardScale.current

@Composable
fun MediaTile(
    card: MediaCard?,
    wide: Boolean,
    modifier: Modifier = Modifier,
    dim: () -> Boolean = { false },
    onFocus: () -> Unit = {},
    onClick: () -> Unit,
) {
    val menu = LocalCardMenu.current
    val onLongClick = card?.let { c -> menu?.let { { it(c.menuTarget) } } }
    val ratio = tileRatio(wide)
    val source = if (LocalTouch.current) remember { MutableInteractionSource() } else null
    Column(
        modifier
            .width(tileWidth(wide))
            .then(
                if (source == null) Modifier
                else
                    Modifier.combinedClickable(
                        interactionSource = source,
                        indication = null,
                        onLongClick = onLongClick,
                        onClick = onClick,
                    )
            )
    ) {
        if (source != null)
            Box(
                Modifier.fillMaxWidth()
                    .aspectRatio(ratio)
                    .clip(cardShape)
                    .background(Palette.surface)
                    .indication(source, ripple())
            ) {
                if (card != null) TileArt(card, dim)
            }
        else
            PosterSurface(
                onClick = onClick,
                modifier = Modifier.fillMaxWidth().aspectRatio(ratio).onFocusChanged { if (it.isFocused) onFocus() },
                onLongClick = onLongClick,
            ) {
                if (card != null) TileArt(card, dim)
            }
        Text(
            card?.title.orEmpty(),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            color = Palette.text,
            modifier = Modifier.padding(top = 6.dp),
        )
        Text(
            card?.subtitle.orEmpty(),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            fontSize = 11.sp,
            color = Palette.muted,
        )
    }
}

private fun kindGlyph(kind: ItemKind) =
    when (kind) {
        ItemKind.SHOW,
        ItemKind.SEASON,
        ItemKind.EPISODE -> Glyph.Tv
        ItemKind.PERSON -> Glyph.Person
        else -> Glyph.Movie
    }

@Composable
private fun TileArt(card: MediaCard, dim: () -> Boolean) {
    Box(Modifier.fillMaxSize()) {
        var failed by remember(card.image) { mutableStateOf(false) }
        if (card.image == null || failed)
            GlyphIcon(kindGlyph(card.kind), 40.dp, Palette.text.copy(alpha = 0.25f), Modifier.align(Alignment.Center))
        AsyncImage(
            model = card.image,
            contentDescription = card.title,
            contentScale = ContentScale.Crop,
            onError = { failed = true },
            modifier =
                Modifier.fillMaxSize().drawWithContent {
                    drawContent()
                    if (dim()) drawRect(dimScrim)
                },
        )
        if (card.progress > 0f && !card.watched) {
            Box(
                Modifier.align(Alignment.BottomCenter)
                    .padding(6.dp)
                    .fillMaxWidth()
                    .height(4.dp)
                    .background(Palette.surface, CircleShape)
            ) {
                Box(Modifier.fillMaxWidth(card.progress).height(4.dp).background(Palette.text, CircleShape))
            }
        }
        if (card.watched && LocalAppearance.current.watchedIndicators) {
            Box(
                Modifier.align(Alignment.TopEnd)
                    .padding(4.dp)
                    .size(22.dp)
                    .shadow(4.dp, CircleShape)
                    .background(Palette.text, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                GlyphIcon(Glyph.Check, 15.dp, Palette.bg)
            }
        } else if (!card.watched && card.unwatched > 0uL) {
            Box(
                Modifier.align(Alignment.TopEnd)
                    .padding(4.dp)
                    .height(22.dp)
                    .widthIn(min = 22.dp)
                    .shadow(4.dp, CircleShape)
                    .background(Palette.text, CircleShape)
                    .padding(horizontal = 6.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    if (card.unwatched > 999uL) "999+" else card.unwatched.toString(),
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Bold,
                    color = Palette.bg,
                )
            }
        }
    }
}

@Composable
fun SeeAll(wide: Boolean, dim: () -> Boolean = { false }, onClick: () -> Unit) {
    val ratio = tileRatio(wide)
    Column(Modifier.width(tileWidth(wide))) {
        if (LocalTouch.current)
            Tap(onClick, Modifier.fillMaxWidth().aspectRatio(ratio), cardShape, Palette.surface, Palette.text) {
                SeeAllLabel(dim)
            }
        else
            PosterSurface(onClick, Modifier.fillMaxWidth().aspectRatio(ratio), focusedColor = Palette.tint(0.12f)) {
                SeeAllLabel(dim)
            }
    }
}

@Composable
private fun SeeAllLabel(dim: () -> Boolean) {
    Column(
        Modifier.fillMaxSize().graphicsLayer { alpha = if (dim()) 0.54f else 1f },
        verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        GlyphIcon(Glyph.ChevronRight, 28.dp, Palette.text)
        Text("See all", fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = Palette.text)
    }
}

@Composable
internal fun PosterSurface(
    onClick: () -> Unit,
    modifier: Modifier,
    shape: Shape = cardShape,
    focusedColor: Color = Palette.surface,
    onLongClick: (() -> Unit)? = null,
    content: @Composable BoxScope.() -> Unit,
) {
    Surface(
        onClick = onClick,
        modifier = modifier.sideEntryTarget(),
        onLongClick = onLongClick,
        shape = ClickableSurfaceDefaults.shape(shape),
        colors =
            ClickableSurfaceDefaults.colors(containerColor = Palette.surface, focusedContainerColor = focusedColor),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1f),
        border =
            ClickableSurfaceDefaults.border(focusedBorder = Border(BorderStroke(2.5.dp, Palette.text), shape = shape)),
        content = content,
    )
}

@Composable
internal fun Tap(
    onClick: () -> Unit,
    modifier: Modifier,
    shape: Shape,
    color: Color,
    contentColor: Color,
    onLongClick: (() -> Unit)? = null,
    content: @Composable BoxScope.() -> Unit,
) {
    Box(
        modifier.clip(shape).background(color).combinedClickable(onLongClick = onLongClick, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        CompositionLocalProvider(LocalContentColor provides contentColor) { content() }
    }
}

@Composable
internal fun FocusSurface(
    onClick: () -> Unit,
    modifier: Modifier,
    shape: Shape,
    color: Color,
    contentColor: Color,
    focusedColor: Color,
    ring: Color? = contentColor,
    ringInset: Dp = 0.dp,
    outline: Color? = null,
    pressedColor: Color = focusedColor,
    enabled: Boolean = true,
    onLongClick: (() -> Unit)? = null,
    interactionSource: MutableInteractionSource? = null,
    content: @Composable BoxScope.() -> Unit,
) {
    val idle = outline?.let { Border(BorderStroke(1.dp, it), shape = shape) } ?: Border.None
    Surface(
        onClick = onClick,
        modifier = modifier.sideEntryTarget(),
        onLongClick = onLongClick,
        enabled = enabled,
        shape = ClickableSurfaceDefaults.shape(shape),
        colors =
            ClickableSurfaceDefaults.colors(
                containerColor = color,
                contentColor = contentColor,
                focusedContainerColor = focusedColor,
                focusedContentColor = contentColor,
                pressedContainerColor = pressedColor,
                pressedContentColor = contentColor,
                disabledContainerColor = color,
                disabledContentColor = contentColor,
            ),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1f),
        border =
            ClickableSurfaceDefaults.border(
                border = idle,
                focusedBorder = ring?.let { Border(BorderStroke(2.dp, it), inset = ringInset, shape = shape) } ?: idle,
            ),
        interactionSource = interactionSource,
        content = content,
    )
}
