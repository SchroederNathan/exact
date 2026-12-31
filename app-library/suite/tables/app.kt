import exact.app.*
import exact.types.*

class TablesApp {
    fun makeItems(count: Double, tag: String): Table<Item> {
        val n = count.toInt()
        val builder = TableBuilder(Item, n)
        for (i in 0 until n) {
            builder.push(Item(id = i.toDouble(), active = i % 2 == 0, label = "$tag-$i"))
        }
        val editor = builder.finish().edit()
        if (n > 0) {
            editor.set(0, Item(id = 0.0, active = true, label = "$tag-0"))
        }
        return editor.finish()
    }

    fun echoItems(items: Table<Item>): Table<Item> = items

    fun sumItems(items: Table<Item>): String {
        if (items.isEmpty) return "empty"
        var sum = 0.0
        for (row in items) sum += row.id
        val first = items[0].label
        val last = items[items.size - 1].label
        return "${items.size}:${sum.toLong()}:$first:$last"
    }
}

val exactApp = exactExport(::TablesApp, "makeItems", "echoItems", "sumItems")
