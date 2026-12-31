package exact.android

/** How many pictures the renderer still knows after they left the scene. What it made of them has a limit of its own. */
private const val LEFT = 200

/**
 * The pictures that the renderer knows. A list takes the rows that scroll away out of the scene, and has them again when it
 * is scrolled back. So the renderer still knows the pictures that left last, or each would be decoded and scaled again.
 */
internal class KnownPictures(private val forget: (String) -> Unit) {
    /** The width of each by its source, or 0 if the renderer has only what it made of it. */
    private val widths = HashMap<String, Int>()
    /** Those that the scene names no more, the longest first. */
    private val left = LinkedHashSet<String>()

    fun has(url: String, width: Int) = (widths[url] ?: 0) >= width

    /** Whether the renderer has a picture of it, or what it made of one. */
    fun shows(url: String) = url in widths

    fun add(url: String, width: Int) {
        widths[url] = width
    }

    /** The renderer is to have the pixels no more. Whether it was given them. */
    fun lose(url: String) = has(url, 1).also { if (it) widths[url] = 0 }

    /** Takes the sources that the scene names. Of the others, it forgets those of which [stays] is false. */
    fun sync(scene: Set<String>, stays: (String) -> Boolean) {
        left.removeAll { it in scene }
        for (url in widths.keys) if (url !in scene) left.add(url)
        forgetLeft { left.size > LEFT || !stays(it) }
    }

    /** Forgets all that the scene names no more. */
    fun trim() = forgetLeft { true }

    private inline fun forgetLeft(goes: (String) -> Boolean) {
        val each = left.iterator()
        while (each.hasNext()) {
            val url = each.next()
            if (!goes(url)) continue
            each.remove()
            widths.remove(url)
            forget(url)
        }
    }
}
