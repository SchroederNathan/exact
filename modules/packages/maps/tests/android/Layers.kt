package org.maplibre.android.style.layers

import org.maplibre.android.style.expressions.Expression

abstract class Layer(val id: String, val sourceId: String) {
    /** A style that goes away keeps its layers. */
    var added = false
    val properties = mutableMapOf<String, Any?>()
    fun setProperties(vararg values: PropertyValue<*>) = values.forEach { properties[it.name] = it.value }
}

class LineLayer(id: String, source: String) : Layer(id, source)

class FillLayer(id: String, source: String) : Layer(id, source)

class CircleLayer(id: String, source: String) : Layer(id, source)

class SymbolLayer(id: String, source: String) : Layer(id, source) {
    fun setFilter(filter: Expression) = Unit
}
