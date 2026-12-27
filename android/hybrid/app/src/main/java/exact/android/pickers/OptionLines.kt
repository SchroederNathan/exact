package exact.android

import android.R
import android.content.Context
import android.text.SpannableString
import android.text.Spanned
import android.text.style.TextAppearanceSpan
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.ListPopupWindow
import android.widget.ListView
import android.widget.TextView

internal const val OPTION_LINES = true

/** The compiler puts this between a title and the line under it. */
private const val LINE = "\t\n"

internal fun hasLines(choices: Choices) = choices.options.any { LINE in it.title }

private class OptionRows(
    private val context: Context,
    private val options: List<Choice>,
    private val direction: Int,
) : BaseAdapter() {
    override fun getCount() = options.size
    override fun getItem(position: Int) = options[position]
    override fun getItemId(position: Int) = position.toLong()
    override fun areAllItemsEnabled() = false
    override fun isEnabled(position: Int) = options[position].enabled
    override fun getViewTypeCount() = 3
    override fun getItemViewType(position: Int): Int {
        val choice = options[position]
        return if (choice.isHeading) 1 else if (choice.endsGroup) 2 else 0
    }

    override fun getView(position: Int, recycled: View?, parent: ViewGroup): View {
        val choice = options[position]
        if (choice.endsGroup) return recycled ?: divider()
        val row = recycled as TextView? ?: if (choice.isHeading) {
            TextView(context, null, R.attr.listSeparatorTextViewStyle)
        } else {
            LayoutInflater.from(context).inflate(R.layout.simple_list_item_single_choice, parent, false) as TextView
        }
        row.layoutDirection = direction
        row.isAccessibilityHeading = choice.isHeading
        row.isEnabled = choice.enabled || choice.isHeading
        row.text = twoLines(choice.title)
        return row
    }

    /** The end of a group. */
    private fun divider(): View {
        val line = View(context)
        val style = context.obtainStyledAttributes(intArrayOf(R.attr.listDivider))
        line.background = style.getDrawable(0)
        style.recycle()
        line.minimumHeight = maxOf(1, line.background?.intrinsicHeight ?: 0)
        line.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        return line
    }

    private fun twoLines(title: String): CharSequence {
        val end = title.indexOf(LINE)
        if (end < 0) return title
        val text = SpannableString(title.replaceRange(end, end + LINE.length, "\n"))
        val small = TextAppearanceSpan(context, R.style.TextAppearance_DeviceDefault_Small)
        text.setSpan(small, end + 1, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        return text
    }
}

/** A popup menu keeps each title on one line, so a list shows the options. Returns what closes it. */
internal fun showRows(
    context: Context,
    anchor: View,
    choices: Choices,
    choose: (Int) -> Unit,
    closed: () -> Unit,
): () -> Unit {
    val rows = OptionRows(context, choices.options, anchor.layoutDirection)
    val list = ListPopupWindow(context, null, R.attr.popupMenuStyle)
    val parent = FrameLayout(context)
    val any = View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED)
    val widest = choices.options.indices.maxOf { index ->
        rows.getView(index, null, parent).apply { measure(any, any) }.measuredWidth
    }
    // A long explanation wraps before the list touches the sides of the window.
    val room = maxOf(0, anchor.rootView.width - (32 * context.resources.displayMetrics.density).toInt())
    list.setContentWidth(maxOf(anchor.width, minOf(widest, room)))
    list.setAdapter(rows)
    list.anchorView = anchor
    list.isModal = true
    list.setOnItemClickListener { _, _, index, _ ->
        choose(index)
        list.dismiss()
    }
    list.setOnDismissListener(closed)
    list.show()
    val rowsView = list.listView
    rowsView?.choiceMode = ListView.CHOICE_MODE_SINGLE
    if (choices.selected >= 0) {
        rowsView?.setItemChecked(choices.selected, true)
        list.setSelection(choices.selected)
    }
    return list::dismiss
}
