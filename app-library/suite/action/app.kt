import exact.app.*

class ActionApp {
    fun saveItem(item: String): String {
        if (item == "bad") throw ExactError.code("E_REFUSED", "bad item")
        return "saved:$item"
    }
}

val exactApp = exactExport(::ActionApp, "saveItem")
