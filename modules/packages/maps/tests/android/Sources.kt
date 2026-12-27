package org.maplibre.android.style.sources

import org.maplibre.geojson.Geometry

abstract class Source(val id: String)

class GeoJsonSource(id: String, var geometry: Geometry) : Source(id) {
    var writes = 0
    fun setGeoJson(geometry: Geometry) { this.geometry = geometry; writes++ }
}
