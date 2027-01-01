package app.tether.phone.ui.screen

import androidx.compose.ui.geometry.Size

/** All of the picture in the view. [shape] is width by height. */
fun pictureSize(viewWidth: Float, viewHeight: Float, shape: Float): Pair<Float, Float> {
    val width = minOf(viewWidth, viewHeight * shape)
    return width to width / shape
}

/**
 * Whether the buttons in the upper corner lie on the picture and not on a bar. They reach
 * [side] into [view] from its edge and [down] from the top.
 */
internal fun onPicture(view: Size, shape: Float, side: Float, down: Float): Boolean {
    val (width, height) = pictureSize(view.width, view.height, shape)
    return (view.width - width) / 2 < side && (view.height - height) / 2 < down
}
