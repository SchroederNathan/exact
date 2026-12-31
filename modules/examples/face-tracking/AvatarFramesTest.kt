package exact.local.avatar

import com.google.mediapipe.tasks.components.containers.Category
import com.google.mediapipe.tasks.components.containers.NormalizedLandmark
import com.google.mediapipe.tasks.vision.facelandmarker.FaceLandmarkerResult
import java.io.File
import java.util.Optional
import kotlin.math.abs
import kotlin.math.sqrt

private class Frame(
    val time: Long,
    val weights: List<Category>,
    val pose: FloatArray,
    val points: List<NormalizedLandmark> = emptyList(),
) : FaceLandmarkerResult() {
    override fun timestampMs() = time
    override fun faceLandmarks() = listOf(points)
    override fun faceBlendshapes(): Optional<List<List<Category>>> = when {
        weights.isNotEmpty() -> Optional.of(listOf(weights))
        time % 2L == 0L -> Optional.empty()
        else -> Optional.of(emptyList())
    }
    override fun facialTransformationMatrixes() = Optional.of(listOf(pose))
}

private fun AvatarFrames.accept(frame: Frame) = accept(frame.time) { frame }

private fun checkTurns(scores: List<Category>) {
    var head = FloatArray(4)
    val frames = AvatarFrames { _, v -> if (v != null) head = v.copyOfRange(52, 56) }
    var time = 0L
    for (scale in listOf(floatArrayOf(1f, 1f, 1f), floatArrayOf(1f, 1.1f, 0.9f))) {
        for (axis in 0..2) for (sign in listOf(-1f, 1f)) {
            val q = floatArrayOf(0f, 0f, 0f, 0.28f)
            q[axis] = sign * 0.96f
            val (x, y, z, w) = q
            val pose = floatArrayOf(
                1 - 2*(y*y + z*z), 2*(x*y + z*w), 2*(x*z - y*w), 0f,
                2*(x*y - z*w), 1 - 2*(x*x + z*z), 2*(y*z + x*w), 0f,
                2*(x*z + y*w), 2*(y*z - x*w), 1 - 2*(x*x + y*y), 0f,
                0f, 0f, 0f, 1f,
            )
            for (n in 0..11) pose[n] *= scale[n / 4]
            frames.accept(Frame(++time, scores, pose))
            // q and -q encode the same turn.
            val direction = if (head[3] < 0f) -1 else 1
            check(q.indices.all { abs(head[it] * direction - q[it]) < 0.00001f }) {
                "Expected ${q.contentToString()} up to sign, got ${head.contentToString()}"
            }
            pose[4] = Float.NaN
            frames.accept(Frame(++time, scores, pose))
            check(head.contentEquals(floatArrayOf(0f, 0f, 0f, 1f)))
        }
    }
    frames.close()
}

private fun checkEyes(scores: List<Category>) {
    val points = MutableList(478) { NormalizedLandmark.create(0f, 0f, 0f) }
    fun point(index: Int, x: Float, y: Float) {
        points[index] = NormalizedLandmark.create(x / 480, y / 640, 0f)
    }
    var sample = FloatArray(0)
    val frames = AvatarFrames { _, v -> if (v != null) sample = v.copyOf() }
    // Two unmirrored video frames in pixel coordinates. The face turns
    // left then right in the picture while the eyes turn back toward the lens.
    val indices = intArrayOf(362, 263, 386, 374, 473, 33, 133, 159, 145, 468)
    fun replay(time: Long, pose: FloatArray, pixels: FloatArray) {
        for ((i, index) in indices.withIndex()) point(index, pixels[i*2], pixels[i*2+1])
        frames.accept(time, 480f / 640) { Frame(time, scores, pose, points) }
        for (start in 52..60 step 4) {
            val norm = (start..start+3).sumOf { sample[it].toDouble() * sample[it] }
            check(abs(norm - 1) < 0.00001)
        }
    }
    replay(1, floatArrayOf(
        .88328f, .06078f, .46489f, 0f, .0628f, .96729f, -.24578f, 0f,
        -.46463f, .24629f, .85057f, 0f, 0f, 0f, 0f, 1f,
    ), floatArrayOf(
        209.3f, 267.9f, 242.8f, 266.4f, 225.2f, 258.5f, 224.2f, 271.2f, 230.7f, 264.4f,
        151.2f, 273f, 172.2f, 270f, 158.9f, 263.8f, 159.8f, 274.8f, 163.6f, 268.7f,
    ))
    check(sample[53] < 0 && sample[57] > 0 && sample[61] > 0)
    replay(2, floatArrayOf(
        .93777f, .0792f, -.33809f, 0f, -.05153f, .9946f, .09006f, 0f,
        .3434f, -.06704f, .93679f, 0f, 0f, 0f, 0f, 1f,
    ), floatArrayOf(
        284.5f, 294.7f, 314.4f, 288.8f, 303.1f, 282.2f, 301.7f, 296.4f, 297f, 289.9f,
        209.2f, 295.5f, 248.7f, 296.4f, 225.3f, 286.1f, 230.6f, 300f, 223.9f, 293.5f,
    ))
    check(sample[53] > 0 && sample[57] < 0 && sample[61] < 0)
    // Move only the subject's left iris down, then up.
    point(473, 300f, 295f)
    frames.accept(Frame(3, scores, FloatArray(0), points))
    check(sample[56] > 0)
    point(473, 300f, 284f)
    point(468, Float.NaN, 0f)
    frames.accept(Frame(4, scores, FloatArray(0), points))
    val identity = listOf(0f, 0f, 0f, 1f)
    check(sample[56] < 0 && sample.slice(60..63) == identity)

    var time = 4L
    fun checkLeft(x: Float, y: Float, qx: Float, qy: Float) {
        point(473, x, y)
        time++
        sample = FloatArray(0)
        frames.accept(time, 480f / 640) { Frame(time, scores, FloatArray(0), points) }
        val expected = floatArrayOf(qx, qy, 0f, sqrt(1f - qx*qx - qy*qy))
        check(expected.indices.all { abs(sample[56 + it] - expected[it]) < 0.00001f }) {
            "Iris at ($x, $y) expected ${expected.contentToString()}, got ${sample.slice(56..59)}"
        }
    }

    // The 50-pixel corner line runs 30 pixels right and 40 down.
    // A perpendicular shift in pixels must add no yaw in a portrait frame.
    point(362, 100f, 100f)
    point(263, 130f, 140f)
    point(386, 123f, 114f)
    point(374, 107f, 126f)
    val fifth = 0.2f / sqrt(1.04f)
    checkLeft(121f, 128f, 0f, fifth)
    checkLeft(107f, 126f, fifth, 0f)

    // At 10 pixels of lid clearance over a 100-pixel span, track the
    // iris but limit a 40-pixel offset to 30 on either axis.
    point(362, 100f, 160f)
    point(263, 200f, 160f)
    point(386, 150f, 155f)
    point(374, 150f, 165f)
    val limit = 0.3f / sqrt(1.09f)
    checkLeft(190f, 160f, 0f, limit)
    checkLeft(110f, 160f, 0f, -limit)
    checkLeft(150f, 200f, limit, 0f)
    checkLeft(150f, 120f, -limit, 0f)
    point(374, 150f, 163f)
    checkLeft(170f, 159f, 0f, 0f)
    points[374] = points[386]
    checkLeft(170f, 155f, 0f, 0f)
    frames.close()
}

fun main(args: Array<String>) {
    val swift = File(args.single()).readText()
        .substringAfter("locations:").substringAfter("= [").substringBefore("]")
    val names = Regex("""\.(\w+)""").findAll(swift).map { it.groupValues[1] }.toList()
    check(names.size == 52 && names.last() == "tongueOut")
    val scores = names.dropLast(1).mapIndexed { i, name -> Category.create(i / 64f, i, name, "") }
    checkTurns(scores)
    checkEyes(scores)
    val neutral = Category.create(1f, 0, "_neutral", "")
    val yaw = floatArrayOf(
        0f, 0f, -1f, 0f,
        0f, 1f, 0f, 0f,
        1f, 0f, 0f, 0f,
        2f, 3f, 4f, 1f,
    )
    val samples = mutableListOf<Pair<Double, FloatArray?>>()
    val frames = AvatarFrames { time, values -> samples.add(time to values?.copyOf()) }
    repeat(60) { frames.accept(Frame(1000L + it * 17, scores.reversed() + neutral, yaw)) }
    check(samples.size == 60 && samples.first().first == 1.0)
    for ((_, sample) in samples) {
        val v = checkNotNull(sample)
        check(v.size == 64 && v[51] == 0f)
        scores.forEachIndexed { i, score -> check(v[i] == score.score()) { names[i] } }
        check(abs(v[53] - 0.707107f) < 0.00001f && v[55] == v[53])
        check(v[59] == 1f && v[63] == 1f)
    }
    val blink = listOf(
        Category.create(2f, 0, "eyeBlinkLeft", ""),
        Category.create(Float.NaN, 1, "eyeBlinkRight", ""),
        Category.create(1f, 2, "jawOpen", ""),
    )
    frames.accept(Frame(2100, blink, FloatArray(16) { Float.NaN }))
    frames.accept(2100) { error("duplicate timestamp reached the detector") }
    frames.accept(2000) { error("older timestamp reached the detector") }
    val v = samples.last().second!!
    check(v[8] == 1f && v[9] == 0f && v[24] == 1f && v[55] == 1f)
    repeat(2) { frames.accept(Frame(2200L + it, emptyList(), yaw)) }
    check(samples.size == 62 && samples.last().second == null)
    val halfTurn = FloatArray(16)
    halfTurn[0] = -1f
    halfTurn[5] = 1f
    halfTurn[10] = -1f
    frames.accept(Frame(2300, scores, halfTurn))
    check(samples.last().second!![53] == 1f)
    frames.close()
    frames.accept(2400) { error("detector ran after close") }
    check(samples.size == 64 && samples.last().second == null)
}
