package org.maplibre.android.style.layers

abstract class Layer(val id: String, val sourceId: String) {
    val properties = mutableMapOf<String, Any?>()
    fun setProperties(vararg values: PropertyValue<*>) = values.forEach { properties[it.name] = it.value }
}

class LineLayer(id: String, source: String) : Layer(id, source)

class FillLayer(id: String, source: String) : Layer(id, source)
