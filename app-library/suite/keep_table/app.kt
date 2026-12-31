import exact.app.*
import exact.types.*

class KeepTableApp {
    private var held: Table<Item>? = null

    fun makeItems(count: Double, tag: String): Table<Item> {
        val n = count.toInt()
        val builder = TableBuilder(Item, n)
        for (i in 0 until n) {
            builder.push(Item(id = i.toDouble(), active = i % 2 == 0, label = "$tag-$i"))
        }
        return builder.finish()
    }

    fun rememberItems(items: Table<Item>): String {
        val len = items.size
        held = items
        return "kept:$len"
    }

    fun readKept(tick: Double): String {
        val table = held ?: return "empty"
        if (table.isEmpty) return "empty"
        var sum = 0.0
        for (row in table) sum += row.id
        val first = table[0].label
        val last = table[table.size - 1].label
        return "${table.size}:${sum.toLong()}:$first:$last"
    }
}

val exactApp = exactExport(::KeepTableApp, "makeItems", "rememberItems", "readKept")
