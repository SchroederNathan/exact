package exact.android

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.media.ExifInterface
import exact.android.app.Answer
import exact.android.app.Arguments
import exact.android.images.AppFiles
import exact.modules.exact_vision.invokeExact
import exact.modules.exact_vision.PictureReader
import exact.modules.exact_vision.canReadPicture
import exact.modules.exact_vision.eyeProbability
import exact.modules.exact_vision.faceMeasurement
import exact.modules.exact_vision.detectFaces
import exact.modules.exact_vision.cropImage
import exact.modules.exact_vision.resizeImage
import exact.modules.exact_vision.VisionBox
import java.io.DataInputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.CancellationException
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine
import kotlin.math.abs

// Run off main with the visitor bindings, AppFiles and loopback HTTP enabled. Put wall.png, oversize.png
// (a blank 16000×9000 one-bit PNG) and the public-domain 512 px portrait in files/data.
// Put sideways.jpg there too.
// Save https://scikit-image.org/docs/stable/api/skimage.data.html#skimage.data.astronaut as portrait.png.
internal suspend fun readFaces(app: android.content.Context) {
    val path = "app:/data/portrait.png"
    check(canReadPicture(path, listOf(path)))
    check(canReadPicture(path, listOf("app:")))
    check(!canReadPicture(path, listOf("app:/data/portrait")))
    val folder = File(app.filesDir, "data")
    val source = BitmapFactory.decodeFile(File(folder, "portrait.png").path)
    val turned = Bitmap.createBitmap(source, 0, 0, 512, 512, Matrix().apply { setRotate(-90f) }, false)
    val file = File(folder, "turned.jpg")
    file.outputStream().use { turned.compress(Bitmap.CompressFormat.JPEG, 98, it) }
    ExifInterface(file.path).apply {
        setAttribute(ExifInterface.TAG_ORIENTATION, "6")
        setAttribute(ExifInterface.TAG_GPS_LATITUDE, "45/1,0/1,0/1")
        setAttribute(ExifInterface.TAG_GPS_LATITUDE_REF, "N")
        saveAttributes()
    }
    val context = ExactModuleContext(app)
    suspend fun read(name: String, limit: Long? = null) = detectFaces(context, "app:/data/$name", limit)
    try {
        suspend fun refused(name: String, code: String, limit: Long? = null) {
            val error = runCatching { read(name, limit) }.exceptionOrNull()
            check(error is ExactCallFailure && error.code == code) { "$name expected $code, got $error" }
        }
        File(folder, "broken.png").writeText("not an image")
        refused("../portrait.png", "NotAllowedError")
        refused("absent.png", "NotFoundError")
        refused("broken.png", "InvalidStateError")
        refused("portrait.png", "invalidArgument", 0)
        refused("portrait.png", "invalidArgument", -1)
        val session = ExactModuleContext(app)
        val call = ExactModuleContext(app, session = session)
        session.close()
        val stopped = runCatching { detectFaces(call, path, null) }.exceptionOrNull()
        check(stopped is CancellationException) { "Closed session returned $stopped" }
        val closed = PictureReader()
        closed.close()
        check(runCatching { closed.read(context) { Unit } }.exceptionOrNull() is CancellationException)
        for (value in listOf(Float.NaN, Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY)) {
            check(eyeProbability(value) == null)
            check(runCatching { faceMeasurement(value) }.exceptionOrNull() is IllegalArgumentException)
        }
        refused("oversize.png", "InvalidStateError")
        val padded = File(folder, "padded.png")
        File(folder, "portrait.png").copyTo(padded, overwrite = true)
        java.io.RandomAccessFile(padded, "rw").use {
            val limit = 50L shl 20
            it.setLength(limit)
            check(read(padded.name).faces.size == 1)
            it.setLength(limit + 1)
            refused(padded.name, "InvalidStateError")
            it.setLength(0)
            refused(padded.name, "InvalidStateError")
        }
        val front = read("portrait.png")
        val rotated = read("turned.jpg")
        checkUpload(app, context, file, rotated.faces.single().boundingBox)
        checkResize(app, context)
        for (page in listOf(front, rotated)) {
            check(page.width == 512.0 && page.height == 512.0)
            val face = page.faces.single()
            val box = face.boundingBox
            // Vision on macOS measures 171,72 104x104. ML Kit includes more forehead.
            check(abs(box.x - 171) < 30 && abs(box.y - 72) < 30)
            check(abs(box.width - 104) < 30 && abs(box.height - 104) < 30)
            check(face.landmarks.map { it.type }.sorted() == listOf("eye", "eye", "mouth", "nose"))
            check(face.landmarks.flatMap { it.locations }.all { it.x in 150.0..300.0 && it.y in 55.0..190.0 })
            check(face.android?.leftEyeOpenProbability != null && face.android.rightEyeOpenProbability != null)
            check(face.faceCaptureQuality == null)
        }
        suspend fun transformed(bitmap: Bitmap): exact.modules.exact_vision.DetectedFace {
            File(folder, "pose.png").outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
            return read("pose.png").faces.single()
        }
        val edge = transformed(Bitmap.createBitmap(source, 0, 0, 512, 135)).boundingBox
        check(edge.y + edge.height > 145)
        suspend fun pose(x: Float, y: Float, degrees: Float) = transformed(
            Bitmap.createBitmap(source, 0, 0, 512, 512, Matrix().apply {
                setSkew(x, y)
                postRotate(degrees)
            }, true)
        ).pose
        // Vision on the same PNGs reports yaw -12 and +14, pitch -10 on both,
        // and roll +30 and -25 on the two tilted pictures.
        val left = pose(.38f, .15f, 15f)
        val right = pose(-.38f, -.15f, -15f)
        check(left.yaw < -5 && right.yaw > 5)
        check(left.pitch < -5 && right.pitch < -5)
        check(pose(-.38f, .15f, 15f).roll > 20)
        check(pose(.38f, -.15f, -15f).roll < -20)
        val wall = read("wall.png")
        check(wall.width == 4096.0 && wall.height == 512.0 && wall.faces.isEmpty())
        val other = ExactModuleContext(app)
        val cancelled = cancellation { detectFaces(other, "app:/data/wall.png", null) }
        other.retire()
        check(cancelled.get(30, TimeUnit.SECONDS))
        check(read("portrait.png", 1).faces.size == 1)
    } finally {
        context.retire()
    }
}

private fun cancellation(work: suspend () -> Unit): CompletableFuture<Boolean> {
    val cancelled = CompletableFuture<Boolean>()
    work.startCoroutine(object : Continuation<Unit> {
        override val context = EmptyCoroutineContext
        override fun resumeWith(result: Result<Unit>) {
            cancelled.complete(result.exceptionOrNull() is CancellationException)
        }
    })
    return cancelled
}

private suspend fun checkUpload(app: android.content.Context, context: ExactModuleContext, file: File, box: VisionBox) {
    val image = "app:/data/${file.name}"
    fun saved(path: String): File {
        check(path.startsWith("app:/tmp/picked/"))
        return checkNotNull(AppFiles.forApp(app.filesDir, app.cacheDir).path(path)).toFile()
    }
    val args = Answer().apply {
        list(listOf(box), 1) {
            record(2) {
                record(4) {
                    number(box.height)
                    number(box.width)
                    number(box.x)
                    number(box.y)
                }
                text(image)
            }
        }
    }
    val reply = invokeExact(context, "cropImage", args.finish(), { _, _, _, _ -> error("command") }) { _, _ -> error("stream") }
    val path = Arguments(reply).text()
    // FilePicker sweeps entries without the current process prefix on the next pick.
    check(saved(path).name.startsWith("${android.os.Process.myPid()}-"))
    val server = java.net.ServerSocket(0, 1, java.net.InetAddress.getByName("127.0.0.1"))
    server.use {
        val received = CompletableFuture.supplyAsync {
            server.soTimeout = 10000
            server.accept().use { socket ->
                socket.soTimeout = 10000
                val input = DataInputStream(socket.getInputStream())
                var line = input.readLine()
                check(line == "PUT /visitor HTTP/1.1")
                var length = 0
                while (true) {
                    line = input.readLine() ?: error("Incomplete request")
                    if (line.isEmpty()) break
                    if (line.startsWith("Content-Length:", ignoreCase = true)) length = line.substringAfter(':').trim().toInt()
                }
                val body = ByteArray(length)
                input.readFully(body)
                socket.getOutputStream().write("HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n".toByteArray())
                body
            }
        }
        val pngFile = saved(path)
        val put = URL("http://127.0.0.1:${server.localPort}/visitor").openConnection() as HttpURLConnection
        try {
            put.requestMethod = "PUT"
            put.doOutput = true
            put.readTimeout = 10000
            put.setFixedLengthStreamingMode(pngFile.length())
            put.outputStream.use { out -> pngFile.inputStream().use { it.copyTo(out) } }
            check(put.responseCode == 204)
        } finally {
            put.disconnect()
        }
        val bytes = received.get(15, TimeUnit.SECONDS)
        check(bytes.take(8) == listOf<Byte>(-119, 80, 78, 71, 13, 10, 26, 10))
        check(!bytes.toString(Charsets.ISO_8859_1).contains("eXIf"))
        val png = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        check(png.width == box.width.toInt() && png.height == box.height.toInt())
        val raw = BitmapFactory.decodeFile(file.path)
        for (x in listOf(0, png.width - 1)) for (y in listOf(0, png.height - 1)) {
            val expected = raw.getPixel(box.y.toInt() + y, raw.height - 1 - box.x.toInt() - x)
            check(png.getPixel(x, y) == expected)
        }
    }
    val portrait = saved(cropImage(context, "app:/data/portrait.png", box))
    val original = BitmapFactory.decodeFile(File(file.parentFile, "portrait.png").path)
    val crop = BitmapFactory.decodeFile(portrait.path)
    check(crop.sameAs(Bitmap.createBitmap(original, box.x.toInt(), box.y.toInt(), crop.width, crop.height)))

    val whole = saved(cropImage(context, "app:/data/portrait.png", VisionBox(0.0, 0.0, 512.0, 512.0)))
    check(BitmapFactory.decodeFile(whole.path).sameAs(original))

    val owner = ExactModuleContext(app)
    val call = ExactModuleContext(app, session = owner)
    val reader = call.service(PictureReader::class.java) { PictureReader() }
    // Queue the crop behind this read so the session closes before the crop starts.
    val pending = reader.read(call) {
        cancellation { cropImage(call, image, box) }.also { owner.close() }
    }
    check(kotlin.coroutines.suspendCoroutine<Boolean> { reply ->
        pending.whenComplete { value, error ->
            reply.resumeWith(if (error == null) Result.success(value) else Result.failure(error))
        }
    })

    val clipped = saved(cropImage(context, image, VisionBox(-1.0, 510.5, 3.1, 10.0)))
    BitmapFactory.decodeFile(clipped.path).also { check(it.width == 3 && it.height == 2) }
    for (x in listOf(0.0, 512.0)) {
        val bad = runCatching { cropImage(context, image, VisionBox(x, 0.0, x, 1.0)) }.exceptionOrNull()
        check(bad is ExactCallFailure && bad.code == "invalidArgument")
    }
    val sample = File(file.parentFile, "sample.jpg")
    val camera = BitmapFactory.decodeFile(file.path)
    sample.outputStream().use {
        Bitmap.createBitmap(camera, 0, 0, 410, 300).compress(Bitmap.CompressFormat.JPEG, 98, it)
    }
    for (orientation in 1..8) {
        ExifInterface(sample.path).apply {
            setAttribute(ExifInterface.TAG_ORIENTATION, orientation.toString())
            saveAttributes()
        }
        val upright = ImageDecoder.decodeBitmap(ImageDecoder.createSource(sample)) { decoder, _, _ ->
            decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        }
        val session = ExactModuleContext(app)
        val output = saved(cropImage(session, "app:/data/sample.jpg", box))
        val actual = BitmapFactory.decodeFile(output.path)
        for (x in listOf(0, actual.width - 1)) for (y in listOf(0, actual.height - 1)) {
            check(actual.getPixel(x, y) == upright.getPixel(box.x.toInt() + x, box.y.toInt() + y)) {
                "EXIF $orientation at $x,$y"
            }
        }
        session.close()
        check(!output.exists())
    }
    // Upright columns 6..106 span encoded edges 6.75 and 119.25.
    val stripes = Bitmap.createBitmap(4608, 36, Bitmap.Config.ARGB_8888)
    for (x in 0 until stripes.width step 2) {
        for (y in 0 until stripes.height) stripes.setPixel(x, y, android.graphics.Color.WHITE)
    }
    val wide = File(file.parentFile, "wide.png")
    wide.outputStream().use { stripes.compress(Bitmap.CompressFormat.PNG, 100, it) }
    val preview = Bitmap.createScaledBitmap(stripes, 4096, 32, true)
    val part = saved(cropImage(context, "app:/data/wide.png", VisionBox(6.0, 0.0, 100.0, 32.0)))
    val stripe = BitmapFactory.decodeFile(part.path)
    for (x in 0 until 100) {
        val actual = android.graphics.Color.alpha(stripe.getPixel(x, 0))
        val expected = android.graphics.Color.alpha(preview.getPixel(x + 6, 0))
        check(abs(actual - expected) <= 1) { "Column $x has alpha $actual, expected $expected" }
    }
    val large = File(file.parentFile, "large.jpg")
    val pixels = Bitmap.createBitmap(4000, 3000, Bitmap.Config.ARGB_8888)
    large.outputStream().use { pixels.compress(Bitmap.CompressFormat.JPEG, 90, it) }
    pixels.recycle()
    val before = android.os.Debug.getNativeHeapAllocatedSize()
    val done = AtomicBoolean()
    val started = CompletableFuture<Unit>()
    val peak = CompletableFuture.supplyAsync {
        var high = android.os.Debug.getNativeHeapAllocatedSize()
        started.complete(Unit)
        do {
            high = maxOf(high, android.os.Debug.getNativeHeapAllocatedSize())
            Thread.yield()
        } while (!done.get())
        high - before
    }
    val small = try {
        started.get(5, TimeUnit.SECONDS)
        saved(cropImage(context, "app:/data/large.jpg", box))
    } finally {
        done.set(true)
    }
    // Other bitmaps can be freed during the crop, masking part of a full decode.
    val growth = peak.get(5, TimeUnit.SECONDS)
    check(growth < 4000 * 3000 * 4 / 2) { "Native heap grew by $growth bytes" }
    val result = BitmapFactory.decodeFile(small.path)
    check(result.width == box.width.toInt() && result.height == box.height.toInt())
}

private suspend fun checkResize(app: android.content.Context, context: ExactModuleContext) {
    val photo = "app:/data/sideways.jpg"
    val picked = File(app.cacheDir, "tmp/picked")
    val before = picked.list().orEmpty().size
    suspend fun refused(code: String, crop: VisionBox? = null, side: Long? = null, bytes: Long? = null, quality: Double? = null) {
        val error = runCatching { resizeImage(context, photo, crop, side, bytes, quality) }.exceptionOrNull()
        check(error is ExactCallFailure && error.code == code) { "Expected $code, got $error" }
    }
    refused("OperationError", bytes = 1)
    refused("invalidArgument", bytes = 0)
    refused("invalidArgument", side = 0)
    refused("invalidArgument", side = 4097)
    refused("invalidArgument", quality = 1.1)
    refused("invalidArgument", crop = VisionBox(240.0, 0.0, 10.0, 10.0))
    check(picked.list().orEmpty().size == before)

    suspend fun copy(crop: VisionBox? = null, side: Long? = null, bytes: Long? = null): Bitmap {
        val made = resizeImage(context, photo, crop, side, bytes, null)
        val file = checkNotNull(AppFiles.forApp(app.filesDir, app.cacheDir).path(made.path)).toFile()
        check(file.length() == made.size && made.size <= (bytes ?: Long.MAX_VALUE))
        val text = file.readText(Charsets.ISO_8859_1)
        for (tag in listOf("Exif", "Test camera", "ns.adobe.com")) check(tag !in text) { "The copy holds $tag" }
        // This decoder ignores orientation, so the pixels themselves must be upright.
        return BitmapFactory.decodeFile(file.path).also {
            check(it.width.toLong() == made.width && it.height.toLong() == made.height)
        }
    }
    fun corners(copy: Bitmap) = listOf(3 to 3, copy.width - 4 to 3, 3 to copy.height - 4, copy.width - 4 to copy.height - 4)
        .map { (x, y) ->
            val color = copy.getPixel(x, y)
            // JPEG changes flat colors slightly.
            listOf(16, 8, 0).joinToString("") { if ((color shr it and 255) > 127) "1" else "0" }
        }
    val upright = listOf("100", "010", "001", "110")
    copy().also { check(it.width == 240 && it.height == 320 && corners(it) == upright) }
    copy(side = 160, bytes = 2500).also {
        // Lower quality alone does not fit 120 × 160 in the limit.
        check(it.width < 120 && abs(it.width * 4 - it.height * 3) <= 4 && corners(it) == upright)
    }
    copy(crop = VisionBox(120.0, 0.0, 120.0, 160.0)).also {
        check(it.width == 120 && it.height == 160 && corners(it).all { color -> color == "010" })
    }
    val clear = File(app.filesDir, "data/clear.png")
    clear.outputStream().use { Bitmap.createBitmap(8, 8, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, it) }
    val white = resizeImage(context, "app:/data/clear.png", null, null, null, null)
    val file = checkNotNull(AppFiles.forApp(app.filesDir, app.cacheDir).path(white.path)).toFile()
    check(BitmapFactory.decodeFile(file.path).getPixel(4, 4) == android.graphics.Color.WHITE)
}
