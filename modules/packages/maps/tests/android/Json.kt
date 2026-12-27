package org.json

import com.google.gson.JsonArray
import com.google.gson.JsonElement
import com.google.gson.JsonNull
import com.google.gson.JsonObject
import com.google.gson.JsonParser
import com.google.gson.JsonPrimitive

// Android's jar has no code to run here. Gson reads the text.
private fun element(value: Any?): JsonElement = when (value) {
    is JSONObject -> value.json
    is JSONArray -> value.json
    is Number -> JsonPrimitive(value)
    is String -> JsonPrimitive(value)
    else -> JsonNull.INSTANCE
}

class JSONException(message: String) : Exception(message)

class JSONObject(val json: JsonObject) {
    companion object { @JvmField val NULL = Any() }

    constructor() : this(JsonObject())
    constructor(text: String) : this(JsonParser.parseString(text).asJsonObject)

    override fun toString() = json.toString()
    fun put(name: String, value: Any?) = apply { json.add(name, element(value)) }
    fun has(name: String) = json.has(name)
    fun isNull(name: String) = json[name]?.isJsonNull != false
    fun getString(name: String): String = json[name].asString
    fun getDouble(name: String) = optDouble(name).also { if (it.isNaN()) throw JSONException("$name is not a number") }
    fun optDouble(name: String) = if (isNull(name)) Double.NaN else json[name].asDouble
    fun getJSONObject(name: String) = JSONObject(json.getAsJsonObject(name))
    fun getJSONArray(name: String) = JSONArray(json.getAsJsonArray(name))
}

class JSONArray(val json: JsonArray) {
    constructor() : this(JsonArray())
    constructor(items: Collection<Any?>) : this(JsonArray().apply { items.forEach { add(element(it)) } })
    constructor(text: String) : this(JsonParser.parseString(text).asJsonArray)

    fun put(item: Any?) = apply { json.add(element(item)) }
    fun length() = json.size()
    fun getString(at: Int): String = json[at].asString
    fun getJSONObject(at: Int) = JSONObject(json[at].asJsonObject)
}
